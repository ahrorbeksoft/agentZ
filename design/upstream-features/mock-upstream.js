// Mocks for features found in the references on Dec 21, 2026: agentZ's sidebar, thread, thread
// panel, account cards, worktree dialog and small diagrams, in One Dark at the app's sizes.
// Loaded after board/mock.js and ../dictation-2/mock-dictation-2.js (its composer, Settings
// window, rows, switches and menus); every helper here starts with uf. NOW holds today's look of
// each UI topic, which now.html draws for img/now-<topic>.png.

Object.assign(ICONS, {
  key: '<path d="m15.5 7.5 2.3 2.3a1 1 0 0 0 1.4 0l2.1-2.1a1 1 0 0 0 0-1.4L19 4"/><path d="m21 2-9.6 9.6"/><circle cx="7.5" cy="15.5" r="5.5"/>',
  'arrow-up-left': '<path d="M7 17V7h10"/><path d="M17 17 7 7"/>',
  'git-commit': '<circle cx="12" cy="12" r="3"/><line x1="3" x2="9" y1="12" y2="12"/><line x1="15" x2="21" y1="12" y2="12"/>',
  'file-diff': '<path d="M15 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V7Z"/><path d="M9 10h6"/><path d="M12 13V7"/><path d="M9 17h6"/>',
  pause: '<rect x="14" y="4" width="4" height="16" rx="1"/><rect x="6" y="4" width="4" height="16" rx="1"/>',
  split: '<path d="M16 3h5v5"/><path d="M8 3H3v5"/><path d="M12 22v-8.3a4 4 0 0 0-1.172-2.872L3 3"/><path d="m15 9 6-6"/>',
  thread: '<path d="M7.9 20A9 9 0 1 0 4 16.1L2 22Z"/>',
  dots: '<circle cx="12" cy="12" r="1"/><circle cx="19" cy="12" r="1"/><circle cx="5" cy="12" r="1"/>',
  refresh: '<path d="M3 12a9 9 0 0 1 9-9 9.75 9.75 0 0 1 6.74 2.74L21 8"/><path d="M21 3v5h-5"/><path d="M21 12a9 9 0 0 1-9 9 9.75 9.75 0 0 1-6.74-2.74L3 16"/><path d="M8 16H3v5"/>',
  'chev-left': '<path d="m15 18-6-6 6-6"/>',
  'eye-off': '<path d="M10.73 5.08A10.43 10.43 0 0 1 12 5c7 0 10 7 10 7a13.16 13.16 0 0 1-1.67 2.68"/><path d="M6.61 6.61A13.53 13.53 0 0 0 2 12s3 7 10 7a9.74 9.74 0 0 0 5.39-1.61"/><line x1="2" x2="22" y1="2" y2="22"/>',
  compress: '<path d="m15 15 6 6"/><path d="m15 9 6-6"/><path d="M21 16v5h-5"/><path d="M21 8V3h-5"/><path d="M3 16v5h5"/><path d="m3 21 6-6"/><path d="M3 8V3h5"/><path d="M9 9 3 3"/>',
});

const UF_CLAUDE = '#d97757';
const ufGlyph = (kind = 'claude', size = 14) => {
  const glyphs = { claude: ['✻', UF_CLAUDE], codex: ['◎', '#dce0e5'], devin: ['D', '#7fc8a9'], mock: ['✦', '#b477cf'] };
  const [text, color] = glyphs[kind] || glyphs.claude;
  return `<span style="width:${size}px;height:${size}px;display:inline-grid;place-items:center;color:${color};font-size:${size}px;line-height:1;flex:none">${text}</span>`;
};
const ufAvatar = (letter, hue, size = 28) => `<span style="width:${size}px;height:${size}px;border-radius:50%;flex:none;display:inline-grid;place-items:center;font-size:${Math.round(size * 0.43)}px;font-weight:600;color:#1b1f26;background:hsl(${hue} 55% 70%)">${letter.toUpperCase()}</span>`;
const ufTag = (text, color = 'mu', icon = '') => `<span class="uf-tag" style="color:var(--${color})">${icon ? ic(icon, 'xs') : ''}${text}</span>`;
const ufKey = (text) => `<span class="uf-key">${text}</span>`;
const ufNote = (text, style) => `<span class="uf-note" style="${style}">${text}</span>`;
const ufCaption = (text) => `<div class="uf-caption">${text}</div>`;

// Sidebar (sidebar/thread_card.rs): project row, title, branch and machine; a status on the right.
const UF_PROJECTS = { st: ['ST', 'g', 'storefront'], ap: ['AP', 't', 'api'], dx: ['DX', 'p', 'docs'] };
const UF_THREADS = [
  { p: 'st', title: 'Add a promo code field', branch: 'promo-code', machine: 'This Mac', time: 'now', status: ['Working', 'ac'] },
  { p: 'ap', title: 'Rate limit the coupon endpoint', branch: 'main', machine: 'devbox1', time: '4m', status: ['Needs input', 'pur'] },
  { p: 'st', title: 'Fix the flaky login test', branch: 'fix-login', machine: 'This Mac', time: '12m', status: ['Completed', 'ok'] },
  { p: 'dx', title: 'Write the release notes for 0.7.5', branch: 'main', machine: 'proton', time: '1h' },
  { p: 'ap', title: 'Move sessions to Redis', branch: 'redis-sessions', machine: 'devbox1', time: '3h' },
  { p: 'st', title: 'Checkout page with pay button', branch: 'checkout-flow', machine: 'This Mac', time: '1d' },
];
function ufCard(thread, { on = false, hint = '', dim = false } = {}) {
  const [mono, color, name] = UF_PROJECTS[thread.p];
  const status = thread.status ? `<span class="xs row g1" style="color:var(--${thread.status[1]})">${thread.status[1] === 'ac' ? '<span class="uf-spin"></span>' : ''}${thread.status[0]}</span>` : `<span class="xs" style="color:var(--ph)">${thread.time}</span>`;
  const machineIcon = thread.machine === 'This Mac' ? 'laptop' : 'server';
  return `<div class="uf-card ${on ? 'on' : ''}" style="${dim ? 'opacity:.4' : ''}">
    <div class="row g15" style="height:18px">${mono ? `<span class="mono ${color}">${mono}</span>` : ''}<span class="grow trunc sm mu">${name}</span>${status}${hint ? ufKey(hint) : ''}</div>
    <div class="trunc" style="font-size:13px;margin-top:3px">${thread.title}</div>
    <div class="row g15 xs" style="margin-top:3px;color:var(--ph)"><span class="grow trunc">${thread.branch}</span>${ic(machineIcon, 'xs')}<span>${thread.machine}</span></div></div>`;
}
const ufSearchHead = ({ text = '', focus = false, extra = '' } = {}) => `<div class="uf-sb-head ${focus ? 'focus' : ''}">${ic('search', 'sm')}<span class="grow sm ${text ? '' : 'ph'}">${text || (focus ? '<span class="d2-caret" style="height:14px;vertical-align:-2px"></span>Search…' : 'Search…')}</span>${extra}${ibtn('plus')}</div>`;
function ufSidebar(body, { w = 290, h = 520, head = ufSearchHead(), foot = true, over = '' } = {}) {
  return frame(`<div class="uf-side">${head}<div class="uf-side-list">${body}</div>${foot ? `<div class="sb-foot">${ic('settings', 'sm')}<span class="sm">Settings</span></div>` : ''}${over}</div>`, { w, h, style: 'border:1px solid var(--b);border-radius:8px' });
}
const ufCards = (activeIndex = 2, opts = {}) => UF_THREADS.map((thread, index) => ufCard(thread, { on: index === activeIndex, ...(opts[index] || {}) })).join('');

// The window's title bar with the project picker.
const ufTitlebar = (picker = 'All projects', open = false) => `<div class="uf-titlebar">${lights()}${ic('sidebar', 'sm mu')}<span class="uf-picker ${open ? 'open' : ''}">${ic('list', 'xs mu')}${picker}${ic('chev-down', 'xs mu')}</span><div class="viewtabs"><span class="on">Threads</span><span>Workspaces</span></div></div>`;
function ufWindow(sidebarHtml, mainHtml, { w = 1000, h = 560, over = '' } = {}) {
  return frame(`<div class="uf-window">${ufTitlebar()}<div class="uf-window-body">${sidebarHtml}<div class="uf-main">${mainHtml}</div></div>${over}</div>`, { w, h, style: 'border:1px solid #1e2127;border-radius:10px' });
}
const ufSideColumn = (body, head = ufSearchHead()) => `<div class="uf-side" style="width:290px;height:100%;border-right:1px solid var(--b)">${head}<div class="uf-side-list">${body}</div><div class="sb-foot">${ic('settings', 'sm')}<span class="sm">Settings</span></div></div>`;

// A thread: header, conversation, composer.
const ufHead = (title = 'Fix the flaky login test', project = 'st') => {
  const [mono, color, name] = UF_PROJECTS[project];
  return `<div class="uf-head"><span class="mono ${color}">${mono}</span><span class="mu sm">${name}</span><span style="color:var(--ph)">/</span><span class="trunc" style="font-size:13px">${title}</span><span class="grow"></span>${ibtn('terminal')}${ibtn('more')}</div>`;
};
const ufUser = (text) => `<div class="uf-user"><div>${text}</div></div>`;
const ufAgent = (text) => `<div class="uf-agent">${text}</div>`;
const ufFooter = (forkHover = false) => `<div class="row uf-reply-foot">${ic('copy', 'xs')}<span class="row g1 ${forkHover ? 'hov' : ''}" style="padding:2px 4px;border-radius:4px">${ic('split', 'xs')}${forkHover ? '<span class="xs">Fork from This Response</span>' : ''}</span><span class="xs">18:22</span></div>`;
const UF_CONVERSATION = ufUser('The login test fails about one run in ten. Find out why and fix it.')
  + ufAgent('The test raced the session refresh: the fake clock ticked while the refresh was still in flight. I made the clock explicit and ran the suite ten times; it passed each time.');
function ufThread({ w = 720, h = 470, conversation = UF_CONVERSATION + ufFooter(), below = '', composer = d2Composer(), over = '', head = ufHead() } = {}) {
  return frame(`<div class="col" style="height:100%">${head}<div class="uf-conv"><div class="uf-col">${conversation}${below}</div></div><div style="padding:0 16px 12px;flex:none;position:relative;z-index:2">${composer}</div>${over}</div>`, { w, h, style: 'border:1px solid var(--b);border-radius:8px' });
}

// A composer with a menu above it (the paperclip's Add Context, or the / menu).
const ufMenu = (items, { w = 230, style = '' } = {}) => `<div class="d2-menu uf-abs" style="width:${w}px;${style}">${items.map((item) => {
  if (item === 'hr') return '<div class="hr"></div>';
  const [label, meta = {}] = item;
  return `<div class="menu-row ${meta.hl ? 'hl' : ''} ${meta.dis ? 'dis' : ''}">${meta.icon ? ic(meta.icon, 'sm mu') : ''}<span class="trunc" style="flex:1;min-width:0">${label}</span>${meta.key ? `<span class="menu-key">${meta.key}</span>` : ''}</div>`;
}).join('')}</div>`;
const ufSlashMenu = (rows, { w = 420 } = {}) => `<div class="uf-slash" style="width:${w}px">${rows.map(([name, desc, hl]) => `<div class="uf-slash-row ${hl ? 'hl' : ''}"><span class="mono-font" style="font-size:12.5px">/${name}</span><span class="trunc sm mu">${desc}</span></div>`).join('')}</div>`;

// A dialog over a dimmed page.
const ufDim = (page, dialog, { w, h, at = '' }) => `<div class="m" style="width:${w}px;height:${h}px;position:relative;overflow:hidden;background:var(--ed)"><div style="position:absolute;inset:0">${page}</div><div class="modal-back"></div><div style="position:absolute;z-index:16;${at || 'inset:0;display:grid;place-items:center'}">${dialog}</div></div>`;
const ufDialog = (title, body, actions, { w = 420 } = {}) => `<div class="uf-dialog" style="width:${w}px"><div class="uf-dialog-head"><span class="b5">${title}</span><span class="grow"></span>${ic('x', 'sm mu')}</div><div class="uf-dialog-body">${body}</div><div class="uf-dialog-foot">${actions}</div></div>`;
const ufLabel = (text) => `<div class="sm mu" style="margin-bottom:5px">${text}</div>`;
const ufInput = (value, { mono = false, placeholder = '', focus = false, masked = false, after = '' } = {}) => `<div class="uf-input ${focus ? 'focus' : ''} ${mono ? 'mono-font' : ''}"><span class="grow trunc ${value ? '' : 'ph'}">${masked && value ? '•'.repeat(Math.min(value.length, 28)) : value || placeholder}</span>${after}</div>`;

// The thread panel (agent_view/thread_panel.rs): rows of an icon, a label and a chevron.
const ufPanelRow = (icon, label, { right = '', open = false, chev = true } = {}) => `<div class="uf-prow ${open ? 'open' : ''}">${ic(icon, 'sm mu')}<span class="grow sm">${label}</span>${right}${chev ? ic(open ? 'chev-down' : 'chev-right', 'xs mu') : ''}</div>`;
function ufPanel(blocks, { w = 300, h = 420 } = {}) {
  return frame(`<div class="uf-panel">${blocks}</div>`, { w, h, style: 'border:1px solid var(--b);border-radius:8px' });
}
const ufPanelHeading = (text) => `<div class="uf-pheading">${text}</div>`;
const ufCommitMenu = (footer, { text = 'Fix the flaky login test' } = {}) => `<div class="uf-commit"><div class="uf-commit-input sm">${text}</div><div class="row" style="justify-content:flex-end;gap:4px">${footer}</div></div>`;
const ufBtn = (label, { kind = 'subtle', icon = '', dis = false } = {}) => `<span class="uf-btn ${kind} ${dis ? 'dis' : ''}">${icon ? ic(icon, 'xs') : ''}${label}</span>`;
const UF_PANEL_TOP = ufPanelHeading('storefront') + ufPanelRow('folder', '~/projects/storefront', { chev: false }) + ufPanelRow('branch', 'fix-login', { right: '<span class="xs" style="color:var(--ph)">from main</span>' });
const UF_PANEL_CHANGES = ufPanelRow('file-diff', 'Changes vs origin/main', { right: '<span class="xs"><span class="okc">+18</span> <span class="delc">−6</span></span>' });

// Background work (agent_view/background_tasks_section.rs): the line ending the conversation.
const UF_TASKS = [
  { name: 'npm run test:watch -- login', time: '1m 12s', waiting: true },
  { name: 'npm run dev', time: '6m 40s', waiting: false },
];
const ufWorkLine = ({ details = 'Details', open = false } = {}) => `<div class="uf-work-line">${ic('terminal', 'xs mu')}<span class="trunc">Waiting on 2 commands <span style="color:var(--ph)">npm run test:watch -- login, npm run dev</span></span><span class="uf-link ${open ? 'on' : ''}">${details}</span><span class="uf-link">Stop</span></div>`;
const ufTaskRow = (task, { branch = '', output = '' } = {}) => `<div class="uf-task">${branch ? `<span class="uf-branch">${branch}</span>` : ''}<span class="uf-spin muted"></span><span class="col grow" style="min-width:0;gap:1px"><span class="trunc mono-font" style="font-size:12px">${task.name}</span><span class="xs" style="color:var(--ph)">Shell · ${task.waiting ? 'Waiting · ' : ''}${task.time}</span>${output}</span><span class="uf-link">Stop</span></div>`;

// Account cards and lines (settings_page/account_card.rs, accounts_tab.rs).
const UF_ACCOUNTS = [
  { name: 'dana@northwind.dev', hue: 28, plan: 'Max', tags: ufTag('Default', 'ac'), s: 62, wk: 39 },
  { name: 'dana.k@gmail.com', hue: 200, plan: 'Pro', tags: '', s: 88, wk: 71 },
  { name: 'Work (team)', hue: 150, plan: 'Team', tags: '', s: 14, wk: 22 },
];
const ufCell = (pct, reset) => `<span class="col" style="width:110px;gap:4px"><span class="row" style="justify-content:space-between;font-size:12px"><span>${pct}%</span><span style="color:var(--ph);font-size:10.5px">↻ ${reset}</span></span><span style="height:3px;border-radius:2px;background:#3b414c;position:relative"><i style="position:absolute;inset:0 ${100 - pct}% 0 0;border-radius:2px;background:${pct <= 45 ? 'var(--warn)' : 'var(--ok)'}"></i></span></span>`;
function ufLines(accounts, { paused = -1, pausedTag = 'Paused', dimPaused = true } = {}) {
  const head = '<div class="row" style="padding:8px 16px;gap:16px;font-size:11px;color:var(--mu)"><span class="grow">Account</span><span style="width:110px">Session</span><span style="width:110px">Weekly</span><span style="width:12px"></span></div>';
  return `<div class="card">${head}${accounts.map((account, index) => {
    const isPaused = index === paused;
    const cells = isPaused ? `<span style="width:236px;text-align:right" class="xs ph">Not read while paused</span>` : `${ufCell(account.s, '2h 20m')}${ufCell(account.wk, '3d 4h')}`;
    return `<div class="row" style="border-top:1px solid var(--b);padding:10px 16px;gap:16px"><span class="row g2 grow" style="min-width:0;${isPaused && dimPaused ? 'opacity:.55' : ''}">${ufAvatar(account.name[0], account.hue, 22)}<span class="col" style="gap:1px;min-width:0"><span class="row g2"><span class="trunc">${account.name}</span>${account.tags}${isPaused ? ufTag(pausedTag, 'mu', 'pause') : ''}</span><span class="xs mu trunc">${account.plan}</span></span></span>${cells}${ic('chev-right', 'xs mu')}</div>`;
  }).join('')}</div>`;
}
function ufAccountCard(account, { rows = [], more = false, paused = false, menu = '' } = {}) {
  const bar = (label, left, resets) => `<div class="row" style="gap:12px;font-size:13px"><span class="mu" style="width:70px">${label}</span><span style="width:76px">${left}% left</span><span style="flex:1;height:5px;border-radius:3px;background:#3b414c;position:relative;overflow:hidden"><i style="position:absolute;inset:0 ${100 - left}% 0 0;background:${left <= 45 ? 'var(--warn)' : 'var(--ok)'};border-radius:3px"></i></span><span style="width:70px;color:var(--ph);font-size:12px;text-align:right">${resets}</span></div>`;
  const limits = paused
    ? '<div class="sm" style="padding:0 16px 14px 56px;color:var(--ph)">Its usage isn’t read while it’s paused.</div>'
    : `<div class="col" style="gap:10px;padding:2px 16px 14px 56px">${bar('Session', account.s, '↻ 2h 10m')}${bar('Weekly', account.wk, '↻ 3d 4h')}</div>`;
  return `<div class="card" style="position:relative;width:600px;box-shadow:0 10px 30px rgba(0,0,0,.45)">
    <div class="row" style="padding:12px 16px;gap:12px"><span style="${paused ? 'opacity:.55' : ''}">${ufAvatar(account.name[0], account.hue)}</span><div class="col grow" style="gap:2px"><span class="row g2" style="min-width:0"><span class="trunc">${account.name}</span>${account.tags}${paused ? ufTag('Paused', 'mu', 'pause') : ''}</span><span class="sm mu">${account.plan}</span></div>${paused ? '' : '<span class="xs" style="color:var(--ph)">read 2m ago</span>'}<span class="ibtn sm ${more ? 'on' : ''}" style="width:22px;height:22px">${ic('dots', 'sm')}</span>${ic('x', 'sm mu')}</div>
    ${limits}${rows.map((row) => `<div style="border-top:1px solid var(--b)">${row}</div>`).join('')}${menu}</div>`;
}
const ufRow = (title, desc, control, { pad = '10px 16px 10px 56px' } = {}) => `<div class="row" style="padding:${pad};gap:24px"><div class="col grow" style="gap:2px;min-width:0"><span style="font-size:13.5px">${title}</span>${desc ? `<span class="sm mu">${desc}</span>` : ''}</div><div class="none row g1">${control}</div></div>`;
const ufAgentPage = (body, { w = 720, h = 470 } = {}) => frame(`<div class="col" style="padding:22px 32px 28px;gap:16px;height:100%">
    <div class="row" style="gap:14px"><span style="width:50px;height:50px;border-radius:10px;border:1px solid var(--b);display:grid;place-items:center;font-size:24px;color:${UF_CLAUDE};flex:none">✻</span><div class="col grow" style="gap:4px"><span class="row g2"><span class="b6" style="font-size:17px">Claude Agent</span><span class="xs row g1" style="padding:1px 6px;border-radius:4px;background:rgba(161,193,129,.12);color:var(--ok)"><i style="width:5px;height:5px;border-radius:50%;background:var(--ok)"></i>Logged in</span></span><span class="sm mu">v0.31.0 · ACP wrapper for Anthropic’s Claude</span></div><span class="ibtn" style="border:1px solid var(--b);width:30px;height:28px">${ic('more', 'sm')}</span></div>
    <div class="row" style="gap:18px;border-bottom:1px solid var(--b);font-size:13px">${['Account', 'Defaults', 'Models', 'Environment', 'Threads'].map((tab, index) => `<span style="padding:0 0 8px;${index === 0 ? 'color:var(--t);border-bottom:2px solid var(--ac)' : 'color:var(--mu)'}">${tab}</span>`).join('')}</div>
    <div class="row" style="justify-content:space-between;min-height:24px"><span class="b6">Accounts</span><span class="btn sm ghost">${ic('plus', 'xs')}Add Account</span></div>
    ${body}</div>`, { w, h });
const UF_ACCOUNT_MENU = [['Rename…', { icon: 'pencil' }], ['Use for New Threads', { icon: 'star' }], ['Color', { icon: 'palette' }], 'hr', ['Refresh Usage', { icon: 'refresh', key: 'read 2m ago' }], ['Open Usage Page', { icon: 'external' }], ['Show in Finder', { icon: 'folder' }], 'hr', ['Log Out', { icon: 'external' }], ['Remove Account…', { icon: 'trash' }]];

// The New Worktree dialog (worktree_modal.rs): title and branch field, From, the footer.
function ufWorktreeModal({ branch = 'fix-login', error = '', hint = '', footer = '' } = {}) {
  return `<div class="uf-dialog" style="width:560px">
    <div class="row" style="padding:10px 12px;gap:12px;border-bottom:1px solid var(--b)"><span class="row g15 none"><span class="mono g">ST</span><span class="mu">New worktree of storefront</span></span><span class="grow" style="font-size:14px">${branch}<span class="d2-caret" style="height:16px;vertical-align:-3px"></span></span></div>
    <div class="row sm" style="padding:6px 12px;gap:8px;border-bottom:1px solid var(--b)"><span class="mu">From</span><span class="row g1">main${ic('chev-down', 'xs mu')}</span><span class="grow"></span>${hint}</div>
    ${error ? `<div class="sm" style="padding:8px 12px;color:var(--del)">${error}</div>` : ''}
    <div class="row sm" style="padding:6px 12px;gap:8px;color:var(--ph)">${footer || '<span class="grow">Worktree · a new branch and folder</span><span class="row g1">Create<span class="uf-key">⏎</span></span>'}</div></div>`;
}

// Small diagrams for behavior-only topics.
const ufDiagram = (html, { w = 760, h = 230 } = {}) => frame(`<div class="col" style="padding:18px 20px;gap:12px;height:100%">${html}</div>`, { w, h });
const ufLane = (label, cells) => `<div class="row" style="gap:8px"><span class="sm mu" style="width:110px;flex:none">${label}</span>${cells}</div>`;
const ufTurn = (text, { agent = 'claude', kind = '' } = {}) => `<span class="uf-turn ${kind}">${kind === 'compact' ? ic('compress', 'xs') : ufGlyph(agent, 12)}<span>${text}</span></span>`;
const ufArrow = () => `<span style="color:var(--ph)">→</span>`;
