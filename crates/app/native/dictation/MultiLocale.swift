// A recognizer in each candidate language at once, publishing the one the race says is winning
// and stopping the others once it's decided: ported from Dictator's MultiLocaleRecognizer.swift
// (MIT, Telegram Messenger LLP).
import Foundation

final class MultiLocaleRecognizer: @unchecked Sendable {
  private let lock = NSLock()
  private let children: [Recognizer]
  private var race: LanguageRace
  private let onUpdate: @Sendable (TranscriptUpdate, String) -> Void

  /// `onUpdate` gets the transcript to show and its language.
  init(_ children: [Recognizer], onUpdate: @escaping @Sendable (TranscriptUpdate, String) -> Void) {
    self.children = children
    self.onUpdate = onUpdate
    race = LanguageRace(locales: children.map { $0.locale.identifier(.bcp47) })
  }

  /// The winning language so far, or the first candidate's.
  var language: String {
    lock.withLock { race.current?.locale ?? race.candidates.first?.locale ?? "" }
  }

  /// Prepares every candidate; one that can't be is dropped, and only if none can is it an error.
  func prepare() async throws {
    let tasks = children.map { child in
      Task { () -> Error? in
        do {
          try await child.prepare()
          return nil
        } catch {
          return error
        }
      }
    }
    var failures: [Int: Error] = [:]
    for index in tasks.indices {
      if let error = await tasks[index].value { failures[index] = error }
    }
    guard failures.count < children.count else {
      throw failures.sorted { $0.key < $1.key }.first?.value ?? RecognitionError.unavailable
    }
    let steps = lock.withLock { failures.keys.sorted().map { race.drop($0) } }
    for step in steps { cancelLosers(step.losers) }
  }

  func begin() {
    let live = Set(lock.withLock { race.live })
    for index in children.indices where live.contains(index) {
      children[index].onUpdate = { [weak self] update in self?.received(update, from: index) }
      children[index].begin()
    }
  }

  func append(_ samples: [Float]) {
    let live = lock.withLock { race.live }
    for index in live { children[index].append(samples) }
  }

  func finish() async throws -> String {
    let live = lock.withLock { race.live }
    let tasks = live.map { index in
      let child = children[index]
      return Task { try await child.finish() }
    }
    var results: [Int: Result<String, Error>] = [:]
    for (index, task) in zip(live, tasks) { results[index] = await task.result }
    let finals = results.compactMapValues { try? $0.get() }
    let chosen = lock.withLock { race.settle(finals: finals) }
    guard let chosen, let result = results[chosen] else {
      throw results.values.compactMap { result -> Error? in
        if case .failure(let error) = result { return error }
        return nil
      }.first ?? RecognitionError.noSpeech
    }
    return try result.get()
  }

  func cancel() async {
    let live = lock.withLock { race.live }
    for index in live { await children[index].cancel() }
  }

  private func received(_ update: TranscriptUpdate, from index: Int) {
    let (step, publication) = lock.withLock { () -> (LanguageRace.Step, (TranscriptUpdate, String)?) in
      let step = race.update(
        index, committed: update.committed, volatile: update.volatile,
        confidence: update.confidence, at: Clock.now())
      return (step, step.publish ? publication() : nil)
    }
    cancelLosers(step.losers)
    if let (update, language) = publication { onUpdate(update, language) }
  }

  private func cancelLosers(_ losers: [Int]) {
    for index in losers {
      let child = children[index]
      Task.detached { await child.cancel() }
    }
  }

  /// Until the race is decided the leader's words are all tentative, as the language may change.
  private func publication() -> (TranscriptUpdate, String)? {
    guard let candidate = race.current else { return nil }
    if race.winner != nil {
      return (
        TranscriptUpdate(
          committed: candidate.committed, volatile: candidate.volatile,
          confidence: candidate.confidence), candidate.locale
      )
    }
    return (
      TranscriptUpdate(committed: "", volatile: candidate.text, confidence: candidate.confidence),
      candidate.locale
    )
  }
}
