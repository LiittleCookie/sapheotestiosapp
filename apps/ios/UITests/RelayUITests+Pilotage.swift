import XCTest

/// Choisir le compte, gérer les comptes, et suivre un agent lancé à la main dans un terminal.
extension RelayUITests {
  func test2Comptes() {
    openDemo()
    app.navigationBars.buttons["Nouvelle session"].tap()
    let advised = app.buttons.matching(NSPredicate(format: "label CONTAINS 'Atelier' AND label CONTAINS 'Conseillé'")).firstMatch
    for _ in 0..<4 where !(advised.waitForExistence(timeout: 2) && advised.isHittable) { app.swipeUp() }
    expect(advised, "le compte conseillé, avec sa raison")
    XCTAssertTrue(advised.isSelected, "il est présélectionné")
    settle()
    shoot("160 choisir le compte")
    let main = app.buttons.matching(NSPredicate(format: "label BEGINSWITH 'Principal'")).firstMatch
    for _ in 0..<3 where !(main.exists && main.isHittable) { app.swipeUp() }
    main.tap()
    settle()
    XCTAssertTrue(main.isSelected, "le choix fait reste")
    shoot("161 autre compte choisi")
  }

  func test2Visiteur() {
    openDemo()
    let cell = app.cells.containing(NSPredicate(format: "label CONTAINS 'Essai à la main'")).firstMatch
    for _ in 0..<6 where !(cell.exists && cell.isHittable) { app.swipeUp() }
    expect(cell, "l'agent lancé à la main")
    XCTAssertTrue(find("Claude Code, Atelier", in: cell).exists, "son outil et son compte")
    cell.tap()
    // Un terminal s'ouvre en terminal tant que rien n'a été choisi.
    let chat = app.navigationBars.buttons["Conversation"]
    expect(chat, "le bouton Conversation")
    settle(1.5)
    shoot("162 terminal avec un agent")
    chat.tap()
    expect(find("Rien d’anormal depuis ce matin"), "sa conversation")
    let field = app.textViews.firstMatch.exists ? app.textViews.firstMatch : app.textFields.firstMatch
    field.tap()
    field.typeText("Continue")
    app.buttons["Envoyer"].tap()
    let answer = app.buttons["Répondre dans le terminal"]
    expect(answer, "une demande qui ne se règle qu'au terminal", within: 30)
    XCTAssertFalse(app.buttons["Autoriser"].exists, "aucune réponse proposée ici")
    settle()
    shoot("163 demande pour le terminal")
    answer.tap()
    expect(app.navigationBars.buttons["Conversation"], "le terminal s'ouvre")
    settle()
    shoot("164 répondre dans le terminal")
  }

  func test96Comptes() {
    openDemo()
    app.navigationBars.buttons["Réglages"].tap()
    app.buttons["Comptes"].firstMatch.tap()
    let add = app.buttons["Ajouter le compte perso"]
    for _ in 0..<4 where !(add.waitForExistence(timeout: 2) && add.isHittable) { app.swipeUp() }
    expect(add, "un dossier repéré")
    shoot("165 comptes")
    add.tap()
    let actions = app.buttons["Actions sur le compte perso"]
    expect(actions, "le compte ajouté")
    for _ in 0..<4 where !actions.isHittable { app.swipeDown() }
    actions.tap()
    app.buttons["Renommer"].tap()
    let name = app.alerts.textFields.firstMatch
    expect(name, "le nom")
    name.tap()
    name.typeText(String(repeating: XCUIKeyboardKey.delete.rawValue, count: 12) + "Maison")
    app.alerts.buttons["Renommer"].tap()
    let renamed = app.buttons["Actions sur le compte Maison"]
    expect(renamed, "le compte renommé")
    shoot("166 compte renommé")
    renamed.tap()
    app.buttons["Oublier"].tap()
    expect(find("restent sur le serveur"), "la confirmation dit ce qui reste")
    shoot("167 oublier un compte")
    app.buttons["Oublier ce compte"].tap()
    XCTAssertTrue(renamed.waitForNonExistence(timeout: 12 * Self.patience), "le compte est oublié")
  }
}
