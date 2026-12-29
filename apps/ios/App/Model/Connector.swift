import MerjaKit
import MerjaSSH
import SwiftUI

/// Relie un serveur par SSH, dans l'ordre de l'app de bureau : son identité d'abord, un secret ensuite, puis une clé
/// propre à cet iPhone. Le mot de passe ne sert qu'à la déposer.
@Observable final class Connector {
  enum Step: Equatable {
    case form
    /// Son empreinte, à accepter avant tout secret.
    case identity(String)
    /// L'agent n'y est pas : l'installer demande un accord.
    case missing
    case working(String)
  }

  private(set) var step = Step.form
  var failure: Failure?
  var address = ""
  var user = ""
  var port = "22"
  var password = ""
  /// Le serveur n'accepte que les clés : celle de cet iPhone est ajoutée à la main.
  var usesKey = false

  private let key = SSHKey()
  private var target: SSHTarget?
  private var print = ""
  private var ssh: SSHConnection?

  /// La commande à lancer sur le serveur pour y autoriser cet iPhone.
  var command: String { "mkdir -p ~/.ssh && chmod 700 ~/.ssh && echo '\(key.publicLine)' >> ~/.ssh/authorized_keys && chmod 600 ~/.ssh/authorized_keys" }
  var place: String { target.map { "\($0.user)@\($0.host)" } ?? "" }
  var isWorking: Bool { if case .working = step { true } else { false } }
  var isReady: Bool { !address.trimmingCharacters(in: .whitespaces).isEmpty && (!user.isEmpty || address.contains("@")) && (usesKey || !password.isEmpty) }

  func start() async {
    let name = user.trimmingCharacters(in: .whitespaces)
    guard var target = SSHTarget(address, user: name.isEmpty ? nil : name) else { return fail(Failure("address_unreadable"), at: .form) }
    // Un port écrit dans l'adresse l'emporte.
    if target.port == 22, let port = Int(port), (1...65_535).contains(port) { target.port = port }
    self.target = target
    await work("Connexion à \(target.host)", back: .form) {
      let seen = try await SSHConnection.probe(target)
      self.print = seen
      self.step = .identity(seen)
    }
  }

  func accept() async {
    guard let target else { return }
    let login: SSHLogin = usesKey ? .key(key) : .password(password)
    await work("Ouverture de la connexion", back: .form) {
      await self.ssh?.close()
      let ssh = try await SSHConnection.open(target, login: login, fingerprint: self.print)
      self.ssh = ssh
      if try await SSHSetup(ssh).hasAgent() { try await self.finish(ssh, fresh: false) } else { self.step = .missing }
    }
  }

  func install() async {
    guard let ssh else { return }
    await work("Téléchargement de l’agent sur le serveur", back: .missing) {
      try await SSHSetup(ssh).fetchAgent()
      try await self.finish(ssh, fresh: true)
    }
  }

  private func finish(_ ssh: SSHConnection, fresh: Bool) async throws {
    guard let target else { return }
    let setup = SSHSetup(ssh)
    step = .working(fresh ? "Installation de l’agent" : "Autorisation de cet iPhone")
    let access = try await setup.install(device: UIDevice.current.name, fresh: fresh)
    if !usesKey { try await setup.authorize(key) }
    await ssh.close()
    self.ssh = nil

    step = .working("Ouverture du tunnel")
    let tunnel = Server.Tunnel(host: target.host, port: target.port, user: target.user, fingerprint: print)
    // Le nom que le serveur se donne vaut mieux que son adresse, s'il répond par ce chemin.
    let secrets = Secrets(token: access.token, sealKey: Seal.newKey(), sshKey: key.seed.base64EncodedString())
    var server = Server(id: access.deviceId, name: target.host, host: "127.0.0.1", port: access.port, fingerprint: access.fingerprint, tunnel: tunnel)
    try Vault.add(server, secrets)
    do {
      guard let api = Access.api(server) else { throw Failure("vault_failed") }
      server.name = try await api.health().host.hostname
      try Vault.add(server, secrets)
    } catch {
      Vault.remove(server.id)
      throw error
    }
    password = ""
    Haptics.drop()
    AppModel.shared.added(server)
    AppModel.shared.sheet = nil
    if NotifyMode.current != .never { _ = await AppDelegate.askPermission() }
    await IslandKeeper.shared.register()
  }

  func reset() {
    (step, failure) = (.form, nil)
    leave()
  }

  func leave() {
    if let ssh { Task { await ssh.close() } }
    ssh = nil
  }

  private func work(_ words: String, back: Step, _ action: () async throws -> Void) async {
    (failure, step) = (nil, .working(words))
    do { try await action() } catch is CancellationError { step = back } catch {
      let failure = Failure.ssh(error) as? Failure ?? Failure("ssh_failed", detail: error.localizedDescription)
      // Le serveur n'accepte que les clés : proposer aussitôt l'autre chemin.
      if failure.code == "password_disabled" { usesKey = true }
      fail(failure, at: ssh == nil ? .form : back)
    }
  }

  private func fail(_ failure: Failure, at step: Step) {
    Haptics.failure()
    withAnimation(.snappy) { (self.failure, self.step) = (failure, step) }
  }
}
