#if !os(watchOS)
import Foundation

/// L'agent de la démonstration : une version à installer, et celle d'avant à retrouver.
struct DemoAgent {
  static let published = "0.7.0"
  var version = "0.6.0"
  var previous: String?
  var installedAtMs: Int?
  var status = UpdateStatus(phase: .idle)

  func build(_ version: String) -> AgentBuild { AgentBuild(buildId: "demo\(version.filter(\.isNumber))", version: version) }
}

extension DemoServer {
  /// `nil` : la demande est pour le reste de la démonstration.
  func agentAnswer(_ request: WireRequest, _ path: [String]) throws -> Data? {
    switch (request.method, path) {
    case ("GET", ["health"]):
      var health = try load("health", Health.self)
      health.version = agent.version
      health.buildId = agent.build(agent.version).buildId
      return try answer(health)
    case ("GET", ["agent", "versions"]):
      return try answer(AgentVersions(current: agent.build(agent.version), installedAtMs: agent.installedAtMs, previous: agent.previous.map(agent.build)))
    case ("GET", ["agent", "release"]):
      return try answer(AgentRelease(checkedAtMs: now, updateAvailable: agent.version != DemoAgent.published, version: DemoAgent.published))
    case ("GET", ["agent", "update"]): return try answer(agent.status)
    case ("POST", ["agent", "release"]):
      guard agent.version != DemoAgent.published else { throw Failure("already_installed") }
      return try answer(restart(DemoAgent.published))
    case ("POST", ["agent", "rollback"]):
      guard let previous = agent.previous else { throw Failure("no_previous_version") }
      return try answer(restart(previous))
    default: return nil
    }
  }

  private func restart(_ version: String) -> UpdateStatus {
    agent.status = UpdateStatus(from: agent.version, phase: .restarting, to: version, updatedAtMs: now)
    announce(.update)
    _ = Task {
      try await Task.sleep(for: pace * 3)
      (agent.previous, agent.version, agent.installedAtMs) = (agent.version, version, now)
      agent.status.phase = .succeeded
      agent.status.updatedAtMs = now + 1
      announce(.update)
    }
    return agent.status
  }
}
#endif
