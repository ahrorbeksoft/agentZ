// Model Picker Round 7: the right column's one-line rows with a long value, and the Mode
// flyout's descriptions. Built on round 6's mock (a copy of ../model-picker-6/mock-model-picker-6.js,
// loaded first) at the sizes the app has now (round 6, every topic B). All names start mp7.

// The picker as built: round 6's 1 B text, 2 B boxes, 3 B one-line rows, 4 B corners, 5 B checks.
const MP7 = mp6({
  label: 'Today',
  nameFont: 12, searchFont: 12, effortFont: 12, optionValueFont: 12, optionLabelFont: 11,
  headingFont: 12, headingModelFont: 11, capFont: 11, groupFont: 11, accountFont: 11,
  flyTitleFont: 11, flyNameFont: 12, flyDescFont: 11, check: 12, effortCheck: 12,
  w: 496, h: 316, rail: 40, tile: 32, tileRadius: 7, railIcon: 16, favIcon: 14, gear: 28,
  gearIcon: 14, railGap: 2, header: 36, headerPx: 10, listPad: 6, listGap: 1, rowH: 28,
  rowPx: 8, rowGap: 8, rowRadius: 7, rowIcon: 16, star: 12, capH: 18, right: 176, effortH: 28,
  optionPy: 5, flyW: 188, options: 'one', radius: 10, flyRadius: 10, effortRadius: 7,
  checkColor: 'accent', effortCheckColor: 'accent', keys: 'plain', underline: 1,
  underlineColor: 'line',
});

const MP7_SETS = {
  claude: {
    agent: 'Claude Agent', model: 'Opus 5.5',
    modes: [
      { name: 'Manual', desc: 'Always ask before making changes' },
      { name: 'Accept edits', desc: 'Automatically accept all file edits' },
      { name: 'Plan', desc: 'Create a plan before making changes' },
      { name: 'Auto', desc: 'Claude handles permission decisions' },
      { name: 'Bypass permissions', desc: 'Accepts all permissions' },
    ],
  },
  agy: {
    agent: 'Antigravity', model: 'Gemini 4 Neon',
    modes: [
      { name: 'Default', desc: 'Ask before edits and commands, per your permission settings.' },
      { name: 'Accept edits', desc: 'Approve file edits in the workspace without asking.' },
      { name: 'Auto', desc: 'Approve edits and safe commands; ask before irreversible actions.' },
      { name: 'Plan', desc: 'Plan carefully before executing a task.' },
      { name: 'YOLO', desc: 'Auto-approve all tools' },
    ],
  },
};

// The three right columns every topic-1 option is shown with.
const MP7_CASES = [
  { set: 'claude', mode: 'Bypass permissions' },
  { set: 'claude', mode: 'Accept edits' },
  { set: 'agy', mode: 'YOLO' },
];

const MP7_ICONS = {
  lock: '<rect x="4" y="11" width="16" height="10" rx="2"/><path d="M8 11V7a4 4 0 0 1 8 0v4"/>',
  gauge: '<path d="m12 14 4-4"/><path d="M3.34 19a10 10 0 1 1 17.32 0"/>',
  sparkle: '<path d="M12 3l1.9 5.1L19 10l-5.1 1.9L12 17l-1.9-5.1L5 10l5.1-1.9z"/>',
};

const MP7_FONT = "'IBM Plex Sans',-apple-system,sans-serif";
const mp7Trunc = 'overflow:hidden;white-space:nowrap;text-overflow:ellipsis';

// GPUI's Tooltip::text: a small elevated card under the cursor.
const mp7Tooltip = (text, style = '') => `<div style="position:absolute;z-index:5;${style};max-width:240px;padding:5px 8px;border-radius:7px;background:${MP6C.card};box-shadow:${MP6C.shadow};color:${MP6C.text};font:12px/1.35 ${MP7_FONT};white-space:${style.includes('nowrap') ? 'nowrap' : 'normal'}">${text}</div>`;

const mp7Chevron = (s) => mp6Svg(MP6_PATHS.chevronRight, s.chevron, MP6C.muted);

const mp7Track = (s) => `<span style="width:${s.switchW}px;height:${s.switchH}px;border-radius:99px;background:rgba(255,255,255,.16);padding:2px;display:inline-flex;align-items:center;flex:none"><i style="width:${s.switchH - 4}px;height:${s.switchH - 4}px;border-radius:50%;background:#fff;display:block"></i></span>`;

// A heading over a group, as the model list's "Older models" (22 px, 11 px muted).
const mp7Heading = (s, text) => `<div style="height:22px;padding:4px ${s.rowPx}px 0;display:flex;align-items:center;color:${MP6C.muted};font-size:11px;flex:none">${text}</div>`;

// One Mode or Speed row in a style:
//   now     today's row: the label is flex 1 1 0 and the value keeps its width, so the label
//           gets only what's left
//   label   the label keeps its width and the value truncates (A, E)
//   wrap    one line while it fits, label over value when it doesn't (B)
//   icon    an icon in place of the label (C)
//   heading a heading above, the value alone in the row (D)
//   short   the label keeps its width, the value at 11 px (F)
const mp7OptionRow = (s, style, label, value, { open = false, icon = 'lock', tooltip = '' } = {}) => {
  const bg = open ? MP6C.selected : 'transparent';
  const box = (inner, extra = '') => `<div style="position:relative;height:${s.effortH}px;padding:0 ${s.rowPx}px;display:flex;align-items:center;gap:6px;border-radius:${s.effortRadius}px;background:${bg};flex:none;${extra}">${inner}${tooltip}</div>`;
  const muted = `color:${MP6C.muted};font-size:12px`;
  const text = `color:${MP6C.text};font-size:12px`;
  if (style === 'now') {
    return box(`<span style="flex:1 1 0%;min-width:0;${muted};${mp7Trunc}">${label}</span>
      <span style="min-width:0;${text};${mp7Trunc}">${value}</span>${mp7Chevron(s)}`);
  }
  if (style === 'label' || style === 'short') {
    const size = style === 'short' ? 11 : 12;
    return box(`<span style="flex:none;${muted}">${label}</span>
      <span style="flex:1;min-width:0;text-align:right;color:${MP6C.text};font-size:${size}px;${mp7Trunc}">${value}</span>${mp7Chevron(s)}`);
  }
  if (style === 'wrap') {
    // The app would measure; the mock wraps what can't fit beside "Mode" in the column.
    if (label.length + value.length <= 16) return mp7OptionRow(s, 'label', label, value, { open, tooltip });
    return `<div style="position:relative;padding:5px ${s.rowPx}px;display:flex;align-items:center;gap:6px;border-radius:${s.effortRadius}px;background:${bg};flex:none">
      <span style="flex:1;min-width:0;display:flex;flex-direction:column;gap:1px">
        <span style="color:${MP6C.muted};font-size:11px;line-height:1.3">${label}</span>
        <span style="${text};line-height:1.3;${mp7Trunc}">${value}</span>
      </span>${mp7Chevron(s)}${tooltip}
    </div>`;
  }
  if (style === 'icon') {
    return box(`${mp6Svg(MP7_ICONS[icon], 12, MP6C.muted, { width: 2 })}
      <span style="flex:1;min-width:0;${text};${mp7Trunc}">${value}</span>${mp7Chevron(s)}`);
  }
  if (style === 'heading') {
    return mp7Heading(s, label) + box(`<span style="flex:1;min-width:0;${text};${mp7Trunc}">${value}</span>${mp7Chevron(s)}`);
  }
  throw new Error(`unknown style ${style}`);
};

const mp7SwitchRow = (s, style, label) => {
  const lead = style === 'icon'
    ? `${mp6Svg(MP7_ICONS.sparkle, 12, MP6C.muted, { width: 2 })}<span style="flex:1;min-width:0;color:${MP6C.text};font-size:12px">${label}</span>`
    : `<span style="flex:1;min-width:0;color:${MP6C.muted};font-size:12px;${mp7Trunc}">${label}</span>`;
  return `<div style="height:${s.effortH}px;padding:0 ${s.rowPx}px;display:flex;align-items:center;gap:6px;flex:none">${lead}${mp7Track(s)}</div>`;
};

const mp7Effort = (s) => MP6_EFFORT.map((level) => {
  const active = level === 'High';
  return `<div style="height:${s.effortH}px;padding:0 ${s.rowPx}px;display:flex;align-items:center;justify-content:space-between;border-radius:${s.effortRadius}px;background:${active ? MP6C.selected : 'transparent'};flex:none">
    <span style="font-size:12px;color:${active ? MP6C.text : MP6C.muted};font-weight:${active ? 500 : 400}">${level}</span>
    ${active ? mp6Check(12, 'accent') : ''}
  </div>`;
}).join('');

// The right column with a case's mode, in a row style.
const mp7Right = (s, style, item, { open = false, tooltip = '', width = s.right } = {}) => {
  const set = MP7_SETS[item.set];
  return `<div style="width:${width}px;height:${s.h}px;flex:none;display:flex;flex-direction:column;background:${MP6C.right};border-left:1px solid ${MP6C.line}">
    <div style="height:${s.header}px;padding:0 ${s.headerPx}px;display:flex;flex:none">
      <div style="flex:1;min-width:0;display:flex;align-items:center;justify-content:space-between;gap:8px;border-bottom:1px solid ${MP6C.line}">
        <span style="color:${MP6C.muted};font-size:12px">Thinking</span>
        <span style="color:${MP6C.muted};font-size:11px;${mp7Trunc}">${set.model}</span>
      </div>
    </div>
    <div style="flex:1;min-height:0;overflow:visible;padding:${s.listPad}px;display:flex;flex-direction:column;gap:${s.listGap}px">
      ${mp7Effort(s)}
      <i style="height:1px;margin:5px 4px;background:${MP6C.line};flex:none"></i>
      ${mp7OptionRow(s, style, 'Mode', item.mode, { open, icon: 'lock', tooltip })}
      ${mp7OptionRow(s, style, 'Speed', 'Standard', { icon: 'gauge' })}
      ${mp7SwitchRow(s, style, 'Ultracode')}
    </div>
  </div>`;
};

// The right column alone, cut from the card's right edge.
const mp7Column = (s, style, item, opts = {}) => `<div style="position:relative;display:flex;border-radius:0 ${s.radius}px ${s.radius}px 0;background:${MP6C.card};box-shadow:${MP6C.shadow};font-family:${MP7_FONT};line-height:1.35;color:${MP6C.text}">${mp7Right(s, style, item, opts)}</div>`;

// Topic 1's mock: Bypass permissions, Accept edits and YOLO side by side.
const mp7ModeMock = (style, { note = '', width = MP7.right, tooltipOn = -1, tooltip = '' } = {}) => {
  const items = MP7_CASES.map((item, index) => {
    const tip = index === tooltipOn ? mp7Tooltip(tooltip || item.mode, 'top:32px;left:24px;nowrap') : '';
    return [mp7Column(MP7, style, item, { width, tooltip: tip }), `${MP7_SETS[item.set].agent} · ${item.mode}`];
  });
  return mp6Stage(items, { w: 3 * width + 2 * 28 + 48, h: MP7.h + 22 + 44 + 14 + (note ? 24 : 0), note });
};

// The whole card with a row style, for options that change the card's columns.
const mp7Card = (style, item, { right = MP7.right } = {}) => {
  const s = MP7;
  const rows = MP6_MODELS.slice(0, 4).map((row, index) => mp6Row(s, row, { index, selected: index === 0, hover: index === 1 })).join('');
  return `<div style="position:relative;width:${s.w}px;height:${s.h}px;border-radius:${s.radius}px;background:${MP6C.card};box-shadow:${MP6C.shadow};display:flex;overflow:hidden;font-family:${MP7_FONT};line-height:1.35;color:${MP6C.text}">
    ${mp6Rail(s, 'claude-1')}
    <div style="flex:1;min-width:0;display:flex;flex-direction:column">
      ${mp6Search(s, '')}
      <div style="flex:1;min-height:0;overflow:hidden;padding:${s.listPad}px;display:flex;flex-direction:column;gap:${s.listGap}px">${rows}</div>
    </div>
    ${mp7Right(s, style, item, { width: right })}
  </div>`;
};

// The Mode flyout. A spec's fields:
//   w, py, gap        width, a choice's vertical padding, the space between name and text
//   nameLh, descLh    line heights (today both are GPUI's default 1.618)
//   descFont, descColor
//   desc              'all' | 'line' (one line, truncated) | 'chosen' (only the chosen one's)
//                     | 'none' (names only)
const MP7_FLY_NOW = {
  w: 188, py: 6, gap: 1, nameLh: 1.618, descLh: 1.618, descFont: 11, descColor: MP6C.muted,
  desc: 'all', title: 'Agent Mode',
};
const mp7Fly = (over) => Object.assign({}, MP7_FLY_NOW, over);

const mp7Flyout = (f, setKey, { current, hover = -1, tooltip = '', aside = false } = {}) => {
  const set = MP7_SETS[setKey];
  const rows = set.modes.map((mode, index) => {
    const chosen = mode.name === current;
    const hovered = index === hover;
    const showDesc = f.desc === 'all' || f.desc === 'line' || (f.desc === 'chosen' && chosen);
    const desc = showDesc
      ? `<span style="font-size:${f.descFont}px;line-height:${f.descLh};color:${f.descColor};${f.desc === 'line' ? mp7Trunc : ''}">${mode.desc}</span>`
      : '';
    const tip = hovered && tooltip ? mp7Tooltip(mode.desc, `top:${f.desc === 'line' ? 40 : 30}px;left:24px;width:200px`) : '';
    return `<div style="position:relative;padding:${f.py}px 8px;display:flex;align-items:center;gap:8px;border-radius:7px;background:${chosen ? MP6C.selected : hovered ? MP6C.hover : 'transparent'}">
      <span style="flex:1;display:flex;flex-direction:column;gap:${f.gap}px;min-width:0">
        <span style="font-size:12px;line-height:${f.nameLh};color:${MP6C.text};font-weight:${chosen ? 500 : 400};${mp7Trunc}">${mode.name}</span>
        ${desc}
      </span>
      ${chosen ? mp6Check(12, 'accent') : ''}${tip}
    </div>`;
  }).join('');
  const card = `<div style="position:relative;width:${f.w}px;background:${MP6C.card};border-radius:10px;box-shadow:${MP6C.shadow};padding:5px;display:flex;flex-direction:column;gap:2px;font-family:${MP7_FONT};color:${MP6C.text};flex:none">
    <div style="padding:4px 8px 3px;color:${MP6C.muted};font-size:11px;line-height:1.618;font-weight:600">${f.title}</div>
    ${rows}
  </div>`;
  if (!aside || hover < 0) return card;
  // Zed's documentation aside: a second card beside the menu, level with the hovered choice.
  const top = 5 + 25 + hover * (12 * f.nameLh + 2 * f.py + 2);
  return `<div style="display:flex;align-items:flex-start;gap:4px">${card}<div style="margin-top:${top}px;width:200px;padding:7px 10px;border-radius:8px;background:${MP6C.card};box-shadow:${MP6C.shadow};font:12px/1.4 ${MP7_FONT};color:${MP6C.text}">${set.modes[hover].desc}</div></div>`;
};

// Topic 2's mock: Claude's column with its flyout open beside the Mode row, and
// Antigravity's flyout on its own.
const mp7FlyMock = (f, { note = '', hover = -1, tooltip = false, aside = false } = {}) => {
  const s = MP7;
  const modeTop = s.header + s.listPad + MP6_EFFORT.length * (s.effortH + s.listGap) + 11 - 6;
  const claude = mp7Flyout(f, 'claude', { current: 'Bypass permissions', hover, tooltip, aside });
  const agy = mp7Flyout(f, 'agy', { current: 'Default', hover, tooltip, aside });
  const column = mp7Column(s, 'label', { set: 'claude', mode: 'Bypass permissions' }, { open: true });
  const first = `<div style="position:relative;display:flex;align-items:flex-start;gap:14px">${column}<div style="margin-top:${modeTop}px">${claude}</div></div>`;
  const flyAndAside = f.w + (aside ? 204 : 0);
  const w = s.right + 14 + flyAndAside + 40 + flyAndAside + 48 + (tooltip ? 60 : 0);
  return mp6Stage([[first, 'Claude Agent · Bypass permissions'], [agy, 'Antigravity · Default, on its own']],
    { w, h: modeTop + 330 + (note ? 24 : 0), gap: 40, note });
};
