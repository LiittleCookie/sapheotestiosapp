import Foundation

/// Un outil du serveur : Claude Code, Codex, ou l'assistant d'un autre éditeur.
public enum ToolTarget: Hashable, Sendable {
  case tool(ToolId)
  case assistant(String)

  var path: String {
    switch self {
    case .tool(let id): "/v1/tools/\(id.rawValue)"
    case .assistant(let id): "/v1/assistants/\(MerjaAPI.segment(id))"
    }
  }
  /// Sujet des travaux qui le concernent.
  public var subject: String {
    switch self { case .tool(let id): id.rawValue; case .assistant(let id): id }
  }
  public func isUsed(by session: Session) -> Bool {
    guard session.state == .running else { return false }
    return switch self {
    case .tool(let id): session.kind.rawValue == id.rawValue
    case .assistant(let id): session.assistant == id
    }
  }
}

public enum ToolAct: String, Hashable, Sendable { case install, update }

/// Ce qui se règle dans un vrai terminal du serveur : Merja n'y lit ni code ni mot de passe.
public enum SignIn: Hashable, Sendable {
  case account(String)
  case github
  case mcp(account: String, name: String)
  /// La commande d'administrateur qui installe ce qui manque.
  case needs
}

/// Ce qu'un programme affiche pour se connecter : une adresse à ouvrir, parfois un code à y recopier.
public enum ScreenLink {
  public static func last(in screen: ScreenText) -> URL? { last(in: screen.text, columns: screen.cols) }

  /// Un terminal étroit coupe l'adresse en lignes pleines : elle est recollée.
  static func last(in text: String, columns: Int) -> URL? {
    let lines = text.split(separator: "\n", omittingEmptySubsequences: false).map(String.init)
    var found: String?
    for (index, line) in lines.enumerated() {
      guard let start = line.range(of: "https://", options: .backwards) else { continue }
      var link = String(line[start.lowerBound...].prefix { !$0.isWhitespace })
      var isCut = line.count == columns && line.hasSuffix(link)
      var row = index
      // Une suite n'a pas d'espace : une phrase en a.
      while isCut, row + 1 < lines.count, !lines[row + 1].isEmpty, !lines[row + 1].contains(where: \.isWhitespace) {
        row += 1
        link += lines[row]
        isCut = lines[row].count == columns
      }
      found = link
    }
    let trimmed = found?.trimmingCharacters(in: CharacterSet(charactersIn: ".,;:)]}>\"'│"))
    return trimmed.flatMap(URL.init(string:)).flatMap { ($0.host() ?? "").isEmpty ? nil : $0 }
  }

  /// Le code à usage unique de GitHub et de Codex, « Q1NF-MVPIC ».
  public static func code(in text: String) -> String? {
    text.matches(of: /(?:^|[^A-Z0-9-])([A-Z0-9]{4}-[A-Z0-9]{4,5})(?![A-Z0-9-])/).last.map { String($0.1) }
  }
}

public extension MerjaAPI {
  /// La connexion a-t-elle abouti ? `former` : le compte tel qu'il était, car une connexion renouvelée ne se voit qu'à sa nouvelle échéance.
  func isSettled(_ door: SignIn, former: Account? = nil) async throws -> Bool {
    switch door {
    case .account(let id):
      guard let now = try await accounts().accounts.first(where: { $0.id == id }), now.login == .loggedIn else { return false }
      return former?.login != .loggedIn || (now.loginExpiresAtMs ?? 0) > (former?.loginExpiresAtMs ?? 0)
    case .github: return try await pulls().access == .ready
    case .needs: return try await needs().missing.isEmpty
    case .mcp(let account, let name): return try await mcpCheck().servers.contains { $0.accountId == account && $0.name == name && $0.state == .connected }
    }
  }
}

public extension InstalledSkill {
  /// Une version plus récente, ou différente, existe dans la banque.
  func differs(from skill: BankSkill) -> Bool { tree != skill.tree }
}

public extension Library {
  func installed(_ source: String, _ path: String) -> InstalledSkill? { installed.first { $0.source == source && $0.path == path } }
}

/// Le dépôt que désigne une saisie, comme sur le Mac : une adresse GitHub ou skills.sh, une commande d'installation copiée
/// d'un site, ou « auteur/dépôt ». Rien si c'est une simple recherche.
public enum BankAddress {
  public static func source(_ text: String) -> String? {
    let place = text.trimmingCharacters(in: .whitespacesAndNewlines)
      .replacing(/^npx\s+(?:--?\S+\s+)*skills(?:@\S+)?\s+add\s+/, with: "")
      .replacing(/^(?:https?:\/\/)?(?:www\.)?(?:github\.com|skills\.sh)\//.ignoresCase(), with: "")
      .replacing(/^git@github\.com:/.ignoresCase(), with: "")
    guard let found = place.wholeMatch(of: /([A-Za-z0-9_-]+)\/([A-Za-z0-9_.-]+?)(?:\.git)?(?:[\/?#@\s].*)?/), !found.2.allSatisfy({ $0 == "." }) else { return nil }
    return "\(found.1)/\(found.2)"
  }
}

public extension McpCheck {
  /// L'état d'un serveur des réglages d'un compte.
  func state(of server: McpServer) -> McpHealth? {
    guard server.scope == .user else { return nil }
    return servers.first { $0.tool == server.tool && $0.accountId == server.accountId && $0.name == server.name }
  }
  /// Ceux que le compte ou une extension fournit, absents des fichiers de réglages.
  func others(than known: [McpServer]) -> [McpHealth] {
    servers.filter { one in !known.contains { $0.scope == .user && $0.tool == one.tool && $0.accountId == one.accountId && $0.name == one.name } }
  }
}
