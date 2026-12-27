import Foundation
import Testing
@testable import MerjaKit

/// Un agent qui suit un scénario : chaque lecture de l'état en consomme une étape.
private actor Restarting: Wire {
  enum Step { case silence, state(UpdatePhase, Int) }
  private var steps: [Step]
  private let refusal: Failure?
  private(set) var asked: [String] = []

  init(_ steps: [Step], refusal: Failure? = nil) { (self.steps, self.refusal) = (steps, refusal) }

  func send(_ request: WireRequest) async throws -> Data {
    if request.method == "POST" {
      asked.append(request.path)
      if let refusal { throw refusal }
      return Data("{}".utf8)
    }
    let step = steps.count > 1 ? steps.removeFirst() : steps[0]
    guard case .state(let phase, let at) = step else { throw Failure.offline }
    return try JSONEncoder().encode(UpdateStatus(from: nil, phase: phase, reason: phase == .rolledBack ? "the new version stopped" : nil, to: nil, updatedAtMs: at))
  }
  func open(_ request: WireRequest) async throws -> any WireSocket { throw Failure.offline }
}

@Suite struct AgentChangeTests {
  private func carry(_ wire: Restarting, _ change: AgentChange = .install("0.7.0"), limit: Duration = .seconds(5)) async throws -> AgentOutcome {
    try await MerjaAPI(wire).carry(change, pause: .milliseconds(1), limit: limit)
  }

  @Test func theSilenceOfARestartIsNotAFailure() async throws {
    let wire = Restarting([.state(.succeeded, 1), .state(.restarting, 2), .silence, .silence, .state(.succeeded, 3)])
    #expect(try await carry(wire) == .done("0.7.0"))
    #expect(await wire.asked == ["/v1/agent/release"])
  }

  @Test func aVersionThatDoesNotHoldGivesThePreviousOneBack() async throws {
    let wire = Restarting([.state(.idle, 0), .state(.restarting, 2), .state(.rolledBack, 3)])
    #expect(try await carry(wire, .goBack("0.5.0")) == .restored(reason: "the new version stopped"))
    #expect(await wire.asked == ["/v1/agent/rollback"])
  }

  /// Le réseau tombe pendant le téléchargement : l'agent continue, le résultat précédent ne doit pas passer pour le nouveau.
  @Test func aLostAnswerIsStillFollowed() async throws {
    let wire = Restarting([.state(.succeeded, 1), .state(.succeeded, 1), .silence, .state(.restarting, 2), .state(.succeeded, 3)], refusal: .offline)
    #expect(try await carry(wire) == .done("0.7.0"))
  }

  @Test func aRefusalIsSaidAtOnce() async throws {
    let wire = Restarting([.state(.idle, 0)], refusal: Failure("signature_refused"))
    await #expect(throws: Failure("signature_refused")) { try await carry(wire) }
  }

  @Test func silenceWithoutEndIsSaidToo() async throws {
    let wire = Restarting([.state(.idle, 0), .silence])
    await #expect(throws: Failure("update_unknown")) { try await carry(wire, limit: .milliseconds(20)) }
  }

  @Test func theDemoGoesForwardAndBack() async throws {
    let api = MerjaAPI(DemoServer(folder: Fixtures.folder, pace: .zero))
    let first = try await api.health()
    #expect(first.capabilities.contains("agent.release"))
    let release = try await api.agentRelease()
    let version = try #require(release.version)
    #expect(release.updateAvailable == true && version != first.version)
    #expect(try await api.carry(.install(version), pause: .milliseconds(1)) == .done(version))
    #expect(try await api.health().version == version)
    #expect(try await api.agentRelease().updateAvailable == false)
    #expect(try await api.agentVersions().previous?.version == first.version)
    #expect(try await api.carry(.goBack(first.version), pause: .milliseconds(1)) == .done(first.version))
    #expect(try await api.health().version == first.version)
  }
}
