// Model Picker Round 5 (t3code 3-Column & Mode Inside): self-contained Neutral Dark mock primitives.
// Loaded only after ../board/mock.js (no cross-round dependencies). All names start with mp5.

Object.assign(ICONS, {
  send: '<path d="M12 19V5"/><path d="m5 12 7-7 7 7"/>',
  paperclip: '<path d="m21.44 11.05-9.19 9.19a6 6 0 0 1-8.49-8.49l8.57-8.57A4 4 0 1 1 18 8.84l-8.59 8.57a2 2 0 0 1-2.83-2.83l8.49-8.48"/>',
  shield: '<path d="M20 13c0 5-3.5 7.5-7.66 8.95a1 1 0 0 1-.67-.01C7.5 20.5 4 18 4 13V6a1 1 0 0 1 1-1c2 0 4.5-1.2 6.24-2.72a1.17 1.17 0 0 1 1.52 0C14.51 3.81 17 5 19 5a1 1 0 0 1 1 1z"/>',
  compass: '<circle cx="12" cy="12" r="10"/><polygon points="16.24 7.76 14.12 14.12 7.76 16.24 9.88 9.88 16.24 7.76"/>',
  'arrow-left': '<path d="m12 19-7-7 7-7"/><path d="M19 12H5"/>',
  workflow: '<rect width="8" height="8" x="3" y="3" rx="2"/><path d="M7 11v4a2 2 0 0 0 2 2h4"/><rect width="8" height="8" x="13" y="13" rx="2"/>',
});

// Neutral Dark tokens matching agentZ (crates/app/src/theme_colors.rs & app-redesign).
const MP5 = {
  sidebar: '#131417',
  canvas: '#191b1f',
  rail: '#181a1f',
  rightCol: '#1c1f25',
  recessed: '#17191e',
  card: '#21242a',
  menu: '#242830',
  composer: '#272b33',
  hover: 'rgba(255,255,255,.06)',
  selected: 'rgba(255,255,255,.085)',
  line: 'rgba(255,255,255,.08)',
  lineSoft: 'rgba(255,255,255,.055)',
  lineStrong: 'rgba(255,255,255,.13)',
  text: '#f1f3f7',
  sub: '#bcc2ce',
  muted: '#868d9c',
  dim: '#666d7c',
  accent: '#4f86f7',
  accentSoft: 'rgba(79,134,247,.16)',
  accentBorder: 'rgba(79,134,247,.40)',
  planBg: 'rgba(139,124,246,.16)',
  planBorder: 'rgba(139,124,246,.38)',
  planText: '#b9aeff',
  askBg: 'rgba(229,188,105,.15)',
  askBorder: 'rgba(229,188,105,.38)',
  askText: '#e8c474',
  ok: '#6bc484',
  warn: '#e5bc69',
  shadow: '0 20px 48px rgba(0,0,0,.52), 0 0 0 1px rgba(255,255,255,.09), inset 0 1px 0 rgba(255,255,255,.05)',
  menuShadow: '0 14px 36px rgba(0,0,0,.56), 0 0 0 1px rgba(255,255,255,.11)',
  font: "font-family:-apple-system,BlinkMacSystemFont,'IBM Plex Sans','Helvetica Neue',sans-serif;font-variant-numeric:tabular-nums;-webkit-font-smoothing:antialiased",
};

// Crisp brand logos matching the user's t3code screenshot & agentZ agents.
const MP5_BRANDS = {
  claude: {
    name: 'Claude Agent',
    color: '#d97757',
    svg: '<svg viewBox="0 0 20 20" style="width:1em;height:1em;display:block" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round"><line x1="10" y1="2.4" x2="10" y2="17.6"/><line x1="2.4" y1="10" x2="17.6" y2="10"/><line x1="4.6" y1="4.6" x2="15.4" y2="15.4"/><line x1="15.4" y1="4.6" x2="4.6" y2="15.4"/><line x1="6.8" y1="3.1" x2="13.2" y2="16.9"/><line x1="13.2" y1="3.1" x2="6.8" y2="16.9"/></svg>',
  },
  antigravity: {
    name: 'Google Antigravity',
    color: '#6b9be2',
    // Multi-color arch mark matching Google Antigravity in the reference screenshot.
    svgColor: '<svg viewBox="0 0 20 20" style="width:1em;height:1em;display:block" fill="none" stroke-width="2.6" stroke-linecap="round" stroke-linejoin="round"><path d="M4.2 16.2 C5.8 11.4 7.4 6.2 10 3.6" stroke="#34a853"/><path d="M10 3.6 C12.4 5.8 14.1 10.6 15.8 16.2" stroke="#4285f4"/><path d="M6.3 11.8 C8.5 9.8 11.5 9.8 13.7 11.8" stroke="#fbbc05"/><path d="M8.7 5.2 C9.4 4.1 10.6 4.1 11.3 5.2" stroke="#ea4335"/></svg>',
    svg: '<svg viewBox="0 0 20 20" style="width:1em;height:1em;display:block" fill="none" stroke="currentColor" stroke-width="2.1" stroke-linecap="round" stroke-linejoin="round"><path d="M4.2 16.2 C6.2 10.2 8 5.2 10 3.6 C12 5.2 13.8 10.2 15.8 16.2"/><path d="M6.4 11.8 C8.6 10 11.4 10 13.6 11.8"/></svg>',
  },
  devin: {
    name: 'Devin',
    color: '#cfd5df',
    // Hex-cluster glyph matching the bottom provider icon in the reference screenshot.
    svg: '<svg viewBox="0 0 20 20" style="width:1em;height:1em;display:block" fill="currentColor"><polygon points="7.5,3.2 10.2,4.8 10.2,7.9 7.5,9.5 4.8,7.9 4.8,4.8"/><polygon points="13.3,6.6 16,8.2 16,11.3 13.3,12.9 10.6,11.3 10.6,8.2"/><polygon points="7.5,10.5 10.2,12.1 10.2,15.2 7.5,16.8 4.8,15.2 4.8,12.1"/></svg>',
  },
};

// Rail tabs mirroring the user's screenshot: Favorites + CP, C2, A2, AP, Devin.
const MP5_ACCOUNTS = [
  { id: 'favorites', kind: 'favorites', label: 'Favorites' },
  { id: 'claude-cp', brand: 'claude', initials: 'CP', color: '#d97757', tile: '#3b82f6', email: 'alex@personal.dev', label: 'Claude Personal' },
  { id: 'claude-c2', brand: 'claude', initials: 'C2', color: '#8b5cf6', tile: '#8b5cf6', email: 'alex@acme.io', label: 'Claude Work' },
  { id: 'agy-a2', brand: 'antigravity', initials: 'A2', color: '#4f86f7', tile: '#10b981', email: 'alexu3b@gmail.com', label: 'Antigravity 2' },
  { id: 'agy-ap', brand: 'antigravity', initials: 'AP', color: '#10b981', tile: '#f59e0b', email: 'alex.pro@gmail.com', label: 'Antigravity Pro' },
  { id: 'devin', brand: 'devin', initials: '', color: '#9aa2b1', tile: '#6366f1', email: 'devin@acme.io', label: 'Devin' },
];

const MP5_MODELS = {
  'claude-cp': [
    { name: 'Opus 5.5', accountId: 'claude-cp', current: true, fav: true, jump: '⌘1' },
    { name: 'Sonnet 5.5', accountId: 'claude-cp', fav: true, jump: '⌘2' },
    { name: 'Fable 5.2', accountId: 'claude-cp', jump: '⌘3' },
    { name: 'Haiku 5.5', accountId: 'claude-cp', jump: '⌘4' },
  ],
  'agy-a2': [
    { name: 'Gemini 4 Neon', accountId: 'agy-a2', current: true, fav: true, jump: '⌘1', hover: true },
    { name: 'Gemini 4 Hydrogen', accountId: 'agy-a2', jump: '⌘2' },
    { name: 'Claude Opus 5.5', accountId: 'agy-a2', fav: true, jump: '⌘3' },
    { name: 'GPT-OSS 120B', accountId: 'agy-a2', jump: '⌘4' },
  ],
  favorites: [
    { name: 'Opus 5.5', accountId: 'claude-cp', current: true, fav: true, jump: '⌘1', hover: true },
    { name: 'Gemini 4 Neon', accountId: 'agy-a2', fav: true, jump: '⌘2' },
    { name: 'Claude Opus 5.5', accountId: 'agy-a2', fav: true, jump: '⌘3' },
    { name: 'SWE-2.1', accountId: 'devin', fav: true, jump: '⌘4' },
  ],
  'no-effort': [
    { name: 'Opus 5.5', accountId: 'claude-cp', fav: true, jump: '⌘1' },
    { name: 'Sonnet 5.5', accountId: 'claude-cp', fav: true, jump: '⌘2' },
    { name: 'Fable 5.2', accountId: 'claude-cp', jump: '⌘3' },
    { name: 'Haiku 5.5', accountId: 'claude-cp', current: true, jump: '⌘4', hover: true },
  ],
  devin: [
    { name: 'SWE-2.1', accountId: 'devin', current: true, fav: true, jump: '⌘1', hover: true },
    { name: 'Claude Opus 5.5', accountId: 'devin', jump: '⌘2' },
    { name: 'Claude Sonnet 5.5', accountId: 'devin', jump: '⌘3' },
    { name: 'SWE-2 Flash', accountId: 'devin', jump: '⌘4' },
  ],
};

const MP5_MODES = [
  { id: 'yolo', label: 'YOLO', desc: 'Run tools & edits without asking' },
  { id: 'plan', label: 'Plan', desc: 'Read & draft a plan before editing' },
  { id: 'ask', label: 'Ask', desc: 'Confirm file edits & commands' },
  { id: 'auto', label: 'Auto', desc: 'Approve safe edits automatically' },
];

// Small SVG helpers.
const mp5Star = (filled = false, size = 14, color = null) => {
  const fill = filled ? (color || '#f1f3f7') : 'none';
  const stroke = filled ? (color || '#f1f3f7') : MP5.muted;
  return `<svg viewBox="0 0 24 24" style="width:${size}px;height:${size}px;flex:none;display:block;fill:${fill};stroke:${stroke}" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><polygon points="12 2 15.09 8.26 22 9.27 17 14.14 18.18 21.02 12 17.77 5.82 21.02 7 14.14 2 9.27 8.91 8.26 12 2"/></svg>`;
};

const mp5Check = (size = 14, color = MP5.text) =>
  `<svg viewBox="0 0 24 24" style="width:${size}px;height:${size}px;flex:none;display:block;fill:none;stroke:${color};stroke-width:2.1;stroke-linecap="round" stroke-linejoin="round"><path d="M20 6 9 17l-5-5"/></svg>`;

const mp5Kbd = (text) =>
  `<span style="display:inline-flex;align-items:center;justify-content:center;height:21px;min-width:26px;padding:0 5px;border-radius:6px;background:rgba(255,255,255,.055);border:1px solid rgba(255,255,255,.08);color:${MP5.muted};font-size:11px;font-weight:500;flex:none">${text}</span>`;

const mp5Switch = (on = false) =>
  `<span style="width:28px;height:16px;border-radius:99px;background:${on ? MP5.accent : 'rgba(255,255,255,.15)'};padding:2px;display:inline-flex;align-items:center;justify-content:${on ? 'flex-end' : 'flex-start'};flex:none"><i style="width:12px;height:12px;border-radius:50%;background:#ffffff;display:block"></i></span>`;

// Brand/account icon supporting three badge styles:
// 'dark-corner' (t3code screenshot CP/C2/A2/AP), 'colored-corner', or 'colored-square' (agentZ current).
const mp5AccountIcon = (accountOrId, { size = 20, badgeStyle = 'dark-corner', ringBg = MP5.rail } = {}) => {
  const acc = typeof accountOrId === 'string'
    ? (MP5_ACCOUNTS.find((a) => a.id === accountOrId) || MP5_ACCOUNTS[1])
    : accountOrId;
  if (acc.kind === 'favorites') {
    return mp5Star(true, Math.max(15, size - 2), '#f1f3f7');
  }
  const brand = MP5_BRANDS[acc.brand];
  const hasBadge = !!acc.initials;

  if (badgeStyle === 'colored-square' && hasBadge) {
    const sq = Math.max(size, 18);
    return `<span style="width:${sq}px;height:${sq}px;border-radius:${sq >= 20 ? 6 : 5}px;background:${acc.tile};color:#ffffff;display:inline-grid;place-items:center;font-size:${Math.round(sq * 0.66)}px;flex:none">${brand.svg}</span>`;
  }

  const glyph = brand.svgColor
    ? `<span style="width:${size}px;height:${size}px;display:inline-grid;place-items:center;font-size:${size}px">${brand.svgColor}</span>`
    : `<span style="width:${size}px;height:${size}px;display:inline-grid;place-items:center;color:${brand.color};font-size:${size}px">${brand.svg}</span>`;

  if (!hasBadge) {
    return `<span style="position:relative;width:${size}px;height:${size}px;display:inline-flex;align-items:center;justify-content:center;flex:none">${glyph}</span>`;
  }

  const isCompact = size <= 18;
  const badgeH = isCompact ? 11 : 13;
  const badgeFs = isCompact ? 7 : 8;
  const badgeBg = badgeStyle === 'colored-corner' ? acc.tile : '#16181d';
  const badgeFg = badgeStyle === 'colored-corner' ? '#ffffff' : '#d2d7e2';
  const badgeBorder = badgeStyle === 'colored-corner' ? ringBg : 'rgba(255,255,255,.16)';
  return `<span style="position:relative;width:${size}px;height:${size}px;display:inline-flex;align-items:center;justify-content:center;flex:none">
    ${glyph}
    <span style="position:absolute;right:${isCompact ? -3 : -4}px;bottom:${isCompact ? -2 : -3}px;height:${badgeH}px;min-width:${badgeH + 3}px;padding:0 2.5px;border-radius:99px;background:${badgeBg};color:${badgeFg};border:1.5px solid ${badgeBorder};font-size:${badgeFs}px;font-weight:700;letter-spacing:-.02em;line-height:1;display:inline-flex;align-items:center;justify-content:center;box-shadow:0 1px 3px rgba(0,0,0,.45)">${acc.initials}</span>
  </span>`;
};

// Context ring SVG right before the circular Send button.
const mp5ContextRing = (pct = 38, size = 18) => {
  const r = 7;
  const c = 2 * Math.PI * r;
  const off = c * (1 - pct / 100);
  return `<span style="width:28px;height:28px;border-radius:8px;display:inline-grid;place-items:center;flex:none" title="Context ${pct}%"><svg viewBox="0 0 18 18" style="width:${size}px;height:${size}px;transform:rotate(-90deg)"><circle cx="9" cy="9" r="${r}" fill="none" stroke="rgba(255,255,255,.14)" stroke-width="2"/><circle cx="9" cy="9" r="${r}" fill="none" stroke="${MP5.sub}" stroke-width="2" stroke-linecap="round" stroke-dasharray="${c.toFixed(1)}" stroke-dashoffset="${off.toFixed(1)}"/></svg></span>`;
};

// Stage & side-by-side wrappers.
const mp5Stage = (inner, { w = 640, h = 410, pad = 20, bg = MP5.canvas, dir = 'column', gap = 14 } = {}) =>
  `<div class="m" style="width:${w}px;height:${h}px;background:${bg};${MP5.font};color:${MP5.text};padding:${pad}px;display:flex;flex-direction:${dir};align-items:center;justify-content:center;gap:${gap}px">${inner}</div>`;

const mp5SideBySide = (leftHtml, leftLabel, rightHtml, rightLabel, { w = 1190, h = 444, noteText = '', gap = 22 } = {}) => {
  const badge = noteText
    ? `<div style="display:flex;align-items:center;gap:6px;font-size:12px;color:${MP5.muted}"><span style="width:6px;height:6px;border-radius:50%;background:${MP5.ok};display:inline-block"></span><span>${noteText}</span></div>`
    : '';
  const col = (html, lbl) =>
    `<div style="display:flex;flex-direction:column;align-items:center;gap:8px"><div style="font-size:12px;font-weight:500;color:${MP5.muted}">${lbl}</div>${html}</div>`;
  return mp5Stage(
    `<div style="display:flex;align-items:flex-end;justify-content:center;gap:${gap}px">${col(leftHtml, leftLabel)}${col(rightHtml, rightLabel)}</div>${badge}`,
    { w, h, pad: 18, gap: 12 },
  );
};

// Side flyout menu for Mode (opened beside Mode: YOLO >).
const mp5ModeFlyout = (selected = 'yolo', { w = 196 } = {}) =>
  `<div style="width:${w}px;background:${MP5.menu};border-radius:11px;box-shadow:${MP5.menuShadow};padding:5px;display:flex;flex-direction:column;gap:2px;flex:none">
    <div style="padding:4px 8px 3px;font-size:11px;font-weight:600;color:${MP5.muted};letter-spacing:.02em">Agent Mode</div>
    ${MP5_MODES.map((m) => {
      const on = m.id === selected;
      return `<div style="padding:6px 8px;border-radius:7px;background:${on ? MP5.selected : 'transparent'};display:flex;align-items:center;gap:8px">
        <div style="flex:1;min-width:0">
          <div style="font-size:13px;font-weight:${on ? 500 : 400};color:${MP5.text};line-height:1.25">${m.label}</div>
          <div style="font-size:11px;color:${MP5.muted};line-height:1.25;margin-top:1px">${m.desc}</div>
        </div>
        ${on ? mp5Check(13, MP5.accent) : ''}
      </div>`;
    }).join('')}
  </div>`;

// Stacked 2-line option row matching t3code's OptionMenuRow (Mode / YOLO >).
const mp5OptionRow = (label, value, { open = false, chev = 'chev-right', fontSize = 13.5, pad = '6px 9px' } = {}) =>
  `<div style="padding:${pad};border-radius:7px;background:${open ? MP5.selected : 'transparent'};display:flex;align-items:center;gap:8px">
    <div style="flex:1;min-width:0;display:flex;flex-direction:column;gap:1px">
      <span style="font-size:11.5px;color:${MP5.muted};line-height:1.2">${label}</span>
      <span style="font-size:${fontSize}px;color:${MP5.text};line-height:1.3;white-space:nowrap;overflow:hidden;text-overflow:ellipsis">${value}</span>
    </div>
    <span style="color:${MP5.muted};display:inline-flex">${ic(chev, 'xs')}</span>
  </div>`;

const mp5SwitchRow = (label, on = false, { fontSize = 13.5 } = {}) =>
  `<div style="padding:6px 9px;border-radius:7px;display:flex;align-items:center;gap:8px">
    <div style="flex:1;min-width:0;display:flex;flex-direction:column;gap:1px">
      <span style="font-size:11.5px;color:${MP5.muted};line-height:1.2">${label}</span>
      <span style="font-size:${fontSize}px;color:${MP5.text};line-height:1.3">${on ? 'On' : 'Off'}</span>
    </div>
    ${mp5Switch(on)}
  </div>`;

// Core 3-column fixed-size Model Picker builder.
const mp5ThreeColCard = ({
  w = 560,
  h = 356,
  rightW = 192,
  tab = 'agy-a2',
  modelsKey = null,
  badgeStyle = 'dark-corner', // 'dark-corner' | 'colored-corner' | 'colored-square'
  rowH = 34,
  fontSize = 13.5,
  searchSpan = 'middle', // 'middle' | 'full'
  rightHeading = 'Thinking',
  rightModel = 'Opus 5.5',
  effortLevel = 'Max',
  effortLevels = ['Low', 'Medium', 'High', 'XHigh', 'Max'],
  rightMode = 'standard', // 'standard' | 'effort-only' | 'drill-mode' | 'no-effort-quiet' | 'no-effort-promote' | 'no-effort-options' | 'preview'
  modeValue = 'YOLO',
  modeOpen = false,
  speedValue = 'Standard',
  showSpeedInCol = true,
  showUltracodeInCol = false,
  ultracodeOn = false,
  footerMode = 'none', // 'none' | 'manage-quiet' | 'speed-manage' | 'speed-mode-manage'
  railGear = true,
  searchQuery = '',
  previewLabel = '',
} = {}) => {
  const models = MP5_MODELS[modelsKey || tab] || MP5_MODELS['claude-cp'];
  const headerH = 44;

  // 1. Left 44 px icon rail with right-edge accent indicator bar.
  const railButtons = MP5_ACCOUNTS.map((acc, idx) => {
    const active = acc.id === tab;
    const sep = idx === 1 ? `<div style="width:26px;height:1px;background:${MP5.line};margin:3px 0"></div>` : '';
    const bar = active
      ? `<span style="position:absolute;right:2px;top:7px;bottom:7px;width:2.5px;border-radius:99px;background:${MP5.accent}"></span>`
      : '';
    return `${sep}<div style="position:relative;width:36px;height:36px;border-radius:8px;display:grid;place-items:center;${active ? `background:rgba(255,255,255,.045)` : ''}">${mp5AccountIcon(acc, { size: 20, badgeStyle, ringBg: MP5.rail })}${bar}</div>`;
  }).join('');

  const railBottom = railGear
    ? `<div style="flex:1"></div><div style="width:32px;height:32px;border-radius:8px;display:grid;place-items:center;color:${MP5.muted}" title="Manage models…">${ic('settings', 'xs')}</div>`
    : '';

  const rail = `<div style="width:44px;flex:none;background:${MP5.rail};border-right:1px solid ${MP5.line};padding:5px 4px 6px;display:flex;flex-direction:column;align-items:center;gap:3px">${railButtons}${railBottom}</div>`;

  // 2. Search input bar.
  const searchContent = searchQuery
    ? `<span style="color:${MP5.text}">${searchQuery}</span><span style="width:1.5px;height:15px;background:${MP5.accent};display:inline-block"></span>`
    : `<span style="width:1.5px;height:15px;background:${MP5.accent};display:inline-block;margin-right:-4px"></span><span style="color:${MP5.muted}">Search models…</span>`;

  const searchMiddle = `<div style="height:${headerH}px;flex:none;padding:0 12px;display:flex;align-items:center"><div style="flex:1;height:100%;border-bottom:1.5px solid ${MP5.accent};display:flex;align-items:center;gap:8px;font-size:${fontSize}px">${ic('search', 'xs mu')}${searchContent}</div></div>`;

  // 3. Model rows (ZERO usage numbers!).
  const rowsHtml = models.map((m) => {
    const highlighted = !!m.hover;
    const starHtml = m.fav
      ? (highlighted ? mp5Star(true, 13, MP5.warn) : (tab === 'favorites' ? '' : mp5Star(true, 13, MP5.warn)))
      : (highlighted ? mp5Star(false, 13) : '');
    const showHoverStar = highlighted && !starHtml ? mp5Star(false, 13) : starHtml;
    return `<div style="height:${rowH}px;padding:0 9px;border-radius:8px;background:${highlighted ? MP5.hover : 'transparent'};display:flex;align-items:center;gap:9px;flex:none">
      ${mp5AccountIcon(m.accountId, { size: 17, badgeStyle, ringBg: highlighted ? '#292d35' : MP5.card })}
      <span style="font-size:${fontSize}px;font-weight:${m.current ? 500 : 400};color:${MP5.text};white-space:nowrap;overflow:hidden;text-overflow:ellipsis;min-width:0">${m.name}</span>
      ${m.current ? mp5Check(13, MP5.accent) : ''}
      <span style="flex:1"></span>
      ${showHoverStar}
      ${m.jump ? mp5Kbd(m.jump) : ''}
    </div>`;
  }).join('');

  const listBody = `<div style="flex:1;min-height:0;padding:8px 8px;display:flex;flex-direction:column;gap:2px;overflow:hidden">${rowsHtml}</div>`;

  // 4. Right docked column.
  let rightHeaderLeft = rightHeading;
  let rightHeaderRight = rightModel;
  let rightBody = '';

  if (rightMode === 'drill-mode') {
    rightHeaderLeft = `<span style="display:inline-flex;align-items:center;gap:5px;color:${MP5.text};font-weight:500">${ic('arrow-left', 'xs')}<span>Mode</span></span>`;
    rightHeaderRight = '';
    rightBody = MP5_MODES.map((m) => {
      const on = m.label === modeValue;
      return `<div style="padding:6px 9px;border-radius:7px;background:${on ? MP5.selected : 'transparent'};display:flex;align-items:center;gap:6px">
        <div style="flex:1;min-width:0">
          <div style="font-size:${fontSize}px;font-weight:${on ? 500 : 400};color:${MP5.text};line-height:1.25">${m.label}</div>
          <div style="font-size:11px;color:${MP5.muted};line-height:1.25;margin-top:1px">${m.desc}</div>
        </div>
        ${on ? mp5Check(13, MP5.text) : ''}
      </div>`;
    }).join('');
  } else if (rightMode === 'no-effort-quiet') {
    rightBody = `<div style="height:32px;padding:0 9px;display:flex;align-items:center;font-size:13px;color:${MP5.muted}">No effort levels</div>
      <div style="height:1px;background:${MP5.line};margin:6px 4px"></div>
      ${mp5OptionRow('Mode', modeValue, { fontSize })}
      ${showSpeedInCol ? mp5OptionRow('Speed', speedValue, { fontSize }) : ''}`;
  } else if (rightMode === 'no-effort-promote') {
    rightHeaderLeft = 'Mode';
    rightBody = `${MP5_MODES.map((m) => {
      const on = m.label === modeValue;
      return `<div style="height:31px;padding:0 9px;border-radius:7px;background:${on ? MP5.selected : 'transparent'};display:flex;align-items:center;justify-content:space-between;font-size:${fontSize}px;color:${on ? MP5.text : MP5.sub};font-weight:${on ? 500 : 400}"><span>${m.label}</span>${on ? mp5Check(13, MP5.text) : ''}</div>`;
    }).join('')}
      <div style="height:1px;background:${MP5.line};margin:6px 4px"></div>
      ${showSpeedInCol ? mp5OptionRow('Speed', speedValue, { fontSize }) : ''}`;
  } else if (rightMode === 'no-effort-options') {
    rightHeaderLeft = 'Options';
    rightBody = `${mp5OptionRow('Mode', modeValue, { fontSize })}
      ${showSpeedInCol ? mp5OptionRow('Speed', speedValue, { fontSize }) : ''}`;
  } else {
    // Effort radio list (standard, effort-only, or preview).
    const compactLevels = !!previewLabel || searchSpan === 'full';
    const levelH = compactLevels ? 26 : 30;
    const levelsHtml = effortLevels.map((lv) => {
      const on = lv === effortLevel;
      return `<div style="height:${levelH}px;padding:0 9px;border-radius:7px;background:${on ? 'rgba(255,255,255,.055)' : 'transparent'};display:flex;align-items:center;justify-content:space-between;font-size:${fontSize}px;color:${on ? MP5.text : MP5.sub};font-weight:${on ? 500 : 400}"><span>${lv}</span>${on ? mp5Check(13, MP5.text) : ''}</div>`;
    }).join('');
    const previewBanner = previewLabel
      ? `<div style="margin:0 4px 2px;padding:2px 7px;border-radius:6px;background:${MP5.accentSoft};color:${MP5.accent};font-size:10.5px;font-weight:500;display:flex;align-items:center;gap:5px"><span style="width:5px;height:5px;border-radius:50%;background:${MP5.accent}"></span><span>${previewLabel}</span></div>`
      : '';
    let belowHtml = '';
    if (rightMode !== 'effort-only') {
      const optPad = compactLevels ? '4px 9px' : '6px 9px';
      const rows = [
        mp5OptionRow('Mode', modeValue, { open: modeOpen, fontSize, pad: optPad }),
        showSpeedInCol ? mp5OptionRow('Speed', speedValue, { fontSize, pad: optPad }) : '',
        showUltracodeInCol ? mp5SwitchRow('Ultracode', ultracodeOn, { fontSize }) : '',
      ].filter(Boolean).join('');
      belowHtml = `<div style="height:1px;background:${MP5.line};margin:${compactLevels ? '3px 4px' : '5px 4px'}"></div>${rows}`;
    }
    rightBody = `${previewBanner}${levelsHtml}${belowHtml}`;
  }

  const rightHeader = searchSpan === 'full'
    ? ''
    : `<div style="height:${headerH}px;flex:none;padding:0 12px;display:flex;align-items:center"><div style="flex:1;height:100%;border-bottom:1px solid ${MP5.line};display:flex;align-items:center;justify-content:space-between;gap:8px"><span style="font-size:13px;color:${MP5.muted}">${rightHeaderLeft}</span><span style="font-size:12px;color:${MP5.muted};overflow:hidden;white-space:nowrap;text-overflow:ellipsis">${rightHeaderRight}</span></div></div>`;

  const rightSubHeading = searchSpan === 'full'
    ? `<div style="padding:10px 12px 4px;font-size:11.5px;font-weight:600;color:${MP5.muted};display:flex;align-items:center;justify-content:space-between"><span>${rightHeading}</span><span style="font-weight:400">${rightModel}</span></div>`
    : '';

  const rightCol = `<div style="width:${rightW}px;flex:none;background:${MP5.rightCol};border-left:1px solid ${MP5.line};display:flex;flex-direction:column;min-height:0">${rightHeader}${rightSubHeading}<div style="flex:1;min-height:0;padding:8px 8px;display:flex;flex-direction:column;gap:2px;overflow:hidden">${rightBody}</div></div>`;

  // 5. Optional bottom footer bar.
  let footerHtml = '';
  if (footerMode === 'manage-quiet') {
    footerHtml = `<div style="height:34px;flex:none;border-top:1px solid ${MP5.line};background:${MP5.rightCol};padding:0 12px;display:flex;align-items:center;justify-content:space-between">
      <span style="font-size:11.5px;color:${MP5.muted}">⌘1–⌘9 to quick-pick · → for options</span>
      <span style="display:inline-flex;align-items:center;gap:5px;font-size:12px;color:${MP5.sub}">${ic('settings', 'xs')}<span>Manage…</span></span>
    </div>`;
  } else if (footerMode === 'speed-manage') {
    footerHtml = `<div style="height:38px;flex:none;border-top:1px solid ${MP5.line};background:${MP5.rightCol};padding:0 12px;display:flex;align-items:center;gap:8px">
      <div style="display:inline-flex;padding:2px;border-radius:7px;background:rgba(255,255,255,.05);border:1px solid ${MP5.line}">
        <span style="height:22px;padding:0 8px;border-radius:5px;background:rgba(255,255,255,.11);color:${MP5.text};font-size:11.5px;font-weight:500;display:inline-flex;align-items:center">Standard</span>
        <span style="height:22px;padding:0 8px;border-radius:5px;color:${MP5.muted};font-size:11.5px;display:inline-flex;align-items:center;gap:3px">${ic('zap', 'xs')}Fast</span>
      </div>
      <span style="height:24px;padding:0 8px;border-radius:7px;background:rgba(255,255,255,.04);border:1px solid ${MP5.line};color:${MP5.sub};font-size:11.5px;display:inline-flex;align-items:center;gap:4px">${ic('workflow', 'xs')}Ultracode</span>
      <span style="flex:1"></span>
      <span style="display:inline-flex;align-items:center;gap:5px;font-size:12px;color:${MP5.muted}">${ic('settings', 'xs')}<span>Manage…</span></span>
    </div>`;
  } else if (footerMode === 'speed-mode-manage') {
    footerHtml = `<div style="height:38px;flex:none;border-top:1px solid ${MP5.line};background:${MP5.rightCol};padding:0 12px;display:flex;align-items:center;gap:8px">
      <div style="display:inline-flex;padding:2px;border-radius:7px;background:rgba(255,255,255,.05);border:1px solid ${MP5.line}">
        <span style="height:22px;padding:0 8px;border-radius:5px;background:rgba(255,255,255,.11);color:${MP5.text};font-size:11.5px;font-weight:500;display:inline-flex;align-items:center">Standard</span>
        <span style="height:22px;padding:0 8px;border-radius:5px;color:${MP5.muted};font-size:11.5px;display:inline-flex;align-items:center;gap:3px">${ic('zap', 'xs')}Fast</span>
      </div>
      <span style="height:26px;padding:0 9px;border-radius:7px;background:${modeOpen ? MP5.selected : 'rgba(255,255,255,.045)'};border:1px solid ${modeOpen ? MP5.lineStrong : MP5.line};color:${MP5.text};font-size:12px;font-weight:500;display:inline-flex;align-items:center;gap:5px">${ic('shield', 'xs')}<span>Mode: ${modeValue}</span>${ic('chev-up', 'xs mu')}</span>
      <span style="flex:1"></span>
      <span style="display:inline-flex;align-items:center;gap:5px;font-size:12px;color:${MP5.muted}">${ic('settings', 'xs')}<span>Manage…</span></span>
    </div>`;
  }

  // Assemble columns.
  let mainColumns = '';
  if (searchSpan === 'full') {
    const fullHeader = `<div style="height:${headerH}px;flex:none;padding:0 14px;border-bottom:1px solid ${MP5.line};display:flex;align-items:center;gap:8px;font-size:${fontSize}px">${ic('search', 'xs mu')}${searchContent}<span style="flex:1"></span><span style="font-size:11.5px;color:${MP5.muted};padding:2px 8px;border-radius:99px;background:rgba(255,255,255,.05)">${rightModel}</span></div>`;
    mainColumns = `<div style="flex:1;min-width:0;min-height:0;display:flex;flex-direction:column">${fullHeader}<div style="flex:1;min-height:0;display:flex"><div style="flex:1;min-width:0;display:flex;flex-direction:column">${listBody}</div>${rightCol}</div></div>`;
  } else {
    mainColumns = `<div style="flex:1;min-width:0;min-height:0;display:flex"><div style="flex:1;min-width:0;display:flex;flex-direction:column">${searchMiddle}${listBody}</div>${rightCol}</div>`;
  }

  return `<div style="width:${w}px;height:${h}px;background:${MP5.card};border-radius:14px;box-shadow:${MP5.shadow};display:flex;flex-direction:column;overflow:hidden;flex:none">
    <div style="flex:1;min-height:0;display:flex">${rail}${mainColumns}</div>
    ${footerHtml}
  </div>`;
};

// Composer footer card for Topic 4 (with context ring right before circular ↑ Send button).
const mp5ComposerCard = ({
  w = 560,
  promptText = 'Refactor the ACP session mode picker to remove duplicate controls…',
  accountId = 'claude-cp',
  modelLabel = 'Opus 5.5 · High',
  chipTag = '',
  chipTinted = false,
  extraPill = '',
  ctxPct = 38,
  badgeStyle = 'dark-corner',
} = {}) =>
  `<div style="width:${w}px;background:${MP5.composer};border:1px solid ${MP5.line};box-shadow:0 12px 32px rgba(0,0,0,.36), inset 0 1px 0 rgba(255,255,255,.045);border-radius:15px;padding:12px 13px 10px;display:flex;flex-direction:column;gap:11px;flex:none">
    <div style="font-size:13.5px;color:${MP5.sub};padding:0 2px;line-height:1.45">${promptText}</div>
    <div style="display:flex;align-items:center;gap:7px">
      <span style="width:28px;height:28px;border-radius:8px;display:inline-grid;place-items:center;color:${MP5.muted};flex:none">${ic('paperclip', 'xs')}</span>
      <span style="display:inline-flex;align-items:center;gap:6px;height:29px;padding:0 9px;border-radius:8px;background:${chipTinted ? MP5.planBg : 'rgba(255,255,255,.06)'};border:1px solid ${chipTinted ? MP5.planBorder : MP5.lineStrong};font-size:12.5px;font-weight:500;color:${MP5.text};flex:none">
        ${mp5AccountIcon(accountId, { size: 15, badgeStyle, ringBg: MP5.composer })}
        <span>${modelLabel}</span>
        ${chipTag}
        ${ic('chev-down', 'xs mu')}
      </span>
      ${extraPill}
      <span style="flex:1"></span>
      ${mp5ContextRing(ctxPct, 18)}
      <span style="width:30px;height:30px;border-radius:50%;background:${MP5.accent};color:#ffffff;display:inline-grid;place-items:center;flex:none;box-shadow:0 2px 8px rgba(79,134,247,.35)">${ic('send', 'xs')}</span>
    </div>
  </div>`;
