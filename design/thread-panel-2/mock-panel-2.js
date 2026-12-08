// Thread panel 2: one panel for new and sent threads, the terminal as a bottom toggle, the
// context and usage pinned at the foot. Builds on ../thread-panel/mock-thread-panel.js.

// agentZ's own toggles (threads_sidebar_right_open.svg), and a bottom one drawn the same way.
ICONS['side-open'] = '<rect x="3" y="3" width="18" height="18" rx="2.5"/><rect x="14.5" y="4.5" width="5" height="15" rx="1" fill="currentColor" stroke="none" opacity=".8"/><path d="M13.5 3v18"/>';
ICONS['bottom-open'] = '<rect x="3" y="3" width="18" height="18" rx="2.5"/><rect x="4.5" y="14.5" width="15" height="5" rx="1" fill="currentColor" stroke="none" opacity=".8"/><path d="M3 13.5h18"/>';
ICONS['bottom-closed'] = '<rect x="3" y="3" width="18" height="18" rx="2.5"/><path d="M3 13.5h18"/>';

const p2Btn = (icon, { on = false, dot = false, badge = '' } = {}) => `<span class="ibtn" style="position:relative;${on ? 'color:var(--ac);background:var(--sel)' : ''}">${ic(icon, 'sm')}${dot ? tpDot() : ''}${badge}</span>`;
// The header's right end: the panel's toggle, then the terminal's.
const p2Header = (right) => `<div class="row" style="height:36px;flex:none;padding:0 8px;border-bottom:1px solid var(--b);background:var(--title);justify-content:flex-end;gap:6px">${right}</div>`;

// Rows.
const p2Sub = (state, title, meta) => `<div class="row" style="height:28px;gap:8px;padding:0 12px 0 34px;margin:0 4px;font-size:13px">${dot(state)}<span class="grow trunc">${title}</span><span class="xs" style="color:var(--ph)">${meta}</span></div>`;
const P2_SUBS = () => p2Sub('working', 'Port the bottom toggle', '2m') + p2Sub('working', 'Pin the panel’s foot', '4m') + p2Sub('done', 'Read Zed’s dock code', '12m') + p2Sub('done', 'Screenshot both panels', '18m') + p2Sub('idle', 'Usage in the panel', '31m');
const p2Lineage = () => tpSection(tpRow('', 'Lineage <span style="color:var(--ph)">5</span>', '', { muted: true, iconHtml: tpIcon('split') }) + P2_SUBS() + TP.subchat());
const p2Git = () => tpSection(TP.branch() + TP.commit() + TP.changes());
const p2Where = () => tpSection(TP.machine() + TP.openIn());

// The foot's pieces.
const p2Bar = (label, used, value, color = 'var(--ac)') => `<div class="row" style="height:28px;gap:12px;padding:0 16px;font-size:13px"><span style="color:var(--mu);width:52px;flex:none">${label}</span><span class="grow" style="height:4px;border-radius:2px;background:#3a3c42;position:relative"><i style="position:absolute;left:0;top:0;bottom:0;width:${Math.max(used * 100, 2)}%;border-radius:2px;background:${color}"></i></span><span style="min-width:64px;text-align:right">${value}</span></div>`;
const p2Context = () => p2Bar('Context', 0.326, '326k / 1M');
const p2Usage = () => p2Bar('5-hour', 0.38, '62% left', 'var(--ok)');
const p2Agent = (end = '') => `<div class="row" style="height:34px;gap:10px;padding:0 16px;font-size:13px">${glyph('claude', 'sm')}<span class="grow trunc">Claude Agent <span style="color:var(--ph)">· Max</span></span>${end}<span style="color:var(--ph);display:inline-flex">${ic('more', 'sm')}</span></div>`;
// A foot pinned under the scrolling rows: a rule, then its rows.
const p2Foot = (inner) => `<div style="flex:none;border-top:1px solid var(--b);padding:6px 0;background:var(--panel)">${inner}</div>`;
const P2_FOOT = () => p2Foot(p2Context() + p2Usage());

// The panel: rows that scroll, then the foot.
const p2Panel = (rows, foot = P2_FOOT(), { w = 280 } = {}) => `<div class="col none" style="width:${w}px;height:100%;min-height:0;background:var(--panel);border-left:1px solid var(--b)"><div class="grow" style="overflow:hidden;min-height:0">${rows}</div>${foot}</div>`;
// One panel under the header's right end.
const p2Shot = (rows, { foot = P2_FOOT(), header = p2Header(p2Btn('side-open', { on: true }) + p2Btn('bottom-closed', { dot: true })), h = 640, w = 300 } = {}) =>
  tpFrame(`<div class="col" style="height:100%">${header}<div class="row grow" style="min-height:0;align-items:stretch"><div class="grow" style="background:var(--ed)"></div>${p2Panel(rows, foot)}</div></div>`, { w, h });
// The new thread's and the sent thread's panels side by side.
const p2Pair = (newRows, threadRows, { newFoot = p2Foot(p2Usage()), threadFoot = P2_FOOT(), h = 640 } = {}) =>
  tpFrame(`<div class="row" style="height:100%;gap:24px;align-items:stretch;padding:0 12px">
    <div class="col" style="width:280px"><div class="xs" style="height:22px;line-height:22px;color:var(--ph)">New thread</div><div class="grow" style="min-height:0;border:1px solid var(--b);border-radius:6px;overflow:hidden;display:flex">${p2Panel(newRows, newFoot)}</div></div>
    <div class="col" style="width:280px"><div class="xs" style="height:22px;line-height:22px;color:var(--ph)">Sent thread</div><div class="grow" style="min-height:0;border:1px solid var(--b);border-radius:6px;overflow:hidden;display:flex">${p2Panel(threadRows, threadFoot)}</div></div>
  </div>`, { w: 620, h, style: 'padding-top:8px' });

// New thread pickers, as icon rows like the sent thread's.
const p2PickRow = (icon, value) => tpRow(icon, value, tpChev());
const p2NewIconRows = () => tpSection(p2PickRow('laptop', 'This Mac') + p2PickRow('folder', 'Local') + TP.openIn()) + tpHr() + tpSection(p2PickRow('branch', 'main'));
// Label and value rows, as the new thread's are today.
const p2Kv = (label, icon, value, chev = true) => `<div class="row" style="height:30px;gap:8px;padding:0 12px;margin:0 4px;font-size:13px"><span class="grow" style="color:var(--mu)">${label}</span><span class="row g1" style="color:var(--t)"><span style="color:var(--ph);display:inline-flex">${ic(icon, 'xs')}</span>${value}</span>${chev ? tpChev() : '<span style="width:12px"></span>'}</div>`;

// Subchats: a side question beside a thread that keeps working (t3code's side chat).
const P2_Q = 'Why does the panel’s foot need its own rule?';
const p2Working = () => `<div class="row g15 sm" style="color:var(--mu);padding:6px 0"><span class="dot working"></span>Working 1m 20s</div>`;
// What a subchat says above its first message: where it forked from.
const p2Forked = () => `<div class="row" style="gap:8px;padding:8px 10px;border:1px solid var(--b);border-radius:8px;font-size:12px;color:var(--mu);margin-bottom:10px">${ic('split', 'xs')}<span class="grow trunc">Side chat of <span style="color:var(--t)">${TP_TITLE}</span>, which keeps working</span></div>`;
const p2SubchatBody = () => `${p2Forked()}${tpBubble(P2_Q)}${tpPara('So the rows above can scroll under it: the rule marks where they end, and Context and usage stay put. Without it, the last lineage row would butt against the bars.')}`;
const p2MiniComposer = (placeholder = 'Ask a side question') => `<div style="border:1px solid var(--b);border-radius:10px;background:#2e2d31;padding:8px 10px"><div style="height:20px;color:var(--ph);font-size:13px">${placeholder}</div><div class="row g15" style="margin-top:4px"><span class="grow"></span><span style="width:22px;height:22px;border-radius:50%;background:#3a3c42;display:inline-grid;place-items:center;color:#fff">${ic('send', 'xs')}</span></div></div>`;
// The thread's conversation, still running.
const p2MainThread = ({ width = 560, composer = tpComposer() } = {}) => `<div class="col grow" style="min-width:0"><div class="grow" style="overflow:hidden;padding:18px 24px 0;display:flex;justify-content:center"><div style="width:100%;max-width:${width}px">${tpConversation()}${p2Working()}</div></div><div style="padding:0 16px 14px;display:flex;justify-content:center"><div style="width:100%;max-width:${width + 16}px">${composer}</div></div></div>`;
// The panel's tabs: Details, then each open subchat with its state.
const p2Tab = (label, { on = false, state = '', close = false } = {}) => `<span class="row g15" style="height:26px;padding:0 10px;border-radius:6px;font-size:12px;max-width:170px;${on ? 'background:var(--sel);color:var(--t)' : 'color:var(--mu)'}">${state ? dot(state) : ''}<span class="trunc">${label}</span>${close ? `<span style="color:var(--ph);display:inline-flex">${ic('x', 'xs')}</span>` : ''}</span>`;
const p2Tabs = (tabs, end = '') => `<div class="row" style="height:36px;flex:none;gap:2px;padding:0 6px;border-bottom:1px solid var(--b)">${tabs}<span class="grow"></span>${end}</div>`;
const p2SideTab = (body, { w = 380, tabs, foot = '' } = {}) => `<div class="col none" style="width:${w}px;height:100%;background:var(--panel);border-left:1px solid var(--b)">${tabs}<div class="col grow" style="min-height:0;padding:12px 14px">${'<div class="grow" style="overflow:hidden">' + body + '</div>'}${p2MiniComposer()}</div>${foot}</div>`;
