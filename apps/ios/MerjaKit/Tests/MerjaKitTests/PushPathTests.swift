import Foundation
import Testing

@testable import MerjaKit

@Suite struct PushPathTests {
  private func path(key: Bool = false, relay: Bool = false, hasRelay: Bool = true, knowsRelay: Bool = true) -> PushPath {
    let status = PushStatus(activity: false, key: key ? PushKeyInfo(keyId: "A", teamId: "B") : nil, registered: true, relay: relay)
    return PushPath(status, hasRelay: hasRelay, knowsRelay: knowsRelay)
  }

  @Test func aServerKeyComesFirst() {
    #expect(path(key: true, relay: true) == .key)
    #expect(path(key: true, hasRelay: false, knowsRelay: false) == .key)
  }

  @Test func withoutAKeyTheRelayCarriesOrSaysWhyNot() {
    #expect(path(relay: true) == .relay)
    #expect(path() == .waiting)
    #expect(path(knowsRelay: false) == .outdated)
    #expect(path(hasRelay: false) == .keyless)
  }

  /// Un agent d'avant le relais ne donne pas ce champ.
  @Test func anOlderAgentStillReads() throws {
    let status = try MerjaAPI.decode(PushStatus.self, from: Data(#"{"key":null,"registered":true,"activity":false,"last":null}"#.utf8))
    #expect(!status.relay)
  }

  @Test func aPermitIsOneWord() {
    #expect(RelayWire.permit(in: Data(#"{"permit":"permit.0af3.x-Y_z"}"#.utf8)) == "permit.0af3.x-Y_z")
    for bad in [#"{"permit":""}"#, #"{"permit":"a b"}"#, #"{"permit":"a\r\nx: y"}"#, #"{"reason":"NotAttested"}"#, "<html>"] {
      #expect(RelayWire.permit(in: Data(bad.utf8)) == nil)
    }
  }

  @Test func theClaimHasTheNamesTheRelayReads() throws {
    let claim = RelayWire.Claim(attestation: Data([1, 2, 3]), challenge: "challenge.1.a", key: "a2V5")
    let sent = try JSONSerialization.jsonObject(with: JSONEncoder().encode(claim)) as? [String: String]
    #expect(sent == ["attestation": "AQID", "challenge": "challenge.1.a", "key": "a2V5"])
  }
}
