// Model picker round 3 (part 2): composer layout, send/stop/steer buttons, dictation control,
// and attach / mode chips (modeled on t3code and rohit3a/t3-clawd).

Object.assign(ICONS, {
  paperclip: '<path d="m21.44 11.05-9.19 9.19a6 6 0 0 1-8.49-8.49l8.57-8.57A4 4 0 1 1 18 8.84l-8.59 8.57a2 2 0 0 1-2.83-2.83l8.49-8.48"/>',
  'arrow-up': '<path d="m5 12 7-7 7 7"/><path d="M12 19V5"/>',
  shield: '<path d="M20 13c0 5-3.5 7.5-7.66 8.95a1 1 0 0 1-.67-.01C7.5 20.5 4 18 4 13V6a1 1 0 0 1 1-1c2 0 4.5-1.2 6.24-2.72a1.17 1.17 0 0 1 1.52 0C14.51 3.81 17 5 19 5a1 1 0 0 1 1 1z"/>',
  'shield-off': '<path d="m2 2 20 20"/><path d="M5 5a1 1 0 0 0-1 1v7c0 5 3.5 7.5 7.67 8.94a1 1 0 0 0 .67.01c2.35-.82 4.48-1.97 5.9-3.71"/><path d="M9.309 3.652A12.252 12.252 0 0 0 11.24 2.28a1.17 1.17 0 0 1 1.52 0C14.51 3.81 17 5 19 5a1 1 0 0 1 1 1v7a9.784 9.784 0 0 1-.08 1.264"/>',
  waves: '<path d="M2 10v3"/><path d="M6 6v11"/><path d="M10 3v18"/><path d="M14 8v7"/><path d="M18 5v13"/><path d="M22 10v3"/>',
});

const mp3CircleBtn = (inner, { size = 30, bg = 'transparent', color = 'var(--mu)', border = 'transparent', radius = '50%' } = {}) =>
  `<span style="width:${size}px;height:${size}px;border-radius:${radius};background:${bg};color:${color};border:1px solid ${border};display:inline-grid;place-items:center;flex:none">${inner}</span>`;

const mp3ComposerCard = ({ text = '', placeholder = 'Ask anything, @ files, / commands…', left = '', right = '', stripLeft = '', stripRight = '', radius = 16, pad = '12px 14px 10px' } = {}) => `
  <div style="width:100%">
    <div style="border:1px solid var(--b);border-radius:${radius}px;background:#2c313a;padding:${pad};box-shadow:inset 0 1px 0 rgba(255,255,255,.04)">
      <div style="min-height:40px;font-size:14px;line-height:21px;${text ? 'color:var(--t)' : 'color:var(--ph)'}">${text || placeholder}</div>
      <div class="row g15" style="margin-top:8px;min-height:30px">
        <div class="row g15" style="min-width:0">${left}</div>
        <span class="grow"></span>
        <div class="row g15" style="flex:none">${right}</div>
      </div>
    </div>
    ${stripLeft || stripRight ? `<div class="row g2 xs" style="padding:6px 8px 0;color:var(--ph)"><div class="row g15">${stripLeft}</div><span class="grow"></span><div class="row g15">${stripRight}</div></div>` : ''}
  </div>`;

const mp3SendArrow = ({ fg = '#1b1f26', bg = '#dce0e5' } = {}) =>
  mp3CircleBtn(ic('arrow-up', 'sm'), { size: 30, bg, color: fg });

const mp3StopBtn = ({ radius = '50%' } = {}) =>
  mp3CircleBtn('<span style="width:9px;height:9px;border-radius:2px;background:currentColor"></span>', { size: 30, bg: 'rgba(208,114,119,.18)', color: 'var(--del)', border: 'rgba(208,114,119,.3)', radius });

const mp3WaveBars = (color = 'currentColor') =>
  `<span class="row" style="gap:2px;align-items:center;height:14px;color:${color}">${[5, 11, 8, 13, 6].map((h) => `<i style="width:2px;height:${h}px;border-radius:2px;background:currentColor;display:block"></i>`).join('')}</span>`;

// 6. Overall composer layout & item placement.
TOPICS.push({
  id: 'composer-layout',
  section: 'Composer',
  title: 'Composer footer & item placement',
  size: 'wide',
  rec: 'B',
  now: 'Inside the card: bare “+”, “Λ Gemini 4 Neon · High ⌄” and bare “YOLO ⌄” at the left; a smaller muted mic icon and a big blue paper-plane circle at the right. Machine and branch sit in a strip below.',
  issues: [
    'Controls vary in height and visual weight (tiny 22 px mic next to a 30 px send circle).',
    'Bare “+” and “YOLO ⌄” have no hover affordance or visual rhythm.',
  ],
  options: [
    {
      key: 'A',
      name: 't3-clawd minimal: attach on left; model, mic & send on right; machine & mode below',
      from: 'rohit3a/t3-clawd model-picker.gif',
      desc: 'Paperclip at the far left; right side groups the model/effort chip (“✻ Opus 5.5  High”), matched 30 px mic button, and circular up-arrow Send. Below the card: machine on the left, permission mode (“Full access / YOLO”) and branch on the right.',
      good: 'Super clean, airy composer; every action sits near the Send button on the right.',
      cost: 'Mode sits outside the card in the subtle strip below.',
      mock: () => csFrame(
        `<div class="col" style="height:100%;justify-content:center;gap:14px">${mp3ComposerCard({
          placeholder: 'Ask anything, @ files, / commands…',
          left: mp3CircleBtn(ic('paperclip', 'sm'), { size: 28 }),
          right: `${csChip(`${csLogo('claude', { size: 13 })}<span>Opus 5.5</span><span style="color:var(--ph)">High</span>`, 'height:28px;padding:0 9px;border-radius:7px')}${mp3CircleBtn(ic('mic', 'sm'), { size: 28 })}${mp3SendArrow({ bg: '#d97757', fg: '#1b1f26' })}`,
          stripLeft: `${ic('laptop', 'xs')}<span>This Mac</span>`,
          stripRight: `${ic('shield-off', 'xs')}<span>YOLO</span><span style="opacity:.4">·</span>${ic('branch', 'xs')}<span>main</span>`,
        })}</div>`,
        { w: 680, h: 175, pad: '10px 22px' },
      ),
    },
    {
      key: 'B',
      name: 't3code balanced: attach, model & mode (with icon) on left; mic & send on right',
      from: 't3code ComposerFooterControls',
      desc: 'Every control aligns on one 30 px baseline inside the card: paperclip (28 px hover circle), model chip (“✻ Opus 5.5 · High ⌄”), and mode chip with icon (“⊘ YOLO ⌄”) on the left; matched 30 px mic circle and crisp high-contrast ↑ Send circle on the right. Machine & branch stay quiet below.',
      good: 'Balanced left/right weight, consistent 30 px button sizing, zero visual crowding.',
      cost: 'Slightly fuller left side when narrow.',
      mock: () => csFrame(
        `<div class="col" style="height:100%;justify-content:center;gap:14px">${mp3ComposerCard({
          placeholder: 'Ask anything, @ files, / commands…',
          left: `${mp3CircleBtn(ic('paperclip', 'sm'), { size: 28 })}${csChip(`${csLogo('antigravity', { size: 13 })}<span>Gemini 4 Neon</span><span style="color:var(--ph)">· High</span>${ic('chev-down', 'xs mu')}`, 'height:28px;padding:0 8px;border-radius:7px;background:rgba(255,255,255,.04)')}${csChip(`${ic('shield-off', 'xs mu')}<span>YOLO</span>${ic('chev-down', 'xs mu')}`, 'height:28px;padding:0 8px;border-radius:7px;color:var(--mu)')}`,
          right: `${mp3CircleBtn(ic('mic', 'sm'), { size: 30, bg: 'rgba(255,255,255,.04)' })}${mp3SendArrow()}`,
          stripLeft: `${ic('laptop', 'xs')}<span>This Mac</span>`,
          stripRight: `${ic('branch', 'xs')}<span>main</span>`,
        })}</div>`,
        { w: 680, h: 175, pad: '10px 22px' },
      ),
    },
    {
      key: 'C',
      name: 'Pill-framed controls: bordered circle “+”, pill chips & matched right actions',
      from: 'Claude Desktop / Linear composer',
      desc: 'Gives every clickable item a subtle pill surface and faint border so targets are unmistakable: bordered “+” circle, soft pill for model + effort, soft pill for mode, bordered mic circle, and accent ↑ Send circle.',
      good: 'Every interactive target reads clearly at a glance; crisp tactile look.',
      cost: 'More borders/surfaces than B’s calmer ghost chips.',
      mock: () => csFrame(
        `<div class="col" style="height:100%;justify-content:center;gap:14px">${mp3ComposerCard({
          placeholder: 'Ask anything, @ files, / commands…',
          left: `${mp3CircleBtn(ic('plus', 'sm'), { size: 28, bg: 'rgba(255,255,255,.05)', border: 'var(--bv)' })}${csChip(`${csLogo('antigravity', { size: 13 })}<span>Gemini 4 Neon · High</span>${ic('chev-down', 'xs mu')}`, 'height:28px;padding:0 9px;border-radius:8px;background:rgba(255,255,255,.05);border:1px solid var(--bv)')}${csChip(`${ic('shield-off', 'xs mu')}<span>YOLO</span>${ic('chev-down', 'xs mu')}`, 'height:28px;padding:0 9px;border-radius:8px;background:rgba(255,255,255,.05);border:1px solid var(--bv);color:var(--mu)')}`,
          right: `${mp3CircleBtn(ic('mic', 'sm'), { size: 28, bg: 'rgba(255,255,255,.05)', border: 'var(--bv)' })}${mp3SendArrow({ bg: 'var(--ac)', fg: '#1b1f26' })}`,
          stripLeft: `${ic('laptop', 'xs')}<span>This Mac</span>`,
          stripRight: `${ic('branch', 'xs')}<span>main</span>`,
        })}</div>`,
        { w: 680, h: 175, pad: '10px 22px' },
      ),
    },
  ],
});

// 7. Send, Stop & Steer buttons.
TOPICS.push({
  id: 'send-button',
  section: 'Composer',
  title: 'Send, Stop and Steer buttons',
  size: 'medium',
  rec: 'A',
  now: 'A blue circular paper-plane button when ready to send, and a tinted red square Stop button while working.',
  options: [
    {
      key: 'A',
      name: 'High-contrast ↑ circle + Steer pill & soft-red ■ circle while working',
      from: 't3code ComposerPrimaryActions',
      desc: 'Ready to send: crisp light foreground circle with dark ↑ arrow (dimmed when empty). While working: soft-red circular ■ Stop button; when you type mid-turn, a “Steer ↵” pill appears beside Stop.',
      good: 'Calm neutral monochrome look that never clashes with colored agent logos; Steer vs Stop is crystal clear.',
      cost: 'Less colorful than an accent send button.',
      mock: () => csFrame(`
        <div class="col g3" style="height:100%;justify-content:center;padding:0 12px">
          <div class="row g2"><span class="xs" style="width:92px;color:var(--ph)">Idle / empty</span>${mp3CircleBtn(ic('mic', 'sm'), { size: 30 })}${mp3CircleBtn(ic('arrow-up', 'sm'), { size: 30, bg: 'rgba(255,255,255,.09)', color: 'var(--ph)' })}</div>
          <div class="row g2"><span class="xs" style="width:92px;color:var(--ph)">Ready to send</span>${mp3CircleBtn(ic('mic', 'sm'), { size: 30 })}${mp3SendArrow({ bg: '#dce0e5', fg: '#1b1f26' })}</div>
          <div class="row g2"><span class="xs" style="width:92px;color:var(--ph)">Working (empty)</span>${mp3CircleBtn(ic('mic', 'sm'), { size: 30 })}${mp3StopBtn({ radius: '50%' })}</div>
          <div class="row g2"><span class="xs" style="width:92px;color:var(--ph)">Working (typed)</span>${mp3CircleBtn(ic('mic', 'sm'), { size: 30 })}${mp3StopBtn({ radius: '50%' })}<span class="row g1 xs" style="height:30px;padding:0 11px;border-radius:15px;background:#dce0e5;color:#1b1f26;font-weight:500">Steer ↵</span></div>
        </div>
      `, { w: 410, h: 215, pad: '10px' }),
    },
    {
      key: 'B',
      name: 'Accent ↑ circle + rounded-square ■ Stop',
      from: 't3-clawd warm accent circle',
      desc: 'Same crisp ↑ up-arrow icon in the theme’s accent circle (or agent brand tint), with a rounded-square Stop button while working and an accent Steer pill when typing mid-turn.',
      good: 'Strong primary CTA color while replacing the dated paper-plane icon with ↑.',
      cost: 'Bright circle draws the eye more than A’s neutral circle.',
      mock: () => csFrame(`
        <div class="col g3" style="height:100%;justify-content:center;padding:0 12px">
          <div class="row g2"><span class="xs" style="width:92px;color:var(--ph)">Idle / empty</span>${mp3CircleBtn(ic('mic', 'sm'), { size: 30 })}${mp3CircleBtn(ic('arrow-up', 'sm'), { size: 30, bg: 'rgba(116,173,232,.18)', color: 'rgba(116,173,232,.55)' })}</div>
          <div class="row g2"><span class="xs" style="width:92px;color:var(--ph)">Ready to send</span>${mp3CircleBtn(ic('mic', 'sm'), { size: 30 })}${mp3SendArrow({ bg: 'var(--ac)', fg: '#1b1f26' })}</div>
          <div class="row g2"><span class="xs" style="width:92px;color:var(--ph)">Working (empty)</span>${mp3CircleBtn(ic('mic', 'sm'), { size: 30 })}${mp3StopBtn({ radius: '9px' })}</div>
          <div class="row g2"><span class="xs" style="width:92px;color:var(--ph)">Working (typed)</span>${mp3CircleBtn(ic('mic', 'sm'), { size: 30 })}${mp3StopBtn({ radius: '9px' })}<span class="row g1 xs" style="height:30px;padding:0 11px;border-radius:15px;background:var(--ac);color:#1b1f26;font-weight:500">Steer ↵</span></div>
        </div>
      `, { w: 410, h: 215, pad: '10px' }),
    },
    {
      key: 'C',
      name: 'Keep paper-plane circle, matched Stop & compact icon Steer',
      from: 'agentZ today, refined',
      desc: 'Keeps the paper-plane Send icon in the accent circle, with matched 30 px circular Stop and circular ↑ Steer button when typing mid-turn (no text pill).',
      good: 'Smallest horizontal footprint while working.',
      cost: 'Icon-only Steer doesn’t say whether Enter steers or queues.',
      mock: () => csFrame(`
        <div class="col g3" style="height:100%;justify-content:center;padding:0 12px">
          <div class="row g2"><span class="xs" style="width:92px;color:var(--ph)">Ready to send</span>${mp3CircleBtn(ic('mic', 'sm'), { size: 30 })}${mp3CircleBtn(ic('send', 'sm'), { size: 30, bg: 'var(--ac)', color: '#1b1f26' })}</div>
          <div class="row g2"><span class="xs" style="width:92px;color:var(--ph)">Working (empty)</span>${mp3CircleBtn(ic('mic', 'sm'), { size: 30 })}${mp3StopBtn({ radius: '50%' })}</div>
          <div class="row g2"><span class="xs" style="width:92px;color:var(--ph)">Working (typed)</span>${mp3CircleBtn(ic('mic', 'sm'), { size: 30 })}${mp3StopBtn({ radius: '50%' })}${mp3SendArrow({ bg: 'var(--ac)', fg: '#1b1f26' })}</div>
        </div>
      `, { w: 410, h: 175, pad: '10px' }),
    },
  ],
});

// 8. Dictation button & active listening state.
TOPICS.push({
  id: 'dictation-button',
  section: 'Composer',
  title: 'Dictation button (idle & listening)',
  size: 'medium',
  rec: 'A',
  now: 'A small 22 px muted microphone IconButton sitting beside the 30 px Send button.',
  options: [
    {
      key: 'A',
      name: 'Matched 30 px mic circle → compact red live-bars pill while listening',
      from: 't3code / macOS voice button',
      desc: 'At rest: a crisp 30 px circular ghost button with a centered mic icon matching Send’s exact height. While listening: expands smoothly into a soft-red pill with live audio level bars and a stop icon.',
      good: 'Balances cleanly beside Send; obvious active recording indicator without cluttering idle state.',
      cost: 'Slightly wider while recording.',
      mock: () => csFrame(`
        <div class="col g3" style="height:100%;justify-content:center;padding:0 12px">
          <div class="row g2"><span class="xs" style="width:72px;color:var(--ph)">Idle</span>${mp3CircleBtn(ic('mic', 'sm'), { size: 30, bg: 'rgba(255,255,255,.04)' })}${mp3SendArrow()}</div>
          <div class="row g2"><span class="xs" style="width:72px;color:var(--ph)">Hover</span>${mp3CircleBtn(ic('mic', 'sm'), { size: 30, bg: 'var(--hov)', color: 'var(--t)' })}${mp3SendArrow()}</div>
          <div class="row g2"><span class="xs" style="width:72px;color:var(--ph)">Listening</span><span class="row g15 xs" style="height:30px;padding:0 10px;border-radius:15px;background:rgba(208,114,119,.18);border:1px solid rgba(208,114,119,.35);color:var(--del)">${mp3WaveBars('var(--del)')}<span style="width:7px;height:7px;border-radius:1.5px;background:var(--del)"></span></span>${mp3SendArrow()}</div>
        </div>
      `, { w: 400, h: 175, pad: '10px' }),
    },
    {
      key: 'B',
      name: 'Audio-waveform icon circle → accent live-waveform pill while listening',
      from: 'ChatGPT / Claude voice icon',
      desc: 'Uses a crisp vertical audio-waveform icon (instead of a classic microphone) inside a 30 px circular button; turns into an accent-tinted live waveform pill with ✓ / × while dictating.',
      good: 'Modern voice aesthetic; clearly distinct from generic mic icons.',
      cost: 'Less immediately literal than a classic microphone icon.',
      mock: () => csFrame(`
        <div class="col g3" style="height:100%;justify-content:center;padding:0 12px">
          <div class="row g2"><span class="xs" style="width:72px;color:var(--ph)">Idle</span>${mp3CircleBtn(ic('waves', 'sm'), { size: 30, bg: 'rgba(255,255,255,.05)', border: 'var(--bv)', color: 'var(--t)' })}${mp3SendArrow()}</div>
          <div class="row g2"><span class="xs" style="width:72px;color:var(--ph)">Listening</span><span class="row g15 xs" style="height:30px;padding:0 10px;border-radius:15px;background:rgba(116,173,232,.16);border:1px solid var(--bf);color:var(--ac)">${mp3WaveBars('var(--ac)')}<span>0:04</span>${ic('x', 'xs')}</span>${mp3SendArrow()}</div>
        </div>
      `, { w: 400, h: 145, pad: '10px' }),
    },
    {
      key: 'C',
      name: 'Mic icon inside a soft bordered pill (“Dictate” on hover) → red dot timer',
      from: 'subtle pill control',
      desc: 'Rounded-rectangle ghost button matching the model/mode chips on the left, switching to a subtle red recording dot + elapsed timer while listening.',
      good: 'Matches chip geometry if you pick pill-framed composer controls.',
      cost: 'Slightly less crisp next to a round Send button.',
      mock: () => csFrame(`
        <div class="col g3" style="height:100%;justify-content:center;padding:0 12px">
          <div class="row g2"><span class="xs" style="width:72px;color:var(--ph)">Idle</span>${mp3CircleBtn(ic('mic', 'sm'), { size: 28, radius: '8px', bg: 'rgba(255,255,255,.05)', border: 'var(--bv)' })}${mp3SendArrow()}</div>
          <div class="row g2"><span class="xs" style="width:72px;color:var(--ph)">Listening</span><span class="row g15 xs" style="height:28px;padding:0 9px;border-radius:8px;background:rgba(208,114,119,.16);border:1px solid rgba(208,114,119,.35);color:var(--del)"><span style="width:7px;height:7px;border-radius:50%;background:var(--del)"></span><span>0:04</span></span>${mp3SendArrow()}</div>
        </div>
      `, { w: 400, h: 145, pad: '10px' }),
    },
  ],
});

// 9. Attach button (+ vs paperclip) and Mode chip.
TOPICS.push({
  id: 'composer-chips',
  section: 'Composer',
  title: 'Attach button and Mode chip',
  size: 'medium',
  rec: 'A',
  now: 'Bare “+” button for adding files/images/threads, and plain text “YOLO ⌄” for the agent’s permission mode.',
  options: [
    {
      key: 'A',
      name: 'Paperclip icon + Mode chip with status icon (tinted in Plan mode)',
      from: 't3code & t3-clawd',
      desc: 'Replace bare “+” with a crisp paperclip in a 28 px hover circle; give the Mode chip a small mode icon (“⊘ YOLO ⌄”, “🛡 Ask ⌄”, tinted blue/amber when in “Plan ⌄” so plan mode stands out immediately).',
      good: 'Paperclip clearly means attach; Plan vs YOLO is scannable at a glance without reading.',
      cost: 'Adds one small icon on the mode chip.',
      mock: () => csFrame(`
        <div class="col g3" style="height:100%;justify-content:center;padding:0 10px">
          <div class="row g15">${mp3CircleBtn(ic('paperclip', 'sm'), { size: 28, bg: 'rgba(255,255,255,.04)' })}${csChip(`${csLogo('antigravity', { size: 13 })}<span>Gemini 4 Neon</span><span style="color:var(--ph)">· High</span>${ic('chev-down', 'xs mu')}`, 'height:28px;padding:0 8px;border-radius:7px')}${csChip(`${ic('shield-off', 'xs mu')}<span>YOLO</span>${ic('chev-down', 'xs mu')}`, 'height:28px;padding:0 8px;border-radius:7px;color:var(--mu)')}</div>
          <div class="row g15">${mp3CircleBtn(ic('paperclip', 'sm'), { size: 28, bg: 'rgba(255,255,255,.04)' })}${csChip(`${csLogo('claude', { size: 13 })}<span>Opus 5.5</span><span style="color:var(--ph)">· High</span>${ic('chev-down', 'xs mu')}`, 'height:28px;padding:0 8px;border-radius:7px')}${csChip(`${ic('shield', 'xs')}<span>Plan</span>${ic('chev-down', 'xs')}`, 'height:28px;padding:0 8px;border-radius:7px;background:rgba(116,173,232,.14);color:var(--ac)')}</div>
        </div>
      `, { w: 430, h: 145, pad: '10px' }),
    },
    {
      key: 'B',
      name: 'Bordered “+” circle + clean Mode chip (no mode icon)',
      from: 'Claude Desktop / ChatGPT',
      desc: 'Keep “+” (since it also adds threads & artifacts, not just files) inside a neat 28 px circular button, and keep the Mode chip text-only with a subtle hover pill.',
      good: '“+” fits adding threads/artifacts/files; calmest text-only mode chip.',
      cost: 'Plan and YOLO look visually similar at a glance.',
      mock: () => csFrame(`
        <div class="col g3" style="height:100%;justify-content:center;padding:0 10px">
          <div class="row g15">${mp3CircleBtn(ic('plus', 'sm'), { size: 28, bg: 'rgba(255,255,255,.05)', border: 'var(--bv)' })}${csChip(`${csLogo('antigravity', { size: 13 })}<span>Gemini 4 Neon</span><span style="color:var(--ph)">· High</span>${ic('chev-down', 'xs mu')}`, 'height:28px;padding:0 8px;border-radius:7px')}${csChip(`<span>YOLO</span>${ic('chev-down', 'xs mu')}`, 'height:28px;padding:0 8px;border-radius:7px;color:var(--mu)')}</div>
          <div class="row g15">${mp3CircleBtn(ic('plus', 'sm'), { size: 28, bg: 'rgba(255,255,255,.05)', border: 'var(--bv)' })}${csChip(`${csLogo('claude', { size: 13 })}<span>Opus 5.5</span><span style="color:var(--ph)">· High</span>${ic('chev-down', 'xs mu')}`, 'height:28px;padding:0 8px;border-radius:7px')}${csChip(`<span>Plan</span>${ic('chev-down', 'xs')}`, 'height:28px;padding:0 8px;border-radius:7px;background:rgba(116,173,232,.14);color:var(--ac)')}</div>
        </div>
      `, { w: 430, h: 145, pad: '10px' }),
    },
    {
      key: 'C',
      name: 'Hide Mode chip while it matches your default (show only when changed)',
      from: 't3code accessDisplay="hidden"',
      desc: 'Paperclip + model chip stay clean; the Mode chip only appears on the composer when a thread’s mode differs from your default (e.g., Plan mode), and otherwise lives inside the unified model picker’s footer.',
      good: 'Ultra-minimal composer footer (only attach, model, mic, send on normal threads).',
      cost: 'Switching from YOLO to Plan takes opening the model picker (or Shift-Tab).',
      mock: () => csFrame(`
        <div class="col g3" style="height:100%;justify-content:center;padding:0 10px">
          <div class="row g15"><span class="xs" style="width:68px;color:var(--ph)">Default</span>${mp3CircleBtn(ic('paperclip', 'sm'), { size: 28, bg: 'rgba(255,255,255,.04)' })}${csChip(`${csLogo('antigravity', { size: 13 })}<span>Gemini 4 Neon</span><span style="color:var(--ph)">· High</span>${ic('chev-down', 'xs mu')}`, 'height:28px;padding:0 8px;border-radius:7px')}</div>
          <div class="row g15"><span class="xs" style="width:68px;color:var(--ph)">In Plan</span>${mp3CircleBtn(ic('paperclip', 'sm'), { size: 28, bg: 'rgba(255,255,255,.04)' })}${csChip(`${csLogo('claude', { size: 13 })}<span>Opus 5.5</span><span style="color:var(--ph)">· High</span>${ic('chev-down', 'xs mu')}`, 'height:28px;padding:0 8px;border-radius:7px')}${csChip(`${ic('shield', 'xs')}<span>Plan</span>${ic('chev-down', 'xs')}`, 'height:28px;padding:0 8px;border-radius:7px;background:rgba(116,173,232,.14);color:var(--ac)')}</div>
        </div>
      `, { w: 430, h: 145, pad: '10px' }),
    },
  ],
});
