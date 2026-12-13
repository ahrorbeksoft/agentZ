// Account sync: an agent's account cards and lines as settings_page draws them (account_card.rs,
// accounts_tab.rs), their ⋯ menu, the machine picker, login terminals, and small diagrams of
// machines for the behavior topics. Loaded after board/mock.js and
// ../network-access/mock-network.js (Settings rows, switches, dialogs); names start with as.

Object.assign(ICONS, {
  refresh: '<path d="M3 12a9 9 0 0 1 9-9 9.75 9.75 0 0 1 6.74 2.74L21 8"/><path d="M21 3v5h-5"/><path d="M21 12a9 9 0 0 1-9 9 9.75 9.75 0 0 1-6.74-2.74L3 16"/><path d="M8 16H3v5"/>',
  dots: '<circle cx="12" cy="12" r="1"/><circle cx="19" cy="12" r="1"/><circle cx="5" cy="12" r="1"/>',
  'arrow-right': '<path d="M5 12h14"/><path d="m12 5 7 7-7 7"/>',
  'chev-right': '<path d="m9 18 6-6-6-6"/>',
  check: '<path d="M20 6 9 17l-5-5"/>',
  bolt: '<path d="M4 14a1 1 0 0 1-.78-1.63l9.9-10.2a.5.5 0 0 1 .86.46l-1.92 6.02A1 1 0 0 0 13 10h7a1 1 0 0 1 .78 1.63l-9.9 10.2a.5.5 0 0 1-.86-.46l1.92-6.02A1 1 0 0 0 11 14z"/>',
  route: '<circle cx="6" cy="19" r="3"/><path d="M9 19h8.5a3.5 3.5 0 0 0 0-7h-11a3.5 3.5 0 0 1 0-7H15"/><circle cx="18" cy="5" r="3"/>',
  ext: '<path d="M15 3h6v6"/><path d="M10 14 21 3"/><path d="M18 13v6a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V8a2 2 0 0 1 2-2h6"/>',
  copy: '<rect width="14" height="14" x="8" y="8" rx="2" ry="2"/><path d="M4 16c-1.1 0-2-.9-2-2V4c0-1.1.9-2 2-2h10c1.1 0 2 .9 2 2"/>',
  cloud: '<path d="M17.5 19H9a7 7 0 1 1 6.71-9h1.79a4.5 4.5 0 1 1 0 9Z"/>',
  ban: '<circle cx="12" cy="12" r="10"/><path d="m4.9 4.9 14.2 14.2"/>',
});

// The demo: your own machines. This Mac at home is where the accounts were logged in; proton is
// a VPS on your tailnet; devbox1 is a Linux box at home, over SSH.
const AS_PEOPLE = {
  claude: { name: 'dana@northwind.dev', plan: 'Max', hue: 28, agent: 'Claude Agent', glyph: '✻', version: 'v0.31.0 · ACP wrapper for Anthropic’s Claude' },
  codex: { name: 'dana.k@gmail.com', plan: 'Plus', hue: 200, agent: 'Codex', glyph: '◎' },
  devin: { name: 'dana@northwind.dev', plan: 'Pro', hue: 150, agent: 'Devin', glyph: 'D' },
  agy: { name: 'Personal', plan: '', hue: 260, agent: 'Antigravity', glyph: '✦', version: 'agy 1.5.26' },
};

const asAvatar = (letter, hue, size = 28) => `<span style="width:${size}px;height:${size}px;border-radius:50%;flex:none;display:inline-grid;place-items:center;font-size:${Math.round(size * 0.43)}px;font-weight:600;color:#1b1f26;background:hsl(${hue} 55% 70%)">${letter.toUpperCase()}</span>`;
const asTag = (text, color = 'mu', icon = '') => `<span class="xs none row" style="gap:3px;padding:1px 6px;border-radius:4px;background:var(--hov);color:var(--${color});white-space:nowrap">${icon ? ic(icon, 'xs') : ''}${text}</span>`;
const asAgo = (text) => `<span class="xs" style="color:var(--ph);white-space:nowrap">${text}</span>`;
const asMore = (on = false) => `<span class="ibtn sm ${on ? 'on' : ''}" style="width:22px;height:22px">${ic('dots', 'sm')}</span>`;
const asCheck = (on, dim = false) => `<span style="width:14px;height:14px;border-radius:3px;flex:none;display:inline-grid;place-items:center;${on ? 'background:var(--ac);color:#1b1f26' : 'border:1px solid var(--b)'};${dim ? 'opacity:.45' : ''}">${on ? ic('check', 'xs') : ''}</span>`;

// A limit as the card draws it: name, bar, what's left and when it resets.
const asBar = (label, left, resets) => `<div class="row" style="gap:12px;font-size:13px"><span class="mu" style="width:70px">${label}</span><span style="width:76px">${left}% left</span><span style="flex:1;height:5px;border-radius:3px;background:#3b414c;position:relative;overflow:hidden"><i style="position:absolute;inset:0 ${100 - left}% 0 0;background:${left <= 45 ? 'var(--warn)' : 'var(--ok)'};border-radius:3px"></i></span><span style="width:70px;color:var(--ph);font-size:12px;text-align:right">${resets}</span></div>`;
const AS_LIMITS = {
  claude: [['Session', 62, '↻ 2h 10m'], ['Weekly', 39, '↻ 3d 4h']],
  codex: [['Session', 81, '↻ 3h 40m'], ['Weekly', 55, '↻ 5d 1h']],
  devin: [['Daily', 70, '↻ 9h'], ['Weekly', 48, '↻ 4d']],
  agy: [['5-hour', 90, '↻ 4h'], ['Weekly', 72, '↻ 6d']],
};

// The account card (account_card.rs): avatar, name and tags, its detail line, when it was
// read, ⋯; its limits under the name; then rows (When a limit is reached, and what an option
// adds) each under a rule.
function asCard(kind, { tags = '', detail, detailColor = 'mu', ago = 'read 2m ago', more = false, rows = [], limits = true, after = '' } = {}) {
  const p = AS_PEOPLE[kind];
  const line = detail === undefined ? p.plan : detail;
  return `<div class="card" style="position:relative">
    <div class="row" style="padding:12px 16px;gap:12px">${asAvatar(p.name[0], p.hue)}<div class="col grow" style="gap:2px"><span class="row g2" style="min-width:0"><span class="trunc">${p.name}</span>${tags}</span>${line ? `<span class="sm" style="color:var(--${detailColor})">${line}</span>` : ''}</div>${ago ? asAgo(ago) : ''}${asMore(more)}</div>
    ${limits ? `<div class="col" style="gap:10px;padding:2px 16px 14px 56px">${AS_LIMITS[kind].map((l) => asBar(...l)).join('')}</div>` : ''}
    ${rows.map((row) => `<div style="border-top:1px solid var(--b)">${row}</div>`).join('')}${after}</div>`;
}
const asAtLimit = () => naRow('When a limit is reached', '', naDd('Stop'), { pad: '8px 16px 8px 56px' });

// The agent page's header (agent_page.rs): its icon, name and Logged in, version, ⋯; and, as
// Sharing and Skills have, the machine picker (shown here so it's clear which machine it is).
const asAgentHeader = (kind, machine) => {
  const p = AS_PEOPLE[kind];
  return `<div class="row" style="gap:14px"><span style="width:50px;height:50px;border-radius:10px;border:1px solid var(--b);display:grid;place-items:center;font-size:24px;color:#e07a5f;flex:none">${p.glyph}</span><div class="col grow" style="gap:4px"><span class="row g2"><span class="b6" style="font-size:17px">${p.agent}</span><span class="xs row g1" style="padding:1px 6px;border-radius:4px;background:rgba(161,193,129,.12);color:var(--ok)"><i style="width:5px;height:5px;border-radius:50%;background:var(--ok)"></i>Logged in</span></span><span class="sm mu">${p.version}</span></div>${naDd(machine, { icon: ic(machine === 'This Mac' ? 'laptop' : 'server', 'sm mu') })}<span class="ibtn" style="border:1px solid var(--b);width:30px;height:28px">${ic('more', 'sm')}</span></div>`;
};

// The agent's page around its cards: header, tabs, "Accounts" with Add Account.
function asAgentPage(kind, body, { w = 720, machine = 'This Mac' } = {}) {
  const p = AS_PEOPLE[kind];
  return `<div class="col" style="width:${w}px;padding:22px 32px 28px;gap:16px">
    ${asAgentHeader(kind, machine)}
    <div class="row" style="gap:18px;border-bottom:1px solid var(--b);font-size:13px">${['Account', 'Defaults', 'Models', 'Environment', 'Threads'].map((t, i) => `<span style="padding:0 0 8px;${i === 0 ? 'color:var(--t);border-bottom:2px solid var(--ac)' : 'color:var(--mu)'}">${t}</span>`).join('')}</div>
    <div class="row" style="justify-content:space-between;min-height:24px"><span class="b6">Accounts</span>${naBtn('Add Account', { icon: 'plus', ghost: true })}</div>
    ${body}</div>`;
}

// Several accounts are lines, one table; a line opens its card in a dialog.
function asLines(lines) {
  const head = `<div class="row" style="padding:8px 16px;gap:16px;font-size:11px;color:var(--mu)"><span class="grow">Account</span><span style="width:110px">Session</span><span style="width:110px">Weekly</span><span style="width:12px"></span></div>`;
  const cell = (pct, reset) => `<span class="col" style="width:110px;gap:4px"><span class="row" style="justify-content:space-between;font-size:12px"><span>${pct}</span><span style="color:var(--ph);font-size:10.5px">↻ ${reset}</span></span><span style="height:3px;border-radius:2px;background:#3b414c;position:relative"><i style="position:absolute;inset:0 ${100 - parseInt(pct, 10)}% 0 0;border-radius:2px;background:${parseInt(pct, 10) <= 45 ? 'var(--warn)' : 'var(--ok)'}"></i></span></span>`;
  return `<div class="card">${head}${lines.map(({ kind, name, hue, tags = '', detail = '', s = '62%', wk = '39%' }) => `<div class="row" style="border-top:1px solid var(--b);padding:10px 16px;gap:16px"><span class="row g2 grow" style="min-width:0">${asAvatar(name[0], hue, 22)}<span class="col" style="gap:1px;min-width:0"><span class="row g2"><span class="trunc">${name}</span>${tags}</span>${detail ? `<span class="xs mu trunc">${detail}</span>` : ''}</span></span>${cell(s, '2h 20m')}${cell(wk, '3d 4h')}${ic('chev-right', 'xs mu')}</div>`).join('')}</div>`;
}

// A menu at a spot: items are [label, {icon, hl, dis, danger, kb, check, sub}] or 'hr' or {lbl}.
const AS_MENU_ICONS = { 'Rename…': 'pencil', 'Use for New Threads': 'star', Color: 'palette', 'Refresh Usage': 'refresh', 'Open Usage Page': 'external', 'Show in Finder': 'folder', 'Remove Account…': 'trash', 'Sync to Machines…': 'share', 'Sync Now': 'refresh', 'Remove from proton…': 'trash', 'Log Out': 'external', 'Network Exit': 'route' };
function asMenu(items, style, width = 230) {
  return `<div class="menu" style="${style};width:${width}px;padding:4px">${items.map((item) => {
    if (item === 'hr') return '<div class="hr"></div>';
    if (item.lbl) return `<div class="lbl">${item.lbl}</div>`;
    const [label, options = {}] = item;
    const o = { icon: AS_MENU_ICONS[label], ...options };
    return `<div class="it ${o.hl ? 'hl' : ''} ${o.dis ? 'dis' : ''} ${o.danger ? 'danger' : ''}">${o.check !== undefined ? `<span style="width:14px;display:inline-grid;place-items:center;color:var(--t)">${o.check ? ic('check', 'xs') : ''}</span>` : o.icon ? ic(o.icon, 'sm') : ''}<span class="grow">${label}</span>${o.kb ? `<span class="kb">${o.kb}</span>` : ''}${o.sub ? ic('chev-right', 'xs mu') : ''}</div>`;
  }).join('')}</div>`;
}
const AS_MENU_TODAY = [['Rename…'], ['Use for New Threads'], ['Color', { sub: true }], 'hr', ['Refresh Usage', { kb: 'read 2m ago' }], ['Open Usage Page'], ['Show in Finder'], 'hr', ['Log Out'], ['Remove Account…', { danger: true }]];

// The settings window around a piece: the page on the editor background.
const asWin = (html, { w = 760, h = 520 } = {}) => naPiece(html, { w, h });
const asDim = (page, over, { w = 760, h = 520, at = '' } = {}) => `<div class="m" style="width:${w}px;height:${h}px;background:var(--ed);position:relative;overflow:hidden"><div style="position:absolute;inset:0;opacity:.55">${page}</div><div class="modal-back"></div>${at ? `<div style="position:absolute;${at};z-index:16">${over}</div>` : `<div style="position:absolute;inset:0;display:grid;place-items:center;z-index:16">${over}</div>`}</div>`;

// The account dialog (CardPlace::Dialog, 600 px): the card with × to close it.
const asCardDialog = (card) => `<div style="position:relative;width:600px;box-shadow:0 10px 30px rgba(0,0,0,.45);border-radius:8px">${card}</div>`;

// The machine picker: a machine per line with a checkbox, its route, and under a checked one the
// switch for routing AI traffic.
const AS_TARGETS = [
  { key: 'proton', icon: 'server', name: 'proton', line: 'Tailscale · Connected' },
  { key: 'devbox', icon: 'server', name: 'devbox1', line: 'SSH · Connected' },
  { key: 'studio', icon: 'monitor', name: 'studio', line: 'Switched off', off: true },
];
function asTargetRows({ checked = ['proton'], route = ['proton'], compact = false, source = 'This Mac', note = '' } = {}) {
  return AS_TARGETS.map((m) => {
    const on = checked.includes(m.key);
    const sub = on ? `<div class="row" style="gap:10px;padding:4px 0 2px 46px"><span class="col grow" style="gap:1px"><span class="sm">Route AI traffic through ${source}</span>${compact ? '' : `<span class="xs" style="color:var(--ph)">Claude’s requests leave from ${source}’s internet connection; git, npm and the rest go direct.</span>`}</span>${asSwitch(route.includes(m.key))}</div>${m.key === 'proton' && note ? `<div style="padding:2px 0 2px 46px">${note}</div>` : ''}` : '';
    return `<div class="col" style="padding:8px 12px;${m.off ? 'opacity:.5' : ''}"><div class="row" style="gap:10px">${asCheck(on, m.off)}${ic(m.icon, 'sm mu')}<span class="col grow" style="gap:1px"><span>${m.name}</span><span class="xs" style="color:var(--ph)">${m.line}</span></span>${on ? asAgo('synced 2m ago') : ''}</div>${sub}</div>`;
  }).join('<div style="height:1px;background:var(--bv)"></div>');
}

// A terminal block, as login terminals draw under the login buttons.
const asTerm = (lines, { h = 150 } = {}) => `<div class="term" style="flex:none;height:${h}px;border:1px solid var(--b);border-radius:6px;white-space:pre-wrap;overflow:hidden">${lines.join('\n')}</div>`;

// A box per machine and arrows between them, for the behavior topics.
const asBox = (icon, name, sub, { accent = false, w = 170, extra = '' } = {}) => `<div class="col" style="width:${w}px;padding:10px 12px;gap:4px;border:1px solid ${accent ? 'var(--bf)' : 'var(--b)'};border-radius:8px;background:var(--panel);flex:none"><span class="row g2">${ic(icon, 'sm mu')}<span>${name}</span></span><span class="xs" style="color:var(--ph);line-height:1.4">${sub}</span>${extra}</div>`;
const asArrow = (label, { color = 'mu', dashed = false, w = 120, back = false } = {}) => `<div class="col" style="width:${w}px;align-items:center;gap:3px;flex:none"><span class="xs" style="color:var(--${color});text-align:center;line-height:1.3">${label}</span><span class="row" style="width:100%;color:var(--${color})">${back ? ic('arrow-left', 'xs') : ''}<i style="flex:1;border-top:1.5px ${dashed ? 'dashed' : 'solid'} currentColor"></i>${back ? '' : ic('arrow-right', 'xs')}</span></div>`;
const asDiagram = (html, { w = 860, h = 200, caption = '' } = {}) => `<div class="m" style="width:${w}px;height:${h}px;box-sizing:border-box;background:var(--ed);padding:18px 20px;display:flex;flex-direction:column;gap:14px">${html}${caption ? `<span class="sm mu" style="margin-top:auto;line-height:1.45">${caption}</span>` : ''}</div>`;

// Settings' switch and section, as Sharing draws them (blue track, dark knob; bold titles).
const asSwitch = (on) => `<span style="width:34px;height:20px;border-radius:10px;flex:none;display:inline-block;position:relative;vertical-align:middle;background:${on ? '#74ade8' : 'transparent'};border:1px solid ${on ? '#74ade8' : 'var(--b)'}"><i style="position:absolute;top:3px;${on ? 'right:3px' : 'left:3px'};width:12px;height:12px;border-radius:50%;background:${on ? '#282c33' : '#6b717d'}"></i></span>`;
const asSection = (title, rows, { right = '', note = '' } = {}) => `<div class="col" style="gap:10px"><div class="row" style="justify-content:space-between;min-height:18px"><span class="b6 row g15">${title}</span>${right}</div><div class="col" style="border:1px solid var(--b);border-radius:8px;background:var(--panel)">${rows.map((row, index) => `<div style="${index < rows.length - 1 ? 'border-bottom:1px solid var(--b)' : ''}">${row}</div>`).join('')}</div>${note ? `<span class="sm mu">${note}</span>` : ''}</div>`;
