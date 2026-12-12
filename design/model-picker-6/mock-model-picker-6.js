// Model Picker Round 6 (smaller, aligned with the app): one parametric mock of the 3-column
// picker. Every size the picker has today is a field of MP6_NOW, taken from
// crates/app/src/model_picker/render.rs and render/controls.rs; each option overrides a few.
// Loaded after ../board/mock.js. All names start with mp6.

// Neutral Dark, the app's default theme, as the headless render of today's picker draws it.
const MP6C = {
  canvas: '#191b1f',
  card: '#272b33',
  rail: '#21242a',
  right: '#24282f',
  line: '#363a40',
  hover: '#2f3239',
  selected: '#383a41',
  capBg: 'rgba(255,255,255,.05)',
  capLine: 'rgba(255,255,255,.07)',
  text: '#f1f3f7',
  muted: '#b6bcc8',
  placeholder: '#7d8492',
  accent: '#4f86f7',
  warn: '#e5bc69',
  shadow: '0 18px 44px rgba(0,0,0,.5), 0 0 0 1px rgba(255,255,255,.09)',
};

// Today's picker, in px at the default 14 px text size.
const MP6_NOW = {
  label: 'Today',
  w: 560, h: 356, radius: 14,
  // Left rail.
  rail: 44, tile: 36, tileRadius: 8, railIcon: 20, favIcon: 14, gear: 32, gearIcon: 14, railGap: 3,
  // Search header (the right column's header shares its height).
  header: 44, headerPx: 12, searchFont: 14, searchIcon: 14, underline: 1.5,
  // Model rows.
  listPad: 8, listGap: 2, rowH: 34, rowPx: 9, rowGap: 9, rowRadius: 8, rowIcon: 17,
  nameFont: 14, check: 14, checkColor: 'accent', star: 12,
  keys: 'box', capH: 21, capFont: 10, groupFont: 10, accountFont: 10, emptyFont: 12,
  // Right column.
  right: 192, headingFont: 12, headingModelFont: 10,
  effortH: 30, effortFont: 12, effortRadius: 7, effortCheck: 14, effortCheckColor: 'text',
  options: 'two', optionLabelFont: 10, optionValueFont: 12, optionPy: 6, chevron: 12,
  switchW: 28, switchH: 16,
  // Side flyout.
  flyW: 204, flyRadius: 11, flyTitleFont: 10, flyNameFont: 12, flyDescFont: 10, flyPy: 6,
  // Text size scaling (topic 6): text and boxes multiply by these.
  textScale: 1, boxScale: 1,
};

const mp6 = (over = {}) => Object.assign({}, MP6_NOW, over);

// Brand glyphs, drawn in currentColor at 1em.
const MP6_GLYPHS = {
  claude: '<svg viewBox="0 0 20 20" style="width:1em;height:1em;display:block" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round"><line x1="10" y1="2.4" x2="10" y2="17.6"/><line x1="2.4" y1="10" x2="17.6" y2="10"/><line x1="4.6" y1="4.6" x2="15.4" y2="15.4"/><line x1="15.4" y1="4.6" x2="4.6" y2="15.4"/></svg>',
  antigravity: '<svg viewBox="0 0 20 20" style="width:1em;height:1em;display:block" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round"><path d="M4.2 16.2 C6.2 10.2 8 5.2 10 3.6 C12 5.2 13.8 10.2 15.8 16.2"/><path d="M6.4 11.8 C8.6 10 11.4 10 13.6 11.8"/></svg>',
  codex: '<svg viewBox="0 0 20 20" style="width:1em;height:1em;display:block" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linejoin="round"><path d="M10 2.5 16.5 6.25v7.5L10 17.5 3.5 13.75v-7.5z"/><path d="M7 8.5 9 10l-2 1.5M11 12h2.5" stroke-linecap="round"/></svg>',
  devin: '<svg viewBox="0 0 20 20" style="width:1em;height:1em;display:block" fill="currentColor"><polygon points="7.5,3.2 10.2,4.8 10.2,7.9 7.5,9.5 4.8,7.9 4.8,4.8"/><polygon points="13.3,6.6 16,8.2 16,11.3 13.3,12.9 10.6,11.3 10.6,8.2"/><polygon points="7.5,10.5 10.2,12.1 10.2,15.2 7.5,16.8 4.8,15.2 4.8,12.1"/></svg>',
};

// The rail's targets: two Claude accounts (colored tiles, as multi-account agents draw),
// Antigravity, Codex and Devin with their own logos.
const MP6_TARGETS = [
  { id: 'claude-1', glyph: 'claude', tile: '#3b82f6', label: 'Claude Agent · Personal' },
  { id: 'claude-2', glyph: 'claude', tile: '#8b5cf6', label: 'Claude Agent · Work', working: true },
  { id: 'agy', glyph: 'antigravity', color: '#6b9be2', label: 'Antigravity' },
  { id: 'codex', glyph: 'codex', color: '#d7dbe2', label: 'Codex' },
  { id: 'devin', glyph: 'devin', color: '#cfd5df', label: 'Devin' },
];

const MP6_MODELS = [
  { name: 'Opus 5.5', target: 'claude-1', current: true, fav: true },
  { name: 'Sonnet 5.5', target: 'claude-1', fav: true },
  { name: 'Fable 5.2', target: 'claude-1' },
  { name: 'Haiku 5.5', target: 'claude-1' },
  { name: 'Opus 5.1', target: 'claude-1', group: 'Older models' },
  { name: 'Sonnet 4.6', target: 'claude-1', group: 'Older models' },
];

const MP6_FAVORITES = [
  { name: 'Opus 5.5', target: 'claude-1', current: true },
  { name: 'Sonnet 5.5', target: 'claude-1' },
  { name: 'Gemini 4 Neon', target: 'agy' },
  { name: 'GPT 5.5', target: 'codex' },
  { name: 'Opus 5.5', target: 'claude-2' },
];

const MP6_SEARCH = [
  { name: 'Opus 5.5', hl: [0, 1], target: 'claude-1', current: true, fav: true, account: 'Personal' },
  { name: 'Opus 5.5', hl: [0, 1], target: 'claude-2', account: 'Work' },
  { name: 'Claude Opus 5.5', hl: [7, 8], target: 'agy', account: 'Antigravity' },
  { name: 'Opus 5.1', hl: [0, 1], target: 'claude-1', account: 'Personal' },
];

const MP6_EFFORT = ['Low', 'Medium', 'High', 'Max'];
const MP6_MODES = [
  { name: 'YOLO', desc: 'Run tools and edits without asking' },
  { name: 'Plan', desc: 'Draft a plan before editing' },
  { name: 'Ask', desc: 'Confirm edits and commands' },
];

const mp6Svg = (path, size, color, { fill = 'none', width = 2 } = {}) =>
  `<svg viewBox="0 0 24 24" style="width:${size}px;height:${size}px;flex:none;display:block;fill:${fill};stroke:${color};stroke-width:${width};stroke-linecap:round;stroke-linejoin:round">${path}</svg>`;
const MP6_PATHS = {
  star: '<polygon points="12 2 15.09 8.26 22 9.27 17 14.14 18.18 21.02 12 17.77 5.82 21.02 7 14.14 2 9.27 8.91 8.26 12 2"/>',
  check: '<path d="M20 6 9 17l-5-5"/>',
  search: '<circle cx="11" cy="11" r="7"/><path d="m20 20-3.5-3.5"/>',
  gear: '<path d="M12.22 2h-.44a2 2 0 0 0-2 2v.18a2 2 0 0 1-1 1.73l-.43.25a2 2 0 0 1-2 0l-.15-.08a2 2 0 0 0-2.73.73l-.22.38a2 2 0 0 0 .73 2.73l.15.1a2 2 0 0 1 1 1.72v.51a2 2 0 0 1-1 1.74l-.15.09a2 2 0 0 0-.73 2.73l.22.38a2 2 0 0 0 2.73.73l.15-.08a2 2 0 0 1 2 0l.43.25a2 2 0 0 1 1 1.73V20a2 2 0 0 0 2 2h.44a2 2 0 0 0 2-2v-.18a2 2 0 0 1 1-1.73l.43-.25a2 2 0 0 1 2 0l.15.08a2 2 0 0 0 2.73-.73l.22-.39a2 2 0 0 0-.73-2.73l-.15-.08a2 2 0 0 1-1-1.74v-.5a2 2 0 0 1 1-1.74l.15-.09a2 2 0 0 0 .73-2.73l-.22-.38a2 2 0 0 0-2.73-.73l-.15.08a2 2 0 0 1-2 0l-.43-.25a2 2 0 0 1-1-1.73V4a2 2 0 0 0-2-2z"/><circle cx="12" cy="12" r="3"/>',
  chevronRight: '<path d="m9 18 6-6-6-6"/>',
  chevronDown: '<path d="m6 9 6 6 6-6"/>',
};

// A target's icon: a white glyph in a colored rounded square for a multi-account agent, or
// the agent's own logo.
const mp6Icon = (targetId, size) => {
  const target = MP6_TARGETS.find((t) => t.id === targetId);
  if (target.tile) {
    const glyph = Math.round(size * 0.68);
    return `<span style="width:${size}px;height:${size}px;border-radius:${Math.max(3, Math.round(size * 0.26))}px;background:${target.tile};color:#fff;display:inline-flex;align-items:center;justify-content:center;flex:none;font-size:${glyph}px">${MP6_GLYPHS[target.glyph]}</span>`;
  }
  return `<span style="width:${size}px;height:${size}px;color:${target.color};display:inline-flex;align-items:center;justify-content:center;flex:none;font-size:${size}px">${MP6_GLYPHS[target.glyph]}</span>`;
};

// Scales a spec's text (t) and boxes (b) for topic 6; other topics leave both at 1.
const mp6Scaled = (s) => {
  const t = (v) => +(v * s.textScale).toFixed(2);
  const b = (v) => +(v * s.boxScale).toFixed(2);
  return { t, b };
};

const mp6Keys = (s, text) => {
  const { t, b } = mp6Scaled(s);
  if (s.keys === 'none') return '';
  if (s.keys === 'plain') {
    return `<span style="flex:none;color:${MP6C.placeholder};font-size:${t(s.capFont)}px;letter-spacing:.02em">${text}</span>`;
  }
  return `<span style="flex:none;display:inline-flex;align-items:center;justify-content:center;height:${b(s.capH)}px;min-width:${b(s.capH + 5)}px;padding:0 ${b(5)}px;border-radius:${b(Math.min(6, s.capH / 3.4))}px;background:${MP6C.capBg};border:1px solid ${MP6C.capLine};color:${MP6C.muted};font-size:${t(s.capFont)}px;font-weight:500">${text}</span>`;
};

const mp6Check = (size, color) => mp6Svg(MP6_PATHS.check, size, color === 'accent' ? MP6C.accent : MP6C.text, { width: 2.2 });

const mp6Name = (name, hl) => {
  if (!hl) return name;
  const [from, to] = hl;
  return `${name.slice(0, from)}<b style="color:${MP6C.accent};font-weight:600">${name.slice(from, to + 1)}</b>${name.slice(to + 1)}`;
};

const mp6Row = (s, row, { selected = false, hover = false, index = 0, mode = 'agent' } = {}) => {
  const { t, b } = mp6Scaled(s);
  const bg = selected ? MP6C.hover : hover ? MP6C.hover : 'transparent';
  const showStar = row.fav || hover || mode === 'favorites';
  const star = showStar
    ? mp6Svg(MP6_PATHS.star, b(s.star), row.fav || mode === 'favorites' ? MP6C.warn : MP6C.muted, { fill: row.fav || mode === 'favorites' ? MP6C.warn : 'none', width: 1.8 })
    : `<span style="width:${b(s.star)}px;flex:none"></span>`;
  const keys = mode === 'favorites' ? mp6Keys(s, `⌘${index + 1}`) : '';
  const account = mode === 'search'
    ? `<span style="flex:none;color:${MP6C.muted};font-size:${t(s.accountFont)}px">${row.account}</span>` : '';
  return `<div style="height:${b(s.rowH)}px;padding:0 ${b(s.rowPx)}px;display:flex;align-items:center;gap:${b(s.rowGap)}px;border-radius:${b(s.rowRadius)}px;background:${bg};flex:none">
    ${mp6Icon(row.target, b(s.rowIcon))}
    <span style="display:flex;align-items:center;gap:${b(6)}px;min-width:0">
      <span style="overflow:hidden;white-space:nowrap;text-overflow:ellipsis;font-size:${t(s.nameFont)}px;font-weight:${row.current ? 500 : 400};color:${MP6C.text}">${mp6Name(row.name, row.hl)}</span>
      ${row.current ? mp6Check(b(s.check), s.checkColor) : ''}
    </span>
    <span style="flex:1"></span>${account}${star}${keys}
  </div>`;
};

const mp6Heading = (s, text) => {
  const { t, b } = mp6Scaled(s);
  return `<div style="height:${b(22)}px;padding:${b(4)}px ${b(s.rowPx)}px 0;display:flex;align-items:center;color:${MP6C.muted};font-size:${t(s.groupFont)}px;flex:none">${text}</div>`;
};

const mp6RailTile = (s, inner, active, working) => {
  const { b } = mp6Scaled(s);
  return `<div style="position:relative;width:${b(s.tile)}px;height:${b(s.tile)}px;border-radius:${b(s.tileRadius)}px;flex:none;display:flex;align-items:center;justify-content:center;background:${active ? MP6C.selected : 'transparent'}">
    ${inner}
    ${active ? `<i style="position:absolute;right:${b(2)}px;top:${b(s.tile * 0.2)}px;bottom:${b(s.tile * 0.2)}px;width:${b(2.5)}px;border-radius:9px;background:${MP6C.accent}"></i>` : ''}
    ${working ? `<i style="position:absolute;top:${b(4)}px;left:${b(4)}px;width:${b(6)}px;height:${b(6)}px;border-radius:50%;background:${MP6C.accent};box-shadow:0 0 0 1.5px ${MP6C.rail}"></i>` : ''}
  </div>`;
};

const mp6Rail = (s, tab) => {
  const { b } = mp6Scaled(s);
  const fav = mp6RailTile(s, mp6Svg(MP6_PATHS.star, b(s.favIcon), MP6C.text, { fill: MP6C.text, width: 1.8 }), tab === 'favorites');
  const targets = MP6_TARGETS.map((target) => mp6RailTile(s, mp6Icon(target.id, b(s.railIcon)), tab === target.id, target.working)).join('');
  return `<div style="width:${b(s.rail)}px;flex:none;display:flex;flex-direction:column;align-items:center;gap:${b(s.railGap)}px;padding:${b(5)}px ${b(4)}px ${b(6)}px;background:${MP6C.rail};border-right:1px solid ${MP6C.line}">
    ${fav}
    <i style="width:${b(s.tile * 0.72)}px;height:1px;margin:${b(3)}px 0;background:${MP6C.line};flex:none"></i>
    ${targets}
    <span style="flex:1"></span>
    <div style="width:${b(s.gear)}px;height:${b(s.gear)}px;display:flex;align-items:center;justify-content:center;flex:none">${mp6Svg(MP6_PATHS.gear, b(s.gearIcon), MP6C.muted, { width: 1.8 })}</div>
  </div>`;
};

const mp6Search = (s, query) => {
  const { t, b } = mp6Scaled(s);
  const text = query
    ? `<span style="color:${MP6C.text}">${query}</span><i style="display:inline-block;width:1px;height:${t(s.searchFont) + 2}px;background:${MP6C.text};vertical-align:middle;margin-left:1px"></i>`
    : `<i style="display:inline-block;width:1px;height:${t(s.searchFont) + 2}px;background:${MP6C.text};vertical-align:middle;margin-right:1px"></i><span style="color:${MP6C.placeholder}">Search models…</span>`;
  return `<div style="height:${b(s.header)}px;padding:0 ${b(s.headerPx)}px;display:flex;flex:none">
    <div style="flex:1;min-width:0;display:flex;align-items:center;gap:${b(8)}px;border-bottom:${s.underline}px solid ${s.underlineColor === 'line' ? MP6C.line : MP6C.accent}">
      ${mp6Svg(MP6_PATHS.search, b(s.searchIcon), MP6C.muted)}
      <span style="font-size:${t(s.searchFont)}px;white-space:nowrap;overflow:hidden">${text}</span>
    </div>
  </div>`;
};

const mp6OptionRow = (s, label, value, { open = false } = {}) => {
  const { t, b } = mp6Scaled(s);
  const bg = open ? MP6C.selected : 'transparent';
  const chevron = mp6Svg(MP6_PATHS.chevronRight, b(s.chevron), MP6C.muted);
  if (s.options === 'one') {
    return `<div style="height:${b(s.effortH)}px;padding:0 ${b(s.rowPx)}px;display:flex;align-items:center;gap:${b(6)}px;border-radius:${b(s.effortRadius)}px;background:${bg};flex:none">
      <span style="flex:1;color:${MP6C.muted};font-size:${t(s.optionValueFont)}px">${label}</span>
      <span style="color:${MP6C.text};font-size:${t(s.optionValueFont)}px">${value}</span>${chevron}
    </div>`;
  }
  return `<div style="padding:${b(s.optionPy)}px ${b(s.rowPx)}px;display:flex;align-items:center;gap:${b(8)}px;border-radius:${b(s.effortRadius)}px;background:${bg};flex:none">
    <span style="flex:1;display:flex;flex-direction:column;gap:1px;min-width:0">
      <span style="color:${MP6C.muted};font-size:${t(s.optionLabelFont)}px;line-height:1.3">${label}</span>
      <span style="color:${MP6C.text};font-size:${t(s.optionValueFont)}px;line-height:1.3">${value}</span>
    </span>${chevron}
  </div>`;
};

const mp6SwitchRow = (s, label) => {
  const { t, b } = mp6Scaled(s);
  const track = `<span style="width:${b(s.switchW)}px;height:${b(s.switchH)}px;border-radius:99px;background:rgba(255,255,255,.16);padding:2px;display:inline-flex;align-items:center;flex:none"><i style="width:${b(s.switchH) - 4}px;height:${b(s.switchH) - 4}px;border-radius:50%;background:#fff;display:block"></i></span>`;
  if (s.options === 'one') {
    return `<div style="height:${b(s.effortH)}px;padding:0 ${b(s.rowPx)}px;display:flex;align-items:center;gap:${b(6)}px;flex:none">
      <span style="flex:1;color:${MP6C.muted};font-size:${t(s.optionValueFont)}px">${label}</span>${track}
    </div>`;
  }
  return `<div style="padding:${b(s.optionPy)}px ${b(s.rowPx)}px;display:flex;align-items:center;gap:${b(8)}px;flex:none">
    <span style="flex:1;display:flex;flex-direction:column;gap:1px">
      <span style="color:${MP6C.muted};font-size:${t(s.optionLabelFont)}px;line-height:1.3">${label}</span>
      <span style="color:${MP6C.text};font-size:${t(s.optionValueFont)}px;line-height:1.3">Off</span>
    </span>${track}
  </div>`;
};

const mp6Right = (s, { modelName = 'Opus 5.5', effort = 'High', noEffort = false, modeOpen = false } = {}) => {
  const { t, b } = mp6Scaled(s);
  const levels = noEffort
    ? `<div style="height:${b(s.effortH + 2)}px;padding:0 ${b(s.rowPx)}px;display:flex;align-items:center;color:${MP6C.muted};font-size:${t(s.effortFont)}px">No effort levels</div>`
    : MP6_EFFORT.map((level) => {
      const active = level === effort;
      return `<div style="height:${b(s.effortH)}px;padding:0 ${b(s.rowPx)}px;display:flex;align-items:center;justify-content:space-between;border-radius:${b(s.effortRadius)}px;background:${active ? MP6C.selected : 'transparent'};flex:none">
        <span style="font-size:${t(s.effortFont)}px;color:${active ? MP6C.text : MP6C.muted};font-weight:${active ? 500 : 400}">${level}</span>
        ${active && s.effortCheck ? mp6Check(b(s.effortCheck), s.effortCheckColor) : ''}
      </div>`;
    }).join('');
  return `<div style="width:${b(s.right)}px;flex:none;display:flex;flex-direction:column;background:${MP6C.right};border-left:1px solid ${MP6C.line}">
    <div style="height:${b(s.header)}px;padding:0 ${b(s.headerPx)}px;display:flex;flex:none">
      <div style="flex:1;min-width:0;display:flex;align-items:center;justify-content:space-between;gap:${b(8)}px;border-bottom:1px solid ${MP6C.line}">
        <span style="color:${MP6C.muted};font-size:${t(s.headingFont)}px">${noEffort ? 'Effort' : 'Thinking'}</span>
        <span style="color:${MP6C.muted};font-size:${t(s.headingModelFont)}px;white-space:nowrap;overflow:hidden;text-overflow:ellipsis">${modelName}</span>
      </div>
    </div>
    <div style="flex:1;min-height:0;overflow:hidden;padding:${b(s.listPad)}px;display:flex;flex-direction:column;gap:${b(s.listGap)}px">
      ${levels}
      <i style="height:1px;margin:${b(5)}px ${b(4)}px;background:${MP6C.line};flex:none"></i>
      ${mp6OptionRow(s, 'Mode', 'YOLO', { open: modeOpen })}
      ${mp6OptionRow(s, 'Speed', 'Standard')}
      ${mp6SwitchRow(s, 'Ultracode')}
    </div>
  </div>`;
};

// The Mode flyout, beside the Mode row.
const mp6Flyout = (s) => {
  const { t, b } = mp6Scaled(s);
  const rows = MP6_MODES.map((mode, index) => {
    const active = index === 0;
    return `<div style="padding:${b(s.flyPy)}px ${b(8)}px;display:flex;align-items:center;gap:${b(8)}px;border-radius:${b(s.effortRadius)}px;background:${active ? MP6C.selected : 'transparent'}">
      <span style="flex:1;display:flex;flex-direction:column;gap:1px;min-width:0">
        <span style="font-size:${t(s.flyNameFont)}px;color:${MP6C.text};font-weight:${active ? 500 : 400};line-height:1.3">${mode.name}</span>
        <span style="font-size:${t(s.flyDescFont)}px;color:${MP6C.muted};line-height:1.3">${mode.desc}</span>
      </span>
      ${active ? mp6Check(b(s.check), 'accent') : ''}
    </div>`;
  }).join('');
  return `<div style="width:${b(s.flyW)}px;background:${MP6C.card};border-radius:${b(s.flyRadius)}px;box-shadow:${MP6C.shadow};padding:${b(5)}px;display:flex;flex-direction:column;gap:${b(2)}px">
    <div style="padding:${b(4)}px ${b(8)}px ${b(3)}px;color:${MP6C.muted};font-size:${t(s.flyTitleFont)}px;font-weight:600">Agent Mode</div>
    ${rows}
  </div>`;
};

// The picker card. view: 'agent' (Claude Personal's models), 'favorites', 'search'.
const mp6Card = (s, { view = 'agent', hoverIndex = 1, flyout = false, noEffort = false } = {}) => {
  const { t, b } = mp6Scaled(s);
  let rows = '';
  let tab = 'claude-1';
  if (view === 'favorites') {
    tab = 'favorites';
    rows = MP6_FAVORITES.map((row, index) => mp6Row(s, row, { index, mode: 'favorites', selected: index === 0, hover: index === hoverIndex })).join('');
  } else if (view === 'search') {
    tab = null;
    rows = MP6_SEARCH.map((row, index) => mp6Row(s, row, { index, mode: 'search', selected: index === 0 })).join('');
  } else {
    let heading = null;
    rows = MP6_MODELS.map((row, index) => {
      let out = '';
      if (row.group && row.group !== heading) {
        heading = row.group;
        out += mp6Heading(s, row.group);
      }
      return out + mp6Row(s, row, { index, selected: index === 0, hover: index === hoverIndex });
    }).join('');
  }
  const card = `<div style="position:relative;width:${b(s.w)}px;height:${b(s.h)}px;border-radius:${b(s.radius)}px;background:${MP6C.card};box-shadow:${MP6C.shadow};display:flex;overflow:hidden;font-family:'IBM Plex Sans',-apple-system,sans-serif;line-height:1.35;color:${MP6C.text}">
    ${mp6Rail(s, tab)}
    <div style="flex:1;min-width:0;display:flex;flex-direction:column">
      ${mp6Search(s, view === 'search' ? 'op' : '')}
      <div style="flex:1;min-height:0;overflow:hidden;padding:${b(s.listPad)}px;display:flex;flex-direction:column;gap:${b(s.listGap)}px">${rows}</div>
    </div>
    ${mp6Right(s, { modeOpen: flyout, noEffort, modelName: noEffort ? 'Haiku 5.5' : 'Opus 5.5' })}
  </div>`;
  if (!flyout) return card;
  // The flyout sits 14 px right of the Mode row, which ends the column's padding short of the card.
  const modeTop = b(s.header) + b(s.listPad) + MP6_EFFORT.length * (b(s.effortH) + b(s.listGap)) + b(11) - b(6);
  return `<div style="position:relative;display:inline-block">${card}<div style="position:absolute;top:${modeTop}px;left:${b(s.w) - b(s.listPad) + b(14)}px">${mp6Flyout(s)}</div></div>`;
};

// The composer's footer under the picker: the who-answers chip at its real 12 px.
const mp6Composer = (w) => `<div style="width:${w}px;border-radius:14px;background:#272b33;box-shadow:0 0 0 1px rgba(255,255,255,.08);padding:12px 12px 10px;font-family:'IBM Plex Sans',-apple-system,sans-serif">
  <div style="color:${MP6C.placeholder};font-size:14px;margin-bottom:12px">Ask anything…</div>
  <div style="display:flex;align-items:center;gap:8px">
    <span style="height:28px;padding:0 8px;display:inline-flex;align-items:center;gap:6px;border-radius:8px;background:rgba(255,255,255,.1);border:1px solid ${MP6C.line};font-size:12px;color:${MP6C.text}">${mp6Icon('claude-1', 12)}Opus 5.5 High${mp6Svg(MP6_PATHS.chevronDown, 12, MP6C.muted)}</span>
    <span style="flex:1"></span>
    <span style="width:28px;height:28px;border-radius:50%;background:${MP6C.text};display:inline-flex;align-items:center;justify-content:center">${mp6Svg('<path d="M12 19V5"/><path d="m5 12 7-7 7 7"/>', 14, '#191b1f', { width: 2.4 })}</span>
  </div>
</div>`;

// A labeled column of mocks on the app's canvas.
const mp6Stage = (items, { w, h, gap = 28, note = '' }) => {
  const cols = items.map(([html, caption]) => `<div style="display:flex;flex-direction:column;gap:10px;align-items:flex-start">
      <div style="font:500 12px 'IBM Plex Sans',sans-serif;color:${MP6C.muted}">${caption}</div>${html}</div>`).join('');
  return `<div class="m" style="width:${w}px;height:${h}px;background:${MP6C.canvas};padding:22px 24px;display:flex;flex-direction:column;gap:14px">
    <div style="display:flex;gap:${gap}px;align-items:flex-start">${cols}</div>
    ${note ? `<div style="font:12px 'IBM Plex Sans',sans-serif;color:${MP6C.muted}">${note}</div>` : ''}
  </div>`;
};

// The card's size in a caption.
const mp6Size = (s) => `${Math.round(s.w * s.boxScale)} × ${Math.round(s.h * s.boxScale)} px`;

// One option's standard mock: its picker on a model list with Mode's flyout open, and on Search.
const mp6Pair = (s, { note = '', second = 'search' } = {}) => {
  const { b } = mp6Scaled(s);
  const first = mp6Card(s, { flyout: true });
  const other = second === 'favorites' ? mp6Card(s, { view: 'favorites' }) : mp6Card(s, { view: 'search' });
  const w = b(s.w) + b(s.flyW) + b(14) + 24 + b(s.w) + 48;
  const h = b(s.h) + 22 + 44 + 60 + (note ? 24 : 0);
  return mp6Stage(
    [[first, `${s.label} · ${mp6Size(s)} · Mode flyout open`],
      [`<div style="margin-left:${b(s.flyW) + b(14) + 24}px">${other}</div>`, second === 'favorites' ? 'Favorites' : 'Search “op”']],
    { w, h, gap: 0, note },
  );
};
