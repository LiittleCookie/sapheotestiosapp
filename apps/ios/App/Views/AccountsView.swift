import MerjaKit
import SwiftUI

/// Les comptes de ce serveur : ceux que Merja propose, et les dossiers repérés qu'il peut ajouter.
struct AccountsView: View {
  @Environment(AppModel.self) private var model
  @Environment(ServerStore.self) private var store
  @State private var renaming: Account?
  @State private var forgetting: Account?
  @State private var label = ""
  @State private var adding: String?

  var body: some View {
    List {
      Loaded(value: store.accounts, failure: store.failures[.accounts], retry: { await store.read(.accounts) }) { accounts in
        ForEach([ToolId.claude, .codex], id: \.self) { tool in
          let mine = accounts.accounts.filter { $0.tool == tool }
          if !mine.isEmpty { Section { ForEach(mine) { row($0) } } header: { SectionTitle(tool.name) } }
        }
        if accounts.accounts.isEmpty { Quiet(title: "Aucun compte", message: "Connectez Claude Code ou Codex depuis l’app Mac, dans Outils IA.").bare() }
        if !accounts.detected.isEmpty {
          Section { ForEach(accounts.detected, id: \.configDir) { found($0) } } header: { SectionTitle("Trouvés sur le serveur") } footer: { Note("La connexion d’un compte se fait depuis l’app Mac.") }
        }
      }
    }
    .page()
    .navigationTitle("Comptes").toolbarTitleDisplayMode(.inline)
    .refreshable { await store.read(.accounts) }
    .task { await store.read(.accounts) }
    .alert("Renommer le compte", isPresented: Binding { renaming != nil } set: { if !$0 { renaming = nil } }, presenting: renaming) { account in
      TextField("Nom", text: $label)
      Button("Annuler", role: .cancel) {}
      Button("Renommer") {
        let wanted = label.trimmingCharacters(in: .whitespacesAndNewlines)
        if !wanted.isEmpty { run { try await store.api.rename(account: account.id, to: wanted) } }
      }
    }
    .confirmationDialog("Oublier « \(forgetting?.shownName ?? "") » ?", isPresented: Binding { forgetting != nil } set: { if !$0 { forgetting = nil } }, titleVisibility: .visible, presenting: forgetting) { account in
      Button("Oublier ce compte", role: .destructive) { run { try await store.api.forget(account: account.id) } }
    } message: { _ in Text("Son dossier et sa connexion restent sur le serveur. Merja ne le propose plus.") }
  }

  private func row(_ account: Account) -> some View {
    HStack(spacing: 10) {
      VStack(alignment: .leading, spacing: 1) {
        Text(account.shownName)
        Text(about(account)).font(.caption).foregroundStyle(Ink.soft)
      }
      .frame(maxWidth: .infinity, alignment: .leading)
      .accessibilityElement(children: .combine)
      if store.can("accounts.rename") || account.canForget {
        Menu {
          if store.can("accounts.rename") { Button("Renommer", systemImage: "pencil") { (label, renaming) = (account.label, account) } }
          if account.canForget { Button("Oublier", systemImage: "trash", role: .destructive) { forgetting = account } }
        } label: { Image(systemName: "ellipsis").foregroundStyle(Ink.soft).frame(width: 44, height: 44).contentShape(.rect) }
          .buttonStyle(.plain).accessibilityLabel("Actions sur le compte \(account.shownName)")
      }
    }
    .rowCard()
  }

  private func found(_ folder: DetectedAccount) -> some View {
    HStack(spacing: 10) {
      VStack(alignment: .leading, spacing: 1) {
        Text(folder.label)
        Text("\(folder.tool.name), \(folder.configDir)").font(.caption).foregroundStyle(Ink.soft)
      }
      .frame(maxWidth: .infinity, alignment: .leading)
      .accessibilityElement(children: .combine)
      Button {
        adding = folder.configDir
        run {
          defer { adding = nil }
          try await store.api.add(account: folder.adoption)
        }
      } label: { if adding == folder.configDir { ProgressView() } else { Text("Ajouter") } }
        .buttonStyle(.bordered).disabled(adding != nil).accessibilityLabel("Ajouter le compte \(folder.label)")
    }
    .rowCard()
  }

  private func about(_ account: Account) -> String {
    let login = switch account.login {
    case .loggedIn: "Connecté"
    case .loggedOut: "Déconnecté"
    case .unknown: "Connexion inconnue"
    }
    return ([account.identity, account.plan?.capitalized].compactMap(\.self) + [login]).joined(separator: ", ")
  }

  private func run(_ action: @escaping () async throws -> Void) {
    Task {
      await model.attempt(action)
      await store.read(.accounts)
    }
  }
}
