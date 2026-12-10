# Dictation: design decisions

Picked on the design board (`design/dictation/`, see `design/README.md`). Each section is the spec for that part: build the picked option as described, with the comments applied. Generated from `choices.json`; don't edit by hand.

## 1. The mic: Not decided yet

*In the composer*

**Today:** agentZ has no dictation yet. A task is building its engine now, on Telegram Dictator’s approach (MIT, `references/dictator`): Apple’s on-device `DictationTranscriber` with punctuation, a race between your Mac’s languages so you never pick one, a microphone choice that avoids a Bluetooth mic, and a short pre-roll so the first word isn’t cut. It gives the UI the partial and final text, the audio level, the detected language and the state (preparing, listening, finishing, error). This round is what you see and press. The image is today’s composer.

## 2. While it listens: Not decided yet

*In the composer*

**Today:** agentZ has no dictation yet. A task is building its engine now, on Telegram Dictator’s approach (MIT, `references/dictator`): Apple’s on-device `DictationTranscriber` with punctuation, a race between your Mac’s languages so you never pick one, a microphone choice that avoids a Bluetooth mic, and a short pre-roll so the first word isn’t cut. It gives the UI the partial and final text, the audio level, the detected language and the state (preparing, listening, finishing, error). This round is what you see and press. The image is today’s composer.

## 3. Seeing the words as you speak: Not decided yet

*In the composer*

**Today:** agentZ has no dictation yet. A task is building its engine now, on Telegram Dictator’s approach (MIT, `references/dictator`): Apple’s on-device `DictationTranscriber` with punctuation, a race between your Mac’s languages so you never pick one, a microphone choice that avoids a Bluetooth mic, and a short pre-roll so the first word isn’t cut. It gives the UI the partial and final text, the audio level, the detected language and the state (preparing, listening, finishing, error). This round is what you see and press. The image is today’s composer. The recognizer reports each phrase twice: first a guess that keeps changing, then the final words.

## 4. When you finish: Not decided yet

*In the composer*

**Today:** agentZ has no dictation yet. A task is building its engine now, on Telegram Dictator’s approach (MIT, `references/dictator`): Apple’s on-device `DictationTranscriber` with punctuation, a race between your Mac’s languages so you never pick one, a microphone choice that avoids a Bluetooth mic, and a short pre-roll so the first word isn’t cut. It gives the UI the partial and final text, the audio level, the detected language and the state (preparing, listening, finishing, error). This round is what you see and press. The image is today’s composer.

## 5. Shortcuts: Not decided yet

*Keys*

**Today:** agentZ has no dictation yet. A task is building its engine now, on Telegram Dictator’s approach (MIT, `references/dictator`): Apple’s on-device `DictationTranscriber` with punctuation, a race between your Mac’s languages so you never pick one, a microphone choice that avoids a Bluetooth mic, and a short pre-roll so the first word isn’t cut. It gives the UI the partial and final text, the audio level, the detected language and the state (preparing, listening, finishing, error). This round is what you see and press. The image is today’s composer. t3code binds ⌘⇧D (“composer.dictation”): a tap toggles, holding it 300 ms or more is push-to-talk until you let go, Esc cancels. Dictator uses a modifier alone (Option by default) with four modes: Hold or double-tap (default), Hold, Tap, Double-tap.

## 6. When you leave the thread, or agentZ: Not decided yet

*Keys*

**Today:** agentZ has no dictation yet. A task is building its engine now, on Telegram Dictator’s approach (MIT, `references/dictator`): Apple’s on-device `DictationTranscriber` with punctuation, a race between your Mac’s languages so you never pick one, a microphone choice that avoids a Bluetooth mic, and a short pre-roll so the first word isn’t cut. It gives the UI the partial and final text, the audio level, the detected language and the state (preparing, listening, finishing, error). This round is what you see and press. The image is today’s composer. t3code keeps listening when you open another thread and shows a pill at the top of the window with the thread’s name (GlobalVoiceInputIndicator); Dictator works in every app (it pastes into the focused one), with a floating panel under the notch.

## 7. Sounds and other audio: Not decided yet

*Feedback*

**Today:** agentZ has no dictation yet. A task is building its engine now, on Telegram Dictator’s approach (MIT, `references/dictator`): Apple’s on-device `DictationTranscriber` with punctuation, a race between your Mac’s languages so you never pick one, a microphone choice that avoids a Bluetooth mic, and a short pre-roll so the first word isn’t cut. It gives the UI the partial and final text, the audio level, the detected language and the state (preparing, listening, finishing, error). This round is what you see and press. The image is today’s composer. Dictator plays soft tones as it starts and stops (volume in its settings) and can mute other audio while you speak.

## 8. Settings › Dictation: Not decided yet

*Feedback*

**Today:** agentZ has no dictation yet. A task is building its engine now, on Telegram Dictator’s approach (MIT, `references/dictator`): Apple’s on-device `DictationTranscriber` with punctuation, a race between your Mac’s languages so you never pick one, a microphone choice that avoids a Bluetooth mic, and a short pre-roll so the first word isn’t cut. It gives the UI the partial and final text, the audio level, the detected language and the state (preparing, listening, finishing, error). This round is what you see and press. The image is today’s composer. Dictator’s settings: the shortcut and its mode, the engine, the language (or automatic), the microphone and “avoid Bluetooth”, sounds, where its panel sits, type as you speak, clean-up, and muting other audio.
