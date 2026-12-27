import Foundation
import Testing
@testable import MerjaKit

/// Les noms donnés aux worktrees : lequel vaut pour un dossier ou une session, ce qui part vers l'agent,
/// et ce que l'île, la montre et Siri en lisent.
@Suite struct WorktreeNamesTests {
  private func tree(_ path: String, _ name: String? = nil, main: Bool = false, note: String? = nil, sessions: [String] = []) -> WorktreeDetail {
    WorktreeDetail(main: main, path: path, name: name, note: note, sessions: sessions)
  }

  private func session(_ id: String, _ cwd: String) -> Session {
    Session(
      accountId: nil, agent: nil, agents: [], assistant: nil, cols: 80, conversationId: nil, createdAtMs: 0, cwd: cwd, foreground: nil, id: id,
      kind: .claude, lastActivityMs: nil, lead: nil, limited: false, name: id, projectPath: nil, queueHold: nil, queued: 0, rows: 24, state: .running,
      team: false, title: nil, viewers: 0, waiting: false, working: false)
  }

  @Test func theDeepestWorktreeHoldingAFolderWins() {
    let names = WorktreeNames(["p": [tree("/a", "Racine", main: true), tree("/a/b", "Vitrine")]])
    #expect(names.name(at: "/a/b") == "Vitrine")
    #expect(names.name(at: "/a/b/src") == "Vitrine")
    // `/a/b` ne contient pas `/a/bc`.
    #expect(names.name(at: "/a/bc") == "Racine")
    #expect(WorktreeNames(["p": [tree("/a/b", "Vitrine")]]).name(at: "/a/bc") == nil)
    // Sans nom choisi, le worktree le plus profond n'emprunte pas celui qui l'entoure.
    #expect(WorktreeNames(["p": [tree("/a", "Racine"), tree("/a/b")]]).name(at: "/a/b") == nil)
  }

  @Test func theAgentLinksASessionEvenThroughASymlink() {
    let names = WorktreeNames(["p": [tree("/projet", "Principal", main: true), tree("/copies/tarifs", "Tarifs", sessions: ["s1"])]])
    #expect(names.name(of: session("s1", "/lien/tarifs")) == "Tarifs")
    #expect(names.name(of: session("s1", "/projet")) == "Tarifs")
    #expect(names.name(of: session("s2", "/projet/src")) == "Principal")
    #expect(names.name(of: session("s3", "/ailleurs")) == nil)
  }

  @Test func liveLinesTakeTheNameAsLongAsTheAgentWould() throws {
    let long = String(repeating: "é", count: 40)
    let names = WorktreeNames(["p": [tree("/c/un", long, sessions: ["s1"]), tree("/c/deux", sessions: ["s2"])]])
    func line(_ id: String, _ folder: String) -> LiveLine {
      LiveLine(agents: 0, folder: folder, kind: .claude, mood: .working, name: id, session: id, sinceMs: 0)
    }
    let live = Live(atMs: 0, lines: [line("s1", "un"), line("s2", "deux"), line("s3", "trois")], more: 0, server: "atelier", waiting: 0, working: 3)
    // 60 octets, comme `NAME_LIMIT` : trente « é ».
    #expect(live.naming(names.folders([])).lines.map(\.folder) == [String(repeating: "é", count: 30), "deux", "trois"])
    // Une session que l'agent n'a pas encore rattachée l'est par son dossier.
    #expect(names.folders([session("s3", "/c/un")])["s3"] == String(repeating: "é", count: 30))
    #expect(live.naming(WorktreeNames().folders([])) == live)
    #expect(WorktreeNames.cut("a" + long).utf8.count == 59)
  }

  @Test func theRequestCarriesThePathAndBothFields() async throws {
    let wire = Recorder()
    try await MerjaAPI(wire).label("projet a", "/copies/été + 1", WorktreeLabel(name: "Vitrine", note: "À relire"))
    let sent = try #require(await wire.last)
    #expect(sent.method == "PUT")
    #expect(sent.target == "/v1/projects/projet%20a/worktrees/label?path=/copies/%C3%A9t%C3%A9%20%2B%201")
    #expect(try MerjaAPI.decode(WorktreeLabel.self, from: try #require(sent.body)) == WorktreeLabel(name: "Vitrine", note: "À relire"))
  }

  @Test func theAutomaticNameKeepsTheNote() {
    #expect(tree("/c", "Vitrine", note: "À relire").automaticLabel == WorktreeLabel(name: nil, note: "À relire"))
  }

  @Test func anUntouchedFieldFollowsWhatChangedElsewhere() {
    let opened = WorktreeLabel(name: "Vitrine", note: "Avant")
    let current = WorktreeLabel(name: "Boutique", note: "Après")
    func sent(_ name: String, _ note: String) -> WorktreeLabel { .edited(name: name, note: note, opened: opened, current: current) }
    #expect(sent("Vitrine", "Avant") == current)
    #expect(sent("Atelier", "Avant") == WorktreeLabel(name: "Atelier", note: "Après"))
    #expect(sent("  ", "Ma note\n") == WorktreeLabel(name: nil, note: "Ma note"))
    #expect(WorktreeLabel.edited(name: "", note: "", opened: WorktreeLabel(), current: current) == current)
  }

  @Test func theDemoNamesACopyAndGivesTheAutomaticNameBack() async throws {
    let api = MerjaAPI(DemoServer(folder: Fixtures.folder, pace: .zero))
    #expect(try await api.health().capabilities.contains("projects.labels"))
    let project = "projet-atelier-velo"
    func names() async throws -> WorktreeNames { WorktreeNames([project: try await api.worktrees(project).worktrees]) }
    var found = try await names()
    #expect(found.projects[project]?.allSatisfy { $0.name == nil && $0.note == nil } == true)
    let copy = try #require(found.projects[project]?.first { !$0.main })
    let inside = try #require(try await api.sessions().first { $0.cwd == copy.path })

    try await api.label(project, copy.path, WorktreeLabel(name: "Vitrine d’hiver", note: "À relire"))
    found = try await names()
    #expect(found.name(of: inside) == "Vitrine d’hiver")
    #expect(try await api.live().lines.first { $0.session == inside.id }?.folder == "Vitrine d’hiver")

    try await api.label(project, copy.path, try #require(found.detail(project, copy.path)).automaticLabel)
    found = try await names()
    #expect(found.name(of: inside) == nil)
    #expect(found.detail(project, copy.path)?.note == "À relire")

    // Une copie ouverte pendant la visite est là, avec sa session ; retirée, elle n'y est plus.
    let opened = try await api.create(CreateSession(copy: NewCopy(name: "Tarifs"), cwd: copy.path.replacingOccurrences(of: "copies/entretien-hiver", with: "projets/atelier-velo"), kind: .claude))
    let made = try #require(try await names().worktree(of: opened))
    #expect(made.path == opened.cwd && made.sessions == [opened.id])
    try await api.close(opened.id)
    _ = try await api.removeCopy(project, made.path)
    #expect(try await names().detail(project, made.path) == nil)

    await #expect(throws: Failure("copy_not_found")) { try await api.label(project, "/nulle/part", WorktreeLabel(name: "x")) }
  }

  @Test func theCarAndTheWristSayTheName() async throws {
    var idle = session("s1", "/copies/tarifs")
    idle.name = "Tarifs d’été"
    let list = Car.list(locked: false, hasServer: true, sessions: [idle], failure: nil, folders: ["s1": "Vitrine"])
    guard case .conversations(let lines) = list else { Issue.record("pas de liste"); return }
    #expect(lines.map(\.detail) == ["Vitrine"])

    let api = MerjaAPI(DemoServer(folder: Fixtures.folder, pace: .zero))
    // La montre : l'état en cours de l'agent d'abord, le nom connu pour une session qu'il n'y met pas.
    let busy = Set(try await api.live().lines.map(\.session))
    let shown = try await WristState.read(api, server: "demo", guarded: false).sessions
    let resting = try #require(shown.first { !busy.contains($0.id) })
    let working = try #require(shown.first { busy.contains($0.id) })
    let named = try await WristState.read(api, server: "demo", guarded: false, folders: [resting.id: "Vitrine", working.id: "Périmé"])
    #expect(named.sessions.first { $0.id == resting.id }?.folder == "Vitrine")
    #expect(named.sessions.first { $0.id == working.id }?.folder == working.folder)
  }
}

private actor Recorder: Wire {
  private(set) var last: WireRequest?
  func send(_ request: WireRequest) async throws -> Data {
    last = request
    return Data()
  }
  func open(_ request: WireRequest) async throws -> any WireSocket { throw Failure("offline") }
}
