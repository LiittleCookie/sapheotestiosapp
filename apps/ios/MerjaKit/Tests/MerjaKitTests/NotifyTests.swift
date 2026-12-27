import Testing
@testable import MerjaKit

@Suite struct NotifyTests {
  @Test func uneSeuleActiviteParServeurLaPlusRecente() {
    let shown = [
      ShownActivity(id: "vieille", link: "a", at: 10), ShownActivity(id: "neuve", link: "a", at: 20),
      ShownActivity(id: "seule", link: "b", at: 1), ShownActivity(id: "orpheline", link: "retiré", at: 99),
    ]
    #expect(ShownActivity.surplus(shown, servers: ["a", "b"]) == ["vieille", "orpheline"])
  }

  @Test func chaqueModeDonneSonInscription() {
    #expect(NotifyMode.always.inscription(supportsWhen: true) == .register(.always))
    #expect(NotifyMode.always.inscription(supportsWhen: false) == .register(nil))
    #expect(NotifyMode.running.inscription(supportsWhen: true) == .register(.running))
    #expect(NotifyMode.running.inscription(supportsWhen: false) == .unregister)
    #expect(NotifyMode.never.inscription(supportsWhen: true) == .unregister)
  }

  @Test func leBoutonPasseAuModeSuivant() {
    #expect(NotifyMode.always.next == .running)
    #expect(NotifyMode.running.next == .never)
    #expect(NotifyMode.never.next == .always)
  }

  private let live = Live(
    ask: LiveAsk(atMs: 0, content: .approval(.init(action: .command, choices: [ApprovalChoice(effect: .allowOnce, id: "a")], partial: false, subject: "npm test", tool: "Bash")), others: 0, request: "r", session: "s"),
    atMs: 0, lines: [LiveLine(agents: 0, folder: "atelier", kind: .claude, mood: .asking, name: "Accueil", session: "s", sinceMs: 0)], more: 0, server: "atelier", waiting: 1, working: 0)

  private func wake(_ extra: [String: Any] = [:]) -> Wake? {
    var info: [AnyHashable: Any] = ["aps": ["content-available": 1], "link": "a", "note": "ask", "sealed": "x"]
    for (key, value) in extra { info[key] = value }
    return Wake(info)
  }

  @Test func unReveilEcritLaQuestion() throws {
    let writing = try #require(wake()?.writing(live, about: nil, mode: .running, watching: nil, guarded: false))
    #expect(writing.id == "wake.a.r")
    #expect(writing.sound)
    #expect(writing.text.title == "Accueil")
    #expect(writing.text.body == "npm test")
    #expect(writing.text.kind == .approval)
    #expect(writing.text.urgent)
    #expect(writing.text.request == "r")
  }

  @Test func unReveilSeTaitQuandIlLeFaut() {
    #expect(wake(["silent": true])?.writing(live, about: nil, mode: .running, watching: nil, guarded: false)?.sound == false)
    #expect(wake()?.writing(live, about: nil, mode: .always, watching: nil, guarded: false) == nil)
    #expect(wake()?.writing(live, about: nil, mode: .running, watching: "a", guarded: false) == nil)
    #expect(wake()?.writing(live, about: nil, mode: .running, watching: nil, guarded: true)?.text.kind == .open)
    // Un envoi qu'iOS affiche déjà ne se réécrit pas.
    #expect(wake(["aps": ["alert": ["title": "t"]]]) == nil)
    #expect(Wake(["aps": ["content-available": 1], "link": "a", "settled": ["r"]]) == nil)
  }
}
