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
  @State private var door: SignInRequest?
  @State private var creating: ToolId?

  var body: some View {
    List {
      Loaded(value: store.accounts, failure: store.failures[.accounts], retry: { await store.read(.accounts) }) { accounts in
        ForEach([ToolId.claude, .codex], id: \.self) { tool in
          let mine = accounts.accounts.filter { $0.tool == tool }
          if !mine.isEmpty { Section { ForEach(mine) { row($0) } } header: { SectionTitle(tool.name) } }
        }
        if accounts.accounts.isEmpty { Quiet(title: "Aucun compte", message: "Installez Claude Code ou Codex dans Outils IA, puis connectez votre compte ici.").bare() }
        if !accounts.detected.isEmpty {
          Section { ForEach(accounts.detected, id: \.configDir) { found($0) } } header: { SectionTitle("Trouvés sur le serveur") }
        }
      }
    }
    .page()
    .navigationTitle("Comptes").toolbarTitleDisplayMode(.inline)
    .toolbar {
      Menu("Ajouter un compte", systemImage: "plus") {
        ForEach([ToolId.claude, .codex], id: \.self) { tool in Button("Compte \(tool.name)") { (label, creating) = ("", tool) } }
      }
    }
    .refreshable { await store.read(.accounts) }
    .signIn($door, store: store) {
      await store.read(.accounts)
      await store.read(.usage)
    }
    .alert("Ajouter un compte \(creating?.name ?? "")", isPresented: Binding { creating != nil } set: { if !$0 { creating = nil } }, presenting: creating) { tool in
      TextField("Nom, par exemple Travail", text: $label)
      Button("Annuler", role: .cancel) {}
      Button("Continuer") { create(tool) }
    } message: { _ in Text("Pour le reconnaître dans Merja. Chaque compte garde ses propres réglages.") }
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
      if account.login == .loggedOut || endsSoon(account) {
        Button(account.login == .loggedOut ? "Se connecter" : "Renouveler") { door = .account(account) }.buttonStyle(.bordered)
          .accessibilityLabel("\(account.login == .loggedOut ? "Connecter" : "Renouveler") le compte \(account.shownName)")
      }
      Menu {
        Button("Se connecter de nouveau", systemImage: "person.badge.key") { door = .account(account) }
        if store.can("accounts.rename") { Button("Renommer", systemImage: "pencil") { (label, renaming) = (account.label, account) } }
        if account.canForget { Button("Oublier", systemImage: "trash", role: .destructive) { forgetting = account } }
      } label: { Image(systemName: "ellipsis").foregroundStyle(Ink.soft).frame(width: 44, height: 44).contentShape(.rect) }
        .buttonStyle(.plain).accessibilityLabel("Actions sur le compte \(account.shownName)")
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
    if endsSoon(account), let end = account.loginExpiresAtMs { return "La connexion expire \(Format.when(ms: end))" }
    return ([account.identity, account.plan?.capitalized].compactMap(\.self) + [login]).joined(separator: ", ")
  }

  /// Claude Code prévient lui aussi pendant les trois derniers jours.
  private func endsSoon(_ account: Account) -> Bool {
    guard account.login == .loggedIn, let end = account.loginExpiresAtMs else { return false }
    return end - Format.ms(.now) < 3 * 86_400_000
  }

  /// Créé, le compte se connecte dans la foulée.
  private func create(_ tool: ToolId) {
    let wanted = label.trimmingCharacters(in: .whitespacesAndNewlines)
    guard !wanted.isEmpty else { return }
    Task {
      let known = store.accounts?.accounts ?? []
      let made = await model.attempt { try await store.api.create(account: AddAccount(label: wanted, tool: tool), besides: known) }
      await store.read(.accounts)
      if let account = made ?? nil { door = .account(account) }
    }
  }

  private func run(_ action: @escaping () async throws -> Void) {
    Task {
      await model.attempt(action)
      await store.read(.accounts)
    }
  }
}
