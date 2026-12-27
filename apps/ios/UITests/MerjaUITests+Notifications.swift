import XCTest

extension MerjaUITests {
  /// Au tout premier lancement, iOS demande l'autorisation des notifications, sans attendre un serveur. Passe en
  /// tête de son groupe : une fois la réponse donnée, la question ne revient plus.
  func test3Autorisation() {
    app.launchEnvironment["MERJA_ASK"] = "1"
    app.launch()
    // Les mots sont ceux du simulateur, en anglais.
    let allow = home.buttons["Allow"]
    expect(allow, "la demande d’autorisation au premier lancement", within: 20)
    shoot("02 autorisation")
    allow.tap()
    XCTAssertTrue(allow.waitForNonExistence(timeout: 5 * Self.patience), "la demande se referme")
  }

  /// « Jamais » masque les filtres, « Toujours » les rend.
  func test3Mode() {
    openDemo()
    app.navigationBars.buttons["Réglages"].tap()
    settle()
    let filter = app.switches["Un agent vous attend"].firstMatch
    let never = app.segmentedControls.buttons["Jamais"]
    for _ in 0..<3 where !(filter.exists && filter.isHittable) { app.swipeUp() }
    expect(filter, "les filtres en mode Toujours")
    expect(never, "le choix du mode")
    never.tap()
    XCTAssertTrue(filter.waitForNonExistence(timeout: 5 * Self.patience), "Jamais masque les filtres")
    shoot("30 jamais")
    // Le choix est gardé d'un essai à l'autre.
    app.segmentedControls.buttons["Toujours"].tap()
    expect(filter, "les filtres reviennent")
  }

  /// Avec une photo jointe, le micro reste à côté de l'envoi.
  func test2MicroEtEnvoi() {
    openDemo()
    let cell = app.cells.containing(NSPredicate(format: "label CONTAINS 'Page d’accueil'")).firstMatch
    expect(cell, "une session au travail")
    cell.tap()
    expect(app.buttons["Ajouter"], "le champ de la conversation")
    app.buttons["Ajouter"].tap()
    app.buttons["Choisir des photos"].tap()
    let photo = app.scrollViews.images.matching(NSPredicate(format: "label CONTAINS 'Photo'")).firstMatch
    expect(photo, "une photo du simulateur")
    settle(1.5)
    // Le sélecteur est une autre app : iOS le montre aux essais, mais ne laisse toucher que l'écran.
    photo.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.5)).tap()
    settle()
    app.coordinate(withNormalizedOffset: CGVector(dx: 0.904, dy: 0.164)).tap()
    expect(app.buttons["Retirer l’image 1"], "la vignette")
    settle(1.5)
    shoot("11 micro et envoi")
    XCTAssertTrue(app.buttons["Dicter un message"].isHittable, "le micro reste")
    XCTAssertTrue(app.buttons["Envoyer"].exists, "et l’envoi aussi")
    app.buttons["Dicter un message"].tap()
    expect(app.buttons["Terminer la dictée"], "l’enregistrement")
    settle(2)
    app.buttons["Terminer la dictée"].tap()
    expect(app.buttons["Retirer l’image 1"], "la photo est gardée après la dictée")
  }
}
