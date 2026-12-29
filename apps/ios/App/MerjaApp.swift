import MerjaKit
import SwiftUI

@main
struct MerjaApp: App {
  @UIApplicationDelegateAdaptor(AppDelegate.self) private var delegate
  @Environment(\.scenePhase) private var phase
  private let model = AppModel.shared

  var body: some Scene {
    WindowGroup {
      RootView()
        .environment(model)
        .tint(Ink.accent)
        .onOpenURL { model.receive($0) }
        .onReceive(NotificationCenter.default.publisher(for: Place.pendingName).receive(on: RunLoop.main)) { _ in model.takePending() }
    }
    .onChange(of: phase, initial: true) { _, phase in
      switch phase {
      case .active:
        Tunnels.back()
        model.store?.start()
        model.takePending()
        IslandKeeper.shared.foreground()
      case .background:
        IslandKeeper.shared.away()
        model.store?.stop()
        Tunnels.away()
        // Siri apprend les noms des sessions ouvertes.
        MerjaShortcuts.updateAppShortcutParameters()
        if Choice.isOn(LockChoice.key, default: false) { model.isLocked = true }
      default: break
      }
    }
  }
}
