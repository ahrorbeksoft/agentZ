// Connections: Settings › Machines' rows as settings_page draws them (after network-access's
// mock), a machine's routes as a list, menus, dialogs, and a thread's window with its title
// bar and composer. Loaded after board/mock.js; names start with cn so they don't clash.

Object.assign(ICONS, {
  wifi: '<path d="M12 20h.01"/><path d="M2 8.82a15 15 0 0 1 20 0"/><path d="M5 12.86a10 10 0 0 1 14 0"/><path d="M8.5 16.43a5 5 0 0 1 7 0"/>',
  network: '<rect x="16" y="16" width="6" height="6" rx="1"/><rect x="2" y="16" width="6" height="6" rx="1"/><rect x="9" y="2" width="6" height="6" rx="1"/><path d="M5 16v-3a1 1 0 0 1 1-1h12a1 1 0 0 1 1 1v3"/><path d="M12 12V8"/>',
  cloud: '<path d="M17.5 19H9a7 7 0 1 1 6.71-9h1.79a4.5 4.5 0 1 1 0 9Z"/>',
  updown: '<path d="m7 15 5 5 5-5"/><path d="m7 9 5-5 5 5"/>',
  'arrow-up-circle': '<circle cx="12" cy="12" r="10"/><path d="m16 12-4-4-4 4"/><path d="M12 16V8"/>',
  rotate: '<path d="M21 12a9 9 0 1 1-9-9c2.52 0 4.93 1 6.74 2.74L21 8"/><path d="M21 3v5h-5"/>',
  disconnected: '<path d="m19 5 3-3"/><path d="m2 22 3-3"/><path d="M6.3 20.3a2.4 2.4 0 0 0 3.4 0L12 18l-6-6-2.3 2.3a2.4 2.4 0 0 0 0 3.4Z"/><path d="M7.5 13.5 10 11"/><path d="M10.5 16.5 13 14"/><path d="m12 6 6 6 2.3-2.3a2.4 2.4 0 0 0 0-3.4l-2.6-2.6a2.4 2.4 0 0 0-3.4 0Z"/>',
  key: '<path d="m15.5 7.5 2.3 2.3a1 1 0 0 0 1.4 0l2.1-2.1a1 1 0 0 0 0-1.4L19 4"/><path d="m21 2-9.6 9.6"/><circle cx="7.5" cy="15.5" r="5.5"/>',
  send: '<path d="M12 19V5"/><path d="m5 12 7-7 7 7"/>',
  info: '<circle cx="12" cy="12" r="10"/><path d="M12 16v-4"/><path d="M12 8h.01"/>',
});

// The demo machines. devbox1 is a Linux box at home, added over SSH: it has every kind of
// route. proton is a VPS added by pairing over Tailscale (no SSH target). mini is a Mac mini
// added over SSH that isn't answering.
const CN_KIND = {
  local: { icon: 'laptop', name: 'Local' },
  lan: { icon: 'wifi', name: 'This network' },
  ts: { icon: 'network', name: 'Tailscale' },
  relay: { icon: 'cloud', name: 'Relay' },
  ssh: { icon: 'terminal', name: 'SSH' },
};
const CN_M = {
  mac: { name: 'This Mac', icon: 'laptop' },
  devbox: { name: 'devbox1', icon: 'server', lan: '192.168.1.40', ts: 'devbox1.tail4c2e.ts.net', relay: 't-3f9a2c41d07b.1lc.uz', ssh: 'root@devbox1' },
  proton: { name: 'proton', icon: 'server', ts: 'proton.tail4c2e.ts.net', relay: 't-91c0e55ab2d4.1lc.uz' },
  mini: { name: 'mini', icon: 'monitor', ssh: 'ahror@mini.local' },
  studio: { name: 'studio', icon: 'monitor' },
};

const cnTag = (text, color = 'mu', bg = 'var(--hov)') => `<span class="xs none" style="padding:1px 6px;border-radius:4px;background:${bg};color:var(--${color});white-space:nowrap">${text}</span>`;
const cnInUse = () => cnTag('In use', 'ok', 'rgba(161,193,129,.14)');
const cnSwitch = (on) => `<span style="width:30px;height:18px;border-radius:9px;flex:none;display:inline-block;position:relative;vertical-align:middle;background:${on ? '#5a7099' : '#353a44'};border:1px solid ${on ? '#6f86b0' : 'var(--b)'}"><i style="position:absolute;top:2px;${on ? 'right:2px' : 'left:2px'};width:12px;height:12px;border-radius:50%;background:${on ? '#e6e9ee' : '#6b717d'}"></i></span>`;
const cnIbtn = (name, { on = false, color = '' } = {}) => `<span class="ibtn ${on ? 'on' : ''}" style="width:24px;height:24px;${color ? `color:var(--${color})` : ''}">${ic(name, 'sm')}</span>`;
const cnBtn = (label, { icon = '', primary = false, ghost = false, sm = true, on = false } = {}) => `<span class="btn ${sm ? 'sm' : ''} ${primary ? 'primary' : ''} ${ghost ? 'ghost' : ''}" style="${on ? 'background:var(--sel);color:var(--t)' : ''}">${icon ? ic(icon, 'xs') : ''}${label}</span>`;
const cnDot = (color, size = 7) => `<span style="width:${size}px;height:${size}px;border-radius:50%;background:var(--${color});display:inline-block;flex:none"></span>`;
const cnMono = (text, color = 'ph') => `<span class="mono-font" style="font-size:11.5px;color:var(--${color})">${text}</span>`;
const cnDd = (label, { icon = '', open = false, w = '' } = {}) => `<span class="row none" style="gap:6px;height:24px;padding:0 6px 0 8px;border-radius:6px;border:1px solid ${open ? 'var(--bf)' : 'var(--b)'};background:var(--hov);white-space:nowrap;font-size:12.5px;${w ? `width:${w}px;justify-content:space-between` : ''}"><span class="row g15">${icon ? ic(icon, 'xs mu') : ''}${label}</span>${ic('updown', 'xs mu')}</span>`;
const cnTip = (html, style) => `<div class="pop" style="${style};padding:6px 9px;font-size:12px;white-space:nowrap;z-index:25">${html}</div>`;
// A context menu: strings are items, '-' a rule, [label] a header, {t, icon, hl, dis, danger, kb, check}.
const cnMenu = (items, style = '') => `<div class="menu" style="${style}">${items.map((item) => {
  if (item === '-') return '<div class="hr"></div>';
  if (Array.isArray(item)) return `<div class="lbl">${item[0]}</div>`;
  const it = typeof item === 'string' ? { t: item } : item;
  return `<div class="it ${it.hl ? 'hl' : ''} ${it.dis ? 'dis' : ''} ${it.danger ? 'danger' : ''}">${it.check === undefined ? '' : `<span style="width:14px;display:inline-flex">${it.check ? ic('check', 'sm') : ''}</span>`}${it.icon ? ic(it.icon, 'sm') : ''}${it.t}${it.kb ? `<span class="kb">${it.kb}</span>` : ''}</div>`;
}).join('')}</div>`;

// Settings' page, section and rows, as render_section and render_rows draw them.
const cnSection = (title, rows, { right = '', note = '' } = {}) => `<div class="col" style="gap:8px"><div class="row" style="justify-content:space-between;min-height:16px"><span class="sm mu row g15">${title}</span>${right}</div><div class="col" style="border:1px solid var(--b);border-radius:8px;background:var(--panel)">${rows.map((row, index) => `<div style="position:relative;${index < rows.length - 1 ? 'border-bottom:1px solid var(--bv)' : ''}">${row}</div>`).join('')}</div>${note ? `<span class="sm mu">${note}</span>` : ''}</div>`;
const cnHeader = (extra = '') => `<span class="row g2">${extra}${cnBtn('Add Machine', { icon: 'plus', ghost: true })}</span>`;
const cnPage = (sections, { w = 720, right = cnHeader(), heading = 'Machines' } = {}) => `<div class="col" style="width:${w}px;padding:22px 32px 28px;gap:20px"><div class="row" style="justify-content:space-between;gap:12px;min-height:28px"><span style="font-size:17px">${heading}</span>${right}</div>${sections.join('')}</div>`;
const cnPiece = (html, { w = 720, h } = {}) => `<div class="m" style="width:${w}px;${h ? `height:${h}px;` : ''}background:var(--ed);position:relative;overflow:hidden">${html}</div>`;

// A route as the machine's line names it today: icon, kind, where in the code font, round trip.
const cnRoute = (kind, where = '', { ms = '', off = false } = {}) => `<span class="row g15 none" style="white-space:nowrap">${ic(CN_KIND[kind].icon, 'xs')}${CN_KIND[kind].name}${where ? ` ${cnMono(where)}` : ''}${ms ? ` · ${ms}` : ''}${off ? ' · <span style="color:var(--ph)">Not reachable</span>' : ''}</span>`;

// A machine's row: its icon, its name over one line, then its buttons; `under` goes below
// the line, inside the row.
const CN_BUTTONS = (key, { more = false } = {}) => (key === 'mac'
  ? cnIbtn('rotate')
  : `${more ? '' : cnIbtn('pencil')}${more ? '' : cnIbtn('trash')}${more ? cnIbtn('more') : ''}${cnSwitch(true)}`);
function cnMachineRow(key, line, { buttons, under = '', dim = false, name } = {}) {
  const m = CN_M[key];
  return `<div class="col" style="padding:10px 16px;${dim ? 'opacity:.6;' : ''}"><div class="row" style="gap:12px"><span class="ibtn none" style="width:28px;height:28px">${ic(m.icon, 'mu')}</span><div class="col grow" style="gap:1px;min-width:0"><span class="row g15">${name || m.name}</span><span class="sm mu row g15" style="flex-wrap:nowrap;min-width:0;overflow:hidden">${line}</span></div><div class="row g1 none">${buttons === undefined ? CN_BUTTONS(key) : buttons}</div></div>${under}</div>`;
}
const cnMacRow = () => cnMachineRow('mac', `${cnRoute('local')} · Connected`);
// The lines today's rows show.
const cnDevboxLine = (extra = '') => `${cnRoute('lan', CN_M.devbox.lan, { ms: '3 ms' })} · Connected${extra}`;
const cnProtonLine = (extra = '') => `${cnRoute('ts', CN_M.proton.ts, { ms: '41 ms' })} · Connected${extra}`;
const cnMiniLine = () => `${cnRoute('ssh', CN_M.mini.ssh)} <span class="trunc" style="color:var(--del);min-width:0">· Reconnecting: ssh: connect to host mini.local port 22: Operation timed out</span>`;
const cnMiniRow = (opts = {}) => cnMachineRow('mini', cnMiniLine(), { buttons: `${cnIbtn('rotate')}${cnIbtn('pencil')}${cnIbtn('trash')}${cnSwitch(true)}`, ...opts });

// One route in a machine's list. `lead` goes before the icon (a grip, a number, a radio),
// `state` is ok, off (didn't answer), unpaired, untried or disabled, `detail` a second line,
// `end` what's at the right.
function cnRouteRow(kind, where, { lead = '', inUse = false, ms = '', state = 'ok', tags = '', detail = '', end = '', found = false, hl = false, h = '', dimmed = false, noStatus = false } = {}) {
  const k = CN_KIND[kind];
  const dim = state === 'disabled' || dimmed;
  const status = noStatus ? '' : state === 'off' ? '<span style="color:var(--ph)">Not reachable</span>'
    : state === 'unpaired' ? '<span style="color:var(--warn)">Not paired</span>'
      : state === 'untried' ? '<span style="color:var(--ph)">Not tried</span>'
        : state === 'disabled' ? '<span style="color:var(--ph)">Off</span>' : ms;
  return `<div class="row" style="gap:8px;padding:5px 8px;border-radius:6px;min-height:${h || (detail ? 40 : 28)}px;${hl ? 'background:var(--hov);' : ''}${dim ? 'opacity:.55;' : ''}">${lead}<span class="none" style="display:inline-flex;color:var(--${inUse ? 't' : 'mu'})">${ic(k.icon, 'sm')}</span><div class="col grow" style="gap:1px;min-width:0"><span class="row g15 sm" style="white-space:nowrap"><span style="color:var(--${inUse ? 't' : 'mu'})">${k.name}</span>${cnMono(where)}${found ? '<span class="xs" style="color:var(--ph)">· found automatically</span>' : ''}${inUse ? cnInUse() : ''}${tags}</span>${detail ? `<span class="xs" style="color:var(--ph);white-space:normal">${detail}</span>` : ''}</div><span class="sm none row g15" style="color:var(--mu);white-space:nowrap">${status}</span>${end}</div>`;
}
const cnGrip = () => `<span class="none" style="display:inline-flex;color:var(--ph)">${ic('grip', 'xs')}</span>`;
const cnNum = (n) => `<span class="xs none" style="width:12px;text-align:right;color:var(--ph)">${n}</span>`;
const cnRadio = (on) => `<span class="none" style="width:14px;height:14px;border-radius:50%;border:1px solid ${on ? 'var(--ac)' : 'var(--b)'};display:inline-grid;place-items:center">${on ? '<i style="width:7px;height:7px;border-radius:50%;background:var(--ac)"></i>' : ''}</span>`;
const cnX = () => `<span class="ibtn sm">${ic('x', 'xs')}</span>`;
const cnAddRoute = (label = 'Add route') => `<span class="row g1 sm none" style="color:var(--mu);padding:4px 8px">${ic('plus', 'xs')}${label}</span>`;
// The list under a machine's row, indented to its name.
const cnRoutes = (rows, { foot = '', head = '', ml = 40 } = {}) => `<div class="col" style="margin:8px 0 0 ${ml}px;padding-top:6px;border-top:1px solid var(--bv);gap:1px">${head}${rows.join('')}${foot}</div>`;
// devbox1's four routes, in today's order, with the same numbers everywhere.
const CN_DEVBOX_ROUTES = [
  ['lan', CN_M.devbox.lan, { inUse: true, ms: '3 ms', found: true }],
  ['ts', CN_M.devbox.ts, { ms: '24 ms', found: true }],
  ['relay', CN_M.devbox.relay, { ms: '96 ms' }],
  ['ssh', CN_M.devbox.ssh, { ms: '31 ms' }],
];
const cnDevboxRoutes = (each = () => ({}), opts = {}) => cnRoutes(CN_DEVBOX_ROUTES.map(([kind, where, base], index) => cnRouteRow(kind, where, { ...base, ...each(kind, index) })), opts);
const cnRoutesButton = (count, open = false) => `<span class="btn sm ${open ? '' : 'ghost'}" style="${open ? 'background:var(--sel)' : ''}">${count} ${count === 1 ? 'route' : 'routes'}${ic(open ? 'chev-up' : 'chev-down', 'xs')}</span>`;

// A dialog over the dimmed Machines page.
const cnField = (value, { placeholder = '', focus = false, mono = false } = {}) => `<span style="display:flex;align-items:center;height:28px;padding:0 8px;border-radius:6px;border:1px solid ${focus ? 'var(--bf)' : 'var(--b)'};background:var(--ed);font-size:13px;${mono ? 'font-family:\'IBM Plex Mono\',monospace;font-size:12px;' : ''}color:${value ? 'var(--t)' : 'var(--ph)'}">${value || placeholder}</span>`;
const cnLabeled = (label, field, help = '') => `<div class="col" style="gap:4px"><span class="sm">${label}</span>${field}${help ? `<span class="xs" style="color:var(--ph)">${help}</span>` : ''}</div>`;
const cnTabs = (tabs, active) => `<div class="row none" style="border:1px solid var(--b);border-radius:6px;overflow:hidden;align-self:flex-start;font-size:12.5px">${tabs.map((tab, index) => `<span style="padding:3px 12px;${index === active ? 'background:var(--sel);color:var(--t)' : 'color:var(--mu)'}">${tab}</span>`).join('')}</div>`;
const cnDialog = (title, body, { buttons = '', w = 512, sub = '', note = '' } = {}) => `<div class="pop" style="position:relative;width:${w}px;display:flex;flex-direction:column"><div class="col" style="gap:3px;padding:14px 16px 10px"><span>${title}</span>${sub ? `<span class="sm mu">${sub}</span>` : ''}</div><div class="col" style="gap:12px;padding:0 16px 12px">${body}</div><div class="row g2" style="padding:8px 16px;border-top:1px solid var(--bv)"><span class="sm mu grow" style="white-space:normal">${note}</span>${buttons}</div></div>`;
const cnBackdrop = () => cnPage([cnSection('Machines', [cnMacRow(), cnMachineRow('devbox', cnDevboxLine()), cnMachineRow('proton', cnProtonLine())])]);
const cnOverWindow = (dialog, { w = 720, h = 460 } = {}) => `<div class="m" style="width:${w}px;height:${h}px;background:var(--ed);position:relative;overflow:hidden"><div style="position:absolute;inset:0;opacity:.6">${cnBackdrop()}</div><div class="modal-back"></div><div style="position:absolute;inset:0;display:grid;place-items:center;z-index:16">${dialog}</div></div>`;

// A thread's window: the title bar (with what `title` adds at its right), a narrow sidebar,
// the conversation, and the composer with what sits `above` it.
const CN_THREADS = [
  ['Split machines_page.rs', 'working', 'devbox1'],
  ['Fix flaky handoff test', 'done', 'devbox1'],
  ['Pair browsers with a code', 'awaiting', 'This Mac'],
  ['Tailscale serve for HTTPS', '', 'proton'],
];
const cnComposer = ({ disabled = false, text = '', status = '' } = {}) => `<div class="col" style="border:1px solid var(--b);border-radius:12px;background:var(--panel);padding:10px 12px;gap:10px;${disabled ? 'opacity:.55;' : ''}"><span style="font-size:13.5px;color:${text ? 'var(--t)' : 'var(--ph)'}">${text || 'Message Claude Agent…'}</span><div class="row g2 sm mu">${ic('plus', 'sm')}<span>Opus 5.5</span><span class="grow"></span>${status}<span style="width:24px;height:24px;border-radius:50%;background:${disabled ? 'var(--hov)' : 'var(--ac)'};display:inline-grid;place-items:center;color:#1b1f26">${ic('send', 'sm')}</span></div></div>`;
const cnOffline = (title, text) => `<div class="row" style="gap:10px;padding:10px 14px;border-top:1px solid rgba(222,193,132,.35);background:rgba(222,193,132,.07);align-items:flex-start"><span style="color:var(--warn);display:inline-flex;margin-top:1px">${ic('disconnected', 'sm')}</span><div class="col" style="gap:2px"><span class="sm">${title}</span><span class="sm mu" style="white-space:normal">${text}</span></div></div>`;
function cnThread({ w = 860, h = 470, title = '', foot = cnComposer(), over = '', turn = true } = {}) {
  const rows = CN_THREADS.map(([name, state, machine], index) => `<div class="row g15" style="height:30px;padding:0 10px;margin:0 6px;border-radius:6px;${index === 0 ? 'background:var(--sel);' : ''}">${state ? dot(state) : '<span style="width:6px"></span>'}<span class="grow trunc" style="font-size:13px">${name}</span><span class="xs" style="color:var(--ph)">${machine}</span></div>`).join('');
  return `<div class="m win" style="width:${w}px;height:${h}px"><div class="titlebar">${lights()}${ic('sidebar', 'sm mu')}<span class="grow"></span>${title}</div><div class="body" style="position:relative"><div class="col none" style="width:230px;background:var(--panel);border-right:1px solid var(--b)"><div class="row g15" style="height:36px;padding:0 12px;font-size:13px;color:var(--mu)">${ic('folder', 'xs')}agentZ${ic('chev-down', 'xs')}<span class="grow"></span>${ic('plus', 'sm')}</div><div class="col" style="gap:1px">${rows}</div></div><div class="col grow" style="min-height:0"><div class="row g15" style="height:36px;padding:0 16px;border-bottom:1px solid var(--bv);font-size:13px;flex:none"><span>Split machines_page.rs</span><span class="xs row g1" style="color:var(--ph)">${ic('server', 'xs')}devbox1</span></div><div class="col grow" style="padding:16px 24px;gap:12px;font-size:13px;line-height:1.5;min-height:0;overflow:hidden"><div style="align-self:flex-end;background:var(--hov);border-radius:10px;padding:7px 12px">Split the page by feature, tests too.</div><div>The routes and Found move to <code>machine_routes.rs</code>; the row stays.</div><div class="row g15 sm mu">${ic('file', 'xs')}Edited machines_page.rs <span style="color:var(--ok)">+12</span> <span style="color:var(--del)">−214</span></div>${turn ? `<div class="row g15 sm" style="color:var(--ac)">${dot('working')}Running cargo test -p app machine_routes…</div>` : ''}</div><div class="col none" style="padding:0 16px 14px;gap:8px">${foot}</div></div>${over}</div></div>`;
}
// The title bar's icon for a machine that needs a look: its icon with a dot.
const cnTitleIcon = (key, dotColor, { on = false } = {}) => `<span class="ibtn none ${on ? 'on' : ''}" style="position:relative;width:24px;height:22px">${ic(CN_M[key].icon, 'sm')}<i style="position:absolute;right:1px;bottom:1px;width:7px;height:7px;border-radius:50%;background:var(--${dotColor});border:1px solid var(--title)"></i></span>`;

// A settings piece with only devbox1's row and its routes open: most controls are drawn in
// that list, so the surrounding page is left out.
const cnOne = (routeRows, { h, w = 720, line = cnDevboxLine() + ' · ' + cnRoutesButton(4, true), foot = '', over = '' } = {}) => cnPiece(cnPage([cnSection('Machines', [cnMachineRow('devbox', line, { under: cnRoutes(routeRows, { foot }) })])], { w, right: '' }) + over, { w, h });

// Twenty round-trip samples as a strip; a zero is a dropped check.
const cnStrip = (values) => `<span class="row none" style="gap:1px;align-items:flex-end;height:14px">${values.map((v) => v ? `<i style="width:3px;height:${2 + Math.round(v * 12)}px;border-radius:1px;background:var(--mu);opacity:.6"></i>` : '<i style="width:3px;height:2px;border-radius:1px;background:var(--del)"></i>').join('')}</span>`;

// A simple settings row that isn't a machine: title over a description, controls at right.
const cnSettingRow = (title, desc, end = '') => `<div class="row" style="gap:12px;padding:10px 16px"><div class="col grow" style="gap:2px;min-width:0"><span class="sm" style="font-size:13px">${title}</span>${desc ? `<span class="xs" style="color:var(--ph);white-space:normal">${desc}</span>` : ''}</div>${end}</div>`;

// A route-order chip, as a small bordered pill with a grip.
const cnChip = (kind) => `<span class="row none" style="gap:5px;height:22px;padding:0 8px;border:1px solid var(--b);border-radius:6px;font-size:12px;color:var(--mu)">${cnGrip()}${ic(CN_KIND[kind].icon, 'xs')}${CN_KIND[kind].name}</span>`;
const cnChipOrder = (kinds) => `<span class="row none" style="gap:5px">${kinds.map((kind, index) => `${index ? ic('chev-right', 'xs ph') : ''}${cnChip(kind)}`).join('')}</span>`;

// What happens when a route is lost, as a vertical timeline. Each step is
// [time, color, text, detail].
const cnTimeline = (steps, { w = 720 } = {}) => {
  const rows = steps.map(([time, color, text, detail = ''], index) => `<div class="row" style="gap:12px;align-items:flex-start;min-height:34px"><span class="mono-font xs none" style="width:92px;text-align:right;color:var(--ph);line-height:18px;white-space:nowrap">${time}</span><span class="col none" style="align-items:center;width:10px;align-self:stretch"><i style="width:7px;height:7px;border-radius:50%;background:var(--${color});flex:none;margin-top:6px;position:relative;z-index:1"></i>${index < steps.length - 1 ? '<i style="width:1px;flex:1;background:var(--b);margin-top:2px"></i>' : ''}</span><div class="col grow" style="gap:1px;padding-bottom:8px"><span class="sm" style="line-height:18px">${text}</span>${detail ? `<span class="xs" style="color:var(--mu);white-space:normal">${detail}</span>` : ''}</div></div>`).join('');
  return cnPiece(`<div style="padding:20px 24px">${rows}</div>`, { w });
};
