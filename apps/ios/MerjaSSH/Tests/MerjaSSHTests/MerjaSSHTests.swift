import Foundation
import Testing
@testable import MerjaSSH

@Suite struct TargetTests {
  @Test func readsWhatPeopleType() {
    let expected = SSHTarget(host: "vps.example.com", port: 22, user: "leo")
    #expect(SSHTarget("leo@vps.example.com") == expected)
    #expect(SSHTarget(" ssh leo@vps.example.com ") == expected)
    #expect(SSHTarget("vps.example.com", user: "leo") == expected)
    #expect(SSHTarget("ssh://leo@vps.example.com:2222")?.port == 2222)
    #expect(SSHTarget("leo@203.0.113.9:2200") == SSHTarget(host: "203.0.113.9", port: 2200, user: "leo"))
    #expect(SSHTarget("leo@2001:db8::1") == SSHTarget(host: "2001:db8::1", port: 22, user: "leo"))
    #expect(SSHTarget("leo@[2001:db8::1]:2200") == SSHTarget(host: "2001:db8::1", port: 2200, user: "leo"))
  }

  @Test(arguments: ["", "vps.example.com", "leo@", "@vps", "leo@vps:0", "leo@vps:abc", "leo@vps -p 22", "leo@vps/x", "leo@[::1]x"])
  func refusesTheRest(_ text: String) { #expect(SSHTarget(text) == nil) }
}

@Suite struct KeyTests {
  @Test func isUniqueMarkedAndKept() throws {
    let key = SSHKey()
    let line = key.publicLine
    #expect(line.hasPrefix("ssh-ed25519 ") && line.hasSuffix(" merja-app:\(key.mark)") && key.mark.count == 16)
    #expect(SSHKey(seed: key.seed)?.publicLine == line)
    #expect(SSHKey().publicLine != line)
    #expect(SSHKey(seed: Data([1, 2])) == nil)
  }

  @Test func quotingLeavesNothingToTheShell() { #expect(SSHConnection.quote("a'b $(id)") == #"'a'\''b $(id)'"#) }
}

/// Face à un vrai `sshd` et au vrai agent : lancé par `scripts/test-ssh.sh`, qui donne tout ceci.
private struct Bench: Sendable {
  var target: SSHTarget
  var key: SSHKey
  var fingerprint: String
  static let current: Bench? = {
    let given = ProcessInfo.processInfo.environment
    guard let port = given["MERJA_SSH_PORT"].flatMap(Int.init), let user = given["MERJA_SSH_USER"], let fingerprint = given["MERJA_SSH_PRINT"],
      let seed = given["MERJA_SSH_SEED"].flatMap({ Data(base64Encoded: $0) }), let key = SSHKey(seed: seed)
    else { return nil }
    return Bench(target: SSHTarget(host: "127.0.0.1", port: port, user: user), key: key, fingerprint: fingerprint)
  }()

  func open() async throws -> SSHConnection { try await .open(target, login: .key(key), fingerprint: fingerprint) }
}

private func code(_ work: () async throws -> Void) async -> String? {
  do { try await work() } catch { return (error as? SSHProblem)?.code ?? String(describing: error) }
  return nil
}

@Suite(.serialized, .enabled(if: Bench.current != nil)) struct ServerTests {
  private let bench = Bench.current!

  @Test func showsTheFingerprintSshShows() async throws { #expect(try await SSHConnection.probe(bench.target) == bench.fingerprint) }

  @Test func refusesAnotherIdentityKeyOrPort() async {
    #expect(await code { _ = try await SSHConnection.open(bench.target, login: .key(bench.key), fingerprint: "SHA256:autre") } == "host_key_changed")
    #expect(await code { _ = try await SSHConnection.open(bench.target, login: .key(SSHKey()), fingerprint: bench.fingerprint) } == "key_refused")
    #expect(await code { _ = try await SSHConnection.open(bench.target, login: .password("x"), fingerprint: bench.fingerprint) } == "password_disabled")
    var closed = bench.target
    closed.port = 1
    #expect(await code { _ = try await SSHConnection.probe(closed) } == "connection_refused")
    #expect(await code { _ = try await SSHConnection.probe(SSHTarget(host: "nulle-part.invalid", user: "x")) } == "unknown_host")
  }

  /// Un second serveur : mot de passe accepté, tunnels interdits.
  @Test func usesAPasswordAndNamesAForbiddenTunnel() async throws {
    let given = ProcessInfo.processInfo.environment
    var strict = bench.target
    strict.port = try #require(given["MERJA_STRICT_PORT"].flatMap(Int.init))
    let password = try #require(given["MERJA_SSH_PASSWORD"])
    #expect(await code { _ = try await SSHConnection.open(strict, login: .password("faux"), fingerprint: bench.fingerprint) } == "password_refused")
    let ssh = try await SSHConnection.open(strict, login: .password(password), fingerprint: bench.fingerprint)
    #expect(String(decoding: try await ssh.run("id -un").stdout, as: UTF8.self) == "\(strict.user)\n")
    await ssh.close()
    let tunnel = SSHTunnel(strict, fingerprint: bench.fingerprint, key: bench.key, port: 22080)
    #expect(await code { _ = try await tunnel.port() } == "tunnel_forbidden")
  }

  @Test func runsScripts() async throws {
    let ssh = try await bench.open()
    let echo = try await ssh.run("cat; echo err >&2; exit 3", input: Data("a'b\n".utf8))
    #expect(echo.status == 3 && String(decoding: echo.stdout, as: UTF8.self) == "a'b\n" && echo.stderr == "err\n")
    let large = try await ssh.run("wc -c", input: Data(repeating: 65, count: 3_000_000))
    #expect(String(decoding: large.stdout, as: UTF8.self).trimmingCharacters(in: .whitespacesAndNewlines) == "3000000")
    #expect(await code { _ = try await ssh.run("sleep 5", limit: 0.5) } == "command_timeout")
    await ssh.close()
  }

  /// Le parcours entier : installer, autoriser une clé, passer par elle, la retirer.
  @Test func installsThenTunnels() async throws {
    let ssh = try await bench.open()
    let setup = SSHSetup(ssh)
    #expect(try await setup.hasAgent() == false)
    try await setup.fetchAgent()
    let first = try await setup.install(device: "iPhone d'essai", fresh: true)
    #expect(try await setup.hasAgent())
    let second = try await setup.install(device: "iPhone d'essai", fresh: false)
    #expect(first.fingerprint == second.fingerprint && first.port == second.port && first.token != second.token)

    let mine = SSHKey()
    try await setup.authorize(mine)
    let tunnel = SSHTunnel(bench.target, fingerprint: bench.fingerprint, key: mine, port: second.port)
    let ports = try await withThrowingTaskGroup(of: Int.self) { group in
      for _ in 0..<8 { group.addTask { try await tunnel.port() } }
      return try await group.reduce(into: Set<Int>()) { $0.insert($1) }
    }
    #expect(ports.count == 1, "une seule connexion pour toutes les demandes")
    let port = try #require(ports.first)
    #expect(try ask(port, second.token).contains("\"version\""))
    #expect(try ask(port, "faux").contains("unauthorized"))
    #expect(try await tunnel.port(checked: true) == port)

    // iOS a suspendu l'app : le tunnel se rouvre au premier besoin.
    await tunnel.close()
    #expect(try ask(try await tunnel.port(checked: true), second.token).contains("\"version\""))
    await tunnel.close()

    let silent = SSHTunnel(bench.target, fingerprint: bench.fingerprint, key: mine, port: 9)
    #expect(await code { _ = try await silent.port() } == "agent_unreachable")

    try await setup.withdraw(mine)
    #expect(await code { _ = try await SSHConnection.open(bench.target, login: .key(mine), fingerprint: bench.fingerprint) } == "key_refused")
    // L'autre clé du fichier est toujours là.
    await (try bench.open()).close()
    await ssh.close()
  }

  /// Un gros volume, dans les deux sens et sur plusieurs canaux à la fois, arrive intact.
  @Test func carriesALotWithoutLoss() async throws {
    let echo = try #require(ProcessInfo.processInfo.environment["MERJA_ECHO_PORT"].flatMap(Int.init))
    let tunnel = SSHTunnel(bench.target, fingerprint: bench.fingerprint, key: bench.key, port: echo)
    let port = try await tunnel.port()
    let sums = try await withThrowingTaskGroup(of: String.self) { group in
      for _ in 0..<4 { group.addTask { try shell("head -c 20000000 /dev/zero | tr '\\0' 'm' | curl -s --max-time 60 --data-binary @- http://127.0.0.1:\(port)/ | sha256sum") } }
      return try await group.reduce(into: Set<String>()) { $0.insert($1) }
    }
    #expect(sums == [try shell("head -c 20000000 /dev/zero | tr '\\0' 'm' | sha256sum")])
    await tunnel.close()
  }

  private func ask(_ port: Int, _ token: String) throws -> String {
    try shell("curl -sk --max-time 10 -H 'Authorization: Bearer \(token)' https://127.0.0.1:\(port)/v1/health")
  }
}

private func shell(_ command: String) throws -> String {
  let process = Process()
  let output = Pipe()
  (process.executableURL, process.arguments, process.standardOutput) = (URL(filePath: "/bin/sh"), ["-c", command], output)
  try process.run()
  let data = output.fileHandleForReading.readDataToEndOfFile()
  process.waitUntilExit()
  return String(decoding: data, as: UTF8.self)
}
