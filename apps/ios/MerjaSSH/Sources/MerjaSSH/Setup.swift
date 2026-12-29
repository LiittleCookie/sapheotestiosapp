import Foundation

/// Compte rendu de `merja-agent install`. Le jeton n'apparaît qu'ici, sur la connexion SSH.
public struct AgentAccess: Decodable, Sendable {
  public var deviceId: String
  public var token: String
  /// SHA-256 du certificat de l'agent, à exiger à chaque connexion.
  public var fingerprint: String
  public var port: Int
  public var warnings: [String]

  private enum CodingKeys: String, CodingKey { case deviceId = "device_id", token, fingerprint, port, warnings }
}

/// Ce que l'on fait une seule fois sur un serveur : installer l'agent s'il manque, puis autoriser cet iPhone. Les
/// scripts sont ceux de l'app de bureau (`crates/merja-client/src/install.rs`) ; seule change la provenance de l'agent.
/// L'app de bureau l'embarque ; ici, le serveur le prend dans la version publiée.
public struct SSHSetup: Sendable {
  private let ssh: SSHConnection
  public init(_ ssh: SSHConnection) { self.ssh = ssh }

  static let releases = "https://github.com/hugoinformatique/merja/releases/latest/download"
  static let incoming = "~/.local/share/merja/incoming"

  /// Un agent jamais mis à jour depuis le changement de nom n'a que l'ancien. Il se reconnaît à ses dossiers.
  static let findAgent = #"""
    agent=
    if [ -x "$HOME/.local/bin/merja-agent" ]; then agent="$HOME/.local/bin/merja-agent"; else
      for found in "$HOME"/.local/bin/*-agent; do
        name=${found##*/}; name=${name%-agent}
        if [ -x "$found" ] && [ -d "$HOME/.local/share/$name/versions" ] && [ -f "$HOME/.config/$name/devices.json" ]; then agent=$found; break; fi
      done
    fi
    """#

  static let fetch = """
    set -e
    case $(uname -s)-$(uname -m) in
      Linux-x86_64|Linux-amd64) arch=x86_64 ;;
      Linux-aarch64|Linux-arm64) arch=aarch64 ;;
      *) uname -sm >&2; exit 64 ;;
    esac
    umask 077; mkdir -p \(incoming); cd \(incoming)
    url=\(releases)/merja-agent-$arch
    if command -v curl >/dev/null 2>&1; then curl -fsSL --proto '=https' --proto-redir '=https' -o merja-agent "$url"
    elif command -v wget >/dev/null 2>&1; then wget -q --https-only -O merja-agent "$url"
    else echo "curl or wget is needed" >&2; exit 65; fi
    chmod 700 merja-agent
    ./merja-agent self-check >/dev/null
    """

  static let authorize = """
    set -e; umask 077; mkdir -p ~/.ssh; touch ~/.ssh/authorized_keys
    [ -z "$(tail -c1 ~/.ssh/authorized_keys)" ] || echo >> ~/.ssh/authorized_keys
    cat >> ~/.ssh/authorized_keys
    """

  /// Le fichier porte peut-être d'autres accès : il est remplacé d'un bloc, seulement si la copie filtrée est complète.
  static let withdraw = #"""
    export LC_ALL=C; f="$HOME/.ssh/authorized_keys"; [ -e "$f" ] || exit 0
    grep -q -- "$mark\$" "$f"; case $? in 0) ;; 1) exit 0 ;; *) exit 1 ;; esac
    f=$(readlink -f -- "$f") && t=$(mktemp "$f.XXXXXX") || exit 1
    trap 'rm -f -- "$t"' EXIT
    cp -p -- "$f" "$t" && sed "/$mark\$/d" "$f" > "$t" && mv -f -- "$t" "$f"
    """#

  public func hasAgent() async throws -> Bool {
    try await checked(ssh.run("\(Self.findAgent)\n[ -n \"$agent\" ] && echo yes || echo no"), "ssh_failed").contains("yes")
  }

  /// Ce que l'installation fera, à montrer avant de commencer.
  public static let steps = [
    "\(incoming)/merja-agent ← \(releases)",
    "~/.local/share/merja, ~/.local/bin/merja-agent, ~/.config/merja",
    "~/.config/systemd/user/merja-agent.service, merja-tmux.service",
    "~/.ssh/authorized_keys",
  ]

  public func fetchAgent() async throws {
    let output = try await ssh.run(Self.fetch, limit: 600)
    if output.status == 64 { throw SSHProblem("unsupported_system", detail: output.stderr) }
    _ = try checked(output, "agent_download_failed")
  }

  /// Autorise cet iPhone auprès de l'agent. Fraîchement reçu, l'agent s'installe d'abord ; déjà en place, il se
  /// réinstalle à l'identique, ce qui le redémarre sans toucher aux sessions.
  public func install(device: String, fresh: Bool) async throws -> AgentAccess {
    let name = SSHConnection.quote(device)
    let script = fresh ? "exec \(Self.incoming)/merja-agent install --device \(name)" : "\(Self.findAgent)\n[ -n \"$agent\" ] || exit 127\nexec \"$agent\" install --device \(name)"
    let text = try checked(await ssh.run(script, limit: 90), "install_failed")
    if fresh { _ = try? await ssh.run("rm -r \(Self.incoming)") }
    do { return try JSONDecoder().decode(AgentAccess.self, from: Data(text.utf8)) } catch {
      // Sans le texte dans le détail : il contient le jeton.
      throw SSHProblem("install_failed", detail: "compte rendu illisible")
    }
  }

  public func authorize(_ key: SSHKey) async throws {
    _ = try checked(await ssh.run(Self.authorize, input: Data("\(key.publicLine)\n".utf8)), "key_not_added")
  }

  /// Retire la clé de cet iPhone, reconnue à son commentaire.
  public func withdraw(_ key: SSHKey) async throws {
    _ = try checked(await ssh.run("mark=\(SSHConnection.quote(" merja-app:\(key.mark)"))\n\(Self.withdraw)"), "key_not_removed")
  }

  private func checked(_ output: SSHOutput, _ code: String) throws -> String {
    guard output.succeeded else { throw SSHProblem(code, detail: output.stderr.trimmingCharacters(in: .whitespacesAndNewlines)) }
    return String(decoding: output.stdout, as: UTF8.self)
  }
}
