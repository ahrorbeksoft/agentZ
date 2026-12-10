// Which languages to listen in, and which of them the speaker is using: ported from Dictator's
// DictationLanguages.swift (MIT, Telegram Messenger LLP). The candidates are the Mac's languages
// and keyboards, and a recognizer runs in each until the race picks the one that's winning.
import Carbon
import Foundation
import NaturalLanguage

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

enum LanguageText {
  static let opening: Set<Character> = ["(", "[", "{", "«", "“", "‘", "\"", "'", "@", "#", "/"]
  static let closing: Set<Character> = [".", ",", "!", "?", ";", ":", ")", "]", "}", "»", "”", "’", "…"]
  static let primaryRegion: [String: String] = [
    "en": "us", "es": "es", "pt": "br", "zh": "cn", "ar": "sa", "uk": "ua", "ja": "jp", "ko": "kr",
    "sv": "se", "da": "dk", "he": "il", "el": "gr", "cs": "cz", "hi": "in", "vi": "vn", "ms": "my",
    "ca": "es", "nb": "no", "yue": "cn", "wuu": "cn", "fa": "ir", "kk": "kz", "et": "ee",
  ]

  static func clean(_ text: String) -> String {
    text.trimmingCharacters(in: .whitespacesAndNewlines)
  }

  static func join(_ head: String, _ tail: String) -> String {
    guard let last = head.last, let first = tail.first else { return head + tail }
    if last.isWhitespace || first.isWhitespace || closing.contains(first) || opening.contains(last) {
      return head + tail
    }
    return head + " " + tail
  }

  static func split(_ text: String) -> [String] {
    text.split(whereSeparator: { $0.isWhitespace }).map(String.init)
  }

  static func comparable(_ word: Substring) -> String {
    String(word).lowercased().trimmingCharacters(in: .punctuationCharacters.union(.symbols))
  }

  static func languageCode(of identifier: String) -> String {
    let key = normalize(identifier)
    return key.split(separator: "-").first.map(String.init) ?? key
  }

  static let plausibilityMinimum = 10

  /// How likely `text` is in `language` rather than the other candidates', once it has enough
  /// letters to tell.
  static func plausibility(_ text: String, language: String, among languages: [String]) -> Double? {
    let letters = text.unicodeScalars.filter { CharacterSet.letters.contains($0) }.count
    let constraints = Array(Set(languages)).map { NLLanguage(rawValue: $0) }
    guard letters >= plausibilityMinimum, constraints.count > 1 else { return nil }
    let recognizer = NLLanguageRecognizer()
    recognizer.languageConstraints = constraints
    recognizer.processString(text)
    let hypotheses = recognizer.languageHypotheses(withMaximum: constraints.count)
    return hypotheses[NLLanguage(rawValue: language)] ?? 0
  }

  static func score(stability: Double, confidence: Double?, plausibility: Double?, priority: Int)
    -> Double
  {
    let bonus = priority == 0 ? 0.02 : 0
    return stability * 0.4 + (confidence ?? 0.5) * 0.3 + (plausibility ?? 0.5) * 0.3 + bonus
  }

  static func resolveLocale(_ identifier: String, supported: [String]) -> String? {
    let normalized = supported.map { (original: $0, key: normalize($0)) }
    let key = normalize(identifier)
    if let match = normalized.first(where: { $0.key == key }) { return match.original }
    let parts = key.split(separator: "-").map(String.init)
    guard let language = parts.first, !language.isEmpty else { return nil }
    let candidates = normalized.filter { $0.key == language || $0.key.hasPrefix(language + "-") }
    if candidates.isEmpty { return nil }
    if parts.count > 1, let region = parts.last,
      let match = candidates.first(where: { $0.key.hasSuffix("-" + region) })
    {
      return match.original
    }
    let primary = primaryRegion[language] ?? language
    if let match = candidates.first(where: { $0.key == language + "-" + primary }) {
      return match.original
    }
    return candidates.map(\.original).sorted().first
  }

  static func words(_ text: String) -> [String] {
    text.lowercased().components(separatedBy: CharacterSet.alphanumerics.inverted).filter {
      !$0.isEmpty
    }
  }

  static func normalize(_ identifier: String) -> String {
    let base =
      identifier.split(separator: "@", maxSplits: 1, omittingEmptySubsequences: false).first.map(
        String.init) ?? identifier
    return base.replacingOccurrences(of: "_", with: "-").lowercased()
  }
}

/// How much of a recognizer's earlier words its next update keeps: a recognizer hearing its own
/// language revises less.
struct Stability: Equatable {
  private var total: Double = 0
  private var samples = 0

  var value: Double {
    samples == 0 ? 0.5 : total / Double(samples)
  }

  mutating func update(previous: String, current: String) {
    let old = LanguageText.words(previous)
    let new = LanguageText.words(current)
    let compared = min(old.count - 1, new.count)
    guard compared > 0 else { return }
    var kept = 0
    while kept < compared, old[kept] == new[kept] { kept += 1 }
    total += Double(kept) / Double(compared)
    samples += 1
  }
}

enum LanguageCandidates {
  /// Recognizers run at once.
  static let parallel = 2
  /// Languages looked at for them.
  static let surveyed = 3

  static func build(
    explicit: String?, last: String?, preferred: [String], keyboards: [String],
    supported: [String], limit: Int = surveyed
  ) -> [String] {
    let wanted: [String]
    if let explicit, !explicit.isEmpty {
      wanted = [explicit]
    } else {
      wanted = (last.map { [$0] } ?? []) + preferred + keyboards
    }
    var result: [String] = []
    var languages = Set<String>()
    for identifier in wanted where result.count < limit {
      guard let resolved = LanguageText.resolveLocale(identifier, supported: supported) else {
        continue
      }
      if languages.insert(LanguageText.languageCode(of: resolved)).inserted {
        result.append(resolved)
      }
    }
    return result
  }

  /// The languages of the Mac's keyboard layouts.
  static func keyboardLanguages() -> [String] {
    guard let list = TISCreateInputSourceList(nil, false)?.takeRetainedValue() as? [TISInputSource]
    else { return [] }
    var result: [String] = []
    for source in list {
      guard let category = property(source, kTISPropertyInputSourceCategory) as? String,
        category == (kTISCategoryKeyboardInputSource as String)
      else { continue }
      if let languages = property(source, kTISPropertyInputSourceLanguages) as? [String],
        let first = languages.first, !result.contains(first)
      {
        result.append(first)
      }
    }
    return result
  }

  private static func property(_ source: TISInputSource, _ key: CFString) -> AnyObject? {
    guard let pointer = TISGetInputSourceProperty(source, key) else { return nil }
    return Unmanaged<AnyObject>.fromOpaque(pointer).takeUnretainedValue()
  }
}

/// Which candidate language is winning, from how stable, confident and plausible each one's
/// transcript is; decided once one leads by a margin after 1.5 s of speech, or at 6 s.
struct LanguageRace: Equatable {
  static let decisionDelay = 1_500 * Clock.millisecond
  static let forcedDecisionDelay = 6_000 * Clock.millisecond
  static let margin = 0.12

  struct Candidate: Equatable {
    var locale: String
    var priority: Int
    var committed = ""
    var volatile = ""
    var stability = Stability()
    var confidence: Double?
    var plausibility: Double?
    var dropped = false

    var text: String { LanguageText.join(committed, volatile) }

    var score: Double {
      LanguageText.score(
        stability: stability.value, confidence: confidence, plausibility: plausibility,
        priority: priority)
    }

    var language: String { LanguageText.languageCode(of: locale) }
  }

  struct Step: Equatable {
    var publish = false
    var decided: Int?
    var losers: [Int] = []
  }

  private(set) var candidates: [Candidate]
  private(set) var leader = 0
  private(set) var winner: Int?
  private(set) var speechStart: UInt64?

  init(locales: [String]) {
    candidates = locales.enumerated().map { Candidate(locale: $0.element, priority: $0.offset) }
    if candidates.count == 1 { winner = 0 }
  }

  var live: [Int] {
    candidates.indices.filter { !candidates[$0].dropped }
  }

  var current: Candidate? {
    candidates.indices.contains(winner ?? leader) ? candidates[winner ?? leader] : nil
  }

  mutating func update(
    _ index: Int, committed: String, volatile: String, confidence: Double?, at now: UInt64
  ) -> Step {
    guard candidates.indices.contains(index), !candidates[index].dropped else { return Step() }
    if let winner {
      guard winner == index else { return Step() }
      candidates[index].committed = committed
      candidates[index].volatile = volatile
      return Step(publish: true)
    }
    let previous = candidates[index].text
    candidates[index].committed = committed
    candidates[index].volatile = volatile
    candidates[index].stability.update(previous: previous, current: candidates[index].text)
    if let confidence {
      candidates[index].confidence =
        candidates[index].confidence.map { $0 * 0.6 + confidence * 0.4 } ?? confidence
    }
    candidates[index].plausibility = LanguageText.plausibility(
      candidates[index].text, language: candidates[index].language,
      among: candidates.map(\.language))
    if speechStart == nil, !candidates[index].text.isEmpty { speechStart = now }
    let before = leader
    if let best = best() { leader = best }
    var step = Step(publish: leader != before || index == leader)
    if let decided = evaluate(now: now) { step = decide(decided) }
    return step
  }

  mutating func evaluate(now: UInt64) -> Int? {
    guard winner == nil, let speechStart, live.count > 1 else { return nil }
    let elapsed = Clock.since(now, speechStart)
    guard elapsed >= Self.decisionDelay else { return nil }
    let runnerUp = live.filter { $0 != leader }.map { candidates[$0].score }.max() ?? 0
    if candidates[leader].score - runnerUp >= Self.margin || elapsed >= Self.forcedDecisionDelay {
      return leader
    }
    return nil
  }

  mutating func decide(_ index: Int) -> Step {
    guard winner == nil, candidates.indices.contains(index) else { return Step() }
    winner = index
    leader = index
    let losers = live.filter { $0 != index }
    for loser in losers { candidates[loser].dropped = true }
    return Step(publish: true, decided: index, losers: losers)
  }

  mutating func drop(_ index: Int) -> Step {
    guard candidates.indices.contains(index), !candidates[index].dropped, winner != index else {
      return Step()
    }
    candidates[index].dropped = true
    guard winner == nil else { return Step() }
    let remaining = live
    if remaining.count == 1 { return decide(remaining[0]) }
    if leader == index, let first = remaining.first {
      leader = best() ?? first
      return Step(publish: true)
    }
    return Step()
  }

  mutating func settle(finals: [Int: String]) -> Int? {
    if let winner { return winner }
    for (index, text) in finals where candidates.indices.contains(index) && !candidates[index].dropped {
      if candidates[index].text.isEmpty, !text.isEmpty {
        candidates[index].committed = text
        candidates[index].volatile = ""
        candidates[index].plausibility = LanguageText.plausibility(
          text, language: candidates[index].language, among: candidates.map(\.language))
      }
    }
    let heard = live.filter { !(finals[$0] ?? "").isEmpty }
    let pool = heard.isEmpty ? live : heard
    guard
      let chosen = pool.max(by: {
        candidates[$0].score < candidates[$1].score
          || (candidates[$0].score == candidates[$1].score && $0 > $1)
      })
    else { return nil }
    _ = decide(chosen)
    return chosen
  }

  func best() -> Int? {
    live.filter { !candidates[$0].text.isEmpty }.max {
      candidates[$0].score < candidates[$1].score
        || (candidates[$0].score == candidates[$1].score && $0 > $1)
    }
  }
}
