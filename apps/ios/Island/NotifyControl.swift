import AppIntents
import MerjaKit
import SwiftUI
import WidgetKit

/// Au centre de contrôle : le mode de notification en cours, et un appui pour passer au suivant.
struct NotifyControl: ControlWidget {
  var body: some ControlWidgetConfiguration {
    StaticControlConfiguration(kind: NotifyMode.control, provider: NotifyProvider()) { mode in
      ControlWidgetButton(action: NotifyModeIntent()) { Label(mode.label, systemImage: mode.symbol) }
    }
    .displayName("Notifications de Merja")
    .description("Toujours, app ouverte ou jamais.")
  }
}

private nonisolated struct NotifyProvider: ControlValueProvider {
  var previewValue: NotifyMode { .always }
  func currentValue() async throws -> NotifyMode { NotifyMode.current }
}
