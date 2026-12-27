import Foundation

/// Les noms et les notes donnés aux worktrees, tels que l'agent les rend projet par projet. Sans nom choisi,
/// chaque écran garde ce qu'il disait.
public struct WorktreeNames: Equatable, Sendable {
  public var projects: [String: [WorktreeDetail]]

  public init(_ projects: [String: [WorktreeDetail]] = [:]) { self.projects = projects }

  public func detail(_ project: String, _ path: String) -> WorktreeDetail? { projects[project]?.first { $0.path == path } }

  /// Le dossier du projet lui-même.
  public func main(_ project: String) -> WorktreeDetail? { projects[project]?.first(where: \.main) }

  /// Le worktree le plus profond qui contient ce dossier.
  public func worktree(containing folder: String) -> WorktreeDetail? { Self.deepest(all.filter { Session.path(folder, isInside: $0.path) }) }

  /// L'agent résout les liens symboliques : ce qu'il a rattaché à la session passe avant son dossier.
  public func worktree(of session: Session) -> WorktreeDetail? { holding(session.id) ?? worktree(containing: session.cwd) }

  public func name(at folder: String) -> String? { worktree(containing: folder)?.name }

  public func name(of session: Session) -> String? { worktree(of: session)?.name }

  /// Le nom de chaque session qui travaille dans un worktree nommé, coupé comme le fait l'agent.
  public func folders(_ sessions: [Session]) -> [String: String] {
    var found: [String: String] = [:]
    // Sans la liste des sessions, ce que l'agent a rattaché suffit.
    for id in all.flatMap(\.sessions) { found[id] = holding(id)?.name }
    for session in sessions { found[session.id] = name(of: session) }
    return found.mapValues(Self.cut)
  }

  private var all: [WorktreeDetail] { projects.values.flatMap { $0 } }

  private func holding(_ session: String) -> WorktreeDetail? { Self.deepest(all.filter { $0.sessions.contains(session) }) }

  private static func deepest(_ found: [WorktreeDetail]) -> WorktreeDetail? { found.max { $0.path.utf8.count < $1.path.utf8.count } }

  /// `NAME_LIMIT` de l'agent (live.rs) : des octets, sans couper un caractère.
  private static let limit = 60

  static func cut(_ text: String) -> String {
    var size = 0
    var kept = String.UnicodeScalarView()
    for scalar in text.unicodeScalars {
      size += scalar.utf8.count
      if size > limit { break }
      kept.append(scalar)
    }
    return String(kept)
  }
}

extension Live {
  /// Le nom du worktree à la place du dossier : l'île, la montre et Siri lisent ce champ.
  public func naming(_ folders: [String: String]) -> Live {
    var live = self
    for index in live.lines.indices {
      if let name = folders[live.lines[index].session] { live.lines[index].folder = name }
    }
    return live
  }
}

extension WorktreeDetail {
  /// Revenir au nom automatique : la note reste.
  public var automaticLabel: WorktreeLabel { WorktreeLabel(name: nil, note: note) }
}

extension WorktreeLabel {
  /// Ce que la feuille envoie. L'agent remplace les deux champs : celui que l'utilisateur n'a pas touché
  /// prend sa valeur actuelle, sinon un changement fait ailleurs entre-temps serait écrasé.
  public static func edited(name: String, note: String, opened: WorktreeLabel, current: WorktreeLabel) -> WorktreeLabel {
    func kept(_ typed: String, _ opened: String?, _ current: String?) -> String? {
      guard typed != opened ?? "" else { return current }
      let written = typed.trimmingCharacters(in: .whitespacesAndNewlines)
      return written.isEmpty ? nil : written
    }
    return WorktreeLabel(name: kept(name, opened.name, current.name), note: kept(note, opened.note, current.note))
  }
}
