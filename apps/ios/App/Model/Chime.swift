import AVFoundation
import MerjaKit
import UIKit
import UserNotifications

/// Ce que l'app fait entendre à l'écran. La session audio est « ambiante » : le bouton silencieux la coupe et la
/// musique continue. Dictée et mains libres gardent la leur : rien ne sonne tant qu'elles s'en servent.
final class Chime {
  static let shared = Chime()

  private var gate = SoundGate()
  private var player: AVAudioPlayer?

  /// Ce moment, tel que réglé. App hors de l'écran, c'est à la notification de le dire.
  func ring(_ moment: SoundMoment) {
    guard UIApplication.shared.applicationState == .active, isFree else { return }
    let sounds = SoundSettings.current
    guard let file = sounds.file(for: moment), gate.lets(moment) else { return }
    play(file, gain: sounds.gain)
  }

  /// Écoute depuis les réglages : même sons coupés.
  func sample(_ style: SoundStyle, _ moment: SoundMoment) {
    guard isFree else { return }
    play(SoundSettings.file(style, moment), gain: SoundSettings.current.gain)
  }

  /// Un message part : on l'entend partir, ou échouer.
  func send<T>(_ work: () async throws -> T) async throws -> T {
    do {
      let sent = try await work()
      ring(.sent)
      return sent
    } catch is CancellationError {
      throw CancellationError()
    } catch {
      ring(.error)
      throw error
    }
  }

  private var isFree: Bool { !Dictation.isListening && !Floor.shared.isTaken }

  private func play(_ file: String, gain: Float) {
    guard let url = Bundle.main.url(forResource: file, withExtension: nil) else { return }
    let session = AVAudioSession.sharedInstance()
    if session.category != .ambient { try? session.setCategory(.ambient) }
    player = try? AVAudioPlayer(contentsOf: url)
    player?.volume = gain
    player?.play()
  }
}

extension SoundSettings {
  static var current: SoundSettings { SoundSettings(data: Vault.shared.data(forKey: Choice.sounds)) }

  func save() { Vault.shared.set(data, forKey: Choice.sounds) }

  /// Pour une notification écrite par l'app. `nil` : elle s'affiche sans bruit.
  func notification(_ moment: SoundMoment) -> UNNotificationSound? {
    file(for: moment).map { UNNotificationSound(named: UNNotificationSoundName($0)) }
  }
}
