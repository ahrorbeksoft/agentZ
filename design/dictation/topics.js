// Dictation's topics: the mic, the recording state, the live view, finishing, shortcuts,
// away from the composer, sounds, and Settings.

const DC_NOW = 'agentZ has no dictation yet. A task is building its engine now, on Telegram Dictator’s approach (MIT, <code>references/dictator</code>): Apple’s on-device <code>DictationTranscriber</code> with punctuation, a race between your Mac’s languages so you never pick one, a microphone choice that avoids a Bluetooth mic, and a short pre-roll so the first word isn’t cut. It gives the UI the partial and final text, the audio level, the detected language and the state (preparing, listening, finishing, error). This round is what you see and press. The image is today’s composer.';
const DC_IMG = '../composer-subthreads/img/now-thread-working.png';

// 1. The mic at rest.
TOPICS.push({
  id: 'mic', section: 'In the composer', title: 'The mic',
  size: 'wide', rec: 'A',
  now: DC_NOW, nowImg: DC_IMG,
  options: [
    {
      key: 'A', name: 'A mic button before Send', from: 't3code’s ComposerSpeechButton',
      desc: 'A muted mic icon just before Send, in every composer (threads, subthreads, chats); the tooltip says “Start voice input ⌘⇧D”. It’s hidden where dictation can’t work (Linux for now), and greyed with the reason when Speech Recognition or the microphone isn’t allowed.',
      good: 'Always in the same place; Send keeps its meaning.', cost: 'One more button in the footer.',
      mock: () => dcScene(dcComposer() + csTip('Start voice input ⌘⇧D', 'right:66px;bottom:64px')),
    },
    {
      key: 'B', name: 'Send is the mic while the composer is empty', from: 'Telegram’s message bar',
      desc: 'With nothing typed, the Send button is a mic; once there’s text it turns back into Send. While the agent works, Steer takes its place as decided.',
      good: 'No extra button; reads like a chat app.', cost: 'You can’t dictate into a message you’ve started typing without the shortcut.',
      mock: () => dcScene(dcComposer({ right: dcRound(ic('mic', 'sm'), 'background:var(--ac);color:#1b1f26') })),
    },
    {
      key: 'C', name: 'A mic inside the text, at its end', from: 'macOS’s dictation field button',
      desc: 'A small mic sits at the right end of the text area (over the text, not in the footer), shown while the composer is focused or hovered.',
      good: 'Keeps the footer for who answers and sending.', cost: 'Hidden until you’re in the composer.',
      mock: () => dcScene(dcComposer({ text: 'Now do the same for the product page', top: `<span style="position:absolute;right:30px;top:8px">${ic('mic', 'sm mu')}</span>`, right: csSendOn() }).replace('<div style="border:1px solid', '<div style="position:relative;border:1px solid')),
    },
  ],
});

// 2. While recording.
TOPICS.push({
  id: 'recording', section: 'In the composer', title: 'While it listens',
  size: 'wide', rec: 'A',
  now: DC_NOW, nowImg: DC_IMG,
  options: [
    {
      key: 'A', name: 'A recording pill in the footer', from: 't3code’s ComposerSpeechRecordingPill',
      desc: 'The footer’s right turns into a pill: × (cancel, Esc), a red dot, the time, a waveform that follows your voice, and ✓ (finish). While it gets ready the dot is grey and ✓ spins. The rest of the composer stays as it is, the words appearing in the text (topic 3).',
      good: 'Small and clear; you see it hears you.', cost: 'The waveform is small.',
      mock: () => dcScene(dcComposer({ text: `${dcLive()}${dcCaret()}`, right: `<span class="row g2" style="height:30px;padding:0 3px;border-radius:15px;background:rgba(255,255,255,.06)">${dcRound(ic('x', 'xs'), 'color:var(--mu)')}${dcDot()}${dcTimer()}${dcWave({ bars: 22, h: 16 })}${dcRound(ic('check', 'xs'), 'background:var(--ac);color:#1b1f26')}</span>` })),
    },
    {
      key: 'B', name: 'The whole footer becomes the recorder', from: 'Telegram’s voice message bar',
      desc: 'While it listens, the footer’s controls give way to one wide bar: a pulsing red dot and the time at the left, a waveform across the middle, “Esc to cancel” and a large ✓ at the right.',
      good: 'Unmistakable; a big waveform.', cost: 'Hides who answers and the mode while you speak.',
      mock: () => dcScene(`<div style="border:1px solid var(--b);border-radius:12px;background:#2c313a;padding:10px 12px 8px"><div style="min-height:38px;font-size:14px;line-height:21px">${dcLive()}${dcCaret()}</div><div class="row g3" style="margin-top:6px;height:30px"><span style="width:10px;height:10px;border-radius:50%;background:var(--del);box-shadow:0 0 0 4px rgba(208,114,119,.2)"></span>${dcTimer()}<span class="grow row" style="justify-content:center">${dcWave({ bars: 60, h: 22, w: 3, gap: 3 })}</span><span class="xs" style="color:var(--ph)">Esc to cancel</span>${dcRound(ic('check', 'sm'), 'width:30px;height:30px;background:var(--ac);color:#1b1f26')}</div></div>`),
    },
    {
      key: 'C', name: 'Only the mic changes', from: 'macOS’s dictation',
      desc: 'The mic button turns red with a ring that swells with your voice; click it (or the shortcut) to finish, Esc to cancel. Nothing else changes.',
      good: 'The calmest.', cost: 'No time, no cancel button; easy to miss.',
      mock: () => dcScene(dcComposer({ text: `${dcLive()}${dcCaret()}`, right: `${dcRound(ic('mic', 'sm'), 'background:var(--del);color:#fff;box-shadow:0 0 0 5px rgba(208,114,119,.25),0 0 0 9px rgba(208,114,119,.1)')}${csSendIdle()}` })),
    },
  ],
});

// 3. The live view.
TOPICS.push({
  id: 'live', section: 'In the composer', title: 'Seeing the words as you speak',
  size: 'wide', rec: 'A',
  now: `${DC_NOW} The recognizer reports each phrase twice: first a guess that keeps changing, then the final words.`,
  nowImg: DC_IMG,
  options: [
    {
      key: 'A', name: 'Typed into the composer as you speak', from: 'Dictator’s “Type as you speak” (DictationLiveText, DictationLiveEdit)',
      desc: 'Words go into the text at the cursor as they’re heard: the settled ones in the text color, the guess still changing dimmed after them, replaced in place as it firms up. What you typed before stays; you can keep typing after you finish.',
      good: 'You read it where it will be sent; nothing to move.', cost: 'The text shifts while the guess changes.',
      mock: () => dcScene(dcComposer({ text: `Fix the checkout first. ${dcLive()}${dcCaret()}`, right: `<span class="row g2" style="height:30px;padding:0 3px;border-radius:15px;background:rgba(255,255,255,.06)">${dcRound(ic('x', 'xs'), 'color:var(--mu)')}${dcDot()}${dcTimer()}${dcWave({ bars: 22, h: 16 })}${dcRound(ic('check', 'xs'), 'background:var(--ac);color:#1b1f26')}</span>` })),
    },
    {
      key: 'B', name: 'A live caption over the composer', from: 'Dictator’s HUD (the panel under the notch)',
      desc: 'What’s heard shows in a caption strip over the composer (a waveform at its left, the language it settled on at its right); finishing drops the final words into the text at the cursor.',
      good: 'The composer’s text never jumps; you see the language it picked.', cost: 'Your eyes move between the caption and the text.',
      mock: () => dcScene(dcComposer({ text: `Fix the checkout first. ${dcCaret()}`, right: `${dcRound(ic('mic', 'sm'), 'background:var(--del);color:#fff')}${csSendOn()}` }), { above: `<div class="row g3" style="margin:0 6px 8px;padding:8px 12px;border:1px solid var(--b);border-radius:10px;background:var(--panel);box-shadow:0 8px 24px rgba(0,0,0,.35);font-size:14px">${dcWave({ bars: 14, h: 16 })}<span class="grow">${dcLive()}</span><span class="xs" style="color:var(--ph)">English</span></div>` }),
    },
    {
      key: 'C', name: 'A, with words flying in', from: 'Dictator’s word flight (DictationFlight)',
      desc: 'As A, but each settled word lifts off the waveform and lands at the cursor with a short glide; the guess stays dimmed in place.',
      good: 'Lively; you feel it working.', cost: 'Motion while you read; more to build.',
      mock: () => dcScene(dcComposer({ text: `Fix the checkout first. Now do the same for the product page,${dcCaret()}`, right: `<span class="row g2" style="height:30px;padding:0 3px;border-radius:15px;background:rgba(255,255,255,.06)">${dcRound(ic('x', 'xs'), 'color:var(--mu)')}${dcDot()}${dcTimer()}${dcWave({ bars: 22, h: 16 })}${dcRound(ic('check', 'xs'), 'background:var(--ac);color:#1b1f26')}</span>` }) + `<span style="position:absolute;right:190px;bottom:92px;font-size:14px;opacity:.85;transform:rotate(-4deg)">and</span><span style="position:absolute;right:150px;bottom:72px;font-size:14px;opacity:.6">check</span><svg style="position:absolute;right:120px;bottom:56px;width:180px;height:60px;overflow:visible" viewBox="0 0 180 60"><path d="M170 55 C 120 50, 80 20, 10 8" fill="none" stroke="var(--ac)" stroke-width="1" stroke-dasharray="3 4" opacity=".5"/></svg>`),
    },
  ],
});

// 4. Finishing.
TOPICS.push({
  id: 'finish', section: 'In the composer', title: 'When you finish',
  size: 'medium', rec: 'A',
  now: DC_NOW, nowImg: DC_IMG,
  options: [
    {
      key: 'A', name: 'The text stays for you to send', from: 't3code',
      desc: '✓, the shortcut again or letting go (when holding) finishes: the final words settle in the composer and nothing is sent; Enter sends as usual. ⌘↵ while it listens finishes and sends at once.',
      good: 'You check the words before the agent gets them.', cost: 'One more key to send.',
      mock: () => dcScene(dcComposer({ text: `Fix the checkout first. Now do the same for the product page, and check the image sizes too.${dcCaret()}`, right: `${dcMic()}${csSendOn()}` }) + csTip('↵ Send · ⌘↵ while listening finishes and sends', 'right:24px;bottom:64px')),
    },
    {
      key: 'B', name: 'Sends when you finish', from: 'Telegram’s voice messages',
      desc: 'Finishing sends the message right away (or steers it in while the agent works, as decided); Esc cancels. Holding ⇧ as you finish keeps it in the composer instead.',
      good: 'Talk and it’s gone: the fastest.', cost: 'A misheard word goes to the agent.',
      mock: () => dcScene(dcComposer({ text: '', right: `${dcMic()}${csSendIdle()}` }), { conversation: `${puBubble(CS_ASK)}${puPara('The bundle is 1.4 MB; I split it. Interactive in 1.6 s now.')}${puBubble('Now do the same for the product page, and check the image sizes too.', { after: `<span class="row g1 xs" style="color:var(--ph);margin-top:3px">${ic('mic', 'xs')}Dictated</span>` })}` }),
    },
    {
      key: 'C', name: 'A setting, A by default', from: 'Dictator’s modes (paste or copy only)',
      desc: 'Settings › Dictation: “When I finish: Keep the text / Send it”.',
      good: 'Each way for whoever wants it.', cost: 'One more setting.',
      mock: () => csSettingsPage('Dictation', `<div style="margin-top:14px">${puSetRow('When I finish', 'Keep the words in the composer, or send them at once.', `<span class="row g1 sm" style="padding:3px 10px;border:1px solid var(--b);border-radius:6px">Keep the text ${ic('chev-down', 'xs mu')}</span>`, { first: true })}</div>`, { w: 700, h: 300 }),
    },
  ],
});

// 5. Shortcuts.
TOPICS.push({
  id: 'shortcuts', section: 'Keys', title: 'Shortcuts',
  size: 'wide', rec: 'C',
  now: `${DC_NOW} t3code binds ⌘⇧D (“composer.dictation”): a tap toggles, holding it 300 ms or more is push-to-talk until you let go, Esc cancels. Dictator uses a modifier alone (Option by default) with four modes: Hold or double-tap (default), Hold, Tap, Double-tap.`,
  nowImg: DC_IMG,
  options: [
    {
      key: 'A', name: '⌘⇧D, tap or hold', from: 't3code’s useDictationShortcut',
      desc: '⌘⇧D (Ctrl-Shift-D on Linux) in a composer: a tap starts and the next tap finishes; holding it is push-to-talk, letting go finishes. Esc cancels. Shown in the mic’s tooltip and the Shortcuts sheet.',
      good: 'Works like t3code; nothing system-wide.', cost: 'Three keys to start.',
      mock: () => dcScene(dcComposer() + `<div class="row g2 sm" style="position:absolute;left:50%;top:40%;transform:translate(-50%,-50%);padding:8px 14px;border:1px solid var(--b);border-radius:10px;background:var(--panel)">${mpKbd('⌘')}${mpKbd('⇧')}${mpKbd('D')}<span style="color:var(--mu)">tap to toggle · hold to talk</span></div>`),
    },
    {
      key: 'B', name: 'Hold a modifier alone', from: 'Dictator’s shortcut (Option, hold or double-tap)',
      desc: 'Hold Right Option (or the key you choose) while agentZ is in front: talk, let go to finish. Double-tap it for hands-free; tap again to finish. Esc cancels.',
      good: 'One key, no reach; push-to-talk feels natural.', cost: 'A modifier alone can clash with keyboard layouts that use Right Option for characters.',
      mock: () => dcScene(dcComposer() + `<div class="row g2 sm" style="position:absolute;left:50%;top:40%;transform:translate(-50%,-50%);padding:8px 14px;border:1px solid var(--b);border-radius:10px;background:var(--panel)">${mpKbd('Right ⌥')}<span style="color:var(--mu)">hold to talk · double-tap for hands-free</span></div>`),
    },
    {
      key: 'C', name: 'Both, the modifier set in Settings', from: 't3code’s key with Dictator’s modifier modes',
      desc: '⌘⇧D always works as A. Settings › Dictation adds a push-to-talk key (off, Right ⌥, Right ⌘, Fn, or one you press) and its mode: Hold or double-tap, Hold, Tap, Double-tap, as Dictator names them.',
      good: 'A key for everyone, push-to-talk for whoever wants it.', cost: 'More to explain in Settings.',
      mock: () => csSettingsPage('Dictation', `<div style="margin-top:14px">${puSetRow('Shortcut', 'Start and finish in any composer. Tap to toggle, hold to talk.', `<span class="row g1">${mpKbd('⌘')}${mpKbd('⇧')}${mpKbd('D')}</span>`, { first: true })}${puSetRow('Push-to-talk key', 'A key held alone to talk while agentZ is in front.', `<span class="row g1 sm" style="padding:3px 10px;border:1px solid var(--b);border-radius:6px">Right ⌥ ${ic('chev-down', 'xs mu')}</span>`)}${puSetRow('Mode', 'Hold to talk, or double-tap to talk hands-free.', `<span class="row g1 sm" style="padding:3px 10px;border:1px solid var(--b);border-radius:6px">Hold or double-tap ${ic('chev-down', 'xs mu')}</span>`)}</div>`, { w: 700, h: 340 }),
    },
  ],
});

// 6. Away from the composer.
TOPICS.push({
  id: 'away', section: 'Keys', title: 'When you leave the thread, or agentZ',
  size: 'wide', rec: 'A',
  now: `${DC_NOW} t3code keeps listening when you open another thread and shows a pill at the top of the window with the thread’s name (GlobalVoiceInputIndicator); Dictator works in every app (it pastes into the focused one), with a floating panel under the notch.`,
  nowImg: DC_IMG,
  options: [
    {
      key: 'A', name: 'It keeps listening; a pill at the top names the thread', from: 't3code’s GlobalVoiceInputIndicator',
      desc: 'Open another thread or Workspaces while it listens and a small pill appears at the top of the window: the thread’s name (click to go back), then the recording pill (×, time, waveform, ✓). The words go to the thread you started in.',
      good: 'Look something up while you talk.', cost: 'Easy to forget it’s still listening (the pill says so).',
      mock: () => csFrame(`<div class="row g2" style="position:absolute;left:50%;top:10px;transform:translateX(-50%);padding:3px;border-radius:16px;background:var(--panel);box-shadow:0 8px 24px rgba(0,0,0,.4);border:1px solid var(--b)"><span class="sm" style="padding:0 10px">Speed up the checkout page</span><span class="row g2" style="height:28px;padding:0 3px;border-radius:14px;background:rgba(255,255,255,.06)">${dcRound(ic('x', 'xs'), 'color:var(--mu)')}${dcDot()}${dcTimer('0:12')}${dcWave({ bars: 16, h: 14 })}${dcRound(ic('check', 'xs'), 'background:var(--ac);color:#1b1f26')}</span></div><div style="padding-top:60px">${puBubble('Which pages load the product images?')}${puPara('Three: the product page, the cart and search results.')}</div>`, { w: 700, h: 300 }),
    },
    {
      key: 'B', name: 'Leaving the thread finishes it', from: 'new',
      desc: 'Switching thread or view finishes the dictation where you were (the words stay in its composer); nothing listens in the background.',
      good: 'Never listens when you don’t expect it.', cost: 'You can’t look elsewhere mid-sentence.',
      mock: () => dcScene(dcComposer({ text: `Now do the same for the product page,${dcCaret()}`, right: `${dcMic()}${csSendOn()}` }) + csTip('Dictation finished when you left the thread', 'left:50%;top:30%;transform:translateX(-50%)')),
    },
    {
      key: 'C', name: 'A, and in every app', from: 'Dictator (system-wide dictation)',
      desc: 'As A, plus the push-to-talk key works in any app while agentZ runs: a small panel under the notch shows the waveform and words, and finishing pastes them into the focused app (needs Accessibility, from the Permissions page).',
      good: 'agentZ’s dictation everywhere.', cost: 'A global key and Accessibility; more than agentZ needs.',
      mock: () => frame(`<div style="position:relative;height:100%;background:linear-gradient(180deg,#2d3440,#1d2129)"><div style="position:absolute;left:50%;top:0;transform:translateX(-50%);width:170px;height:26px;border-radius:0 0 12px 12px;background:#000"></div><div class="row g2" style="position:absolute;left:50%;top:34px;transform:translateX(-50%);padding:8px 14px;border-radius:14px;background:rgba(20,22,27,.92);box-shadow:0 10px 28px rgba(0,0,0,.5);font-size:13px;color:#dce0e5">${dcWave({ bars: 14, h: 14 })}<span>${dcLive('Reply that I’ll be there', ' at five')}</span></div><div style="position:absolute;left:60px;top:110px;width:560px;height:150px;border-radius:10px;background:#f4f4f5;padding:14px;color:#222;font:13px -apple-system">Notes — Meeting<br><br>Reply that I’ll be there|</div></div>`, { w: 700, h: 300 }),
    },
  ],
});

// 7. Sounds.
TOPICS.push({
  id: 'sounds', section: 'Feedback', title: 'Sounds and other audio',
  size: 'medium', rec: 'A',
  now: `${DC_NOW} Dictator plays soft tones as it starts and stops (volume in its settings) and can mute other audio while you speak.`,
  nowImg: DC_IMG,
  options: [
    {
      key: 'A', name: 'Soft start and stop tones, on by default', from: 'Dictator’s DictationTones',
      desc: 'A short rising tone when it starts listening and a falling one when it finishes (none on cancel), at a low volume; Settings › Dictation can turn them off. Other audio is left alone.',
      good: 'You know it heard the key without looking.', cost: 'Sound in a quiet room.',
      mock: () => csSettingsPage('Dictation', `<div style="margin-top:14px">${puSetRow('Sounds', 'A soft tone as it starts and finishes listening.', puSwitch(true), { first: true })}</div>`, { w: 700, h: 260 }),
    },
    {
      key: 'B', name: 'A, plus lowering other audio', from: 'Dictator’s “Mute other audio”',
      desc: 'As A, and a second switch, off by default: “Lower other audio while listening”, which ducks music and videos and brings them back after.',
      good: 'Cleaner recognition with music on.', cost: 'Touches the system’s audio.',
      mock: () => csSettingsPage('Dictation', `<div style="margin-top:14px">${puSetRow('Sounds', 'A soft tone as it starts and finishes listening.', puSwitch(true), { first: true })}${puSetRow('Lower other audio while listening', 'Music and videos get quieter while you speak.', puSwitch(false))}</div>`, { w: 700, h: 300 }),
    },
    {
      key: 'C', name: 'Silent', from: 't3code',
      desc: 'No sounds; the pill and waveform are the only signs.',
      good: 'Nothing to configure.', cost: 'Push-to-talk without looking gives no confirmation.',
      mock: () => dcScene(dcComposer({ right: `<span class="row g2" style="height:30px;padding:0 3px;border-radius:15px;background:rgba(255,255,255,.06)">${dcRound(ic('x', 'xs'), 'color:var(--mu)')}${dcDot()}${dcTimer('0:01')}${dcWave({ bars: 22, h: 16 })}${dcRound(ic('check', 'xs'), 'background:var(--ac);color:#1b1f26')}</span>` })),
    },
  ],
});

// 8. Settings.
TOPICS.push({
  id: 'settings', section: 'Feedback', title: 'Settings › Dictation',
  size: 'wide', rec: 'A',
  now: `${DC_NOW} Dictator’s settings: the shortcut and its mode, the engine, the language (or automatic), the microphone and “avoid Bluetooth”, sounds, where its panel sits, type as you speak, clean-up, and muting other audio.`,
  nowImg: DC_IMG,
  options: [
    {
      key: 'A', name: 'A short page, the rest automatic', from: 'Dictator’s settings, trimmed',
      desc: 'Settings › Dictation (macOS): the shortcut and push-to-talk (topic 5), Languages (“Automatic: English, Russian, Uzbek”, from your Mac’s languages and keyboards, with a menu to pick some), Microphone (“Automatic · MacBook Pro Microphone”, avoiding Bluetooth), and topics 4 and 7’s choices. A status row says if Speech Recognition or the microphone needs allowing, with Open System Settings.',
      good: 'Everything there is to set, on one screen.', cost: 'A new Settings page.',
      mock: () => csSettingsPage('Dictation', `<div style="margin-top:14px">${puSetRow('Shortcut', 'Tap to toggle, hold to talk.', `<span class="row g1">${mpKbd('⌘')}${mpKbd('⇧')}${mpKbd('D')}</span>`, { first: true })}${puSetRow('Languages', 'Listens for each and keeps the one you speak.', `<span class="row g1 sm" style="padding:3px 10px;border:1px solid var(--b);border-radius:6px">Automatic · English, Russian ${ic('chev-down', 'xs mu')}</span>`)}${puSetRow('Microphone', 'Avoids a Bluetooth mic when there’s another.', `<span class="row g1 sm" style="padding:3px 10px;border:1px solid var(--b);border-radius:6px">Automatic · MacBook Pro ${ic('chev-down', 'xs mu')}</span>`)}${puSetRow('Sounds', 'A soft tone as it starts and finishes.', puSwitch(true))}${puSetRow(`<span class="row g2">${ic('check-circle', 'sm')}Speech Recognition and Microphone</span>`, 'Allowed.', '')}</div>`, { w: 700, h: 400 }),
    },
    {
      key: 'B', name: 'In Settings › General, three rows', from: 'new',
      desc: 'No page: General gets Dictation shortcut, Languages and Sounds; the microphone is always automatic.',
      good: 'Nothing new to find.', cost: 'No microphone choice; push-to-talk has no home.',
      mock: () => csSettingsPage('General', `<div style="margin-top:14px">${puSetRow('Dictation shortcut', 'Tap to toggle, hold to talk.', `<span class="row g1">${mpKbd('⌘')}${mpKbd('⇧')}${mpKbd('D')}</span>`, { first: true })}${puSetRow('Dictation languages', 'Listens for each and keeps the one you speak.', `<span class="row g1 sm" style="padding:3px 10px;border:1px solid var(--b);border-radius:6px">Automatic ${ic('chev-down', 'xs mu')}</span>`)}${puSetRow('Dictation sounds', '', puSwitch(true))}</div>`, { w: 700, h: 300 }),
    },
  ],
});
