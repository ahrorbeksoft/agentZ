// Usage panel round: the thread panel's usage, the picker's per-pool usage and the sidebar's
// foot. Loaded after board/mock.js, planned-ui and composer-subthreads (for csLogo); names
// here start with up so they don't clash.

Object.assign(ICONS, {
  gauge: '<path d="m12 14 4-4"/><path d="M3.34 19a10 10 0 1 1 17.32 0"/>',
  bars: '<line x1="18" x2="18" y1="20" y2="10"/><line x1="12" x2="12" y1="20" y2="4"/><line x1="6" x2="6" y1="20" y2="14"/>',
  refresh: '<path d="M3 12a9 9 0 0 1 9-9 9.75 9.75 0 0 1 6.74 2.74L21 8"/><path d="M21 3v5h-5"/><path d="M21 12a9 9 0 0 1-9 9 9.75 9.75 0 0 1-6.74-2.74L3 16"/><path d="M8 16H3v5"/>',
  chevron: '<path d="m6 9 6 6 6-6"/>',
  chevronRight: '<path d="m9 18 6-6-6-6"/>',
  rotate: '<path d="M21 12a9 9 0 1 1-9-9c2.52 0 4.93 1 6.74 2.74L21 8"/><path d="M21 3v5h-5"/>',
});

// One shape of data for every mock, as the screenshots have it (made-up emails).
const UP = {
  claude: {
    name: 'Claude Agent', account: 'alex.work@northwind.dev', plan: 'Max',
    windows: [
      { label: '5-hour', left: 63, reset: '2h 58m', at: '15:40' },
      { label: 'Weekly', left: 28, reset: '1d 3h', at: 'Sun 02:59' },
      { label: 'Weekly · Fable', left: 93, reset: '1d 3h', at: 'Sun 02:59', model: 'Fable' },
    ],
  },
  antigravity: {
    name: 'Google Antigravity', account: 'personal@northwind.dev', plan: 'AI Pro',
    pools: [
      { label: 'Gemini Models', short: 'Gemini', windows: [
        { label: '5-hour', left: 78, reset: '3h 58m', at: '16:40', pace: 'Runs out in 2h 27m' },
        { label: 'Weekly', left: 34, reset: '1d 3h', at: 'Sun 03:22' },
      ] },
      { label: 'Claude and GPT models', short: 'Claude & GPT', windows: [
        { label: '5-hour', left: 100, reset: '5h', at: '17:42' },
        { label: 'Weekly', left: 50, reset: '6d 2h', at: 'Fri 14:10' },
      ] },
    ],
  },
  devin: {
    name: 'Devin',
    accounts: [
      { account: 'work@northwind.dev', label: 'work', color: '#8bd09f', windows: [{ label: 'Weekly', left: 4, reset: '1d 13h', at: 'Sun 13:00' }] },
      { account: 'ops@northwind.dev', label: 'ops', color: '#d8b099', windows: [{ label: 'Weekly', left: 0, reset: '1d 13h', at: 'Sun 13:00' }] },
      { account: 'ci-bot@northwind.dev', label: 'ci-bot', color: '#d8b4dd', windows: [{ label: 'Weekly', left: 61, reset: '1d 13h', at: 'Sun 13:00' }] },
    ],
  },
};

// The fill's color, as the Usage sheet's three tiers: red when used up or at 10% or less, amber
// at 20% or less or when burning ahead of pace, green otherwise.
const upTone = (left, pace) => (left <= 10 ? 'var(--del)' : left <= 20 || pace ? 'var(--warn)' : 'var(--ok)');
const upValue = (left) => (left === 0 ? '<span style="color:var(--del)">Used up</span>' : `${left}%`);

const upLogo = (agent, size = 14) => csLogo(agent, { size });
const upAvatar = (account, size = 16) => `<span style="width:${size}px;height:${size}px;border-radius:50%;background:${account.color};color:#1f2329;display:inline-grid;place-items:center;font-size:${Math.round(size * 0.55)}px;font-weight:700;flex:none">${account.label[0].toUpperCase()}</span>`;

const upBar = (left, { h = 4, pace = false, tick } = {}) => `<span style="position:relative;display:block;flex:1;min-width:30px;height:${h}px;border-radius:${h}px;background:rgba(255,255,255,.1);overflow:visible">
  <i style="display:block;height:100%;width:${Math.max(left, left ? 3 : 0)}%;border-radius:${h}px;background:${upTone(left, pace)}"></i>
  ${tick !== undefined ? `<i style="position:absolute;top:-2px;bottom:-2px;left:${tick}%;width:1.5px;background:var(--mu);opacity:.8"></i>` : ''}
</span>`;

// A ring of what's left, Zed's context ring at a larger size.
const upRing = (left, size = 44, stroke = 4, pace = false) => {
  const r = (size - stroke) / 2;
  const c = 2 * Math.PI * r;
  return `<svg width="${size}" height="${size}" style="flex:none;transform:rotate(-90deg)"><circle cx="${size / 2}" cy="${size / 2}" r="${r}" fill="none" stroke="rgba(255,255,255,.1)" stroke-width="${stroke}"/><circle cx="${size / 2}" cy="${size / 2}" r="${r}" fill="none" stroke="${upTone(left, pace)}" stroke-width="${stroke}" stroke-linecap="round" stroke-dasharray="${(c * left) / 100} ${c}"/></svg>`;
};

// The panel foot's meter row today: label, 4 px track, value, 28 px tall.
const upMeter = (label, left, { value, pace = false, sub, labelW = 64 } = {}) => `<div style="padding:0 12px">
  <div class="row" style="height:28px;gap:10px;font-size:12px">
    <span class="mu trunc" style="width:${labelW}px;flex:none">${label}</span>
    ${upBar(left, { pace })}
    <span style="min-width:44px;text-align:right;color:var(--t);white-space:nowrap">${value || upValue(left)}</span>
  </div>
  ${sub ? `<div class="xs" style="margin:-6px 0 4px ${labelW + 10}px;color:${pace ? 'var(--warn)' : 'var(--ph)'};font-size:11px">${sub}</div>` : ''}
</div>`;

const upHeading = (html, right = '') => `<div class="row" style="height:28px;padding:0 12px;gap:6px;font-size:11px;font-weight:600;letter-spacing:.04em;text-transform:uppercase;color:var(--ph)">${html}<span class="grow"></span>${right}</div>`;
const upRule = () => '<div style="height:1px;background:var(--b);margin:4px 0"></div>';
const upChip = (html, style = '') => `<span class="row g1" style="height:20px;padding:0 7px;border-radius:5px;border:1px solid var(--b);font-size:11px;color:var(--mu);white-space:nowrap;text-transform:none;letter-spacing:0;font-weight:500;${style}">${html}</span>`;

// The blocks above the foot, as the panel has them today, quieted so the foot reads.
const upPanelTop = (rows = 'all') => {
  const row = (icon, text, extra = '') => `<div class="row" style="height:28px;padding:0 12px;gap:8px;font-size:12px;color:var(--mu)">${ic(icon, 'sm')}<span class="trunc grow" style="color:var(--t)">${text}</span>${extra}</div>`;
  return `${row('laptop', 'This Mac', '<span class="ph">~/projects/agentZ</span>')}
    ${row('external', 'Open in Zed', '')}
    ${upRule()}
    ${row('branch', 'main', '<span class="ph">↑2</span>')}
    ${row('diff', 'Changes', '<span style="color:var(--ok)">+42</span> <span style="color:var(--del)">−8</span>')}
    ${rows === 'all' ? `${upRule()}${row('users', 'Lineage', '<span class="ph">2 subthreads</span>')}` : ''}`;
};

const upContext = () => upMeter('Context', 77, { value: '23%' }).replace('var(--ok)', 'var(--mu)');
const upLoad = () => `${upMeter('CPU', 95, { value: '5%' }).replace('var(--ok)', 'var(--mu)')}${upMeter('Memory', 39, { value: '24/62 GB' }).replace('var(--warn)', 'var(--mu)')}`;

// The thread panel: header, its blocks, a foot pinned to the bottom.
const upPanel = (foot, { h = 640, top = 'all', header = true, footTop = '', agent = 'claude' } = {}) => `<div style="width:300px;height:${h}px;background:var(--panel);border-left:1px solid var(--b);display:flex;flex-direction:column;font-size:12px">
  ${header ? `<div class="row" style="height:36px;padding:0 8px 0 12px;gap:6px;border-bottom:1px solid var(--b);flex:none">${upLogo(agent, 14)}<span class="trunc grow" style="font-size:13px">Fix the login redirect</span>${ibtn('more')}</div>` : ''}
  <div style="flex:1;min-height:0;overflow:hidden;padding-top:4px">${footTop}${upPanelTop(top)}</div>
  <div style="flex:none;border-top:1px solid var(--b);padding:4px 0 6px">${foot}</div>
</div>`;

const upPanelFrame = (foot, opts = {}) => frame(upPanel(foot, opts), { w: 300, h: opts.h || 640 });
// Two panels side by side in one frame, for a mock that compares two cases.
const upPanelPair = (left, right, h) => frame(`<div class="row" style="align-items:stretch;gap:16px;height:100%;background:var(--ed)">${upPanel(left.foot, { ...left, h })}${upPanel(right.foot, { ...right, h })}</div>`, { w: 616, h });

// The composer's model chip for a mock that needs to say which model is selected.
const upModelChip = (agent, model) => `<span class="row g1" style="height:24px;padding:0 8px;border-radius:6px;border:1px solid var(--b);font-size:12px;color:var(--t)">${upLogo(agent, 12)} ${model} · High ${ic('chevron', 'sm')}</span>`;

// The model picker's frame (design/model-picker-3 B): rail, search + models, Effort, footer.
const upPicker = ({ rail, models, below = '', w = 520, h = 420, header = '' }) => frame(`<div class="pop" style="left:0;top:0;width:${w}px;height:${h}px;display:flex;overflow:hidden">
  <div style="width:${rail.width || 52}px;flex:none;border-right:1px solid var(--b);padding:6px 4px;display:flex;flex-direction:column;gap:4px;background:rgba(0,0,0,.08)">${rail.html}</div>
  <div style="flex:1;min-width:0;display:flex;flex-direction:column">
    <div class="row g1" style="height:34px;padding:0 10px;border-bottom:1px solid var(--b);color:var(--ph);font-size:12px">${ic('search', 'sm')} Search models…</div>
    ${header}
    <div style="flex:1;min-height:0;padding:4px;overflow:hidden">${models}</div>
    ${below}
    <div style="border-top:1px solid var(--b);padding:8px 10px">
      <div class="row" style="font-size:11px;color:var(--ph);margin-bottom:5px">Effort<span class="grow"></span>Current model</div>
      <div class="row" style="height:24px;border-radius:12px;background:rgba(255,255,255,.06);font-size:11px;color:var(--mu)">${['Low', 'Medium', 'High', 'Xhigh', 'Max'].map((x) => `<span style="flex:1;text-align:center;${x === 'High' ? 'background:var(--sel);color:var(--t);border-radius:12px;line-height:24px' : ''}">${x}</span>`).join('')}</div>
    </div>
    <div class="row" style="height:32px;padding:0 10px;gap:8px;border-top:1px solid var(--b);font-size:11px;color:var(--mu)"><span class="row" style="border:1px solid var(--b);border-radius:10px;overflow:hidden"><span style="padding:1px 8px;background:var(--sel);color:var(--t)">Standard</span><span style="padding:1px 8px">Fast</span></span><span style="border:1px solid var(--b);border-radius:10px;padding:1px 8px">Ultracode</span><span class="grow"></span>${ic('settings', 'sm')} Manage…</div>
  </div>
</div>`, { w, h });

// A rail tab: the agent or account's mark with what's left under it (model-picker-3 topic 2 C).
const upRailTab = ({ mark, value, on = false, sub }) => `<div style="position:relative;height:${sub ? 50 : 40}px;border-radius:6px;display:flex;flex-direction:column;align-items:center;justify-content:center;gap:2px;${on ? 'background:var(--sel)' : ''}">
  ${mark}
  ${value !== undefined ? `<span style="font-size:10px;line-height:1;color:var(--mu);white-space:nowrap">${value}</span>` : ''}
  ${sub ? `<span style="font-size:9px;line-height:1;color:var(--ph);white-space:nowrap">${sub}</span>` : ''}
</div>`;
const upStar = '<span style="font-size:14px;color:var(--t)">★</span>';

const upModelRow = (name, { on = false, right = '', agent = 'antigravity', dim = false } = {}) => `<div class="row" style="height:30px;padding:0 8px;gap:8px;border-radius:6px;font-size:13px;${on ? 'background:var(--hov)' : ''};${dim ? 'opacity:.55' : ''}">
  <span style="width:12px;color:var(--ac)">${on ? '✓' : ''}</span>${upLogo(agent, 12)}<span class="trunc grow">${name}</span>${right}<span style="color:var(--ph);font-size:12px">☆</span>
</div>`;

const upGroupHead = (label, right = '') => `<div class="row" style="height:24px;padding:0 8px;margin-top:4px;font-size:11px;color:var(--ph);gap:6px"><span style="font-weight:600">${label}</span><span class="grow"></span>${right}</div>`;

// The sidebar with its thread rows quieted, for the foot mocks.
const upSidebar = (foot, { h = 560, w = 290, over = '' } = {}) => frame(`<div class="sidebar" style="width:${w}px;position:relative">
  <div class="sb-head"><span class="grow" style="font-size:12px">agentZ</span>${ibtn('plus')}</div>
  <div class="sb-list" style="padding:6px 4px">
    ${['Fix the login redirect', 'Usage panel design round', 'Profile the server start', 'Review the picker', 'Port GPUI scroll fix'].map((t, i) => `<div class="row" style="height:30px;padding:0 10px;gap:8px;border-radius:6px;font-size:13px;${i === 1 ? 'background:var(--sel)' : ''}">${upLogo(['claude', 'claude', 'antigravity', 'devin', 'claude'][i], 13)}<span class="trunc grow">${t}</span><span class="ph" style="font-size:11px">${['2m', 'now', '1h', '3h', '1d'][i]}</span></div>`).join('')}
  </div>
  ${foot}
  ${over}
</div>`, { w, h });

// The sheet's chrome, as Usage and Stats have it after usage-stats-2.
const upSheet = (header, body, { w = 1020, h = 700 } = {}) => frame(`<div style="height:100%;display:flex;flex-direction:column;background:var(--ed)">
  <div class="row" style="height:48px;padding:0 16px;gap:12px;border-bottom:1px solid var(--b);flex:none">${header}<span class="grow"></span>${upChip(`${ic('laptop', 'sm')} All machines`)}${ibtn('refresh')}${ibtn('x')}</div>
  <div style="flex:1;min-height:0;overflow:hidden">${body}</div>
</div>`, { w, h });

const upCard = (html, style = '') => `<div style="background:#2c313a;border:1px solid rgba(255,255,255,.07);border-radius:12px;${style}">${html}</div>`;

// One agent's limits as the Usage sheet's cards (usage-stats-2 topic 2 A), compact.
const upLimitsCard = (agent, rows) => upCard(`<div class="row" style="height:44px;padding:0 14px;gap:10px;border-bottom:1px solid rgba(255,255,255,.07)">${upLogo(agent, 16)}<span style="font-size:14px;font-weight:600">${UP[agent].name}</span><span class="grow"></span>${rows.head || ''}</div>
  <div style="padding:8px 14px;display:grid;grid-template-columns:repeat(${rows.cols || 3},1fr);gap:10px">${rows.cells.map(([label, left, note]) => `<div><div class="row" style="font-size:12px;margin-bottom:5px"><span class="mu trunc grow">${label}</span><b style="font-size:13px">${upValue(left)}</b></div>${upBar(left, { h: 8 })}<div style="font-size:11px;color:var(--ph);margin-top:4px">${note}</div></div>`).join('')}</div>`);

const upLimitsCards = () => [
  upLimitsCard('claude', { cells: UP.claude.windows.map((w) => [w.label, w.left, `Resets in ${w.reset}`]) }),
  upLimitsCard('antigravity', { cols: 4, cells: UP.antigravity.pools.flatMap((p) => p.windows.map((w) => [`${w.label} · ${p.short}`, w.left, `Resets in ${w.reset}`])) }),
  upLimitsCard('devin', { cells: UP.devin.accounts.map((a) => [a.label, a.windows[0].left, a.windows[0].left ? `Resets in ${a.windows[0].reset}` : `Resets ${a.windows[0].at}`]) }),
].join('');

// Stats' parts at the size usage-stats-2 built them, simplified.
const upStatTiles = () => `<div style="display:grid;grid-template-columns:1.4fr 1fr 1fr 1fr;gap:10px">
  ${upCard(`<div class="ph" style="font-size:12px">Cost · 24h</div><div style="font-size:30px;font-weight:700">$295.50</div><div class="ph" style="font-size:12px">2.01B tokens</div>`, 'padding:12px 14px;border-color:rgba(116,173,232,.35)')}
  ${[['Tokens', '2.01B'], ['Sessions', '56'], ['Cache hit', '97%']].map(([k, v]) => upCard(`<div class="ph" style="font-size:12px">${k}</div><div style="font-size:22px;font-weight:700">${v}</div>`, 'padding:12px 14px')).join('')}
</div>`;
const upChart = (h = 150) => {
  const vals = [2, 0, 54, 276, 208, 146, 136, 166, 138, 180, 0, 56, 98, 52, 26, 50, 28, 0, 78, 124, 106, 42, 0, 32];
  return upCard(`<div class="row" style="font-size:12px;gap:12px;margin-bottom:8px"><b>Tokens by hour</b><span class="grow"></span><span class="row g1"><span class="dot" style="background:#d97757"></span>Claude</span><span class="row g1"><span class="dot" style="background:#5b87bf"></span>Antigravity</span><span class="row g1"><span class="dot" style="background:#8bd09f"></span>Devin</span></div>
  <div class="row" style="align-items:flex-end;height:${h}px;gap:4px;border-bottom:1px solid var(--b)">${vals.map((v, i) => `<span style="flex:1;height:${(v / 280) * 100}%;border-radius:3px 3px 0 0;background:${['#d97757', '#8bd09f', '#5b87bf'][i % 3]};opacity:.85"></span>`).join('')}</div>`, 'padding:12px 14px');
};
const upBreakdown = (rows = 3) => upCard(`${[['claude-opus-4-6', 'Devin', '$164.20', 56], ['claude-opus-4-6', 'Claude Agent', '$91.40', 31], ['claude-sonnet-4-6', 'Claude Agent', '$21.40', 7], ['gemini-3-pro', 'Google Antigravity', '$18.50', 6]].slice(0, rows).map(([m, a, c, s]) => `<div class="row" style="height:38px;padding:0 14px;gap:10px;border-bottom:1px solid rgba(255,255,255,.06);font-size:13px"><span class="grow trunc">${m} <span class="ph" style="font-size:12px">${a}</span></span><b>${c}</b><span style="width:110px">${upBar(s, { h: 6 }).replace(/var\(--(ok|warn|del)\)/, 'var(--ac)')}</span><span class="ph" style="width:34px;text-align:right">${s}%</span></div>`).join('')}`);
