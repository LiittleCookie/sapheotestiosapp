import Foundation
import Testing
@testable import MerjaKit

@Suite struct SoundsTests {
  private func session(_ id: String = "un", working: Bool = false, waiting: Bool = false) -> Session {
    Session(cols: 80, createdAtMs: 0, cwd: "/atelier", id: id, kind: .claude, name: id, rows: 24, state: .running, viewers: 0, waiting: waiting, working: working)
  }

  private func changed(_ session: Session, _ change: (inout Session) -> Void) -> Session {
    var next = session
    change(&next)
    return next
  }

  @Test func parDefautAllumeAuBoisFeutre() {
    let sounds = SoundSettings(data: nil)
    #expect(sounds.on)
    #expect(sounds.volume == 60)
    #expect(sounds.style == .felt)
    #expect(sounds.moments.isEmpty)
    #expect(SoundSettings(data: Data("{}".utf8)) == sounds)
  }

  @Test func chaqueMomentSuitLeStyleSaufChoixContraire() {
    var sounds = SoundSettings()
    sounds.style = .water
    sounds.moments = [.done: .style(.velvet), .sent: .silent]
    #expect(SoundMoment.listed.map { sounds.file(for: $0) } == ["water-asks.wav", "velvet-done.wav", "water-error.wav", nil])
    sounds.on = false
    #expect(SoundMoment.listed.allSatisfy { sounds.file(for: $0) == nil })
    sounds.on = true
    sounds.volume = 0
    #expect(sounds.file(for: .asks) == nil)
  }

  @Test func leVolumeSuitLOreille() {
    var sounds = SoundSettings()
    func gain(_ volume: Int) -> Float {
      sounds.volume = volume
      return sounds.gain
    }
    #expect(gain(0) == 0)
    #expect(abs(gain(25) - 0.125) < 0.0001)
    #expect(gain(100) == 1)
    #expect(gain(255) == 1)
  }

  @Test func lesChoixSontGardesAvecLesMotsDuMac() throws {
    var sounds = SoundSettings()
    sounds.on = false
    sounds.volume = 35
    sounds.style = .paper
    sounds.moments = [.error: .silent, .asks: .style(.hush)]
    #expect(SoundSettings(data: sounds.data) == sounds)
    let written = try #require(try JSONSerialization.jsonObject(with: sounds.data) as? [String: Any])
    #expect(written["style"] as? String == "paper")
    #expect(written["moments"] as? [String: String] == ["error": "none", "asks": "hush"])
  }

  @Test func lAgentRecoitLesNomsEtRienPourUnMomentMuet() {
    var sounds = SoundSettings()
    sounds.moments = [.done: .silent, .error: .style(.velvet)]
    #expect(sounds.push == PushSounds(asks: "felt-asks.wav", done: nil, error: "velvet-error.wav"))
    sounds.on = false
    #expect(sounds.push == PushSounds())
    #expect(SoundMoment(note: "ask") == .asks)
    #expect(SoundMoment(note: "done") == .done)
    #expect(SoundMoment(note: "limit") == .error)
    #expect(SoundMoment(note: "autre") == nil)
  }

  @Test func seulUnChangementSEntend() {
    var watch = SoundWatch()
    let un = session(waiting: true)
    let deux = session("deux", working: true)
    let read1 = watch.read([un, deux])
    #expect(read1 == nil)
    let read2 = watch.read([un, deux])
    #expect(read2 == nil)
    let neuve = session("neuve", waiting: true)
    let read3 = watch.read([un, deux, neuve])
    #expect(read3 == nil)
    let fini = session("deux")
    let read4 = watch.read([un, fini, neuve])
    #expect(read4 == .done)
    let read5 = watch.read([un, fini, neuve])
    #expect(read5 == nil)
    // Se mettre au travail ne sonne pas : c'est l'envoi qui s'entend.
    let read6 = watch.read([un, deux, neuve])
    #expect(read6 == nil)
  }

  @Test func uneQuestionCouvreToutLeReste() {
    var watch = SoundWatch()
    _ = watch.read(["un", "deux", "trois"].map { session($0, working: true) })
    let limited = changed(session("trois")) { $0.limited = true }
    let read7 = watch.read([session("un"), session("deux", waiting: true), limited])
    #expect(read7 == .asks)
    // Déjà dite, la limite ne se répète pas.
    let read8 = watch.read([session("un"), session("deux", working: true), limited])
    #expect(read8 == nil)

    var other = SoundWatch()
    _ = other.read([session(working: true), session("trois", working: true)])
    let read9 = other.read([session(), limited])
    #expect(read9 == .error)
  }

  @Test func deuxQuestionsDeSuiteSontDeuxQuestions() {
    func asking(_ since: Int) -> [Session] { [changed(session(working: true, waiting: true)) { $0.waitingSinceMs = since }] }
    var watch = SoundWatch()
    _ = watch.read(asking(1))
    let read10 = watch.read(asking(1))
    #expect(read10 == nil)
    let read11 = watch.read(asking(2))
    #expect(read11 == .asks)
  }

  @Test func unSousAgentNeSEntendJamais() {
    func led(working: Bool = false, waiting: Bool = false) -> [Session] { [changed(session(working: working, waiting: waiting)) { $0.lead = "chef" }] }
    var watch = SoundWatch()
    _ = watch.read(led(working: true))
    let read12 = watch.read(led(waiting: true))
    #expect(read12 == nil)
    let read13 = watch.read(led())
    #expect(read13 == nil)

    // Celui qu'un outil lance lui-même ne compte que par sa session, qui travaille encore.
    let run = changed(session(working: true)) { $0.agents = [SessionAgent(id: "x", state: .running)] }
    _ = watch.read([run])
    let read14 = watch.read([changed(run) { $0.agents = [SessionAgent(id: "x", state: .done)] }])
    #expect(read14 == nil)
  }

  @Test func ceQuiOccupeUneSessionEmpecheDAnnoncerLaFin() {
    var watch = SoundWatch()
    let busy = session(working: true)
    _ = watch.read([busy])
    let read15 = watch.read([changed(session()) { $0.queued = 1 }])
    #expect(read15 == nil)
    let read16 = watch.read([changed(session()) { $0.agents = [SessionAgent(id: "x", state: .running)] }])
    #expect(read16 == nil)
    let read17 = watch.read([changed(session()) { ($0.queued, $0.queueHold) = (1, .paused) }])
    #expect(read17 == .done)
    _ = watch.read([busy])
    let read18 = watch.read([changed(session()) { ($0.queued, $0.queueHold) = (1, .failed) }])
    #expect(read18 == .error)
  }

  @Test func unOutilPerduAuTravailEstUneErreurUnOutilFermeNon() {
    let gone = changed(session()) { $0.toolLeft = true }
    var watch = SoundWatch()
    _ = watch.read([session(working: true)])
    let read19 = watch.read([gone])
    #expect(read19 == .error)
    var still = SoundWatch()
    _ = still.read([session()])
    let read20 = still.read([gone])
    #expect(read20 == nil)
    var cut = SoundWatch()
    _ = cut.read([session(working: true)])
    let read21 = cut.read([changed(session()) { $0.state = .interrupted }])
    #expect(read21 == .error)
  }

  @Test func uneRafaleSEntendUneFoisEtUneQuestionPasseQuandMeme() {
    let start = ContinuousClock.now
    func at(_ ms: Int) -> ContinuousClock.Instant { start + .milliseconds(ms) }
    var gate = SoundGate()
    let tries: [(SoundMoment, Int)] = [(.done, 0), (.done, 300), (.sent, 300), (.asks, 400), (.error, 900), (.asks, 1500), (.done, 1700)]
    let heard = tries.map { gate.lets($0.0, at: at($0.1)) }
    #expect(heard == [true, false, false, true, false, false, true])
  }
}
