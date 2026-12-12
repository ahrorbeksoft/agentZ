// Updates: the app's window with its title bar and sidebar, the update button, capsule and
// list, update dialogs, terminals and the demo machines' versions. Loaded after board/mock.js
// and ../network-access/mock-network.js (Settings rows, machine rows, routes, dialogs); names
// start with up so they don't clash with either.

Object.assign(ICONS, {
  download: '<path d="M21 15v4a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2v-4"/><polyline points="7 10 12 15 17 10"/><line x1="12" x2="12" y1="15" y2="3"/>',
  warning: '<path d="m21.73 18-8-14a2 2 0 0 0-3.48 0l-8 14A2 2 0 0 0 4 21h16a2 2 0 0 0 1.73-3"/><path d="M12 9v4"/><path d="M12 17h.01"/>',
  gauge: '<path d="m12 14 4-4"/><path d="M3.34 19a10 10 0 1 1 17.32 0"/>',
  sparkles: '<path d="M9.937 15.5A2 2 0 0 0 8.5 14.063l-6.135-1.582a.5.5 0 0 1 0-.962L8.5 9.936A2 2 0 0 0 9.937 8.5l1.582-6.135a.5.5 0 0 1 .963 0L14.063 8.5A2 2 0 0 0 15.5 9.937l6.135 1.581a.5.5 0 0 1 0 .964L15.5 14.063a2 2 0 0 0-1.437 1.437l-1.582 6.135a.5.5 0 0 1-.963 0z"/>',
});

// The demo: agentZ 0.5.0 everywhere, 0.5.1 just released. This Mac's server comes with the app;
// devbox1 is reached over SSH, proton only over Tailscale and studio only on this network
// (design/network-access), and studio is switched off.
const UP_FROM = '0.5.0';
const UP_TO = '0.5.1';
const upVer = (text) => `<span class="mono-font" style="font-size:11.5px">${text}</span>`;
const upArrow = (from = UP_FROM, to = UP_TO) => `<span class="row g1" style="white-space:nowrap">${upVer(from)}<span style="color:var(--ph)">→</span>${upVer(to)}</span>`;
const UP_ROUTE = {
  mac: () => naRoute('local', '', { label: 'Local' }),
  devbox: () => naRoute('ssh', 'root@devbox1'),
  proton: () => naRoute('ts', 'proton.tail4c2e.ts.net'),
  studio: () => naRoute('lan', '192.168.1.52'),
};
const upMachineLine = (machine, rest) => `${UP_ROUTE[machine]()} · ${rest}`;

// The title bar as shell/title_bar.rs draws it: sidebar toggle, project switcher, then at the
// right whatever the option adds, the machine marks and the Agents / Workspaces tabs.
const upMark = (icon = 'server', color = 'ac', { tip = '' } = {}) => `<span class="ibtn" title="${tip}" style="width:24px;height:24px">${ic(icon, 'sm mu')}<i class="badge-dot" style="background:var(--${color})"></i></span>`;
function upTitleBar({ right = '', lightsOn = true } = {}) {
  return `<div class="titlebar" style="height:36px">${lightsOn ? lights() : ''}${ic('sidebar', 'sm mu')}<span class="row g15" style="font-size:13px">${ic('list', 'xs mu')}All projects${ic('chev-down', 'xs mu')}</span><span class="grow"></span><span class="row g15">${right}</span><div class="viewtabs" style="margin-left:6px"><span class="on">Agents</span><span>Workspaces</span></div></div>`;
}
const upTitleStrip = (right, { w = 760 } = {}) => `<div class="m" style="width:${w}px;height:36px;border:1px solid #1e2127;border-radius:8px">${upTitleBar({ right })}</div>`;

// Zed's UpdateButton: an accent label with its icon, and a dismiss x.
const upButton = (label, { icon = 'download', color = 'ac', dismiss = true, spin = false, ring = '' } = {}) => `<span class="row g15" style="height:24px;padding:0 8px;border-radius:6px;font-size:12.5px;white-space:nowrap;color:var(--${color});background:${color === 'del' ? 'rgba(208,114,119,.12)' : 'rgba(116,173,232,.11)'};${ring}">${spin ? '<span class="spin"></span>' : ic(icon, 'xs')}${label}${dismiss ? `<span style="color:var(--ph);margin-left:2px;display:inline-flex">${ic('x', 'xs')}</span>` : ''}</span>`;

// A popover's list: a label on the left and its state on the right, as t3code's capsule shows.
const upListRow = (label, state, { sub = '', stateColor = 'mu' } = {}) => `<div class="col" style="gap:1px"><div class="row" style="justify-content:space-between;gap:16px"><span class="trunc">${label}</span><span class="none" style="color:var(--${stateColor})">${state}</span></div>${sub ? `<span style="color:var(--ph);font-size:11.5px">${sub}</span>` : ''}</div>`;
const upPop = (rows, style, { w = 300, footer = '' } = {}) => `<div class="pop" style="${style};width:${w}px;padding:10px 12px;display:flex;flex-direction:column;gap:7px;font-size:12px;z-index:25">${rows.join('')}${footer ? `<div class="row g2" style="justify-content:flex-end;margin-top:2px">${footer}</div>` : ''}</div>`;
const upEverythingRows = () => [
  upListRow('This app', upArrow()),
  upListRow('This Mac', upArrow(), { sub: 'Its server, with the app' }),
  upListRow('devbox1', upArrow()),
  upListRow('proton', upArrow()),
];

// The app's window: title bar, the sidebar with its threads and footer, and a thread.
const UP_THREADS = [
  ['Split machines_page.rs by feature', 'working', 'devbox1', 'server'],
  ['Fix flaky handoff test', 'working', 'devbox1', 'server'],
  ['Release notes for 0.5.1', 'done', 'This Mac', 'laptop'],
  ['Bonjour on Linux without Avahi', 'working', 'proton', 'server'],
  ['Tailscale serve for HTTPS', '', 'proton', 'server'],
];
const upFoot = (extra = '') => `<div class="col none" style="border-top:1px solid var(--b)">${extra}<div class="row g3" style="height:36px;padding:0 12px;color:var(--mu)"><span class="row g15">${ic('settings', 'sm')}<span class="sm">Settings</span></span><span class="row g15">${ic('gauge', 'sm')}<span class="sm">Usage</span></span></div></div>`;
function upApp({ w = 900, h = 500, titleRight = '', footExtra = '', overlay = '', dimThreads = [], banner = '', sidebarTop = '' } = {}) {
  const rows = UP_THREADS.map(([title, state, machine, icon], index) => {
    const dim = dimThreads.includes(machine);
    return `<div class="col" style="padding:6px 10px;margin:0 6px;border-radius:6px;gap:2px;${index === 0 ? 'background:var(--sel);' : ''}${dim ? 'opacity:.45;' : ''}"><div class="row g15"><span class="grow trunc" style="font-size:13px">${title}</span>${state ? dot(state) : ''}</div><span class="row g1 xs" style="color:var(--ph)">${ic(icon, 'xs')}${machine}</span></div>`;
  }).join('');
  return `<div class="m win" style="width:${w}px;height:${h}px">${upTitleBar({ right: titleRight })}<div class="body" style="position:relative">
    <div class="col" style="width:250px;background:var(--panel);border-right:1px solid var(--b);flex:none"><div class="sb-head">${ic('search', 'sm')}<span class="grow sm">Search…</span>${ibtn('plus')}</div>${sidebarTop}<div class="col" style="gap:2px;padding-top:6px">${rows}</div><div class="grow"></div>${upFoot(footExtra)}</div>
    <div class="col grow" style="padding:16px 26px;gap:12px">${banner}<span style="font-size:14px;font-weight:500">Split machines_page.rs by feature</span><div class="col" style="gap:10px;font-size:13px;line-height:1.55"><div style="align-self:flex-end;background:var(--hov);border-radius:10px;padding:8px 12px;max-width:380px">Move the update buttons into their own module.</div><div style="max-width:520px">I'll move <code>update_server</code> and <code>restart_to_update</code> into <code>machines_page/updates.rs</code>.</div><div class="row g15 sm mu"><span class="spin"></span>Running cargo test -p app</div></div><div class="grow"></div><div style="border:1px solid var(--b);border-radius:10px;padding:10px 12px;color:var(--ph);font-size:13px;background:var(--panel)">Message Claude Agent…</div></div>
    ${overlay}</div></div>`;
}
const upOverApp = (dialog, options = {}) => upApp({ ...options, overlay: `<div class="modal-back"></div><div style="position:absolute;inset:0;display:grid;place-items:center;z-index:16">${dialog}</div>` });

// t3code's sidebar capsule: a rounded pill above the sidebar's footer.
const upCapsule = (label, { action = '', color = 't', ring = '' } = {}) => `<div style="padding:8px 8px 6px"><div class="row" style="height:30px;border-radius:15px;background:var(--hov);padding:0 6px 0 12px;gap:8px;font-size:12px;${ring}"><span class="grow trunc" style="color:var(--${color})">${label}</span>${action ? `<span style="text-decoration:underline;text-decoration-color:var(--ph);text-underline-offset:3px">${action}</span>` : ''}<span style="width:22px;height:22px;display:grid;place-items:center;color:var(--ac)">${ic('download', 'xs')}</span></div></div>`;

// The Update dialog's table (t3code's UpdateEverythingDialog).
const upTable = (rows) => `<div class="col" style="font-size:13px"><div class="row" style="padding-bottom:6px;border-bottom:1px solid var(--b);color:var(--mu);font-size:11.5px"><span style="width:110px">Machine</span><span style="width:120px">agentZ</span><span class="grow"></span></div>${rows.map(([name, version, note]) => `<div class="row" style="padding:6px 0;border-bottom:1px solid var(--bv)"><span style="width:110px" class="trunc">${name}</span><span style="width:120px">${version}</span><span class="grow sm mu" style="text-align:right">${note || ''}</span></div>`).join('')}</div>`;

// A terminal of its own.
const upTerm = (lines, { w = 640, h = 220 } = {}) => frame(term(lines, 'height:100%;padding:12px;font-size:12px'), { w, h });
const upPrompt = (host = 'devbox1') => `${C('tg', `root@${host}`)}:${C('tb', '~')}$ `;
