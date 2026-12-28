import Foundation

/// Les attentes : une session dit ce qu'elle attend et finit son tour ; Merja lui écrit ensuite.
extension Wait {
  /// « Attend que le port 3000 réponde, jusqu’à 17:40 ». Une échéance d'un autre jour le dit.
  public func sentence(now: Date = .now, zone: TimeZone = .current) -> String {
    let what: String
    switch event {
    case .checks: what = "Attend la fin des contrôles de la PR\u{a0}\(target)"
    case .port: what = "Attend que le port\u{a0}\(target) réponde"
    case .session: what = "Attend que «\u{a0}\(target)\u{a0}» ait fini"
    case .command: what = "Attend la fin de «\u{a0}\(target)\u{a0}»"
    case .unknown: return "Attend un signal"
    }
    let when = Format.when(ms: untilMs, now: now, zone: zone).replacing("à ", with: "à\u{a0}")
    // « jusqu’à 17:40 » le jour même, « jusqu’à demain à 09:00 » ensuite.
    return "\(what), \(when.hasPrefix("à") ? "jusqu’\(when)" : "jusqu’à \(when)")"
  }
}

extension Session {
  /// Ce que la session fait, en un mot, pour la liste et les marques.
  public var mood: LiveMood {
    if state == .interrupted { return .unknown }
    // Un changement de sujet attend une décision, comme une question.
    if waiting || topic { return .asking }
    if working == true || agents.contains(where: { $0.state == .running }) { return .working }
    // Entre deux demandes à la suite, rien n'est fini.
    if queued > 0, queueHold == nil { return .working }
    if limited { return .limited }
    // Qui attend reprendra, comme pour l'agent.
    if resumesAlone { return .working }
    return kind.talks || agent != nil ? .done : .unknown
  }

  /// Au repos, mais une attente la réveillera. Une question, une limite ou une suite retenue passent devant.
  public var resumesAlone: Bool {
    waits > 0 && state == .running && !waiting && !topic && !limited && queueHold == nil && queued == 0
      && working != true && !agents.contains { $0.state == .running }
  }

  /// Dit à la place de « terminé » ou du repos.
  public static let resuming = "Reprendra seul"
}

extension MerjaAPI {
  /// La liste à montrer. Rien n'est demandé à un agent qui ne sait pas attendre, ni pour une session qui
  /// n'attend rien ; une lecture manquée garde ce qui était connu.
  public func waiting(_ id: String, capable: Bool, count: Int, known: [Wait]) async -> [Wait] {
    guard capable, count > 0 else { return [] }
    do { return try await waits(id).items } catch let failure as Failure where failure.code == "route_not_found" || failure.code == "not_found" { return [] } catch { return known }
  }
}
