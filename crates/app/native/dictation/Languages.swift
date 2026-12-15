// The languages a dictation may be in, most likely first, as Telegram's DictationLanguages.collect
// finds them on Android: the keyboard's languages, the current one first; without any, the Mac's
// own languages. The app's tinyasr routes start from them.
import Carbon
import Foundation

enum Clock {
  static let millisecond: UInt64 = 1_000_000
  static let second: UInt64 = 1_000_000_000

  static func now() -> UInt64 {
    clock_gettime_nsec_np(CLOCK_UPTIME_RAW)
  }

  static func since(_ now: UInt64, _ start: UInt64) -> UInt64 {
    now > start ? now - start : 0
  }
}

enum Languages {
  /// One tag for each language, the current keyboard's first.
  static func candidates() -> [String] {
    var result: [String] = []
    var seen = Set<String>()
    func add(_ tag: String?) {
      guard let tag, !tag.isEmpty else { return }
      let language = Locale(identifier: tag).language.languageCode?.identifier ?? tag
      if seen.insert(language).inserted { result.append(tag) }
    }
    if let current = TISCopyCurrentKeyboardInputSource()?.takeRetainedValue() {
      add(firstLanguage(current))
    }
    for source in keyboards() { add(firstLanguage(source)) }
    if result.isEmpty {
      for tag in Locale.preferredLanguages { add(tag) }
      add(Locale.current.identifier(.bcp47))
    }
    return result
  }

  private static func keyboards() -> [TISInputSource] {
    guard let list = TISCreateInputSourceList(nil, false)?.takeRetainedValue() as? [TISInputSource]
    else { return [] }
    return list.filter {
      property($0, kTISPropertyInputSourceCategory) as? String
        == (kTISCategoryKeyboardInputSource as String)
    }
  }

  private static func firstLanguage(_ source: TISInputSource) -> String? {
    (property(source, kTISPropertyInputSourceLanguages) as? [String])?.first
  }

  private static func property(_ source: TISInputSource, _ key: CFString) -> AnyObject? {
    guard let pointer = TISGetInputSourceProperty(source, key) else { return nil }
    return Unmanaged<AnyObject>.fromOpaque(pointer).takeUnretainedValue()
  }
}
