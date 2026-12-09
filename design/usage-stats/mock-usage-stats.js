// Usage and Stats: the app as today's screenshots show it (One Dark, a 1160 × 740 window),
// the demo accounts and history, and the pieces this round's topics share. Loaded after
// board/mock.js; names start with us so they don't clash with it.

Object.assign(ICONS, {
  gauge: '<path d="m12 14 4-4"/><path d="M3.34 19a10 10 0 1 1 17.32 0"/>',
  chart: '<line x1="18" x2="18" y1="20" y2="10"/><line x1="12" x2="12" y1="20" y2="4"/><line x1="6" x2="6" y1="20" y2="14"/>',
  'arrow-left': '<path d="m12 19-7-7 7-7"/><path d="M19 12H5"/>',
  refresh: '<path d="M3 12a9 9 0 0 1 9-9 9.75 9.75 0 0 1 6.74 2.74L21 8"/><path d="M21 3v5h-5"/><path d="M21 12a9 9 0 0 1-9 9 9.75 9.75 0 0 1-6.74-2.74L3 16"/><path d="M8 16H3v5"/>',
  info: '<circle cx="12" cy="12" r="10"/><path d="M12 16v-4"/><path d="M12 8h.01"/>',
  flame: '<path d="M8.5 14.5A2.5 2.5 0 0 0 11 12c0-1.38-.5-2-1-3-1.072-2.143-.224-4.054 2-6 .5 2.5 2 4.9 4 6.5 2 1.6 3 3.5 3 5.5a7 7 0 1 1-14 0c0-1.153.433-2.294 1-3a2.5 2.5 0 0 0 2.5 2.5z"/>',
  ticket: '<path d="M2 9a3 3 0 0 1 0 6v2a2 2 0 0 0 2 2h16a2 2 0 0 0 2-2v-2a3 3 0 0 1 0-6V7a2 2 0 0 0-2-2H4a2 2 0 0 0-2 2Z"/><path d="M13 5v2"/><path d="M13 17v2"/><path d="M13 11v2"/>',
  calendar: '<rect width="18" height="18" x="3" y="4" rx="2"/><path d="M16 2v4"/><path d="M8 2v4"/><path d="M3 10h18"/>',
  'chev-left': '<path d="m15 18-6-6 6-6"/>',
  window: '<rect width="20" height="16" x="2" y="4" rx="2"/><path d="M2 8h20"/>',
  settings2: ICONS.settings,
});

// The demo world: Dana's agents on three machines.
const US_AGENTS = {
  claude: { name: 'Claude Agent', glyph: '✻', color: '#d19a66' },
  codex: { name: 'Codex', glyph: '◎', color: '#74ade8' },
  devin: { name: 'Devin', glyph: '◆', color: '#56b6c2' },
  grok: { name: 'Grok', glyph: 'X', color: '#a1c181' },
  antigravity: { name: 'Google Antigravity', glyph: '✦', color: '#b477cf' },
};
const US_MACHINES = ['This Mac', 'devbox1', 'proton'];

// Accounts with their windows: left %, reset, pace (ok, warn, over) and what pace says.
const US_ACCOUNTS = [
  { agent: 'claude', name: 'Work', email: 'dana@northwind.dev', plan: 'Max 20x', initial: 'W', color: '#6f9be0', machines: ['This Mac', 'devbox1'],
    windows: [{ label: '5-hour', left: 38, reset: '2h 9m', pace: 'over', note: 'runs out in 1h 20m', even: 43 }, { label: 'Weekly', left: 59, reset: '3d 3h', pace: 'ok', even: 45 }],
    extra: 'Usage credits · $228.60 of $500.00 left this month' },
  { agent: 'claude', name: 'Personal', email: 'dana.k@hey.com', plan: 'Pro', initial: 'P', color: '#9b7fd6', machines: ['This Mac'],
    windows: [{ label: '5-hour', left: 82, reset: '3h 59m', pace: 'ok', even: 80 }, { label: 'Weekly', left: 23, reset: '1d 5h', pace: 'warn', note: '~4% spare', even: 17 }] },
  { agent: 'claude', name: 'Side project', email: 'dana@tinyshop.io', plan: 'Max 5x', initial: 'S', color: '#5fb3a1', machines: ['devbox1'],
    windows: [{ label: '5-hour', left: 100, reset: '4h 59m', pace: 'ok', even: 99 }, { label: 'Weekly', left: 88, reset: '5d 19h', pace: 'ok', even: 83 }] },
  { agent: 'codex', name: 'dana@northwind.dev', email: 'dana@northwind.dev', plan: 'Plus', initial: 'D', color: '#6f9be0', machines: ['This Mac', 'devbox1', 'proton'],
    windows: [{ label: '5-hour', left: 65, reset: '2h 59m', pace: 'ok', even: 60 }, { label: 'Weekly', left: 48, reset: '4d 1h', pace: 'over', note: 'runs out in 2d 16h', even: 58 }],
    resets: '1 limit reset available · expires in 26d 23h' },
  { agent: 'devin', name: 'dana@northwind.dev', email: 'dana@northwind.dev', plan: 'Pro', initial: 'D', color: '#6f9be0', machines: ['This Mac'],
    windows: [{ label: 'Daily', left: 80, reset: '8h 59m', pace: 'ok', even: 37 }, { label: 'Weekly', left: 54, reset: '2d 11h', pace: 'ok', even: 35 }] },
  { agent: 'grok', name: 'dana@northwind.dev', email: 'dana@northwind.dev', plan: 'SuperGrok', initial: 'D', color: '#6f9be0', machines: ['devbox1'],
    windows: [{ label: 'Monthly', left: 71, reset: '18d 4h', pace: 'ok', even: 60 }] },
  { agent: 'antigravity', name: 'dana.k@gmail.com', email: 'dana.k@gmail.com', plan: 'AI Pro', initial: 'D', color: '#d6a35f', machines: ['This Mac'],
    windows: [{ label: '5-hour', left: 92, reset: '3h 59m', pace: 'ok', even: 80 }, { label: 'Weekly', left: 70, reset: '4d 13h', pace: 'ok', even: 65 }] },
  { agent: 'antigravity', name: 'northwind.ci@gmail.com', email: 'northwind.ci@gmail.com', plan: 'AI Pro', initial: 'N', color: '#d07277', machines: ['proton'],
    windows: [{ label: '5-hour', left: 10, reset: '59m', pace: 'over', note: 'runs out in 34m', even: 20 }, { label: 'Weekly', left: 36, reset: '2d 1h', pace: 'warn', note: '~3% spare', even: 30 }] },
];
const usAccountsOf = (agent) => US_ACCOUNTS.filter((account) => account.agent === agent);
const US_PACE = { ok: 'var(--ac)', warn: 'var(--warn)', over: 'var(--del)' };

// Stats for the past 30 days (Nov 11 – Dec 10), API-equivalent.
const US_STATS = {
  cost: '$1,284.37', tokens: '1.86B', sessions: 412, hit: '89%', savings: '$3,912.40',
  cached: '1.62B', uncached: '98.4M', write: '112M', output: '31.6M',
  agents: [
    { id: 'claude', cost: 968.2, tokens: 1410, sessions: 296, hit: 91 },
    { id: 'codex', cost: 214.55, tokens: 318, sessions: 71, hit: 84 },
    { id: 'devin', cost: 61.1, tokens: 84, sessions: 28, hit: 71, unpriced: '52M unpriced' },
    { id: 'grok', cost: 28.4, tokens: 31, sessions: 11, hit: 62 },
    { id: 'antigravity', cost: 12.12, tokens: 19, sessions: 6, hit: 48 },
  ],
  models: [
    { agent: 'claude', model: 'claude-opus-5-5', cost: 802.4, tokens: 1020, hit: 92 },
    { agent: 'codex', model: 'gpt-5.5-codex', cost: 198.15, tokens: 290, hit: 85 },
    { agent: 'claude', model: 'claude-sonnet-5-5', cost: 151.3, tokens: 352, hit: 90 },
    { agent: 'devin', model: 'claude-sonnet-5-5', cost: 61.1, tokens: 32, hit: 78 },
    { agent: 'grok', model: 'grok-code-2', cost: 28.4, tokens: 31, hit: 62 },
    { agent: 'codex', model: 'gpt-5.5-mini', cost: 16.4, tokens: 28, hit: 76 },
    { agent: 'claude', model: 'claude-haiku-5-5', cost: 14.5, tokens: 38, hit: 81 },
    { agent: 'antigravity', model: 'gemini-3.5-pro', cost: 12.12, tokens: 19, hit: 48 },
    { agent: 'devin', model: 'swe-2', cost: null, tokens: 52, hit: 66 },
  ],
  accounts: [
    ['claude', 'Work', 702.1, 1020], ['codex', 'dana@northwind.dev', 214.55, 318], ['claude', 'Personal', 188.4, 276],
    ['claude', 'Side project', 77.7, 114], ['devin', 'dana@northwind.dev', 61.1, 84], ['grok', 'dana@northwind.dev', 28.4, 31],
    ['antigravity', 'dana.k@gmail.com', 9.8, 15], ['antigravity', 'northwind.ci@gmail.com', 2.32, 4],
  ],
  machines: [['This Mac', 803.12, 1170, 248], ['devbox1', 402.85, 581, 131], ['proton', 78.4, 111, 33]],
  projects: [['storefront', 512.3, 742], ['agentZ', 398.75, 581], ['api', 201.12, 288], ['Chats', 127.4, 189], ['Release notes', 44.8, 62]],
};
const usMoney = (value) => (value === null ? 'Unpriced' : `$${value.toLocaleString('en-US', { minimumFractionDigits: 2, maximumFractionDigits: 2 })}`);
const usTokens = (millions) => (millions >= 1000 ? `${(millions / 1000).toFixed(2)}B` : `${millions}M`);

// A day's spend per agent for the last 30 days, the same numbers every render.
const US_DAYS = (() => {
  let seed = 7;
  const random = () => ((seed = (seed * 16807) % 2147483647) / 2147483647);
  const days = [];
  for (let index = 0; index < 30; index += 1) {
    const weekday = (index + 3) % 7; // Nov 11, 2026 is a Wednesday.
    const weekend = weekday === 5 || weekday === 6;
    const busy = (weekend ? 0.35 : 1) * (0.6 + random() * 0.9) * (index > 22 ? 1.35 : 1);
    days.push({
      claude: busy * 32 * (0.7 + random() * 0.6),
      codex: busy * 7 * (0.4 + random() * 1.2),
      devin: busy * 2 * (random() * 1.8),
      grok: busy * (random() < 0.5 ? 0 : 2.2 * random()),
      antigravity: busy * (random() < 0.6 ? 0 : 1.2 * random()),
    });
  }
  // Scaled so each agent's days add up to its total for the period.
  const totals = { claude: 968.2, codex: 214.55, devin: 61.1, grok: 28.4, antigravity: 12.12 };
  for (const agent of Object.keys(totals)) {
    const sum = days.reduce((total, day) => total + day[agent], 0);
    for (const day of days) day[agent] *= totals[agent] / sum;
  }
  return days;
})();
const US_DAY_LABELS = Array.from({ length: 30 }, (_, index) => {
  const day = 11 + index;
  return day <= 30 ? `Nov ${day}` : `Dec ${day - 30}`;
});
const US_ORDER = ['claude', 'codex', 'devin', 'grok', 'antigravity'];

// Small pieces.
const usGlyph = (agent, size = 16) => `<span style="width:${size}px;height:${size}px;border-radius:4px;background:#3f4552;color:var(--t);display:inline-grid;place-items:center;font-size:${Math.round(size * 0.62)}px;flex:none;line-height:1;font-weight:600">${US_AGENTS[agent].glyph}</span>`;
const usAvatar = (account, size = 20) => `<span style="width:${size}px;height:${size}px;border-radius:50%;background:${account.color};color:#1b1f26;display:inline-grid;place-items:center;font-size:${Math.round(size * 0.5)}px;font-weight:600;flex:none">${account.initial}</span>`;
const usDot = (color, size = 8) => `<span style="width:${size}px;height:${size}px;border-radius:50%;background:${color};flex:none;display:inline-block"></span>`;
const usMuted = (text) => `<span style="color:var(--ph)">${text}</span>`;
const usSeg = (items, on, style = '') => `<span class="seg" style="${style}">${items.map((item) => `<span class="${item === on ? 'on' : ''}">${item}</span>`).join('')}</span>`;
const usDrop = (value, style = '') => `<span class="row g1" style="height:24px;padding:0 8px;border:1px solid var(--b);border-radius:6px;font-size:13px;white-space:nowrap;${style}">${value}${ic('chev-down', 'xs mu')}</span>`;
const usMachineTags = (machines) => machines.map((machine) => `<span class="row g1 xs" style="color:var(--ph);white-space:nowrap">${ic(machine === 'This Mac' ? 'laptop' : 'server', 'xs')}${machine}</span>`).join('');
const usBar = (percent, color, { h = 4, w = '100%', even } = {}) => `<span style="display:block;position:relative;width:${w};height:${h}px;border-radius:${h}px;background:rgba(255,255,255,.08)"><i style="position:absolute;left:0;top:0;bottom:0;width:${percent}%;border-radius:${h}px;background:${color}"></i>${even === undefined ? '' : `<i style="position:absolute;left:${even}%;top:-2px;bottom:-2px;width:1px;background:var(--t);opacity:.7"></i>`}</span>`;

// A window's cell, as the usage round's topic 1 D: % left and the reset over a bar colored by pace.
const usCell = (window, { w = 150 } = {}) => window ? `<div style="width:${w}px"><div class="row" style="font-size:13px;margin-bottom:5px"><span style="${window.pace === 'over' && window.left < 15 ? 'color:var(--del)' : ''}">${window.left}%</span><span class="grow"></span><span class="xs" style="color:var(--ph)">↻ ${window.reset}</span></div>${usBar(window.left, US_PACE[window.pace], { even: window.even })}${window.note ? `<div class="xs" style="margin-top:4px;color:${US_PACE[window.pace]}">${window.pace === 'over' ? '🔥 ' : ''}${window.note}</div>` : ''}</div>` : `<div style="width:${w}px;color:var(--ph)">—</div>`;
// A window's row, as the Account tab draws it: name, % left, bar, reset.
const usLimitRow = (window, { barW = 220 } = {}) => `<div class="row g3" style="height:30px;font-size:13px"><span style="width:64px;color:var(--mu)">${window.label}</span><span style="width:62px">${window.left}% left</span><span style="width:${barW}px">${usBar(window.left, US_PACE[window.pace], { h: 6, even: window.even })}</span><span class="grow"></span><span class="col" style="align-items:flex-end"><span class="sm mu">resets in ${window.reset}</span>${window.note ? `<span class="xs" style="color:${US_PACE[window.pace]}">${window.note}</span>` : ''}</span></div>`;

// The window: title bar, then the body.
const usTitle = () => `<div class="row" style="height:40px;flex:none;background:var(--title);border-bottom:1px solid var(--b);padding:0 10px 0 78px;gap:14px;position:relative">${lights().replace('class="lights"', 'class="lights" style="position:absolute;left:12px;top:14px"')}<span style="color:var(--mu);display:inline-flex">${ic('sidebar', 'sm')}</span><span class="row g15 sm" style="color:var(--t)">${ic('list', 'sm mu')}All projects ${ic('chev-down', 'xs mu')}</span><span class="grow"></span><span class="seg" style="font-size:13px"><span class="on" style="color:var(--ac);background:#3d4a5c">Agents</span><span style="color:var(--t)">Workspaces</span></span></div>`;
const usWin = (body, { w = 1160, h = 740, extra = '' } = {}) => `<div class="m" style="width:${w}px;height:${h}px;display:flex;flex-direction:column;border:1px solid #1e2127;border-radius:10px">${usTitle()}<div class="row grow" style="min-height:0;align-items:stretch;position:relative">${body}${extra}</div></div>`;

// The sidebar's cards, as the screenshot has them.
const US_THREADS = [['Review the cart reducer', 'devin'], ['Add Apple Pay to checkout', 'codex'], ['Fix the flaky login test', 'claude'], ['Speed up the checkout page', 'claude']];
const usCard = ([title], on) => `<div style="margin:0 4px 2px;padding:8px 10px;border-radius:6px;${on ? 'background:var(--sel)' : ''}">
  <div class="row g2" style="height:20px"><span class="mono g">ST</span><span class="grow sm mu">storefront</span></div>
  <div style="font-size:14px;margin:4px 0 2px">${title}</div>
  <div class="row g15 sm" style="color:var(--mu)">${ic('server', 'xs')}This Mac<span class="grow"></span>${ic('terminal', 'xs')}</div></div>`;
const usSidebar = (foot, { active = 3, w = 290 } = {}) => `<div class="col none" style="width:${w}px;background:var(--panel);border-right:1px solid var(--b)">
  <div class="row g2" style="height:36px;flex:none;border-bottom:1px solid var(--b);padding:0 10px;color:var(--ph)">${ic('search', 'sm')}<span class="grow">Search…</span>${ic('plus', 'sm mu')}</div>
  <div class="grow" style="padding:6px 0;overflow:hidden">${US_THREADS.map((thread, index) => usCard(thread, index === active)).join('')}</div>
  ${foot}</div>`;

// Today's footer row (sidebar/parts.rs render_footer_item): one row, icon and label.
const usFootRow = (icon, label, { on = false } = {}) => `<div class="row g2" style="height:28px;padding:0 8px;border-radius:6px;color:var(--mu);font-size:14px;${on ? 'background:var(--hov);color:var(--t)' : ''}">${ic(icon, 'sm')}${label}</div>`;
const usFoot = (inner, style = '') => `<div style="flex:none;padding:4px;border-top:1px solid var(--b);${style}">${inner}</div>`;
const usIconButton = (icon, { on = false, label } = {}) => `<span class="row" style="width:28px;height:28px;border-radius:6px;justify-content:center;color:var(--mu);position:relative;${on ? 'background:var(--hov);color:var(--t)' : ''}">${ic(icon, 'sm')}${label ? `<span style="position:absolute;bottom:34px;left:50%;transform:translateX(-50%);background:#1e2127;color:var(--t);border:1px solid var(--b);border-radius:5px;padding:2px 7px;font-size:12px;white-space:nowrap">${label}</span>` : ''}</span>`;
const usFootIcons = ({ hover } = {}) => usFoot(`<div class="row" style="gap:2px">${[['settings', 'Settings'], ['gauge', 'Usage'], ['chart', 'Stats']].map(([icon, label]) => usIconButton(icon, { on: hover === label, label: hover === label ? label : '' })).join('')}</div>`);

// The thread behind an overlay.
const usThread = () => `<div class="col grow" style="min-width:0;background:var(--ed)">
  <div class="row g2" style="height:36px;flex:none;border-bottom:1px solid var(--b);background:var(--panel);padding:0 12px;font-size:13px"><span class="mono g">ST</span><span class="mu">storefront</span><span class="mu">/</span>Speed up the checkout page ${ic('chev-down', 'xs mu')}</div>
  <div class="grow" style="padding:18px 24px;overflow:hidden">
    <div style="margin-left:auto;max-width:440px;background:#3a3f4b;border-radius:12px;padding:8px 12px;font-size:14px">The checkout page takes 4 seconds to become interactive on a phone. Find out why and speed it up.</div>
    <div style="max-width:560px;margin-top:18px;font-size:14px;line-height:21px">The product images load at full size before the page hydrates. I made them lazy and split the checkout bundle; it’s interactive in 1.3 seconds now.</div></div>
  <div style="padding:8px 16px 14px"><div style="border:1px solid var(--b);border-radius:12px;background:#2c313a;padding:10px 12px 8px;height:84px;color:var(--ph);font-size:14px">Message the agent…</div></div></div>`;
const usPanel = () => `<div class="col none" style="width:280px;background:var(--panel);border-left:1px solid var(--b)"><div class="row g2" style="height:30px;padding:0 14px;font-size:13px;margin-top:6px">${ic('server', 'sm mu')}This Mac</div><div class="grow"></div>
  <div style="border-top:1px solid var(--b);padding:8px 14px;font-size:12px">${[['Context', 23, '229k / 1M'], ['5-hour', 38, '38% left']].map(([label, value, text]) => `<div class="row g2" style="height:24px"><span style="width:56px;color:var(--mu)">${label}</span><span style="width:90px">${usBar(value, label === 'Context' ? 'var(--ac)' : 'var(--ok)')}</span><span class="grow"></span>${text}</div>`).join('')}</div></div>`;
const usApp = (foot = usFootIcons()) => usSidebar(foot) + usThread() + usPanel();

// Overlays.
const usDim = (opacity = 0.45) => `<div style="position:absolute;inset:0;background:rgba(0,0,0,${opacity})"></div>`;
const usSheet = (inner, style = 'left:90px;top:40px;width:980px;height:620px') => `<div style="position:absolute;${style};background:var(--ed);border:1px solid var(--b);border-radius:12px;box-shadow:0 24px 64px rgba(0,0,0,.55);overflow:hidden;display:flex;flex-direction:column">${inner}</div>`;
const usClose = () => `<span class="ibtn">${ic('x', 'sm')}</span>`;
const usRefresh = () => `<span class="ibtn">${ic('refresh', 'sm')}</span>`;

// A view's header, as t3code's Usage page: its name and filters at the left, its controls at the right.
const usHead = ({ left, right = '', close = true }) => `<div class="row g2" style="height:48px;flex:none;border-bottom:1px solid var(--b);padding:0 10px 0 18px">${left}<span class="grow"></span>${right}${usRefresh()}${close ? usClose() : ''}</div>`;
const usSwitch = (on) => usSeg(['Usage', 'Stats'], on, 'font-size:13px');
const usCrumbs = (...items) => items.map((item, index) => `${index ? '<span style="color:var(--ph)">›</span>' : ''}<span class="row g1" style="font-size:13px;${index === 0 ? 'font-weight:600;font-size:15px' : 'color:var(--mu)'}">${item}${index ? ic('chev-down', 'xs') : ''}</span>`).join('');
const usUsageHead = (opts = {}) => usHead({ left: opts.switch === false ? usCrumbs('Usage', 'All machines') : `${usSwitch('Usage')}<span style="width:6px"></span>${usCrumbs('All machines')}`, ...opts });
const usStatsHead = ({ range = '30d', metric = 'Cost', ...opts } = {}) => usHead({
  left: opts.switch === false ? usCrumbs('Stats', 'All machines', 'All agents') : `${usSwitch('Stats')}<span style="width:6px"></span>${usCrumbs('All machines', 'All agents')}`,
  right: `<span class="xs" style="color:var(--ph);margin-right:6px">Nov 11 – Dec 10</span>${usSeg(['24h', '7d', '30d', '90d'], range)}${metric ? usSeg(['Cost', 'Tokens'], metric) : ''}`,
  ...opts,
});
const usBody = (inner, style = '') => `<div class="grow" style="overflow:hidden;padding:18px 24px;position:relative;${style}">${inner}</div>`;
const usH2 = (text, end = '') => `<div class="row" style="font-size:13px;font-weight:500;margin:0 0 8px">${text}<span class="grow"></span>${end}</div>`;

// The usage tables (today's, from the usage round's topic 2 A), with every machine's accounts.
const usTable = (agent, { machines = true, compact = false } = {}) => {
  const accounts = usAccountsOf(agent);
  const labels = accounts[0].windows.map((window) => window.label);
  const rowH = compact ? 40 : 48;
  const head = `<div class="row xs" style="height:26px;padding:0 14px;color:var(--mu);border-bottom:1px solid var(--b)"><span class="grow">Account</span>${labels.map((label) => `<span style="width:150px;margin-left:20px">${label}</span>`).join('')}<span style="width:22px"></span></div>`;
  const pooled = accounts.length > 1 ? `<div class="row" style="height:${rowH - 6}px;padding:0 14px;border-bottom:1px solid var(--b);background:rgba(255,255,255,.02);font-size:13px"><span class="grow">All ${accounts.length} accounts</span>${labels.map((label, column) => {
    const left = Math.round(accounts.reduce((sum, account) => sum + account.windows[column].left, 0) / accounts.length);
    return `<span style="width:150px;margin-left:20px"><div style="margin-bottom:5px">${left}%</div>${usBar(left, 'var(--ac)')}</span>`;
  }).join('')}<span style="width:22px"></span></div>` : '';
  const rows = accounts.map((account, index) => `<div class="row" style="height:${rowH}px;padding:0 14px;${index < accounts.length - 1 ? 'border-bottom:1px solid var(--b)' : ''}">${usAvatar(account)}<div class="grow" style="margin-left:10px;min-width:0"><div style="font-size:13px">${account.name}</div><div class="row g2 xs" style="color:var(--ph);margin-top:2px;white-space:nowrap">${account.plan}${account.name !== account.email ? ` · ${account.email}` : ''}${machines ? `<span style="width:4px"></span>${usMachineTags(account.machines)}` : ''}</div></div>${account.windows.map((window) => `<span style="margin-left:20px">${usCell({ ...window, note: '' })}</span>`).join('')}<span style="width:22px;text-align:right;color:var(--ph)">${ic('chev-right', 'xs')}</span></div>`).join('');
  return `<div class="row g2" style="font-size:14px;margin:0 0 8px">${usGlyph(agent)}${US_AGENTS[agent].name}${accounts.length > 1 ? usMuted(`${accounts.length} accounts`) : ''}</div><div style="border:1px solid var(--b);border-radius:8px;background:rgba(255,255,255,.015);margin-bottom:16px">${head}${pooled}${rows}</div>`;
};

// A stacked bar chart of the days, per agent.
const usBars = ({ w = 560, h = 180, agents = US_ORDER, days = US_DAYS, labels = US_DAY_LABELS, mode = 'stack' } = {}) => {
  const totals = days.map((day) => agents.reduce((sum, agent) => sum + day[agent], 0));
  const peak = Math.max(...totals);
  const gap = 3;
  const barW = (w - 36 - gap * days.length) / days.length;
  const plotH = h - 22;
  const grid = [0.25, 0.5, 0.75, 1].map((f) => `<div style="position:absolute;left:36px;right:0;top:${plotH - plotH * f}px;border-top:1px dashed rgba(255,255,255,.06)"></div><div class="xs" style="position:absolute;left:0;top:${plotH - plotH * f - 7}px;color:var(--ph)">$${Math.round(peak * f)}</div>`).join('');
  const bars = days.map((day, index) => {
    let y = 0;
    const segments = agents.map((agent) => {
      const height = (day[agent] / peak) * plotH;
      const segment = `<i style="position:absolute;left:0;right:0;bottom:${y}px;height:${Math.max(0, height - (height > 2 ? 1 : 0))}px;background:${US_AGENTS[agent].color};${mode === 'stack' ? '' : ''}"></i>`;
      y += height;
      return segment;
    }).join('');
    return `<div style="position:absolute;left:${36 + index * (barW + gap)}px;width:${barW}px;bottom:22px;height:${plotH}px">${segments}</div>`;
  }).join('');
  const ticks = [0, 7, 14, 21, 29].map((index) => `<div class="xs" style="position:absolute;bottom:2px;left:${36 + index * (barW + gap) - 8}px;color:var(--ph);white-space:nowrap">${labels[index]}</div>`).join('');
  return `<div style="position:relative;width:${w}px;height:${h}px">${grid}${bars}${ticks}</div>`;
};
// Lines per agent, as t3code's UsageProviderChart draws them.
const usLines = ({ w = 560, h = 180, agents = US_ORDER } = {}) => {
  const plotH = h - 22;
  const peak = Math.max(...US_DAYS.map((day) => Math.max(...agents.map((agent) => day[agent]))));
  const x = (index) => 36 + (index / 29) * (w - 40);
  const paths = agents.map((agent) => {
    const points = US_DAYS.map((day, index) => `${x(index).toFixed(1)},${(plotH - (day[agent] / peak) * plotH).toFixed(1)}`);
    return `<polyline points="${points.join(' ')}" fill="none" stroke="${US_AGENTS[agent].color}" stroke-width="1.8" stroke-linejoin="round"/>`;
  }).join('');
  const area = (() => {
    const agent = agents[0];
    const points = US_DAYS.map((day, index) => `${x(index).toFixed(1)},${(plotH - (day[agent] / peak) * plotH).toFixed(1)}`);
    return `<polygon points="${x(0)},${plotH} ${points.join(' ')} ${x(29)},${plotH}" fill="${US_AGENTS[agent].color}" opacity=".12"/>`;
  })();
  const grid = [0.25, 0.5, 0.75, 1].map((f) => `<line x1="36" x2="${w}" y1="${plotH - plotH * f}" y2="${plotH - plotH * f}" stroke="rgba(255,255,255,.06)" stroke-dasharray="3 3"/><text x="0" y="${plotH - plotH * f + 4}" fill="#878a98" font-size="11">$${Math.round(peak * f)}</text>`).join('');
  const ticks = [0, 7, 14, 21, 29].map((index) => `<text x="${x(index) - (index === 29 ? 34 : 14)}" y="${h - 4}" fill="#878a98" font-size="11">${US_DAY_LABELS[index]}</text>`).join('');
  return `<svg width="${w}" height="${h}" style="display:block">${grid}${area}${paths}${ticks}</svg>`;
};
// A row's own days, as a small line.
const usSpark = (agent, { w = 170, h = 26 } = {}) => {
  const values = US_DAYS.map((day) => day[agent]);
  const peak = Math.max(...values);
  return `<svg width="${w}" height="${h}" style="display:block"><polyline fill="none" stroke="${US_AGENTS[agent].color}" stroke-width="1.5" points="${values.map((value, index) => `${((index / 29) * (w - 2) + 1).toFixed(1)},${(h - 2 - (value / peak) * (h - 4)).toFixed(1)}`).join(' ')}"/></svg>`;
};
const usLegend = (agents = US_ORDER) => `<div class="row g3 xs" style="color:var(--mu);flex-wrap:wrap">${agents.map((agent) => `<span class="row g1">${usDot(US_AGENTS[agent].color)}${US_AGENTS[agent].name}</span>`).join('')}</div>`;

// A share bar split by kind, as t3code's UsageShareBar.
const usShare = (label, segments, { w = '100%' } = {}) => {
  const total = segments.reduce((sum, [, value]) => sum + value, 0);
  return `<div style="width:${w}"><div class="row xs" style="color:var(--mu);margin-bottom:6px">${label}</div><div class="row" style="height:8px;border-radius:4px;overflow:hidden;gap:2px">${segments.map(([, value, color]) => `<i style="flex:${value / total};height:100%;background:${color}"></i>`).join('')}</div><div class="row g3 xs" style="margin-top:6px;color:var(--mu);flex-wrap:wrap">${segments.map(([name, value, color, text]) => `<span class="row g1">${usDot(color, 7)}${name} <span style="color:var(--t)">${text}</span></span>`).join('')}</div></div>`;
};
const US_TOKEN_TYPES = [['Cache read', 1620, 'rgba(220,224,229,.30)', '1.62B'], ['Cache write', 112, 'rgba(220,224,229,.72)', '112M'], ['Input', 98.4, 'rgba(220,224,229,.55)', '98.4M'], ['Output', 31.6, 'rgba(220,224,229,.95)', '31.6M']];
const US_COST_TYPES = [['Cache read', 486.2, 'rgba(220,224,229,.30)', '$486.20'], ['Cache write', 301.85, 'rgba(220,224,229,.72)', '$301.85'], ['Input', 166.3, 'rgba(220,224,229,.55)', '$166.30'], ['Output', 330.02, 'rgba(220,224,229,.95)', '$330.02']];

// A figure: its label over its value.
const usFigure = (label, value, { size = 18, sub = '' } = {}) => `<div><div class="xs" style="color:var(--mu)">${label}</div><div style="font-size:${size}px;font-weight:600;margin-top:2px;font-variant-numeric:tabular-nums">${value}</div>${sub ? `<div class="xs" style="color:var(--ph);margin-top:1px">${sub}</div>` : ''}</div>`;

// The breakdown table, t3code's: # · name with a share bar under it · cost · share · tokens, plus agentZ's cache hit.
const usBreakdownTable = (rows, { hit = true, limit = 6, metric = 'cost', after = {} } = {}) => {
  const peak = Math.max(...rows.map((row) => (metric === 'cost' ? row.cost || 0 : row.tokens)));
  const total = rows.reduce((sum, row) => sum + (metric === 'cost' ? row.cost || 0 : row.tokens), 0);
  return `<div style="font-size:13px"><div class="row xs" style="height:26px;color:var(--mu);border-bottom:1px solid var(--b)"><span style="width:22px">#</span><span class="grow">${rows.head || 'Model'}</span><span style="width:84px;text-align:right">Cost</span><span style="width:56px;text-align:right">Share</span><span style="width:70px;text-align:right">Tokens</span>${hit ? '<span style="width:70px;text-align:right">Cache hit</span>' : ''}</div>
  ${rows.slice(0, limit).map((row, index) => {
    const value = metric === 'cost' ? row.cost || 0 : row.tokens;
    return `<div class="row" style="height:38px;border-bottom:1px solid var(--bv);color:var(--mu);font-variant-numeric:tabular-nums"><span style="width:22px" class="xs">${index + 1}</span><span class="grow col" style="min-width:0"><span class="row g2" style="color:var(--t)">${row.icon || ''}${row.name}${row.tag ? `<span class="xs" style="color:var(--ph)">${row.tag}</span>` : ''}</span>${value ? `<span style="margin-top:5px;width:${Math.max(4, (value / peak) * 180)}px;height:2px;border-radius:2px;background:${row.color || 'var(--ac)'}"></span>` : ''}</span><span style="width:84px;text-align:right;${row.cost === null ? 'color:var(--warn)' : 'color:var(--t)'}">${usMoney(row.cost)}</span><span style="width:56px;text-align:right">${value ? `${Math.round((value / total) * 100)}%` : '—'}</span><span style="width:70px;text-align:right">${usTokens(row.tokens)}</span>${hit ? `<span style="width:70px;text-align:right">${row.hit}%</span>` : ''}</div>${after[index] || ''}`;
  }).join('')}</div>`;
};
const usModelRows = () => Object.assign(US_STATS.models.map((model) => ({ name: model.model, icon: usGlyph(model.agent, 14), cost: model.cost, tokens: model.tokens, hit: model.hit, color: US_AGENTS[model.agent].color })), { head: 'Model' });
const usAgentRows = () => Object.assign(US_STATS.agents.map((agent) => ({ name: US_AGENTS[agent.id].name, icon: usGlyph(agent.id, 14), cost: agent.cost, tokens: agent.tokens, hit: agent.hit, color: US_AGENTS[agent.id].color, tag: `${agent.sessions} sessions` })), { head: 'Agent' });
const usMachineRows = () => Object.assign(US_STATS.machines.map(([name, cost, tokens, sessions]) => ({ name, icon: ic(name === 'This Mac' ? 'laptop' : 'server', 'xs mu'), cost, tokens, hit: 89, tag: `${sessions} sessions` })), { head: 'Machine' });
const usProjectRows = () => Object.assign(US_STATS.projects.map(([name, cost, tokens]) => ({ name, icon: name === 'Chats' ? ic('chat', 'xs mu') : '<span class="mono g" style="width:14px;height:14px;font-size:7px">' + name.slice(0, 2).toUpperCase() + '</span>', cost, tokens, hit: 88 })), { head: 'Project' });
const usAccountRows = () => Object.assign(US_STATS.accounts.map(([agent, name, cost, tokens]) => ({ name, icon: usGlyph(agent, 14), cost, tokens, hit: 89, color: US_AGENTS[agent].color })), { head: 'Account' });

// The per-agent list at the left of t3code's page.
const usAgentList = ({ metric = 'cost' } = {}) => US_STATS.agents.map((agent) => {
  const share = metric === 'cost' ? Math.round((agent.cost / 1284.37) * 100) : Math.round((agent.tokens / 1862) * 100);
  return `<div style="margin-bottom:12px"><div class="row g2" style="font-size:13px;white-space:nowrap">${usDot(US_AGENTS[agent.id].color)}${usGlyph(agent.id, 14)}<span class="trunc">${US_AGENTS[agent.id].name}</span><span class="grow"></span><span style="font-weight:500">${metric === 'cost' ? usMoney(agent.cost) : usTokens(agent.tokens)}</span></div><div class="xs" style="color:var(--ph);margin:2px 0 0 30px;white-space:nowrap">${agent.sessions} sessions · ${metric === 'cost' ? `${share}% of cost · ${usTokens(agent.tokens)}` : `${share}% of tokens · ${usMoney(agent.cost)}`}${agent.unpriced && metric === 'cost' ? ' · some unpriced' : ''}</div></div>`;
}).join('');
const usBigTotal = ({ metric = 'cost', note = true } = {}) => `<div style="font-size:34px;font-weight:600;font-variant-numeric:tabular-nums;line-height:1.1">${metric === 'cost' ? US_STATS.cost : US_STATS.tokens}</div><div class="row g1 xs" style="color:var(--mu);margin:4px 0 18px">${US_STATS.sessions} sessions${metric === 'cost' && note ? ` · API estimate ${ic('info', 'xs')}` : ''}</div>`;
const usTotalsRow = ({ hit = false } = {}) => `<div class="row" style="gap:28px">${[['Processed tokens', US_STATS.tokens], ['Cached input', US_STATS.cached], ['Uncached input', US_STATS.uncached], ['Output', US_STATS.output], ...(hit ? [['Cache hit rate', US_STATS.hit]] : []), ['Cache savings', US_STATS.savings]].map(([label, value]) => usFigure(label, value, { size: 16 })).join('')}</div>`;

// A header with what opens under it.
const usHeadFrame = (inner, { h = 200 } = {}) => frame(`<div class="col" style="height:100%">${inner}</div>`, { w: 980, h });
const usMenu = (items, style) => `<div class="menu" style="${style}">${items.map((item) => item === '—' ? '<div class="hr"></div>' : `<div class="it ${item.hl ? 'hl' : ''}">${item.check ? ic('check', 'xs') : '<span style="width:12px"></span>'}${item.icon ? ic(item.icon, 'xs') : ''}${item.label}${item.kb ? `<span class="kb">${item.kb}</span>` : ''}</div>`).join('')}</div>`;
