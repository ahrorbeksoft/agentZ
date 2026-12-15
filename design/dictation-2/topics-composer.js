// Dictation 2, in the composer: the mic, what listening looks like, the words as you speak,
// and what shows when you leave the thread. Mocks come from mock-dictation-2.js (d2…).

const D2_TYPED = 'Fix the cart badge. ';
const D2_SETTLED = 'So um, I think the checkout page should, uh, show the total';
const D2_GUESS = ' before the pay';
const D2_RAW = 'So um, I think the checkout page should, uh, show the total before the pay button.';
const D2_CLEAN = 'I think the checkout page should show the total before the pay button.';
const D2_THREAD = 'Checkout page with pay button';

// What every composer topic starts from.
const D2_NOW = 'Nothing today. Dictation was removed from agentZ on December 12, 2026 (`10bd5df7`) and went to Ovoz, the standalone menu-bar app (`~/projects/dictation`). The desktop composer’s footer has Add Context, who answers, the session’s settings, the context ring (from half full) and Send: no mic, and ⌘⇧D does nothing in a thread (in Workspaces it splits a pane down). The phone composer’s mic only focuses the composer for the keyboard’s own dictation. The picture is today’s composer, captured from the Linux app.';
const D2_NOW_IMG = 'img/now-composer-crop.png';
const d2Live = (typed = '') => `${typed}${D2_SETTLED}${d2Guess(D2_GUESS)}${d2Caret()}`;
const d2PillWords = () => d2Capsule(`${d2Bars(5)}<span style="color:#b9bdc6">…the checkout page should, uh, show the total</span><span style="color:#b9bdc6;opacity:.5"> before the pay</span>`, { tone: 'black' });

TOPICS.push({
  id: 'mic', section: 'In the composer', title: 'The mic', size: 'medium', rec: 'A',
  ask: 'Where is the control that starts dictation?',
  now: `${D2_NOW} Before it was removed (\`agent_view/dictation.rs\` at \`3babcd50\`): a 30 px circle with a muted mic before Send, in every desktop composer, with the tooltip “Start Voice Input ⌘⇧D”; hidden on Linux and in archived threads.`,
  nowImg: D2_NOW_IMG,
  issues: ['There’s no way to dictate in agentZ without Ovoz running and typing into it from outside.'],
  options: [
    { key: 'A', name: 'A circle before Send', from: 'agentZ before removal (`design/model-picker-3`, 8 A); t3code’s place for it',
      desc: 'A 30 px circle with a muted mic just before Send, the size of Send and Stop, in every desktop composer (threads, subthreads, chats, the new thread screen). The tooltip says “Start Voice Input ⌘⇧D”. Hidden where the app can’t record.',
      good: 'Where it was when it shipped; one size with Send and Stop.', cost: 'One more round control at the right of a narrow footer.',
      mock: () => d2Thread(d2Composer({ mic: d2Mic('circle', { tip: 'Start Voice Input ⌘⇧D', hover: true }) })) },
    { key: 'B', name: 'A bare mic icon', from: 't3code (`ComposerSpeechButton`, a ghost icon button)',
      desc: 'The same place, without the circle: a muted mic icon that gets a hover background, as t3code draws it. It never changes size in any state.',
      good: 'Quieter; Send stays the only filled control.', cost: 'Doesn’t match Send and Stop’s circles; a smaller target.',
      mock: () => d2Thread(d2Composer({ mic: d2Mic('ghost', { tip: 'Start Voice Input ⌘⇧D', hover: true }) })) },
    { key: 'C', name: 'Send turns into the mic', from: 'new (Telegram’s and WhatsApp’s composers)',
      desc: 'While the composer is empty, Send’s circle shows a mic. Typing brings ↑ back. While a turn runs and the composer is empty, Stop keeps its place and the mic sits before it as in A.',
      good: 'No extra control; an empty composer’s Send does nothing today.', cost: 'Send’s place means two things; no mic once you’ve typed, so only ⌘⇧D adds speech to a draft.',
      mock: () => d2Steps([
        ['Empty', d2Composer({ mic: '', send: 'mic' })],
        ['Something typed', d2Composer({ editor: `${D2_TYPED}${d2Caret()}`, mic: '', send: 'on' })],
      ], { h: 300 }) },
    { key: 'D', name: 'Beside Add Context, at the left', from: 'new (agentZ’s phone composer keeps its mic apart from Send)',
      desc: 'A bare mic after Add Context at the footer’s left: what goes into the message at the left, who answers in the middle, Send alone at the right.',
      good: 'Send keeps the right to itself; input tools sit together.', cost: 'Far from where the hand goes to send; the left already wraps first in a side panel.',
      mock: () => d2Thread(d2Composer({ mic: '', afterAttach: d2Mic('ghost', { tip: 'Start Voice Input ⌘⇧D', hover: true }) })) },
    { key: 'E', name: 'No button: the shortcut and the menu', from: 'new (Zed has no mic; its actions live in menus and keys)',
      desc: '⌘⇧D starts it, and Add Context’s menu gets “Dictate”. While it runs, the states of the next topics show in a capsule over the footer.',
      good: 'The footer stays as it is today.', cost: 'Nobody finds it; every state needs a floating piece.',
      mock: () => d2Thread(d2Composer({ mic: '', floatAlign: 'left', float: d2Menu([
        ['Files & Directories', { icon: 'file' }], ['Threads', { icon: 'chat' }], ['Artifacts', { icon: 'layers' }], ['Image', { icon: 'image' }],
        ['', { sep: true }], ['Dictate', { icon: 'mic', key: '⌘⇧D', hl: true }],
      ], { w: 220 }) }), { h: 330 }) },
  ],
});

TOPICS.push({
  id: 'listening', section: 'In the composer', title: 'While it listens', size: 'medium', rec: 'A',
  ask: 'What does the composer look like while you speak, and how do you stop?',
  now: `${D2_NOW} Before it was removed: a spinner in the circle while it started (“Starting voice input…”), then the circle widened into a soft-red pill with five bars that followed your voice and a stop square (tooltip “Stop Voice Input · English · 0:07”); a click or ⌘⇧D finished, Escape cancelled and took the words back out, and a spinner (“Transcribing…”) showed during the final pass.`,
  nowImg: D2_NOW_IMG,
  options: [
    { key: 'A', name: 'A red pill with live bars', from: 'agentZ before removal (`design/model-picker-3`, 8 A)',
      desc: 'The mic widens into a soft-red pill: five bars follow your voice, then a stop square. Click it or press ⌘⇧D to finish, Escape to cancel. A spinner stands in the circle while it starts and during the final pass.',
      good: 'One control says everything; the level shows the mic hears you.', cost: 'The footer’s right shifts by the pill’s width.',
      mock: () => d2Steps([
        ['Starting', d2Composer({ mic: d2Mic('spin') })],
        ['Listening', d2Composer({ editor: d2Live(), mic: d2Mic('pill', { tip: 'Stop Voice Input · English · 0:07' }) })],
        ['Final pass', d2Composer({ editor: `${D2_RAW}${d2Caret()}`, mic: d2Mic('spin'), send: 'on' })],
      ], { h: 470 }) },
    { key: 'B', name: 'Mic becomes Stop, bars fill the draft', from: 't3code today (`ComposerSpeechButton`, `ComposerDictationLevel`)',
      desc: 'The mic never moves or grows: a red stop square while recording, a spinner while it starts or transcribes. A full row of level bars stands in for an empty draft’s text; over a draft that has text, a short meter floats above the composer.',
      good: 'Nothing in the footer shifts; a big, clear level.', cost: 'Goes with “nothing until you stop” (next topic): the bars take the place live words would.',
      mock: () => d2Steps([
        ['Empty draft', d2Composer({ editor: d2LevelRow(), mic: d2Mic('stop', { tip: 'Stop Voice Input ⌘⇧D · Esc discards' }) })],
        ['Draft with text', d2Composer({ editor: `${D2_TYPED}${d2Caret()}`, mic: d2Mic('stop'), float: d2Capsule(d2Bars(34, { color: 'text', h: 18, fade: true })) })],
      ], { h: 360 }) },
    { key: 'C', name: 'Only the mic turns red', from: 'the first round’s pick (`design/dictation`, 2 C; macOS’s dictation)',
      desc: 'The mic’s circle turns red with a ring that swells with your voice. Click it or press ⌘⇧D to finish, Escape to cancel. Nothing else changes.',
      good: 'The calmest; nothing moves.', cost: 'A ring shows less of the level than bars; no stop glyph says a click ends it.',
      mock: () => d2Thread(d2Composer({ editor: d2Live(), mic: d2Mic('ring', { tip: 'Stop Voice Input ⌘⇧D' }) })) },
    { key: 'D', name: 'The card glows red', from: 'Ovoz’s pill (`design/pill`, 1 A, from Hex)',
      desc: 'The composer card is the pill: a thin red rim, brightest at its right end where the words arrive, with a soft glow that follows your voice. The mic is a stop square.',
      good: 'You can’t miss that it’s listening, even looking at the text.', cost: 'Red on the card reads as an error in agentZ (the thread’s error is the card’s top section).',
      mock: () => d2Thread(d2Composer({ editor: d2Live(), rim: 'red', mic: d2Mic('stop') })) },
    { key: 'E', name: 'A level line in the footer', from: 'new (t3code’s `compact` meter, which shares the controls’ row)',
      desc: 'The footer’s free middle becomes a line of bars with the time; the mic is a stop square. Settings chips give way to it while it listens.',
      good: 'A wide level without touching the text or the card.', cost: 'Hides the session’s settings while you speak; nothing to show in a narrow side panel.',
      mock: () => d2Thread(d2Composer({ editor: d2Live(), right: `${d2Bars(44, { color: 'error', fade: true })}${d2Muted('0:07')}`, mic: d2Mic('stop') })) },
  ],
});

TOPICS.push({
  id: 'words', section: 'In the composer', title: 'The words as you speak', size: 'medium', rec: 'A',
  ask: 'Where do the words show while you’re still speaking?',
  now: `${D2_NOW} Before it was removed: words went into the composer at the cursor as they were heard, the settled ones in the text color and the guess still changing dimmed after them (\`dictation/insertion.rs\`); what you had typed stayed. tinyasr gives settled words, an open sentence re-decoded at each pause, and a streaming guess; its final pass at the stop corrects the last sentence. Ovoz now shows the words in its pill and pastes at the end, with “Type as I speak” as an option.`,
  nowImg: D2_NOW_IMG,
  options: [
    { key: 'A', name: 'Typed in, the guess dimmed', from: 'agentZ before removal (`design/dictation`, 3 A; Dictator’s “Type as you speak”)',
      desc: 'Words go into the text at the cursor as they’re heard: settled ones in the text color, the guess dimmed after them and replaced in place as it firms up. What you typed before stays, and you can type on after you finish.',
      good: 'You read it where it will be sent; built once already.', cost: 'A clean-up pass has to replace words that are already in the text.',
      mock: () => d2Thread(d2Composer({ editor: d2Live(D2_TYPED), mic: d2Mic('pill') })) },
    { key: 'B', name: 'A, with Telegram’s animation', from: 'Ovoz’s pick (`design/app`, 2 B; Telegram’s `DictationTextAnimator`)',
      desc: 'As A, and each new word starts in the accent blue and fades to the text color over 750 ms, its letters growing in 22 ms apart; words the final pass may still change stay at half opacity. With Reduce Motion they only fade in.',
      good: 'Shows which words are new and which may change; the same as Ovoz’s pill.', cost: 'The composer’s text input has to animate ranges; motion in a text you’re reading.',
      mock: () => d2Thread(d2Composer({ editor: `${D2_TYPED}So um, I think the checkout page should, uh, ${d2Guess('show the total')}${d2New(' before the pay')}${d2Caret()}`, mic: d2Mic('pill') })) },
    { key: 'C', name: 'In a pill above, put in at the end', from: 'Ovoz’s pick (`design/pill`, 3 A, from Hex)',
      desc: 'The words show in Ovoz’s black pill over the composer, one line that scrolls. The draft isn’t touched until you finish; then the final text goes in at once, cleaned up if that’s on.',
      good: 'Clean-up never rewrites text you’ve seen in the draft; the same look as Ovoz.', cost: 'You read in one place and get the text in another; a second surface over the conversation.',
      mock: () => d2Thread(d2Composer({ editor: `${D2_TYPED}${d2Caret()}`, mic: d2Mic('stop'), floatAlign: 'center', float: d2PillWords() }), { h: 250 }) },
    { key: 'D', name: 'Nothing until you stop', from: 't3code (“the draft updates after you stop”)',
      desc: 'Only the level shows while you speak. The transcript arrives when you finish, after the final pass and any clean-up.',
      good: 'The simplest; one insertion, one undo step.', cost: 'No sign it’s hearing the right words or language until the end.',
      mock: () => d2Thread(d2Composer({ editor: d2LevelRow(), mic: d2Mic('stop') })) },
    { key: 'E', name: 'A preview line under the draft', from: 'new',
      desc: 'The live words run in a muted line between the draft and the footer, newest at the right. The draft gets the final text when you finish.',
      good: 'Words stay inside the card without touching the draft.', cost: 'The card grows a line while you speak; long dictations show only their end.',
      mock: () => d2Thread(d2Composer({ editor: `${D2_TYPED}${d2Caret()}`, mic: d2Mic('pill'), strip: `${d2Muted('…the checkout page should, uh, show the total')}${d2Guess(D2_GUESS)}` }), { h: 250 }) },
  ],
});

TOPICS.push({
  id: 'away', section: 'In the composer', title: 'Away from the thread', size: 'wide', rec: 'A',
  ask: 'You open another thread, Workspaces or Settings while it listens. What shows?',
  now: `${D2_NOW} Before it was removed: one dictation ran app-wide and kept listening when its thread left the screen; a centered pill at the top of the window named the thread, with the time, × to cancel and ✓ to finish, and its title went back to the thread (\`shell/dictation.rs\`, t3code’s \`GlobalVoiceInputIndicator\`). The push-to-talk key that worked in other apps, with its floating transcript, is Ovoz’s now and isn’t part of this round.`,
  nowImg: D2_NOW_IMG,
  options: [
    { key: 'A', name: 'A pill at the top of the window', from: 'agentZ before removal; t3code’s `GlobalVoiceInputIndicator`',
      desc: 'While the dictating thread is out of sight, a pill at the window’s top center shows the bars, the thread’s title and the time, with × to cancel and ✓ to finish. Its title goes back to the thread.',
      good: 'You never lose a running microphone; built once already.', cost: 'A floating piece over the title bar’s line.',
      mock: () => d2Window({ top: d2Capsule(`${d2Bars(5)}<span>${D2_THREAD}</span>${d2Muted('0:12')}${d2X()}${d2Btn('✓', { kind: 'filled' })}`) }) },
    { key: 'B', name: 'The thread’s card shows it', from: 'new',
      desc: 'The thread’s card in the sidebar shows red bars where its status is. Clicking the card goes back. No pill.',
      good: 'Uses the place that already says what each thread is doing.', cost: 'Invisible with the sidebar closed or the card scrolled away; no way to finish from afar.',
      mock: () => d2Window({ cardMark: d2Bars(5) }) },
    { key: 'C', name: 'Both: the pill and the card', from: 'A and B',
      desc: 'The pill at the top, and the bars on the thread’s card.',
      good: 'Seen wherever you look.', cost: 'Two marks for one thing.',
      mock: () => d2Window({ cardMark: d2Bars(5), top: d2Capsule(`${d2Bars(5)}<span>${D2_THREAD}</span>${d2Muted('0:12')}${d2X()}${d2Btn('✓', { kind: 'filled' })}`) }) },
    { key: 'D', name: 'Leaving finishes it', from: 'new',
      desc: 'Opening another thread or view finishes the dictation: the words (cleaned up if that’s on) stay in that thread’s draft. Nothing shows elsewhere.',
      good: 'No app-wide session to keep; the microphone is never on out of sight.', cost: 'You can’t look something up in another thread while you speak.',
      mock: () => d2Window({ note: 'Leaving finished the dictation. The words are in that thread’s draft.' }) },
    { key: 'E', name: 'Ovoz’s pill, bottom center', from: 'Ovoz’s picks (`design/pill`, 1 A and 2 A)',
      desc: 'Ovoz’s black pill with the red rim sits at the window’s bottom center with the bars and the words, wherever you are in the app. Clicking it goes back to the thread.',
      good: 'You keep reading the words while away; the same piece as Ovoz.', cost: 'Covers the other thread’s composer area; two pills on screen if Ovoz runs too.',
      mock: () => d2Window({ bottom: d2PillWords() }) },
  ],
});
