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
}
