// One dictation: the languages to listen in, their models, the microphone, the race between the
// languages' recognizers, and what's printed for the app. The microphone starts before the
// recognizers are ready and its audio waits for them, so the first word isn't cut (Dictator's
// pre-roll, which it takes from an always-on microphone this helper doesn't keep).
import AVFoundation
import Foundation
import Speech

struct ListenOptions {
  /// Languages to dictate in, in place of the Mac's languages.
  var locales: [String] = []
  /// The language the last dictation was in, tried first.
  var last: String?
  /// The input device's CoreAudio UID, or nil for the automatic choice.
  var microphone: String?
  /// Words the recognizers should expect (AnalysisContext's contextual strings).
  var words: [String] = []
}

enum Listen {
  /// Audio kept while the recognizers get ready.
  static let maximumPreRollSamples = 10 * Int(AudioFormat.sampleRate)
  /// How often the waveform gets a level.
  static let levelSamples = 1_600

  static func availableLocales() async throws -> [String] {
    let locales = await Recognizer.supportedLocales()
    guard !locales.isEmpty else { throw RecognitionError.unavailable }
    return locales
  }

  static func run(_ options: ListenOptions) async throws {
    // From the start, so the app closing the helper's input ends it whatever it's waiting on.
    let stop = Stop.listening()
    let recognizers = try await chooseRecognizers(options)
    try await requireMicrophone()

    let feed = Feed()
    let microphone = Microphone(
      preferredUID: options.microphone,
      onSamples: { feed.receive($0) },
      onFailure: { stop.fail($0) })
    try microphone.start()
    guard stop.recordingStarted() else {
      microphone.stop()
      return
    }
    Output.event(["event": "recording", "locale": recognizers[0].locale.identifier(.bcp47)])

    let race = MultiLocaleRecognizer(recognizers) { update, language in
      Output.event([
        "event": "text", "committed": update.committed, "tentative": update.volatile,
        "language": language,
      ])
    }
    let prepared = Task { () -> Bool in
      do {
        try await prepare(race)
        feed.start(race)
        return true
      } catch {
        stop.fail(error as? RecognitionError ?? .failed(error.localizedDescription))
        return false
      }
    }
    await stop.wait()
    microphone.stop()
    if let error = stop.error {
      await race.cancel()
      throw error
    }
    guard await prepared.value else {
      await race.cancel()
      throw stop.error ?? RecognitionError.unavailable
    }

    let clip = feed.clip
    if clip.isEmpty || Levels.loudestWindowDBFS(clip) < Levels.silenceThreshold {
      await race.cancel()
      throw RecognitionError.noSpeech
    }
    let text = LanguageText.clean(try await race.finish())
    guard !text.isEmpty else { throw RecognitionError.noSpeech }
    Output.event([
      "event": "done", "text": text, "language": race.language,
      "voiced_seconds": Levels.voicedSeconds(clip),
    ])
  }

  /// The candidate languages whose models are on this Mac, two at most; with none, the first
  /// candidate's, downloaded now.
  static func chooseRecognizers(_ options: ListenOptions) async throws -> [Recognizer] {
    let supported = await Recognizer.supportedLocales()
    guard !supported.isEmpty else { throw RecognitionError.unavailable }
    let candidates = LanguageCandidates.build(
      explicit: options.locales, last: options.last, preferred: Locale.preferredLanguages,
      keyboards: LanguageCandidates.keyboardLanguages(), supported: supported)
    var recognizers: [Recognizer] = []
    for identifier in candidates {
      if let (kind, locale) = await Recognizer.kind(for: identifier) {
        recognizers.append(Recognizer(kind: kind, locale: locale, contextualStrings: options.words))
      }
    }
    guard let first = recognizers.first else { throw RecognitionError.unsupportedLanguage }
    var installed: [Recognizer] = []
    for recognizer in recognizers where installed.count < LanguageCandidates.parallel {
      if await recognizer.isInstalled { installed.append(recognizer) }
    }
    if !installed.isEmpty { return installed }
    Output.event(["event": "downloading", "locale": first.locale.identifier(.bcp47)])
    do {
      try await first.install()
    } catch let error as RecognitionError {
      throw error
    } catch {
      throw RecognitionError.notDownloaded
    }
    return [first]
  }


  /// The permissions as macOS already knows them. Asking never prompts; only `listen` itself
  /// may, so the composer can say why it is grey before the microphone is opened.
  static func permissionStatuses() -> (speech: String, microphone: String) {
    func name(_ status: SFSpeechRecognizerAuthorizationStatus) -> String {
      switch status {
      case .authorized: return "authorized"
      case .denied: return "denied"
      case .restricted: return "restricted"
      case .notDetermined: return "not-determined"
      @unknown default: return "not-determined"
      }
    }
    func name(_ status: AVAuthorizationStatus) -> String {
      switch status {
      case .authorized: return "authorized"
      case .denied: return "denied"
      case .restricted: return "restricted"
      case .notDetermined: return "not-determined"
      @unknown default: return "not-determined"
      }
    }
    return (
      name(SFSpeechRecognizer.authorizationStatus()),
      name(AVCaptureDevice.authorizationStatus(for: .audio))
    )
  }

  /// Prepares the recognizers, asking for Speech Recognition once if they need it.
  private static func prepare(_ race: MultiLocaleRecognizer) async throws {
    do {
      try await race.prepare()
    } catch let error as RecognitionError
      where error.code == "failed" && SFSpeechRecognizer.authorizationStatus() == .notDetermined
    {
      let status = await withCheckedContinuation { continuation in
        SFSpeechRecognizer.requestAuthorization { continuation.resume(returning: $0) }
      }
      guard status == .authorized else { throw RecognitionError.speechOff }
      try await race.prepare()
    }
  }

  private static func requireMicrophone() async throws {
    switch AVCaptureDevice.authorizationStatus(for: .audio) {
    case .authorized:
      return
    case .notDetermined:
      if await AVCaptureDevice.requestAccess(for: .audio) { return }
      throw RecognitionError.microphoneBlocked
    default:
      throw RecognitionError.microphoneBlocked
    }
  }
}

/// The microphone's audio: kept from the start for the silence check, held back until the
/// recognizers are ready, then passed on as it comes; and a level for the waveform.
final class Feed: @unchecked Sendable {
  private let lock = NSLock()
  private var target: MultiLocaleRecognizer?
  private var preRoll: [Float] = []
  private var unmetered: [Float] = []
  private(set) var clip: [Float] {
    get { lock.withLock { recorded } }
    set { lock.withLock { recorded = newValue } }
  }
  private var recorded: [Float] = []

  func receive(_ samples: [Float]) {
    let level: Float? = lock.withLock {
      recorded += samples
      unmetered += samples
      var level: Float?
      if unmetered.count >= Listen.levelSamples {
        level = Levels.level(unmetered)
        unmetered = []
      }
      if let target {
        target.append(samples)
      } else {
        preRoll += samples
        if preRoll.count > Listen.maximumPreRollSamples {
          preRoll.removeFirst(preRoll.count - Listen.maximumPreRollSamples)
        }
      }
      return level
    }
    if let level { Output.event(["event": "level", "level": level]) }
  }

  /// From now on the audio goes to `race`, starting with what was said while it got ready.
  func start(_ race: MultiLocaleRecognizer) {
    race.begin()
    // Under the lock, so nothing the microphone delivers meanwhile goes ahead of it.
    lock.withLock {
      race.append(preRoll)
      preRoll = []
      target = race
    }
  }
}

/// The app's commands, read on a thread of their own, and the microphone's failure: `stop` or
/// the end of the input finishes the dictation, or ends the helper if nothing was recorded yet,
/// and `cancel` ends it at once.
final class Stop: @unchecked Sendable {
  private let lock = NSLock()
  private var recording = false
  private var ended = false
  private var failure: RecognitionError?
  private var waiter: CheckedContinuation<Void, Never>?

  static func listening() -> Stop {
    let stop = Stop()
    Thread.detachNewThread { stop.read() }
    return stop
  }

  private func read() {
    while let line = readLine() {
      let command = line.trimmingCharacters(in: .whitespaces)
      if command == "cancel" { exit(0) }
      if command == "stop" { break }
    }
    end(nil)
  }

  var error: RecognitionError? { lock.withLock { failure } }

  /// False once the app has already stopped it.
  func recordingStarted() -> Bool {
    lock.withLock {
      if ended { return false }
      recording = true
      return true
    }
  }

  func fail(_ error: RecognitionError) {
    end(error)
  }

  private func end(_ error: RecognitionError?) {
    let (waiter, quit) = lock.withLock { () -> (CheckedContinuation<Void, Never>?, Bool) in
      if ended { return (nil, false) }
      ended = true
      failure = error
      let waiter = self.waiter
      self.waiter = nil
      return (waiter, !recording && error == nil)
    }
    if quit { exit(0) }
    waiter?.resume()
  }

  func wait() async {
    await withCheckedContinuation { (continuation: CheckedContinuation<Void, Never>) in
      let done = lock.withLock { () -> Bool in
        if ended { return true }
        waiter = continuation
        return false
      }
      if done { continuation.resume() }
    }
  }
}
