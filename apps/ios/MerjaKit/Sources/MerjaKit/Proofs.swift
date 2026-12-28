/// La preuve de fin mise en mots. Les mêmes que sur le Mac.
public enum ProofWords {
  public static let title = "Contrôles depuis la dernière modification"
  public static let run = "Lancer les contrôles"

  /// Un état qu'un agent plus récent ajouterait n'est jamais lu comme un succès.
  public static func words(_ proof: Proof) -> String {
    let (name, partly, several) = subject(proof.kind)
    if proof.state == .passed, proof.partial { return partly }
    let said: (String, String) =
      switch proof.state {
      case .passed: ("réussi", "réussis")
      case .failed: ("échoué", "échoués")
      case .notRun: ("pas lancé", "pas lancés")
      case .unconfirmed, .unknown: ("non confirmé", "non confirmés")
      case .running: ("en cours", "en cours")
      case .stale: ("à relancer", "à relancer")
      }
    return "\(name) \(several ? said.1 : said.0)"
  }

  private static func subject(_ kind: ProofKind) -> (String, String, Bool) {
    switch kind {
    case .tests: ("Tests", "Une partie des tests réussie", true)
    case .types: ("Types", "Une partie des types réussie", true)
    case .lint: ("Lint", "Lint réussi en partie", false)
    case .build: ("Build", "Build réussi en partie", false)
    case .unknown: ("Contrôle", "Contrôle réussi en partie", false)
    }
  }

  /// Ce que le détail ajoute.
  public static func note(_ proof: Proof) -> String? {
    switch proof.state {
    case .stale: "Code modifié depuis"
    case .unconfirmed: proof.label == nil ? "Peut-être lancé par un script ou un sous-agent" : "Lancé, mais rien ne prouve son résultat"
    case .unknown: "Mettez Merja à jour pour lire ce résultat"
    case .passed, .failed, .notRun, .running: nil
    }
  }

  public static func counts(_ proof: Proof) -> String? {
    var said: [String] = []
    if let passed = proof.passed { said.append(Format.plural(passed, "réussi", "réussis")) }
    if let failed = proof.failed, failed > 0 { said.append(Format.plural(failed, "échoué", "échoués")) }
    if let skipped = proof.skipped, skipped > 0 { said.append(Format.plural(skipped, "ignoré", "ignorés")) }
    return said.isEmpty ? nil : said.joined(separator: ", ")
  }

  /// La ligne entière, lue d'un trait.
  public static func spoken(_ items: [Proof]) -> String { "Preuve de fin : \(items.map(words).joined(separator: ", "))" }

  /// Il reste quelque chose à demander à l'outil.
  public static func runnable(_ items: [Proof]) -> Bool { items.contains { [.notRun, .stale, .unconfirmed].contains($0.state) } }
}

extension MerjaAPI {
  /// Vide avec un agent trop ancien, et quand la lecture manque : rien ne s'affiche.
  public func proven(_ id: String, capable: Bool) async -> [Proof] {
    guard capable else { return [] }
    return (try? await proofs(id).items) ?? []
  }

  /// `nil` : il n'y avait plus rien à lancer, la liste est à relire.
  public func checking(_ id: String) async throws -> Queue? {
    do { return try await runProofs(id) } catch let failure as Failure where failure.code == "nothing_to_run" { return nil }
  }
}
