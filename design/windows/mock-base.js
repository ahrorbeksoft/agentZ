// Copied from design/network-access/mock-network.js (Settings' rows as settings_page draws
// them, machine rows with their routes, dialogs, a browser's frame), renamed to wa so the round
// carries its own helpers (board/decisions.js reads only the round's scripts). Loaded after
// board/mock.js.

Object.assign(ICONS, {
  wifi: '<path d="M12 20h.01"/><path d="M2 8.82a15 15 0 0 1 20 0"/><path d="M5 12.86a10 10 0 0 1 14 0"/><path d="M8.5 16.43a5 5 0 0 1 7 0"/>',
  network: '<rect x="16" y="16" width="6" height="6" rx="1"/><rect x="2" y="16" width="6" height="6" rx="1"/><rect x="9" y="2" width="6" height="6" rx="1"/><path d="M5 16v-3a1 1 0 0 1 1-1h12a1 1 0 0 1 1 1v3"/><path d="M12 12V8"/>',
  lock: '<rect width="18" height="11" x="3" y="11" rx="2" ry="2"/><path d="M7 11V7a5 5 0 0 1 10 0v4"/>',
  unlock: '<rect width="18" height="11" x="3" y="11" rx="2" ry="2"/><path d="M7 11V7a5 5 0 0 1 9.9-1"/>',
  qr: '<rect width="5" height="5" x="3" y="3" rx="1"/><rect width="5" height="5" x="16" y="3" rx="1"/><rect width="5" height="5" x="3" y="16" rx="1"/><path d="M21 16h-3a2 2 0 0 0-2 2v3"/><path d="M21 21v.01"/><path d="M12 7v3a2 2 0 0 1-2 2H7"/><path d="M3 12h.01"/><path d="M12 3h.01"/><path d="M12 16v.01"/><path d="M16 12h1"/><path d="M21 12v.01"/><path d="M12 21v-1"/>',
  link: '<path d="M10 13a5 5 0 0 0 7.54.54l3-3a5 5 0 0 0-7.07-7.07l-1.72 1.71"/><path d="M14 11a5 5 0 0 0-7.54-.54l-3 3a5 5 0 0 0 7.07 7.07l1.71-1.71"/>',
  shield: '<path d="M20 13c0 5-3.5 7.5-7.66 8.95a1 1 0 0 1-.67-.01C7.5 20.5 4 18 4 13V6a1 1 0 0 1 1-1c2 0 4.5-1.2 6.24-2.72a1.17 1.17 0 0 1 1.52 0C14.51 3.81 17 5 19 5a1 1 0 0 1 1 1z"/>',
  phone: '<rect width="14" height="20" x="5" y="2" rx="2" ry="2"/><path d="M12 18h.01"/>',
  key: '<path d="m15.5 7.5 2.3 2.3a1 1 0 0 0 1.4 0l2.1-2.1a1 1 0 0 0 0-1.4L19 4"/><path d="m21 2-9.6 9.6"/><circle cx="7.5" cy="15.5" r="5.5"/>',
  updown: '<path d="m7 15 5 5 5-5"/><path d="m7 9 5-5 5 5"/>',
  'arrow-left': '<path d="m12 19-7-7 7-7"/><path d="M19 12H5"/>',
  'arrow-up-circle': '<circle cx="12" cy="12" r="10"/><path d="m16 12-4-4-4 4"/><path d="M12 16V8"/>',
  rotate: '<path d="M21 12a9 9 0 1 1-9-9c2.52 0 4.93 1 6.74 2.74L21 8"/><path d="M21 3v5h-5"/>',
  sparkle: '<path d="M9.937 15.5A2 2 0 0 0 8.5 14.063l-6.135-1.582a.5.5 0 0 1 0-.962L8.5 9.936A2 2 0 0 0 9.937 8.5l1.582-6.135a.5.5 0 0 1 .963 0L14.063 8.5A2 2 0 0 0 15.5 9.937l6.135 1.581a.5.5 0 0 1 0 .964L15.5 14.063a2 2 0 0 0-1.437 1.437l-1.582 6.135a.5.5 0 0 1-.963 0z"/>',
  gauge: '<path d="m12 14 4-4"/><path d="M3.34 19a10 10 0 1 1 17.32 0"/>',
  book: '<path d="M4 19.5v-15A2.5 2.5 0 0 1 6.5 2H19a1 1 0 0 1 1 1v18a1 1 0 0 1-1 1H6.5a1 1 0 0 1 0-5H20"/>',
  hammer: '<path d="m15 12-8.373 8.373a1 1 0 1 1-3-3L12 9"/><path d="m18 15 4-4"/><path d="m21.5 11.5-1.914-1.914A2 2 0 0 1 19 8.172V7l-2.26-2.26a6 6 0 0 0-4.202-1.756L9 2.96l.92.82A6.18 6.18 0 0 1 12 8.4V10l2 2h1.172a2 2 0 0 1 1.414.586L18.5 14.5"/>',
  database: '<ellipse cx="12" cy="5" rx="9" ry="3"/><path d="M3 5V19A9 3 0 0 0 21 19V5"/><path d="M3 12A9 3 0 0 0 21 12"/>',
  share: '<circle cx="18" cy="5" r="3"/><circle cx="6" cy="12" r="3"/><circle cx="18" cy="19" r="3"/><line x1="8.59" x2="15.42" y1="13.51" y2="17.49"/><line x1="15.41" x2="8.59" y1="6.51" y2="10.49"/>',
});

// The demo machines. devbox1 is a Linux box at home, reached over SSH today; proton is a VPS
// reached only over Tailscale or SSH; studio is a Mac mini on the same network, not added yet.
const WA_MACHINES = {
  mac: { name: 'This Mac', icon: 'laptop' },
  devbox: { name: 'devbox1', icon: 'server', lan: '192.168.1.40', ts: 'devbox1.tail4c2e.ts.net', tsIp: '100.101.7.12', ssh: 'devbox1' },
  proton: { name: 'proton', icon: 'server', ts: 'proton.tail4c2e.ts.net', tsIp: '100.88.12.7', ssh: 'root@proton' },
  studio: { name: 'studio', icon: 'monitor', lan: '192.168.1.52', ts: 'studio.tail4c2e.ts.net' },
};
const WA_ROUTE_ICON = { lan: 'wifi', ts: 'network', ssh: 'terminal', local: 'laptop', browser: 'globe' };
const WA_ROUTE_NAME = { lan: 'This network', ts: 'Tailscale', ssh: 'SSH', local: 'Local' };

const waIc = (name, cls = 'sm mu') => ic(name, cls);
const waTag = (text, color = 'mu') => `<span class="xs none" style="padding:1px 6px;border-radius:4px;background:var(--hov);color:var(--${color})">${text}</span>`;
const waSwitch = (on) => `<span style="width:34px;height:20px;border-radius:10px;flex:none;display:inline-block;position:relative;vertical-align:middle;background:${on ? '#5a7099' : '#353a44'};border:1px solid ${on ? '#6f86b0' : 'var(--b)'}"><i style="position:absolute;top:2px;${on ? 'right:2px' : 'left:2px'};width:14px;height:14px;border-radius:50%;background:${on ? '#e6e9ee' : '#6b717d'}"></i></span>`;
const waDd = (label, { icon = '', open = false, menu = '' } = {}) => `<span class="row" style="gap:6px;height:24px;padding:0 6px 0 8px;border-radius:6px;border:1px solid ${open ? 'var(--bf)' : 'var(--b)'};background:var(--hov);white-space:nowrap;position:relative;font-size:13px">${icon}${label}${ic('updown', 'xs mu')}${menu}</span>`;
const waIbtn = (name, { tip = '', on = false } = {}) => `<span class="ibtn sm ${on ? 'on' : ''}" title="${tip}" style="width:24px;height:24px">${ic(name, 'sm')}</span>`;
const waBtn = (label, { icon = '', primary = false, ghost = false, sm = true } = {}) => `<span class="btn ${sm ? 'sm' : ''} ${primary ? 'primary' : ''} ${ghost ? 'ghost' : ''}">${icon ? ic(icon, 'xs') : ''}${label}</span>`;
const waDot = (color) => `<span style="width:7px;height:7px;border-radius:50%;background:var(--${color});display:inline-block;flex:none"></span>`;
const waTip = (text, style) => `<div class="pop" style="${style};padding:4px 8px;font-size:12px;white-space:nowrap;z-index:25">${text}</div>`;

// A settings row and section, as render_row and render_section draw them.
const waRow = (title, desc, control = '', { after = '', dim = false, pad = '12px 16px' } = {}) => `<div class="row" style="padding:${pad};gap:24px;position:relative;${dim ? 'opacity:.5;' : ''}"><div class="col grow" style="gap:2px;min-width:0"><span class="row g1">${title}</span>${desc ? `<span class="sm mu" style="overflow-wrap:anywhere">${desc}</span>` : ''}${after}</div>${control ? `<div class="none row g1" style="position:relative">${control}</div>` : ''}</div>`;
const waSection = (title, rows, { right = '', note = '' } = {}) => `<div class="col" style="gap:8px"><div class="row" style="justify-content:space-between;min-height:16px"><span class="sm mu row g15">${title}</span>${right}</div><div class="col" style="border:1px solid var(--b);border-radius:8px;background:var(--panel)">${rows.map((row, index) => `<div style="${index < rows.length - 1 ? 'border-bottom:1px solid var(--bv)' : ''}">${row}</div>`).join('')}</div>${note ? `<span class="sm mu">${note}</span>` : ''}</div>`;
const waPage = (heading, sections, { right = '', w = 720 } = {}) => `<div class="col" style="width:${w}px;padding:24px 32px 32px;gap:22px">${heading ? `<div class="row" style="justify-content:space-between;gap:12px;min-height:28px"><span style="font-size:17px">${heading}</span>${right}</div>` : ''}${sections.join('')}</div>`;
const waPiece = (html, { w = 720, h } = {}) => `<div class="m" style="width:${w}px;${h ? `height:${h}px;` : ''}background:var(--ed);position:relative;overflow:hidden">${html}</div>`;

// A machine's row on Settings › Machines: its icon, name and one line, then icon buttons.
const WA_ROW_BUTTONS = (machine) => (machine === 'mac'
  ? waIbtn('rotate', { tip: 'Restart Server…' })
  : `${waSwitch(true)}${waIbtn('pencil', { tip: 'Edit…' })}${waIbtn('trash', { tip: 'Remove…' })}`);
function waMachineRow(machine, line, { buttons, after = '', dim = false, lineHtml = false } = {}) {
  const m = WA_MACHINES[machine];
  return `<div class="row" style="padding:12px 16px;gap:14px;${dim ? 'opacity:.55;' : ''}"><span class="ibtn" style="width:30px;height:30px;flex:none">${ic(m.icon, 'mu')}</span><div class="col grow" style="gap:2px;min-width:0"><span>${m.name}</span><span class="sm mu row g15" style="flex-wrap:wrap">${lineHtml ? line : line}</span>${after}</div><div class="row g1 none">${buttons === undefined ? WA_ROW_BUTTONS(machine) : buttons}</div></div>`;
}
const waMachinesHeader = () => `<span class="row g2">${waBtn('Update All', { ghost: true })}${waBtn('Add Machine', { icon: 'plus', ghost: true })}</span>`;

// A route's line: its icon, name, where, and how fast.
const waRoute = (kind, where = '', { ms = '', state = 'ok', label } = {}) => `<span class="row g15" style="white-space:nowrap">${ic(WA_ROUTE_ICON[kind], 'xs')}${label || WA_ROUTE_NAME[kind]}${where ? ` <span class="mono-font" style="font-size:11.5px;color:var(--ph)">${where}</span>` : ''}${ms ? ` · ${ms}` : ''}${state === 'off' ? ' · <span style="color:var(--ph)">Not reachable</span>' : ''}</span>`;

// A dialog over a dimmed window.
const waDialog = (title, body, { buttons = '', w = 460, sub = '' } = {}) => `<div class="pop" style="position:relative;width:${w}px;padding:18px 20px 16px;display:flex;flex-direction:column;gap:14px"><div class="col" style="gap:4px"><span style="font-size:15px;font-weight:500">${title}</span>${sub ? `<span class="sm mu">${sub}</span>` : ''}</div>${body}${buttons ? `<div class="row g2" style="justify-content:flex-end">${buttons}</div>` : ''}</div>`;
const waOverWindow = (dialog, { w = 760, h = 520 } = {}) => `<div class="m" style="width:${w}px;height:${h}px;background:var(--ed);position:relative;overflow:hidden"><div style="position:absolute;inset:0;padding:24px 32px;opacity:.6">${waPage('Machines', [waSection('Machines', [waMachineRow('mac', waRoute('local', '', { label: 'Local' }) + ' · Connected'), waMachineRow('devbox', waRoute('ssh', 'devbox1') + ' · Connected')], { right: waMachinesHeader() })], { w: w - 64 })}</div><div class="modal-back"></div><div style="position:absolute;inset:0;display:grid;place-items:center;z-index:16">${dialog}</div></div>`;
const waField = (value, { placeholder = '', focus = false, mono = false } = {}) => `<span class="field ${focus ? 'focus' : ''}" style="display:flex;align-items:center;height:28px;padding:0 8px;border-radius:6px;border:1px solid ${focus ? 'var(--bf)' : 'var(--b)'};background:var(--ed);font-size:13px;${mono ? 'font-family:var(--mono, monospace);' : ''}color:${value ? 'var(--t)' : 'var(--ph)'}">${value || placeholder}</span>`;

// A fake QR code, the same for the same seed.
function waQr(size = 112, seed = 7) {
  const n = 25;
  const cell = size / n;
  let x = seed;
  const rand = () => ((x = (x * 1103515245 + 12345) % 2147483648) / 2147483648);
  const finder = (r, c) => {
    const inBox = (r0, c0) => r >= r0 && r < r0 + 7 && c >= c0 && c < c0 + 7;
    for (const [r0, c0] of [[0, 0], [0, n - 7], [n - 7, 0]]) {
      if (inBox(r0, c0)) {
        const rr = r - r0; const cc = c - c0;
        return rr === 0 || rr === 6 || cc === 0 || cc === 6 || (rr >= 2 && rr <= 4 && cc >= 2 && cc <= 4) ? 1 : 0;
      }
    }
    return null;
  };
  let rects = '';
  for (let r = 0; r < n; r += 1) {
    for (let c = 0; c < n; c += 1) {
      const f = finder(r, c);
      if (f === 1 || (f === null && rand() > 0.52)) rects += `<rect x="${(c * cell).toFixed(2)}" y="${(r * cell).toFixed(2)}" width="${cell.toFixed(2)}" height="${cell.toFixed(2)}"/>`;
    }
  }
  return `<span style="display:inline-block;padding:8px;background:#e6e9ee;border-radius:6px;line-height:0;flex:none"><svg width="${size}" height="${size}" viewBox="0 0 ${size} ${size}" fill="#1b1f26">${rects}</svg></span>`;
}

// A browser window: tabs, the address with its lock (or "Not secure"), and the page.
function waBrowser(url, page, { w = 1000, h = 620, secure = true, title = 'agentZ' } = {}) {
  const lock = secure ? ic('lock', 'xs') : `<span class="row g1" style="color:var(--ph);font-size:11.5px">${ic('alert', 'xs')}Not secure</span>`;
  return `<div class="m" style="width:${w}px;height:${h}px;border:1px solid #1e2127;border-radius:10px;overflow:hidden;display:flex;flex-direction:column;background:#202329">
    <div class="row" style="height:36px;padding:0 10px;gap:10px;background:#1b1d22;flex:none">${lights()}<span class="row g15" style="height:28px;margin-top:8px;padding:0 12px;border-radius:7px 7px 0 0;background:#2a2d33;font-size:12px;color:var(--t);align-self:flex-start"><span style="width:12px;height:12px;border-radius:3px;background:#3f4552;display:grid;place-items:center;font-size:8px">Z</span>${title}${ic('x', 'xs mu')}</span></div>
    <div class="row" style="height:34px;padding:0 10px;gap:10px;background:#2a2d33;flex:none;border-bottom:1px solid #1b1d22">${ic('arrow-left', 'sm mu')}${ic('rotate', 'sm mu')}<span class="row g15 grow" style="height:24px;padding:0 10px;border-radius:12px;background:#1e2025;font-size:12.5px;color:var(--mu)">${lock}<span style="color:var(--t)">${url}</span></span></div>
    <div class="grow" style="position:relative;overflow:hidden">${page}</div></div>`;
}

// The app as drawn inside the browser: a small sidebar of threads and a thread.
const WA_THREADS = [
  ['Add LAN discovery to the server', 'working', 'devbox1'],
  ['Fix flaky handoff test', 'done', 'devbox1'],
  ['Pair browsers with a code', 'awaiting', 'This Mac'],
  ['Tailscale serve for HTTPS', '', 'proton'],
  ['Split machines_page.rs', '', 'devbox1'],
];
function waAppInside({ machines = ['devbox'], sidebarTop = '', w = 1000, h = 550 } = {}) {
  const rows = WA_THREADS.filter(([, , machine]) => machines.includes('all') || machines.map((key) => WA_MACHINES[key].name).includes(machine)).map(([title, state, machine], index) => `<div class="row g15" style="height:30px;padding:0 10px;margin:0 6px;border-radius:6px;${index === 0 ? 'background:var(--sel);' : ''}">${state ? dot(state) : '<span style="width:7px"></span>'}<span class="grow trunc" style="font-size:13px">${title}</span><span class="xs" style="color:var(--ph)">${machine}</span></div>`).join('');
  return `<div class="row" style="width:${w}px;height:${h}px;align-items:stretch;background:var(--ed)"><div class="col" style="width:250px;background:var(--panel);border-right:1px solid var(--b);flex:none"><div class="row g15" style="height:36px;padding:0 12px;font-size:13px">${ic('list', 'xs mu')}All projects${ic('chev-down', 'xs mu')}<span class="grow"></span>${ic('plus', 'sm mu')}</div>${sidebarTop}<div class="col" style="gap:1px;padding-top:4px">${rows}</div><div class="grow"></div><div class="sb-foot">${ic('settings', 'sm')}</div></div><div class="col grow" style="padding:18px 28px;gap:14px"><span style="font-size:14px;font-weight:500">Add LAN discovery to the server</span><div class="col" style="gap:10px;font-size:13px;line-height:1.55"><div style="align-self:flex-end;background:var(--hov);border-radius:10px;padding:8px 12px;max-width:420px">Advertise the server over mDNS when network access is on.</div><div style="color:var(--t);max-width:560px">I'll add a <code>_agentz._tcp</code> service in <code>network.rs</code> and announce it only while the LAN switch is on.</div><div class="row g15 sm mu">${ic('file', 'xs')}Edited network.rs <span style="color:var(--ok)">+84</span> <span style="color:var(--del)">−3</span></div></div><div class="grow"></div><div style="border:1px solid var(--b);border-radius:10px;padding:10px 12px;color:var(--ph);font-size:13px;background:var(--panel)">Message Claude Agent…</div></div></div>`;
}
