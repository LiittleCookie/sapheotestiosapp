import Testing
@testable import MerjaKit

private func proof(_ state: ProofState, _ kind: ProofKind = .tests, partial: Bool = false, label: String? = nil) -> Proof {
  Proof(kind: kind, label: label, partial: partial, state: state)
}

@Suite struct ProofsTests {
  @Test func eachStateAgreesWithItsCheck() {
    let states: [ProofState] = [.passed, .failed, .notRun, .unconfirmed, .stale, .running]
    #expect(states.map { ProofWords.words(proof($0)) } == ["Tests réussis", "Tests échoués", "Tests pas lancés", "Tests non confirmés", "Tests à relancer", "Tests en cours"])
    #expect(states.map { ProofWords.words(proof($0, .lint)) } == ["Lint réussi", "Lint échoué", "Lint pas lancé", "Lint non confirmé", "Lint à relancer", "Lint en cours"])
    #expect(ProofWords.words(proof(.passed, .types)) == "Types réussis")
    #expect(ProofWords.words(proof(.passed, .build)) == "Build réussi")
  }

  @Test func aPartialSuccessSaysSo() {
    let kinds: [ProofKind] = [.tests, .types, .lint, .build]
    #expect(kinds.map { ProofWords.words(proof(.passed, $0, partial: true)) } == ["Une partie des tests réussie", "Une partie des types réussie", "Lint réussi en partie", "Build réussi en partie"])
    #expect(ProofWords.words(proof(.failed, partial: true)) == "Tests échoués")
  }

  @Test func anUnknownStateIsNeverASuccess() {
    let later = proof(.unknown, partial: true)
    #expect(ProofWords.words(later) == "Tests non confirmés")
    #expect(ProofWords.note(later) == "Mettez Merja à jour pour lire ce résultat")
    #expect(!ProofWords.runnable([later]))
  }

  @Test func countsAreSaidWhenKnown() {
    let read = Proof(failed: 1, kind: .tests, partial: false, passed: 212, skipped: 3, state: .failed)
    #expect(ProofWords.counts(read) == "212\u{a0}réussis, 1\u{a0}échoué, 3\u{a0}ignorés")
    #expect(ProofWords.counts(Proof(failed: 0, kind: .tests, partial: false, passed: 1, state: .passed)) == "1\u{a0}réussi")
    #expect(ProofWords.counts(proof(.passed)) == nil)
  }

  @Test func theDoubtIsExplainedAndOnlyWhatIsMissingCanRun() {
    #expect(ProofWords.note(proof(.stale)) == "Code modifié depuis")
    #expect(ProofWords.note(proof(.unconfirmed, label: "npm test")) == "Lancé, mais rien ne prouve son résultat")
    #expect(ProofWords.note(proof(.unconfirmed)) == "Peut-être lancé par un script ou un sous-agent")
    #expect(!ProofWords.runnable([proof(.passed), proof(.failed), proof(.running)]))
    for state in [ProofState.notRun, .stale, .unconfirmed] { #expect(ProofWords.runnable([proof(.passed), proof(state)])) }
    #expect(ProofWords.spoken([proof(.passed), proof(.notRun, .lint)]) == "Preuve de fin : Tests réussis, Lint pas lancé")
  }
}
