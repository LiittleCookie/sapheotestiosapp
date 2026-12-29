import Foundation
import NIOCore
import NIOPosix
import NIOSSH

/// Un port de cet iPhone qui mène à l'agent du serveur, à travers SSH. Il n'écoute que sur l'iPhone lui-même, et le
/// certificat de l'agent reste vérifié de bout en bout par-dessus.
///
/// iOS coupe les connexions d'une app suspendue sans le lui dire : l'app ferme le tunnel en partant, et le premier
/// besoin le rouvre.
public actor SSHTunnel {
  private struct Line {
    var ssh: SSHConnection
    var door: any Channel
    var port: Int
    var isActive: Bool { ssh.isActive && door.isActive }
  }

  private let target: SSHTarget
  private let fingerprint: String
  private let key: SSHKey
  private let remote: Int
  private var line: Line?
  private var opening: Task<Line, any Error>?

  public init(_ target: SSHTarget, fingerprint: String, key: SSHKey, port: Int) {
    (self.target, self.fingerprint, self.key, remote) = (target, fingerprint, key, port)
  }

  /// Le port local, une fois le tunnel ouvert. `checked` : l'agent répond-il vraiment au bout ?
  public func port(checked: Bool = false) async throws -> Int {
    if let line, line.isActive {
      guard checked else { return line.port }
      do {
        try await Self.knock(line.ssh, remote)
        return line.port
      } catch let problem as SSHProblem where problem.code == "agent_unreachable" || problem.code == "tunnel_forbidden" {
        // SSH a répondu : rouvrir le tunnel n'y changerait rien.
        throw problem
      } catch {}
    }
    return try await reopen().port
  }

  private func reopen() async throws -> Line {
    // Plusieurs demandes au retour dans l'app : une seule connexion.
    if let opening { return try await opening.value }
    drop()
    let task = Task { [target, fingerprint, key, remote] in
      let ssh = try await SSHConnection.open(target, login: .key(key), fingerprint: fingerprint)
      do {
        try await Self.knock(ssh, remote)
        let door = try await Self.listen(ssh, remote)
        guard let port = door.localAddress?.port else { throw SSHProblem("ssh_failed") }
        return Line(ssh: ssh, door: door, port: port)
      } catch {
        await ssh.close()
        throw error
      }
    }
    opening = task
    // Fermé entre-temps, ou remplacé : cette ouverture ne compte plus.
    defer { if opening == task { opening = nil } }
    let new = try await task.value
    guard opening == task else {
      Self.hang(new)
      throw CancellationError()
    }
    line = new
    return new
  }

  public func close() {
    opening = nil
    drop()
  }

  private func drop() {
    if let line { Self.hang(line) }
    line = nil
  }

  private static func hang(_ line: Line) {
    line.door.close(promise: nil)
    line.ssh.channel.close(promise: nil)
  }

  /// Ouvre puis referme un canal vers l'agent.
  private static func knock(_ ssh: SSHConnection, _ port: Int) async throws {
    let loop = ssh.channel.eventLoop
    let answer = loop.makePromise(of: Void.self)
    let limit = loop.scheduleTask(in: .seconds(5)) { answer.fail(SSHProblem("unreachable")) }
    ssh.reach(port) { $0.eventLoop.makeSucceededVoidFuture() }.whenComplete { result in
      switch result {
      case .success(let channel):
        channel.close(promise: nil)
        answer.succeed(())
      case .failure(let error): answer.fail(refusal(error))
      }
    }
    defer { limit.cancel() }
    try await answer.futureResult.get()
  }

  private static func refusal(_ error: any Error) -> SSHProblem {
    if let problem = error as? SSHProblem { return problem }
    let text = String(describing: error)
    guard (error as? NIOSSHError)?.type == .channelSetupRejected else { return SSHProblem("ssh_interrupted", detail: text) }
    // RFC 4254, 5.1 : 1, interdit par l'administrateur ; les autres, l'agent n'écoute pas.
    return SSHProblem(text.contains("Reason: 1 ") ? "tunnel_forbidden" : "agent_unreachable", detail: text)
  }

  private static func listen(_ ssh: SSHConnection, _ port: Int) async throws -> any Channel {
    // La même boucle des deux côtés : les deux bouts se parlent sans verrou.
    try await ServerBootstrap(group: ssh.channel.eventLoop)
      .childChannelOption(.autoRead, value: false)
      .childChannelOption(.allowRemoteHalfClosure, value: true)
      .childChannelInitializer { guest in
        ssh.reach(port) { far in
          far.eventLoop.makeCompletedFuture {
            let (near, away) = Glue.pair()
            try far.syncOptions?.setOption(.allowRemoteHalfClosure, value: true)
            try far.pipeline.syncOperations.addHandlers([Unwrap(), away])
            try guest.pipeline.syncOperations.addHandler(near)
          }
        }.map { _ in guest.setOption(.autoRead, value: true).whenComplete { _ in } }
      }
      .bind(host: "127.0.0.1", port: 0).get()
  }
}

/// SSH range les octets dans ses propres messages.
private final class Unwrap: ChannelDuplexHandler {
  typealias InboundIn = SSHChannelData
  typealias InboundOut = ByteBuffer
  typealias OutboundIn = ByteBuffer
  typealias OutboundOut = SSHChannelData

  func channelRead(context: ChannelHandlerContext, data: NIOAny) {
    let message = unwrapInboundIn(data)
    if message.type == .channel, case .byteBuffer(let bytes) = message.data { context.fireChannelRead(wrapInboundOut(bytes)) }
  }

  func write(context: ChannelHandlerContext, data: NIOAny, promise: EventLoopPromise<Void>?) {
    context.write(wrapOutboundOut(SSHChannelData(type: .channel, data: .byteBuffer(unwrapOutboundIn(data)))), promise: promise)
  }
}

/// Relie deux canaux d'une même boucle. Un côté qui n'écrit plus arrête la lecture de l'autre : un long terminal ne
/// remplit pas la mémoire.
private final class Glue: ChannelDuplexHandler {
  typealias InboundIn = ByteBuffer
  typealias OutboundIn = ByteBuffer
  typealias OutboundOut = ByteBuffer

  private var partner: Glue?
  private var context: ChannelHandlerContext?
  private var wantsRead = false

  static func pair() -> (Glue, Glue) {
    let (one, two) = (Glue(), Glue())
    (one.partner, two.partner) = (two, one)
    return (one, two)
  }

  func handlerAdded(context: ChannelHandlerContext) {
    self.context = context
    if context.channel.isWritable { partner?.resume() }
  }

  func handlerRemoved(context: ChannelHandlerContext) { (self.context, partner) = (nil, nil) }

  private func resume() {
    guard wantsRead else { return }
    wantsRead = false
    context?.read()
  }

  func channelRead(context: ChannelHandlerContext, data: NIOAny) { partner?.context?.write(data, promise: nil) }
  func channelReadComplete(context: ChannelHandlerContext) { partner?.context?.flush() }
  func channelInactive(context: ChannelHandlerContext) { partner?.context?.close(promise: nil) }
  func errorCaught(context: ChannelHandlerContext, error: any Error) {
    partner?.context?.close(promise: nil)
    context.close(promise: nil)
  }

  func userInboundEventTriggered(context: ChannelHandlerContext, event: Any) {
    if case .inputClosed? = event as? ChannelEvent { partner?.context?.close(mode: .output, promise: nil) }
    context.fireUserInboundEventTriggered(event)
  }

  func channelWritabilityChanged(context: ChannelHandlerContext) { if context.channel.isWritable { partner?.resume() } }

  func read(context: ChannelHandlerContext) {
    if partner?.context?.channel.isWritable == true { context.read() } else { wantsRead = true }
  }
}
