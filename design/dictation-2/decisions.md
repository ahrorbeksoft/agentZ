# Dictation 2: design decisions

Picked on the design board (`design/dictation-2/`, see `design/README.md`). Each section is the spec for that part: build the picked option as described, with the comments applied. Generated from `choices.json`; don't edit by hand.

## 1. The mic: Not decided yet

*In the composer*

**Today:** Nothing today. Dictation was removed from agentZ on December 12, 2026 (`10bd5df7`) and went to Ovoz, the standalone menu-bar app (`~/projects/dictation`). The desktop composer’s footer has Add Context, who answers, the session’s settings, the context ring (from half full) and Send: no mic, and ⌘⇧D does nothing in a thread (in Workspaces it splits a pane down). The phone composer’s mic only focuses the composer for the keyboard’s own dictation. The picture is today’s composer, captured from the Linux app. Before it was removed (`agent_view/dictation.rs` at `3babcd50`): a 30 px circle with a muted mic before Send, in every desktop composer, with the tooltip “Start Voice Input ⌘⇧D”; hidden on Linux and in archived threads.

## 2. While it listens: Not decided yet

*In the composer*

**Today:** Nothing today. Dictation was removed from agentZ on December 12, 2026 (`10bd5df7`) and went to Ovoz, the standalone menu-bar app (`~/projects/dictation`). The desktop composer’s footer has Add Context, who answers, the session’s settings, the context ring (from half full) and Send: no mic, and ⌘⇧D does nothing in a thread (in Workspaces it splits a pane down). The phone composer’s mic only focuses the composer for the keyboard’s own dictation. The picture is today’s composer, captured from the Linux app. Before it was removed: a spinner in the circle while it started (“Starting voice input…”), then the circle widened into a soft-red pill with five bars that followed your voice and a stop square (tooltip “Stop Voice Input · English · 0:07”); a click or ⌘⇧D finished, Escape cancelled and took the words back out, and a spinner (“Transcribing…”) showed during the final pass.

## 3. The words as you speak: Not decided yet

*In the composer*

**Today:** Nothing today. Dictation was removed from agentZ on December 12, 2026 (`10bd5df7`) and went to Ovoz, the standalone menu-bar app (`~/projects/dictation`). The desktop composer’s footer has Add Context, who answers, the session’s settings, the context ring (from half full) and Send: no mic, and ⌘⇧D does nothing in a thread (in Workspaces it splits a pane down). The phone composer’s mic only focuses the composer for the keyboard’s own dictation. The picture is today’s composer, captured from the Linux app. Before it was removed: words went into the composer at the cursor as they were heard, the settled ones in the text color and the guess still changing dimmed after them (`dictation/insertion.rs`); what you had typed stayed. tinyasr gives settled words, an open sentence re-decoded at each pause, and a streaming guess; its final pass at the stop corrects the last sentence. Ovoz now shows the words in its pill and pastes at the end, with “Type as I speak” as an option.

## 4. Away from the thread: Not decided yet

*In the composer*

**Today:** Nothing today. Dictation was removed from agentZ on December 12, 2026 (`10bd5df7`) and went to Ovoz, the standalone menu-bar app (`~/projects/dictation`). The desktop composer’s footer has Add Context, who answers, the session’s settings, the context ring (from half full) and Send: no mic, and ⌘⇧D does nothing in a thread (in Workspaces it splits a pane down). The phone composer’s mic only focuses the composer for the keyboard’s own dictation. The picture is today’s composer, captured from the Linux app. Before it was removed: one dictation ran app-wide and kept listening when its thread left the screen; a centered pill at the top of the window named the thread, with the time, × to cancel and ✓ to finish, and its title went back to the thread (`shell/dictation.rs`, t3code’s `GlobalVoiceInputIndicator`). The push-to-talk key that worked in other apps, with its floating transcript, is Ovoz’s now and isn’t part of this round.

## 5. The page: Not decided yet

*Settings › Dictation*

**Today:** No page today: Settings’ nav goes General, Account, Appearance, Notifications, Permissions, then Threads (with Thread titles), Agents and Machines. The picture is today’s Settings › Thread titles, captured from the Linux app, the nearest page to this one. Before it was removed, Dictation was a page after Permissions (macOS only): When I finish (Keep the text / Send it), the start and stop tones, Languages (25 packs, each a switch), Microphone (“Automatic · MacBook Pro Microphone”), the push-to-talk key and its mode, and Permissions rows for the microphone and Accessibility with Open System Settings. Ovoz’s Settings is a window of seven panes: General, Shortcut, Languages, Output, Clean-up, Sounds, History.

## 6. Languages and their packs: Not decided yet

*Settings › Dictation*

**Today:** No page today: Settings’ nav goes General, Account, Appearance, Notifications, Permissions, then Threads (with Thread titles), Agents and Machines. The picture is today’s Settings › Thread titles, captured from the Linux app, the nearest page to this one. Before it was removed: tinyasr’s 25 packs, named by their languages (“English, Russian, Ukrainian”) with their size and a switch. On downloaded it (the first also brought 6.5 MB the models share), “Downloading · 43%” showed on the row, a failure said “Download failed … Turn it off and on to try again”, and off removed the file. Uzbek was always Latin. Ovoz since lists the 59 languages one row each, with Download, Select (its pack is already here), a progress bar, a ⋯ menu to remove, a writing-system menu (Uzbek Latin / Mixed / Cyrillic) and an Auto-Detect switch (`design/final`, 20 to 22).

## 7. Before a language is downloaded: Not decided yet

*Settings › Dictation*

**Today:** Nothing today. Dictation was removed from agentZ on December 12, 2026 (`10bd5df7`) and went to Ovoz, the standalone menu-bar app (`~/projects/dictation`). The desktop composer’s footer has Add Context, who answers, the session’s settings, the context ring (from half full) and Send: no mic, and ⌘⇧D does nothing in a thread (in Workspaces it splits a pane down). The phone composer’s mic only focuses the composer for the keyboard’s own dictation. The picture is today’s composer, captured from the Linux app. Before it was removed: until a pack was ready the mic showed a struck mic at 45%, with the tooltip “Pick a language in Settings › Dictation”; clicking it did nothing.

## 8. The shortcut: Not decided yet

*Settings › Dictation*

**Today:** No page today: Settings’ nav goes General, Account, Appearance, Notifications, Permissions, then Threads (with Thread titles), Agents and Machines. The picture is today’s Settings › Thread titles, captured from the Linux app, the nearest page to this one. Before it was removed: ⌘⇧D in a composer, fixed. A tap toggled, and holding it 300 ms or more talked until you let go (t3code’s Auto mode); Escape cancelled. Settings also had a push-to-talk key (Off, Right ⌥, Right ⌘, Fn, or one you pressed) in Dictator’s four modes, which worked in every app with Accessibility: that part is Ovoz’s now. Today ⌘⇧D is unbound in a thread; in Workspaces it’s Split Down.

## 9. Who cleans up: Not decided yet

*Clean-up*

**Today:** Nothing today: agentZ has no dictation and no clean-up. Thread titles today (Settings › Thread titles, `agentz_server/src/title_generation.rs`): a switch, off by default, then Provider (Codex, Claude or Antigravity: the CLI found on the machine’s `PATH`, “(not installed)” otherwise), Model (Codex’s from `codex debug models`, fixed lists for the others; `gpt-6-luna`, `claude-haiku-4-5` and the CLI’s own by default) and Reasoning effort (Codex: Low). Each machine’s server keeps it (`title-generation.json`) and runs the CLI on the CLI’s own login, in an empty temporary folder with tools and MCP servers off, for up to 180 s. No agentZ account is chosen. Elsewhere: Ovoz’s clean-up asks an OpenAI-compatible server (address, key, model), only for 3 words or more, gives up after 8 s and keeps the words as heard, and throws away an answer that isn’t the same text corrected (`crates/app/src/cleanup.rs`). t3code’s (“Clean up transcripts”, off by default) runs the text generation model, or a separate cleanup model, on the transcript and nearby draft text. The picture is today’s Settings › Thread titles.

## 10. When it cleans up: Not decided yet

*Clean-up*

**Today:** Nothing today: agentZ has no dictation and no clean-up. Thread titles today (Settings › Thread titles, `agentz_server/src/title_generation.rs`): a switch, off by default, then Provider (Codex, Claude or Antigravity: the CLI found on the machine’s `PATH`, “(not installed)” otherwise), Model (Codex’s from `codex debug models`, fixed lists for the others; `gpt-6-luna`, `claude-haiku-4-5` and the CLI’s own by default) and Reasoning effort (Codex: Low). Each machine’s server keeps it (`title-generation.json`) and runs the CLI on the CLI’s own login, in an empty temporary folder with tools and MCP servers off, for up to 180 s. No agentZ account is chosen. Ovoz, t3code and thread titles are all a switch, off by default. Ovoz skips dictations under three words or over 6,000 characters.

## 11. The instructions: Not decided yet

*Clean-up*

**Today:** Nothing today: agentZ has no dictation and no clean-up. Thread titles today (Settings › Thread titles, `agentz_server/src/title_generation.rs`): a switch, off by default, then Provider (Codex, Claude or Antigravity: the CLI found on the machine’s `PATH`, “(not installed)” otherwise), Model (Codex’s from `codex debug models`, fixed lists for the others; `gpt-6-luna`, `claude-haiku-4-5` and the CLI’s own by default) and Reasoning effort (Codex: Low). Each machine’s server keeps it (`title-generation.json`) and runs the CLI on the CLI’s own login, in an empty temporary folder with tools and MCP servers off, for up to 180 s. No agentZ account is chosen. Thread titles’ prompt is fixed in the code (t3code’s). Ovoz starts from Dictator’s prompt and lets you edit it, with a Test button that sends “so um I think we should uh meet tomorrow at the the office”. t3code has Instructions (Built-in or Custom) and a correction cue (“scratch that”); its built-in prompt also turns spoken numbers and lists into text.

## 12. While it cleans up: Not decided yet

*Clean-up*

**Today:** Nothing today: agentZ has no dictation and no clean-up. Thread titles today (Settings › Thread titles, `agentz_server/src/title_generation.rs`): a switch, off by default, then Provider (Codex, Claude or Antigravity: the CLI found on the machine’s `PATH`, “(not installed)” otherwise), Model (Codex’s from `codex debug models`, fixed lists for the others; `gpt-6-luna`, `claude-haiku-4-5` and the CLI’s own by default) and Reasoning effort (Codex: Low). Each machine’s server keeps it (`title-generation.json`) and runs the CLI on the CLI’s own login, in an empty temporary folder with tools and MCP servers off, for up to 180 s. No agentZ account is chosen. t3code: the mic is a spinner and a capsule over it says “Cleaning up…” with Skip; the transcript goes in after. Ovoz with “Type as I speak”: the words are typed live, and when you let go the typed text is selected and replaced with the cleaned text once it arrives (`design/final`, 3 B). Dictator turns live typing off while clean-up is on. agentZ’s Regenerate Title reads “Regenerating Title…”, disabled, until the server answers.

## 13. As heard, or cleaned up: Not decided yet

*Clean-up*

**Today:** Nothing today: agentZ has no dictation and no clean-up. Thread titles today (Settings › Thread titles, `agentz_server/src/title_generation.rs`): a switch, off by default, then Provider (Codex, Claude or Antigravity: the CLI found on the machine’s `PATH`, “(not installed)” otherwise), Model (Codex’s from `codex debug models`, fixed lists for the others; `gpt-6-luna`, `claude-haiku-4-5` and the CLI’s own by default) and Reasoning effort (Codex: Low). Each machine’s server keeps it (`title-generation.json`) and runs the CLI on the CLI’s own login, in an empty temporary folder with tools and MCP servers off, for up to 180 s. No agentZ account is chosen. Ovoz, Dictator and t3code replace the words and keep no way back (Ovoz’s History keeps only the final text). agentZ’s own pattern for taking something back is the revert toast in the diff panel: “Reverted the latest turn · 1 file”, Undo ⌘Z and ×, for ten seconds, with ⌘Z the toast’s until another key is pressed (`diff_panel/undo.rs`).

## 14. When dictation fails: Not decided yet

*Errors*

**Today:** Nothing today. Dictation was removed from agentZ on December 12, 2026 (`10bd5df7`) and went to Ovoz, the standalone menu-bar app (`~/projects/dictation`). The desktop composer’s footer has Add Context, who answers, the session’s settings, the context ring (from half full) and Send: no mic, and ⌘⇧D does nothing in a thread (in Workspaces it splits a pane down). The phone composer’s mic only focuses the composer for the keyboard’s own dictation. The picture is today’s composer, captured from the Linux app. Before it was removed: a failure showed as a short red label beside the mic (“Mic blocked”, “Mic failed”, “No language picked”, “No speech heard”, “Transcription failed”, “Already recording”, “Couldn’t start”, “Draft changed”: t3code’s labels), its message in the tooltip, with × or Escape to dismiss. A refused microphone greyed the mic (“The microphone is not allowed for agentZ”), and Settings › Dictation had Open System Settings.

## 15. When clean-up fails: Not decided yet

*Errors*

**Today:** Nothing today: agentZ has no dictation and no clean-up. Thread titles today (Settings › Thread titles, `agentz_server/src/title_generation.rs`): a switch, off by default, then Provider (Codex, Claude or Antigravity: the CLI found on the machine’s `PATH`, “(not installed)” otherwise), Model (Codex’s from `codex debug models`, fixed lists for the others; `gpt-6-luna`, `claude-haiku-4-5` and the CLI’s own by default) and Reasoning effort (Codex: Low). Each machine’s server keeps it (`title-generation.json`) and runs the CLI on the CLI’s own login, in an empty temporary folder with tools and MCP servers off, for up to 180 s. No agentZ account is chosen. A title that fails is only logged (`logs/server.log`) and the thread keeps its first message; the Provider row says “codex isn’t installed on this machine, so threads keep their first message as their title.” Ovoz shows “Clean-up didn’t answer — kept as heard” for 2.8 s. t3code shows a warning toast, “Transcript cleanup failed”, with the reason and “The original transcript was added.” Dictator pauses clean-up for 60 s after a failure that took 5 s or more.
