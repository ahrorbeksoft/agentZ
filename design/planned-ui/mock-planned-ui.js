// Planned UI: the app as today's screenshots show it (One Dark, a 1160 × 740 window), and the
// pieces this round's topics share. Loaded after board/mock.js; names start with pu so they
// don't clash with it.

Object.assign(ICONS, {
  hammer: '<path d="m15 12-8.373 8.373a1 1 0 1 1-3-3L12 9"/><path d="m18 15 4-4"/><path d="m21.5 11.5-1.914-1.914A2 2 0 0 1 19 8.172V7l-2.26-2.26a6 6 0 0 0-4.202-1.756L9 2.96l.92.82A6.18 6.18 0 0 1 12 8.4V10l2 2h1.172a2 2 0 0 1 1.414.586L18.5 14.5"/>',
  'x-circle': '<circle cx="12" cy="12" r="10"/><path d="m15 9-6 6"/><path d="m9 9 6 6"/>',
  'arrow-left': '<path d="m12 19-7-7 7-7"/><path d="M19 12H5"/>',
  'arrow-up-right': '<path d="M7 7h10v10"/><path d="M7 17 17 7"/>',
  'circle-up': '<circle cx="12" cy="12" r="10"/><path d="m16 12-4-4-4 4"/><path d="M12 16V8"/>',
  rotate: '<path d="M21 12a9 9 0 0 0-9-9 9.75 9.75 0 0 0-6.74 2.74L3 8"/><path d="M3 3v5h5"/><path d="M3 12a9 9 0 0 0 9 9 9.75 9.75 0 0 0 6.74-2.74L21 16"/><path d="M16 16h5v5"/>',
  download: '<path d="M21 15v4a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2v-4"/><polyline points="7 10 12 15 17 10"/><line x1="12" x2="12" y1="15" y2="3"/>',
  eye2: '<path d="M2.062 12.348a1 1 0 0 1 0-.696 10.75 10.75 0 0 1 19.876 0 1 1 0 0 1 0 .696 10.75 10.75 0 0 1-19.876 0"/><circle cx="12" cy="12" r="3"/>',
  bell2: '<path d="M10.268 21a2 2 0 0 0 3.464 0"/><path d="M3.262 15.326A1 1 0 0 0 4 17h16a1 1 0 0 0 .74-1.673C19.41 13.956 18 12.499 18 8A6 6 0 0 0 6 8c0 4.499-1.411 5.956-2.738 7.326"/>',
  db: '<ellipse cx="12" cy="5" rx="9" ry="3"/><path d="M3 5V19A9 3 0 0 0 21 19V5"/><path d="M3 12A9 3 0 0 0 21 12"/>',
  broom: '<path d="m13 11 9-9"/><path d="M14.6 12.6c.8.8.9 2.1.2 3L10 22l-8-8 6.4-4.8c.9-.7 2.2-.6 3 .2Z"/><path d="m6.8 10.4 6.8 6.8"/><path d="m5 17 1.4-1.4"/>',
  send: '<path d="M14.536 21.686a.5.5 0 0 0 .937-.024l6.5-19a.496.496 0 0 0-.635-.635l-19 6.5a.5.5 0 0 0-.024.937l7.93 3.18a2 2 0 0 1 1.112 1.11z"/><path d="m21.854 2.147-10.94 10.939"/>',
  fork: '<circle cx="12" cy="18" r="3"/><circle cx="6" cy="6" r="3"/><circle cx="18" cy="6" r="3"/><path d="M18 9v2c0 .6-.4 1-1 1H7c-.6 0-1-.4-1-1V9"/><path d="M12 12v3"/>',
  reply: '<polyline points="9 17 4 12 9 7"/><path d="M20 18v-2a4 4 0 0 0-4-4H4"/>',
  subchat: '<path d="M14 9a2 2 0 0 1-2 2H6l-4 4V4a2 2 0 0 1 2-2h8a2 2 0 0 1 2 2z"/><path d="M18 9h2a2 2 0 0 1 2 2v11l-4-4h-6a2 2 0 0 1-2-2v-1"/>',
  volume: '<path d="M11 4.702a.705.705 0 0 0-1.203-.498L6.413 7.587A1.4 1.4 0 0 1 5.416 8H3a1 1 0 0 0-1 1v6a1 1 0 0 0 1 1h2.416a1.4 1.4 0 0 1 .997.413l3.383 3.384A.705.705 0 0 0 11 19.298z"/><path d="M16 9a5 5 0 0 1 0 6"/>',
  'corner-up': '<polyline points="9 14 4 9 9 4"/><path d="M20 20v-7a4 4 0 0 0-4-4H4"/>',
  hash: '<line x1="4" x2="20" y1="9" y2="9"/><line x1="4" x2="20" y1="15" y2="15"/><line x1="10" x2="8" y1="3" y2="21"/><line x1="16" x2="14" y1="3" y2="21"/>',
  minus: '<path d="M5 12h14"/>',
  'pencil-line': '<path d="M12 20h9"/><path d="M16.376 3.622a1 1 0 0 1 3.002 3.002L7.368 18.635a2 2 0 0 1-.855.506l-2.872.838a.5.5 0 0 1-.62-.62l.838-2.872a2 2 0 0 1 .506-.854z"/>',
  'file-x': '<path d="M15 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V7Z"/><path d="M14 2v4a2 2 0 0 0 2 2h4"/><path d="m14.5 12.5-5 5"/><path d="m9.5 12.5 5 5"/>',
  warn: '<path d="m21.73 18-8-14a2 2 0 0 0-3.48 0l-8 14A2 2 0 0 0 4 21h16a2 2 0 0 0 1.73-3"/><path d="M12 9v4"/><path d="M12 17h.01"/>',
  'git-merge': '<circle cx="18" cy="18" r="3"/><circle cx="6" cy="6" r="3"/><path d="M6 21V9a9 9 0 0 0 9 9"/>',
});

// The demo world: storefront, its working thread with eight subthreads (four at once), and a
// finished one.
const PU_PARENT = 'Speed up the checkout page';
// Subthreads in the order they were started, with their state as the screenshot has them.
const PU_SUBS = [
  { title: 'Profile the cart API', state: 'done', time: '4m 20s', started: '13m' },
  { title: 'Check the Lighthouse score', state: 'failed', time: '1m 35s', started: '13m' },
  { title: 'Lazy-load the product images', state: 'running', time: '12m', started: '12m' },
  { title: 'Cache the price lookups', state: 'running', time: '9m', started: '9m' },
  { title: 'Split the checkout bundle', state: 'running', time: '8m', started: '8m' },
  { title: 'Inline the critical CSS', state: 'running', time: '5m', started: '5m' },
  { title: 'Audit third-party scripts', state: 'queued', time: '', started: '4m' },
  { title: 'Rewrite the cart reducer tests', state: 'queued', time: '', started: '4m' },
];
const puSubs = (state) => PU_SUBS.filter((sub) => sub.state === state);

const puMono = () => '<span class="mono g">ST</span>';
const puMuted = (text) => `<span style="color:var(--ph)">${text}</span>`;
const puCode = (text) => `<span style="font:12px 'IBM Plex Mono',Menlo,monospace;background:rgba(220,224,229,.08);border-radius:4px;padding:1px 4px">${text}</span>`;

// Window: the title bar as the app draws it, then the body.
const puTitle = () => `<div class="row" style="height:40px;flex:none;background:var(--title);border-bottom:1px solid var(--b);padding:0 10px 0 78px;gap:14px">${lights().replace('class="lights"', 'class="lights" style="position:absolute;left:12px;top:14px"')}<span style="color:var(--mu);display:inline-flex">${ic('sidebar', 'sm')}</span><span class="row g15 sm" style="color:var(--t)">${ic('list', 'sm mu')}All projects ${ic('chev-down', 'xs mu')}</span><span class="grow"></span><span class="ibtn" style="position:relative">${ic('server', 'sm')}<span class="badge-dot" style="background:var(--ac)"></span></span><span class="seg" style="font-size:13px"><span class="on" style="color:var(--ac);background:#3d4a5c">Agents</span><span style="color:var(--t)">Workspaces</span></span></div>`;
const puWin = (body, { w = 1160, h = 740, extra = '' } = {}) => `<div class="m" style="width:${w}px;height:${h}px;display:flex;flex-direction:column;border:1px solid #1e2127;border-radius:10px">${puTitle()}<div class="row grow" style="min-height:0;align-items:stretch;position:relative">${body}${extra}</div></div>`;

// The sidebar's thread cards.
const puCard = (title, meta, { on = false, working = false, subs = 0 } = {}) => `<div style="margin:0 4px 2px;padding:8px 10px;border-radius:6px;${on ? 'background:var(--sel)' : ''}">
  <div class="row g2" style="height:20px">${puMono()}<span class="grow sm mu">storefront</span>${working ? `<span class="row g1 sm" style="color:var(--ac)"><span class="spin"></span>Working</span>` : `<span class="sm mu">${meta}</span>`}</div>
  <div style="font-size:14px;margin:4px 0 2px">${title}</div>
  <div class="row g15 sm" style="color:var(--mu)">${ic('server', 'xs')}This Mac<span class="grow"></span>${subs ? `<span class="cnt">${ic('bot', 'xs')}${subs}</span>` : ''}${ic('terminal', 'xs')}</div>
</div>`;
const puSidebar = (active = 'parent') => `<div class="col none" style="width:290px;background:var(--panel);border-right:1px solid var(--b)">
  <div class="row g15" style="height:36px;border-bottom:1px solid var(--b);padding:0 10px 0 14px;color:var(--ph)">${ic('search', 'sm')}<span class="grow sm">Search…</span>${ic('plus', 'sm mu')}</div>
  <div class="col grow" style="padding:6px 0">${puCard(PU_PARENT, '', { on: active === 'parent', working: true, subs: 6 })}${puCard('Fix the flaky login test', '1h', { on: active === 'finished' })}${puCard('Add tests for the rate limiter', '3h')}${puCard('Dark mode for the order emails', '1d')}</div>
  <div class="row g2 sm" style="height:36px;border-top:1px solid var(--b);padding:0 14px;color:var(--mu)">${ic('settings', 'sm')}Settings</div>
</div>`;

// The thread's header and its two toggles.
const puHeader = (title = PU_PARENT) => `<div class="row g2" style="height:36px;flex:none;border-bottom:1px solid var(--b);background:var(--title);padding:0 10px 0 12px">${puMono()}<span class="sm mu">storefront</span><span class="sm mu">/</span><span class="row g1" style="font-size:13px">${title}${ic('chev-down', 'xs mu')}</span><span class="grow"></span><span class="ibtn on" style="color:var(--ac)">${ic('split', 'sm')}</span><span class="ibtn">${ic('panel-bottom', 'sm')}</span></div>`;

// Conversation pieces.
const puBubble = (text, { style = '', after = '' } = {}) => `<div style="display:flex;flex-direction:column;align-items:flex-end;padding:6px 0 12px;${style}"><div style="max-width:78%;background:#3a3f4b;border-radius:12px;padding:8px 12px;line-height:21px">${text}</div>${after}</div>`;
const puPara = (html, style = '') => `<div style="line-height:22px;padding:4px 0 8px;${style}">${html}</div>`;
const puFold = (label) => `<div class="row g1" style="height:28px;color:var(--mu);font-size:13px">${label}${ic('chev-right', 'xs')}</div><div style="height:1px;background:var(--b);margin:2px 0 10px"></div>`;
const puFooter = (time = '') => `<div class="row" style="gap:12px;color:var(--ph);padding:0 0 10px">${['copy', 'fork', 'reply', 'subchat', 'volume'].map((name) => ic(name, 'xs')).join('')}${time ? `<span class="xs">${time}</span>` : ''}</div>`;
const puTool = (icon, html) => `<div class="row g2" style="height:24px;color:var(--mu);font-size:13px">${ic(icon, 'sm')}<span class="trunc">${html}</span></div>`;

// The composer.
const puComposer = ({ text = '', placeholder = 'Message the agent…', working = false, top = '', border = 'var(--b)', send = '' } = {}) => `<div style="border:1px solid ${border};border-radius:12px;background:#2c313a;padding:10px 12px 8px">
  ${top}<div style="min-height:40px;font-size:14px;line-height:21px;${text ? '' : 'color:var(--ph)'}">${text || placeholder}</div>
  <div class="row g2" style="margin-top:6px">${ic('plus', 'sm mu')}<span class="row g1 sm" style="color:var(--t)">${glyph('claude', 'sm')}Claude Agent ${ic('chev-down', 'xs mu')}</span><span class="grow"></span>${send || (working ? `<span style="width:28px;height:28px;border-radius:6px;background:rgba(208,114,119,.15);display:inline-grid;place-items:center;color:var(--del)">${ic('stop', 'sm')}</span>` : `<span style="width:30px;height:30px;border-radius:50%;background:#3a3f4b;display:inline-grid;place-items:center;color:var(--mu)">${ic('send', 'sm')}</span>`)}</div>
</div>`;

// The thread column: conversation, then what sits over the composer, then the composer.
const puThread = ({ conversation, above = '', composer = puComposer(), width = 560, header = puHeader() } = {}) => `<div class="col grow" style="min-width:0">${header}<div class="grow" style="overflow:hidden;padding:14px 20px 0;display:flex;justify-content:center"><div style="width:100%;max-width:${width}px">${conversation}</div></div>${above}<div style="padding:8px 16px 14px">${composer}</div></div>`;

// The thread panel (thread_inspector.rs) and its lineage rows.
const puPanelRow = (icon, label, end = '') => `<div class="row g2" style="height:30px;padding:0 14px;font-size:13px">${ic(icon, 'sm mu')}<span class="grow trunc">${label}</span>${end}</div>`;
const puBotIcon = (state) => `<span style="position:relative;display:inline-flex;color:var(--mu)">${ic('bot', 'sm')}${state === 'running' ? '<span style="position:absolute;right:-2px;bottom:-2px;width:6px;height:6px;border-radius:50%;background:var(--ac);border:1px solid var(--panel)"></span>' : ''}</span>`;
const puSubRow = (sub, end, { indent = 0, dim = false, icon } = {}) => `<div class="row g2" style="height:30px;padding:0 14px 0 ${14 + indent}px;font-size:13px;${dim ? 'opacity:.6' : ''}">${icon || puBotIcon(sub.state)}<span class="grow trunc">${sub.title}</span>${end}</div>`;
const puLineageHead = (text) => `<div class="xs" style="padding:10px 14px 4px;color:var(--mu)">${text}</div>`;
const puPanel = (lineage, { w = 280 } = {}) => `<div class="col none" style="width:${w}px;background:var(--panel);border-left:1px solid var(--b)">${puPanelRow('server', 'This Mac', ic('folder', 'sm mu'))}${puPanelRow('arrow-up-right', 'Open In…', ic('chev-down', 'xs mu'))}<div style="height:1px;background:var(--b);margin:6px 0"></div>${lineage}</div>`;
const puTime = (text) => `<span class="xs" style="color:var(--ph)">${text}</span>`;

// Today's lineage: working newest first, queued among them, the finished folded.
const puLineageToday = () => puLineageHead('Lineage · 4 running') + [...puSubs('running'), ...puSubs('queued')].sort((a, b) => parseInt(a.started, 10) - parseInt(b.started, 10)).map((sub) => puSubRow(sub, puTime(sub.started))).join('') + puSubRow({ title: 'Previous agents', state: 'done' }, `<span class="xs" style="color:var(--del)">1 failed</span><span class="xs mu">2</span>${ic('chev-right', 'xs mu')}`);

// The parent's conversation as the screenshot has it, with the card given.
const puParentConversation = (card) => `${puBubble('The checkout page takes 4 seconds to become interactive on a phone. Find out why and speed it up, in parallel where you can.')}
  ${puFold('Working for 14m 12s')}
  ${puPara('I’ll profile the page first, then split the work into subthreads.')}
  ${puTool('hammer', 'Read 1 file and ran 1 command')}
  <div style="height:6px"></div>${card}
  ${puPara('Eight subthreads are on it; four run at once and the rest wait their turn. I’ll put their findings together once they’re back.', 'padding-top:10px')}`;

// The "Started 8 subthreads" card's rows (subthreads.rs's batch card).
const puStateEnd = (sub) => {
  if (sub.state === 'running') return `<span style="color:var(--del);display:inline-flex">${ic('stop', 'xs')}</span>`;
  if (sub.state === 'queued') return '<span class="sm mu">Queued</span>';
  if (sub.state === 'failed') return `<span class="sm" style="color:var(--del)">Failed · ${sub.time}</span>`;
  return `<span class="sm mu">Done · ${sub.time}</span>`;
};
const puStateIcon = (state) => ({
  running: '<span class="spin"></span>',
  queued: ic('clock', 'sm mu'),
  done: `<span style="color:var(--ok);display:inline-flex">${ic('check', 'sm')}</span>`,
  failed: `<span style="color:var(--del);display:inline-flex">${ic('x', 'sm')}</span>`,
}[state]);
const puCardRow = (sub, end = puStateEnd(sub)) => `<div class="row g2" style="height:30px;padding:0 12px;border-top:1px solid var(--b);font-size:13px"><span style="width:16px;display:inline-flex;justify-content:center">${puStateIcon(sub.state)}</span><span class="trunc">${sub.title}</span><span class="sm" style="color:var(--ph)">· Opus 5.5</span><span class="grow"></span>${end}<span class="sm" style="color:var(--ac)">Open ↗</span></div>`;
const puBatch = (rows, head = `Started 8 subthreads ${puMuted('· 4 running · 2 queued')}`) => `<div style="border:1px solid var(--b);border-radius:8px;background:rgba(255,255,255,.015);overflow:hidden"><div class="row" style="height:32px;padding:0 12px;font-size:13px">${head}</div>${rows}</div>`;

// Settings pieces, as settings_page.rs draws them.
const PU_NAV = [
  ['agentZ', [['settings', 'General'], ['eye2', 'Appearance'], ['bell2', 'Notifications']]],
  ['Threads', [['chat', 'Threads'], ['users', 'Subthreads'], ['pencil', 'Thread titles'], ['file', 'Artifacts']]],
  ['Agents', [['zap', 'Agents'], ['activity', 'Usage'], ['note', 'Skills'], ['hammer', 'MCP Servers']]],
  ['Machines', [['server', 'Machines'], ['db', 'Storage']]],
  ['Projects', [['', 'storefront']]],
];
const puNav = (active, { search = '', dense = false, filter } = {}) => PU_NAV.map(([group, items]) => {
  const shown = items.filter(([, name]) => !filter || filter.includes(name));
  if (!shown.length) return '';
  return `<div class="xs" style="padding:${dense ? '8px 12px 2px' : '12px 12px 4px'};color:var(--mu)">${group}</div>` + shown.map(([icon, name]) => `<div class="row g2" style="height:${dense ? 26 : 29}px;margin:0 4px;padding:0 8px;border-radius:6px;font-size:13px;${name === active ? 'background:var(--sel);color:var(--t)' : 'color:var(--mu)'}">${icon ? ic(icon, 'sm') : puMono()}${name}</div>`).join('');
}).join('');
const puSearch = (value = '', { focus = false } = {}) => `<div class="row g2" style="height:28px;margin:8px;padding:0 8px;border:1px solid ${focus ? 'var(--bf)' : 'var(--b)'};border-radius:6px;background:var(--ed);font-size:13px;${value ? '' : 'color:var(--ph)'}">${ic('search', 'sm mu')}<span class="grow">${value || 'Search settings…'}</span>${value ? ic('x', 'xs mu') : ''}</div>`;
const puSwitch = (on) => `<span style="width:32px;height:18px;border-radius:9px;background:${on ? 'var(--ac)' : '#3a3f4b'};position:relative;flex:none;display:inline-block"><i style="position:absolute;top:2px;${on ? 'right:2px' : 'left:2px'};width:14px;height:14px;border-radius:50%;background:${on ? '#fff' : '#8a8f9a'}"></i></span>`;
const puDrop = (value) => `<span class="row g1" style="height:24px;padding:0 8px;border:1px solid var(--b);border-radius:6px;font-size:13px">${value}${ic('chev-down', 'xs mu')}</span>`;
const puStepper = (value) => `<span class="row" style="height:24px;border:1px solid var(--b);border-radius:6px;font-size:13px"><span style="width:24px;display:inline-grid;place-items:center;color:var(--mu)">${ic('minus', 'xs')}</span><span style="min-width:56px;text-align:center;border-left:1px solid var(--b);border-right:1px solid var(--b);padding:0 6px">${value}</span><span style="width:24px;display:inline-grid;place-items:center;color:var(--mu)">${ic('plus', 'xs')}</span></span>`;
const puButton = (label, style = '') => `<span class="btn sm" style="${style}">${label}</span>`;
const puSetRow = (title, desc, control, { first = false, titleExtra = '', style = '' } = {}) => `<div class="row g3" style="padding:12px 16px;${first ? '' : 'border-top:1px solid var(--b);'}${style}"><div class="grow"><div class="row g15" style="font-size:14px;font-weight:500">${title}${titleExtra}</div>${desc ? `<div class="sm" style="color:var(--mu);margin-top:3px;line-height:17px">${desc}</div>` : ''}</div>${control}</div>`;
const puGroup = (title, rows, { headEnd = '' } = {}) => `<div class="row" style="font-size:16px;font-weight:600;margin:18px 0 10px">${title}<span class="grow"></span>${headEnd}</div><div style="border:1px solid var(--b);border-radius:8px;background:rgba(255,255,255,.02)">${rows}</div>`;
// Settings › General's content, as the screenshot has it.
const puGeneral = () => `<div style="font-size:18px;font-weight:600">General</div>` +
  puGroup('Projects', puSetRow('Combine matching repositories across machines', 'Checkouts of one repository, on this machine or others, share one entry in the projects list.', puSwitch(true), { first: true }) + puSetRow('Combine by', 'Projects from the same repository share one row.', puDrop('Group by repository')) + puSetRow('Show repository owner', 'Combined projects named by their repository show it as owner/repo.', puSwitch(true))) +
  puGroup('Server', puSetRow('Start at login', 'Starts the server when you log in, before agentZ opens, so scripts using agentz-server call can reach it.', puSwitch(false), { first: true }));
const puSubthreadsPage = (control, desc = 'How many subthreads a thread runs at once; more wait their turn.') => `<div style="font-size:18px;font-weight:600">Subthreads</div>` + puGroup('Subthreads', puSetRow('Subthreads at once', desc, control, { first: true }));

// A modal sheet over the dimmed app.
const puDim = (opacity = 0.45) => `<div style="position:absolute;inset:0;background:rgba(0,0,0,${opacity})"></div>`;
const puSheet = (inner, style) => `<div style="position:absolute;${style};background:var(--ed);border:1px solid var(--b);border-radius:12px;box-shadow:0 24px 64px rgba(0,0,0,.55);overflow:hidden;display:flex">${inner}</div>`;
const puClose = () => `<span class="ibtn" style="position:absolute;top:10px;right:10px">${ic('x', 'sm')}</span>`;

// The app's confirm dialog (confirm_dialog.rs): icon tile, title, message, a box, buttons.
const puCheck = (on, label) => `<div class="row g2" style="font-size:13px;margin-top:12px"><span style="width:16px;height:16px;border-radius:4px;flex:none;display:inline-grid;place-items:center;${on ? 'background:var(--ac);color:#1b1f26' : 'border:1px solid var(--b)'}">${on ? ic('check', 'xs') : ''}</span>${label}</div>`;
const puConfirm = ({ icon = 'stop', title, message, extra = '', buttons, w = 380, style = '' }) => `<div style="position:absolute;${style};width:${w}px;background:var(--panel);border:1px solid var(--b);border-radius:10px;box-shadow:0 24px 64px rgba(0,0,0,.55)">
  <div style="padding:16px 18px 14px"><div class="row g3"><span style="width:30px;height:30px;border-radius:7px;background:rgba(208,114,119,.14);color:var(--del);display:inline-grid;place-items:center">${ic(icon, 'sm')}</span><span style="font-size:15px">${title}</span></div>
  <div style="margin-top:12px;font-size:13px;line-height:19px;color:var(--t)">${message}</div>${extra}</div>
  <div class="row g2" style="justify-content:flex-end;padding:10px 14px;border-top:1px solid var(--b)">${buttons}</div></div>`;
const puDanger = (label) => `<span class="btn sm" style="color:var(--del);border-color:rgba(208,114,119,.45);background:rgba(208,114,119,.08)">${label}</span>`;
const puGhost = (label) => `<span class="btn sm ghost" style="color:var(--t)">${label}</span>`;

// Zed's callout (ui::Callout): an icon of its severity, title, description, actions.
const puCallout = ({ tone = 'error', icon = 'x-circle', title, desc, actions = '', style = '' }) => {
  const colors = { error: ['rgba(208,114,119,.10)', 'var(--del)'], warn: ['rgba(222,193,132,.09)', 'var(--warn)'], info: ['rgba(116,173,232,.09)', 'var(--ac)'] }[tone];
  return `<div class="row g2" style="align-items:flex-start;padding:10px 16px;background:${colors[0]};border-top:1px solid var(--b);${style}"><span style="color:${colors[1]};display:inline-flex;margin-top:2px">${ic(icon, 'sm')}</span><div class="grow"><div style="font-size:13px">${title}</div>${desc ? `<div class="sm" style="color:var(--mu);margin-top:3px;line-height:17px">${desc}</div>` : ''}</div>${actions}</div>`;
};

// The finished thread (Fix the flaky login test), as the screenshot has it.
const PU_ASK1 = 'The login test fails about one run in five on CI. Find out why and fix it.';
const PU_REPLY1 = 'The test clicks <b>Sign in</b> before the form’s submit handler is attached, so on a slow runner the click does nothing. I made it wait for the form to be ready, and it passed 20 runs in a row.';
const PU_ASK2 = 'Also check the signup test for the same race.';
const PU_REPLY2 = 'The signup test waits for the network to settle before it clicks, so it doesn’t have the race. I left it as it is.';
const puFinishedConversation = ({ ask1 = puBubble(PU_ASK1), between = '', ask2 = puBubble(PU_ASK2), after2 = '' } = {}) => `${ask1}${puFold('Worked for 3m 42s')}${puPara(PU_REPLY1)}${puFooter('9:43 AM')}${between}${ask2}${after2 || `${puFold('Worked for 41s')}${puPara(PU_REPLY2)}${puFooter('9:47 AM')}`}`;
const puFinishedWin = (thread, { panel = true } = {}) => puWin(puSidebar('finished') + thread + (panel ? puPanel('') : ''));
