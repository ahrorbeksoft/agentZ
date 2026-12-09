// The waiting sound (`Sound::Waiting`, `assets/sounds/agent_waiting.mp3`): what plays when a
// turn ends while the agent waits on background work.

const piece = (html, w = 760) => `<div class="m" style="width:${w}px">${html}</div>`;
const playBtn = (file, label) => `<span class="btn sm" style="cursor:pointer" onclick="event.stopPropagation();new Audio('audio/${file}').play()">${ic('play', 'xs')}${label}</span>`;
const soundCard = (rows) => piece(`<div class="col" style="padding:16px;gap:10px">${rows.map(([label, file, detail]) => `<div class="row g3"><span class="grow">${label}<div class="sm mu">${detail}</div></span>${playBtn(file, 'Play')}</div>`).join('')}</div>`, 420);

TOPICS.push({
  id: 'waiting-sound', section: 'Sounds', title: 'The waiting sound', size: 'medium', rec: 'A',
  now: 'Today: t3code’s “snap-shot-click”, a camera shutter (0.24 s, peak −2 dB), with no fade in, so it lands as a jolt.',
  issues: ['Loud and sharp: it startles.'],
  options: [
    { key: 'A', name: 'Two soft notes', from: 'new',
      desc: 'Two soft bell notes, the second lower, fading over a second: “not done yet”. Made for agentZ, so there’s no license to track.',
      good: 'Gentle attack; sounds related to the finish chime but clearly different.', cost: 'A new sound, not one you know from another app.',
      mock: () => soundCard([['Waiting', 'two-notes.mp3', 'two notes · 1.0 s'], ['Finished (unchanged)', 'finished.wav', 'Zed’s agent_done · 1.6 s']]) },
    { key: 'B', name: 'A soft wooden tap', from: 'new',
      desc: 'One low, muted tap, like a marimba’s lowest note, gone in half a second.',
      good: 'The quietest-feeling option; hard to be startled by.', cost: 'Easy to miss if you aren’t listening.',
      mock: () => soundCard([['Waiting', 'soft-tap.mp3', 'one tap · 0.6 s'], ['Finished (unchanged)', 'finished.wav', 'Zed’s agent_done · 1.6 s']]) },
    { key: 'C', name: 'herdr’s done', from: 'herdr',
      desc: 'herdr’s sound for an agent going idle, at the same level as the others.',
      good: 'Made for an agent stopping; soft.', cost: 'Apache-2.0, credited in the architecture doc.',
      mock: () => soundCard([['Waiting', 'herdr-done.mp3', 'done.mp3 · 1.1 s'], ['Finished (unchanged)', 'finished.wav', 'Zed’s agent_done · 1.6 s']]) },
    { key: 'D', name: 'Zed’s unmute', from: 'Zed',
      desc: 'Zed’s soft two-tone blip for unmuting in a call.',
      good: 'Short and friendly; from the same app as the finish sound, so they match.', cost: 'Meant for calls, so it may read as “mic on” to Zed users.',
      mock: () => soundCard([['Waiting', 'zed-unmute.mp3', 'unmute.wav · 0.55 s'], ['Finished (unchanged)', 'finished.wav', 'Zed’s agent_done · 1.6 s']]) },
    { key: 'E', name: 'Today’s click, softened', from: 't3code',
      desc: 'The same click, much quieter (peak −16 dB), eased in and with its sharp top cut.',
      good: 'Keeps the sound you know.', cost: 'Still a click; it may still feel abrupt.',
      mock: () => soundCard([['Waiting', 'quiet-click.mp3', 'snap-shot-click, softened · 0.24 s'], ['Finished (unchanged)', 'finished.wav', 'Zed’s agent_done · 1.6 s']]) },
  ],
});
