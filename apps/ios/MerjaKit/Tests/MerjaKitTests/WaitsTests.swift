import Foundation
import Testing
@testable import MerjaKit

private let paris = TimeZone(identifier: "Europe/Paris")!

/// Le 28 décembre 2026 à 17:00, à Paris.
private let now = Date(timeIntervalSince1970: 1_798_473_600)

private func wait(_ event: WaitEvent, _ target: String, in minutes: Int = 40) -> Wait {
  Wait(createdAtMs: Format.ms(now), event: event, id: "w", target: target, untilMs: Format.ms(now) + minutes * 60_000)
}

private func resting() -> Session {
  Session(cols: 80, createdAtMs: 0, cwd: "/p", id: "s", kind: .claude, name: "Essai", rows: 24, state: .running, viewers: 0, waits: 1, working: false)
}

@Test func waitsSayWhatTheyWaitFor() {
  func said(_ wait: Wait) -> String { wait.sentence(now: now, zone: paris) }
  #expect(said(wait(.checks, "12")) == "Attend la fin des contrôles de la PR\u{a0}12, jusqu’à\u{a0}17:40")
  #expect(said(wait(.port, "3000")) == "Attend que le port\u{a0}3000 réponde, jusqu’à\u{a0}17:40")
  #expect(said(wait(.session, "Relecture")) == "Attend que «\u{a0}Relecture\u{a0}» ait fini, jusqu’à\u{a0}17:40")
  #expect(said(wait(.command, "npm test")) == "Attend la fin de «\u{a0}npm test\u{a0}», jusqu’à\u{a0}17:40")
  #expect(said(wait(.unknown, "x")) == "Attend un signal")
  // Une échéance de demain ne passe pas pour celle d'aujourd'hui.
  #expect(said(wait(.port, "3000", in: 16 * 60)) == "Attend que le port\u{a0}3000 réponde, jusqu’à demain à\u{a0}09:00")
}

@Test func aRestingSessionThatWaitsWillResume() {
  #expect(resting().resumesAlone)
  #expect(resting().mood == .working)
  var none = resting()
  none.waits = 0
  #expect(!none.resumesAlone && none.mood == .done)
}

@Test func theUserComesBeforeAWait() {
  var asked = resting()
  asked.waiting = true
  #expect(!asked.resumesAlone && asked.mood == .asking)
  var limited = resting()
  limited.limited = true
  #expect(!limited.resumesAlone && limited.mood == .limited)
  var held = resting()
  (held.queued, held.queueHold) = (1, .paused)
  #expect(!held.resumesAlone)
  var stopped = resting()
  stopped.state = .interrupted
  #expect(!stopped.resumesAlone && stopped.mood == .unknown)
  var busy = resting()
  busy.working = true
  #expect(!busy.resumesAlone)
}

@Test func waitsAreReadOnlyWhenThereAreSomeAndCanBeDropped() async throws {
  let api = MerjaAPI(DemoServer(folder: Fixtures.folder, pace: .zero))
  #expect(try await api.health().capabilities.contains("sessions.waits"))
  let session = try #require(await api.sessions().first { $0.id == "demo-4" })
  #expect(session.waits == 1 && session.resumesAlone)
  #expect(try await api.live().lines.first { $0.session == "demo-4" }?.mood != .done)

  let found = await api.waiting("demo-4", capable: true, count: 1, known: [])
  #expect(found.map(\.event) == [.checks] && found.map(\.target) == ["12"])
  #expect(await api.waiting("demo-4", capable: false, count: 1, known: found).isEmpty)
  #expect(await api.waiting("demo-4", capable: true, count: 0, known: found).isEmpty)
  // Une lecture manquée garde la liste ; une session disparue la vide.
  #expect(await MerjaAPI(Deaf()).waiting("demo-4", capable: true, count: 1, known: found) == found)

  #expect(try await api.stopWaiting("demo-4", found[0].id).items.isEmpty)
  #expect(try await api.sessions().first { $0.id == "demo-4" }?.waits == 0)
  // Déjà finie : la liste est relue, sans erreur.
  #expect(try await api.stopWaiting("demo-4", found[0].id).items.isEmpty)
}

private struct Deaf: Wire {
  func send(_ request: WireRequest) async throws -> Data { throw Failure.offline }
  func open(_ request: WireRequest) async throws -> any WireSocket { throw Failure.offline }
}
