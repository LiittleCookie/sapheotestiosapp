import MerjaKit
import SwiftUI

/// La version de l'agent : celle qui tourne, celle qui est publiée, celle d'avant. Gardé par le serveur, pour qu'une
/// installation aille au bout même si l'écran se ferme.
@Observable final class AgentDesk {
  private(set) var versions: AgentVersions?
  private(set) var release: AgentRelease?
  private(set) var doing: AgentChange?
  private(set) var outcome: AgentOutcome?
  private(set) var failure: Failure?
  /// La version publiée a été demandée au moins une fois.
  private(set) var hasLooked = false
  @ObservationIgnored private let api: MerjaAPI

  init(_ api: MerjaAPI) { self.api = api }

  /// La version à installer, si l'agent en connaît une plus récente que lui.
  var available: String? { release?.updateAvailable == true ? release?.version : nil }

  /// `always` : au bout d'un changement, qui n'est pas encore refermé.
  func look(canFetch: Bool, canGoBack: Bool, always: Bool = false) async {
    guard always || doing == nil else { return }
    if canGoBack, let read = try? await api.agentVersions() { versions = read }
    guard canFetch else { return }
    if let read = try? await api.agentRelease() { release = read }
    hasLooked = true
  }

  func carry(_ change: AgentChange, then settled: @escaping () async -> Void) {
    guard doing == nil else { return }
    (doing, outcome, failure) = (change, nil, nil)
    Task {
      do {
        let outcome = try await api.carry(change)
        withAnimation { self.outcome = outcome }
        if case .done = outcome { Haptics.drop() } else { Haptics.failure() }
      } catch {
        withAnimation { failure = error as? Failure ?? .offline }
        Haptics.failure()
      }
      await settled()
      withAnimation { doing = nil }
    }
  }
}
