import MerjaKit
import SwiftUI

/// Les skills : celles que Merja conseille, celles d'une banque, et celles du serveur.
struct LibraryView: View {
  @Environment(ServerStore.self) private var store
  @State private var isOnMine = false
  @State private var library: Library?
  @State private var skills: Skills?
  @State private var failure: Failure?
  @State private var search = ""

  var body: some View {
    List {
      Picker("Skills à afficher", selection: $isOnMine) {
        Text("À découvrir").tag(false)
        Text("Installées").tag(true)
      }
      .pickerStyle(.segmented).bare()
      Loaded(value: library, failure: failure, retry: read) { library in if isOnMine { mine(library) } else { discover(library) } }
    }
    .page().navigationTitle("Skills").toolbarTitleDisplayMode(.inline)
    .searchable(text: $search, prompt: isOnMine ? "Chercher une skill" : "Chercher, ou coller une adresse GitHub")
    .textInputAutocapitalization(.never).autocorrectionDisabled()
    .refreshable { await read() }
    .task { await read() }
  }

  @ViewBuilder private func discover(_ library: Library) -> some View {
    if let source = BankAddress.source(search) {
      Section { NavigationLink { BankView(source: source, changed: read) } label: { named(source, "Voir les skills de ce dépôt GitHub") } }.listRowBackground(Ink.card)
    }
    if search.isEmpty { Text("Une skill apprend un savoir-faire à vos agents. Une fois installée, ils s’en servent d’eux-mêmes quand la tâche s’y prête.").font(.subheadline).foregroundStyle(Ink.soft).bare() }
    ForEach([PickTheme.interface, .method, .quality, .services], id: \.self) { theme in
      let picks = library.picks.filter { $0.theme == theme && matches($0.name, $0.summary) }
      if !picks.isEmpty {
        Section {
          ForEach(picks, id: \.path) { pick in
            NavigationLink { PickView(pick: pick, changed: read) } label: { named(pick.name, library.installed(pick.source, pick.path) == nil ? pick.summary : "Installée") }
          }
        } header: { SectionTitle(title(theme)) }.listRowBackground(Ink.card)
      }
    }
    let banks = library.banks.filter { matches($0.title, $0.summary) }
    if !banks.isEmpty {
      Section { ForEach(banks, id: \.source) { bank in NavigationLink { BankView(source: bank.source, title: bank.title, changed: read) } label: { named(bank.title, bank.summary) } } } header: { SectionTitle("Banques de skills") }
        .listRowBackground(Ink.card)
    }
  }

  @ViewBuilder private func mine(_ library: Library) -> some View {
    let own = library.installed.filter { matches($0.name, $0.source) }
    if own.isEmpty, search.isEmpty { Quiet(title: "Aucune skill installée depuis Merja", message: "Choisissez-en une dans « À découvrir ».").bare() }
    if !own.isEmpty {
      Section {
        ForEach(own, id: \.id) { skill in NavigationLink { BankSkillView(source: skill.source, commit: nil, path: skill.path, name: skill.name, changed: read) } label: { named(skill.name, "\(skill.source), pour \(Format.list(skill.tools.map(\.name)))") } }
      } header: { SectionTitle("Installées depuis Merja") }.listRowBackground(Ink.card)
    }
    let others = (skills?.skills ?? []).filter { skill in !library.installed.contains { one in one.folders.contains { skill.path.hasPrefix($0) } } && matches(skill.name, skill.description ?? "") }
    if !others.isEmpty {
      Section { ForEach(others, id: \.path) { skill in named(skill.name, skill.description ?? "Sans description") } } header: { SectionTitle("Vos autres skills", count: others.count) }.listRowBackground(Ink.card)
    }
  }

  private func matches(_ texts: String...) -> Bool { search.isEmpty || texts.contains { $0.localizedStandardContains(search) } }

  private func title(_ theme: PickTheme) -> String {
    switch theme {
    case .interface: "Pour de belles interfaces"
    case .method: "Pour bien mener un projet"
    case .quality: "Pour vérifier le travail"
    default: "Pour vos services et vos documents"
    }
  }

  private func read() async {
    do { (library, failure) = (try await store.api.library(), nil) } catch is CancellationError {} catch { failure = error as? Failure ?? .offline }
    if let read = try? await store.api.skills() { skills = read }
  }
}

private func named(_ name: String, _ detail: String) -> some View {
  VStack(alignment: .leading, spacing: 2) {
    Text(name).font(.body.weight(.semibold))
    Text(detail).font(.subheadline).foregroundStyle(Ink.soft).lineLimit(3)
  }
  .padding(.vertical, 2)
  .accessibilityElement(children: .combine)
}

/// Toutes les skills d'un dépôt GitHub. Le serveur va les lire : la première fois prend quelques secondes.
private struct BankView: View {
  @Environment(ServerStore.self) private var store
  var source: String
  var title: String?
  var changed: () async -> Void
  @State private var bank: BankContent?
  @State private var failure: Failure?
  @State private var search = ""

  var body: some View {
    List {
      Loaded(value: bank, failure: failure, retry: read) { bank in
        let found = bank.skills.filter { search.isEmpty || $0.name.localizedStandardContains(search) || ($0.description ?? "").localizedStandardContains(search) }
        if found.isEmpty { ContentUnavailableView.search(text: search).bare() } else {
          Section {
            ForEach(found, id: \.path) { skill in
              NavigationLink { BankSkillView(source: source, commit: bank.commit, path: skill.path, name: skill.name, changed: changed) } label: { named(skill.name, skill.description ?? "Sans description") }
            }
          } footer: { if bank.truncated { Note("Cette banque est très grande : seules les 400 premières skills sont affichées.") } }
            .listRowBackground(Ink.card)
        }
      }
    }
    .page().navigationTitle(title ?? source).toolbarTitleDisplayMode(.inline)
    .searchable(text: $search, prompt: "Chercher dans cette banque")
    .toolbar { if let page = URL(string: "https://github.com/\(source)") { Link(destination: page) { Label("Voir sur GitHub", systemImage: "safari") } } }
    .task { if bank == nil { await read() } }
  }

  private func read() async {
    do { (bank, failure) = (try await store.api.bank(source), nil) } catch is CancellationError {} catch { failure = error as? Failure ?? .offline }
  }
}

/// Une skill conseillée : sa version se lit dans sa banque.
private struct PickView: View {
  var pick: Pick
  var changed: () async -> Void
  var body: some View { BankSkillView(source: pick.source, commit: nil, path: pick.path, name: pick.name, changed: changed) }
}

/// Une skill, ce qu'elle ferait, et le bouton qui l'installe. Son contenu se lit, il ne s'exécute jamais.
private struct BankSkillView: View {
  @Environment(AppModel.self) private var model
  @Environment(ServerStore.self) private var store
  @Environment(\.dismiss) private var dismiss
  var source: String
  /// La version de la banque déjà lue ; sans elle, la banque est lue d'abord.
  var commit: String?
  var path: String
  var name: String
  var changed: () async -> Void
  @State private var skill: SkillPreview?
  @State private var installed: InstalledSkill?
  @State private var failure: Failure?
  @State private var tools: Set<ToolId> = []
  @State private var isWorking = false
  @State private var isDone = false
  @State private var isRemoving = false

  var body: some View {
    List {
      Loaded(value: skill, failure: failure, retry: read) { skill in
        Section {
          VStack(alignment: .leading, spacing: 6) {
            Text(skill.name).font(.title3.weight(.semibold))
            if let text = skill.description { Text(text).foregroundStyle(Ink.soft) }
          }
          .padding(.vertical, 4)
          LabeledContent("Dépôt", value: skill.source)
          LabeledContent("Licence", value: skill.license ?? "Non précisée")
        }.listRowBackground(Ink.card)
        if !skill.warnings.isEmpty {
          Section { ForEach(skill.warnings, id: \.self) { Text(words($0)) } } header: { SectionTitle("À savoir avant d’installer") }.listRowBackground(Ink.card)
        }
        install(skill)
        Section {
          DisclosureGroup("Lire la skill") { MarkdownView(text: Self.readable(skill.content), size: .small).padding(.vertical, 6) }
          DisclosureGroup(Format.plural(skill.files.count, "fichier", "fichiers")) {
            ForEach(skill.files, id: \.path) { file in LabeledContent(file.path, value: file.program ? "programme" : "").font(.footnote.monospaced()) }
          }
        } footer: { if skill.truncated { Note("Seul le début est affiché.") } }.listRowBackground(Ink.card)
      }
    }
    .page().navigationTitle(name).toolbarTitleDisplayMode(.inline)
    .task { if skill == nil { await read() } }
    .confirmationDialog(installed?.modified == true ? "Retirer \(name) et vos changements ?" : "Retirer \(name) ?", isPresented: $isRemoving, titleVisibility: .visible) {
      Button("Retirer", role: .destructive, action: remove)
    } message: { if installed?.modified == true { Text("Vous avez modifié cette skill depuis son installation. Vos changements seront perdus.") } }
  }

  @ViewBuilder private func install(_ skill: SkillPreview) -> some View {
    let isCurrent = installed.map { $0.tree == skill.tree && Set($0.tools) == tools && !$0.modified } ?? false
    Section {
      ForEach([ToolId.claude, .codex], id: \.self) { tool in
        Toggle(tool.name, isOn: Binding { tools.contains(tool) } set: { if $0 { tools.insert(tool) } else { tools.remove(tool) } }).tint(Ink.action)
      }
      if isCurrent { Label(isDone ? "Installée. Elle servira dès votre prochaine conversation." : "Installée et à jour", systemImage: "checkmark.circle.fill").foregroundStyle(Ink.ok) } else {
        Button { save(skill) } label: { ZStack { if isWorking { ProgressView() } else { Text(verb(skill)) } }.frame(maxWidth: .infinity) }
          .listButton().disabled(tools.isEmpty || isWorking).padding(.vertical, 4)
      }
      if installed != nil { Button("Retirer", role: .destructive) { isRemoving = true }.disabled(isWorking) }
    } header: { SectionTitle("Installer pour") } footer: {
      Note(installed?.modified == true ? "Vous avez modifié cette skill. La remplacer effacera vos changements." : "L’agent suivra ce que dit cette skill. Installez-la si vous faites confiance à son auteur.")
    }
    .listRowBackground(Ink.card)
  }

  private func verb(_ skill: SkillPreview) -> String {
    guard let installed else { return "Installer" }
    if installed.modified { return "Remplacer" }
    return installed.tree == skill.tree ? "Enregistrer" : "Mettre à jour"
  }

  private func words(_ warning: SkillWarning) -> String {
    switch warning {
    case .programs: "Elle contient des programmes que l’agent pourra lancer."
    case .runsOnLoad: "Elle lance des commandes dès que l’agent s’en sert."
    case .skipsPermission: "Elle autorise d’avance certaines actions, sans vous demander. Sa ligne « allowed-tools » dit lesquelles."
    case .hooks: "Elle ajoute des commandes qui se lancent toutes seules."
    case .unknown: "Elle demande une attention que cette version de Merja ne sait pas décrire."
    }
  }

  /// L'en-tête d'une skill n'est pas du texte à lire : il devient un bloc de code.
  private static func readable(_ content: String) -> String {
    guard content.hasPrefix("---\n"), let end = content.dropFirst(4).range(of: "\n---") else { return content }
    return "```\n\(content.dropFirst(4)[..<end.lowerBound])\n```\n\(content[end.upperBound...])"
  }

  private func read() async {
    failure = nil
    do {
      let version = if let commit { commit } else { try await store.api.bank(source).commit }
      let library = try await store.api.library()
      installed = library.installed(source, path)
      let had = Set((store.tools ?? []).filter(\.installed).map(\.id))
      tools = installed.map { Set($0.tools) } ?? (had.isEmpty ? [.claude] : had)
      skill = try await store.api.skill(source, commit: version, path: path)
    } catch is CancellationError {} catch { failure = error as? Failure ?? .offline }
  }

  private func save(_ skill: SkillPreview) {
    isWorking = true
    Task {
      defer { isWorking = false }
      let wanted = InstallSkill(commit: skill.commit, path: skill.path, replace: installed?.modified == true, source: skill.source, tools: [ToolId.claude, .codex].filter(tools.contains))
      guard await model.attempt({ try await store.api.install(wanted) }) != nil else { return }
      Haptics.drop()
      if let library = try? await store.api.library() { installed = library.installed(source, path) }
      withAnimation { isDone = true }
      await changed()
    }
  }

  private func remove() {
    guard let installed else { return }
    isWorking = true
    Task {
      defer { isWorking = false }
      guard await model.attempt({ try await store.api.remove(skill: installed.id, force: installed.modified) }) != nil else { return }
      await changed()
      dismiss()
    }
  }
}
