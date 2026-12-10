# Dictation: design decisions

Picked on the design board (`design/dictation/`, see `design/README.md`). Each section is the spec for that part: build the picked option as described, with the comments applied. Generated from `choices.json`; don't edit by hand.

## 1. The mic: A. A mic button before Send

*In the composer*

**Today:** agentZ has no dictation yet. A task is building its engine now, on Telegram Dictator’s approach (MIT, `references/dictator`): Apple’s on-device `DictationTranscriber` with punctuation, a race between your Mac’s languages so you never pick one, a microphone choice that avoids a Bluetooth mic, and a short pre-roll so the first word isn’t cut. It gives the UI the partial and final text, the audio level, the detected language and the state (preparing, listening, finishing, error). This round is what you see and press. The image is today’s composer.

**A. A mic button before Send** (from t3code’s ComposerSpeechButton): A muted mic icon just before Send, in every composer (threads, subthreads, chats); the tooltip says “Start voice input ⌘⇧D”. It’s hidden where dictation can’t work (Linux for now), and greyed with the reason when Speech Recognition or the microphone isn’t allowed.

## 2. While it listens: C. Only the mic changes

*In the composer*

**Today:** agentZ has no dictation yet. A task is building its engine now, on Telegram Dictator’s approach (MIT, `references/dictator`): Apple’s on-device `DictationTranscriber` with punctuation, a race between your Mac’s languages so you never pick one, a microphone choice that avoids a Bluetooth mic, and a short pre-roll so the first word isn’t cut. It gives the UI the partial and final text, the audio level, the detected language and the state (preparing, listening, finishing, error). This round is what you see and press. The image is today’s composer.

**C. Only the mic changes** (from macOS’s dictation): The mic button turns red with a ring that swells with your voice; click it (or the shortcut) to finish, Esc to cancel. Nothing else changes.

## 3. Seeing the words as you speak: A. Typed into the composer as you speak

*In the composer*

**Today:** agentZ has no dictation yet. A task is building its engine now, on Telegram Dictator’s approach (MIT, `references/dictator`): Apple’s on-device `DictationTranscriber` with punctuation, a race between your Mac’s languages so you never pick one, a microphone choice that avoids a Bluetooth mic, and a short pre-roll so the first word isn’t cut. It gives the UI the partial and final text, the audio level, the detected language and the state (preparing, listening, finishing, error). This round is what you see and press. The image is today’s composer. The recognizer reports each phrase twice: first a guess that keeps changing, then the final words.

**A. Typed into the composer as you speak** (from Dictator’s “Type as you speak” (DictationLiveText, DictationLiveEdit)): Words go into the text at the cursor as they’re heard: the settled ones in the text color, the guess still changing dimmed after them, replaced in place as it firms up. What you typed before stays; you can keep typing after you finish.

## 4. When you finish: C. A setting, A by default

*In the composer*

**Today:** agentZ has no dictation yet. A task is building its engine now, on Telegram Dictator’s approach (MIT, `references/dictator`): Apple’s on-device `DictationTranscriber` with punctuation, a race between your Mac’s languages so you never pick one, a microphone choice that avoids a Bluetooth mic, and a short pre-roll so the first word isn’t cut. It gives the UI the partial and final text, the audio level, the detected language and the state (preparing, listening, finishing, error). This round is what you see and press. The image is today’s composer.

**C. A setting, A by default** (from Dictator’s modes (paste or copy only)): Settings › Dictation: “When I finish: Keep the text / Send it”.

## 5. Shortcuts: C. Both, the modifier set in Settings

*Keys*

**Today:** agentZ has no dictation yet. A task is building its engine now, on Telegram Dictator’s approach (MIT, `references/dictator`): Apple’s on-device `DictationTranscriber` with punctuation, a race between your Mac’s languages so you never pick one, a microphone choice that avoids a Bluetooth mic, and a short pre-roll so the first word isn’t cut. It gives the UI the partial and final text, the audio level, the detected language and the state (preparing, listening, finishing, error). This round is what you see and press. The image is today’s composer. t3code binds ⌘⇧D (“composer.dictation”): a tap toggles, holding it 300 ms or more is push-to-talk until you let go, Esc cancels. Dictator uses a modifier alone (Option by default) with four modes: Hold or double-tap (default), Hold, Tap, Double-tap.

**C. Both, the modifier set in Settings** (from t3code’s key with Dictator’s modifier modes): ⌘⇧D always works as A. Settings › Dictation adds a push-to-talk key (off, Right ⌥, Right ⌘, Fn, or one you press) and its mode: Hold or double-tap, Hold, Tap, Double-tap, as Dictator names them.

## 6. When you leave the thread, or agentZ: C. A, and in every app

*Keys*

**Today:** agentZ has no dictation yet. A task is building its engine now, on Telegram Dictator’s approach (MIT, `references/dictator`): Apple’s on-device `DictationTranscriber` with punctuation, a race between your Mac’s languages so you never pick one, a microphone choice that avoids a Bluetooth mic, and a short pre-roll so the first word isn’t cut. It gives the UI the partial and final text, the audio level, the detected language and the state (preparing, listening, finishing, error). This round is what you see and press. The image is today’s composer. t3code keeps listening when you open another thread and shows a pill at the top of the window with the thread’s name (GlobalVoiceInputIndicator); Dictator works in every app (it pastes into the focused one), with a floating panel under the notch.

**C. A, and in every app** (from Dictator (system-wide dictation)): As A, plus the push-to-talk key works in any app while agentZ runs: a small panel under the notch shows the waveform and words, and finishing pastes them into the focused app (needs Accessibility, from the Permissions page).

## 7. Sounds and other audio: A. Soft start and stop tones, on by default

*Feedback*

**Today:** agentZ has no dictation yet. A task is building its engine now, on Telegram Dictator’s approach (MIT, `references/dictator`): Apple’s on-device `DictationTranscriber` with punctuation, a race between your Mac’s languages so you never pick one, a microphone choice that avoids a Bluetooth mic, and a short pre-roll so the first word isn’t cut. It gives the UI the partial and final text, the audio level, the detected language and the state (preparing, listening, finishing, error). This round is what you see and press. The image is today’s composer. Dictator plays soft tones as it starts and stops (volume in its settings) and can mute other audio while you speak.

**A. Soft start and stop tones, on by default** (from Dictator’s DictationTones): A short rising tone when it starts listening and a falling one when it finishes (none on cancel), at a low volume; Settings › Dictation can turn them off. Other audio is left alone.

## 8. Settings › Dictation: A. A short page, the rest automatic

*Feedback*

**Today:** agentZ has no dictation yet. A task is building its engine now, on Telegram Dictator’s approach (MIT, `references/dictator`): Apple’s on-device `DictationTranscriber` with punctuation, a race between your Mac’s languages so you never pick one, a microphone choice that avoids a Bluetooth mic, and a short pre-roll so the first word isn’t cut. It gives the UI the partial and final text, the audio level, the detected language and the state (preparing, listening, finishing, error). This round is what you see and press. The image is today’s composer. Dictator’s settings: the shortcut and its mode, the engine, the language (or automatic), the microphone and “avoid Bluetooth”, sounds, where its panel sits, type as you speak, clean-up, and muting other audio.

**A. A short page, the rest automatic** (from Dictator’s settings, trimmed): Settings › Dictation (macOS): the shortcut and push-to-talk (topic 5), Languages (“Automatic: English, Russian, Uzbek”, from your Mac’s languages and keyboards, with a menu to pick some), Microphone (“Automatic · MacBook Pro Microphone”, avoiding Bluetooth), and topics 4 and 7’s choices. A status row says if Speech Recognition or the microphone needs allowing, with Open System Settings.
