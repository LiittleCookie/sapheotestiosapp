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
}
