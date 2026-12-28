import XCTest

/// Un PDF joint dit si son texte a été lu, avant l'envoi et dans la conversation.
extension MerjaUITests {
  func test99Pdf() {
    app.launchEnvironment["MERJA_JOIN"] = "devis.pdf,scan.pdf"
    openDemo()
    openInvoices()
    expect(find("devis.pdf, Texte extrait"), "le texte du devis est lu", within: 12)
    expect(find("scan.pdf, Pas de texte à extraire"), "le scan part tel quel", within: 12)
    settle()
    shoot("161 PDF joints")

    expect(message, "le champ")
    message.tap()
    message.typeText("Compare ces deux documents")
    app.buttons["Envoyer"].tap()
    let sent = find("fichier devis.pdf, texte extrait")
    expect(sent, "un seul fichier par PDF dans la conversation", within: 12)
    XCTAssertFalse(find("devis.pdf.md").exists, "le texte à côté ne se montre pas")
    settle(2)
    shoot("162 PDF envoyés")
  }

  /// Ce qui a tourné depuis la dernière modification, son détail, puis ce qui manque demandé à l'outil.
  func test99Preuves() {
    openDemo()
    openInvoices()
    let line = app.buttons.matching(NSPredicate(format: "label BEGINSWITH 'Preuve de fin'")).firstMatch
    expect(line, "la ligne de preuve", within: 12)
    XCTAssertTrue(line.label.contains("Tests réussis") && line.label.contains("Lint pas lancé"), line.label)
    settle()
    shoot("163 preuve de fin")
    let run = app.buttons["Lancer les contrôles"]
    tap({ line.tap() }, "le détail") { run.exists }
    XCTAssertTrue(find("npm run typecheck").exists && find("42 réussis").exists, "la commande et les comptes")
    settle()
    shoot("164 détail de la preuve")
    run.tap()
    XCTAssertTrue(run.waitForNonExistence(timeout: 8 * Self.patience), "le détail se ferme")
    settle(2)
    shoot("165 contrôles demandés")
  }

  /// Le poids d'une session avant tout travail : le mesurer, couper le serveur conseillé, puis le rétablir.
  func test100Poids() {
    openDemo()
    show("atelier-velo")
    let row = app.buttons["Au départ d’une session"]
    for _ in 0..<4 where !(row.waitForExistence(timeout: 2) && row.isHittable) { app.swipeUp() }
    expect(row, "la ligne du projet")
    row.tap()
    let measure = app.buttons["Mesurer"]
    expect(measure, "rien n'est mesuré sans le demander")
    measure.tap()
    let advice = find("« figma » n’a servi dans aucune des 12 dernières sessions")
    expect(advice, "le conseil", within: 12)
    settle()
    shoot("166 poids de départ")
    app.buttons["Couper ici"].tap()
    XCTAssertTrue(advice.waitForNonExistence(timeout: 12 * Self.patience), "le conseil suivi disparaît")
    expect(find("Environ"), "la somme redevient une estimation", within: 12)
    let servers = find("Serveurs MCP")
    for _ in 0..<4 where !servers.isHittable { app.swipeUp() }
    servers.tap()
    let figma = app.switches.matching(NSPredicate(format: "label CONTAINS 'figma'")).firstMatch
    expect(figma, "le serveur coupé reste en vue")
    XCTAssertEqual(figma.value as? String, "0")
    for _ in 0..<3 where !figma.isHittable { app.swipeUp() }
    settle()
    shoot("167 serveur coupé")
  }
}
