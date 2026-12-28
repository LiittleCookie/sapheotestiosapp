import Testing
@testable import MerjaKit

@Suite struct VoiceConsentTests {
  private func voice(_ service: VoiceService, _ url: String = "") -> Voice { Voice(hasKey: true, service: service, url: url) }

  @Test func rienNePartSansReponse() {
    #expect(VoiceConsent.answer(nil, for: voice(.openai)) == nil)
    #expect(VoiceConsent.answer(nil, for: voice(.own, "https://voix.example.com/v1")) == nil)
    #expect(VoiceConsent.answer(nil, for: voice(.unknown, "https://nouveau.example.com")) == nil)
  }

  @Test func laReponseEstGardee() {
    #expect(VoiceConsent.answer(VoiceConsent(place: "OpenAI", isGiven: true), for: voice(.openai)) == true)
    #expect(VoiceConsent.answer(VoiceConsent(place: "OpenAI", isGiven: false), for: voice(.openai)) == false)
  }

  /// Le service se change aussi depuis le Mac : un accord donné à l'un ne vaut pas pour l'autre.
  @Test func unAutreServiceRedemande() {
    let kept = VoiceConsent(place: "OpenAI", isGiven: true)
    #expect(VoiceConsent.answer(kept, for: voice(.groq)) == nil)
    #expect(VoiceConsent.answer(kept, for: voice(.own, "https://voix.example.com")) == nil)
  }

  @Test func unServiceDuServeurNeDemandeRien() {
    for url in ["http://127.0.0.1:8080", "http://localhost:8080/v1", "http://[::1]:8080"] { #expect(VoiceConsent.answer(nil, for: voice(.own, url)) == true, "\(url)") }
  }

  /// Une adresse qui ressemble à la machine locale n'en est pas une.
  @Test func uneAdresseTrompeuseSeDemande() {
    for url in ["https://localhost.example.com", "https://127.0.0.1.example.com", "https://example.com/?h=127.0.0.1", "n'importe quoi", ""] {
      #expect(VoiceConsent.answer(nil, for: voice(.own, url)) == nil, "\(url)")
    }
  }
}
