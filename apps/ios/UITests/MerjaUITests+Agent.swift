import XCTest

/// L'agent du serveur, mis à jour depuis le téléphone, puis ramené à la version d'avant.
extension MerjaUITests {
  func test3Agent() {
    openDemo()
    app.navigationBars.buttons["Réglages"].tap()
    settle()
    let row = find("Version 0.7.0 disponible")
    reveal(row)
    expect(row, "les réglages annoncent la version")
    shoot("36 réglages, agent à mettre à jour")
    row.tap()
    change("Installer la version 0.7.0", "Installer")
    expect(find("Installation de la version 0.7.0"), "l'installation se voit")
    expect(find("La version 0.7.0 est en service"), "l'agent est à jour", within: 20)
    settle()
    shoot("37 agent à jour")
    XCTAssertFalse(app.buttons["Installer la version 0.7.0"].exists, "plus rien à installer")
    change("Revenir à la version 0.6.0", "Revenir")
    expect(find("La version 0.6.0 est en service"), "l'ancienne version est revenue", within: 20)
  }

  private func change(_ name: String, _ confirm: String) {
    let button = app.buttons[name]
    reveal(button)
    expect(button, name)
    button.tap()
    let sure = app.buttons[confirm]
    expect(sure, "la confirmation")
    if name.hasPrefix("Installer") { shoot("38 confirmer la mise à jour") }
    sure.tap()
  }
}
