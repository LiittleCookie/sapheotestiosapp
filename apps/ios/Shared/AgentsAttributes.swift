import ActivityKit
import Foundation
import RelayKit

/// L'activité en direct d'un serveur : une seule pour tous ses agents. L'agent la nomme dans ses envois
/// (`attributes-type`), son nom et ses champs font donc partie du contrat.
nonisolated struct AgentsAttributes: ActivityAttributes {
  struct ContentState: Codable, Hashable {
    /// Appareil dont la clé ouvre ce contenu.
    var link: String
    /// Secondes depuis 1970.
    var at: Int
    /// `Live` chiffré : Apple le transporte sans pouvoir le lire.
    var sealed: String
    /// Ce que devient une réponse donnée depuis l'île. Jamais envoyé par l'agent.
    var reply: Reply?
  }

  enum Reply: Codable, Hashable {
    case sending(String)
    case failed(String)
  }

  var link: String
}

nonisolated extension AgentsAttributes.ContentState {
  init?(_ live: Live, link: String, reply: AgentsAttributes.Reply? = nil) {
    guard let sealed = try? Vault.seal(link)?.close(live) else { return nil }
    self.init(link: link, at: live.atMs / 1000, sealed: sealed, reply: reply)
  }

  var live: Live? { try? Vault.seal(link)?.open(sealed) }
}

/// L'activité affichée par le système, vue de l'app. ActivityKit interroge iOS et attend sa réponse, même pour
/// s'abonner : jusqu'à trente-neuf secondes mesurées sur une machine chargée. Tout passe donc par ici, hors du
/// fil qui dessine l'écran.
nonisolated enum Island {
  /// Au-delà, l'état affiché se présente comme ancien.
  static let staleAfter: TimeInterval = 12 * 60

  static func content(_ live: Live, _ link: String, reply: AgentsAttributes.Reply? = nil) -> ActivityContent<AgentsAttributes.ContentState>? {
    AgentsAttributes.ContentState(live, link: link, reply: reply).map {
      ActivityContent(state: $0, staleDate: .now.addingTimeInterval(staleAfter), relevanceScore: live.waiting > 0 ? 100 : 50)
    }
  }

  /// En essai, un appel depuis le fil principal arrête l'app : tous les parcours échouent.
  private static func leaveMain() { assert(!Thread.isMainThread, "ActivityKit fait attendre l'écran") }

  private static func system() -> [Activity<AgentsAttributes>] {
    leaveMain()
    return Activity<AgentsAttributes>.activities
  }

  private static func activities(_ link: String) -> [Activity<AgentsAttributes>] {
    system().filter { $0.attributes.link == link && ($0.activityState == .active || $0.activityState == .stale) }
  }

  private static func allowed() -> Bool {
    leaveMain()
    return ActivityAuthorizationInfo().areActivitiesEnabled
  }

  private static func request(_ content: ActivityContent<AgentsAttributes.ContentState>, _ link: String, pushes: Bool) {
    leaveMain()
    _ = try? Activity.request(attributes: AgentsAttributes(link: link), content: content, pushType: pushes ? .token : nil)
  }

  @concurrent static func isAllowed() async -> Bool { allowed() }
  @concurrent static func isShown(_ link: String) async -> Bool { !activities(link).isEmpty }
  @concurrent static func all() async -> [Activity<AgentsAttributes>] { system() }

  @concurrent static func startTokens(_ heard: @MainActor @Sendable (Data) async -> Void) async {
    leaveMain()
    for await token in Activity<AgentsAttributes>.pushToStartTokenUpdates { await heard(token) }
  }

  @concurrent static func newcomers(_ found: @MainActor @Sendable (Activity<AgentsAttributes>) -> Void) async {
    leaveMain()
    for await activity in Activity<AgentsAttributes>.activityUpdates { await found(activity) }
  }

  @concurrent static func tokens(of activity: Activity<AgentsAttributes>, _ heard: @MainActor @Sendable (Data) async -> Void) async {
    leaveMain()
    for await token in activity.pushTokenUpdates { await heard(token) }
  }

  /// Vrai quand l'activité s'est terminée, faux si iOS cesse d'en parler.
  @concurrent static func hasEnded(_ activity: Activity<AgentsAttributes>) async -> Bool {
    leaveMain()
    for await state in activity.activityStateUpdates where state == .ended || state == .dismissed { return true }
    return false
  }

  @concurrent static func begin(_ live: Live, _ link: String, pushes: Bool) async {
    if let content = content(live, link) { request(content, link, pushes: pushes) }
  }

  @concurrent static func update(_ live: Live, _ link: String, reply: AgentsAttributes.Reply? = nil) async {
    guard let content = content(live, link, reply: reply) else { return }
    for activity in activities(link) { await activity.update(content) }
  }

  /// Annote l'état affiché, sans attendre le serveur.
  @concurrent static func note(_ reply: AgentsAttributes.Reply?, _ link: String) async {
    for activity in activities(link) {
      var state = activity.content.state
      state.reply = reply
      await activity.update(ActivityContent(state: state, staleDate: activity.content.staleDate, relevanceScore: 100))
    }
  }

  @concurrent static func end(_ link: String, live: Live? = nil, after: TimeInterval = 0) async {
    for activity in activities(link) {
      await activity.end(live.flatMap { content($0, link) }, dismissalPolicy: after == 0 ? .immediate : .after(.now.addingTimeInterval(after)))
    }
  }

  @concurrent static func endAll() async {
    for activity in system() { await activity.end(nil, dismissalPolicy: .immediate) }
  }
}
