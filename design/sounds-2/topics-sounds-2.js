// The three sounds (`sound.rs`'s `Sound`, `assets/sounds/`): Finished, Needs input and
// Waiting, with options for each. The "new" ones come from synth.py.

const piece = (html, w = 760) => `<div class="m" style="width:${w}px">${html}</div>`;
const playBtn = (file, label) => `<span class="btn sm" style="cursor:pointer" onclick="event.stopPropagation();new Audio('audio/${file}').play()">${ic('play', 'xs')}${label}</span>`;
const soundCard = (rows) => piece(`<div class="col" style="padding:16px;gap:10px">${rows.map(([label, file, detail]) => `<div class="row g3"><span class="grow">${label}<div class="sm mu">${detail}</div></span>${playBtn(file, 'Play')}</div>`).join('')}</div>`, 420);
const one = (label, file, detail) => soundCard([[label, file, detail]]);

TOPICS.push({
  id: 'finished', section: 'Sounds', title: 'Finished', size: 'medium', rec: 'A',
  now: 'Zed’s agent_done (1.6 s): a soft, low two-part chime.',
  options: [
    { key: 'A', name: 'Keep Zed’s agent done', from: 'Zed',
      desc: 'No change.', good: 'Calm, and you know it already.', cost: 'Long (1.6 s) next to the others.',
      mock: () => one('Finished', 'finished-now.wav', 'agent_done.wav · 1.6 s') },
    { key: 'B', name: 't3code’s completion', from: 't3code',
      desc: 't3code’s sound for a finished turn (CC0).', good: 'Short (0.65 s) and clear.', cost: 'Brighter, closer to an alert.',
      mock: () => one('Finished', 'finished-t3code.mp3', 'notification-completion.mp3 · 0.65 s') },
    { key: 'C', name: 'herdr’s done', from: 'herdr',
      desc: 'herdr’s sound for an agent going idle (Apache-2.0).', good: 'Soft; made for exactly this.', cost: 'Can’t also be the Waiting sound.',
      mock: () => one('Finished', 'finished-herdr-done.mp3', 'done.mp3 · 1.1 s') },
    { key: 'D', name: 'Two bell notes up', from: 'new',
      desc: 'Two soft bell notes rising a fourth: something settling. Pairs with Waiting’s notes going down.', good: 'Gentle, and part of one family with the other new sounds.', cost: 'New to you.',
      mock: () => one('Finished', 'finished-rising.mp3', 'two notes up · 1.45 s') },
    { key: 'E', name: 'A quick arpeggio', from: 'new',
      desc: 'Three soft bell notes, C E G, in quick succession.', good: 'Reads as “done” at once.', cost: 'The most cheerful; may tire over a day of turns.',
      mock: () => one('Finished', 'finished-arpeggio.mp3', 'three notes · 1.4 s') },
  ],
});

TOPICS.push({
  id: 'input', section: 'Sounds', title: 'Needs input', size: 'medium', rec: 'A',
  now: 't3code’s notification-input (0.76 s), the loudest of the three after the click (peak −3 dB).',
  options: [
    { key: 'A', name: 'Keep t3code’s input', from: 't3code',
      desc: 'No change.', good: 'You know it; it gets attention, as it should.', cost: 'Louder than the others.',
      mock: () => one('Needs input', 'input-now.mp3', 'notification-input.mp3 · 0.76 s') },
    { key: 'B', name: 'herdr’s request', from: 'herdr',
      desc: 'herdr’s sound for an agent that’s blocked on you (Apache-2.0).', good: 'Made for exactly this; matches herdr’s done if you pick that.', cost: 'The longest (1.5 s).',
      mock: () => one('Needs input', 'input-herdr-request.mp3', 'request.mp3 · 1.5 s') },
    { key: 'C', name: 'Zed’s someone joined', from: 'Zed',
      desc: 'Zed’s two-tone call sound for a guest joining.', good: 'Short (0.33 s) and friendly; Zed’s like Finished.', cost: 'Meant for calls.',
      mock: () => one('Needs input', 'input-zed-joined.mp3', 'guest_joined_call.wav · 0.33 s') },
    { key: 'D', name: 'A knock', from: 'new',
      desc: 'Two quick taps on one bell note: “knock knock, your turn”.', good: 'Asks for you without alarm; one family with the new Finished and Waiting.', cost: 'New to you.',
      mock: () => one('Needs input', 'input-knock.mp3', 'two taps · 1.0 s') },
    { key: 'E', name: 'A question', from: 'new',
      desc: 'Two bell notes rising, the second held: a question.', good: 'Sounds like a question.', cost: 'Closest to Finished’s rising notes if you pick those.',
      mock: () => one('Needs input', 'input-question.mp3', 'two notes, held · 1.5 s') },
  ],
});

TOPICS.push({
  id: 'waiting', section: 'Sounds', title: 'Waiting', size: 'medium', rec: 'A',
  now: 't3code’s “snap-shot-click”, a camera shutter (0.24 s, peak −2 dB), with no fade in, so it lands as a jolt.',
  issues: ['Loud and sharp: it startles.'],
  options: [
    { key: 'A', name: 'Two bell notes down', from: 'new',
      desc: 'Two soft bell notes falling a fifth: “not done yet”. The mirror of Finished’s new notes up.', good: 'Gentle attack; related to Finished but clearly different.', cost: 'New to you.',
      mock: () => one('Waiting', 'waiting-falling.mp3', 'two notes down · 1.1 s') },
    { key: 'B', name: 'A soft wooden tap', from: 'new',
      desc: 'One low, muted tap, like a marimba’s lowest note.', good: 'Hard to be startled by.', cost: 'Easy to miss.',
      mock: () => one('Waiting', 'waiting-tap.mp3', 'one tap · 0.6 s') },
    { key: 'C', name: 'herdr’s done', from: 'herdr',
      desc: 'herdr’s sound for an agent going idle.', good: 'Soft.', cost: 'Can’t also be the Finished sound.',
      mock: () => one('Waiting', 'waiting-herdr-done.mp3', 'done.mp3 · 1.1 s') },
    { key: 'D', name: 'Zed’s unmute', from: 'Zed',
      desc: 'Zed’s soft two-tone blip for unmuting in a call.', good: 'Short; from the same app as Finished.', cost: 'Means “mic on” to Zed users.',
      mock: () => one('Waiting', 'waiting-zed-unmute.mp3', 'unmute.wav · 0.55 s') },
    { key: 'E', name: 'Today’s click, softened', from: 't3code',
      desc: 'The same click, much quieter, eased in and with its sharp top cut.', good: 'Keeps the sound you know.', cost: 'Still a click.',
      mock: () => one('Waiting', 'waiting-quiet-click.mp3', 'snap-shot-click, softened · 0.24 s') },
  ],
});
