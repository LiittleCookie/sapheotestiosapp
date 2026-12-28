import XCTest

/// Une conversation longue se continue dans une session neuve, et une demande sans rapport se propose à part.
extension MerjaUITests {
  func test98Reprise() {
    openDemo()
    openInvoices()
    let pill = app.buttons.matching(NSPredicate(format: "label CONTAINS 'tokens par message'")).firstMatch
    expect(pill, "la conversation longue se signale")
    let carry = find("Continuer dans une nouvelle session")
    tap({ pill.tap() }, "les trois propositions") { carry.exists }
    expect(carry, "les trois propositions")
    XCTAssertTrue(find("Repartir à neuf").exists && find("Résumer et continuer").exists, "les deux autres façons d'en sortir")
    settle()
    shoot("156 conversation longue")
    carry.tap()

    let open = app.buttons["Ouvrir la session"]
    expect(open, "la reprise se relit")
    XCTAssertTrue(find("L’ancienne conversation reste telle quelle").exists, "dit une fois")
    settle()
    shoot("157 reprise")
    open.tap()
    expect(find("Suite de «"), "la session neuve dit d'où elle vient", within: 20)
    settle(4)
    shoot("158 session ouverte")

    expect(message, "le champ de la session neuve")
    message.tap()
    message.typeText("Autre sujet : la lettre aux clients")
    app.buttons["Envoyer"].tap()
    let card = find("Cette demande porte sur autre chose")
    expect(card, "la carte de changement de sujet")
    XCTAssertTrue(app.buttons["Copier"].exists && app.buttons["Continuer ici"].exists, "les trois réponses")
    settle()
    shoot("159 changement de sujet")
    app.buttons["Ouvrir une nouvelle session"].tap()
    XCTAssertTrue(card.waitForNonExistence(timeout: 12 * Self.patience), "la session du nouveau sujet s'ouvre")
    expect(find("Lettre aux clients"), "elle porte le nom du sujet")
    settle(2)
    shoot("160 nouveau sujet")
  }
}
