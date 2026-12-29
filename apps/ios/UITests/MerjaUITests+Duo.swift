import XCTest

extension MerjaUITests {
  /// iPhone Duo ouvert : la liste reste à gauche de ce qu'elle ouvre. À lancer avec `MERJA_DEVICE="iPhone Duo"`, déplié.
  func test70DeuxColonnes() throws {
    openDemo()
    shoot("70 à l'ouverture")
    let size = app.frame.size
    guard min(size.width, size.height) > 600 else { throw XCTSkip("Écran d'une seule colonne : \(Int(size.width)) × \(Int(size.height))") }
    let rows = app.cells.matching(NSPredicate(format: "label CONTAINS 'atelier-velo'"))
    expect(rows.firstMatch, "les sessions")
    rows.firstMatch.tap()
    settle()
    XCTAssertTrue(app.navigationBars.buttons["Nouvelle session"].exists, "la liste est toujours là")
    XCTAssertTrue(app.navigationBars.buttons["Plus"].exists, "la session est à côté")
    shoot("70 deux colonnes")
    XCUIDevice.shared.orientation = .landscapeLeft
    settle(2)
    XCTAssertTrue(app.navigationBars.buttons["Plus"].exists, "tourner garde la session")
    shoot("70 deux colonnes, tourné")
    XCUIDevice.shared.orientation = .portrait
  }
}
