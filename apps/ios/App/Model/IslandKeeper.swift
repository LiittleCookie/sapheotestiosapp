import MerjaKit
import SwiftUI
import UIKit
import UserNotifications
import WidgetKit

/// Tient l'activité en direct à jour : par l'app quand elle est ouverte, par le serveur le reste du temps.
/// C'est ici que le serveur apprend où joindre l'île de cet iPhone.
final class IslandKeeper {
  static let shared = IslandKeeper()

  private var last: [String: Live] = [:]
  private var ending: [String: Task<Void, Never>] = [:]
  private var watched: Set<String> = []
  private var alertToken: String?
  private var startToken: String?
  private var turn: Task<Void, Never>?
  private var inscription: Task<Void, Never>?
  /// Serveurs qui connaissent le choix en cours. Les autres l'apprennent à leur prochaine liaison.
  private var told: Set<String> = []
  /// Activités retirées d'un geste : l'app ne les relance pas d'elle-même avant le prochain retour au premier plan.
  private var swiped: Set<String> = []
  /// Activités à réécrire même si rien n'a changé, après un passage au premier plan.
  private var toRedraw: Set<String> = []
  private var wasAway = true
  private var allowedAlerts: Bool?

  /// La démonstration compte : son activité se garde comme une autre.
  private var known: Set<String> { Set(Vault.servers.map(\.id) + [Server.demo.id]) }

  /// À l'ouverture : suit les activités que le serveur a pu lancer pendant que l'app était fermée.
  func start() {
    Task {
      await Island.startTokens { token in
        self.startToken = token.hex
        await self.register()
      }
    }
    Task {
      await Island.newcomers { activity in
        self.watch(activity)
        Task { await self.tidy() }
      }
    }
    Task {
      await tidy()
      for activity in await Island.all() { watch(activity) }
    }
  }

  func received(alertToken token: Data) {
    alertToken = token.hex
    Task { await register() }
  }

  // MARK: Passages au premier plan

  func away() { wasAway = true }

  func foreground() {
    guard wasAway else { return }
    wasAway = false
    swiped = []
    toRedraw = known
    Task {
      await askAtFirstLaunch()
      await lookAtPermission()
      await tidy()
      await repair()
    }
  }

  private func tidy() async { await inTurn { await Island.tidy(self.known) } }

  /// Une activité qui ne s'ouvre pas reçoit l'état du moment, ou part si le serveur se tait.
  private func repair() async {
    for link in await Island.unreadable() {
      let live = try? await Access.api(link)?.live()
      await inTurn {
        if let live, Vault.seal(link) != nil { await Island.update(live, link) } else { await Island.end(link) }
      }
    }
  }

  /// Au tout premier lancement, sans attendre qu'un serveur soit relié.
  private func askAtFirstLaunch() async {
    let environment = ProcessInfo.processInfo.environment
    // Les essais ne demandent rien, sauf celui qui porte sur cette demande.
    if environment["MERJA_TRY"] != nil, environment["MERJA_ASK"] != "1" { return }
    guard NotifyMode.current != .never, await UNUserNotificationCenter.current().notificationSettings().authorizationStatus == .notDetermined else { return }
    _ = await AppDelegate.askPermission()
  }

  /// Le choix fait dans les réglages d'iOS a pu changer pendant que l'app était ailleurs.
  private func lookAtPermission() async {
    let settings = await UNUserNotificationCenter.current().notificationSettings()
    AppModel.shared.notificationsDenied = settings.authorizationStatus == .denied
    let allowed = Self.allows(settings.authorizationStatus)
    guard allowed != allowedAlerts else { return }
    allowedAlerts = allowed
    if allowed { UIApplication.shared.registerForRemoteNotifications() }
    await register()
  }

  private static func allows(_ status: UNAuthorizationStatus) -> Bool { status == .authorized || status == .provisional || status == .ephemeral }

  // MARK: Mode de notification

  /// La seule façon de changer de mode : réglages, icône de l'app, centre de contrôle. Hors ligne, le choix est
  /// gardé et le serveur l'apprend à la liaison suivante.
  func apply(_ mode: NotifyMode) async {
    mode.save()
    told = []
    offerShortcuts()
    ControlCenter.shared.reloadControls(ofKind: NotifyMode.control)
    if mode == .never { await hideAll() } else if let store = AppModel.shared.store, let live = store.live {
      toRedraw.insert(store.server.id)
      await show(live, store.server)
    }
    await register()
  }

  /// Les trois modes sous un appui long sur l'icône, celui en cours coché.
  func offerShortcuts() {
    let current = NotifyMode.current
    UIApplication.shared.shortcutItems = NotifyMode.allCases.map { mode in
      UIApplicationShortcutItem(
        type: "notify.\(mode.rawValue)", localizedTitle: mode.label, localizedSubtitle: nil,
        icon: UIApplicationShortcutIcon(systemImageName: mode == current ? "checkmark" : mode.symbol), userInfo: nil)
    }
  }

  /// Une liaison vient de se faire : ce serveur n'a peut-être pas encore le dernier choix.
  func linked(_ server: Server) async {
    guard !server.isDemo, !told.contains(server.id) else { return }
    await inLine { await self.tell(server) }
  }

  /// L'app, réveillée par le serveur, met à jour l'activité affichée.
  func woke(_ live: Live, _ link: String) async {
    guard Choice.isOn(Choice.island) else { return }
    await inTurn { await Island.update(live, link) }
    last[link] = live
  }

  // MARK: Affichage

  func show(_ live: Live, _ server: Server) async { await inTurn { await self.place(live, server) } }

  func hideAll() async { await inTurn { await Island.endAll() } }

  /// iOS répond quand il peut : sans file, deux états arrivés de près lanceraient deux îles.
  private func inTurn(_ work: @escaping () async -> Void) async {
    let before = turn
    let mine = Task {
      await before?.value
      await work()
    }
    turn = mine
    await mine.value
  }

  private func place(_ live: Live, _ server: Server) async {
    let link = server.id
    defer { last[link] = live }
    let redraw = toRedraw.remove(link) != nil
    guard NotifyMode.current != .never, Choice.isOn(Choice.island), await Island.isAllowed() else { return }
    let isShown = await Island.isShown(link)
    if live.isQuiet {
      guard isShown, ending[link] == nil else { return }
      await Island.update(live, link)
      // Le résultat reste lisible un moment, puis l'île se libère.
      ending[link] = Task {
        try? await Task.sleep(for: .seconds(90))
        guard !Task.isCancelled else { return }
        await inTurn {
          // Un agent a pu reprendre pendant que la fin attendait son tour.
          guard let quiet = self.last[link], quiet.isQuiet else { return }
          await Island.end(link, live: quiet, after: 4 * 60)
          self.ending[link] = nil
        }
      }
      return
    }
    ending[link]?.cancel()
    ending[link] = nil
    if isShown {
      if redraw || last[link].map({ $0.isSame(as: live) }) != true { await Island.update(live, link) }
    } else if UIApplication.shared.applicationState == .active, !swiped.contains(link) {
      // iOS ne laisse lancer une activité que depuis une app ouverte, ou par un envoi du serveur.
      await Island.begin(live, link, pushes: !server.isDemo && !Phone.isSimulator && Phone.pushEnvironment != nil)
    }
  }

  // MARK: Inscription auprès du serveur

  private func watch(_ activity: Island.Shown) {
    let link = activity.link
    guard link != Server.demo.id, watched.insert(activity.id).inserted else { return }
    let started = Format.ms(.now)
    Task {
      await Island.tokens(of: activity) { token in
        try? await Access.api(link)?.showing(PushActivity(startedAtMs: started, token: token.hex))
      }
    }
    Task {
      let fate = await Island.fate(of: activity)
      // Une autre activité a pu prendre la suite : ne pas l'effacer.
      guard fate != .unheard, await !Island.isShown(link) else { return }
      if fate == .swiped { swiped.insert(link) }
      try? await Access.api(link)?.showing(PushActivity(dismissed: fate == .swiped, startedAtMs: started))
    }
  }

  /// Dit à chaque serveur comment joindre cet iPhone, et pour quoi.
  func register() async {
    told = []
    await inLine {
      for server in Vault.servers { await self.tell(server) }
    }
    if let store = AppModel.shared.store { await store.read(.push) }
  }

  /// Une inscription à la fois : le dernier choix part en dernier.
  private func inLine(_ work: @escaping () async -> Void) async {
    let before = inscription
    let mine = Task {
      await before?.value
      await work()
    }
    inscription = mine
    await mine.value
  }

  private func tell(_ server: Server) async {
    guard let secrets = Vault.secrets(server.id), let api = Access.api(server) else { return }
    let mode = NotifyMode.current
    do {
      let known = mode == .never ? [] : try await api.health().capabilities
      var isComplete = true
      // Un serveur d'avant `push.when` ne distingue pas les modes.
      switch mode.inscription(supportsWhen: known.contains("push.when")) {
      case .unregister: try await api.unregister()
      case .register(let when):
        guard alertToken != nil || startToken != nil, let environment = Phone.pushEnvironment, let bundle = Bundle.main.bundleIdentifier else { return }
        // Un jeton existe même après un refus : l'agent croirait pouvoir sonner.
        let allowed = Self.allows(await UNUserNotificationCenter.current().notificationSettings().authorizationStatus)
        let areActivitiesAllowed = await Island.isAllowed()
        let preferences = PushPreferences(
          activity: Choice.isOn(Choice.island) && areActivitiesAllowed, asks: Choice.isOn(Choice.asks), done: Choice.isOn(Choice.done),
          limits: Choice.isOn(Choice.limits), when: when)
        var relay: PushRelay?
        if known.contains("push.relay"), RelayPermit.host != nil {
          let status = try await api.push()
          if status.key == nil {
            if status.last?.reason == "BadPermit" { RelayPermit.forget() }
            relay = await RelayPermit.relay()
            isComplete = relay != nil
          }
        }
        try await api.register(PushDevice(
          alertToken: allowed ? alertToken : nil, bundle: bundle, environment: environment, preferences: preferences, relay: relay, sealKey: secrets.sealKey,
          sounds: SoundSettings.current.push, startToken: startToken))
      }
      // Sans permis, la liaison suivante le redemande.
      if isComplete { told.insert(server.id) } else { told.remove(server.id) }
    } catch {
      told.remove(server.id)
    }
  }
}

nonisolated extension Data {
  var hex: String { map { String(format: "%02x", $0) }.joined() }
}

nonisolated extension Live {
  /// Rien de visible n'a changé : inutile de réveiller l'île.
  func isSame(as other: Live) -> Bool {
    var (one, two) = (self, other)
    (one.atMs, two.atMs) = (0, 0)
    return one == two
  }
}

/// Cet iPhone.
enum Phone {
  nonisolated static var isSimulator: Bool {
    #if targetEnvironment(simulator)
    true
    #else
    false
    #endif
  }

  /// Le service d'Apple qui correspond à la signature de cette copie. `nil` : signée sans droit aux envois.
  static let pushEnvironment = PushEnvironment.allowed(
    byProfile: Bundle.main.url(forResource: "embedded", withExtension: "mobileprovision").flatMap { try? Data(contentsOf: $0) })
}
