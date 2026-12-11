// The microphone, ported from Dictator's DictationAudio.swift (MIT, Telegram Messenger LLP):
// its input-device choice (not a Bluetooth mic while there's another, since Bluetooth input
// drops headphones to call quality, and not the built-in one with the lid closed), its
// downmixing and resampling to 16 kHz mono, its restart with backoff when the device or format
// changes, and its loudness and voiced-time measures. Its always-on ring and meters are left out.
import AVFoundation
import CoreAudio
import Foundation
import IOKit

enum Levels {
  static let windowSamples = 480
  static let voicedAboveFloor: Float = 8
  static let voicedMinimumDBFS: Float = -60
  /// Quieter than this all along, a recording is taken for silence (Dictator's threshold).
  static let silenceThreshold: Float = -50

  private static func windowDBFS(_ window: ArraySlice<Float>) -> Float {
    let count = Double(window.count)
    let mean = window.reduce(0) { $0 + Double($1) } / count
    let variance = window.reduce(0) { $0 + (Double($1) - mean) * (Double($1) - mean) } / count
    return Float(20 * log10(max(variance.squareRoot(), 1e-6)))
  }

  static func loudestWindowDBFS(_ samples: [Float]) -> Float {
    var loudest: Float = -120
    var start = 0
    while start < samples.count {
      let end = min(start + windowSamples, samples.count)
      loudest = max(loudest, windowDBFS(samples[start..<end]))
      start = end
    }
    return loudest
  }

  /// How long the speaker was heard: windows 8 dB over the recording's own noise floor.
  static func voicedSeconds(_ samples: [Float]) -> Double {
    var levels: [Float] = []
    var start = 0
    while start + windowSamples <= samples.count {
      levels.append(windowDBFS(samples[start..<(start + windowSamples)]))
      start += windowSamples
    }
    guard !levels.isEmpty else { return 0 }
    let floor = levels.sorted()[levels.count / 5]
    let threshold = max(floor + voicedAboveFloor, voicedMinimumDBFS)
    let voiced = levels.filter { $0 >= threshold }.count
    return Double(voiced * windowSamples) / AudioFormat.sampleRate
  }

  /// From -50 dB (silence) to 0 dB, as 0 to 1, for the composer's waveform.
  static func level(_ samples: [Float]) -> Float {
    guard !samples.isEmpty else { return 0 }
    let rms = (samples.reduce(0) { $0 + $1 * $1 } / Float(samples.count)).squareRoot()
    let decibels = 20 * log10(max(rms, 1e-7))
    return min(max((decibels + 50) / 50, 0), 1)
  }
}

final class Resampler {
  let inputRate: Double
  private let monoFormat: AVAudioFormat
  private let converter: AVAudioConverter?

  init?(rate: Double) {
    guard rate > 0,
      let mono = AVAudioFormat(
        commonFormat: .pcmFormatFloat32, sampleRate: rate, channels: 1, interleaved: false)
    else { return nil }
    inputRate = rate
    monoFormat = mono
    if rate == AudioFormat.sampleRate {
      converter = nil
    } else {
      guard let converter = AVAudioConverter(from: mono, to: AudioFormat.canonical) else {
        return nil
      }
      self.converter = converter
    }
  }

  static func downmix(_ buffer: AVAudioPCMBuffer) -> [Float] {
    let frames = Int(buffer.frameLength)
    let channels = Int(buffer.format.channelCount)
    guard frames > 0, channels > 0, let data = buffer.floatChannelData else { return [] }
    let interleaved = buffer.format.isInterleaved
    var mono = [Float](repeating: 0, count: frames)
    for channel in 0..<channels {
      for frame in 0..<frames {
        mono[frame] += interleaved ? data[0][frame * channels + channel] : data[channel][frame]
      }
    }
    if channels > 1 {
      let scale = 1 / Float(channels)
      for frame in 0..<frames { mono[frame] *= scale }
    }
    return mono
  }

  func convert(mono samples: [Float]) -> [Float] {
    guard !samples.isEmpty else { return [] }
    guard let converter else { return samples }
    guard
      let input = AVAudioPCMBuffer(
        pcmFormat: monoFormat, frameCapacity: AVAudioFrameCount(samples.count)),
      let channel = input.floatChannelData?[0]
    else { return [] }
    input.frameLength = AVAudioFrameCount(samples.count)
    samples.withUnsafeBufferPointer { channel.update(from: $0.baseAddress!, count: samples.count) }
    let capacity =
      AVAudioFrameCount((Double(samples.count) * AudioFormat.sampleRate / inputRate).rounded(.up))
      + 64
    guard let output = AVAudioPCMBuffer(pcmFormat: AudioFormat.canonical, frameCapacity: capacity)
    else { return [] }
    var supplied = false
    var error: NSError?
    converter.convert(to: output, error: &error) { _, status in
      if supplied {
        status.pointee = .noDataNow
        return nil
      }
      supplied = true
      status.pointee = .haveData
      return input
    }
    guard error == nil, let data = output.floatChannelData?[0] else { return [] }
    return Array(UnsafeBufferPointer(start: data, count: Int(output.frameLength)))
  }
}

struct InputDevice: Equatable {
  enum Transport: Equatable {
    case builtIn
    case bluetooth
    case usb
    case virtual
    case other
  }

  var id: AudioDeviceID
  var uid: String
  var name: String
  var transport: Transport

  /// The system's input, unless it's Bluetooth and there's another: the built-in one with the
  /// lid open, else a wired one.
  static func pick(_ devices: [InputDevice], defaultID: AudioDeviceID?, lidClosed: Bool)
    -> InputDevice?
  {
    guard let current = devices.first(where: { $0.id == defaultID }) ?? devices.first else {
      return nil
    }
    guard current.transport == .bluetooth else { return current }
    if !lidClosed, let builtIn = devices.first(where: { $0.transport == .builtIn }) {
      return builtIn
    }
    if let wired = devices.first(where: { $0.transport == .usb || $0.transport == .other }) {
      return wired
    }
    return current
  }
}

enum AudioDevices {
  static func uint32(_ object: AudioObjectID, _ selector: AudioObjectPropertySelector) -> UInt32? {
    var address = AudioObjectPropertyAddress(
      mSelector: selector, mScope: kAudioObjectPropertyScopeGlobal,
      mElement: kAudioObjectPropertyElementMain)
    var value: UInt32 = 0
    var size = UInt32(MemoryLayout<UInt32>.size)
    return AudioObjectGetPropertyData(object, &address, 0, nil, &size, &value) == noErr
      ? value : nil
  }

  static func string(_ object: AudioObjectID, _ selector: AudioObjectPropertySelector) -> String? {
    var address = AudioObjectPropertyAddress(
      mSelector: selector, mScope: kAudioObjectPropertyScopeGlobal,
      mElement: kAudioObjectPropertyElementMain)
    var value: Unmanaged<CFString>?
    var size = UInt32(MemoryLayout<Unmanaged<CFString>?>.size)
    let status = withUnsafeMutablePointer(to: &value) {
      AudioObjectGetPropertyData(object, &address, 0, nil, &size, $0)
    }
    guard status == noErr, let value else { return nil }
    return value.takeRetainedValue() as String
  }

  static var defaultInput: AudioDeviceID? {
    uint32(AudioObjectID(kAudioObjectSystemObject), kAudioHardwarePropertyDefaultInputDevice)
      .flatMap { $0 == 0 ? nil : $0 }
  }

  static func inputs() -> [InputDevice] {
    var address = AudioObjectPropertyAddress(
      mSelector: kAudioHardwarePropertyDevices, mScope: kAudioObjectPropertyScopeGlobal,
      mElement: kAudioObjectPropertyElementMain)
    var size: UInt32 = 0
    guard
      AudioObjectGetPropertyDataSize(
        AudioObjectID(kAudioObjectSystemObject), &address, 0, nil, &size) == noErr
    else { return [] }
    var ids = [AudioDeviceID](repeating: 0, count: Int(size) / MemoryLayout<AudioDeviceID>.size)
    guard
      AudioObjectGetPropertyData(
        AudioObjectID(kAudioObjectSystemObject), &address, 0, nil, &size, &ids) == noErr
    else { return [] }
    return ids.compactMap { id in
      var streams = AudioObjectPropertyAddress(
        mSelector: kAudioDevicePropertyStreams, mScope: kAudioDevicePropertyScopeInput,
        mElement: kAudioObjectPropertyElementMain)
      var streamSize: UInt32 = 0
      guard AudioObjectGetPropertyDataSize(id, &streams, 0, nil, &streamSize) == noErr,
        streamSize > 0, let uid = string(id, kAudioDevicePropertyDeviceUID)
      else { return nil }
      return InputDevice(
        id: id, uid: uid, name: string(id, kAudioObjectPropertyName) ?? uid,
        transport: transport(uint32(id, kAudioDevicePropertyTransportType) ?? 0))
    }
  }

  static func transport(_ value: UInt32) -> InputDevice.Transport {
    switch value {
    case kAudioDeviceTransportTypeBuiltIn: return .builtIn
    case kAudioDeviceTransportTypeBluetooth, kAudioDeviceTransportTypeBluetoothLE: return .bluetooth
    case kAudioDeviceTransportTypeUSB: return .usb
    case kAudioDeviceTransportTypeVirtual, kAudioDeviceTransportTypeAggregate,
      kAudioDeviceTransportTypeAutoAggregate:
      return .virtual
    default: return .other
    }
  }

  static var lidClosed: Bool {
    let root = IOServiceGetMatchingService(kIOMainPortDefault, IOServiceMatching("IOPMrootDomain"))
    guard root != 0 else { return false }
    defer { IOObjectRelease(root) }
    let value = IORegistryEntryCreateCFProperty(
      root, "AppleClamshellState" as CFString, kCFAllocatorDefault, 0)?.takeRetainedValue()
    return (value as? Bool) ?? false
  }

  static func chosen(preferredUID: String? = nil) -> InputDevice? {
    let devices = inputs()
    if let preferredUID, let preferred = devices.first(where: { $0.uid == preferredUID }) {
      return preferred
    }
    return InputDevice.pick(devices, defaultID: defaultInput, lidClosed: lidClosed)
  }
}

/// Dictator's restart policy: a change within a second of our own start is ours; otherwise
/// restart, waiting longer the more restarts there were in the last 10 s, and give up after 20
/// failed ones.
enum MicrophonePolicy {
  static let settle = Clock.second
  static let firstRetry = 250 * Clock.millisecond
  static let maximumRetry = 2 * Clock.second
  static let restartWindow = 10 * Clock.second
  static let maximumFailures = 20

  static func backoff(recentRestarts: Int) -> UInt64 {
    guard recentRestarts > 0 else { return 0 }
    return min(firstRetry << UInt64(min(recentRestarts - 1, 8)), maximumRetry)
  }
}

/// Delivers 16 kHz mono samples from the chosen input until stopped.
final class Microphone: @unchecked Sendable {
  static let tapFrames: AVAudioFrameCount = 1024

  private let queue = DispatchQueue(label: "dev.agentz.dictation.microphone", qos: .userInitiated)
  private let onSamples: ([Float]) -> Void
  private let onFailure: (RecognitionError) -> Void
  private var engine = AVAudioEngine()
  private var observer: NSObjectProtocol?
  private var deviceListeners: [(AudioObjectPropertyAddress, AudioObjectPropertyListenerBlock)] = []
  private var resampler: Resampler?
  private var wanted = false
  private var startedAt: UInt64 = 0
  private var startedRate: Double = 0
  private var startedUID: String?
  private var restartTimes: [UInt64] = []
  private var failures = 0
  private var restartGeneration = 0
  private let preferredUID: String?

  init(
    preferredUID: String?, onSamples: @escaping ([Float]) -> Void,
    onFailure: @escaping (RecognitionError) -> Void
  ) {
    self.preferredUID = preferredUID
    self.onSamples = onSamples
    self.onFailure = onFailure
  }

  func start() throws {
    try queue.sync {
      wanted = true
      observe(engine)
      listenForDevices()
      try open(restart: false)
    }
  }

  func stop() {
    queue.sync {
      wanted = false
      restartGeneration += 1
      halt()
      if let observer { NotificationCenter.default.removeObserver(observer) }
      observer = nil
      for (address, block) in deviceListeners {
        var address = address
        AudioObjectRemovePropertyListenerBlock(
          AudioObjectID(kAudioObjectSystemObject), &address, queue, block)
      }
      deviceListeners = []
    }
  }

  private func observe(_ engine: AVAudioEngine) {
    if let observer { NotificationCenter.default.removeObserver(observer) }
    observer = NotificationCenter.default.addObserver(
      forName: .AVAudioEngineConfigurationChange, object: engine, queue: nil
    ) { [weak self] _ in
      self?.queue.async { self?.configurationChanged() }
    }
  }

  private func halt() {
    engine.inputNode.removeTap(onBus: 0)
    if engine.isRunning { engine.stop() }
  }

  private func currentDevice() -> AudioDeviceID? {
    guard let unit = engine.inputNode.audioUnit else { return nil }
    var id = AudioDeviceID(0)
    var size = UInt32(MemoryLayout<AudioDeviceID>.size)
    guard
      AudioUnitGetProperty(
        unit, kAudioOutputUnitProperty_CurrentDevice, kAudioUnitScope_Global, 0, &id, &size)
        == noErr, id != 0
    else { return nil }
    return id
  }

  private func open(restart: Bool) throws {
    let input = engine.inputNode
    let choice = AudioDevices.chosen(preferredUID: preferredUID)
    if let choice, let unit = input.audioUnit, currentDevice() != choice.id {
      var id = choice.id
      AudioUnitSetProperty(
        unit, kAudioOutputUnitProperty_CurrentDevice, kAudioUnitScope_Global, 0, &id,
        UInt32(MemoryLayout<AudioDeviceID>.size))
    }
    let format = input.outputFormat(forBus: 0)
    guard format.sampleRate > 0, format.channelCount > 0 else {
      throw RecognitionError.microphoneUnavailable
    }
    input.installTap(onBus: 0, bufferSize: Self.tapFrames, format: format) {
      [weak self] buffer, _ in
      let mono = Resampler.downmix(buffer)
      let rate = buffer.format.sampleRate
      self?.queue.async { self?.deliver(mono, rate: rate) }
    }
    engine.prepare()
    do {
      try engine.start()
    } catch {
      input.removeTap(onBus: 0)
      throw RecognitionError.microphoneUnavailable
    }
    startedAt = Clock.now()
    startedRate = format.sampleRate
    startedUID = currentDevice().flatMap { AudioDevices.string($0, kAudioDevicePropertyDeviceUID) }
      ?? choice?.uid
  }

  private func deliver(_ mono: [Float], rate: Double) {
    guard wanted else { return }
    if resampler?.inputRate != rate { resampler = Resampler(rate: rate) }
    guard let samples = resampler?.convert(mono: mono), !samples.isEmpty else { return }
    onSamples(samples)
  }

  private func configurationChanged() {
    guard wanted else { return }
    let running = engine.isRunning
    let sinceStart = Clock.since(Clock.now(), startedAt)
    if sinceStart >= MicrophonePolicy.settle {
      failures = 0
    } else if !running {
      failures += 1
    }
    if running, sinceStart < MicrophonePolicy.settle { return }
    if running, engine.inputNode.outputFormat(forBus: 0).sampleRate == startedRate,
      AudioDevices.chosen(preferredUID: preferredUID)?.uid == startedUID
    {
      return
    }
    scheduleRestart()
  }

  private func devicesChanged() {
    guard wanted, let choice = AudioDevices.chosen(preferredUID: preferredUID), choice.uid != startedUID else { return }
    // A new engine, so it opens on the newly chosen device.
    halt()
    engine = AVAudioEngine()
    observe(engine)
    scheduleRestart()
  }

  private func scheduleRestart() {
    let now = Clock.now()
    restartTimes = restartTimes.filter { Clock.since(now, $0) < MicrophonePolicy.restartWindow }
    let delay = MicrophonePolicy.backoff(recentRestarts: restartTimes.count)
    restartTimes.append(now)
    restartGeneration += 1
    let generation = restartGeneration
    queue.asyncAfter(deadline: .now() + .nanoseconds(Int(delay))) { [weak self] in
      guard let self, self.wanted, self.restartGeneration == generation else { return }
      self.halt()
      do {
        try self.open(restart: true)
      } catch {
        self.failures += 1
        if self.failures >= MicrophonePolicy.maximumFailures {
          self.wanted = false
          self.onFailure(.microphoneFailed)
        } else {
          self.scheduleRestart()
        }
      }
    }
  }

  private func listenForDevices() {
    guard deviceListeners.isEmpty else { return }
    for selector in [kAudioHardwarePropertyDefaultInputDevice, kAudioHardwarePropertyDevices] {
      var address = AudioObjectPropertyAddress(
        mSelector: selector, mScope: kAudioObjectPropertyScopeGlobal,
        mElement: kAudioObjectPropertyElementMain)
      let block: AudioObjectPropertyListenerBlock = { [weak self] _, _ in self?.devicesChanged() }
      if AudioObjectAddPropertyListenerBlock(
        AudioObjectID(kAudioObjectSystemObject), &address, queue, block) == noErr
      {
        deviceListeners.append((address, block))
      }
    }
  }
}
