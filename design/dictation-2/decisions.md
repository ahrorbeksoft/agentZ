# Dictation 2: design decisions

Picked on the design board (`design/dictation-2/`, see `design/README.md`). Each section is the spec for that part: build the picked option as described, with the comments applied. Generated from `choices.json`; don't edit by hand.

## 1. The mic: A. A circle before Send

*In the composer*

**Today:** Nothing today. Dictation was removed from agentZ on December 12, 2026 (`10bd5df7`) and went to Ovoz, the standalone menu-bar app (`~/projects/dictation`). The desktop composer’s footer has Add Context, who answers, the session’s settings, the context ring (from half full) and Send: no mic, and ⌘⇧D does nothing in a thread (in Workspaces it splits a pane down). The phone composer’s mic only focuses the composer for the keyboard’s own dictation. The picture is today’s composer, captured from the Linux app. Before it was removed (`agent_view/dictation.rs` at `3babcd50`): a 30 px circle with a muted mic before Send, in every desktop composer, with the tooltip “Start Voice Input ⌘⇧D”; hidden on Linux and in archived threads.

**A. A circle before Send** (from agentZ before removal (`design/model-picker-3`, 8 A); t3code’s place for it): A 30 px circle with a muted mic just before Send, the size of Send and Stop, in every desktop composer (threads, subthreads, chats, the new thread screen). The tooltip says “Start Voice Input ⌘⇧D”. Hidden where the app can’t record.

## 2. While it listens: A. A red pill with live bars

*In the composer*

**Today:** Nothing today. Dictation was removed from agentZ on December 12, 2026 (`10bd5df7`) and went to Ovoz, the standalone menu-bar app (`~/projects/dictation`). The desktop composer’s footer has Add Context, who answers, the session’s settings, the context ring (from half full) and Send: no mic, and ⌘⇧D does nothing in a thread (in Workspaces it splits a pane down). The phone composer’s mic only focuses the composer for the keyboard’s own dictation. The picture is today’s composer, captured from the Linux app. Before it was removed: a spinner in the circle while it started (“Starting voice input…”), then the circle widened into a soft-red pill with five bars that followed your voice and a stop square (tooltip “Stop Voice Input · English · 0:07”); a click or ⌘⇧D finished, Escape cancelled and took the words back out, and a spinner (“Transcribing…”) showed during the final pass.

**A. A red pill with live bars** (from agentZ before removal (`design/model-picker-3`, 8 A)): The mic widens into a soft-red pill: five bars follow your voice, then a stop square. Click it or press ⌘⇧D to finish, Escape to cancel. A spinner stands in the circle while it starts and during the final pass.

## 3. The words as you speak: A. Typed in, the guess dimmed

*In the composer*

**Today:** Nothing today. Dictation was removed from agentZ on December 12, 2026 (`10bd5df7`) and went to Ovoz, the standalone menu-bar app (`~/projects/dictation`). The desktop composer’s footer has Add Context, who answers, the session’s settings, the context ring (from half full) and Send: no mic, and ⌘⇧D does nothing in a thread (in Workspaces it splits a pane down). The phone composer’s mic only focuses the composer for the keyboard’s own dictation. The picture is today’s composer, captured from the Linux app. Before it was removed: words went into the composer at the cursor as they were heard, the settled ones in the text color and the guess still changing dimmed after them (`dictation/insertion.rs`); what you had typed stayed. tinyasr gives settled words, an open sentence re-decoded at each pause, and a streaming guess; its final pass at the stop corrects the last sentence. Ovoz now shows the words in its pill and pastes at the end, with “Type as I speak” as an option.

**A. Typed in, the guess dimmed** (from agentZ before removal (`design/dictation`, 3 A; Dictator’s “Type as you speak”)): Words go into the text at the cursor as they’re heard: settled ones in the text color, the guess dimmed after them and replaced in place as it firms up. What you typed before stays, and you can type on after you finish.

## 4. Away from the thread: A. A pill at the top of the window

*In the composer*

**Today:** Nothing today. Dictation was removed from agentZ on December 12, 2026 (`10bd5df7`) and went to Ovoz, the standalone menu-bar app (`~/projects/dictation`). The desktop composer’s footer has Add Context, who answers, the session’s settings, the context ring (from half full) and Send: no mic, and ⌘⇧D does nothing in a thread (in Workspaces it splits a pane down). The phone composer’s mic only focuses the composer for the keyboard’s own dictation. The picture is today’s composer, captured from the Linux app. Before it was removed: one dictation ran app-wide and kept listening when its thread left the screen; a centered pill at the top of the window named the thread, with the time, × to cancel and ✓ to finish, and its title went back to the thread (`shell/dictation.rs`, t3code’s `GlobalVoiceInputIndicator`). The push-to-talk key that worked in other apps, with its floating transcript, is Ovoz’s now and isn’t part of this round.

**A. A pill at the top of the window** (from agentZ before removal; t3code’s `GlobalVoiceInputIndicator`): While the dictating thread is out of sight, a pill at the window’s top center shows the bars, the thread’s title and the time, with × to cancel and ✓ to finish. Its title goes back to the thread.

## 5. The page: A. One page, four sections

*Settings › Dictation*

**Today:** No page today: Settings’ nav goes General, Account, Appearance, Notifications, Permissions, then Threads (with Thread titles), Agents and Machines. The picture is today’s Settings › Thread titles, captured from the Linux app, the nearest page to this one. Before it was removed, Dictation was a page after Permissions (macOS only): When I finish (Keep the text / Send it), the start and stop tones, Languages (25 packs, each a switch), Microphone (“Automatic · MacBook Pro Microphone”), the push-to-talk key and its mode, and Permissions rows for the microphone and Accessibility with Open System Settings. Ovoz’s Settings is a window of seven panes: General, Shortcut, Languages, Output, Clean-up, Sounds, History.

**A. One page, four sections** (from agentZ before removal, with Clean-up added): Dictation, after Permissions in the nav. Languages first, then Dictation (shortcut, when I finish, tones, microphone), Clean-up, and the microphone’s permission. What other apps need (the push-to-talk key, Accessibility) stays in Ovoz.

## 6. Languages and their packs: A. A row per language

*Settings › Dictation*

**Today:** No page today: Settings’ nav goes General, Account, Appearance, Notifications, Permissions, then Threads (with Thread titles), Agents and Machines. The picture is today’s Settings › Thread titles, captured from the Linux app, the nearest page to this one. Before it was removed: tinyasr’s 25 packs, named by their languages (“English, Russian, Ukrainian”) with their size and a switch. On downloaded it (the first also brought 6.5 MB the models share), “Downloading · 43%” showed on the row, a failure said “Download failed … Turn it off and on to try again”, and off removed the file. Uzbek was always Latin. Ovoz since lists the 59 languages one row each, with Download, Select (its pack is already here), a progress bar, a ⋯ menu to remove, a writing-system menu (Uzbek Latin / Mixed / Cyrillic) and an Auto-Detect switch (`design/final`, 20 to 22).

**A. A row per language** (from Ovoz’s picks (`design/final`, 20–22; Telegram’s `SpeechSettingsActivity`)): Auto-Detect, then Your languages (each ready with ✓, its writing system as a menu, ⋯ to remove), then All languages alphabetically with the pack’s size and Download, or Select when its pack is already here. A download shows a progress bar on its row.

## 7. Before a language is downloaded: A. Greyed, with the reason

*Settings › Dictation*

**Today:** Nothing today. Dictation was removed from agentZ on December 12, 2026 (`10bd5df7`) and went to Ovoz, the standalone menu-bar app (`~/projects/dictation`). The desktop composer’s footer has Add Context, who answers, the session’s settings, the context ring (from half full) and Send: no mic, and ⌘⇧D does nothing in a thread (in Workspaces it splits a pane down). The phone composer’s mic only focuses the composer for the keyboard’s own dictation. The picture is today’s composer, captured from the Linux app. Before it was removed: until a pack was ready the mic showed a struck mic at 45%, with the tooltip “Pick a language in Settings › Dictation”; clicking it did nothing.

**A. Greyed, with the reason** (from agentZ before removal): A struck mic, dimmed, with “Pick a language in Settings › Dictation” in its tooltip. A click does nothing.

## 8. The shortcut: B. A recorder and a mode

*Settings › Dictation*

**Today:** No page today: Settings’ nav goes General, Account, Appearance, Notifications, Permissions, then Threads (with Thread titles), Agents and Machines. The picture is today’s Settings › Thread titles, captured from the Linux app, the nearest page to this one. Before it was removed: ⌘⇧D in a composer, fixed. A tap toggled, and holding it 300 ms or more talked until you let go (t3code’s Auto mode); Escape cancelled. Settings also had a push-to-talk key (Off, Right ⌥, Right ⌘, Fn, or one you pressed) in Dictator’s four modes, which worked in every app with Accessibility: that part is Ovoz’s now. Today ⌘⇧D is unbound in a thread; in Workspaces it’s Split Down.

**B. A recorder and a mode** (from t3code (Dictation shortcut, and its mode: Auto, Hold, Toggle); Ovoz’s recorder): Click the keys and press a new shortcut. Mode: Auto (tap to toggle, hold to talk), Hold, or Toggle. Works while a composer is focused.

## 9. Who cleans up: A. Its own Provider, Model and Effort

*Clean-up*

**Today:** Nothing today: agentZ has no dictation and no clean-up. Thread titles today (Settings › Thread titles, `agentz_server/src/title_generation.rs`): a switch, off by default, then Provider (Codex, Claude or Antigravity: the CLI found on the machine’s `PATH`, “(not installed)” otherwise), Model (Codex’s from `codex debug models`, fixed lists for the others; `gpt-6-luna`, `claude-haiku-4-5` and the CLI’s own by default) and Reasoning effort (Codex: Low). Each machine’s server keeps it (`title-generation.json`) and runs the CLI on the CLI’s own login, in an empty temporary folder with tools and MCP servers off, for up to 180 s. No agentZ account is chosen. Elsewhere: Ovoz’s clean-up asks an OpenAI-compatible server (address, key, model), only for 3 words or more, gives up after 8 s and keeps the words as heard, and throws away an answer that isn’t the same text corrected (`crates/app/src/cleanup.rs`). t3code’s (“Clean up transcripts”, off by default) runs the text generation model, or a separate cleanup model, on the transcript and nearby draft text. The picture is today’s Settings › Thread titles.

**A. Its own Provider, Model and Effort** (from agentZ’s Thread titles rows (`settings_page/thread_titles.rs`)): The same three rows under Clean-up on Settings › Dictation, kept in the app’s settings: the CLI is looked for on this Mac’s `PATH` and run by the app, the way the server runs it for a title. It starts on thread titles’ defaults (Codex, GPT-6-Luna, Low).

## 10. When it cleans up: A. A switch, off by default

*Clean-up*

**Today:** Nothing today: agentZ has no dictation and no clean-up. Thread titles today (Settings › Thread titles, `agentz_server/src/title_generation.rs`): a switch, off by default, then Provider (Codex, Claude or Antigravity: the CLI found on the machine’s `PATH`, “(not installed)” otherwise), Model (Codex’s from `codex debug models`, fixed lists for the others; `gpt-6-luna`, `claude-haiku-4-5` and the CLI’s own by default) and Reasoning effort (Codex: Low). Each machine’s server keeps it (`title-generation.json`) and runs the CLI on the CLI’s own login, in an empty temporary folder with tools and MCP servers off, for up to 180 s. No agentZ account is chosen. Ovoz, t3code and thread titles are all a switch, off by default. Ovoz skips dictations under three words or over 6,000 characters.

**A. A switch, off by default** (from Ovoz, t3code and agentZ’s Thread titles): “Clean up dictations” in Settings › Dictation. On, every dictation of three words or more is cleaned up when you finish; shorter ones go in as heard.

## 11. The instructions: E. B, with Try It

*Clean-up*

**Today:** Nothing today: agentZ has no dictation and no clean-up. Thread titles today (Settings › Thread titles, `agentz_server/src/title_generation.rs`): a switch, off by default, then Provider (Codex, Claude or Antigravity: the CLI found on the machine’s `PATH`, “(not installed)” otherwise), Model (Codex’s from `codex debug models`, fixed lists for the others; `gpt-6-luna`, `claude-haiku-4-5` and the CLI’s own by default) and Reasoning effort (Codex: Low). Each machine’s server keeps it (`title-generation.json`) and runs the CLI on the CLI’s own login, in an empty temporary folder with tools and MCP servers off, for up to 180 s. No agentZ account is chosen. Thread titles’ prompt is fixed in the code (t3code’s). Ovoz starts from Dictator’s prompt and lets you edit it, with a Test button that sends “so um I think we should uh meet tomorrow at the the office”. t3code has Instructions (Built-in or Custom) and a correction cue (“scratch that”); its built-in prompt also turns spoken numbers and lists into text.

**E. B, with Try It** (from t3code’s Instructions with Ovoz’s test sentence): As B, and a Try It row: it sends “so um I think we should uh meet tomorrow at the the office” through the chosen CLI and shows what came back and how long it took, or why it failed.

## 12. While it cleans up: A. Dimmed words, and a capsule with Skip

*Clean-up*

**Today:** Nothing today: agentZ has no dictation and no clean-up. Thread titles today (Settings › Thread titles, `agentz_server/src/title_generation.rs`): a switch, off by default, then Provider (Codex, Claude or Antigravity: the CLI found on the machine’s `PATH`, “(not installed)” otherwise), Model (Codex’s from `codex debug models`, fixed lists for the others; `gpt-6-luna`, `claude-haiku-4-5` and the CLI’s own by default) and Reasoning effort (Codex: Low). Each machine’s server keeps it (`title-generation.json`) and runs the CLI on the CLI’s own login, in an empty temporary folder with tools and MCP servers off, for up to 180 s. No agentZ account is chosen. t3code: the mic is a spinner and a capsule over it says “Cleaning up…” with Skip; the transcript goes in after. Ovoz with “Type as I speak”: the words are typed live, and when you let go the typed text is selected and replaced with the cleaned text once it arrives (`design/final`, 3 B). Dictator turns live typing off while clean-up is on. agentZ’s Regenerate Title reads “Regenerating Title…”, disabled, until the server answers.

**A. Dimmed words, and a capsule with Skip** (from t3code’s notice (`ComposerSpeechNotice`) with Ovoz’s replace in place (`design/final`, 3 B)): The words stay where they were typed, dimmed. A capsule over the mic says “Cleaning up…” with Skip; the mic is a spinner. The cleaned text takes their place. Skip or Escape keeps them as heard. The rest of the draft can be edited meanwhile, and Send waits for it.

## 13. As heard, or cleaned up: A. ⌘Z brings back what was heard

*Clean-up*

**Today:** Nothing today: agentZ has no dictation and no clean-up. Thread titles today (Settings › Thread titles, `agentz_server/src/title_generation.rs`): a switch, off by default, then Provider (Codex, Claude or Antigravity: the CLI found on the machine’s `PATH`, “(not installed)” otherwise), Model (Codex’s from `codex debug models`, fixed lists for the others; `gpt-6-luna`, `claude-haiku-4-5` and the CLI’s own by default) and Reasoning effort (Codex: Low). Each machine’s server keeps it (`title-generation.json`) and runs the CLI on the CLI’s own login, in an empty temporary folder with tools and MCP servers off, for up to 180 s. No agentZ account is chosen. Ovoz, Dictator and t3code replace the words and keep no way back (Ovoz’s History keeps only the final text). agentZ’s own pattern for taking something back is the revert toast in the diff panel: “Reverted the latest turn · 1 file”, Undo ⌘Z and ×, for ten seconds, with ⌘Z the toast’s until another key is pressed (`diff_panel/undo.rs`).

**A. ⌘Z brings back what was heard** (from new (the composer’s own undo)): The replacement is one undo step in the composer: ⌘Z puts the words back as heard. Nothing else shows.

## 14. When dictation fails: B. A capsule with what to do

*Errors*

**Today:** Nothing today. Dictation was removed from agentZ on December 12, 2026 (`10bd5df7`) and went to Ovoz, the standalone menu-bar app (`~/projects/dictation`). The desktop composer’s footer has Add Context, who answers, the session’s settings, the context ring (from half full) and Send: no mic, and ⌘⇧D does nothing in a thread (in Workspaces it splits a pane down). The phone composer’s mic only focuses the composer for the keyboard’s own dictation. The picture is today’s composer, captured from the Linux app. Before it was removed: a failure showed as a short red label beside the mic (“Mic blocked”, “Mic failed”, “No language picked”, “No speech heard”, “Transcription failed”, “Already recording”, “Couldn’t start”, “Draft changed”: t3code’s labels), its message in the tooltip, with × or Escape to dismiss. A refused microphone greyed the mic (“The microphone is not allowed for agentZ”), and Settings › Dictation had Open System Settings.

**B. A capsule with what to do** (from t3code today (`ComposerSpeechNotice`, `VoiceInputErrorPill`)): A capsule over the mic: the label and one action. Record Again; Retry when transcription failed (the audio is kept for it); Settings for a refused microphone or no language. “No speech heard” is quiet and clears itself after 2.5 s. The mic stays ready.

## 15. When clean-up fails: C. B, with Retry and Settings

*Errors*

**Today:** Nothing today: agentZ has no dictation and no clean-up. Thread titles today (Settings › Thread titles, `agentz_server/src/title_generation.rs`): a switch, off by default, then Provider (Codex, Claude or Antigravity: the CLI found on the machine’s `PATH`, “(not installed)” otherwise), Model (Codex’s from `codex debug models`, fixed lists for the others; `gpt-6-luna`, `claude-haiku-4-5` and the CLI’s own by default) and Reasoning effort (Codex: Low). Each machine’s server keeps it (`title-generation.json`) and runs the CLI on the CLI’s own login, in an empty temporary folder with tools and MCP servers off, for up to 180 s. No agentZ account is chosen. A title that fails is only logged (`logs/server.log`) and the thread keeps its first message; the Provider row says “codex isn’t installed on this machine, so threads keep their first message as their title.” Ovoz shows “Clean-up didn’t answer — kept as heard” for 2.8 s. t3code shows a warning toast, “Transcript cleanup failed”, with the reason and “The original transcript was added.” Dictator pauses clean-up for 60 s after a failure that took 5 s or more.

**C. B, with Retry and Settings** (from new (t3code’s error actions on its clean-up toast)): As B, with Retry (cleans the same words again) and Settings (opens Settings › Dictation at Clean-up). It clears itself once you edit or send.
