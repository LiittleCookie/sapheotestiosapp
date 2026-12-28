import XCTest

/// Une session qui attend des contrôles le dit au-dessus du champ, et l'on peut y renoncer.
extension MerjaUITests {
  func test97Attentes() {
    openDemo()
    openInvoices()
    let line = find("Attend la fin des contrôles de la PR\u{a0}12")
    expect(line, "ce que la session attend")
    XCTAssertTrue(find("Reprendra seul").exists, "elle ne passe pas pour terminée")
    settle()
    shoot("155 attente")
    app.buttons["Ne plus attendre"].tap()
    XCTAssertTrue(line.waitForNonExistence(timeout: 8 * Self.patience), "la ligne s'en va")
  }
}
