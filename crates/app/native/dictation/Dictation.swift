// agentZ's dictation helper, ported from t3code's Apple Speech helper
// (native/apple-speech/AppleSpeech.swift, MIT). Where t3code's records in the browser and has the
// helper transcribe a WAV file once the recording ends, this one records the microphone itself
// and streams what it hears, so the composer shows the words as they're said.
//
// Every command prints JSON lines on stdout, each an object with an "event":
//
//   agentz-dictation available -> {"event":"locales","locales":["en-US",…],
//       "speech":"authorized","microphone":"not-determined"}
//   agentz-dictation listen [--locale <id>]… [--last <id>] [--microphone <uid>] [--word <term>]…
//     -> {"event":"downloading","locale":"en-US"}        (a model's first use only)
//        {"event":"recording","locale":"en-US"}
//        {"event":"level","level":0.42}                  (0 to 1, about ten a second)
//        {"event":"text","committed":"…","tentative":"…","language":"en-US"}
//        {"event":"done","text":"…","language":"en-US","voiced_seconds":2.4}
//
// `listen` records in the Mac's languages (or each --locale), racing a recognizer in each, until it
// reads `stop` or the end of its input, then finishes the transcript, prints `done` and exits.
// `cancel` makes it exit at once. A failure prints {"event":"error","code":…,"message":…} and
// exits with its exit code. Recognition is ported from Telegram's Dictator (MIT), whose
// recognizers, language race and microphone handling are better than t3code's helper.
//
// macOS asks the process responsible for the helper for the microphone, and an app started from
// a terminal (as agentZ is after an update) has the terminal's server responsible for it, with
// no microphone usage description, so macOS would kill the helper. `listen` therefore runs
// itself again as its own responsible process, with the Info.plist its build embeds; so does
// `available`, whose permission answers must be the same process's.

import Foundation

enum ExitCode: Int32 {
  case failure = 1
  case unsupportedLocale = 2
  case unavailable = 3
  case microphoneBlocked = 4
  case usage = 64
}

@main
struct Dictation {
  static func main() async {
    let arguments = Array(CommandLine.arguments.dropFirst())
    do {
      switch (arguments.first, arguments.count) {
      case ("available", 1):
        // Privacy state belongs to the disclaimed helper, as it does when `listen` asks.
        if ProcessInfo.processInfo.environment[Responsibility.variable] == nil {
          Responsibility.runDisclaimed()
        }
        let permissions = Listen.permissionStatuses()
        let locales = try await Listen.availableLocales()
        let devices = AudioDevices.inputs().map { ["uid": $0.uid, "name": $0.name] }
        var event: [String: Any] = [
          "event": "locales",
          "locales": locales,
          "automatic": LanguageCandidates.build(
            explicit: [], last: nil, preferred: Locale.preferredLanguages,
            keyboards: LanguageCandidates.keyboardLanguages(), supported: locales),
          "devices": devices,
          "speech": permissions.speech,
          "microphone": permissions.microphone,
        ]
        if let microphone = AudioDevices.chosen()?.uid {
          event["automatic_microphone"] = microphone
        }
        Output.event(event)
      case ("listen", _):
        guard let options = listenOptions(arguments.dropFirst()) else {
          fail(.usage, code: "failed", "Unknown option.")
        }
        if ProcessInfo.processInfo.environment[Responsibility.variable] == nil {
          Responsibility.runDisclaimed()
        }
        try await Listen.run(options)
      default:
        fail(.usage, code: "failed", "Unknown command.")
      }
    } catch let failure as RecognitionError {
      fail(failure.exitCode, code: failure.code, failure.message)
    } catch {
      fail(.failure, code: "failed", error.localizedDescription)
    }
    exit(0)
  }

  private static func listenOptions(_ arguments: ArraySlice<String>) -> ListenOptions? {
    var options = ListenOptions()
    var rest = arguments
    while let flag = rest.popFirst() {
      guard let value = rest.popFirst() else { return nil }
      switch flag {
      case "--locale": options.locales.append(value)
      case "--last": options.last = value
      case "--microphone": options.microphone = value
      case "--word": options.words.append(value)
      default: return nil
      }
    }
    return options
  }

  static func fail(_ exitCode: ExitCode, code: String, _ message: String) -> Never {
    Output.event(["event": "error", "code": code, "message": message])
    FileHandle.standardError.write(Data((message + "\n").utf8))
    exit(exitCode.rawValue)
  }
}

/// One JSON object a line; the microphone's tap and the results arrive on other threads.
enum Output {
  private static let lock = NSLock()

  static func event(_ object: [String: Any]) {
    guard let data = try? JSONSerialization.data(withJSONObject: object) else { return }
    lock.lock()
    defer { lock.unlock() }
    FileHandle.standardOutput.write(data + Data("\n".utf8))
  }
}

/// Runs this command again as its own responsible process (Chromium's and VS Code's way for
/// helpers and terminals), forwarding a stop, and exits as it does.
enum Responsibility {
  static let variable = "AGENTZ_DICTATION_DISCLAIMED"

  @_silgen_name("responsibility_spawnattrs_setdisclaim")
  private static func setDisclaim(
    _ attributes: UnsafeMutablePointer<posix_spawnattr_t?>, _ disclaim: Int32
  ) -> Int32

  static func runDisclaimed() -> Never {
    var attributes: posix_spawnattr_t?
    posix_spawnattr_init(&attributes)
    defer { posix_spawnattr_destroy(&attributes) }
    guard setDisclaim(&attributes, 1) == 0 else {
      Dictation.fail(.failure, code: "failed", "Could not start the dictation helper.")
    }
    setenv(variable, "1", 1)
    let executable = Bundle.main.executablePath ?? CommandLine.arguments[0]
    let arguments: [UnsafeMutablePointer<CChar>?] = CommandLine.arguments.map { strdup($0) } + [nil]
    var child: pid_t = 0
    guard posix_spawn(&child, executable, nil, &attributes, arguments, environ) == 0 else {
      Dictation.fail(.failure, code: "failed", "Could not start the dictation helper.")
    }
    // The child shares our input and output, so only a signal needs passing on.
    Responsibility.child = child
    for stop in [SIGTERM, SIGINT, SIGHUP] {
      signal(stop) { received in kill(Responsibility.child, received) }
    }
    var status: Int32 = 0
    while waitpid(child, &status, 0) == -1 && errno == EINTR {}
    exit((status & 0x7f) == 0 ? (status >> 8) & 0xff : 128 + (status & 0x7f))
  }

  /// For the signal handler, which can't capture.
  nonisolated(unsafe) private static var child: pid_t = 0
}
