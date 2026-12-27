import XCTest

extension MerjaUITests {
  /// Un style et un moment muet, gardés quand on quitte l'écran.
  func test3Sons() {
    openDemo()
    app.navigationBars.buttons["Réglages"].tap()
    settle()
    openSounds()
    let water = app.buttons["sounds.style.water"]
    reveal(water)
    expect(water, "le style Goutte")
    water.tap()
    let hear = app.buttons["sounds.hear.sent"]
    pickSent("Aucun son")
    XCTAssertFalse(hear.isEnabled, "un moment muet ne s’écoute pas")
    shoot("35 sons")

    app.navigationBars.buttons.element(boundBy: 0).tap()
    settle()
    openSounds()
    reveal(water)
    XCTAssertTrue(water.isSelected, "le style est gardé")
    reveal(hear)
    XCTAssertFalse(hear.isEnabled, "le moment muet aussi")

    // Les choix restent d'un essai à l'autre.
    pickSent("Style général (Goutte)")
    XCTAssertTrue(hear.isEnabled, "le moment suit de nouveau le style")
    let felt = app.buttons["sounds.style.felt"]
    for _ in 0..<4 where !(felt.exists && felt.isHittable) { app.swipeDown() }
    felt.tap()
    XCTAssertTrue(felt.isSelected, "retour au style par défaut")
  }

  private func openSounds() {
    let row = app.buttons["Sons"].firstMatch
    reveal(row)
    expect(row, "le lien vers les sons")
    row.tap()
    settle()
  }

  /// Fait défiler jusqu'à ce que l'élément soit sous le doigt.
  func reveal(_ element: XCUIElement) {
    for _ in 0..<5 where !(element.exists && element.isHittable) { app.swipeUp() }
  }

  private func pickSent(_ choice: String) {
    let menu = app.buttons["sounds.pick.sent"]
    reveal(menu)
    expect(menu, "le choix du message envoyé")
    menu.tap()
    let item = app.buttons[choice].firstMatch
    expect(item, "le menu propose \(choice)")
    item.tap()
    settle()
  }
}
