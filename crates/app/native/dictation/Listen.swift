// One dictation's microphone: the candidate languages, the audio, resampled to 16 kHz mono and
// passed on as it comes for the app to recognize with tinyasr, and a level for the waveform.
import AVFoundation
import Foundation

struct ListenOptions {
  /// The input device's CoreAudio UID, or nil for the automatic choice.
  var microphone: String?
}

/// Why a dictation failed; `code` is what the app tells apart.
struct RecognitionError: Error {
  var code: String
  var message: String
  var exitCode: ExitCode = .failure

  static let microphoneBlocked = RecognitionError(
    code: "microphone-blocked",
    message:
      "Microphone access is required for voice input. Allow access in System Settings › Privacy & Security › Microphone and try again.",
    exitCode: .microphoneBlocked)
  static let microphoneUnavailable = RecognitionError(
    code: "microphone-failed", message: "The microphone isn't available.")
  static let microphoneFailed = RecognitionError(
    code: "microphone-failed",
    message: "The microphone stopped working. Check that it's connected, then try again.")
}

/// 16 kHz mono, what the microphone delivers and tinyasr takes.
enum AudioFormat {
  static let sampleRate: Double = 16_000
  static let canonical = AVAudioFormat(
    commonFormat: .pcmFormatFloat32, sampleRate: sampleRate, channels: 1, interleaved: false)!
}

enum Listen {
  /// How often the waveform gets a level.
  static let levelSamples = 1_600

  static func run(_ options: ListenOptions) async throws {
    // From the start, so the app closing the helper's input ends it whatever it's waiting on.
    let stop = Stop.listening()
    Output.event(["event": "languages", "languages": Languages.candidates()])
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
    Output.event(["event": "recording"])
    await stop.wait()
    // Every sample the microphone gave is out once it has stopped.
    microphone.stop()
    feed.flush()
    if let error = stop.error { throw error }
    Output.event(["event": "stopped"])
  }

  /// The microphone's permission as macOS already knows it. Asking never prompts; only `listen`
  /// itself may, so the composer can say why it is grey before the microphone is opened.
  static func microphonePermission() -> String {
    switch AVCaptureDevice.authorizationStatus(for: .audio) {
    case .authorized: return "authorized"
    case .denied: return "denied"
    case .restricted: return "restricted"
    case .notDetermined: return "not-determined"
    @unknown default: return "not-determined"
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

/// The microphone's audio, printed as it comes (little-endian 32-bit floats in base64), and a
/// level for the waveform.
final class Feed: @unchecked Sendable {
  /// About 100 ms of audio a line.
  static let chunkSamples = 1_600

  private let lock = NSLock()
  private var pending: [Float] = []
  private var unmetered: [Float] = []

  func receive(_ samples: [Float]) {
    let (chunk, level): ([Float]?, Float?) = lock.withLock {
      pending += samples
      unmetered += samples
      var level: Float?
      if unmetered.count >= Listen.levelSamples {
        level = Levels.level(unmetered)
        unmetered = []
      }
      guard pending.count >= Feed.chunkSamples else { return (nil, level) }
      defer { pending = [] }
      return (pending, level)
    }
    if let chunk { Feed.print(chunk) }
    if let level { Output.event(["event": "level", "level": level]) }
  }

  /// What's left, once the microphone has stopped.
  func flush() {
    let rest = lock.withLock { () -> [Float] in
      defer { pending = [] }
      return pending
    }
    if !rest.isEmpty { Feed.print(rest) }
  }

  private static func print(_ samples: [Float]) {
    let data = samples.withUnsafeBufferPointer { buffer in
      Data(buffer: buffer)  // Apple's Macs are little-endian, as the app reads them.
    }
    Output.event(["event": "audio", "samples": data.base64EncodedString()])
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
