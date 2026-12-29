import MerjaKit
import SwiftUI

extension EnvironmentValues {
  /// La liste et ce qu'elle ouvre sont côte à côte : iPhone Duo ouvert, dans les deux sens.
  @Entry var isSplit = false
  /// Cette page est la liste de gauche : ce qu'elle ouvre s'affiche à droite.
  @Entry var isAside = false
}

/// Un onglet. Sur un écran étroit, chaque page recouvre la liste. Quand la largeur et la hauteur le permettent toutes les
/// deux, la liste reste à gauche. Un grand iPhone couché est large mais bas : il garde une seule colonne.
///
/// Les deux formes lisent le même chemin dans `AppModel` : plier ou déplier l'iPhone garde la page affichée.
struct Stage<Root: View>: View {
  @Environment(AppModel.self) private var model
  @Environment(\.horizontalSizeClass) private var width
  @Environment(\.verticalSizeClass) private var height
  @State private var columns = NavigationSplitViewVisibility.all
  var tab: AppTab
  @ViewBuilder var root: Root

  private var path: [Route] { model.paths[tab] ?? [] }

  var body: some View {
    if width == .regular, height == .regular { split } else {
      NavigationStack(path: Binding { path } set: { model.paths[tab] = $0 }) {
        root.navigationDestination(for: Route.self) { Destination(route: $0) }
      }
    }
  }

  private var split: some View {
    NavigationSplitView(columnVisibility: $columns) {
      root.navigationSplitViewColumnWidth(min: 270, ideal: 320, max: 380).environment(\.isAside, true)
    } detail: {
      if let first = path.first {
        NavigationStack(path: Binding { Array(path.dropFirst()) } set: { model.paths[tab] = [first] + $0 }) {
          Destination(route: first).navigationDestination(for: Route.self) { Destination(route: $0) }
        }
        // Une autre session est un autre écran : rien de la précédente ne doit y rester.
        .id(first)
      } else { Idle(tab: tab) }
    }
    .navigationSplitViewStyle(.balanced)
    .environment(\.isSplit, true)
  }
}

/// Rien n'est encore ouvert à côté de la liste.
private struct Idle: View {
  var tab: AppTab

  var body: some View {
    VStack(spacing: 16) {
      DropMark(mood: .done, size: 56)
      Text(words).font(.headline).foregroundStyle(Ink.soft).multilineTextAlignment(.center)
    }
    .padding(24)
    .frame(maxWidth: .infinity, maxHeight: .infinity)
    .background(Ink.page)
  }

  private var words: String {
    switch tab {
    case .agents: "Choisissez une session"
    case .projects: "Choisissez un projet"
    case .pulls: "Choisissez une relecture"
    case .usage: ""
    }
  }
}

/// Une ligne qui ouvre une page. Dans la liste de gauche, elle change la page de droite ; partout ailleurs, elle s'empile.
struct RouteLink<Label: View>: View {
  @Environment(AppModel.self) private var model
  @Environment(\.isAside) private var isAside
  var route: Route
  var label: Label

  init(_ route: Route, @ViewBuilder label: () -> Label) { (self.route, self.label) = (route, label()) }

  var body: some View {
    if isAside {
      let isShown = model.paths[model.tab]?.first == route
      Button { model.paths[model.tab] = [route] } label: { label.frame(maxWidth: .infinity, alignment: .leading).contentShape(.rect) }
        .buttonStyle(.plain)
        .listRowBackground(isShown ? Ink.accent.opacity(0.16) : Ink.card).listRowSeparatorTint(.primary.opacity(0.08))
        .accessibilityAddTraits(isShown ? .isSelected : [])
    } else { NavigationLink(value: route) { label }.rowCard() }
  }
}

extension View {
  /// Une page ouverte prend tout l'écran. À côté de sa liste, les onglets restent là pour la quitter.
  func coversTabs() -> some View { modifier(CoversTabs()) }
}

private struct CoversTabs: ViewModifier {
  @Environment(\.isSplit) private var isSplit
  func body(content: Content) -> some View { content.toolbarVisibility(isSplit ? .automatic : .hidden, for: .tabBar) }
}
