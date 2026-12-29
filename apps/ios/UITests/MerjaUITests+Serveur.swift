import Network
import XCTest

extension MerjaUITests {
  /// L'accueil propose SSH. Ses refus se lisent, et le scanner reste à portée.
  func test91Ssh() {
    welcome()
    app.buttons["Relier un serveur"].tap()
    let go = app.buttons["Continuer"]
    expect(go, "le formulaire")
    XCTAssertFalse(go.isEnabled, "rien n'est rempli")
    settle()
    shoot("27 relier par SSH")
    app.textFields["Adresse"].tap()
    app.textFields["Adresse"].typeText("127.0.0.1:1")
    app.textFields["Utilisateur"].tap()
    app.textFields["Utilisateur"].typeText("leo")
    let keys = app.switches["Ce serveur n’accepte que les clés"].firstMatch
    if !keys.isHittable { app.swipeUp() }
    keys.switches.firstMatch.tap()
    expect(app.buttons["Copier la commande"], "la clé de cet iPhone s'ajoute à la main")
    if !go.isHittable { app.swipeUp() }
    go.tap()
    expect(find("Le serveur refuse la connexion SSH"), "le refus s'explique", within: 20)
    settle()
    shoot("27 SSH refusé")
  }

  /// Le serveur se présente de lui-même dans le scanner.
  func test90Decouverte() throws {
    guard let text = ProcessInfo.processInfo.environment["MERJA_LINK"], let host = URLComponents(string: text)?.queryItems?.first(where: { $0.name == "host" })?.value else { throw XCTSkip("Pas de faux agent") }
    welcome()
    app.buttons["Relier un serveur"].tap()
    let code = app.buttons["J’ai un code Merja"]
    if !code.waitForExistence(timeout: 5) || !code.isHittable { app.swipeUp() }
    code.tap()
    settle(2)
    shoot("28 recherche")
    let bell = NWConnection(host: NWEndpoint.Host(host), port: 7412, using: .tcp)
    bell.start(queue: .main)
    expect(find("Est-ce bien votre serveur"), "le serveur se présente", within: 20)
    settle()
    shoot("29 serveur trouvé")
    XCTAssertTrue(app.buttons["Oui, relier"].exists)
    app.buttons["Ce n’est pas lui"].tap()
    settle(2)
    XCTAssertFalse(app.buttons["Oui, relier"].exists, "écarté, il ne se rouvre pas seul")
    bell.cancel()
  }

  /// L'écran d'accueil, démonstration quittée.
  private func welcome() {
    app.launch()
    guard app.navigationBars.buttons["Réglages"].waitForExistence(timeout: 6) else { return }
    app.navigationBars.buttons["Réglages"].tap()
    expect(app.buttons["Quitter la démonstration"], "la démonstration se quitte")
    app.buttons["Quitter la démonstration"].tap()
  }

  /// Une version plus récente s'annonce au démarrage, une fois par jour si on la remet à plus tard.
  func test6Version() {
    app.launchEnvironment["MERJA_RELEASE"] = "9.0.0"
    app.launch()
    let news = app.alerts.firstMatch
    expect(news, "la version s'annonce")
    XCTAssertTrue(news.label.contains("9.0.0"))
    settle()
    shoot("35 nouvelle version")
    news.buttons["Plus tard"].tap()
    app.terminate()
    app.launch()
    XCTAssertFalse(news.waitForExistence(timeout: 5), "remise à plus tard")
    app.terminate()
    app.launchEnvironment["MERJA_RELEASE"] = "0.0.1"
    app.launch()
    XCTAssertFalse(news.waitForExistence(timeout: 5), "une version plus ancienne ne s'annonce pas")
  }

  /// La vraie liaison : TLS épinglé, code à usage unique, jeton, flux d'événements. L'app passe par ATS,
  /// ce que les tests du noyau ne font pas. En dernier, car l'app reste ensuite sur ce serveur.
  func test9Liaison() throws {
    guard let text = ProcessInfo.processInfo.environment["MERJA_LINK"], let link = URL(string: text) else { throw XCTSkip("Pas de faux agent") }
    app.launch()
    settle(2)
    app.open(link)
    let join = app.buttons["Relier"]
    expect(join, "le lien ouvre la confirmation", within: 20)
    settle()
    shoot("30 liaison")
    join.tap()
    let allow = home.buttons["Allow"]
    if allow.waitForExistence(timeout: 8) { allow.tap() }
    let server = find("Serveur d'essai, relié")
    if !server.waitForExistence(timeout: 15), app.buttons["Détail technique"].exists {
      app.buttons["Détail technique"].tap()
      settle()
    }
    expect(server, "le serveur répond", within: 2)
    settle(2)
    shoot("31 serveur relié")
    // Une app en développement, à travers le vrai certificat et un WebSocket par connexion.
    app.tabBars.buttons["Projets"].tap()
    app.cells.containing(NSPredicate(format: "label CONTAINS 'atelier-velo'")).firstMatch.tap()
    let site = app.buttons.matching(NSPredicate(format: "label CONTAINS '4321'")).firstMatch
    expect(site, "les apps du projet")
    site.tap()
    expect(app.webViews.staticTexts["Votre vélo, prêt samedi midi"], "la page du serveur", within: 20)
    settle()
    shoot("32 app du serveur")
    app.navigationBars.buttons["Fermer"].firstMatch.tap()
    settle()
    // Ici les widgets lisent le serveur eux-mêmes, avec le jeton du Trousseau partagé.
    try? gallery(81)
  }
}
