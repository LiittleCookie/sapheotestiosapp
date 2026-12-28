import CryptoKit
import DeviceCheck
import MerjaKit

/// Le permis du relais, qui signe les notifications des serveurs sans clé d'Apple. L'app y prouve qu'elle est bien
/// Merja, sur un vrai iPhone (App Attest), puis confie son permis à ses serveurs. Rien de l'utilisateur ne part.
enum RelayPermit {
  /// `nil` : cette copie de l'app n'a pas de relais, ou ne peut rien prouver (simulateur).
  static let host: String? = {
    guard let host = Bundle.main.object(forInfoDictionaryKey: "MerjaRelay") as? String, !host.isEmpty, DCAppAttestService.shared.isSupported else { return nil }
    return host
  }()

  /// Le permis ne donne droit qu'à des notifications sans texte vers cette app : les réglages suffisent.
  private static let permitKey = "relayPermit"
  private static let deviceKey = "relayKey"
  private static var asking: Task<PushRelay?, Never>?

  /// Gardé après la première demande. `nil` : le relais ou Apple n'a pas répondu, à retenter plus tard.
  static func relay() async -> PushRelay? {
    guard let host else { return nil }
    if let permit = Vault.shared.string(forKey: permitKey) { return PushRelay(host: host, permit: permit) }
    if let asking { return await asking.value }
    let task = Task { () -> PushRelay? in
      guard let permit = try? await ask(host) else { return nil }
      Vault.shared.set(permit, forKey: permitKey)
      return PushRelay(host: host, permit: permit)
    }
    asking = task
    defer { asking = nil }
    return await task.value
  }

  /// Le relais n'en veut plus : le prochain sera neuf.
  static func forget() { Vault.shared.removeObject(forKey: permitKey) }

  private static func ask(_ host: String) async throws -> String {
    let key: String
    if let kept = Vault.shared.string(forKey: deviceKey) { key = kept } else {
      key = try await DCAppAttestService.shared.generateKey()
      Vault.shared.set(key, forKey: deviceKey)
    }
    let challenge = try JSONDecoder().decode(RelayWire.Challenge.self, from: await fetch(host, "/v1/challenge")).challenge
    let attestation: Data
    do {
      attestation = try await DCAppAttestService.shared.attestKey(key, clientDataHash: Data(SHA256.hash(data: Data(challenge.utf8))))
    } catch {
      // Apple demande de reprendre la même clé si son service était absent. Toute autre erreur la condamne.
      if (error as? DCError)?.code != .serverUnavailable { Vault.shared.removeObject(forKey: deviceKey) }
      throw error
    }
    // Une clé ne s'atteste qu'une fois.
    Vault.shared.removeObject(forKey: deviceKey)
    let claim = try JSONEncoder().encode(RelayWire.Claim(attestation: attestation, challenge: challenge, key: key))
    guard let permit = RelayWire.permit(in: try await fetch(host, "/v1/permit", claim)) else { throw Failure("bad_relay_answer") }
    return permit
  }

  private static func fetch(_ host: String, _ path: String, _ body: Data? = nil) async throws -> Data {
    guard let url = URL(string: "https://\(host)\(path)") else { throw Failure("bad_relay_answer") }
    var request = URLRequest(url: url, timeoutInterval: 20)
    if let body { (request.httpMethod, request.httpBody) = ("POST", body) }
    let (data, response) = try await URLSession(configuration: .ephemeral).data(for: request)
    guard (response as? HTTPURLResponse)?.statusCode == 200 else { throw Failure("bad_relay_answer") }
    return data
  }
}
