// Usage panel 2: the usage section at the foot of the thread panel, at its real size (the panel
// is 280 px at the default text size, `INSPECTOR_WIDTH`), over the Machine load rows. Loaded
// after board/mock.js, planned-ui and composer-subthreads (for csLogo); names start with u2.

Object.assign(ICONS, {
  rotate: '<path d="M21 12a9 9 0 1 1-9-9c2.52 0 4.93 1 6.74 2.74L21 8"/><path d="M21 3v5h-5"/>',
  'arrow-up-right': '<path d="M7 7h10v10"/><path d="M7 17 17 7"/>',
  flame: '<path d="M8.5 14.5A2.5 2.5 0 0 0 11 12c0-1.38-.5-2-1-3-1.07-2.14-.22-4.05 2-6 .5 2.5 2 4.9 4 6.5 2 1.6 3 3.5 3 5.5a7 7 0 1 1-14 0c0-1.15.43-2.29 1-3a2.5 2.5 0 0 0 2.5 2.5z"/>',
  coins: '<circle cx="8" cy="8" r="6"/><path d="M18.09 10.37A6 6 0 1 1 10.34 18"/><path d="M7 6h1v4"/>',
  'chev-down': '<path d="m6 9 6 6 6-6"/>',
  'log-in': '<path d="M15 3h4a2 2 0 0 1 2 2v14a2 2 0 0 1-2 2h-4"/><polyline points="10 17 15 12 10 7"/><line x1="15" x2="3" y1="12" y2="12"/>',
});

// One Dark's tokens the section draws with (assets/themes/one/one.json).
const U2C = {
  ok: '#a1c181', warn: '#dec184', del: '#d07277',
  // `element.background`, the bars' track today: one step off `panel.background` (#2f343e).
  trackNow: '#2e343e',
  // t3code's track, `muted-foreground/20`.
  track: 'rgba(169,175,188,.2)',
  mu: '#a9afbc', ph: '#878a98',
  rowText: 'rgba(220,224,229,.8)', hover: 'rgba(220,224,229,.08)', hairline: 'rgba(70,75,87,.65)',
};

// The same made-up accounts in every mock.
const U2D = {
  claude: { agent: 'claude', name: 'alex@northwind.dev', letter: 'A', color: '#b477cf', plan: 'Max', multi: false,
    windows: [
      { label: 'Session', left: 63, tick: 59, reset: '2h 58m', at: '15:40' },
      { label: 'Weekly', left: 28, tick: 45, reset: '3d 4h', at: 'Mon 10:00', pace: 'runs out in 1d 12h', projection: '~31% over the limit at reset' },
      { label: 'Weekly · Fable', left: 93, tick: 45, reset: '3d 4h', at: 'Mon 10:00' },
    ] },
  // The user's screenshot: an agent with several accounts, its only window used up.
  devin: { agent: 'devin', name: 'alex@northwind.dev', letter: 'A', color: '#b477cf', plan: 'Pro', multi: true,
    windows: [{ label: 'Weekly', left: 0, tick: 9, reset: '15h 48m', at: 'Sun 13:00' }] },
  codex: { agent: 'codex', name: 'sam@northwind.dev', letter: 'S', color: '#56b6c2', plan: 'Plus', multi: true,
    resets: '1 limit reset available · expires in 27d 23h',
    windows: [
      { label: '5-hour', left: 0, tick: 24, reset: '1h 12m', at: '16:10' },
      { label: 'Weekly', left: 41, tick: 62, reset: '4d 8h', at: 'Wed 09:00' },
    ] },
  antigravity: { agent: 'antigravity', name: 'personal@northwind.dev', plan: 'AI Pro', multi: false,
    pool: 'Claude & GPT', otherPool: 'Gemini Models · 5-hour 78% · Weekly 34%',
    windows: [
      { label: '5-hour', left: 100, tick: 100, reset: '5h', at: '17:42' },
      { label: 'Weekly', left: 50, tick: 87, reset: '6d 2h', at: 'Fri 14:10', pace: 'runs out in 3d 1h', projection: '~85% over the limit at reset' },
    ] },
};

// `model_limits::usage_tone`: red at 10% or less, amber at 15% or less or ahead of pace.
const u2Ahead = (w) => w.left > 0 && w.left < w.tick - 2;
const u2Tone = (w) => (w.left <= 10 ? U2C.del : w.left <= 15 || u2Ahead(w) ? U2C.warn : U2C.ok);

const u2Avatar = (d, size = 14) => `<span style="width:${size}px;height:${size}px;border-radius:50%;background:${d.color};color:#1f2329;display:inline-grid;place-items:center;font-size:${Math.round(size * 0.6)}px;font-weight:700;flex:none;line-height:1">${d.letter}</span>`;
// The heading's mark: the account's avatar where the agent has several, else the agent's logo.
const u2Mark = (d, size = 14) => (d.multi ? u2Avatar(d, size) : csTodayMark(d.agent, size - 2));

// A bar: what's left, and where even spending would be (`tick`, in % of the window left).
const u2Bar = ({ left, fill, track = U2C.trackNow, h = 4, tick, tickKind = 'now', minFill = 4, full = false }) => {
  const ticks = {
    now: `top:-2px;bottom:-2px;width:1.5px;background:${U2C.mu};opacity:.8`,
    t3: `top:-3px;height:${h + 6}px;width:1px;background:rgba(220,224,229,.75)`,
    ou: `top:${(h - 12) / 2}px;height:12px;width:2px;border-radius:1px;background:rgba(220,224,229,.7)`,
  };
  const width = full ? 100 : left;
  return `<span style="position:relative;display:block;width:100%;height:${h}px;border-radius:${h}px;background:${track}">
    ${width > 0 ? `<i style="display:block;height:100%;width:max(${width}%,${minFill}px);border-radius:${h}px;background:${fill}"></i>` : ''}
    ${tick !== undefined && tick !== null ? `<i style="position:absolute;left:clamp(0px,calc(${tick}% - 1px),calc(100% - 2px));${ticks[tickKind]}"></i>` : ''}
  </span>`;
};

// The foot's grid (`render_meters`, `machine_load::render_rows`): labels at least 56 px, bars,
// values at least `valueMin` (36 px for usage, 100 for the load), 12 px gaps, 4 px inset.
// A row is { label, bar, value } or { label, span } (text across bar and value), with `after`
// for a full-width line under it; `hover` lights one row.
const u2Grid = (rows, { valueMin = 36, labelMin = 56, hover = -1, dim = false, rowH = 28, labelColor = 'var(--mu)' } = {}) => {
  let line = 0;
  const parts = rows.map((r, i) => {
    line += 1;
    const at = line;
    const cell = (html, style = '') => `<span style="grid-row:${at};position:relative;height:${rowH}px;display:flex;align-items:center;min-width:0;${style}">${html}</span>`;
    const label = cell(`<span class="trunc" style="color:${r.labelColor || labelColor}">${r.label}</span>`, 'grid-column:1');
    const middle = r.span !== undefined
      ? cell(r.span, `grid-column:2 / span 2;justify-content:${r.spanAlign || 'flex-start'};gap:6px`)
      : `${cell(r.bar, 'grid-column:2')}${cell(r.value, 'grid-column:3;justify-content:flex-end;white-space:nowrap')}`;
    if (r.after) line += 1;
    const lit = i === hover ? `<span style="grid-row:${at} / span ${r.after ? 2 : 1};grid-column:1 / -1;margin:0 -4px;border-radius:8px;background:${U2C.hover}"></span>` : '';
    return `${lit}${label}${middle}${r.after ? `<div style="grid-row:${at + 1};grid-column:1 / -1;position:relative">${r.after}</div>` : ''}`;
  });
  return `<div style="display:grid;grid-template-columns:minmax(${labelMin}px,max-content) minmax(0,1fr) minmax(${valueMin}px,max-content);column-gap:12px;padding:0 4px;font-size:12px;${dim ? 'opacity:.5' : ''}">${parts.join('')}</div>`;
};

const u2Value = (text, color = U2C.rowText) => `<span style="color:${color}">${text}</span>`;

// Today's rows for a set of windows.
const u2RowsNow = (windows, { hover = -1, reading = false } = {}) => u2Grid(windows.map((w) => ({
  label: w.label,
  bar: u2Bar({ left: w.left, fill: u2Tone(w), tick: w.tick }),
  value: reading ? u2Value('Reading…', U2C.mu) : w.left === 0 ? u2Value('Used up', U2C.del) : u2Value(`${w.left}%`),
})), { hover, dim: reading });

// The machine's load as it's drawn today (muted bars, values in a 100 px column).
const u2LoadRows = () => u2Grid([
  ['CPU', 5, '5%'], ['Memory', 40, '24.7 GB / 62.4 GB'], ['Disk', 56, '839 GB / 1.50 TB'],
].map(([label, used, value]) => ({ label, bar: u2Bar({ left: used, fill: U2C.mu, minFill: 6 }), value: u2Value(value) })), { valueMin: 100 });

// Today's heading: mark, name (muted), "read 40m ago", the pool's chip.
const u2PoolChipNow = (pool) => `<span class="row" style="height:20px;padding:0 7px;border-radius:5px;border:1px solid var(--b);font-size:10px;color:var(--mu);white-space:nowrap;flex:none">${pool}</span>`;
const u2HeadingNow = (d, { stale, pool = d.pool } = {}) => `<div class="row" style="height:28px;padding:0 10px;gap:6px">${u2Mark(d)}<span class="trunc grow" style="font-size:12px;color:var(--mu)">${d.name}</span>${stale ? `<span style="font-size:10px;color:var(--ph);white-space:nowrap">${stale}</span>` : ''}${pool ? u2PoolChipNow(pool) : ''}</div>`;

// Zed's small buttons: Outlined (a border) and Subtle.
const u2Btn = (text, { icon, style = 'outlined', color = 'var(--t)' } = {}) => `<span class="row" style="height:22px;padding:0 6px;gap:4px;border-radius:5px;font-size:12px;color:${color};white-space:nowrap;flex:none;${style === 'outlined' ? 'border:1px solid var(--b);' : style === 'filled' ? 'background:rgba(255,255,255,.07);' : ''}">${icon ? ic(icon, 'xs') : ''}${text}</span>`;

// Today's used-up block: the reset, then Use Reset and Switch Account.
const u2UsedUpNow = (d) => {
  const w = d.windows.find((x) => x.left === 0);
  return `<div style="padding:0 10px 6px;display:flex;flex-direction:column;gap:4px"><span style="font-size:10px;color:var(--ph)">Resets ${w.at} · in ${w.reset}</span>
    <div class="row" style="gap:4px">${d.resets ? u2Btn('Use Reset', { icon: 'rotate' }) : ''}${d.multi ? u2Btn('Switch Account') : ''}</div></div>`;
};

// Today's whole usage section for an account.
const u2UsageNow = (d, opts = {}) => `${u2HeadingNow(d, opts)}${u2RowsNow(d.windows, opts)}${d.windows.some((w) => w.left === 0) ? u2UsedUpNow(d) : ''}`;

const u2Section = (html, style = '') => `<div style="padding:4px 10px;${style}">${html}</div>`;

// The panel's blocks above the foot, quieted so the foot reads.
const u2Body = () => {
  const row = (icon, text, extra = '') => `<div class="row" style="height:30px;padding:0 10px;gap:8px;font-size:13px;color:var(--mu)">${ic(icon, 'sm')}<span class="trunc grow" style="color:var(--t)">${text}</span>${extra}</div>`;
  return `${row('laptop', 'This Mac', ic('folder', 'sm'))}${row('external', 'Open In…', ic('chev-down', 'sm'))}${row('branch', 'agentz/usage-panel', '<span style="color:var(--ok)">+42</span><span style="color:var(--del)">−8</span>')}`;
};

// The docked panel: its blocks, then the foot's sections (usage, then the machine's load).
const u2Panel = (usage, { h = 300, load = true, body = true } = {}) => `<div style="width:280px;height:${h}px;background:var(--panel);border-left:1px solid var(--b);display:flex;flex-direction:column;font-size:12px;flex:none">
  <div style="flex:1;min-height:0;overflow:hidden;padding:4px 10px;opacity:${body ? 0.5 : 0}">${u2Body()}</div>
  <div style="flex:none;border-top:1px solid ${U2C.hairline}">${u2Section(usage)}${load ? `<div style="height:1px;background:${U2C.hairline}"></div>${u2Section(u2LoadRows())}` : ''}</div>
</div>`;

// A caption above a mock, in the board's voice rather than the app's.
const u2Cap = (text) => `<div style="height:22px;font-size:11px;color:#7f8794;font-style:italic;display:flex;align-items:center;white-space:nowrap">${text}</div>`;

// Several panels side by side, each with a caption.
const u2Panels = (items, { h = 300 } = {}) => frame(`<div class="row" style="align-items:flex-start;gap:16px;padding:0 12px;background:var(--ed);height:100%">${items.map((item) => `<div>${u2Cap(item.cap)}${u2Panel(item.usage, { h: h - 22, ...item })}</div>`).join('')}</div>`, { w: items.length * 296 + 8, h });

// Several foot-only slices stacked, for the states of one section.
const u2Slices = (items, { w = 304 } = {}) => {
  const h = items.reduce((sum, item) => sum + 22 + (item.h || 76) + 8, 8);
  return frame(`<div style="padding:4px 12px;background:var(--ed);height:100%">${items.map((item) => `${u2Cap(item.cap)}<div style="width:280px;height:${item.h || 76}px;background:var(--panel);border-left:1px solid var(--b);margin-bottom:8px">${u2Section(item.usage)}</div>`).join('')}</div>`, { w, h });
};

// Zed's tooltip.
const u2Tooltip = (lines, style = '') => `<div style="position:absolute;z-index:30;background:var(--panel);border:1px solid var(--b);border-radius:6px;box-shadow:0 6px 16px rgba(0,0,0,.4);padding:5px 8px;font-size:12px;line-height:1.45;white-space:nowrap;${style}">${lines.map((line, i) => `<div style="color:${i ? 'var(--mu)' : 'var(--t)'}">${line}</div>`).join('')}</div>`;

// The conversation beside the panel, for mocks that float over it.
const u2Beside = (panel, over, { w = 640, h = 420 } = {}) => frame(`<div class="row" style="height:100%;align-items:stretch;background:var(--ed)">
  <div style="flex:1;min-width:0;padding:16px 18px;opacity:.35;font-size:13px;line-height:1.6;color:var(--mu)">Fixed the redirect after login: the callback now keeps the original path, and the tests cover both cases.<br><br>Next I'll look at the session timeout…</div>
  ${panel}${over}
</div>`, { w, h });
