import MerjaKit
import MerjaSSH
import SwiftUI

/// Relier un serveur par SSH, sans Tailscale ni autre appareil.
struct ConnectView: View {
  @Environment(AppModel.self) private var model
  @Environment(\.dismiss) private var dismiss
  @State private var connector = Connector()
  @State private var isCopied = false
  @FocusState private var field: Field?

  private enum Field { case address, port, user, password }

  var body: some View {
    NavigationStack {
      Form {
        if let failure = connector.failure { Section { FailureView(failure: failure).bare(EdgeInsets()) } }
        switch connector.step {
        case .form: form
        case .identity(let print): identity(print)
        case .missing: missing
        case .working(let words):
          Section { HStack(spacing: 12) { ProgressView(); Text(words) }.accessibilityElement(children: .combine) }.listRowBackground(Ink.card)
        }
      }
      .page()
      .navigationTitle("Relier un serveur").toolbarTitleDisplayMode(.inline)
      .toolbar { ToolbarItem(placement: .cancellationAction) { Button("Fermer", systemImage: "xmark") { dismiss() }.disabled(connector.isWorking) } }
      .animation(.snappy, value: connector.step)
    }
    .interactiveDismissDisabled(connector.isWorking)
    .onDisappear { connector.leave() }
  }

  @ViewBuilder private var form: some View {
    @Bindable var connector = connector
    Section {
      TextField("Adresse", text: $connector.address, prompt: .hint("203.0.113.9 ou vps.exemple.fr"))
        .keyboardType(.URL).textContentType(.URL).focused($field, equals: .address).submitLabel(.next).onSubmit { field = .user }
      TextField("Utilisateur", text: $connector.user, prompt: .hint("Utilisateur"))
        .textContentType(.username).focused($field, equals: .user).submitLabel(.next).onSubmit { field = connector.usesKey ? nil : .password }
      LabeledContent("Port SSH") { TextField("Port SSH", text: $connector.port).keyboardType(.numberPad).multilineTextAlignment(.trailing).focused($field, equals: .port) }
      if !connector.usesKey {
        SecureField("Mot de passe", text: $connector.password, prompt: .hint("Mot de passe")).textContentType(.password).focused($field, equals: .password).submitLabel(.go).onSubmit { start() }
      }
    } footer: {
      Note(connector.usesKey ? "" : "Il sert une fois, pour déposer une clé propre à cet iPhone. Il n’est jamais enregistré.")
    }
    .textInputAutocapitalization(.never).autocorrectionDisabled().listRowBackground(Ink.card)

    Section {
      Toggle("Ce serveur n’accepte que les clés", isOn: $connector.usesKey).tint(Ink.action)
      if connector.usesKey {
        Text(connector.command).font(.caption.monospaced()).textSelection(.enabled).lineLimit(6)
        Button(isCopied ? "Commande copiée" : "Copier la commande", systemImage: isCopied ? "checkmark" : "doc.on.doc") {
          UIPasteboard.general.string = connector.command
          isCopied = true
        }
      }
    } footer: { if connector.usesKey { Note("Lancez cette commande sur le serveur, depuis un ordinateur déjà autorisé. Laissez cet écran ouvert, puis continuez.") } }
      .listRowBackground(Ink.card)

    Section {
      Button { start() } label: { Text("Continuer").frame(maxWidth: .infinity) }.listButton().disabled(!connector.isReady).bare(EdgeInsets())
      Button("J’ai un code Merja", systemImage: "qrcode.viewfinder") { model.sheet = .scanner }.frame(maxWidth: .infinity).bare()
    } footer: { Text(LocalizedStringKey(MerjaPage.notice)).foregroundStyle(Ink.soft).tint(Ink.accent) }
  }

  @ViewBuilder private func identity(_ print: String) -> some View {
    Section {
      VStack(alignment: .leading, spacing: 8) {
        Text("Est-ce bien votre serveur ?").font(.headline)
        Text(connector.place).font(.subheadline).foregroundStyle(Ink.soft)
        Text(print).font(.footnote.monospaced()).textSelection(.enabled)
      }
      .padding(.vertical, 4)
    } footer: { Note("Cette empreinte identifie le serveur. Pour la vérifier, comparez-la à celle de votre hébergeur, ou à celle que « ssh » affiche sur un ordinateur. Merja refusera ensuite toute autre identité.") }
      .listRowBackground(Ink.card)
    Section {
      Button { Task { await connector.accept() } } label: { Text("Oui, continuer").frame(maxWidth: .infinity) }.listButton().bare(EdgeInsets())
      Button("Ce n’est pas lui") { connector.reset() }.frame(maxWidth: .infinity).bare()
    }
  }

  @ViewBuilder private var missing: some View {
    Section {
      VStack(alignment: .leading, spacing: 8) {
        Text("L’agent Merja n’est pas installé").font(.headline)
        Text("C’est lui qui garde vos sessions ouvertes. Le serveur le télécharge depuis la version publiée sur GitHub, puis l’installe dans votre dossier, sans droits d’administrateur.").font(.subheadline).foregroundStyle(Ink.soft)
      }
      .padding(.vertical, 4)
      DisclosureGroup("Ce qui sera écrit") { ForEach(SSHSetup.steps, id: \.self) { Text($0).font(.caption.monospaced()).textSelection(.enabled) } }
    }
    .listRowBackground(Ink.card)
    Section {
      Button { Task { await connector.install() } } label: { Text("Installer").frame(maxWidth: .infinity) }.listButton().bare(EdgeInsets())
      Button("Annuler") { connector.reset() }.frame(maxWidth: .infinity).bare()
    }
  }

  private func start() {
    guard connector.isReady else { return }
    field = nil
    Task { await connector.start() }
  }
}
