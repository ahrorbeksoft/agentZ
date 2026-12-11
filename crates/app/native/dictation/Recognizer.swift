// One language's recognizer, ported from Dictator's AppleAnalyzerRecognizer.swift (MIT, Telegram
// Messenger LLP): Apple's DictationTranscriber, with punctuation, volatile results and
// confidence, or its SpeechTranscriber for a language DictationTranscriber lacks, fed 16 kHz
// mono audio. Unlike Dictator, which downloads models ahead, it downloads a missing model
// before its first use, as t3code's helper does.
@preconcurrency import AVFoundation
import CoreMedia
import Foundation
import Speech

/// Why a dictation failed, in Dictator's words; `code` is what the app tells apart.
struct RecognitionError: Error {
  var code: String
  var message: String
  var exitCode: ExitCode = .failure

  static let appleUnavailable = "This Mac can't transcribe your language."

  static let noSpeech = RecognitionError(code: "no-speech", message: "agentZ didn't hear any words.")
  static let timedOut = RecognitionError(code: "timed-out", message: "Transcribing took too long.")
  static let unavailable = RecognitionError(
    code: "unavailable", message: appleUnavailable, exitCode: .unavailable)
  static let unsupportedLanguage = RecognitionError(
    code: "language-unsupported", message: appleUnavailable, exitCode: .unsupportedLocale)
  static let notDownloaded = RecognitionError(
    code: "model-missing", message: "The speech model isn't downloaded yet.")
  static let speechOff = RecognitionError(
    code: "speech-blocked",
    message: "Speech Recognition is off. Turn it on in System Settings › Privacy & Security.")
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

  static func failed(_ reason: String) -> RecognitionError {
    RecognitionError(code: "failed", message: reason)
  }
}

enum EngineKind {
  case dictationTranscriber
  case speechTranscriber
}

/// What the app shows: the words decided, and those still being heard.
struct TranscriptUpdate {
  var committed = ""
  var volatile = ""
  var confidence: Double?
}

/// 16 kHz mono, what the microphone delivers and the recognizers take.
enum AudioFormat {
  static let sampleRate: Double = 16_000
  static let canonical = AVAudioFormat(
    commonFormat: .pcmFormatFloat32, sampleRate: sampleRate, channels: 1, interleaved: false)!
}

final class Recognizer: @unchecked Sendable {
  static let feedSamples = 1_920
  static let minimumDeadline: TimeInterval = 2
  static let prepareDeadline: TimeInterval = 15 * 60
  static let wholeClipDeadline: TimeInterval = 2 * 60

  struct Prepared: @unchecked Sendable {
    let module: any SpeechModule
    let analyzer: SpeechAnalyzer
    let format: AVAudioFormat
  }

  let kind: EngineKind
  let locale: Locale
  let contextualStrings: [String]
  var onUpdate: (@Sendable (TranscriptUpdate) -> Void)? {
    get { lock.withLock { handler } }
    set { lock.withLock { handler = newValue } }
  }
  private let lock = NSLock()
  private var handler: (@Sendable (TranscriptUpdate) -> Void)?
  private var current: Prepared?
  private var continuation: AsyncStream<AnalyzerInput>.Continuation?
  private var results: Task<String, Error>?
  private var started: Task<Void, Error>?
  private var converter: AVAudioConverter?
  private var pending: [Float] = []
  private var clip: [Float] = []

  init(kind: EngineKind, locale: Locale, contextualStrings: [String]) {
    self.kind = kind
    self.locale = locale
    self.contextualStrings = contextualStrings
  }

  static func module(_ kind: EngineKind, locale: Locale) -> any SpeechModule {
    switch kind {
    case .dictationTranscriber:
      return DictationTranscriber(
        locale: locale, contentHints: [], transcriptionOptions: [.punctuation],
        reportingOptions: [.volatileResults], attributeOptions: [.transcriptionConfidence])
    case .speechTranscriber:
      return SpeechTranscriber(
        locale: locale, transcriptionOptions: [], reportingOptions: [.volatileResults],
        attributeOptions: [])
    }
  }

  /// DictationTranscriber where it has the language, as Dictator prefers it, else
  /// SpeechTranscriber.
  static func kind(for identifier: String) async -> (EngineKind, Locale)? {
    let locale = Locale(identifier: identifier)
    if let match = await DictationTranscriber.supportedLocale(equivalentTo: locale) {
      return (.dictationTranscriber, match)
    }
    if SpeechTranscriber.isAvailable,
      let match = await SpeechTranscriber.supportedLocale(equivalentTo: locale)
    {
      return (.speechTranscriber, match)
    }
    return nil
  }

  static func supportedLocales() async -> [String] {
    var result = await DictationTranscriber.supportedLocales.map { $0.identifier(.bcp47) }
    if SpeechTranscriber.isAvailable {
      for locale in await SpeechTranscriber.supportedLocales.map({ $0.identifier(.bcp47) })
      where !result.contains(locale) {
        result.append(locale)
      }
    }
    return result
  }

  var isInstalled: Bool {
    get async {
      await AssetInventory.status(forModules: [Self.module(kind, locale: locale)]) == .installed
    }
  }

  /// Downloads the language's model the first time it's used.
  func install() async throws {
    let module = Self.module(kind, locale: locale)
    switch await AssetInventory.status(forModules: [module]) {
    case .installed:
      return
    case .supported, .downloading:
      _ = try? await AssetInventory.reserve(locale: locale)
      if let request = try await AssetInventory.assetInstallationRequest(supporting: [module]) {
        try await request.downloadAndInstall()
      }
    case .unsupported:
      throw RecognitionError.unsupportedLanguage
    @unknown default:
      throw RecognitionError.unavailable
    }
  }

  func prepare() async throws {
    do {
      let prepared = try await Self.bounded(Self.prepareDeadline) { [self] in
        try await makePrepared()
      }
      lock.withLock { current = prepared }
    } catch let error as RecognitionError {
      throw error
    } catch {
      switch SFSpeechRecognizer.authorizationStatus() {
      case .denied, .restricted: throw RecognitionError.speechOff
      default: throw RecognitionError.failed(error.localizedDescription)
      }
    }
  }

  func makePrepared() async throws -> Prepared {
    let module = Self.module(kind, locale: locale)
    guard await AssetInventory.status(forModules: [module]) == .installed else {
      throw RecognitionError.notDownloaded
    }
    let format =
      await SpeechAnalyzer.bestAvailableAudioFormat(
        compatibleWith: [module], considering: AudioFormat.canonical) ?? AudioFormat.canonical
    let analyzer = SpeechAnalyzer(
      modules: [module],
      options: SpeechAnalyzer.Options(priority: .userInitiated, modelRetention: .lingering))
    if !contextualStrings.isEmpty {
      let context = AnalysisContext()
      context.contextualStrings[.general] = contextualStrings
      try await analyzer.setContext(context)
    }
    try await analyzer.prepareToAnalyze(in: format)
    return Prepared(module: module, analyzer: analyzer, format: format)
  }

  static func collect(_ module: any SpeechModule, onUpdate: (@Sendable (TranscriptUpdate) -> Void)?)
    async throws -> String
  {
    var transcript = RangeTranscript()
    if let transcriber = module as? SpeechTranscriber {
      for try await result in transcriber.results {
        transcript.add(
          String(result.text.characters), start: result.range.start.seconds,
          end: CMTimeRangeGetEnd(result.range).seconds, final: result.isFinal,
          confidence: confidence(of: result.text))
        onUpdate?(transcript.update)
      }
    } else if let transcriber = module as? DictationTranscriber {
      for try await result in transcriber.results {
        transcript.add(
          String(result.text.characters), start: result.range.start.seconds,
          end: CMTimeRangeGetEnd(result.range).seconds, final: result.isFinal,
          confidence: confidence(of: result.text))
        onUpdate?(transcript.update)
      }
    }
    return transcript.text
  }

  static func confidence(of text: AttributedString) -> Double? {
    var values: [Double] = []
    for run in text.runs {
      if let value = run[AttributeScopes.SpeechAttributes.ConfidenceAttribute.self] {
        values.append(value)
      }
    }
    return values.isEmpty ? nil : values.reduce(0, +) / Double(values.count)
  }

  func begin() {
    guard let prepared = lock.withLock({ current }) else { return }
    let (inputs, continuation) = AsyncStream<AnalyzerInput>.makeStream()
    let module = prepared.module
    let handler = onUpdate
    let results = Task { try await Self.collect(module, onUpdate: handler) }
    let analyzer = prepared.analyzer
    let started = Task { try await analyzer.start(inputSequence: inputs) }
    let converter =
      prepared.format == AudioFormat.canonical
      ? nil : AVAudioConverter(from: AudioFormat.canonical, to: prepared.format)
    lock.withLock {
      self.continuation = continuation
      self.results = results
      self.started = started
      self.converter = converter
      pending = []
      clip = []
    }
  }

  func append(_ samples: [Float]) {
    let chunk: [Float]? = lock.withLock {
      clip += samples
      pending += samples
      guard pending.count >= Self.feedSamples else { return nil }
      let chunk = pending
      pending = []
      return chunk
    }
    if let chunk { feed(chunk) }
  }

  private func feed(_ samples: [Float]) {
    let (continuation, converter, format) = lock.withLock {
      (self.continuation, self.converter, current?.format)
    }
    guard let continuation, let format,
      let buffer = Self.buffer(samples, format: AudioFormat.canonical)
    else { return }
    guard let converter else {
      continuation.yield(AnalyzerInput(buffer: buffer))
      return
    }
    let ratio = format.sampleRate / AudioFormat.sampleRate
    guard
      let output = AVAudioPCMBuffer(
        pcmFormat: format, frameCapacity: AVAudioFrameCount(Double(samples.count) * ratio) + 64)
    else { return }
    var supplied = false
    var error: NSError?
    converter.convert(to: output, error: &error) { _, status in
      if supplied {
        status.pointee = .noDataNow
        return nil
      }
      supplied = true
      status.pointee = .haveData
      return buffer
    }
    if error == nil, output.frameLength > 0 {
      continuation.yield(AnalyzerInput(buffer: output))
    }
  }

  static func buffer(_ samples: [Float], format: AVAudioFormat) -> AVAudioPCMBuffer? {
    guard !samples.isEmpty,
      let buffer = AVAudioPCMBuffer(
        pcmFormat: format, frameCapacity: AVAudioFrameCount(samples.count)),
      let channel = buffer.floatChannelData?[0]
    else { return nil }
    buffer.frameLength = AVAudioFrameCount(samples.count)
    samples.withUnsafeBufferPointer { channel.update(from: $0.baseAddress!, count: samples.count) }
    return buffer
  }

  /// The final transcript; when the analyzer gives none in time, the whole clip again.
  func finish() async throws -> String {
    let rest: [Float] = lock.withLock {
      let rest = pending
      pending = []
      return rest
    }
    feed(rest)
    let (prepared, continuation, results, started, clip) = lock.withLock {
      (current, self.continuation, self.results, self.started, self.clip)
    }
    guard let prepared, let continuation, let results else { throw RecognitionError.unavailable }
    continuation.finish()
    let deadline = max(Self.minimumDeadline, 0.15 * Double(clip.count) / AudioFormat.sampleRate)
    let analyzer = prepared.analyzer
    let streamed = await Self.withDeadline(deadline) {
      try await started?.value
      try await analyzer.finalizeAndFinishThroughEndOfInput()
      return try await results.value
    } onTimeout: {
      await analyzer.cancelAndFinishNow()
      results.cancel()
    }
    switch streamed {
    case .success(let text)?:
      return text
    case .failure(let error)?:
      throw RecognitionError.failed(error.localizedDescription)
    case nil:
      return try await Self.bounded(Self.wholeClipDeadline) { [self] in
        try await transcribeWhole(clip)
      }
    }
  }

  func cancel() async {
    let (prepared, continuation, results) = lock.withLock {
      (current, self.continuation, self.results)
    }
    continuation?.finish()
    if let prepared { await prepared.analyzer.cancelAndFinishNow() }
    results?.cancel()
  }

  func transcribeWhole(_ samples: [Float]) async throws -> String {
    let prepared = try await makePrepared()
    guard let canonical = Self.buffer(samples, format: AudioFormat.canonical) else { return "" }
    let buffer: AVAudioPCMBuffer
    if prepared.format == AudioFormat.canonical {
      buffer = canonical
    } else {
      guard let converter = AVAudioConverter(from: AudioFormat.canonical, to: prepared.format),
        let output = AVAudioPCMBuffer(
          pcmFormat: prepared.format,
          frameCapacity: AVAudioFrameCount(
            Double(samples.count) * prepared.format.sampleRate / AudioFormat.sampleRate) + 64)
      else { throw RecognitionError.timedOut }
      var supplied = false
      var error: NSError?
      converter.convert(to: output, error: &error) { _, status in
        if supplied {
          status.pointee = .endOfStream
          return nil
        }
        supplied = true
        status.pointee = .haveData
        return canonical
      }
      buffer = output
    }
    let module = prepared.module
    let results = Task { try await Self.collect(module, onUpdate: nil) }
    let input = AsyncStream<AnalyzerInput> { continuation in
      continuation.yield(AnalyzerInput(buffer: buffer))
      continuation.finish()
    }
    do {
      if let end = try await prepared.analyzer.analyzeSequence(input) {
        try await prepared.analyzer.finalizeAndFinish(through: end)
      } else {
        await prepared.analyzer.cancelAndFinishNow()
      }
      return try await results.value
    } catch {
      results.cancel()
      await prepared.analyzer.cancelAndFinishNow()
      throw RecognitionError.failed(error.localizedDescription)
    }
  }

  static func bounded<T: Sendable>(
    _ seconds: TimeInterval, _ operation: @escaping @Sendable () async throws -> T
  ) async throws -> T {
    switch await withDeadline(seconds, operation, onTimeout: {}) {
    case .success(let value)?: return value
    case .failure(let error)?: throw error
    case nil: throw RecognitionError.timedOut
    }
  }

  static func withDeadline<T: Sendable>(
    _ seconds: TimeInterval, _ operation: @escaping @Sendable () async throws -> T,
    onTimeout: @escaping @Sendable () async -> Void
  ) async -> Result<T, Error>? {
    let box = DeadlineBox<T>()
    return await withCheckedContinuation { continuation in
      box.install(continuation)
      Task {
        do {
          box.resolve(.success(try await operation()))
        } catch {
          box.resolve(.failure(error))
        }
      }
      Task {
        try? await Task.sleep(nanoseconds: UInt64(seconds * 1e9))
        if box.resolve(nil) { await onTimeout() }
      }
    }
  }
}

final class DeadlineBox<T>: @unchecked Sendable {
  private let lock = NSLock()
  private var continuation: CheckedContinuation<Result<T, Error>?, Never>?

  func install(_ continuation: CheckedContinuation<Result<T, Error>?, Never>) {
    lock.withLock { self.continuation = continuation }
  }

  @discardableResult
  func resolve(_ value: Result<T, Error>?) -> Bool {
    let continuation: CheckedContinuation<Result<T, Error>?, Never>? = lock.withLock {
      let continuation = self.continuation
      self.continuation = nil
      return continuation
    }
    continuation?.resume(returning: value)
    return continuation != nil
  }
}

/// The transcript by its time ranges: a final result replaces the volatile ones it overlaps.
struct RangeTranscript {
  struct Segment {
    var start: Double
    var end: Double
    var text: String
    var final: Bool
  }

  static let edgeSlack = 0.3

  private(set) var segments: [Segment] = []
  private(set) var confidence: Double?

  mutating func add(_ text: String, start: Double, end: Double, final: Bool, confidence: Double?) {
    let text = LanguageText.clean(text)
    if let confidence { self.confidence = confidence }
    var kept: [Segment] = []
    var replaced: [Segment] = []
    for segment in segments {
      let slack = final && !text.isEmpty && !segment.final ? Self.edgeSlack : 0
      let overlaps =
        segment.start == start || (segment.start < end + slack && segment.end > start - slack)
      if overlaps, !segment.final || final {
        replaced.append(segment)
      } else {
        kept.append(segment)
      }
    }
    var value = text
    if final {
      let shown = replaced.filter { !$0.final }.map(\.text).filter { !$0.isEmpty }.joined(
        separator: " ")
      if value.isEmpty || LanguageText.split(value).count * 2 < LanguageText.split(shown).count {
        value = shown.isEmpty ? value : shown
      }
    }
    if !value.isEmpty {
      kept.append(Segment(start: start, end: max(end, start), text: value, final: final))
    }
    segments = kept.sorted { $0.start < $1.start }
  }

  static func joined(_ segments: [Segment]) -> String {
    var result = ""
    var previous: Segment?
    for segment in segments {
      if let previous, !segment.final {
        let words = LanguageText.split(segment.text)
        let tail = LanguageText.split(previous.text).suffix(words.count).map {
          LanguageText.comparable(Substring($0))
        }
        if tail == words.map({ LanguageText.comparable(Substring($0)) }) { continue }
      }
      result = LanguageText.join(result, segment.text)
      previous = segment
    }
    return LanguageText.clean(result)
  }

  var committed: String {
    var parts: [String] = []
    for segment in segments {
      guard segment.final else { break }
      parts.append(segment.text)
    }
    return LanguageText.clean(parts.reduce("") { LanguageText.join($0, $1) })
  }

  var volatile: String {
    let finals = segments.prefix { $0.final }.count
    let rest = Array(segments.dropFirst(finals))
    let anchor = finals > 0 ? [segments[finals - 1]] : []
    let text = Self.joined(anchor + rest)
    guard let last = anchor.first else { return text }
    return LanguageText.clean(
      String(text.dropFirst(min(text.count, LanguageText.clean(last.text).count))))
  }

  var text: String { Self.joined(segments) }

  var update: TranscriptUpdate {
    TranscriptUpdate(committed: committed, volatile: volatile, confidence: confidence)
  }
}
