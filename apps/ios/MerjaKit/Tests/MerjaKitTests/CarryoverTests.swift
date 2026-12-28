import Foundation
import Testing
@testable import MerjaKit

private func session(_ id: String = "s", _ kind: SessionKind = .claude) -> Session {
  Session(cols: 80, createdAtMs: 0, cwd: "/p", id: id, kind: kind, name: "Essai \(id)", rows: 24, state: .running, viewers: 0, working: false)
}

private func usage(_ tokens: Int?, expires: Int? = nil) -> SessionUsage {
  SessionUsage(cacheExpiresAtMs: expires, contextTokens: tokens, conversationId: "c", sessionId: "s")
}

@Test func onlyALongConversationIsAnnounced() {
  #expect(LongTalk(usage(149_999), nowMs: 10) == nil)
  #expect(LongTalk(usage(nil), nowMs: 10) == nil)
  #expect(LongTalk(nil, nowMs: 10) == nil)
  #expect(LongTalk(usage(150_000), nowMs: 10)?.isCold == false)
  #expect(LongTalk(usage(150_000, expires: 5), nowMs: 10)?.isCold == true)
  // Une commande est partie : la même mesure ne revient pas, la suivante si.
  #expect(LongTalk(usage(160_000), settled: 160_000, nowMs: 10) == nil)
  #expect(LongTalk(usage(161_000), settled: 160_000, nowMs: 10) != nil)
}

@Test func carryingOnIsOfferedOnlyWithAChatAndACapableAgent() {
  #expect(Carryover.offered(session(), capable: true))
  #expect(Carryover.offered(session("s", .codex), capable: true))
  #expect(!Carryover.offered(session(), capable: false))
  #expect(!Carryover.offered(session("s", .shell), capable: true))
  #expect(!Carryover.offered(session("s", .assistant), capable: true))
}

@Test func theQueuedRecapRequestCanOnlyBeWithdrawn() {
  let asked = QueuedMessage(atMs: 0, id: "q", recap: true, text: "Écris la reprise")
  #expect(!asked.isRewritable && !asked.isSendable)
  #expect(QueuedMessage(atMs: 0, id: "q", text: "x").isRewritable)
  let limit = QueuedMessage(atMs: 0, id: "q", resume: true, text: "Continue")
  #expect(limit.isSendable && !limit.isRewritable)
}

@Test func theRecapSaysWhereItStands() {
  let writing = Recap(state: .writing)
  #expect(Carryover.line(writing, queued: 0) == "L’agent écrit la reprise…")
  #expect(Carryover.line(writing, queued: 1) == "L’agent écrira la reprise dès qu’il aura fini.")
  #expect(Carryover.line(Recap(state: .ready), queued: 0) == "Reprise prête à relire")
  #expect(Carryover.stage(Recap(state: .failed), queued: 0) == .failed)
  #expect(Carryover.line(Recap(state: RecapState.none), queued: 0) == nil)
  #expect(Carryover.line(nil, queued: 0) == nil)
}

@Test func sendingElsewhereIsSaidAndNeverChosen() {
  #expect(Carryover.sending(tool: "Claude Code", sameTool: true, account: "Atelier", sameAccount: true) == nil)
  #expect(Carryover.sending(tool: "Claude Code", sameTool: true, account: "Atelier", sameAccount: false) == "Ce texte sera envoyé à Atelier.")
  #expect(Carryover.sending(tool: "Codex", sameTool: false, account: "Atelier", sameAccount: false) == "Ce texte sera envoyé à Codex.")

  func advice(_ id: String, _ reason: Advisor.Reason = .room(50)) -> Advisor.Advice { Advisor.Advice(accountId: id, reason: reason) }
  let found = Carryover.elsewhere([("codex", advice("x")), ("claude", advice("a")), ("claude", advice("full", .blocked(untilMs: nil))), ("claude", advice("b"))], tool: "claude", account: "a")
  #expect(found?.account == "b" && found?.tool == "claude")
  #expect(Carryover.elsewhere([("claude", advice("a")), ("codex", advice("x"))], tool: "claude", account: "a")?.tool == "codex")
  #expect(Carryover.elsewhere([("claude", advice("a")), ("claude", advice("b", .blocked(untilMs: 1)))], tool: "claude", account: "a") == nil)
}

@Test func theNewSessionContinuesTheOldOneInItsFolder() {
  var origin = session("o")
  origin.permissionMode = .plan
  let claude = Carryover.Target(id: "claude", name: "Claude Code")
  let same = Carryover.request(from: origin, to: claude, account: "a", model: "opus", effort: "high", text: "  Reprise\n")
  #expect(same.continues == "o" && same.cwd == "/p" && same.prompt == "Reprise" && same.kind == .claude)
  #expect(same.accountId == "a" && same.model == "opus" && same.effort == "high" && same.permissionMode == .plan)
  let other = Carryover.request(from: origin, to: .init(id: "vibe", name: "Vibe"), account: "a", model: nil, effort: nil, text: "x")
  #expect(other.kind == .assistant && other.assistant == "vibe" && other.accountId == nil && other.permissionMode == nil)

  #expect(Carryover.targets(of: origin, tools: nil, assistants: nil, chatAssistants: false).map(\.id) == ["claude", "codex"])
  #expect(Carryover.targets(of: origin, tools: [], assistants: nil, chatAssistants: false).map(\.id) == ["claude"])
}

@Test func anEditedRecapIsNotLostUntilANewerOneReplacesIt() {
  let recap = Recap(createdAtMs: 5, state: .ready, text: "écrit")
  #expect(Carryover.text(of: recap, saved: nil) == "écrit")
  #expect(Carryover.text(of: recap, saved: Carryover.saved("corrigé\nici", of: recap)) == "corrigé\nici")
  #expect(Carryover.text(of: Recap(createdAtMs: 6, state: .ready, text: "neuf"), saved: Carryover.saved("corrigé", of: recap)) == "neuf")
}

@Test func theLinkShowsBothWaysWhileBothAreOpen() {
  let old = session("o")
  var new = session("n")
  new.continues = "o"
  #expect(Carryover.origin(of: new, in: [old, new])?.words == "Suite de «\u{a0}Essai o\u{a0}»")
  #expect(Carryover.followUp(of: old, in: [old, new])?.id == "n")
  #expect(Carryover.origin(of: new, in: [new]) == nil)
  #expect(Carryover.followUp(of: new, in: [old, new]) == nil)
}

@Test func aNewSubjectWaitsForTheUserLikeAQuestion() {
  var asked = session()
  asked.topic = true
  asked.waits = 1
  #expect(asked.mood == .asking && !asked.resumesAlone)
}

@Test func theDemoRecapIsWrittenReviewedAndContinued() async throws {
  let api = MerjaAPI(DemoServer(folder: Fixtures.folder, pace: .zero))
  let capabilities = try await api.health().capabilities
  #expect(capabilities.contains("sessions.recap") && capabilities.contains("sessions.topic"))
  let long = try await api.usage().sessions.first { $0.sessionId == "demo-4" }
  #expect(LongTalk(long, nowMs: Format.ms(.now)) != nil)

  #expect(try await api.askRecap("demo-4").state == .writing)
  #expect(try await api.sessions().first { $0.id == "demo-4" }?.recap == true)
  _ = try await api.recap("demo-4")
  let ready = try #require(await api.carried("demo-4", capable: true, flagged: true, known: nil))
  #expect(ready.state == .ready && ready.source == .agent && ready.text?.isEmpty == false)
  #expect(await api.carried("demo-4", capable: false, flagged: true, known: ready) == nil)
  #expect(await api.carried("demo-4", capable: true, flagged: false, known: ready) == nil)

  let origin = try #require(await api.sessions().first { $0.id == "demo-4" })
  let made = try await api.create(Carryover.request(from: origin, to: .init(id: "claude", name: "Claude Code"), account: nil, model: nil, effort: nil, text: ready.text!))
  #expect(made.continues == "demo-4")
  #expect(try await api.recap("demo-4").state == RecapState.none)
  #expect(try await api.sessions().first { $0.id == "demo-4" }?.recap == false)

  #expect(try await api.askRecap("demo-4", source: .merja).source == .merja)
  try await api.forgetRecap("demo-4")
  #expect(try await api.recap("demo-4").state == RecapState.none)
}

@Test func theDemoCardOpensCopiesOrStays() async throws {
  let api = MerjaAPI(DemoServer(folder: Fixtures.folder, pace: .zero))
  func propose() async throws { try await api.say("demo-4", "Autre sujet : la lettre aux clients") }
  func flagged() async throws -> Bool { try await api.sessions().first { $0.id == "demo-4" }?.topic == true }

  try await propose()
  #expect(try await flagged())
  #expect(await api.proposed("demo-4", capable: true, flagged: true, known: nil)?.title == "Lettre aux clients")
  let made = try #require(await api.decide("demo-4", .open).session)
  #expect(made.continues == "demo-4" && made.name == "Lettre aux clients")
  #expect(try await !flagged())
  await #expect(throws: Failure("topic_not_found")) { try await api.decide("demo-4", .close) }

  try await propose()
  #expect(try await api.decide("demo-4", .close).session == nil)
  try await propose()
  // Écrire autre chose ferme la carte.
  try await api.say("demo-4", "Reprenons le total")
  #expect(try await !flagged())
}
