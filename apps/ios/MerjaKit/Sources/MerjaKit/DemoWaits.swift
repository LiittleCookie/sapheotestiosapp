#if !os(watchOS)
import Foundation

/// Une attente dans la démonstration : des contrôles de PR, qu'on peut abandonner.
extension DemoServer {
  static let awaiting = "demo-4"

  func awaitChecks(_ pull: Int) {
    guard let index = sessions.firstIndex(where: { $0.id == Self.awaiting }) else { return }
    waits[Self.awaiting] = [Wait(createdAtMs: now, event: .checks, id: "demo-wait", target: "\(pull)", untilMs: now + 45 * 60_000)]
    sessions[index].waits = 1
  }

  /// `nil` : la demande est pour le reste de la démonstration.
  func waitsAnswer(_ request: WireRequest, _ path: [String]) throws -> Data? {
    guard path.count >= 3, path[0] == "sessions", path[2] == "waits" else { return nil }
    let id = path[1]
    guard let index = sessions.firstIndex(where: { $0.id == id }) else { throw Failure("session_not_found") }
    if request.method == "GET", path.count == 3 { return try answer(Waits(items: waits[id] ?? [])) }
    guard request.method == "DELETE", path.count == 4 else { return nil }
    guard waits[id]?.contains(where: { $0.id == path[3] }) == true else { throw Failure("wait_not_found") }
    waits[id]?.removeAll { $0.id == path[3] }
    sessions[index].waits = waits[id]?.count ?? 0
    announce(.chat, id)
    announce(.sessions, id)
    return try answer(Waits(items: waits[id] ?? []))
  }
}
#endif
