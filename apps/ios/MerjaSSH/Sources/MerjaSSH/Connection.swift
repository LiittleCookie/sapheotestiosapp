import Foundation
import NIOConcurrencyHelpers
import NIOCore
import NIOPosix
import NIOSSH

public struct SSHOutput: Sendable {
  public var status: Int?
  public var stdout: Data
  public var stderr: String
  public var succeeded: Bool { status == 0 }
}

/// Une connexion SSH authentifiée, vers un serveur dont l'empreinte a été acceptée.
public final class SSHConnection: Sendable {
  static let connectLimit = TimeAmount.seconds(12)
  static let loginLimit = TimeAmount.seconds(30)
  /// Aucune commande de Merja n'écrit autant.
  static let outputLimit = 4 << 20

  let channel: any Channel
  private init(_ channel: any Channel) { self.channel = channel }

  public var isActive: Bool { channel.isActive }

  /// Relève l'empreinte du serveur sans rien lui envoyer de secret : la connexion s'arrête avant l'authentification.
  public static func probe(_ target: SSHTarget) async throws -> String {
    let story = Story()
    do {
      let connection = try await open(target, login: nil, expected: nil, story: story)
      await connection.close()
    } catch {
      if let seen = story.fingerprint { return seen }
      throw error
    }
    throw SSHProblem("ssh_failed")
  }

  public static func open(_ target: SSHTarget, login: SSHLogin, fingerprint: String) async throws -> SSHConnection {
    try await open(target, login: login, expected: fingerprint, story: Story())
  }

  private static func open(_ target: SSHTarget, login: SSHLogin?, expected: String?, story: Story) async throws -> SSHConnection {
    let loop = MultiThreadedEventLoopGroup.singleton.next()
    let ready = loop.makePromise(of: Void.self)
    let bootstrap = ClientBootstrap(group: loop)
      .connectTimeout(connectLimit)
      .channelOption(.socketOption(.so_keepalive), value: 1)
      .channelOption(.tcpOption(.tcp_nodelay), value: 1)
      .channelInitializer { channel in
        channel.eventLoop.makeCompletedFuture {
          let client = SSHClientConfiguration(userAuthDelegate: Login(target.user, login, story), serverAuthDelegate: HostCheck(expected: expected, story: story))
          let ssh = NIOSSHHandler(role: .client(client), allocator: channel.allocator, inboundChildChannelInitializer: nil)
          try channel.pipeline.syncOperations.addHandlers([ssh, Doorman(ready: ready)])
        }
      }
    let channel: any Channel
    do { channel = try await bootstrap.connect(host: target.host, port: target.port).get() } catch {
      ready.fail(error)
      throw network(error)
    }
    let limit = loop.scheduleTask(in: loginLimit) { ready.fail(SSHProblem("auth_timeout")) }
    defer { limit.cancel() }
    do { try await ready.futureResult.get() } catch {
      channel.close(promise: nil)
      // Le premier refus est le bon : la coupure qui suit n'en est que l'effet.
      if let problem = story.problem ?? (error as? SSHProblem) { throw problem }
      throw SSHProblem("ssh_failed", detail: String(describing: error))
    }
    return SSHConnection(channel)
  }

  private static func network(_ error: any Error) -> SSHProblem {
    let detail = String(describing: error)
    if let error = error as? NIOConnectionError {
      if error.connectionErrors.isEmpty { return SSHProblem("unknown_host", detail: detail) }
      let refused = error.connectionErrors.contains { ($0.error as? IOError)?.errnoCode == ECONNREFUSED }
      return SSHProblem(refused ? "connection_refused" : "unreachable", detail: detail)
    }
    return SSHProblem("unreachable", detail: detail)
  }

  public func close() async { try? await channel.close() }

  // MARK: Commandes

  /// Exécute un script avec `sh`, quel que soit le shell de l'utilisateur.
  public func run(_ script: String, input: Data = Data(), limit: TimeInterval = 60) async throws -> SSHOutput {
    let loop = channel.eventLoop
    let done = loop.makePromise(of: SSHOutput.self)
    let command = "sh -c \(Self.quote(script))"
    let opened = child(.session) { child in
      child.eventLoop.makeCompletedFuture {
        try child.syncOptions?.setOption(.allowRemoteHalfClosure, value: true)
        try child.pipeline.syncOperations.addHandler(Exec(command: command, input: input, done: done))
      }
    }
    opened.whenFailure { done.fail($0) }
    let timer = loop.scheduleTask(in: .milliseconds(Int64(limit * 1000))) { done.fail(SSHProblem("command_timeout")) }
    defer {
      timer.cancel()
      opened.whenSuccess { $0.close(promise: nil) }
    }
    do { return try await done.futureResult.get() } catch let problem as SSHProblem { throw problem } catch {
      throw SSHProblem("ssh_interrupted", detail: String(describing: error))
    }
  }

  /// Entoure un texte d'apostrophes : aucun shell n'y interprète plus rien.
  public static func quote(_ text: String) -> String { "'" + text.replacingOccurrences(of: "'", with: "'\\''") + "'" }

  // MARK: Canaux

  func child(_ type: SSHChannelType, _ prepare: @escaping @Sendable (any Channel) -> EventLoopFuture<Void>) -> EventLoopFuture<any Channel> {
    let channel = channel
    return channel.eventLoop.flatSubmit {
      let opened = channel.eventLoop.makePromise(of: (any Channel).self)
      do {
        let ssh = try channel.pipeline.syncOperations.handler(type: NIOSSHHandler.self)
        ssh.createChannel(opened, channelType: type) { child, _ in prepare(child) }
      } catch { opened.fail(SSHProblem("ssh_interrupted")) }
      return opened.futureResult
    }
  }

  /// Un canal vers un port du serveur lui-même.
  func reach(_ port: Int, _ prepare: @escaping @Sendable (any Channel) -> EventLoopFuture<Void>) -> EventLoopFuture<any Channel> {
    let loop = channel.eventLoop
    return loop.makeCompletedFuture { try SocketAddress(ipAddress: "127.0.0.1", port: 0) }.flatMap { origin in
      self.child(.directTCPIP(.init(targetHost: "127.0.0.1", targetPort: port, originatorAddress: origin)), prepare)
    }
  }
}

/// Ce qu'une connexion a vu : l'identité du serveur, et la première raison d'un refus.
final class Story: Sendable {
  private let state = NIOLockedValueBox<(fingerprint: String?, problem: SSHProblem?)>((nil, nil))
  var fingerprint: String? { state.withLockedValue(\.fingerprint) }
  var problem: SSHProblem? { state.withLockedValue(\.problem) }
  func saw(_ text: String) { state.withLockedValue { $0.fingerprint = text } }
  func failed(_ code: String) { state.withLockedValue { if $0.problem == nil { $0.problem = SSHProblem(code) } } }
}

private final class HostCheck: NIOSSHClientServerAuthenticationDelegate, Sendable {
  let expected: String?
  let story: Story
  init(expected: String?, story: Story) { (self.expected, self.story) = (expected, story) }

  func validateHostKey(hostKey: NIOSSHPublicKey, validationCompletePromise: EventLoopPromise<Void>) {
    let seen = fingerprint(hostKey)
    story.saw(seen)
    if seen == expected { return validationCompletePromise.succeed(()) }
    // Sans empreinte attendue, c'est un simple relevé : on s'arrête avant tout secret.
    if expected != nil { story.failed("host_key_changed") }
    validationCompletePromise.fail(SSHProblem("host_key_changed"))
  }
}

private final class Login: NIOSSHClientUserAuthenticationDelegate, Sendable {
  let user: String
  let login: SSHLogin?
  let story: Story
  private let offered = NIOLockedValueBox(false)
  init(_ user: String, _ login: SSHLogin?, _ story: Story) { (self.user, self.login, self.story) = (user, login, story) }

  func nextAuthenticationType(availableMethods: NIOSSHAvailableUserAuthenticationMethods, nextChallengePromise: EventLoopPromise<NIOSSHUserAuthenticationOffer?>) {
    // Un seul essai : insister ferait bannir l'adresse par fail2ban.
    let isSecond = offered.withLockedValue { offered in defer { offered = true }; return offered }
    func refuse(_ code: String) {
      story.failed(code)
      nextChallengePromise.fail(SSHProblem(code))
    }
    switch login {
    case .password(let password):
      // Au premier appel, le serveur n'a encore rien dit : ce qu'il accepte n'est connu qu'après son refus.
      guard availableMethods.contains(.password) else { return refuse("password_disabled") }
      if isSecond { return refuse("password_refused") }
      nextChallengePromise.succeed(.init(username: user, serviceName: "", offer: .password(.init(password: password))))
    case .key(let key):
      if isSecond { return refuse("key_refused") }
      guard availableMethods.contains(.publicKey) else { return refuse("key_refused") }
      nextChallengePromise.succeed(.init(username: user, serviceName: "", offer: .privateKey(.init(privateKey: NIOSSHPrivateKey(ed25519Key: key.key)))))
    case nil: refuse("ssh_failed")
    }
  }
}

/// Attend que le serveur ait accepté l'utilisateur.
private final class Doorman: ChannelInboundHandler {
  typealias InboundIn = Any
  let ready: EventLoopPromise<Void>
  init(ready: EventLoopPromise<Void>) { self.ready = ready }

  func userInboundEventTriggered(context: ChannelHandlerContext, event: Any) {
    if event is UserAuthSuccessEvent { ready.succeed(()) }
    context.fireUserInboundEventTriggered(event)
  }

  func errorCaught(context: ChannelHandlerContext, error: any Error) {
    ready.fail(error)
    context.close(promise: nil)
  }

  func channelInactive(context: ChannelHandlerContext) {
    ready.fail(SSHProblem("ssh_failed", detail: "connexion fermée par le serveur"))
    context.fireChannelInactive()
  }
}

private final class Exec: ChannelDuplexHandler {
  typealias InboundIn = SSHChannelData
  typealias OutboundIn = Never
  typealias OutboundOut = SSHChannelData

  let command: String
  let input: Data
  let done: EventLoopPromise<SSHOutput>
  private var output = SSHOutput(status: nil, stdout: Data(), stderr: "")
  private var errors = Data()

  init(command: String, input: Data, done: EventLoopPromise<SSHOutput>) { (self.command, self.input, self.done) = (command, input, done) }

  func channelActive(context: ChannelHandlerContext) {
    context.triggerUserOutboundEvent(SSHChannelRequestEvent.ExecRequest(command: command, wantReply: true), promise: nil)
    if !input.isEmpty { context.write(wrapOutboundOut(SSHChannelData(type: .channel, data: .byteBuffer(ByteBuffer(bytes: input)))), promise: nil) }
    context.flush()
    context.close(mode: .output, promise: nil)
    context.fireChannelActive()
  }

  func channelRead(context: ChannelHandlerContext, data: NIOAny) {
    let message = unwrapInboundIn(data)
    guard case .byteBuffer(let bytes) = message.data else { return }
    if message.type == .channel { output.stdout.append(contentsOf: bytes.readableBytesView) } else { errors.append(contentsOf: bytes.readableBytesView) }
    if output.stdout.count + errors.count > SSHConnection.outputLimit {
      done.fail(SSHProblem("response_too_large"))
      context.close(promise: nil)
    }
  }

  func userInboundEventTriggered(context: ChannelHandlerContext, event: Any) {
    switch event {
    case let status as SSHChannelRequestEvent.ExitStatus: output.status = status.exitStatus
    case is ChannelFailureEvent:
      done.fail(SSHProblem("command_refused"))
      context.close(promise: nil)
    default: context.fireUserInboundEventTriggered(event)
    }
  }

  func channelInactive(context: ChannelHandlerContext) {
    output.stderr = String(decoding: errors, as: UTF8.self)
    done.succeed(output)
    context.fireChannelInactive()
  }

  func errorCaught(context: ChannelHandlerContext, error: any Error) {
    done.fail(error)
    context.close(promise: nil)
  }
}
