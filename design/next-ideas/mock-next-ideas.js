// Next ideas: the app as today's screenshots show it (One Dark, a 1160 × 740 window, the
// scratch build's storefront and api threads), and the pieces this round's topics share.
// Loaded after board/mock.js and planned-ui's mocks; names start with ni so they don't clash.

Object.assign(ICONS, {
  mic: '<path d="M12 2a3 3 0 0 0-3 3v7a3 3 0 0 0 6 0V5a3 3 0 0 0-3-3Z"/><path d="M19 10v2a7 7 0 0 1-14 0v-2"/><line x1="12" x2="12" y1="19" y2="22"/>',
  'arrow-down': '<path d="M12 5v14"/><path d="m19 12-7 7-7-7"/>',
  'arrow-up': '<path d="m5 12 7-7 7 7"/><path d="M12 19V5"/>',
  wrap: '<path d="M3 6h18"/><path d="M3 12h15a3 3 0 1 1 0 6h-4"/><polyline points="16 16 14 18 16 20"/><path d="M3 18h7"/>',
  'mail-dot': '<path d="M22 13V6a2 2 0 0 0-2-2H4a2 2 0 0 0-2 2v12c0 1.1.9 2 2 2h9"/><path d="m22 7-8.97 5.7a1.94 1.94 0 0 1-2.06 0L2 7"/><circle cx="19" cy="18" r="3"/>',
  archive: '<rect width="20" height="5" x="2" y="3" rx="1"/><path d="M4 8v11a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V8"/><path d="M10 12h4"/>',
  'file-text': '<path d="M15 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V7Z"/><path d="M14 2v4a2 2 0 0 0 2 2h4"/><path d="M10 9H8"/><path d="M16 13H8"/><path d="M16 17H8"/>',
  square: '<rect width="16" height="16" x="4" y="4" rx="3"/>',
  'check-square': '<rect width="16" height="16" x="4" y="4" rx="3"/><path d="m8.5 12 2.5 2.5 4.5-5"/>',
});

// The threads as the scratch build's sidebar has them, newest first.
const NI_THREADS = [
  { id: 'profile', project: 'storefront', title: 'Profile the product page', state: 'working' },
  { id: 'keys', project: 'storefront', title: 'Rotate the staging API keys', state: 'pending', waited: '12m' },
  { id: 'runner', project: 'api', title: 'Pick a test runner for the API', state: 'awaiting', waited: '4m', machine: 'devbox' },
  { id: 'checkout', project: 'storefront', title: 'Checkout page with pay button', state: 'done' },
  { id: 'notes', project: 'storefront', title: 'Draft the release notes', state: 'done' },
  { id: 'limiter', project: 'api', title: 'Write tests for the rate limiter', state: 'done', unseen: true, waited: '1h', machine: 'devbox' },
];
const niThread = (id) => NI_THREADS.find((thread) => thread.id === id);

const niMono = (project) => (project === 'api' ? '<span class="mono t">AI</span>' : '<span class="mono g">ST</span>');
const niMachine = (thread) => (thread.machine === 'devbox' ? 'Devbox 1' : 'This Mac');
const NI_STATE = {
  working: ['var(--ac)', 'Working'],
  pending: ['var(--warn)', 'Pending Approval'],
  awaiting: ['var(--pur)', 'Awaiting Input'],
  done: ['var(--ok)', 'Completed'],
};
// The card's state, top right, with how long it has waited when `waited` is on.
const niPill = (thread, { waited = false } = {}) => {
  const [color, label] = NI_STATE[thread.state];
  const lead = thread.state === 'working' ? '<span class="spin"></span>' : `<span style="width:6px;height:6px;border-radius:50%;background:${color}"></span>`;
  const time = waited && thread.waited && (thread.state !== 'done' || thread.unseen) ? `<span style="color:var(--ph);font-variant-numeric:tabular-nums">· ${thread.waited}</span>` : '';
  return `<span class="row g1 sm" style="color:${color};font-weight:500">${lead}${label}${time}</span>`;
};

// A sidebar card (sidebar/thread_card.rs), as today's screenshot draws it.
function niCard(thread, { active = false, selected = false, hint = '', waited = false, end = '', style = '', unread } = {}) {
  const background = active ? 'background:var(--sel);' : selected ? 'background:rgba(116,173,232,.16);box-shadow:inset 0 0 0 1px rgba(116,173,232,.35);' : '';
  const isUnread = unread ?? thread.unseen;
  const trailing = hint ? `<span class="kbd" style="height:20px;font-size:12px;color:var(--t);border-color:var(--bf);background:#2a3546">${hint}</span>` : end || `<span style="color:var(--faint);display:inline-flex">${ic('pin', 'xs')}</span><span style="width:14px;height:14px;border-radius:3px;background:#c8ccd4;color:#2f343e;display:inline-grid;place-items:center;font-size:8px;font-weight:700">›_</span>`;
  return `<div style="margin:0 4px 2px;padding:9px 10px 8px;border-radius:7px;${background}${style}">
    <div class="row g2" style="height:20px">${niMono(thread.project)}<span class="grow trunc" style="font-size:13px;color:var(--mu)">${thread.project}</span>${niPill(thread, { waited })}</div>
    <div class="row g15" style="font-size:14.5px;margin:6px 0 5px">${isUnread ? '<span style="width:7px;height:7px;border-radius:50%;background:var(--ac);flex:none"></span>' : ''}<span class="trunc">${thread.title}</span></div>
    <div class="row g15 sm" style="color:var(--mu);height:18px">${ic(thread.machine === 'devbox' ? 'server' : 'laptop', 'xs')}${niMachine(thread)}<span class="grow"></span><span class="row g2">${trailing}</span></div>
  </div>`;
}

const niSearchHead = (value = '', { focus = false, end = '' } = {}) => `<div class="row g15" style="height:38px;flex:none;border-bottom:1px solid var(--b);padding:0 12px 0 14px;${focus ? 'box-shadow:inset 0 -1px 0 var(--bf);' : ''}">${ic('search', 'sm mu')}<span class="grow" style="font-size:14px;${value ? '' : 'color:var(--ph)'}">${value || 'Search…'}</span>${end || ic('plus', 'sm mu')}</div>`;
const niSidebarFoot = (inner = '') => inner || `<div class="row g3" style="height:36px;flex:none;border-top:1px solid var(--b);padding:0 14px;color:var(--mu)">${ic('settings', 'sm')}${ic('activity', 'sm')}${ic('list', 'sm')}</div>`;
// The sidebar: its search, the cards, its foot. `cards` is HTML.
const niSidebar = (cards, { head = niSearchHead(), foot = niSidebarFoot(), w = 290, over = '' } = {}) => `<div class="col none" style="width:${w}px;background:var(--panel);border-right:1px solid var(--b);position:relative">${head}<div class="col grow" style="padding:8px 0;min-height:0;overflow:hidden">${cards}</div>${foot}${over}</div>`;
const niCards = (options = {}, { active = 'checkout', only } = {}) => NI_THREADS.filter((thread) => !only || only.includes(thread.id)).map((thread) => niCard(thread, { active: thread.id === active, ...(options[thread.id] || {}), ...(options.all || {}) })).join('');
// Just the sidebar, for topics about it.
const niSidebarFrame = (cards, { h = 620, w = 290, head, foot, over = '' } = {}) => frame(niSidebar(cards, { head, foot, w, over }), { w, h, style: 'display:flex' });

// The thread's header as today's: project, title, the panel toggles.
const niHeader = (thread = niThread('checkout'), { end = '' } = {}) => `<div class="row g2" style="height:38px;flex:none;border-bottom:1px solid var(--b);background:var(--title);padding:0 10px 0 12px">${niMono(thread.project)}<span class="sm mu">${thread.project}</span><span class="sm mu">/</span><span class="row g1" style="font-size:13.5px">${thread.title}${ic('chev-down', 'xs mu')}</span><span class="grow"></span>${end}<span class="ibtn on" style="color:var(--ac)">${ic('split', 'sm')}</span><span class="ibtn">${ic('panel-bottom', 'sm')}</span></div>`;

// The conversation pieces of the demo thread.
const niTag = () => `<span class="row g1" style="color:var(--ph)">${ic('chat', 'xs')}agentZ CLI</span>`;
const niAsk = (text) => `<div style="display:flex;justify-content:flex-end;padding:6px 0 14px"><div class="row g2" style="max-width:82%;background:#3a3f4b;border-radius:12px;padding:8px 12px;line-height:21px">${text}${ic('chev-down', 'xs mu')}</div></div>`;
const niFooter = (time = '16:07') => `<div class="row" style="gap:12px;color:var(--ph);padding:2px 0 14px">${['copy', 'fork', 'reply', 'subchat', 'volume'].map((name) => ic(name, 'xs')).join('')}<span class="xs">${time} · Sonnet · Medium</span></div>`;
const niDone = (path, time) => `${puPara(`Done: write ${path}`)}${niFooter(time)}`;
const niDemoConversation = () => `${niAsk('Wire the pay button to the orders API')}${niDone('src/app/checkout/page.tsx', '16:07')}${niAsk('Make createOrder post the cart')}${niDone('src/lib/orders.ts', '16:07')}${niAsk('Add the orders route')}${niDone('src/app/api/orders/route.ts', '16:07')}`;

const niComposer = () => `<div style="border:1px solid var(--b);border-radius:12px;background:#2c313a;padding:10px 12px 8px"><div style="min-height:40px;font-size:14px;color:var(--ph)">Message the agent…</div><div class="row g2" style="margin-top:6px;font-size:13px;white-space:nowrap;overflow:hidden">${ic('plus', 'sm mu')}<span class="row g1">${ic('terminal', 'xs mu')}Sonnet · Medium ${ic('chev-down', 'xs mu')}</span><span class="row g1">Default ${ic('chev-down', 'xs mu')}</span><span>Fast</span>${puSwitch(false)}<span class="grow"></span>${ic('mic', 'sm mu')}<span style="width:30px;height:30px;border-radius:50%;background:#3a3f4b;display:inline-grid;place-items:center;color:var(--mu)">${ic('send', 'sm')}</span></div></div>`;
const niThreadColumn = ({ thread = niThread('checkout'), conversation = niDemoConversation(), header, above = '', composer = niComposer(), over = '' } = {}) => `<div class="col grow" style="min-width:0;position:relative">${header || niHeader(thread)}<div class="grow" style="overflow:hidden;padding:14px 22px 0;display:flex;justify-content:center"><div style="width:100%;max-width:560px">${conversation}</div></div>${above}<div style="padding:8px 18px 14px">${composer}</div>${over}</div>`;

// The thread panel (thread_inspector.rs): where it runs, its checkout, then the meters.
const niMeter = (label, percent, value, { color = 'var(--mu)', labelW = 56, valueW = 100, size = 13, rowH = 28, barW } = {}) => `<div class="row g3" style="height:${rowH}px;padding:0 14px;font-size:${size}px"><span style="width:${labelW}px;flex:none;color:var(--mu)">${label}</span><span class="grow" style="height:4px;border-radius:2px;background:#3a3f4b;position:relative;${barW ? `flex:none;width:${barW}px` : ''}"><i style="position:absolute;left:0;top:0;bottom:0;width:${percent}%;border-radius:2px;background:${color}"></i></span><span style="min-width:${valueW}px;text-align:right;font-variant-numeric:tabular-nums" class="trunc">${value}</span></div>`;
const niPanelRow = (icon, label, end = '', { size = 13, h = 32 } = {}) => `<div class="row g2" style="height:${h}px;padding:0 14px;font-size:${size}px">${ic(icon, 'sm mu')}<span class="grow trunc">${label}</span>${end}</div>`;
const niPanel = ({ w = 280, h = 700 } = {}) => `<div class="col none" style="width:${w}px;background:var(--panel);border-left:1px solid var(--b);height:100%">${niPanelRow('laptop', 'This Mac', ic('folder', 'sm mu'))}${niPanelRow('external', 'Open in Zed', `<span class="xs" style="color:var(--ph)">⌘⇧O</span>${ic('chev-down', 'xs mu')}`)}<div style="height:1px;background:var(--b);margin:6px 0"></div>${niPanelRow('branch', 'main', ic('chev-down', 'xs mu'))}${niPanelRow('git-merge', 'Commit', ic('chev-down', 'xs mu'))}${niPanelRow('diff', 'Changes vs main', '<span class="sm"><span class="okc">+14</span> <span class="delc">−2</span></span>')}<div class="grow"></div><div style="border-top:1px solid var(--b);padding:6px 0">${niMeter('Context', 46, '91k / 200k', { color: 'var(--ac)' })}</div><div style="border-top:1px solid var(--b);padding:6px 0 8px">${niMeter('CPU', 22, '22%')}${niMeter('Memory', 94, '7.53 GB / 8.00 GB')}${niMeter('Disk', 83, '189 GB / 228 GB')}</div></div>`;

// The whole window: the sidebar, the thread, the panel.
const niWin = ({ sidebar = niSidebar(niCards()), thread = niThreadColumn(), panel = niPanel(), extra = '', w = 1160, h = 740 } = {}) => puWin(sidebar + thread + panel, { w, h, extra });

// A menu (ui::ContextMenu): rows of [icon, label, key, { danger, hl, dis, sub }], '-' for a rule.
const niMenu = (rows, style = '') => `<div class="menu" style="${style}">${rows.map((row) => {
  if (row === '-') return '<div class="hr"></div>';
  if (typeof row === 'string') return `<div class="lbl">${row}</div>`;
  const [icon, label, key = '', flags = {}] = row;
  return `<div class="it ${flags.danger ? 'danger' : ''} ${flags.hl ? 'hl' : ''} ${flags.dis ? 'dis' : ''}">${icon ? ic(icon, 'sm') : '<span style="width:14px"></span>'}<span>${label}</span>${key || flags.sub ? `<span class="kb">${key}${flags.sub ? ic('chev-right', 'xs') : ''}</span>` : ''}</div>`;
}).join('')}</div>`;

// Zed's status toast (notifications/status_toast.rs): one row at the window's bottom centre.
const niToast = (html, style = '') => `<div class="row g2" style="position:absolute;left:50%;transform:translateX(-50%);bottom:22px;padding:6px 6px 6px 10px;background:var(--panel);border:1px solid var(--b);border-radius:8px;box-shadow:0 12px 32px rgba(0,0,0,.45);font-size:13px;white-space:nowrap;${style}">${html}</div>`;

// The diff panel's pieces (diff_panel/{header,rows}.rs), as the screenshot has them.
const niDiffFiles = [
  { dir: 'src/app/api/orders/', name: 'route.ts', add: 6, del: 0, added: true },
  { dir: 'src/app/checkout/', name: 'page.tsx', add: 2, del: 1 },
  { dir: 'src/lib/', name: 'orders.ts', add: 6, del: 1 },
];
const niViewedBox = (on) => `<span style="width:14px;height:14px;border-radius:3px;flex:none;display:inline-grid;place-items:center;${on ? 'background:var(--ac);color:#1b1f26' : 'border:1px solid var(--b)'}">${on ? ic('check', 'xs') : ''}</span>`;
const niDiffFileHead = (file, { viewed = false, collapsed = false, current = false } = {}) => `<div class="row g2" style="height:32px;padding:0 10px;border-top:1px solid var(--b);font-size:13px;${current ? 'background:rgba(116,173,232,.10);box-shadow:inset 2px 0 0 var(--ac);' : ''}${viewed ? 'color:var(--mu)' : ''}">${ic(collapsed ? 'chev-right' : 'chev-down', 'xs mu')}<span class="trunc grow"><span style="color:var(--mu)">${file.dir}</span>${file.name}</span>${file.added ? '<span class="sm okc">Added</span>' : ''}<span class="sm"><span class="okc">+${file.add}</span> <span class="delc">−${file.del}</span></span>${ic('file', 'xs mu')}${niViewedBox(viewed)}<span class="sm mu">Viewed</span></div>`;
const NI_DIFF_LINES = {
  'route.ts': [['+', 1, "import { orders } from '@/lib/db'"], ['+', 2, ''], ['+', 3, 'export async function POST(request: Request) {'], ['+', 4, '  const cart = await request.json()'], ['+', 5, '  return Response.json(await orders.create(cart))'], ['+', 6, '}']],
  'page.tsx': [[' ', 1, 'export default function Checkout() {'], ['-', 2, '  return <div>TODO</div>'], ['+', 2, '  const cart = useCart()'], ['+', 3, '  return <CheckoutLayout cart={cart} onPay={() => createOrder(cart)} />'], [' ', 4, '}']],
  'orders.ts': [[' ', 1, 'export async function createOrder(cart: Cart) {'], ['-', 2, '  throw new Error("not implemented")'], ['+', 2, "  const response = await fetch('/api/orders', {"], ['+', 3, "    method: 'POST',"], ['+', 4, '    body: JSON.stringify(cart),'], ['+', 5, '  })'], ['+', 6, '  return response.json()'], [' ', 7, '}']],
};
const niDiffLines = (name) => `<div style="font:12px/18px 'IBM Plex Mono',Menlo,monospace;padding:2px 0 6px">${NI_DIFF_LINES[name].map(([kind, number, text]) => `<div class="row" style="${kind === '+' ? 'background:rgba(161,193,129,.16)' : kind === '-' ? 'background:rgba(208,114,119,.16)' : ''}"><span style="width:44px;text-align:right;color:var(--ph);padding-right:8px;flex:none">${number}</span><span style="width:14px;color:var(--ph);flex:none">${kind === ' ' ? '' : kind}</span><span style="white-space:pre;overflow:hidden">${text.replace(/</g, '&lt;')}</span></div>`).join('')}</div>`;
const niDiffHead = ({ count = '0/3 viewed', end = '' } = {}) => `<div class="row g2" style="height:38px;flex:none;border-bottom:1px solid var(--b);background:var(--title);padding:0 10px;font-size:13px"><span class="row g1" style="padding:3px 8px;border-radius:6px;background:rgba(255,255,255,.05)">All turns ${ic('chev-down', 'xs mu')}</span><span class="grow"></span>${end}<span class="sm mu">${count}</span>${ic('minimize', 'sm mu')}${ic('undo', 'sm mu')}${ic('rotate', 'sm mu')}${ic('maximize', 'sm mu')}${ic('x', 'sm mu')}</div>`;
const niDiffPanel = ({ head = niDiffHead(), body, w = 520 } = {}) => `<div class="col none" style="width:${w}px;background:var(--ed);border-left:1px solid var(--b);height:100%;position:relative">${head}<div class="row" style="height:28px;padding:0 10px;font-size:12px"><span>3 files</span>&nbsp;<span class="okc">+14</span>&nbsp;<span class="delc">−2</span><span class="grow"></span><span class="mu">4 turns</span></div>${body}</div>`;
const niDiffBody = (states = [{}, {}, {}]) => niDiffFiles.map((file, index) => niDiffFileHead(file, states[index]) + (states[index].collapsed ? '' : niDiffLines(file.name))).join('');
