// Usage sheet, round 3: the Limits tab as usage_view.rs, usage_view/rows.rs, usage_timeline.rs
// and sheet_header.rs draw it today, at the default text size (14 px text, 16 px rem) in
// Neutral Dark with the emerald accent (your theme; index.html sets mock.css's colors to it),
// with every size the topics vary given as a spec. Loaded after board/mock.js; names start
// with u3.

Object.assign(ICONS, {
  rotate: '<path d="M21 12a9 9 0 1 1-9-9c2.52 0 4.93 1 6.74 2.74L21 8"/><path d="M21 3v5h-5"/>',
  flame: '<path d="M8.5 14.5A2.5 2.5 0 0 0 11 12c0-1.38-.5-2-1-3-1.072-2.143-.224-4.054 2-6 .5 2.5 2 4.9 4 6.5 2 1.6 3 3.5 3 5.5a7 7 0 1 1-14 0c0-1.153.433-2.294 1-3a2.5 2.5 0 0 0 2.5 2.5z"/>',
});

// Today's sizes, from the code (px at the default text size). Every option is this with some
// of it changed.
const U3_TODAY = {
  // sheet_header.rs: 56 px, pl 22 pr 14, "Usage" LabelSize::Large semibold, crumbs and tabs 12.
  head: { h: 56, pl: 22, title: 16, titleW: 600, crumb: 12 },
  // usage_view.rs: the scrolling body, px 26 py 24, cards 20 apart, 960 px at most.
  body: { px: 26, py: 24, gap: 20 },
  // A card: rounded 14, panel background, the soft shadow.
  card: { radius: 14 },
  // rows.rs render_agent: px 20 py 16, gap 12; a 28 px tile (rounded 8) with a 14 px logo;
  // the name render_section_title (16 semibold), the count render_row_description (12);
  // pooled figures HeadlineSize::Large (20.3 semibold) over a 12 px label, 22 apart; the ↻ a
  // 28 px ButtonSize::Medium with a 14 px icon, last.
  agent: {
    px: 20, py: 16, gap: 12, tile: 28, tileRadius: 8, icon: 14, name: 16, nameW: 600, count: 12,
    fig: 20.3, figLabel: 12, figGap: 22, refresh: 'end', refreshBox: 28, refreshIcon: 14,
  },
  // rows.rs render_row: px 20 py 16, gap 18; the account column 242 wide, a 32 px avatar 11
  // from the name (render_row_title, 14 medium), the plan and machines 12.
  row: { px: 20, py: 16, gap: 18, accountW: 242, avatar: 32, avatarGap: 11, name: 14, nameW: 500, detail: 12, tagIcon: 12 },
  // rows.rs render_window_card: px 14 py 12, 9 between lines, rounded 11, the editor's
  // background; the window's name 14 medium muted, "38% left" HeadlineSize::Small (16
  // semibold), the bar 12, the pace and reset 12; cards 12 apart.
  meter: {
    style: 'card', px: 14, py: 12, gap: 9, radius: 11, between: 12, label: 14, labelW: 500,
    value: 16, valueW: 600, bar: 12, foot: 12, usedUp: 12,
  },
  // usage_timeline.rs: head px 20 py 16 (16 semibold title, 12 range), the lanes' column 244
  // wide and inset 12 (px_3), the axis 10 (weekday muted, date placeholder), group rows 12
  // muted with a 12 px icon (pt 7 pb 5), 56 px lanes with a 20 px avatar, 14 medium names and
  // 12 details, bars 26 tall 15 from the top with 12 semibold labels, "resets …" and the idle
  // lane 10, the legend inset 14 at 12.
  tl: {
    headPx: 20, headPy: 16, title: 16, titleW: 600, range: 12, toggle: 12, col: 244, inset: 12,
    legendInset: 14, axis: 10, axisPy: 4, group: 12, groupW: 400, groupIcon: 12, groupPt: 7,
    groupPb: 5, lane: 56, avatar: 20, name: 14, nameW: 500, detail: 12, barTop: 15, barH: 26,
    barRadius: 8, barLabel: 12, next: 10, legend: 12,
  },
  // usage_view.rs render_status_line: px 18 py 8, 12.
  status: { px: 18, size: 12 },
};

const u3Merge = (base, over) => {
  const out = Array.isArray(base) ? base.slice() : Object.assign({}, base);
  for (const [k, v] of Object.entries(over || {})) {
    out[k] = v && typeof v === 'object' && !Array.isArray(v) && base[k] && typeof base[k] === 'object' ? u3Merge(base[k], v) : v;
  }
  return out;
};
const u3Spec = (...overs) => overs.reduce((spec, over) => u3Merge(spec, over), U3_TODAY);

// The accounts of the render of today (usage_view/tests render: two machines, three agents).
const U3_AGENTS = [
  { id: 'antigravity', name: 'Antigravity', logo: 'A', logoColor: '#5b87bf', figs: [['66%', '5-hour · Gemini Models', 'ok'], ['48%', 'Weekly · Gemini Models', 'warn'], ['29%', '5-hour · Claude and GPT models', 'ok'], ['12%', 'Weekly · Claude and GPT models', 'warn']], accounts: [
    { name: 'Google', color: '#9333ea', detail: 'AI Pro · dana@gmail.com', machines: ['This Mac'], windows: [
      { label: '5-hour · Gemini Models', left: 66, tone: 'ok', pace: 'On pace', reset: 'resets in 1h 59m' },
      { label: 'Weekly · Gemini Models', left: 48, tone: 'warn', pace: 'Runs out in 2d 14h', reset: 'resets in 4d 3h' },
      { label: '5-hour · Claude and GPT models', left: 29, tone: 'ok', pace: 'On pace', reset: 'resets in 59m' },
      { label: 'Weekly · Claude and GPT models', left: 12, tone: 'warn', pace: 'Runs out in 2h 27m', reset: 'resets in 6d 5h' },
    ], lane: { window: 'Weekly', left: 48, tone: 'warn', from: -68, to: 100, label: '48% left · resets in 4d 3h', next: 'resets Dec 24, 02:49' } },
  ] },
  { id: 'claude', name: 'Claude Agent', logo: '✳', logoColor: '#d97757', figs: [['19%', 'Session', 'warn'], ['44%', 'Weekly', 'warn'], ['93%', 'Fable', 'ok']], accounts: [
    { name: 'Work', color: '#2563eb', detail: 'Max 20x · dana@work.dev', machines: ['This Mac', 'devbox1'], windows: [
      { label: 'Session', left: 38, tone: 'warn', pace: 'Runs out in 1h 38m', reset: 'resets in 2h 19m' },
      { label: 'Weekly', left: 28, tone: 'warn', pace: 'Runs out in 1d 21h', reset: 'resets in 2d 3h' },
      { label: 'Fable', left: 93, tone: 'ok', pace: 'On pace', reset: 'resets in 2d 3h' },
    ], lane: { window: 'Weekly', left: 28, tone: 'warn', from: -116, to: 52, label: '28% left · resets in 2d 3h', next: 'resets Dec 22, 02:49' } },
    { name: 'Personal', color: '#16a34a', detail: 'Pro · dana@example.com', machines: ['This Mac'], windows: [
      { label: 'Session', left: 0, tone: 'err', pace: 'Empty until reset', reset: 'resets in 1h 29m' },
      { label: 'Weekly', left: 59, tone: 'warn', pace: 'Runs out in 2d 6h', reset: 'resets in 5d 9h' },
    ], lane: { window: 'Weekly', left: 59, tone: 'warn', from: -38, to: 130, label: '59% left · resets in 5d 9h', next: '' } },
  ] },
  { id: 'codex', name: 'Codex', logo: '◎', logoColor: '#f1f3f7', figs: [['82%', '5-hour', 'ok'], ['78%', 'Weekly', 'ok']], accounts: [
    { name: 'ChatGPT Plus', color: '#ea580c', detail: 'Plus · dana@example.com', machines: ['This Mac'], windows: [
      { label: '5-hour', left: 82, tone: 'ok', pace: 'On pace', reset: 'resets in 3h 59m' },
      { label: 'Weekly', left: 78, tone: 'ok', pace: 'On pace', reset: 'resets in 3d 17h' },
    ], lane: { window: 'Weekly', left: 78, tone: 'ok', from: -78, to: 90, label: '78% left · resets in 3d 17h', next: 'resets Dec 23, 16:49' } },
  ] },
];

const U3_TONE = { ok: 'var(--ok)', warn: 'var(--warn)', err: 'var(--del)' };
const u3Text = (size, weight = 400, color = 'var(--t)', extra = '') => `font-size:${size}px;font-weight:${weight};color:${color};line-height:1.6;${extra}`;

const u3Avatar = (account, size) => `<span style="width:${size}px;height:${size}px;border-radius:50%;flex:none;display:inline-grid;place-items:center;background:linear-gradient(135deg, color-mix(in srgb, ${account.color} 70%, white), color-mix(in srgb, ${account.color} 85%, black));color:#fff;font-size:${Math.max(9, Math.round(size * 13 / 32))}px;font-weight:600;line-height:1">${account.name[0]}</span>`;
const u3Logo = (agent, size) => `<span style="width:${size}px;height:${size}px;flex:none;display:inline-grid;place-items:center;color:${agent.logoColor};font-size:${Math.round(size * 0.95)}px;font-weight:700;line-height:1">${agent.logo}</span>`;
const u3Icon = (name, size, color = 'var(--mu)') => `<svg class="i" viewBox="0 0 24 24" style="width:${size}px;height:${size}px;color:${color}">${ICONS[name] || ''}</svg>`;

// The ↻ in each of its placements.
function u3Refresh(s, agent, at, opts = {}) {
  const a = s.agent;
  const kind = opts.place || a.refresh;
  if (kind !== at) return '';
  const spin = opts.spinning && agent.id === 'claude';
  const icon = u3Icon('rotate', a.refreshIcon, spin ? 'var(--ac)' : 'var(--mu)');
  const hover = opts.hovered && agent.id === 'claude';
  const hidden = kind === 'hover' && !hover && !spin;
  const bg = hover && kind !== 'subtitle' ? 'background:var(--hov);' : '';
  if (kind === 'subtitle') {
    return `<span style="display:inline-flex;align-items:center;gap:4px;${u3Text(a.count, 400, 'var(--ph)')}">· read 2m ago <span style="display:inline-grid;place-items:center;width:${a.refreshBox}px;height:${a.refreshBox}px;border-radius:5px;${hover ? 'background:var(--hov);' : ''}">${u3Icon('rotate', a.refreshIcon, spin ? 'var(--ac)' : 'var(--ph)')}</span></span>`;
  }
  if (kind === 'labeled') {
    return `<span style="display:inline-flex;align-items:center;gap:5px;height:${a.refreshBox}px;padding:0 8px;border:1px solid var(--b);border-radius:6px;${bg}${u3Text(12, 400, 'var(--mu)')}">${icon}Refresh</span>`;
  }
  return `<span style="display:inline-grid;place-items:center;flex:none;width:${a.refreshBox}px;height:${a.refreshBox}px;border-radius:6px;${bg}${hidden ? 'opacity:0;' : ''}">${icon}</span>`;
}

function u3AgentHeader(s, agent, opts = {}) {
  const a = s.agent;
  const figs = agent.figs.map(([fig, label, tone]) => `<div style="display:flex;flex-direction:column;align-items:flex-end">
      <span style="${u3Text(a.fig, 600, tone === 'ok' ? 'var(--t)' : U3_TONE[tone], 'white-space:nowrap')}">${fig}</span>
      <span style="${u3Text(a.figLabel, 400, 'var(--mu)', 'white-space:nowrap')}">${label}</span></div>`).join('');
  const figsInline = agent.figs.map(([fig, label, tone]) => `<span style="white-space:nowrap;${u3Text(a.figLabel, 400, 'var(--mu)')}"><b style="${u3Text(a.fig, 600, tone === 'ok' ? 'var(--t)' : U3_TONE[tone])}">${fig}</b> ${label}</span>`).join('');
  const count = agent.accounts.length === 1 ? '1 account' : `${agent.accounts.length} accounts`;
  const tile = a.tile ? `<span style="width:${a.tile}px;height:${a.tile}px;border-radius:${a.tileRadius}px;flex:none;display:grid;place-items:center;background:#21242a;border:1px solid var(--b)">${u3Logo(agent, a.icon)}</span>` : u3Logo(agent, a.icon);
  const inline = a.figStyle === 'inline';
  return `<div style="display:flex;align-items:center;gap:${a.gap}px;padding:${a.py}px ${a.px}px;background:rgba(241,243,247,.018)">
    ${tile}
    ${a.oneLine
      ? `<div style="display:flex;align-items:baseline;gap:8px;flex:none;white-space:nowrap"><span style="${u3Text(a.name, a.nameW)}">${agent.name}</span><span style="${u3Text(a.count, 400, 'var(--mu)')}">${count}</span>${u3Refresh(s, agent, 'name', opts)}${u3Refresh(s, agent, 'subtitle', opts)}</div>`
      : `<div style="display:flex;flex-direction:column;gap:2px;flex:none;white-space:nowrap">
          <div style="display:flex;align-items:center;gap:6px"><span style="${u3Text(a.name, a.nameW)}">${agent.name}</span>${u3Refresh(s, agent, 'name', opts)}</div>
          <div style="display:flex;align-items:center;gap:4px"><span style="${u3Text(a.count, 400, 'var(--mu)')}">${count}</span>${u3Refresh(s, agent, 'subtitle', opts)}</div></div>`}
    <div style="flex:1;min-width:8px"></div>
    ${u3Refresh(s, agent, 'before', opts)}
    <div style="display:flex;flex-wrap:wrap;justify-content:flex-end;min-width:0;gap:4px ${a.figGap}px;align-items:${inline ? 'center' : 'flex-start'}">${inline ? figsInline : figs}</div>
    ${u3Refresh(s, agent, 'end', opts)}${u3Refresh(s, agent, 'hover', opts)}${u3Refresh(s, agent, 'labeled', opts)}
  </div>`;
}

function u3Meter(s, w) {
  const m = s.meter;
  const left = w.left;
  const used = left === 0;
  const value = used
    ? `<span style="padding:${m.usedUpPy ?? 2}px ${m.usedUpPx ?? 9}px;border-radius:99px;background:rgba(230,110,119,.16);${u3Text(m.usedUp, 600, 'var(--del)', 'line-height:1.5')}">Used up</span>`
    : `<span style="${u3Text(m.value, m.valueW, w.tone === 'ok' ? 'var(--t)' : U3_TONE[w.tone], 'white-space:nowrap')}">${left}% left</span>`;
  const bar = `<div style="height:${m.bar}px;border-radius:99px;background:#23262d;overflow:hidden">${left ? `<div style="height:100%;width:${left}%;border-radius:99px;background:${U3_TONE[w.tone]}"></div>` : ''}</div>`;
  const paceOff = w.pace.startsWith('Runs out') || w.pace.startsWith('~');
  const paceColor = paceOff && w.tone !== 'ok' ? U3_TONE[w.tone] : 'var(--mu)';
  const foot = `<div style="display:flex;justify-content:space-between;gap:8px"><span class="trunc" style="${u3Text(m.foot, paceOff && w.tone !== 'ok' ? 600 : 400, paceColor)}">${w.pace}</span><span style="${u3Text(m.foot, 400, 'var(--mu)', 'white-space:nowrap')}">${w.reset}</span></div>`;
  const top = `<div style="display:flex;justify-content:space-between;align-items:center;gap:8px"><span class="trunc" style="${u3Text(m.label, m.labelW, 'var(--mu)')}">${w.label}</span>${value}</div>`;
  if (m.style === 'flat') {
    return `<div style="display:flex;flex-direction:column;gap:${m.gap}px;padding:${m.py}px 0">${top}${bar}${foot}</div>`;
  }
  return `<div style="display:flex;flex-direction:column;gap:${m.gap}px;padding:${m.py}px ${m.px}px;border-radius:${m.radius}px;background:var(--ed);border:1px solid var(--b)">${top}${bar}${foot}</div>`;
}

function u3Row(s, account) {
  const r = s.row;
  const m = s.meter;
  const cols = account.windows.length === 1 ? 1 : account.windows.length === 3 ? 3 : 2;
  const tags = account.machines.map((name) => `<span style="display:inline-flex;align-items:center;gap:4px;flex:none;${u3Text(r.detail, 400, 'var(--mu)')}">${u3Icon('server', r.tagIcon)}${name}</span>`).join('');
  return `<div style="display:flex;align-items:center;gap:${r.gap}px;padding:${r.py}px ${r.px}px;border-top:1px solid var(--b)">
    <div style="width:${r.accountW}px;flex:none;display:flex;align-items:center;gap:${r.avatarGap}px;min-width:0">
      ${u3Avatar(account, r.avatar)}
      <div style="display:flex;flex-direction:column;gap:2px;min-width:0;flex:1">
        <span class="trunc" style="${u3Text(r.name, r.nameW)}">${account.name}</span>
        <div style="display:flex;gap:8px;min-width:0;align-items:center"><span class="trunc" style="${u3Text(r.detail, 400, 'var(--mu)')}">${account.detail}</span>${tags}</div>
      </div>
    </div>
    <div style="flex:1;min-width:0;display:grid;grid-template-columns:repeat(${cols}, minmax(0, 1fr));gap:${m.between}px ${m.betweenX ?? m.between}px">${account.windows.map((w) => u3Meter(s, w)).join('')}</div>
  </div>`;
}

function u3Card(s, agent, opts = {}) {
  return `<div style="border-radius:${s.card.radius}px;background:var(--panel);border:1px solid var(--b);box-shadow:0 1px 2px rgba(0,0,0,.25), 0 4px 14px rgba(0,0,0,.18);overflow:hidden">
    ${u3AgentHeader(s, agent, opts)}${agent.accounts.map((account) => u3Row(s, account)).join('')}</div>`;
}

// Today Sat Dec 12; the view is Dec 10 to Dec 18 (Weekly), 9 days.
const U3_DAYS = [['Thu', 'Dec 10'], ['Fri', '11'], ['Sat', '12', 'today'], ['Sun', '13'], ['Mon', '14'], ['Tue', '15'], ['Wed', '16'], ['Thu', '17'], ['Fri', '18']];
const U3_NOW_HOURS = 2 * 24 + 22.7; // now, in hours from the view's start
const U3_SPAN = 9 * 24;

function u3Timeline(s) {
  const t = s.tl;
  const inset = t.inset;
  const frac = (hours) => Math.max(0, Math.min(1, (U3_NOW_HOURS + hours) / U3_SPAN));
  const cells = U3_DAYS.map(([day, date, today], i) => `<div style="flex:1;min-width:0;border-left:1px solid var(--b);${today ? 'background:rgba(79,184,129,.1);' : i === 2 || i === 3 ? 'background:rgba(241,243,247,.018);' : ''}display:flex;flex-direction:column;align-items:center;padding:${t.axisPy}px 0"><span style="${u3Text(t.axis, 400, today ? 'var(--ac)' : 'var(--mu)')}">${day}</span><span style="${u3Text(t.axis, 400, today ? 'var(--t)' : 'var(--ph)')}">${date}</span></div>`).join('');
  const grid = U3_DAYS.map(([, , today]) => `<div style="flex:1;border-left:1px solid var(--b);${today ? 'background:rgba(79,184,129,.05)' : ''}"></div>`).join('');
  const lane = (agent, account) => {
    const l = account.lane;
    const from = frac(l.from);
    const to = frac(l.to);
    const color = U3_TONE[l.tone];
    const width = (to - from) * 100;
    const beside = width < 30;
    const label = `<span style="${u3Text(t.barLabel, 600, l.tone === 'ok' ? 'var(--t)' : color, 'white-space:nowrap;line-height:1.2')}">${l.label}</span>`;
    const nextFrom = to;
    const nextTo = frac(l.to + 168);
    const barTop = t.barTop;
    return `<div style="display:flex;border-top:1px solid var(--b)">
      <div style="width:${t.col}px;flex:none;padding:0 ${inset}px;display:flex;flex-direction:column;justify-content:center;gap:2px;min-width:0">
        ${t.oneLine
          ? `<div style="display:flex;align-items:center;gap:8px;min-width:0">${u3Avatar(account, t.avatar)}<span class="trunc" style="${u3Text(t.name, t.nameW)}">${account.name}</span><span class="trunc" style="${u3Text(t.detail, 400, 'var(--mu)')}">${l.window}</span></div>`
          : `<div style="display:flex;align-items:center;gap:8px;min-width:0">${u3Avatar(account, t.avatar)}<span class="trunc" style="${u3Text(t.name, t.nameW)}">${account.name}</span></div>
             <span class="trunc" style="padding-left:${t.avatar + 8}px;${u3Text(t.detail, 400, 'var(--mu)')}">${account.detail.split(' · ')[0]} · ${l.window}</span>`}
      </div>
      <div style="flex:1;min-width:0;position:relative;height:${t.lane}px">
        <div style="position:absolute;inset:0;display:flex">${grid}</div>
        <div style="position:absolute;top:0;bottom:0;left:${frac(0) * 100}%;width:1px;background:rgba(182,188,200,.85)"></div>
        <div style="position:absolute;top:${barTop}px;height:${t.barH}px;left:${from * 100}%;width:${width}%;border-radius:${t.barRadius}px;background:rgba(241,243,247,.05);border:1px solid color-mix(in srgb, ${color} 70%, transparent);overflow:hidden;display:flex;align-items:center;padding:0 8px">
          <div style="position:absolute;left:0;top:0;bottom:0;width:${l.left}%;background:color-mix(in srgb, ${color} 36%, transparent)"></div>
          ${beside ? '' : `<span style="position:relative">${label}</span>`}
        </div>
        ${beside ? `<div style="position:absolute;top:${barTop}px;height:${t.barH}px;left:calc(${to * 100}% + 10px);display:flex;align-items:center">${label}</div>` : ''}
        ${nextTo > nextFrom ? `<div style="position:absolute;top:${barTop}px;height:${t.barH}px;left:${nextFrom * 100}%;width:${(nextTo - nextFrom) * 100}%;border-radius:${t.barRadius}px;border:1px dashed rgba(79,184,129,.38);display:flex;align-items:center;justify-content:flex-end;padding:0 8px;overflow:hidden">${l.next ? `<span style="${u3Text(t.next, 400, 'var(--ph)', 'white-space:nowrap')}">${l.next}</span>` : ''}</div>` : ''}
      </div>
    </div>`;
  };
  const groups = U3_AGENTS.map((agent) => `<div style="display:flex;align-items:center;gap:6px;padding:${t.groupPt}px ${inset}px ${t.groupPb}px;border-top:1px solid var(--b);background:rgba(241,243,247,.02)">${u3Logo(agent, t.groupIcon)}<span style="${u3Text(t.group, t.groupW, 'var(--mu)')}">${agent.name}</span></div>${agent.accounts.map((account) => lane(agent, account)).join('')}`).join('');
  const swatch = (style, text) => `<span style="display:inline-flex;align-items:center;gap:5px"><i style="width:16px;height:9px;border-radius:9px;display:inline-block;${style}"></i><span style="${u3Text(t.legend, 400, 'var(--mu)')}">${text}</span></span>`;
  return `<div style="border-radius:${s.card.radius}px;background:var(--panel);border:1px solid var(--b);box-shadow:0 1px 2px rgba(0,0,0,.25), 0 4px 14px rgba(0,0,0,.18);overflow:hidden">
    <div style="display:flex;align-items:center;gap:12px;padding:${t.headPy}px ${t.headPx}px">
      <div style="flex:1;display:flex;flex-direction:column;gap:2px"><span style="${u3Text(t.title, t.titleW)}">Limit windows</span><span style="${u3Text(t.range, 400, 'var(--mu)')}">Dec 10 – Dec 18 · 7-day rolling · filled with what’s left</span></div>
      <div style="display:flex;border:1px solid var(--b);border-radius:6px;overflow:hidden;${u3Text(t.toggle)}"><span style="padding:2px 10px;background:var(--sel)">Weekly</span><span style="padding:2px 10px;color:var(--mu);border-left:1px solid var(--b)">5-hour</span></div>
    </div>
    <div style="display:flex;border-top:1px solid var(--b)"><div style="width:${t.col}px;flex:none;padding:${t.axisPy}px ${inset}px;${u3Text(t.axis, 400, 'var(--ph)')}">Account</div><div style="flex:1;display:flex">${cells}</div></div>
    ${groups}
    <div style="padding:9px ${t.legendInset}px 11px;border-top:1px solid var(--b);display:flex;flex-direction:column;gap:6px">
      <div style="display:flex;flex-wrap:wrap;gap:6px 14px">${swatch('background:rgba(107,196,132,.36);border:1px solid rgba(107,196,132,.7)', 'current window, filled with what’s left')}${swatch('border:1px dashed rgba(79,184,129,.45)', 'windows to come')}</div>
      <span style="${u3Text(t.legend, 400, 'var(--mu)')}">Each bar is one whole window, from when it opened to when it resets. Accounts whose bars end together come back together.</span>
    </div>
  </div>`;
}

function u3Header(s) {
  const h = s.head;
  return `<div style="height:${h.h}px;flex:none;display:flex;align-items:center;gap:6px;padding:0 ${h.pr ?? 14}px 0 ${h.pl}px;background:var(--panel);border-bottom:1px solid var(--b)">
    <span style="margin-right:4px;${u3Text(h.title, h.titleW, h.titleColor || 'var(--t)')}">Usage</span>
    <span style="${u3Text(14, 400, 'var(--ph)')}">›</span>
    <span style="display:inline-flex;align-items:center;gap:4px;padding:2px 6px;border-radius:6px;${u3Text(h.crumb, h.crumbW || 400, h.crumbColor || 'var(--mu)')}">All machines ${u3Icon('chev-down', 12)}</span>
    <div style="flex:1"></div>
    <div style="display:flex;border:1px solid var(--b);border-radius:6px;overflow:hidden;${u3Text(h.tabs || 12)}"><span style="padding:3px 10px;background:var(--sel)">Limits</span><span style="padding:3px 10px;color:var(--mu);border-left:1px solid var(--b)">Activity &amp; Cost</span></div>
    <span style="display:inline-grid;place-items:center;width:28px;height:28px">${u3Icon('x', 14)}</span>
  </div>`;
}

const u3Status = (s) => `<div style="display:flex;align-items:center;gap:6px;padding:8px ${s.status.px}px;border-bottom:1px solid var(--b);${u3Text(s.status.size, 400, 'var(--mu)')}">${u3Icon('restart', 12)} Usage is partial while devbox1 reads its accounts.</div>`;

// The whole sheet at its real width (1020, the sheet's largest). `only` limits the cards
// drawn (indices into U3_AGENTS, 'timeline'); `scroll` shifts the body up.
function u3Sheet(spec, { w = 1020, h = null, only, status = false, scroll = 0, opts = {} } = {}) {
  const s = spec;
  const pick = only || [0, 1, 2, 'timeline'];
  const sections = pick.map((p) => (p === 'timeline' ? u3Timeline(s) : u3Card(s, U3_AGENTS[p], opts))).join('');
  const inner = Math.min(960, w - 2 * s.body.px);
  return `<div class="m" style="width:${w}px;height:${h ? `${h}px` : 'auto'};display:flex;flex-direction:column;border:1px solid var(--b);border-radius:12px;background:var(--ed)">
    ${u3Header(s)}${status ? u3Status(s) : ''}
    <div style="flex:1;min-height:0;overflow:hidden"><div style="padding:${s.body.py}px ${s.body.px}px;margin-top:${-scroll}px;display:flex;flex-direction:column;gap:${s.body.gap}px;align-items:center"><div style="width:${inner}px;display:flex;flex-direction:column;gap:${s.body.gap}px">${sections}</div></div></div>
  </div>`;
}

// A caption under a mock.
const u3Cap = (text) => `<div style="font:11px 'IBM Plex Sans',sans-serif;color:#9aa;margin-top:6px">${text}</div>`;
