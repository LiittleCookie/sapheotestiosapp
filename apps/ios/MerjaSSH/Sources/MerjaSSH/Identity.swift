import Crypto
import Foundation
import NIOSSH

/// Où se connecter. Les mêmes trois champs que dans l'app de bureau.
public struct SSHTarget: Codable, Hashable, Sendable {
  public var host: String
  public var port: Int
  public var user: String

  public init(host: String, port: Int = 22, user: String) { (self.host, self.port, self.user) = (host, port, user) }

  /// Lit `utilisateur@serveur:port`, avec ou sans `ssh` devant. `nil` : illisible.
  public init?(_ text: String, user: String? = nil) {
    var text = text.trimmingCharacters(in: .whitespacesAndNewlines)
    if text.hasPrefix("ssh://") { text.removeFirst(6) } else if text.hasPrefix("ssh ") { text = text.dropFirst(4).trimmingCharacters(in: .whitespaces) }
    var name = user ?? ""
    if let at = text.lastIndex(of: "@") {
      name = String(text[..<at])
      text = String(text[text.index(after: at)...])
    }
    var port = 22
    // Une adresse IPv6 contient des deux-points : son port ne se lit qu'après des crochets.
    if text.hasPrefix("["), let end = text.firstIndex(of: "]") {
      let rest = text[text.index(after: end)...]
      if !rest.isEmpty {
        guard rest.first == ":", let number = Int(rest.dropFirst()) else { return nil }
        port = number
      }
      text = String(text[text.index(after: text.startIndex)..<end])
    } else if text.count(where: { $0 == ":" }) == 1, let colon = text.firstIndex(of: ":") {
      guard let number = Int(text[text.index(after: colon)...]) else { return nil }
      port = number
      text = String(text[..<colon])
    }
    guard !text.isEmpty, !name.isEmpty, (1...65_535).contains(port), !(text + name).contains(where: { $0.isWhitespace || $0 == "/" }) else { return nil }
    self.init(host: text, port: port, user: name)
  }
}

/// Ce qui a échoué. `code` reprend ceux de l'app de bureau (`crates/merja-client/src/ssh.rs`).
public struct SSHProblem: Error, Hashable, Sendable {
  public var code: String
  public var detail: String?
  public init(_ code: String, detail: String? = nil) { (self.code, self.detail) = (code, detail) }
}

/// Clé Ed25519 créée pour un serveur et retirée avec lui. Elle ne quitte jamais cet iPhone.
public struct SSHKey: Sendable {
  /// 32 octets, à garder dans le Trousseau.
  public let seed: Data

  public init() { seed = Curve25519.Signing.PrivateKey().rawRepresentation }
  public init?(seed: Data) {
    guard (try? Curve25519.Signing.PrivateKey(rawRepresentation: seed)) != nil else { return nil }
    self.seed = seed
  }

  /// Toujours valable : `init` l'a vérifiée.
  var key: Curve25519.Signing.PrivateKey { try! Curve25519.Signing.PrivateKey(rawRepresentation: seed) }

  /// Ligne à ajouter à `authorized_keys`. Le commentaire `merja-app:` permet à la désinstallation de la retrouver.
  public var publicLine: String { "\(String(openSSHPublicKey: NIOSSHPrivateKey(ed25519Key: key).publicKey)) merja-app:\(mark)" }

  /// Tirée de la clé : rien de plus à retenir pour la retrouver.
  var mark: String { SHA256.hash(data: key.publicKey.rawRepresentation).prefix(8).map { String(format: "%02x", $0) }.joined() }
}

public enum SSHLogin: Sendable {
  /// Ne sert qu'à déposer la clé : jamais enregistré.
  case password(String)
  case key(SSHKey)
}

/// `SHA256:…`, comme l'affiche `ssh`.
func fingerprint(_ key: NIOSSHPublicKey) -> String {
  let parts = String(openSSHPublicKey: key).split(separator: " ")
  let blob = parts.count > 1 ? Data(base64Encoded: String(parts[1])) ?? Data() : Data()
  return "SHA256:" + Data(SHA256.hash(data: blob)).base64EncodedString().replacingOccurrences(of: "=", with: "")
}
