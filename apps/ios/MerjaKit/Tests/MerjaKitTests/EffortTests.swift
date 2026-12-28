import Testing
@testable import MerjaKit

private func effort(saved: String? = nil, advice: String? = nil) -> LaunchEffort {
  let levels = [("low", EffortStep.light), ("medium", .medium), ("high", .strong)].map { EffortLevel(id: $0.0, step: $0.1) }
  let found = advice.map { EffortAdvice(level: $0, reason: .smallChange) }
  let chosen =
    if let saved { EffortChoice(from: .saved, level: saved) }
    else if let advice { EffortChoice(from: .advice, level: advice) }
    else { EffortChoice(from: .model, level: "medium") }
  return LaunchEffort(advice: found, chosen: chosen, current: saved ?? "medium", levels: levels, saved: saved)
}

@Suite struct EffortTests {
  @Test func aSavedLevelStaysAndTheAdviceIsShownBesideIt() {
    let read = effort(saved: "high", advice: "low")
    #expect(read.selected(touched: nil) == "high")
    #expect(read.sent(touched: nil) == nil)
    #expect(read.offered(touched: nil)?.level == "low")
    #expect(read.line(touched: nil, tool: "Claude Code") == "Votre réglage. Merja conseillerait Léger : un petit changement.")
    // Pris d'un appui, le conseil devient un choix touché.
    #expect(read.selected(touched: "low") == "low")
    #expect(read.sent(touched: "low") == "low")
    #expect(read.offered(touched: "low") == nil)
    #expect(read.line(touched: "low", tool: "Claude Code") == "Léger : rapide et économe.")
  }

  @Test func theAdviceIsChosenOnlyWhenNothingIsSaved() {
    let read = effort(advice: "low")
    #expect(read.selected(touched: nil) == "low")
    #expect(read.sent(touched: nil) == "low")
    #expect(read.line(touched: nil, tool: "Codex") == "Léger : un petit changement.")
  }

  @Test func withoutAdviceNothingIsSent() {
    #expect(effort().sent(touched: nil) == nil)
    #expect(effort().line(touched: nil, tool: "Codex") == "Le niveau habituel de ce modèle.")
    #expect(effort(saved: "low", advice: "low").line(touched: nil, tool: "Codex") == "Votre réglage dans Codex.")
    // Un niveau touché que le modèle n'a pas ne part pas.
    #expect(effort().sent(touched: "max") == nil)
  }

  @Test func namesKeepTheToolWord() {
    #expect(Effort.name("medium") == "Moyen (medium)")
    #expect(Effort.name("xhigh") == "Très poussé (xhigh)")
    #expect(Effort.name("turbo") == "turbo")
  }

  @Test func anAnswerReadForSomethingElseSendsNoAdvice() {
    var pick = LaunchPick()
    let first = pick.request(kind: .claude, account: nil, folder: "/a", text: "Renomme ce bouton")
    pick.read(LaunchOptions(effort: effort(advice: "low"), model: "opus", models: [ModelChoice(id: "opus", name: "Opus 5.6", older: false)]), for: first)
    #expect(pick.usual == "Opus 5.6")
    // La suite de la frappe répond encore à la même ouverture.
    #expect(pick.effort(for: pick.request(kind: .claude, account: nil, folder: "/a", text: "Renomme ce bouton bleu")) == "low")
    #expect(pick.effort(for: pick.request(kind: .claude, account: nil, folder: "/b", text: "Renomme ce bouton")) == nil)
    #expect(pick.effort(for: pick.request(kind: .codex, account: nil, folder: "/a", text: "")) == nil)
    // Changer de modèle relit les niveaux : celui touché pour l'autre ne suit pas.
    pick.touched = "high"
    pick.model = "sonnet"
    #expect(pick.touched == nil)
  }

  @Test func theDemonstrationProposesAndChangesTheLevel() async throws {
    let api = MerjaAPI(DemoServer(folder: Fixtures.folder, pace: .zero))
    let health = try await api.health()
    #expect(health.capabilities.contains("sessions.advice") && health.capabilities.contains("sessions.effort"))
    let launch = try await api.launchOptions(LaunchRequest(kind: .claude, text: "Renomme le bouton"))
    #expect(launch.effort?.sent(touched: nil) == "low")
    let session = try await api.create(CreateSession(copy: nil, effort: "low", kind: .claude))
    #expect(session.effort == "low")
    #expect(try await api.effort(session.id).current == "low")
    try await api.setEffort(session.id, to: "high", asDefault: false)
    #expect(try await api.effort(session.id).current == "high")
    await #expect(throws: Failure("invalid_effort")) { try await api.setEffort(session.id, to: "turbo", asDefault: false) }
  }
}
