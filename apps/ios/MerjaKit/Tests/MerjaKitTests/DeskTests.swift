import Foundation
import Testing
@testable import MerjaKit

private actor Recorder: Wire {
  private(set) var last: WireRequest?
  func send(_ request: WireRequest) async throws -> Data {
    last = request
    return Data("{}".utf8)
  }
  func open(_ request: WireRequest) async throws -> any WireSocket { throw Failure.offline }
}

@Suite struct DeskTests {
  @Test func anAddressCutByANarrowTerminalIsWholeAgain() {
    let cut = """
    Ouvrez cette page :
    https://claude.ai/oa
    uth/authorize?code=1
    &state=abc
    Collez le code ici >
    """
    #expect(ScreenLink.last(in: cut, columns: 20)?.absoluteString == "https://claude.ai/oauth/authorize?code=1&state=abc")
  }

  @Test func whatFollowsAnAddressIsNotPartOfIt() {
    #expect(ScreenLink.last(in: "https://github.com/login/device\nsuite", columns: 80)?.absoluteString == "https://github.com/login/device")
    #expect(ScreenLink.last(in: "Voir https://exemple.fr/page. Puis", columns: 80)?.absoluteString == "https://exemple.fr/page")
    // La ligne va jusqu'au bord, mais l'adresse s'arrête avant.
    #expect(ScreenLink.last(in: "https://exemple.fr/a ok\nsuite", columns: 23)?.absoluteString == "https://exemple.fr/a")
    #expect(ScreenLink.last(in: "https://exemple.fr/un\nhttps://exemple.fr/deux", columns: 80)?.lastPathComponent == "deux")
    #expect(ScreenLink.last(in: "rien ici, ni https://", columns: 80) == nil)
  }

  @Test func aSentenceAfterAFullLineIsNotTheAddress() {
    #expect(ScreenLink.last(in: "https://exemple.fr/ab\nCollez le code", columns: 21)?.absoluteString == "https://exemple.fr/ab")
  }

  @Test func theOneTimeCodeIsFound() {
    #expect(ScreenLink.code(in: "2. Enter this one-time code\n   Q1NF-MVPIC\n\nContinue") == "Q1NF-MVPIC")
    #expect(ScreenLink.code(in: "! First copy your one-time code: 12AB-34CD") == "12AB-34CD")
    for text in ["2026-12-27", "https://exemple.fr/AAAA-BBBB-CCCC", "GPT-5", "ABCDE-FGHIJ", ""] { #expect(ScreenLink.code(in: text) == nil, "\(text)") }
  }

  @Test func aBankIsNamedByItsPageOrItsName() {
    for text in ["anthropics/skills", " https://github.com/anthropics/skills ", "github.com/anthropics/skills.git", "https://github.com/anthropics/skills/tree/main/pdf", "npx skills add anthropics/skills", "npx -y skills@latest add https://github.com/anthropics/skills --skill pdf", "git@github.com:anthropics/skills.git", "https://skills.sh/anthropics/skills/pdf"] {
      #expect(BankAddress.source(text) == "anthropics/skills", "\(text)")
    }
    for text in ["", "pdf", "belles interfaces", "https://exemple.fr/a/b", "a b/c", "a/..", "https://github.com/anthropics"] {
      #expect(BankAddress.source(text) == nil, "\(text)")
    }
  }

  @Test func eachActionGoesToItsOwnRoute() async throws {
    let wire = Recorder()
    let api = MerjaAPI(wire)
    _ = try? await api.run(.update, .tool(.claude), closing: true)
    #expect(await wire.last?.target == "/v1/tools/claude/update?close_sessions=true")
    _ = try? await api.run(.install, .assistant("gemini"))
    #expect(await wire.last?.target == "/v1/assistants/gemini/install")
    _ = try? await api.signIn(.account("claude-a/b"))
    #expect(await wire.last?.target == "/v1/accounts/claude-a%2Fb/login")
    _ = try? await api.signIn(.mcp(account: "c1", name: "agenda"))
    let sent = try #require(await wire.last)
    #expect(sent.target == "/v1/config/mcp/login")
    let body = try JSONSerialization.jsonObject(with: #require(sent.body)) as? [String: String]
    #expect(body == ["account_id": "c1", "name": "agenda"])
    try await api.remove(skill: "s1", force: false)
    #expect(await wire.last?.target == "/v1/library/installed/s1")
    try await api.remove(skill: "s1", force: true)
    #expect(await wire.last?.target == "/v1/library/installed/s1?force=true")
  }

  @Test func onlyTheAccountsOwnServersHaveAState() {
    func server(_ name: String, _ scope: Scope) -> McpServer {
      McpServer(accountId: "c1", envNames: [], headerNames: [], hiddenArgs: 0, name: name, scope: scope, sourcePath: "/x", tool: .claude, transport: .http)
    }
    let check = McpCheck(checking: false, servers: [
      McpHealth(accountId: "c1", name: "agenda", state: .needsLogin, tool: .claude), McpHealth(accountId: "c1", name: "courrier", state: .connected, tool: .claude),
    ])
    #expect(check.state(of: server("agenda", .user))?.state == .needsLogin)
    #expect(check.state(of: server("agenda", .project)) == nil)
    #expect(check.others(than: [server("agenda", .user)]).map(\.name) == ["courrier"])
  }

  // MARK: La démonstration

  private func demo() -> MerjaAPI { MerjaAPI(DemoServer(folder: Fixtures.folder, pace: .zero)) }

  private func finished(_ job: Job, _ api: MerjaAPI) async throws -> Job {
    for _ in 0..<200 {
      let now = try await api.job(job.id)
      if now.state != .running { return now }
      try await Task.sleep(for: .milliseconds(5))
    }
    return try await api.job(job.id)
  }

  @Test func anAssistantInstallsInTheDemo() async throws {
    let api = demo()
    let absent = try #require(try await api.assistants().first { !$0.installed })
    let job = try await api.run(.install, .assistant(absent.id))
    #expect(job.subject == absent.id && job.state == .running)
    #expect(try await finished(job, api).state == .succeeded)
    #expect(try await api.assistants().first { $0.id == absent.id }?.installed == true)
  }

  @Test func anAccountSignsInThroughItsTerminal() async throws {
    let api = demo()
    let known = try await api.accounts().accounts
    let made = try #require(try await api.create(account: AddAccount(label: "Travail", tool: .claude), besides: known))
    #expect(made.label == "Travail" && made.login == .loggedOut)
    let door = SignIn.account(made.id)
    #expect(try await !api.isSettled(door, former: made))
    let session = try await api.signIn(door)
    #expect(ScreenLink.last(in: try await api.screen(session.id))?.host() == "auth.example.com")
    let socket = try await api.terminal(session.id, columns: 60, rows: 32, epoch: nil, since: nil)
    try await socket.send(.data(Data("\r".utf8)))
    #expect(try await api.isSettled(door, former: made))
    // Un compte déjà connecté n'est renouvelé qu'à une échéance plus lointaine.
    let now = try #require(try await api.accounts().accounts.first { $0.id == made.id })
    #expect(try await !api.isSettled(door, former: now))
    try await api.close(session.id)
    #expect(try await !api.sessions().contains { $0.id == session.id })
  }

  @Test func anAddedCodexAccountShowsACodeToCopy() async throws {
    let api = demo()
    let known = try await api.accounts().accounts
    let made = try #require(try await api.create(account: AddAccount(label: "Travail", tool: .codex), besides: known))
    let session = try await api.signIn(.account(made.id))
    let screen = try await api.screen(session.id)
    #expect(ScreenLink.last(in: screen)?.path() == "/codex/device")
    #expect(ScreenLink.code(in: screen.text) == "DEMO-MERJA")
  }

  @Test func aProjectIsCreatedOrCloned() async throws {
    let api = demo()
    let root = try #require(try await api.roots().first)
    let made = try await api.create(project: CreateProject(name: "boutique", root: root))
    #expect(made.job == nil)
    #expect(try await api.project(made.projectId).name == "boutique")
    let cloned = try await api.create(project: CreateProject(cloneUrl: "https://github.com/demo/vitrine.git", root: root))
    _ = try await finished(#require(cloned.job), api)
    #expect(try await api.projects().map(\.name).contains("vitrine"))
    await #expect(throws: Failure.self) { try await api.create(project: CreateProject(name: "boutique", root: root)) }
  }

  @Test func aSkillIsReadInstalledAndRemoved() async throws {
    let api = demo()
    let bank = try await api.bank("anthropics/skills")
    let skill = try #require(bank.skills.first { $0.name == "webapp-testing" })
    let preview = try await api.skill(bank.source, commit: bank.commit, path: skill.path)
    #expect(preview.warnings.contains(.programs))
    #expect(try await api.library().installed(bank.source, skill.path) == nil)
    try await api.install(InstallSkill(commit: preview.commit, path: preview.path, source: preview.source, tools: [.claude]))
    let mine = try #require(try await api.library().installed(bank.source, skill.path))
    #expect(!mine.differs(from: skill))
    try await api.remove(skill: mine.id, force: false)
    #expect(try await api.library().installed(bank.source, skill.path) == nil)
  }

  @Test func theOtherSettingsAreReadable() async throws {
    let api = demo()
    let file = try #require(try await api.instructions().first)
    #expect(try await api.instructions(file.id).content.isEmpty == false)
    #expect(try await !api.mcpServers().servers.isEmpty)
    let advice = try await api.costly()
    let fixable = try #require(advice.first { $0.fixable })
    try await api.fix(fixable.id)
    #expect(try await api.costly().count == advice.count - 1)
    try await api.set(trustsFolders: true)
    #expect(try await api.trustsFolders())
    #expect(try await api.lightCaptures())
    try await api.set(lightCaptures: false)
    #expect(try await !api.lightCaptures())
    try await api.set(autoUpdate: false)
    #expect(try await !api.autoUpdate())
    #expect(try await api.needs().missing.isEmpty)
  }
}
