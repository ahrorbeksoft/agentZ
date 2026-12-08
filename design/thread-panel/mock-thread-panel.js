// Thread panel: the demo world and the pieces this round's mocks share. Loaded after
// board/mock.js; names start with tp so they don't clash with it.

ICONS.commit = '<circle cx="12" cy="12" r="3"/><line x1="12" x2="12" y1="3" y2="9"/><line x1="12" x2="12" y1="15" y2="21"/>';
ICONS['file-diff'] = '<path d="M15 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V7Z"/><path d="M9 10h6"/><path d="M12 7v6"/><path d="M9 17h6"/>';
ICONS['panel-right'] = '<rect width="18" height="18" x="3" y="3" rx="2"/><path d="M15 3v18"/>';
ICONS['arrow-up-right'] = '<path d="M7 7h10v10"/><path d="M7 17 17 7"/>';
ICONS.send = '<path d="m5 12 7-7 7 7"/><path d="M12 19V5"/>';
ICONS.sliders = '<line x1="21" x2="14" y1="4" y2="4"/><line x1="10" x2="3" y1="4" y2="4"/><line x1="21" x2="12" y1="12" y2="12"/><line x1="8" x2="3" y1="12" y2="12"/><line x1="21" x2="16" y1="20" y2="20"/><line x1="12" x2="3" y1="20" y2="20"/><line x1="14" x2="14" y1="2" y2="6"/><line x1="8" x2="8" y1="10" y2="14"/><line x1="16" x2="16" y1="18" y2="22"/>';
ICONS.chat2 = '<path d="M7.9 20A9 9 0 1 0 4 16.1L2 22Z"/>';
ICONS.refresh = '<path d="M3 12a9 9 0 0 1 9-9 9.75 9.75 0 0 1 6.74 2.74L21 8"/><path d="M21 3v5h-5"/><path d="M21 12a9 9 0 0 1-9 9 9.75 9.75 0 0 1-6.74-2.74L3 16"/><path d="M8 16H3v5"/>';
ICONS.logout = '<path d="M9 21H5a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2h4"/><polyline points="16 17 21 12 16 7"/><line x1="21" x2="9" y1="12" y2="12"/>';
ICONS.key = '<circle cx="7.5" cy="15.5" r="5.5"/><path d="m21 2-9.6 9.6"/><path d="m15.5 7.5 3 3L22 7l-3-3"/>';

// The user's theme in their screenshot of December 8, 2026 (a dark Zed theme): sampled colors.
const TP_THEME = '--ed:#2a282a;--panel:#26282b;--title:#2b282a;--b:#393b40;--bv:#323438;--t:#e4e5e8;--mu:#b0b1b3;--ph:#8c8e93;--faint:rgba(176,177,179,.5);--ac:#4573e8;--bf:#4573e8;--ok:#84bb80;--del:#e5737a;--warn:#d9b45c;--hov:#323438;--sel:#3a3c42;';
const tpFrame = (html, { w = 1100, h = 680, style = '' } = {}) => frame(html, { w, h, style: TP_THEME + 'background:var(--ed);' + style });

const TP_PROJECT = 'agentZ';
const TP_TITLE = 'Move the header into the thread panel';
const tpAz = (size = 14) => `<span class="mono" style="background:#4b3034;color:#e06c75;width:${size}px;height:${size}px;font-size:${size > 14 ? 8 : 7}px">AZ</span>`;
// Zed's icon as the last used editor's, in the Open button.
const tpZed = () => '<span style="width:14px;height:14px;border-radius:3px;background:#0751cf;color:#fff;display:inline-grid;place-items:center;font:700 9px -apple-system,sans-serif;flex:none">Z</span>';
const tpDot = () => '<span style="position:absolute;top:3px;right:3px;width:6px;height:6px;border-radius:50%;background:var(--ac)"></span>';
const tpNote = (text, style) => note(text, style);

// Header (render_toolbar): "project / title ⌄" and the buttons at the right.
const tpCrumb = (title = TP_TITLE) => `<span class="row g15" style="padding:2px 4px;flex:none">${tpAz()}<span class="sm mu">${TP_PROJECT}</span></span><span class="sm mu" style="flex:none">/</span><span class="row g1" style="padding:2px 4px;min-width:0;font-size:13px"><span class="trunc">${title}</span>${ic('chev-down', 'xs mu')}</span>`;
const tpOpen = () => `<span class="row none" style="height:24px;border:1px solid var(--b);border-radius:6px;background:#323438;font-size:13px"><span class="row g15" style="padding:0 8px">${tpZed()}Open</span><span style="width:1px;align-self:stretch;background:var(--b)"></span><span class="row" style="padding:0 5px;color:var(--mu)">${ic('chev-down', 'xs')}</span></span>`;
const tpToggle = (on = true) => `<span class="ibtn ${on ? 'on' : ''}" style="${on ? 'color:var(--ac)' : ''}">${ic('panel-right', 'sm')}</span>`;
const tpDiffBtn = () => `<span class="ibtn" style="width:auto;padding:0 6px;font-size:12px;gap:4px;display:inline-flex"><span class="okc">+192</span><span class="delc">−0</span></span>`;
const tpTermBtn = (running = true) => `<span class="ibtn">${ic('terminal', 'sm')}${running ? tpDot() : ''}</span>`;
const TP_TODAY_BUTTONS = () => `${tpOpen()}${tpToggle()}${tpDiffBtn()}${tpTermBtn()}${ibtn('more')}`;
const tpHeader = (right = TP_TODAY_BUTTONS(), { title, style = '' } = {}) => `<div class="row g1" style="height:36px;flex:none;padding:0 8px;border-bottom:1px solid var(--b);background:var(--title);${style}">${tpCrumb(title)}<span class="grow"></span><span class="row g15 none">${right}</span></div>`;

// The conversation: a short exchange that fits the world.
const tpBubble = (html) => `<div style="display:flex;justify-content:flex-end;padding:4px 0 12px"><div style="max-width:78%;background:#38383d;border-radius:10px;padding:8px 12px;line-height:21px">${html}</div></div>`;
const tpPara = (html) => `<div style="line-height:22px;padding:4px 0">${html}</div>`;
const tpTool = (icon, html) => `<div class="row" style="min-height:24px;gap:6px;color:#8d929c;font-size:13px"><span style="width:20px;display:inline-flex;justify-content:center">${ic(icon, 'sm')}</span><span class="trunc">${html}</span></div>`;
const TP_CODE = "font:12px 'IBM Plex Mono',Menlo,monospace";
const tpConversation = () => `${tpBubble('Move the Open, changes and terminal buttons out of the header and into the details card, and make the card a sidebar.')}
  ${tpPara('I’ll start from how the header lays its buttons out today, then the details card.')}
  ${tpTool('search', `Searched for <span style="${TP_CODE}">render_toolbar_buttons</span>`)}
  ${tpTool('file', `Read <span style="${TP_CODE}">crates/app/src/thread_inspector.rs</span>`)}
  ${tpTool('pencil', `Edited <span style="${TP_CODE}">agent_view.rs</span> <span class="okc">+148</span> <span class="delc">−0</span>`)}
  ${tpPara('The header now keeps the title. The card is a column at the right of the thread, and the buttons are rows in it, under the branch.')}`;
const tpComposer = ({ newThread = false } = {}) => `<div style="border:1px solid var(--b);border-radius:12px;background:#2e2d31;box-shadow:0 6px 18px rgba(0,0,0,.25);padding:10px 12px 8px">
  <div style="height:${newThread ? 48 : 22}px;color:var(--ph);font-size:14px">${newThread ? 'Ask Claude Agent to build, fix or explain anything…' : 'Ask for follow-up changes'}</div>
  <div class="row g15" style="margin-top:6px"><span class="ibtn sm">${ic('plus', 'sm')}</span><span class="chip" style="border:0;color:var(--t)">${glyph('claude', 'sm')}Claude Agent</span><span class="chip" style="border:0">Opus 5.5 · High ${ic('chev-down', 'xs')}</span><span class="grow"></span>${ibtn('sliders')}<span style="width:26px;height:26px;border-radius:50%;background:${newThread ? '#3a3c42' : 'var(--ac)'};display:inline-grid;place-items:center;color:#fff">${ic('send', 'sm')}</span></div>
</div>`;
// The thread's column: conversation then composer, centered in what it has.
const tpThread = ({ width = 640, extra = '' } = {}) => `<div class="col grow" style="min-width:0;position:relative"><div class="grow" style="overflow:hidden;padding:18px 24px 0;display:flex;justify-content:center"><div style="width:100%;max-width:${width}px">${tpConversation()}</div></div><div style="padding:0 16px 14px;display:flex;justify-content:center"><div style="width:100%;max-width:${width + 16}px">${tpComposer()}</div></div>${extra}</div>`;

// The panel's rows, as the details card draws them (thread_inspector.rs).
const tpIcon = (name) => `<span style="width:16px;display:inline-flex;justify-content:center;color:var(--ph)">${ic(name, 'sm')}</span>`;
const tpRow = (icon, label, end = '', { muted = false, style = '', iconHtml } = {}) => `<div class="row" style="height:30px;gap:10px;padding:0 12px;border-radius:6px;margin:0 4px;font-size:13px;${style}">${iconHtml || tpIcon(icon)}<span class="grow trunc" style="color:${muted ? 'var(--mu)' : 'var(--t)'}">${label}</span>${end}</div>`;
const tpChev = () => `<span style="color:var(--ph);display:inline-flex">${ic('chev-down', 'xs')}</span>`;
const tpHr = () => '<div style="height:1px;background:var(--b);margin:4px 0"></div>';
const tpSection = (rows) => `<div style="padding:5px 0">${rows}</div>`;
const tpHeading = (text, end = '') => `<div class="row" style="height:26px;padding:0 16px;font-size:11px;font-weight:600;letter-spacing:.04em;color:var(--ph);text-transform:uppercase"><span class="grow">${text}</span>${end}</div>`;

const TP = {
  machine: () => tpRow('laptop', 'This Mac', `<span style="color:var(--ph);display:inline-flex">${ic('folder', 'sm')}</span>`),
  branch: () => tpRow('branch', 'main', tpChev()),
  commit: () => tpRow('commit', 'Commit', tpChev(), { muted: true }),
  changes: () => tpRow('file-diff', 'Changes <span style="color:var(--mu)">vs origin/main</span>', '<span class="okc sm">+192</span> <span class="delc sm">−0</span>'),
  openIn: () => tpRow('', 'Open in Zed', `<span class="xs" style="color:var(--ph)">⌘⇧O</span>${tpChev()}`, { iconHtml: `<span style="width:16px;display:inline-flex;justify-content:center">${tpZed()}</span>` }),
  terminal: (running = true) => tpRow('terminal', 'Terminal', running ? '<span class="row g1 sm" style="color:var(--ac)"><span class="dot working"></span>cargo test</span>' : '<span class="xs" style="color:var(--ph)">⌃`</span>'),
  agent: () => tpRow('', 'Claude Agent', `<span style="color:var(--ph);display:inline-flex">${ic('more', 'sm')}</span>`, { iconHtml: `<span style="width:16px;display:inline-flex;justify-content:center">${glyph('claude', 'sm')}</span>` }),
  subchat: () => tpRow('plus', 'New Subchat', '', { muted: true }),
  context: (used = 0.028, label = '28k / 1M') => `<div class="row" style="height:40px;gap:12px;padding:0 16px;font-size:13px"><span style="color:var(--mu)">Context</span><span class="grow" style="height:4px;border-radius:2px;background:#3a3c42;position:relative"><i style="position:absolute;left:0;top:0;bottom:0;width:${Math.max(used * 100, 2)}%;border-radius:2px;background:var(--ac)"></i></span><span>${label}</span></div>`,
};

// Today's card's sections, and the moved controls as rows.
const tpTodayRows = () => tpSection(TP.machine()) + tpHr() + tpSection(TP.branch() + TP.commit() + TP.changes()) + tpHr() + tpSection(TP.subchat()) + tpHr() + TP.context();
const tpAllRows = () => tpSection(TP.machine() + TP.openIn() + TP.terminal()) + tpHr() + tpSection(TP.branch() + TP.commit() + TP.changes()) + tpHr() + tpSection(TP.subchat()) + tpHr() + tpSection(TP.agent()) + tpHr() + TP.context();

// The panel as a docked column (Zed's right dock): full height, a border at its left.
const tpDock = (inner, { w = 280, style = '' } = {}) => `<div class="col none" style="width:${w}px;height:100%;background:var(--panel);border-left:1px solid var(--b);${style}">${inner}</div>`;
// The panel as t3code's card: inset, rounded, with a shadow.
const tpCard = (inner, { w = 272, style = '' } = {}) => `<div class="col none" style="width:${w}px;background:var(--panel);border:1px solid var(--b);border-radius:12px;box-shadow:0 8px 24px rgba(0,0,0,.3);overflow:hidden;${style}">${inner}</div>`;

// A whole thread: header over (thread + panel).
const tpScreen = ({ header = tpHeader(), body, w = 1100, h = 680 } = {}) => tpFrame(`<div class="col" style="height:100%">${header}<div class="row grow" style="min-height:0;align-items:stretch">${body}</div></div>`, { w, h });

// The new thread screen (render_new_thread): the headline and the composer, centered.
const tpStrip = () => `<div class="row g2 sm" style="padding:0 6px;color:var(--mu)"><span class="row g1">${ic('folder', 'xs')}Local ${ic('chev-down', 'xs')}</span><span class="row g1">${ic('laptop', 'xs')}This Mac ${ic('chev-down', 'xs')}</span><span class="grow"></span><span class="row g1">${ic('branch', 'xs')}main ${ic('chev-down', 'xs')}</span></div>`;
const tpNewThread = ({ strip = true, width = 620 } = {}) => `<div class="col grow" style="min-width:0;justify-content:center;align-items:center;padding:0 24px"><div style="width:100%;max-width:${width}px"><div style="text-align:center;font-size:24px;margin-bottom:24px">What should we build in <span class="row" style="display:inline-flex;gap:6px;vertical-align:middle">${tpAz(18)}${TP_PROJECT}</span>?</div>${tpComposer({ newThread: true })}${strip ? `<div style="margin-top:8px">${tpStrip()}</div>` : ''}</div></div>`;
