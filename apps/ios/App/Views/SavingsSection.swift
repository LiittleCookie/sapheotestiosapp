import MerjaKit
import SwiftUI

/// Les réglages du serveur qui font payer deux fois, et de quoi les retirer. Muette s'il n'y a rien à corriger.
struct SavingsSection: View {
  @Environment(ServerStore.self) private var store

  var body: some View {
    // Un agent plus récent peut en signaler d'autres, sans mots pour eux ici.
    let findings = (store.advice ?? []).filter { $0.kind != .unknown }
    if !findings.isEmpty { Section { ForEach(findings, id: \.id) { FindingRow(finding: $0).rowCard() } } header: { SectionTitle("Consommer moins") } }
  }
}

private struct FindingRow: View {
  @Environment(AppModel.self) private var model
  @Environment(ServerStore.self) private var store
  var finding: Finding
  @State private var isAsking = false

  var body: some View {
    let said = words(finding)
    VStack(alignment: .leading, spacing: 8) {
      VStack(alignment: .leading, spacing: 3) {
        Text(said.title).font(.body.weight(.semibold))
        Text(said.body).font(.subheadline).foregroundStyle(Ink.soft)
        if !finding.fixable, let setting { Text("Retirez \(setting) à la main, dans \(finding.path).").font(.subheadline).foregroundStyle(Ink.soft) }
      }
      .accessibilityElement(children: .combine)
      if finding.fixable { Button("Rétablir") { isAsking = true }.buttonStyle(.bordered) }
      if finding.kind == .longInstructions { Button("Demander à Claude") { model.sheet = .newSession(folder: finding.projectPath, draft: shortening) }.buttonStyle(.bordered) }
    }
    .padding(.vertical, 4)
    .confirmationDialog("Rétablir le réglage d’origine ?", isPresented: $isAsking, titleVisibility: .visible) {
      Button("Rétablir") {
        Task {
          await model.attempt { try await store.api.fix(finding.id) }
          await store.read(.advice)
        }
      }
      Button("Annuler", role: .cancel) {}
    } message: { Text("Le réglage \(setting ?? ""), dans \(finding.path), sera retiré. Les prochaines sessions en profiteront.") }
  }

  private var shortening: String {
    "Le fichier \(finding.path) dépasse 200 lignes et tu le relis à chaque conversation. Propose-moi une version plus courte qui garde toutes les règles utiles, et montre-moi ce que tu retires avant de modifier le fichier."
  }
  /// Le nom du réglage, sans la rubrique du fichier où il se trouve.
  private var setting: String? { finding.setting.map { $0.hasPrefix("env.") ? String($0.dropFirst(4)) : $0 } }

  private func words(_ finding: Finding) -> (title: String, body: String) {
    switch finding.kind {
    case .cacheOff: ("Le cache est coupé", "Vos agents relisent tout au plein tarif.")
    case .cacheShort: ("Le cache s’efface au bout de 5 minutes", "D’origine, Claude Code choisit la durée adaptée à votre compte.")
    case .toolsUpfront: ("Tous vos outils MCP sont décrits à chaque message", "D’origine, Claude Code ne les charge qu’en cas de besoin.")
    case .compactionOff: ("Les longues conversations ne sont plus résumées", "D’origine, Claude Code les résume avant qu’elles débordent.")
    default:
      (
        finding.projectPath.map { "Les consignes de \(Format.name(of: $0)) sont longues" } ?? "Vos consignes générales sont longues",
        "Elles comptent \(finding.lines.map { "\($0)" } ?? "beaucoup de") lignes, relues à chaque conversation. Claude Code conseille d’en garder moins de 200."
      )
    }
  }
}
