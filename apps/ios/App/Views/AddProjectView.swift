import MerjaKit
import SwiftUI

/// Un projet de plus sur le serveur : copié depuis une adresse, ou neuf.
struct AddProjectView: View {
  private enum Way: Hashable { case clone, create }
  @Environment(ServerStore.self) private var store
  @Environment(\.dismiss) private var dismiss
  var open: (String) -> Void
  @State private var way = Way.clone
  @State private var address = ""
  @State private var name = ""
  @State private var roots: [String]?
  @State private var root = ""
  @State private var newRoot = "~/projets"
  @State private var failure: Failure?
  @State private var job: Job?
  @State private var isWorking = false

  var body: some View {
    NavigationStack {
      Form {
        if let roots {
          if roots.isEmpty { firstRoot } else { fields(roots) }
        } else if failure == nil { HStack { Spacer(); ProgressView(); Spacer() }.listRowBackground(Color.clear) }
        if let failure { FailureView(failure: failure).bare() }
        if let job, job.state == .failed { Section { JobTrouble(job: job) }.listRowBackground(Ink.card) }
      }
      .page()
      .disabled(isWorking)
      .navigationTitle("Ajouter un projet").toolbarTitleDisplayMode(.inline)
      .toolbar {
        ToolbarItem(placement: .cancellationAction) { Button("Fermer", systemImage: "xmark") { dismiss() } }
        ToolbarItem(placement: .confirmationAction) {
          if isWorking { ProgressView() } else { Button(way == .clone ? "Copier" : "Créer", action: add).disabled(root.isEmpty || (way == .clone ? address : name).trimmed.isEmpty) }
        }
      }
    }
    .task { await readRoots() }
  }

  @ViewBuilder private func fields(_ roots: [String]) -> some View {
    Section {
      Picker("Origine", selection: $way) {
        Text("Depuis une adresse").tag(Way.clone)
        Text("Nouveau").tag(Way.create)
      }
      .pickerStyle(.segmented).listRowInsets(EdgeInsets()).listRowBackground(Color.clear)
    }
    Section {
      if way == .clone {
        TextField("Adresse du dépôt", text: $address, prompt: .hint("https://github.com/nom/projet")).keyboardType(.URL).textContentType(.URL).accessibilityLabel("Adresse du dépôt")
      }
      TextField("Nom du dossier", text: $name, prompt: .hint(way == .clone ? "Nom du dossier, facultatif" : "Nom du projet")).accessibilityLabel("Nom du dossier")
      if roots.count > 1 { Picker("Emplacement", selection: $root) { ForEach(roots, id: \.self) { Text($0).tag($0) } } } else { LabeledContent("Emplacement", value: root) }
    } footer: {
      Note(way == .clone ? "Pour un dépôt privé, connectez d’abord GitHub dans l’onglet Relectures." : "Un dossier vide, suivi par Git.")
    }
    .textInputAutocapitalization(.never).autocorrectionDisabled()
    .listRowBackground(Ink.card)
  }

  private var firstRoot: some View {
    Section {
      TextField("Dossier", text: $newRoot).textInputAutocapitalization(.never).autocorrectionDisabled()
      Button("Utiliser ce dossier") {
        Task {
          await run {
            let kept = try await store.api.set(roots: [newRoot.trimmed])
            (roots, root) = (kept, kept.first ?? "")
          }
        }
      }
    } header: { SectionTitle("Où sont vos projets ?") } footer: { Note("Merja y range les nouveaux projets et cherche ceux qui existent déjà.") }
      .listRowBackground(Ink.card)
  }

  private func readRoots() async {
    await run {
      let kept = try await store.api.roots()
      (roots, root) = (kept, root.isEmpty ? kept.first ?? "" : root)
    }
  }

  private func add() {
    Task {
      isWorking = true
      defer { isWorking = false }
      await run {
        let wanted = CreateProject(cloneUrl: way == .clone ? address.trimmed : nil, name: name.trimmed.isEmpty ? nil : name.trimmed, root: root)
        let made = try await store.api.create(project: wanted)
        if let begun = made.job {
          job = begun
          let ended = await store.track(begun)
          job = ended
          guard ended.state == .succeeded else { return Haptics.failure() }
        }
        await store.read(.projects)
        Haptics.drop()
        dismiss()
        open(made.projectId)
      }
    }
  }

  private func run(_ action: () async throws -> Void) async {
    failure = nil
    do { try await action() } catch is CancellationError {} catch {
      failure = error as? Failure ?? .offline
      Haptics.failure()
    }
  }
}

private extension String {
  var trimmed: String { trimmingCharacters(in: .whitespacesAndNewlines) }
}
