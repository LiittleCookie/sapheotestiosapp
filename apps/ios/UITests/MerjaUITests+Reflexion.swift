import XCTest

/// Le parcours d'un débutant : il décrit sa demande, et le niveau léger est déjà choisi, avec sa raison.
extension MerjaUITests {
  func test96Reflexion() {
    app.launchArguments += ["-lastTool", "claude"]
    openDemo()
    app.navigationBars.buttons["Nouvelle session"].tap()
    let request = app.descendants(matching: .any).matching(NSPredicate(format: "label == 'Première demande' AND elementType IN {49, 52}")).firstMatch
    expect(request, "la demande")
    request.tap()
    request.typeText("Renomme le bouton de réservation")
    let reason = find("Léger : un petit changement.")
    for _ in 0..<4 where !(reason.waitForExistence(timeout: 3) && reason.isHittable) { app.swipeUp() }
    expect(reason, "le conseil et sa raison")
    // Menu fermé, seul le niveau choisi est à l'écran.
    let level = { (name: String) in self.app.descendants(matching: .any).matching(NSPredicate(format: "label CONTAINS %@ OR value CONTAINS %@", name, name)).firstMatch }
    expect(level("Léger (low)"), "le niveau conseillé est choisi")
    XCTAssertFalse(level("Moyen (medium)").exists, "un seul niveau choisi")
    shoot("154 réflexion conseillée")
    app.navigationBars.buttons["Fermer"].tap()
  }
}
