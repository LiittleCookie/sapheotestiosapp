import Foundation

/// Fichiers joints à un message, hors images qui suivent leur propre chemin.
public enum Attached {
  public static let largest = 100 << 20
  public static let most = 10

  /// Les images que l'iPhone sait préparer. Le reste, SVG compris, part comme un fichier.
  public static func isImage(_ name: String) -> Bool {
    let parts = name.split(separator: ".")
    guard parts.count > 1, let end = parts.last else { return false }
    return ["png", "jpg", "jpeg", "gif", "heic", "heif", "webp"].contains(end.lowercased())
  }

  /// Avant de lire le fichier : une taille inconnue est laissée au serveur.
  public static func check(size: Int?, already: Int) throws {
    if already >= most { throw Failure("too_many_files") }
    if let size, size > largest { throw Failure("file_too_large") }
  }

  /// Sépare d'un message les chemins que l'agent a ajoutés à la fin : `…/files/<session>/<32 hexa>/<nom>`.
  public static func sent(_ text: String) -> (text: String, files: [String]) {
    var lines = text.split(separator: "\n", omittingEmptySubsequences: false).map(String.init)
    var files: [String] = []
    while let line = lines.last, let name = name(of: line) {
      files.insert(name, at: 0)
      lines.removeLast()
    }
    // L'agent annonce les fichiers d'un message sans texte : l'annonce ne se répète pas.
    if !files.isEmpty, lines.count == 1, lines[0] == "Fichier joint :" || lines[0] == "Fichiers joints :" { lines = [] }
    return (lines.joined(separator: "\n"), files)
  }

  private static func name(of line: String) -> String? {
    let parts = line.split(separator: "/", omittingEmptySubsequences: false)
    guard line.hasPrefix("/"), parts.count >= 5, parts[parts.count - 4] == "files", !parts[parts.count - 3].isEmpty else { return nil }
    let id = parts[parts.count - 2]
    guard id.count == 32, id.allSatisfy(\.isHexDigit), let name = parts.last, !name.isEmpty else { return nil }
    return String(name)
  }
}

extension LiveAskContent {
  /// Une autorisation sans aucune réponse à choisir : elle se règle au terminal.
  public var hasNothingToPick: Bool { isApproval && choices.isEmpty }
}
