import XCTest

/// Ce qui demandait le Mac : installer un outil, connecter un compte, choisir une skill, ajouter un projet.
extension MerjaUITests {
  func test3Outils() {
    openSettings("Outils IA")
    expect(find("Claude Code"), "les outils")
    settle()
    shoot("40 outils")
    let captures = app.switches["Alléger les captures d’écran"]
    reveal(captures)
    expect(captures, "le réglage des captures")
    XCTAssertEqual(captures.value as? String, "1", "allégées par défaut")
    settle()
    shoot("168 captures allégées")
    let install = app.buttons["Installer Gemini CLI"]
    reveal(install)
    expect(install, "un assistant à installer")
    install.tap()
    expect(find("Installation en cours"), "l'installation se voit")
    expect(find("Autres assistants"), "l'assistant est installé", within: 20)
    settle()
    shoot("41 assistant installé")
  }

  func test3Connexion() {
    openSettings("Comptes")
    app.buttons["Ajouter un compte"].tap()
    app.buttons["Compte Codex"].tap()
    let field = app.alerts.textFields.firstMatch
    expect(field, "le nom du compte")
    field.typeText("Travail")
    app.alerts.buttons["Continuer"].tap()
    expect(find("DEMO-MERJA"), "le code à recopier", within: 20)
    XCTAssertTrue(app.buttons["Copier le code et ouvrir la page"].isEnabled, "la page s'ouvre d'un geste")
    settle()
    shoot("42 connexion d’un compte")
    // La connexion se termine dans le navigateur ; la démonstration attend Entrée.
    app.buttons["Plus de touches"].tap()
    tap({ app.buttons["Fermer ou ouvrir le clavier"].tap() }, "le clavier s'ouvre") { app.keyboards.firstMatch.exists }
    settle()
    app.typeText("\n")
    expect(find("Connexion réussie"), "la connexion aboutit", within: 20)
    settle()
    shoot("43 compte connecté")
    app.buttons["Terminer"].tap()
    expect(find("Travail"), "le compte est dans la liste")
  }

  func test3Skills() {
    openSettings("Skills")
    let pick = find("frontend-design")
    expect(pick, "les skills conseillées")
    settle()
    shoot("44 skills")
    let bank = find("Les skills des créateurs de Claude")
    reveal(bank)
    bank.tap()
    let skill = find("webapp-testing")
    reveal(skill)
    expect(skill, "la banque")
    skill.tap()
    expect(find("Elle contient des programmes"), "ce qu'il faut savoir avant")
    settle()
    shoot("45 skill à installer")
    let install = app.buttons["Installer"]
    reveal(install)
    install.tap()
    expect(find("Elle servira dès votre prochaine conversation"), "la skill est installée")
    settle()
    shoot("46 skill installée")
  }

  func test3Mcp() {
    openSettings("MCP et consignes")
    expect(find("agenda-atelier"), "les serveurs MCP")
    expect(app.buttons["Se connecter à documentation"], "un serveur à reconnecter", within: 20)
    settle()
    shoot("47 serveurs MCP")
    app.buttons["Consignes"].tap()
    let file = find("Pour tous vos projets")
    expect(file, "les consignes")
    file.tap()
    expect(find("Répondre en français"), "leur contenu")
    settle()
    shoot("48 consignes")
  }

  func test3Projet() {
    openDemo()
    app.tabBars.buttons["Projets"].tap()
    app.navigationBars.buttons["Ajouter un projet"].tap()
    app.buttons["Nouveau"].tap()
    let name = app.textFields["Nom du dossier"]
    expect(name, "le nom")
    name.tap()
    name.typeText("boutique")
    settle()
    shoot("49 nouveau projet")
    app.buttons["Créer"].tap()
    expect(app.navigationBars["boutique"], "le projet s'ouvre", within: 20)
  }

  private func openSettings(_ row: String) {
    openDemo()
    app.navigationBars.buttons["Réglages"].tap()
    settle()
    let link = app.buttons[row]
    reveal(link)
    expect(link, row)
    link.tap()
  }
}
