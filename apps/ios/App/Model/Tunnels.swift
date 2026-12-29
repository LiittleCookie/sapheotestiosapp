import Foundation
import MerjaKit
import MerjaSSH
import os

/// Les serveurs joints par SSH : un tunnel chacun, ouvert au premier besoin et partagé par toute l'app.
nonisolated enum Tunnels {
  private struct State {
    var open: [String: SSHTunnel] = [:]
    var wasAway = false
  }
  private static let state = OSAllocatedUnfairLock(initialState: State())

  static func prepare() {
    Access.canDig { server, tunnel, secrets, connections in TunnelWire(server, tunnel, secrets, connections) }
  }

  fileprivate static func line(_ server: Server, _ tunnel: Server.Tunnel, _ secrets: Secrets) throws -> SSHTunnel {
    guard let key = sshKey(secrets) else { throw Failure("key_refused") }
    return state.withLock { state in
      if let known = state.open[server.id] { return known }
      let new = SSHTunnel(tunnel.target, fingerprint: tunnel.fingerprint, key: key, port: server.port)
      state.open[server.id] = new
      return new
    }
  }

  static func away() { state.withLock { $0.wasAway = true } }

  /// iOS coupe les connexions d'une app suspendue sans le lui dire : au retour, on repart sur un tunnel neuf plutôt que
  /// d'attendre que l'ancien se révèle mort.
  static func back() {
    let old = state.withLock { state in
      defer { state.wasAway = false }
      guard state.wasAway else { return [SSHTunnel]() }
      defer { state.open = [:] }
      return Array(state.open.values)
    }
    for tunnel in old { Task { await tunnel.close() } }
  }

  /// Retire du serveur la clé de cet iPhone, s'il répond.
  static func withdraw(_ server: Server) async {
    guard let tunnel = server.tunnel else { return }
    let old = state.withLock { $0.open.removeValue(forKey: server.id) }
    await old?.close()
    guard let key = Vault.secrets(server.id).flatMap(sshKey), let ssh = try? await SSHConnection.open(tunnel.target, login: .key(key), fingerprint: tunnel.fingerprint) else { return }
    try? await SSHSetup(ssh).withdraw(key)
    await ssh.close()
  }

  private static func sshKey(_ secrets: Secrets) -> SSHKey? { secrets.sshKey.flatMap { Data(base64Encoded: $0) }.flatMap(SSHKey.init(seed:)) }
}

nonisolated extension Server.Tunnel {
  var target: SSHTarget { SSHTarget(host: host, port: port, user: user) }
}

nonisolated extension Failure {
  init(_ problem: SSHProblem) { self.init(problem.code, detail: problem.detail) }

  /// Un problème SSH, une erreur déjà dite, ou une annulation à laisser passer.
  static func ssh(_ error: any Error) -> any Error { (error as? SSHProblem).map { Failure($0) } ?? error }
}

/// La même liaison épinglée, à travers le tunnel. SSH mène à la machine ; le certificat de l'agent reste vérifié.
private nonisolated final class TunnelWire: Wire {
  private struct Line {
    var port: Int
    var wire: PinnedWire
    var usedAt: ContinuousClock.Instant
  }

  /// Au-delà, le réseau a pu changer : le tunnel fait ses preuves avant de servir.
  private static let trust = Duration.seconds(15)

  private let server: Server
  private let tunnel: Server.Tunnel
  private let secrets: Secrets
  private let connections: Int
  private let line = OSAllocatedUnfairLock<Line?>(initialState: nil)

  init(_ server: Server, _ tunnel: Server.Tunnel, _ secrets: Secrets, _ connections: Int) {
    (self.server, self.tunnel, self.secrets, self.connections) = (server, tunnel, secrets, connections)
  }

  private func wire(checked: Bool = false) async throws -> PinnedWire {
    let isFresh = line.withLock { $0.map { ContinuousClock.now - $0.usedAt < Self.trust } ?? false }
    let port: Int
    do { port = try await Tunnels.line(server, tunnel, secrets).port(checked: checked || !isFresh) } catch { throw Failure.ssh(error) }
    return line.withLock { [server, secrets, connections] line in
      if line?.port != port {
        let wire = PinnedWire(host: "127.0.0.1", port: port, fingerprint: server.fingerprint, token: secrets.token, connections: connections)
        line = Line(port: port, wire: wire, usedAt: .now)
      }
      line?.usedAt = .now
      return line!.wire
    }
  }

  /// Un échec de réseau ôte sa confiance au tunnel : la prochaine demande le vérifie. Rien n'est renvoyé d'office, une
  /// action partie deux fois serait pire.
  private func doubt(_ error: any Error) {
    if let failure = error as? Failure, failure.isOffline || failure.code == "timeout" { line.withLock { $0?.usedAt = ContinuousClock.now.advanced(by: .seconds(-3600)) } }
  }

  func send(_ request: WireRequest) async throws -> Data {
    let wire = try await wire()
    do { return try await wire.send(request) } catch {
      doubt(error)
      throw error
    }
  }

  // Un flux dure : le tunnel est vérifié avant chacun. Celui de l'app se rouvre dès que la liaison tombe.
  func open(_ request: WireRequest) async throws -> any WireSocket {
    let wire = try await wire(checked: true)
    // La liaison doit vivre autant que le flux : disparue, elle l'annulerait.
    return Held(socket: try await wire.open(request), wire: wire)
  }

  private struct Held: WireSocket {
    let socket: any WireSocket
    let wire: PinnedWire
    func receive() async throws -> WireMessage { try await socket.receive() }
    func send(_ message: WireMessage) async throws { try await socket.send(message) }
    func ping() async throws { try await socket.ping() }
    func close() { socket.close() }
  }
}
