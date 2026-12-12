// Model Picker & Usage Popover (Round 4): self-contained Neutral Dark mock primitives.
// Loaded only after ../board/mock.js (no cross-round dependencies). All names start with mp4.

Object.assign(ICONS, {
  refresh: '<path d="M21 12a9 9 0 1 1-9-9c2.52 0 4.93 1 6.74 2.74L21 8"/><path d="M21 3v5h-5"/>',
  sliders: '<line x1="4" x2="4" y1="21" y2="14"/><line x1="4" x2="4" y1="10" y2="3"/><line x1="12" x2="12" y1="21" y2="12"/><line x1="12" x2="12" y1="8" y2="3"/><line x1="20" x2="20" y1="21" y2="16"/><line x1="20" x2="20" y1="12" y2="3"/><line x1="2" x2="6" y1="14" y2="14"/><line x1="10" x2="14" y1="8" y2="8"/><line x1="18" x2="22" y1="16" y2="16"/>',
  gauge: '<path d="m12 14 4-4"/><path d="M3.34 19a10 10 0 1 1 17.32 0"/>',
  send: '<path d="M12 19V5"/><path d="m5 12 7-7 7 7"/>',
  paperclip: '<path d="m21.44 11.05-9.19 9.19a6 6 0 0 1-8.49-8.49l8.57-8.57A4 4 0 1 1 18 8.84l-8.59 8.57a2 2 0 0 1-2.83-2.83l8.49-8.48"/>',
  'arrow-up-right': '<path d="M7 17 17 7"/><path d="M7 7h10v10"/>',
  flame: '<path d="M8.5 14.5A2.5 2.5 0 0 0 11 12c0-1.38-.5-2-1-3-1.072-2.143-.224-4.054 2-6 .5 2.5 2 4.9 4 6.5 2 1.6 3 3.5 3 5.5a7 7 0 1 1-14 0c0-1.153.433-2.294 1-3a2.5 2.5 0 0 0 2.5 2.5z"/>',
  brain: '<path d="M12 5a3 3 0 1 0-5.997.125 4 4 0 0 0-2.526 5.77 4 4 0 0 0 .556 6.588A4 4 0 1 0 12 18Z"/><path d="M12 5a3 3 0 1 1 5.997.125 4 4 0 0 1 2.526 5.77 4 4 0 0 1-.556 6.588A4 4 0 1 1 12 18Z"/>',
  sparkle: '<path d="m12 3 1.9 5.1L19 10l-5.1 1.9L12 17l-1.9-5.1L5 10l5.1-1.9Z"/>',
});

// Neutral Dark tokens from design/app-redesign/decisions.md & crates/app/src/theme_colors.rs.
const MP4 = {
  sidebar: '#131417',
  canvas: '#191b1f',
  rail: '#181a1f',
  recessed: '#1a1d22',
  card: '#21242a',
  cardAlt: '#232730',
  composer: '#272b33',
  hover: 'rgba(255,255,255,.055)',
  selected: 'rgba(255,255,255,.095)',
  track: 'rgba(255,255,255,.085)',
  line: 'rgba(255,255,255,.08)',
  lineSoft: 'rgba(255,255,255,.055)',
  lineStrong: 'rgba(255,255,255,.13)',
  text: '#f1f3f7',
  sub: '#b6bcc8',
  muted: '#868d9c',
  accent: '#4f86f7',
  accentSoft: 'rgba(79,134,247,.15)',
  accentBorder: 'rgba(79,134,247,.38)',
  ok: '#6bc484',
  warn: '#e5bc69',
  warnSoft: 'rgba(229,188,105,.14)',
  err: '#e66e77',
  errSoft: 'rgba(230,110,119,.14)',
  shadow: '0 18px 44px rgba(0,0,0,.48), 0 0 0 1px rgba(255,255,255,.09), inset 0 1px 0 rgba(255,255,255,.06)',
  shadowSoft: '0 14px 36px rgba(0,0,0,.40), 0 0 0 1px rgba(255,255,255,.07), inset 0 1px 0 rgba(255,255,255,.05)',
  font: 'font-family:-apple-system,BlinkMacSystemFont,"IBM Plex Sans","Helvetica Neue",sans-serif;font-variant-numeric:tabular-nums;-webkit-font-smoothing:antialiased',
};

// Agent icons (crisp brand marks, zero usage chrome).
const MP4_AGENTS = {
  claude: {
    name: 'Claude Agent',
    short: 'Claude',
    color: '#d97757',
    svg: '<svg viewBox="0 0 16 16" style="width:1em;height:1em;display:block" fill="none" stroke="currentColor" stroke-width="1.65" stroke-linecap="round"><line x1="8" y1="2" x2="8" y2="14"/><line x1="2" y1="8" x2="14" y2="8"/><line x1="3.75" y1="3.75" x2="12.25" y2="12.25"/><line x1="12.25" y1="3.75" x2="3.75" y2="12.25"/></svg>',
  },
  antigravity: {
    name: 'Google Antigravity',
    short: 'Antigravity',
    tiny: 'Agy',
    color: '#6b9be2',
    svg: '<svg viewBox="0 0 16 16" style="width:1em;height:1em;display:block" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="M3 13 L8 3 L13 13"/><path d="M5.2 9.5 Q8 7.8 10.8 9.5"/></svg>',
  },
  devin: {
    name: 'Devin',
    short: 'Devin',
    color: '#e4e7ee',
    svg: '<svg viewBox="0 0 16 16" style="width:1em;height:1em;display:block" fill="currentColor"><circle cx="4.6" cy="5.2" r="2.0"/><circle cx="11.0" cy="5.5" r="1.6"/><circle cx="6.5" cy="11.0" r="2.1"/><circle cx="11.8" cy="10.4" r="1.45"/></svg>',
  },
  codex: {
    name: 'Codex',
    short: 'Codex',
    color: '#e4e7ee',
    svg: '<svg viewBox="0 0 16 16" style="width:1em;height:1em;display:block" fill="none" stroke="currentColor" stroke-width="1.5"><circle cx="8" cy="8" r="5.5"/><circle cx="8" cy="8" r="2.1"/></svg>',
  },
};

const MP4_ACCOUNT_COLORS = {
  work: '#4f86f7',
  personal: '#4fb881',
  side: '#9b7cf6',
};

// Tabs: zero usage numbers, zero reset dates, zero used-up dimming.
const MP4_TABS = [
  { key: 'favorites', kind: 'favorites', label: 'Favorites', short: 'Favs', tiny: 'Favs' },
  { key: 'claude', agent: 'claude', label: 'Claude Agent', short: 'Claude', tiny: 'Claude' },
  { key: 'antigravity', agent: 'antigravity', label: 'Google Antigravity', short: 'Antigravity', tiny: 'Agy' },
  { key: 'devin:work', agent: 'devin', account: 'work', label: 'Devin · work', short: 'work', tiny: 'Work' },
  { key: 'devin:personal', agent: 'devin', account: 'personal', label: 'Devin · personal', short: 'personal', tiny: 'Home' },
  { key: 'devin:side', agent: 'devin', account: 'side', label: 'Devin · side', short: 'side', tiny: 'Side' },
];

// Clean model lists with zero usage percentages.
const MP4_MODELS = {
  claude: [
    { name: 'Opus 5.5', agent: 'claude', current: true, fav: true },
    { name: 'Sonnet 5.5', agent: 'claude', fav: true },
    { name: 'Fable 5.2', agent: 'claude' },
    { name: 'Haiku 5.5', agent: 'claude' },
  ],
  antigravity: [
    { group: 'Gemini Models', name: 'Gemini 3 Pro', agent: 'antigravity', fav: true },
    { group: 'Gemini Models', name: 'Gemini 3 Flash', agent: 'antigravity' },
    { group: 'Claude & GPT', name: 'Claude Opus 4.6', agent: 'antigravity', current: true, fav: true },
    { group: 'Claude & GPT', name: 'GPT-OSS 120B', agent: 'antigravity' },
  ],
  favorites: [
    { name: 'Opus 5.5', agent: 'claude', sub: 'Claude', jump: '⌘1', current: true, fav: true },
    { name: 'Gemini 3 Pro', agent: 'antigravity', sub: 'Antigravity', jump: '⌘2', fav: true },
    { name: 'Claude Opus 4.6', agent: 'antigravity', sub: 'Antigravity', jump: '⌘3', fav: true },
    { name: 'SWE-2.1', agent: 'devin', account: 'work', sub: 'work', jump: '⌘4', fav: true },
  ],
  'devin:work': [
    { name: 'SWE-2.1', agent: 'devin', account: 'work', current: true, fav: true },
    { name: 'Claude Opus 5.5', agent: 'devin', account: 'work' },
    { name: 'Claude Sonnet 5.5', agent: 'devin', account: 'work' },
    { name: 'SWE-2 Flash', agent: 'devin', account: 'work' },
  ],
};

// Exact real data from the user's Usage Popover screenshot (now-usage-popover.png).
const MP4_USAGE = {
  email: 'alexu3b@gmail.com',
  initial: 'A',
  avatarBg: '#7b9acc',
  plan: 'AI Pro',
  readAgo: 'Read 23m ago',
  pools: [
    {
      name: 'Gemini Models',
      windows: [
        {
          label: '5-hour',
          left: 100,
          leftText: '100% left',
          shortLeft: '100%',
          resets: 'resets in 4h 36m',
          shortReset: '4h 36m',
          pacePct: 92,
          tone: 'ok',
        },
        {
          label: 'Weekly',
          left: 18,
          leftText: '18% left',
          shortLeft: '18%',
          resets: 'resets in 21h 25m',
          shortReset: '21h 25m',
          paceNote: '~5% spare',
          pacePct: 13,
          tone: 'warn',
        },
      ],
    },
    {
      name: 'Claude & GPT',
      windows: [
        {
          label: 'Weekly',
          left: 0,
          leftText: 'Used up',
          shortLeft: 'Used up',
          resets: 'resets in 5d 22h',
          shortReset: '5d 22h',
          pacePct: 85,
          tone: 'err',
        },
      ],
    },
  ],
};

// Small SVG helpers.
const mp4Star = (filled = false, size = 14) =>
  `<svg viewBox="0 0 24 24" style="width:${size}px;height:${size}px;flex:none;display:block;${filled ? `fill:${MP4.warn};stroke:${MP4.warn}` : `fill:none;stroke:${MP4.muted}`}" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round"><polygon points="12 2 15.09 8.26 22 9.27 17 14.14 18.18 21.02 12 17.77 5.82 21.02 7 14.14 2 9.27 8.91 8.26 12 2"/></svg>`;

const mp4Check = (size = 14, color = MP4.accent) =>
  `<svg viewBox="0 0 24 24" style="width:${size}px;height:${size}px;flex:none;display:block;fill:none;stroke:${color};stroke-width:2.3;stroke-linecap="round" stroke-linejoin="round"><path d="M20 6 9 17l-5-5"/></svg>`;

const mp4Mark = (tabOrAgent, size = 16) => {
  if (typeof tabOrAgent === 'string') {
    const a = MP4_AGENTS[tabOrAgent];
    return `<span style="width:${size}px;height:${size}px;display:inline-grid;place-items:center;color:${a.color};font-size:${size}px;flex:none">${a.svg}</span>`;
  }
  if (tabOrAgent.kind === 'favorites') {
    return mp4Star(true, size - 1);
  }
  if (tabOrAgent.account) {
    const bg = MP4_ACCOUNT_COLORS[tabOrAgent.account] || MP4.accent;
    const a = MP4_AGENTS[tabOrAgent.agent];
    const sq = Math.max(size + 2, 17);
    return `<span style="width:${sq}px;height:${sq}px;border-radius:5px;background:${bg};color:#ffffff;display:inline-grid;place-items:center;font-size:${Math.round(sq * 0.66)}px;flex:none">${a.svg}</span>`;
  }
  const a = MP4_AGENTS[tabOrAgent.agent];
  return `<span style="width:${size}px;height:${size}px;display:inline-grid;place-items:center;color:${a.color};font-size:${size}px;flex:none">${a.svg}</span>`;
};

const mp4Kbd = (text) =>
  `<span style="display:inline-flex;align-items:center;height:18px;padding:0 5px;border-radius:5px;background:rgba(255,255,255,.05);border:1px solid ${MP4.line};color:${MP4.muted};font-size:11px;font-weight:500;flex:none">${text}</span>`;

const mp4Avatar = (size = 22) =>
  `<span style="width:${size}px;height:${size}px;border-radius:50%;background:${MP4_USAGE.avatarBg};color:#14171d;display:inline-grid;place-items:center;font-size:${Math.round(size * 0.5)}px;font-weight:700;flex:none">${MP4_USAGE.initial}</span>`;

// Neutral Dark stage frame: presents popovers cleanly on the #191b1f thread canvas.
const mp4Stage = (inner, { w = 480, h = 420, pad = 20, bg = MP4.canvas, align = 'center', justify = 'center', gap = 16, dir = 'row' } = {}) =>
  `<div class="m" style="width:${w}px;height:${h}px;background:${bg};${MP4.font};color:${MP4.text};padding:${pad}px;display:flex;flex-direction:${dir};align-items:${align};justify-content:${justify};gap:${gap}px">${inner}</div>`;

// Side-by-side container showing two tabs at the exact same fixed pixel height.
const mp4SideBySide = (leftHtml, leftLabel, rightHtml, rightLabel, { w = 860, h = 416, noteText = '' } = {}) => {
  const badge = noteText
    ? `<div style="display:flex;align-items:center;gap:6px;font-size:11.5px;color:${MP4.muted}"><span style="width:6px;height:6px;border-radius:50%;background:${MP4.ok};display:inline-block"></span><span>${noteText}</span></div>`
    : '';
  const col = (html, lbl) =>
    `<div style="display:flex;flex-direction:column;align-items:center;gap:8px"><div style="font-size:11.5px;font-weight:500;color:${MP4.muted};letter-spacing:.01em">${lbl}</div>${html}</div>`;
  return mp4Stage(
    `<div style="display:flex;flex-direction:column;align-items:center;gap:12px;width:100%">
      <div style="display:flex;align-items:flex-end;justify-content:center;gap:22px;width:100%">${col(leftHtml, leftLabel)}${col(rightHtml, rightLabel)}</div>
      ${badge}
    </div>`,
    { w, h, pad: 18 },
  );
};

// Reusable composer bar shown underneath popovers when context helps (Effort & Footer topics).
const mp4Composer = ({
  modelIcon = 'claude',
  modelLabel = 'Opus 5.5',
  effortChip = '',
  extraChips = '',
  w = 430,
  usagePct = '63%',
} = {}) =>
  `<div style="width:${w}px;background:${MP4.composer};border:1px solid ${MP4.line};box-shadow:inset 0 1px 0 rgba(255,255,255,.04);border-radius:15px;padding:10px 12px 9px;display:flex;flex-direction:column;gap:8px;flex:none">
    <div style="font-size:13.5px;color:${MP4.muted};padding:0 2px">Ask anything or type / for commands…</div>
    <div style="display:flex;align-items:center;gap:6px">
      <span style="display:inline-flex;align-items:center;gap:6px;height:28px;padding:0 9px;border-radius:8px;background:${MP4.selected};border:1px solid ${MP4.lineStrong};font-size:12.5px;font-weight:500;color:${MP4.text};flex:none">${mp4Mark(modelIcon, 13)}<span>${modelLabel}</span>${ic('chev-down', 'xs mu')}</span>
      ${effortChip}
      ${extraChips}
      <span style="flex:1"></span>
      <span style="display:inline-flex;align-items:center;gap:5px;height:26px;padding:0 8px;border-radius:7px;font-size:12px;color:${MP4.muted}">${ic('gauge', 'xs')}<span>${usagePct}</span></span>
      <span style="width:28px;height:28px;border-radius:50%;background:${MP4.accent};color:#ffffff;display:inline-grid;place-items:center;flex:none">${ic('send', 'xs')}</span>
    </div>
  </div>`;

// Clean model row (zero usage percentages!).
const mp4ModelRow = (item, {
  selected = false,
  rowH = 34,
  fontSize = 13.5,
  radius = 8,
  showAgent = false,
  showStar = false,
  inlineEffort = '',
} = {}) => {
  const lead = showAgent ? mp4Mark(item, 15) : '';
  const sub = item.sub ? `<span style="font-size:12px;color:${MP4.muted};margin-left:auto">${item.sub}</span>` : '';
  const star = item.fav || showStar ? mp4Star(!!item.fav, 13) : '';
  const jump = item.jump ? mp4Kbd(item.jump) : '';
  const mainLine = `<div style="display:flex;align-items:center;gap:8px;min-height:${rowH}px;padding:0 10px;width:100%">
    ${lead}
    <span style="font-size:${fontSize}px;font-weight:${item.current ? 500 : 400};color:${MP4.text};overflow:hidden;white-space:nowrap;text-overflow:ellipsis">${item.name}</span>
    ${item.current ? mp4Check(13.5) : ''}
    ${sub}
    ${!sub ? '<span style="flex:1"></span>' : ''}
    ${jump}
    ${star}
  </div>`;
  if (inlineEffort) {
    return `<div style="border-radius:${radius}px;background:${selected ? MP4.selected : 'rgba(255,255,255,.045)'};padding-bottom:7px;display:flex;flex-direction:column">${mainLine}${inlineEffort}</div>`;
  }
  return `<div style="border-radius:${radius}px;background:${selected ? MP4.selected : 'transparent'};display:flex;align-items:center">${mainLine}</div>`;
};

// Group heading inside a model list — clean text only, ZERO usage summaries.
const mp4GroupHead = (label, { topPad = 6 } = {}) =>
  `<div style="padding:${topPad}px 10px 4px;font-size:11.5px;font-weight:600;color:${MP4.muted};letter-spacing:.01em">${label}</div>`;

// Quiet fixed-height bottom footer bar for the Model Picker.
const mp4PickerFooter = ({
  variant = 'quiet', // 'quiet' | 'switches' | 'manage-only' | 'effort-pill' | 'text-toggles' | 'none'
  isFav = false,
  hasSwitches = true,
  fastOn = false,
  ultraOn = false,
  effort = 'High',
  hasEffort = true,
  h = 40,
} = {}) => {
  if (variant === 'none') return '';
  const manage = `<span style="display:inline-flex;align-items:center;gap:5px;height:26px;padding:0 8px;border-radius:7px;font-size:12px;color:${MP4.muted};flex:none">${ic('settings', 'xs')}<span>Manage…</span></span>`;
  let left = '';
  if (variant === 'quiet') {
    if (hasSwitches) {
      const pill = (lbl, on) =>
        `<span style="display:inline-flex;align-items:center;gap:5px;height:26px;padding:0 9px;border-radius:7px;font-size:12px;font-weight:500;${on ? `background:${MP4.accentSoft};color:${MP4.accent};border:1px solid ${MP4.accentBorder}` : `background:rgba(255,255,255,.04);color:${MP4.sub};border:1px solid ${MP4.line}`}">${lbl}</span>`;
      left = `<div style="display:flex;align-items:center;gap:6px">${pill('Fast', fastOn)}${pill('Ultracode', ultraOn)}</div>`;
    } else if (isFav) {
      left = `<span style="font-size:11.5px;color:${MP4.muted}">⌘1–⌘9 to quick-pick</span>`;
    } else {
      left = '<span></span>';
    }
  } else if (variant === 'switches') {
    const sw = (lbl, on) =>
      `<span style="display:inline-flex;align-items:center;gap:6px;font-size:12px;color:${on ? MP4.text : MP4.sub}"><span style="width:24px;height:14px;border-radius:99px;background:${on ? MP4.accent : 'rgba(255,255,255,.14)'};padding:2px;display:inline-flex;align-items:center;justify-content:${on ? 'flex-end' : 'flex-start'}"><i style="width:10px;height:10px;border-radius:50%;background:#ffffff;display:block"></i></span><span>${lbl}</span></span>`;
    left = hasSwitches
      ? `<div style="display:flex;align-items:center;gap:12px">${sw('Fast', fastOn)}${sw('Ultracode', ultraOn)}</div>`
      : `<span style="font-size:11.5px;color:${MP4.muted}">No extra toggles</span>`;
    return `<div style="height:${h}px;flex:none;border-top:1px solid ${MP4.line};padding:0 12px;display:flex;align-items:center;justify-content:space-between">${left}<span style="width:26px;height:26px;border-radius:7px;display:inline-grid;place-items:center;color:${MP4.muted}">${ic('settings', 'xs')}</span></div>`;
  } else if (variant === 'manage-only') {
    return `<div style="height:${h}px;flex:none;border-top:1px solid ${MP4.line};padding:0 12px;display:flex;align-items:center;justify-content:space-between"><span style="font-size:12px;color:${MP4.muted}">Settings live in composer</span>${manage}</div>`;
  } else if (variant === 'effort-pill') {
    const effortBtn = hasEffort
      ? `<span style="display:inline-flex;align-items:center;gap:5px;height:26px;padding:0 9px;border-radius:7px;background:${MP4.selected};border:1px solid ${MP4.lineStrong};font-size:12px;color:${MP4.text}"><span style="color:${MP4.muted}">Effort</span><b style="font-weight:500">${effort}</b>${ic('chev-down', 'xs mu')}</span>`
      : `<span style="display:inline-flex;align-items:center;height:26px;padding:0 8px;border-radius:7px;font-size:11.5px;color:${MP4.muted}">Effort · Default</span>`;
    const fastBtn = hasSwitches
      ? `<span style="display:inline-flex;align-items:center;height:26px;padding:0 8px;border-radius:7px;font-size:12px;background:rgba(255,255,255,.04);border:1px solid ${MP4.line};color:${MP4.sub}">Fast</span>`
      : '';
    left = `<div style="display:flex;align-items:center;gap:6px">${effortBtn}${fastBtn}</div>`;
  } else if (variant === 'text-toggles') {
    const item = (lbl, on) =>
      `<span style="font-size:12px;color:${on ? MP4.accent : MP4.muted};font-weight:${on ? 500 : 400}">${lbl} · ${on ? 'On' : 'Off'}</span>`;
    return `<div style="height:${h}px;flex:none;border-top:1px solid ${MP4.line};padding:0 12px;display:flex;align-items:center;gap:14px">${hasSwitches ? `${item('Fast', fastOn)}<span style="color:rgba(255,255,255,.15)">|</span>${item('Ultracode', ultraOn)}` : `<span style="font-size:11.5px;color:${MP4.muted}">Star models to pin them here</span>`}</div>`;
  }
  return `<div style="height:${h}px;flex:none;border-top:1px solid ${MP4.line};padding:0 10px 0 12px;display:flex;align-items:center;justify-content:space-between;gap:8px">${left}${manage}</div>`;
};

// Unified fixed-size Model Picker builder used across Topics 1–4.
const mp4PickerCard = ({
  w = 388,
  h = 336,
  tab = 'claude',
  layout = 'rail44', // 'rail44' | 'sidebar' | 'top-pills' | 'palette' | 'rail56'
  surface = 'elevated', // 'elevated' | 'recessed-pill' | 'borderless' | 'compact'
  footerVariant = 'quiet',
  hasSwitches = true,
  fastOn = false,
  ultraOn = false,
  effortMode = 'none', // 'none' | 'footer-pill' | 'right-col' | 'inline-row' | 'reserved-strip'
  effortLevel = 'High',
  hasEffort = true,
  railBottomGear = false,
  showFooter = true,
} = {}) => {
  const models = MP4_MODELS[tab] || MP4_MODELS.claude;
  const activeTabObj = MP4_TABS.find((t) => t.key === tab) || MP4_TABS[1];
  const isFav = tab === 'favorites';

  const cardBg = surface === 'borderless' ? MP4.cardAlt : surface === 'compact' ? '#1e2127' : MP4.card;
  const railBg = surface === 'borderless' ? 'transparent' : surface === 'recessed-pill' ? MP4.sidebar : MP4.rail;
  const cardRadius = surface === 'compact' ? 12 : surface === 'elevated' ? 14 : 16;
  const cardShadow = surface === 'borderless'
    ? '0 20px 50px rgba(0,0,0,.52), 0 0 0 1px rgba(255,255,255,.06)'
    : surface === 'compact'
      ? '0 14px 36px rgba(0,0,0,.46), 0 0 0 1px rgba(255,255,255,.11)'
      : MP4.shadow;
  const rowH = surface === 'compact' ? 30 : surface === 'borderless' ? 36 : 34;
  const fontSize = surface === 'compact' ? 13 : surface === 'borderless' ? 14 : 13.5;
  const rowRadius = surface === 'compact' ? 6 : 8;

  // Build rows.
  let rowsHtml = '';
  let lastGroup = null;
  models.forEach((m, idx) => {
    if (m.group && m.group !== lastGroup) {
      lastGroup = m.group;
      rowsHtml += mp4GroupHead(m.group, { topPad: idx === 0 ? 4 : 10 });
    }
    let inlineEffort = '';
    if (effortMode === 'inline-row' && m.current && hasEffort) {
      const lvls = ['Low', 'Med', 'High', 'Xhigh', 'Max'];
      inlineEffort = `<div style="display:flex;align-items:center;gap:3px;padding:0 10px 0 10px"><span style="font-size:11px;color:${MP4.muted};margin-right:4px">Effort</span>${lvls.map((lv) => {
        const on = lv === (effortLevel === 'Medium' ? 'Med' : effortLevel);
        return `<span style="padding:2px 7px;border-radius:6px;font-size:11.5px;font-weight:${on ? 500 : 400};${on ? `background:${MP4.accentSoft};color:${MP4.accent}` : `color:${MP4.muted}`}">${lv}</span>`;
      }).join('')}</div>`;
    }
    rowsHtml += mp4ModelRow(m, {
      selected: tab === 'antigravity' ? !!m.current : idx === 0,
      rowH,
      fontSize,
      radius: rowRadius,
      showAgent: isFav || layout === 'palette',
      showStar: idx === 1 && !m.fav,
      inlineEffort,
    });
  });

  // Search header.
  const searchBar = surface === 'recessed-pill'
    ? `<div style="padding:10px 10px 6px;flex:none"><div style="height:34px;border-radius:9px;background:#15171c;border:1px solid ${MP4.line};padding:0 10px;display:flex;align-items:center;gap:8px;color:${MP4.muted};font-size:13px">${ic('search', 'xs')}<span>Search models…</span></div></div>`
    : `<div style="height:40px;flex:none;padding:0 12px;border-bottom:1px solid ${surface === 'borderless' ? MP4.lineSoft : MP4.line};display:flex;align-items:center;gap:8px;color:${MP4.muted};font-size:13px">${ic('search', 'xs')}<span>Search models…</span><span style="flex:1"></span><span style="font-size:11.5px;color:${MP4.muted}">${layout === 'rail44' || layout === 'rail52' ? activeTabObj.label : ''}</span></div>`;

  // Optional Effort reserved strip at bottom of list.
  let effortStrip = '';
  if (effortMode === 'reserved-strip') {
    const lvls = ['Low', 'Med', 'High', 'Xhigh', 'Max'];
    effortStrip = hasEffort
      ? `<div style="height:44px;flex:none;border-top:1px solid ${MP4.line};padding:0 12px;display:flex;align-items:center;gap:10px">
          <span style="font-size:12px;color:${MP4.muted};flex:none">Effort</span>
          <div style="flex:1;display:flex;gap:2px;padding:3px;border-radius:9px;background:${MP4.rail}">
            ${lvls.map((lv) => {
              const on = lv === (effortLevel === 'Medium' ? 'Med' : effortLevel);
              return `<span style="flex:1;text-align:center;height:24px;line-height:24px;border-radius:7px;font-size:12px;font-weight:${on ? 500 : 400};${on ? `background:${MP4.composer};color:${MP4.text};box-shadow:0 1px 3px rgba(0,0,0,.35)` : `color:${MP4.muted}`}">${lv}</span>`;
            }).join('')}
          </div>
        </div>`
      : `<div style="height:44px;flex:none;border-top:1px solid ${MP4.line};padding:0 12px;display:flex;align-items:center;justify-content:space-between">
          <span style="font-size:12px;color:${MP4.muted}">Effort</span>
          <span style="font-size:12px;color:${MP4.muted};opacity:.7">Not configurable on this tab</span>
        </div>`;
  }

  const footer = showFooter
    ? mp4PickerFooter({
      variant: effortMode === 'footer-pill' ? 'effort-pill' : footerVariant,
      isFav,
      hasSwitches: !isFav && hasSwitches,
      fastOn,
      ultraOn,
      effort: effortLevel,
      hasEffort: !isFav && hasEffort,
      h: surface === 'compact' ? 36 : 40,
    })
    : '';

  // Optional docked right Effort column.
  let rightEffortCol = '';
  if (effortMode === 'right-col') {
    const lvls = ['Low', 'Medium', 'High', 'Xhigh', 'Max'];
    rightEffortCol = `<div style="width:112px;flex:none;background:${MP4.rail};border-left:1px solid ${MP4.line};padding:10px 8px;display:flex;flex-direction:column;gap:2px">
      <div style="font-size:11.5px;font-weight:600;color:${MP4.muted};padding:2px 8px 6px">Effort</div>
      ${hasEffort ? lvls.map((lv) => {
        const on = lv === effortLevel;
        return `<div style="height:30px;padding:0 8px;border-radius:7px;display:flex;align-items:center;justify-content:space-between;font-size:12.5px;${on ? `background:${MP4.selected};color:${MP4.text};font-weight:500` : `color:${MP4.sub}`}"><span>${lv}</span>${on ? mp4Check(12) : ''}</div>`;
      }).join('') : `<div style="padding:8px;font-size:12px;color:${MP4.muted};line-height:1.45">Default effort for favorites</div>`}
    </div>`;
  }

  const listPane = `<div style="flex:1;min-width:0;min-height:0;padding:6px 8px;display:flex;flex-direction:column;gap:2px;overflow:hidden">${rowsHtml}</div>`;

  // Layout assembly.
  let body = '';
  if (layout === 'rail44') {
    const railItems = MP4_TABS.map((t, idx) => {
      const on = t.key === tab;
      const sep = idx === 1 ? `<div style="width:20px;height:1px;background:${MP4.line};margin:3px 0"></div>` : '';
      return `${sep}<div style="position:relative;width:32px;height:32px;border-radius:8px;display:grid;place-items:center;${on ? `background:${MP4.selected}` : ''}">${mp4Mark(t, 16)}${on ? `<span style="position:absolute;left:-6px;top:7px;bottom:7px;width:2.5px;border-radius:99px;background:${MP4.accent}"></span>` : ''}</div>`;
    }).join('');
    const rail = `<div style="width:44px;flex:none;background:${railBg};border-right:1px solid ${surface === 'borderless' ? MP4.lineSoft : MP4.line};padding:8px 6px;display:flex;flex-direction:column;align-items:center;gap:4px">${railItems}${railBottomGear ? `<div style="flex:1"></div><div style="width:30px;height:30px;border-radius:8px;display:grid;place-items:center;color:${MP4.muted}">${ic('settings', 'xs')}</div>` : ''}</div>`;
    body = `<div style="display:flex;flex:1;min-height:0">${rail}<div style="flex:1;min-width:0;display:flex;flex-direction:column">${searchBar}<div style="flex:1;min-height:0;display:flex">${listPane}${rightEffortCol}</div>${effortStrip}${footer}</div></div>`;
  } else if (layout === 'rail52') {
    const railItems = MP4_TABS.map((t, idx) => {
      const on = t.key === tab;
      const sep = idx === 1 ? `<div style="width:26px;height:1px;background:${MP4.line};margin:2px 0"></div>` : '';
      return `${sep}<div style="position:relative;width:42px;padding:4px 2px;border-radius:8px;display:flex;flex-direction:column;align-items:center;gap:2px;${on ? `background:${MP4.selected}` : ''}">${mp4Mark(t, 14)}<span style="font-size:10px;line-height:1.1;color:${on ? MP4.text : MP4.muted};max-width:40px;overflow:hidden;text-overflow:ellipsis;white-space:nowrap">${t.tiny}</span>${on ? `<span style="position:absolute;left:-5px;top:7px;bottom:7px;width:2.5px;border-radius:99px;background:${MP4.accent}"></span>` : ''}</div>`;
    }).join('');
    const rail = `<div style="width:52px;flex:none;background:${railBg};border-right:1px solid ${MP4.line};padding:7px 5px;display:flex;flex-direction:column;align-items:center;gap:3px">${railItems}</div>`;
    body = `<div style="display:flex;flex:1;min-height:0">${rail}<div style="flex:1;min-width:0;display:flex;flex-direction:column">${searchBar}${listPane}${effortStrip}${footer}</div></div>`;
  } else if (layout === 'sidebar') {
    const sbRows = MP4_TABS.map((t, idx) => {
      const on = t.key === tab;
      const sep = idx === 1 ? `<div style="height:1px;background:${MP4.line};margin:4px 6px"></div>` : '';
      return `${sep}<div style="height:30px;padding:0 9px;border-radius:7px;display:flex;align-items:center;gap:8px;font-size:12.5px;${on ? `background:${MP4.selected};color:${MP4.text};font-weight:500` : `color:${MP4.sub}`}">${mp4Mark(t, 14)}<span style="overflow:hidden;white-space:nowrap;text-overflow:ellipsis">${t.label}</span></div>`;
    }).join('');
    const sb = `<div style="width:154px;flex:none;background:${railBg};border-right:1px solid ${MP4.line};padding:8px 6px;display:flex;flex-direction:column;gap:2px">${sbRows}</div>`;
    body = `<div style="display:flex;flex:1;min-height:0">${sb}<div style="flex:1;min-width:0;display:flex;flex-direction:column">${searchBar}${listPane}${effortStrip}${footer}</div></div>`;
  } else if (layout === 'top-pills') {
    const pills = MP4_TABS.map((t, idx) => {
      const on = t.key === tab;
      const sep = idx === 1 ? `<span style="width:1px;height:16px;background:${MP4.line};margin:0 2px"></span>` : '';
      return `${sep}<span style="width:30px;height:30px;border-radius:8px;display:inline-grid;place-items:center;flex:none;${on ? `background:${MP4.selected};box-shadow:inset 0 0 0 1px ${MP4.lineStrong}` : ''}">${mp4Mark(t, 15)}</span>`;
    }).join('');
    const topStrip = `<div style="height:44px;flex:none;padding:0 10px;background:${railBg};border-bottom:1px solid ${MP4.line};display:flex;align-items:center;gap:4px">${pills}<span style="flex:1"></span><span style="font-size:12px;font-weight:500;color:${MP4.sub};overflow:hidden;white-space:nowrap;text-overflow:ellipsis;max-width:110px">${activeTabObj.short}</span></div>`;
    body = `<div style="display:flex;flex-direction:column;flex:1;min-height:0">${topStrip}${searchBar}${listPane}${effortStrip}${footer}</div>`;
  } else if (layout === 'palette') {
    const chips = [
      { key: 'favorites', label: '★ Favorites' },
      { key: 'claude', label: 'Claude' },
      { key: 'antigravity', label: 'Antigravity' },
      { key: 'devin:work', label: 'Devin' },
    ];
    const chipBar = `<div style="height:38px;flex:none;padding:0 10px;border-bottom:1px solid ${MP4.line};display:flex;align-items:center;gap:5px;background:${railBg}">${chips.map((c) => {
      const on = c.key === tab;
      return `<span style="height:24px;padding:0 9px;border-radius:99px;display:inline-flex;align-items:center;font-size:12px;font-weight:500;flex:none;${on ? `background:${MP4.accentSoft};color:${MP4.accent};border:1px solid ${MP4.accentBorder}` : `background:rgba(255,255,255,.04);color:${MP4.sub};border:1px solid ${MP4.line}`}">${c.label}</span>`;
    }).join('')}</div>`;
    body = `<div style="display:flex;flex-direction:column;flex:1;min-height:0">${searchBar}${chipBar}${listPane}${effortStrip}${footer}</div>`;
  }

  return `<div style="width:${w}px;height:${h}px;background:${cardBg};border-radius:${cardRadius}px;box-shadow:${cardShadow};display:flex;flex-direction:column;overflow:hidden;flex:none">${body}</div>`;
};

// Usage progress bar (Neutral Dark 3-tier fill: accent / amber / red, with crisp even-pace tick).
const mp4UsageBar = (win, { h = 7 } = {}) => {
  const fill = win.tone === 'err' ? MP4.err : win.tone === 'warn' ? MP4.warn : MP4.accent;
  const barFill = win.left > 0
    ? `<span style="position:absolute;left:0;top:0;bottom:0;width:${win.left}%;border-radius:99px;background:${fill}"></span>`
    : '';
  const tick = win.pacePct !== undefined
    ? `<span style="position:absolute;left:${win.pacePct}%;top:-2px;bottom:-2px;width:1.5px;border-radius:1px;background:rgba(241,243,247,.62)"></span>`
    : '';
  return `<div style="position:relative;width:100%;height:${h}px;border-radius:99px;background:${MP4.track}">${barFill}${tick}</div>`;
};

// Standard Usage Popover card builder (Topics 5 & 6).
const mp4UsageCard = ({
  w = 368,
  layout = 'grouped-2line', // 'grouped-2line' | 'pool-tabs' | 'subcards' | 'compact-1row' | 'panel-mirror'
  chrome = 'separated', // 'separated' | 'compact-no-footer' | 'pace-pills' | 'open-sheet-footer'
  activePool = 0,
} = {}) => {
  const valueColor = (win) => (win.tone === 'err' ? MP4.err : MP4.text);

  // Header variants.
  let headerHtml = '';
  if (chrome === 'compact-no-footer') {
    headerHtml = `<div style="padding:13px 16px 11px;border-bottom:1px solid ${MP4.line};display:flex;align-items:center;gap:10px">
      ${mp4Avatar(24)}
      <div style="min-width:0;flex:1;display:flex;flex-direction:column;gap:1px">
        <div style="font-size:13.5px;font-weight:600;color:${MP4.text};overflow:hidden;white-space:nowrap;text-overflow:ellipsis">${MP4_USAGE.email}</div>
        <div style="font-size:11.5px;color:${MP4.muted}">${MP4_USAGE.plan} · ${MP4_USAGE.readAgo}</div>
      </div>
      <span style="width:28px;height:28px;border-radius:8px;background:rgba(255,255,255,.045);border:1px solid ${MP4.line};display:inline-grid;place-items:center;color:${MP4.sub};flex:none">${ic('refresh', 'xs')}</span>
    </div>`;
  } else if (chrome === 'open-sheet-footer') {
    headerHtml = `<div style="padding:13px 16px 11px;border-bottom:1px solid ${MP4.line};display:flex;align-items:center;gap:9px">
      ${mp4Avatar(22)}
      <div style="min-width:0;flex:1;display:flex;flex-direction:column;gap:1px">
        <div style="display:flex;align-items:center;gap:6px"><span style="font-size:13.5px;font-weight:600;color:${MP4.text};overflow:hidden;white-space:nowrap;text-overflow:ellipsis">${MP4_USAGE.email}</span><span style="font-size:11px;font-weight:500;color:${MP4.muted};padding:1px 6px;border-radius:99px;background:rgba(255,255,255,.05)">${MP4_USAGE.plan}</span></div>
        <div style="font-size:11.5px;color:${MP4.muted}">${MP4_USAGE.readAgo}</div>
      </div>
      <span style="width:26px;height:26px;border-radius:7px;display:inline-grid;place-items:center;color:${MP4.muted};flex:none">${ic('refresh', 'xs')}</span>
    </div>`;
  } else {
    headerHtml = `<div style="padding:13px 16px 11px;border-bottom:1px solid ${MP4.line};display:flex;align-items:center;gap:9px">
      ${mp4Avatar(22)}
      <span style="font-size:13.5px;font-weight:600;color:${MP4.text};overflow:hidden;white-space:nowrap;text-overflow:ellipsis">${MP4_USAGE.email}</span>
      <span style="font-size:11px;font-weight:500;color:${MP4.muted};padding:1px 7px;border-radius:99px;background:rgba(255,255,255,.05);flex:none">${MP4_USAGE.plan}</span>
      <span style="flex:1"></span>
    </div>`;
  }

  // Render a single window in 2-line style (shared by grouped-2line, pool-tabs, subcards).
  const renderTwoLineWindow = (win) => {
    const pacePill = chrome === 'pace-pills' && win.paceNote
      ? `<span style="padding:1px 7px;border-radius:99px;font-size:11px;font-weight:500;background:${MP4.warnSoft};color:${MP4.warn}">${win.paceNote}</span>`
      : chrome === 'pace-pills' && win.tone === 'err'
        ? `<span style="padding:1px 7px;border-radius:99px;font-size:11px;font-weight:500;background:${MP4.errSoft};color:${MP4.err}">Used up</span>`
        : '';
    const rightVal = chrome === 'pace-pills' && win.tone === 'err'
      ? pacePill
      : `<div style="display:flex;align-items:center;gap:6px">${pacePill}<span style="font-size:13px;font-weight:600;color:${valueColor(win)}">${win.leftText}</span></div>`;
    const bottomRight = chrome === 'pace-pills'
      ? ''
      : win.paceNote
        ? `<span style="font-size:12px;font-weight:500;color:${MP4.warn}">${win.paceNote}</span>`
        : '';
    return `<div style="display:flex;flex-direction:column;gap:6px">
      <div style="display:flex;align-items:baseline;justify-content:space-between;gap:8px">
        <span style="font-size:13px;color:${MP4.sub}">${win.label}</span>
        ${rightVal}
      </div>
      ${mp4UsageBar(win, { h: 7 })}
      <div style="display:flex;align-items:center;justify-content:space-between;gap:8px">
        <span style="font-size:12px;color:${MP4.muted}">${win.resets}</span>
        ${bottomRight}
      </div>
    </div>`;
  };

  // Body variants.
  let bodyHtml = '';
  if (layout === 'grouped-2line') {
    bodyHtml = `<div style="padding:13px 16px 14px;display:flex;flex-direction:column;gap:14px">${MP4_USAGE.pools.map((pool, pIdx) => `
      <div style="display:flex;flex-direction:column;gap:10px;${pIdx > 0 ? `padding-top:12px;border-top:1px solid ${MP4.lineSoft}` : ''}">
        <div style="font-size:11.5px;font-weight:600;color:${MP4.muted};letter-spacing:.02em">${pool.name}</div>
        <div style="display:flex;flex-direction:column;gap:12px">${pool.windows.map(renderTwoLineWindow).join('')}</div>
      </div>`).join('')}</div>`;
  } else if (layout === 'pool-tabs') {
    const pool = MP4_USAGE.pools[activePool] || MP4_USAGE.pools[0];
    const tabs = `<div style="display:flex;gap:4px;padding:3px;border-radius:9px;background:${MP4.rail};margin-bottom:2px">${MP4_USAGE.pools.map((p, i) => {
      const on = i === activePool;
      const hasErr = p.windows.some((x) => x.tone === 'err');
      return `<span style="flex:1;height:28px;border-radius:7px;display:flex;align-items:center;justify-content:center;gap:6px;font-size:12px;font-weight:500;${on ? `background:${MP4.composer};color:${MP4.text};box-shadow:0 1px 3px rgba(0,0,0,.35)` : `color:${MP4.muted}`}"><span>${p.name}</span>${hasErr ? `<span style="width:6px;height:6px;border-radius:50%;background:${MP4.err};display:inline-block"></span>` : ''}</span>`;
    }).join('')}</div>`;
    bodyHtml = `<div style="padding:12px 16px 14px;display:flex;flex-direction:column;gap:12px">${tabs}${pool.windows.map(renderTwoLineWindow).join('')}</div>`;
  } else if (layout === 'subcards') {
    bodyHtml = `<div style="padding:12px 14px;display:flex;flex-direction:column;gap:10px">${MP4_USAGE.pools.map((pool) => `
      <div style="background:${MP4.recessed};border:1px solid ${MP4.lineSoft};border-radius:10px;padding:11px 13px;display:flex;flex-direction:column;gap:10px">
        <div style="font-size:11.5px;font-weight:600;color:${MP4.muted};letter-spacing:.02em">${pool.name}</div>
        <div style="display:flex;flex-direction:column;gap:11px">${pool.windows.map(renderTwoLineWindow).join('')}</div>
      </div>`).join('')}</div>`;
  } else if (layout === 'compact-1row') {
    bodyHtml = `<div style="padding:12px 16px 13px;display:flex;flex-direction:column;gap:12px">${MP4_USAGE.pools.map((pool, pIdx) => `
      <div style="display:flex;flex-direction:column;gap:8px;${pIdx > 0 ? `padding-top:10px;border-top:1px solid ${MP4.lineSoft}` : ''}">
        <div style="font-size:11.5px;font-weight:600;color:${MP4.muted}">${pool.name}</div>
        ${pool.windows.map((win) => `
          <div style="display:flex;align-items:center;gap:10px;min-height:22px">
            <span style="width:50px;flex:none;font-size:12.5px;color:${MP4.sub}">${win.label}</span>
            <span style="width:62px;flex:none;font-size:12.5px;font-weight:600;color:${valueColor(win)};text-align:right">${win.leftText}</span>
            <div style="flex:1;min-width:0">${mp4UsageBar(win, { h: 6 })}</div>
            <span style="width:106px;flex:none;font-size:12px;color:${MP4.muted};text-align:right;white-space:nowrap">${win.resets}</span>
          </div>${win.paceNote ? `<div style="margin-top:-4px;padding-left:122px;font-size:11.5px;color:${MP4.warn}">${win.paceNote}</div>` : ''}`).join('')}
      </div>`).join('')}</div>`;
  } else if (layout === 'panel-mirror') {
    bodyHtml = `<div style="padding:12px 14px 13px;display:flex;flex-direction:column;gap:12px">${MP4_USAGE.pools.map((pool) => `
      <div style="display:flex;flex-direction:column;gap:8px">
        <div style="display:inline-flex;align-self:flex-start;padding:2px 8px;border-radius:99px;background:rgba(255,255,255,.05);font-size:11px;font-weight:500;color:${MP4.sub}">${pool.name}</div>
        ${pool.windows.map((win) => `
          <div style="display:flex;flex-direction:column;gap:4px">
            <div style="display:flex;align-items:baseline;gap:6px;font-size:12.5px">
              <span style="color:${MP4.sub}">${win.label}</span>
              <span style="font-weight:600;color:${valueColor(win)}">${win.shortLeft}</span>
              ${win.paceNote ? `<span style="font-size:11.5px;color:${MP4.warn}">· ${win.paceNote}</span>` : ''}
              <span style="flex:1"></span>
              <span style="font-size:11.5px;color:${MP4.muted}">↻ ${win.shortReset}</span>
            </div>
            ${mp4UsageBar(win, { h: 5 })}
          </div>`).join('')}
      </div>`).join('')}</div>`;
  }

  // Footer variants.
  let footerHtml = '';
  if (chrome === 'compact-no-footer') {
    footerHtml = '';
  } else if (chrome === 'open-sheet-footer') {
    footerHtml = `<div style="height:38px;border-top:1px solid ${MP4.line};padding:0 14px;display:flex;align-items:center;justify-content:space-between;background:rgba(255,255,255,.018)">
      <span style="font-size:12.5px;font-weight:500;color:${MP4.sub};display:inline-flex;align-items:center;gap:6px">${ic('gauge', 'xs')}<span>Open Usage &amp; Stats</span></span>
      <span style="display:inline-flex;align-items:center;gap:4px;color:${MP4.muted}">${mp4Kbd('⌘⇧U')}${ic('arrow-up-right', 'xs')}</span>
    </div>`;
  } else {
    footerHtml = `<div style="height:38px;border-top:1px solid ${MP4.line};padding:0 12px 0 16px;display:flex;align-items:center;justify-content:space-between">
      <span style="font-size:12px;color:${MP4.muted}">${MP4_USAGE.readAgo}</span>
      <span style="display:inline-flex;align-items:center;gap:5px;height:26px;padding:0 9px;border-radius:7px;font-size:12px;font-weight:500;color:${MP4.sub};background:rgba(255,255,255,.04)">${ic('refresh', 'xs')}<span>Refresh</span></span>
    </div>`;
  }

  return `<div style="width:${w}px;background:${MP4.card};border-radius:14px;box-shadow:${MP4.shadow};display:flex;flex-direction:column;overflow:hidden;flex:none">${headerHtml}${bodyHtml}${footerHtml}</div>`;
};
