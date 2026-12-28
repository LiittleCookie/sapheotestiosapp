import Foundation

/// Par où les notifications d'un serveur arrivent jusqu'à cet iPhone, app fermée.
public enum PushPath: Hashable, Sendable {
  /// Le serveur a sa propre clé d'Apple.
  case key
  /// Le relais de l'éditeur signe pour lui.
  case relay
  /// Le relais n'a pas encore accordé son permis, ou le serveur ne l'a pas encore reçu.
  case waiting
  /// L'agent ne connaît pas le relais.
  case outdated
  /// Cette copie de l'app n'a pas de relais : une clé est à fournir.
  case keyless

  public init(_ status: PushStatus, hasRelay: Bool, knowsRelay: Bool) {
    self =
      if status.key != nil { .key } else if status.relay { .relay } else if !hasRelay { .keyless } else if knowsRelay { .waiting } else { .outdated }
  }
}

/// Ce que l'app échange avec le relais (`apps/relay`).
public enum RelayWire {
  public struct Challenge: Codable, Sendable { public var challenge: String }
  public struct Grant: Codable, Sendable { public var permit: String }

  /// La clé créée par l'appareil, et ce qu'Apple en atteste, en base64.
  public struct Claim: Codable, Sendable {
    public var attestation: String
    public var challenge: String
    public var key: String

    public init(attestation: Data, challenge: String, key: String) {
      self.attestation = attestation.base64EncodedString()
      self.challenge = challenge
      self.key = key
    }
  }

  /// Le permis part dans un en-tête : le serveur refuserait toute autre forme.
  public static func permit(in data: Data) -> String? {
    guard let permit = try? JSONDecoder().decode(Grant.self, from: data).permit, permit.wholeMatch(of: /[A-Za-z0-9._\-]{1,256}/) != nil else { return nil }
    return permit
  }
}
