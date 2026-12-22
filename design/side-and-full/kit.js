// Side and Full round kit, on the Panels round's (../panels/mock-panels.js): the same window and
// demo world, at a laptop's 1440 px, which is where today's four columns stop fitting.
Object.assign(ICONS, {
  square: '<rect width="12" height="12" x="6" y="6" rx="1.5" fill="currentColor"/>',
  wrap: '<path d="M3 6h18"/><path d="M3 12h15a3 3 0 1 1 0 6h-4"/><path d="m16 16-2 2 2 2"/><path d="M3 18h7"/>',
  shrink: '<path d="m15 15 6 6"/><path d="M15 21v-6h6"/><path d="M9 3v6H3"/><path d="M9 9 3 3"/>',
  retry: '<path d="M21 12a9 9 0 1 1-9-9c2.52 0 4.93 1 6.74 2.74L21 8"/><path d="M21 3v5h-5"/>',
});

const SF_W = 1440, SF_H = 820;
const sfDetails = { kind: 'details', title: 'Details' };
const sfChanges = { kind: 'changes', title: 'Changes' };
const sfPort = { kind: 'sub', title: 'Port the icon picker', state: 'working', time: '6m', note: 'cargo test -p icons', steps: [['Read', 'icon_picker.rs'], ['Edited', 'src/components/IconPicker.tsx', '+118']], words: 'The grid and the search field are in place. The keyboard moves are next; I’m checking them against Zed’s.', task: 'Port the icon picker from Zed: the grid, the search field and keyboard moves. Keep the icons we have.' };
const sfTests = { kind: 'sub', title: 'Write checkout tests', state: 'done', time: '2m 30s', note: 'Added 9 tests; all pass.', steps: [['Read', 'src/app/checkout/page.tsx'], ['Edited', 'tests/checkout.test.tsx', '+214']], words: 'The cart and the pay button are covered. The failed payment is next.', task: 'Write tests for the checkout page: the cart, the pay button and a failed payment.' };
const sfReview = { kind: 'sub', title: 'Review the pay route', state: 'pending', time: '4m', note: 'Wants to run npm audit', steps: [['Read', 'src/lib/pay.ts'], ['Read', 'src/app/api/orders/route.ts']], words: 'The route checks the total again on the server. I’d like to check its packages too.', task: 'Review the pay route: what it trusts, and what it does when the bank is down.' };
const sfLogin = { kind: 'sub', title: 'Fix the flaky login test', state: 'failed', time: '12s', note: 'API Error: Connection error.', steps: [['Read', 'tests/login.test.ts']], words: 'The test waits for a fixed 200 ms. Let me', task: 'Find out why the login test fails one time in ten, and fix it.' };
const sfPay = { kind: 'file', title: 'pay.ts', path: 'src/lib/pay.ts', added: 24 };
const sfSubs = [sfReview, sfLogin, sfPort, sfTests];
const SF_STATE = { working: ['Working', 'ac'], done: ['Done', 'ok'], pending: ['Needs approval', 'warn'], failed: ['Failed', 'del'], queued: ['Queued', 'ph'] };

const sfDot = (state) => `<span class="sf-dot" style="background:var(--${SF_STATE[state][1]})"></span>`;
const sfState = (item) => `<span style="color:var(--${SF_STATE[item.state][1]});font-weight:500">${SF_STATE[item.state][0]}</span><span class="ph"> ${item.time}</span>`;
function sfIcon(item) {
  if (item.kind === 'details') return ic('list', 'sm');
  if (item.kind === 'changes') return ic('file-diff', 'sm');
  if (item.kind === 'file') return pnFileIcon(item.title);
  return `<span class="sf-av">${glyph('claude', 'sm')}${item.state ? sfDot(item.state) : ''}</span>`;
}
const sfSeg = (full) => pnSeg(['Side', 'Full'], full ? 1 : 0);
// Details never closes, so it's a tab with only its icon, as a browser's pinned tab.
const sfTab = (item, on) => item.kind === 'details' ? `<div class="pn-tab pn-ws-tab ${on ? 'on' : ''}" style="flex:none;min-width:0;width:36px;padding:0;justify-content:center">${sfIcon(item)}</div>` : `<div class="pn-tab pn-ws-tab ${on ? 'on' : ''} ${item.preview ? 'preview' : ''}" style="flex:0 1 auto;min-width:${item.title.length < 10 ? 0 : 70}px;padding:0 10px">${sfIcon(item)}<span class="t">${item.title}</span>${on && item.kind !== 'details' ? `<span class="x">${ic('x', 'xs')}</span>` : ''}</div>`;
const sfTabs = (items, active, end, back = false) => `<div class="pn-tabbar" style="height:36px;background:var(--panel);border-bottom:1px solid var(--b)">${back ? `<div class="row" style="padding:0 10px 0 6px;border-right:1px solid var(--b);font-size:12px">${sfBack}</div>` : ''}${items.map((item, i) => sfTab(item, i === active)).join('')}<div class="row" style="padding:0 4px">${ibtn('plus')}</div><div class="pn-endbtns">${end}</div></div>`;
const sfCrumbs = (path) => { const parts = path.split('/'); return `<span class="trunc">${parts.map((p, i) => `<span class="${i === parts.length - 1 ? '' : 'ph'}">${p}</span>`).join('<span class="ph"> / </span>')}</span>`; };
const sfModel = '<span class="mu">Opus 5.5 · High</span>';
const sfBack = `<span class="row g1 mu" style="flex:none">${ic('chev-left', 'sm')}Checkout page with pay button</span>`;
/// What the thing itself says: a subthread's state and Stop, a file's path and tools.
function sfInfo(item, { inline = false } = {}) {
  if (item.kind === 'sub') return `${sfState(item)}${inline ? '' : `<span class="ph">·</span>${sfModel}`}<span class="grow"></span>${item.state === 'working' ? `<span class="btn sm">${ic('square', 'xs')} Stop</span>` : ''}${ibtn('more')}`;
  if (item.kind === 'file') return `${sfCrumbs(item.path)}${item.added ? `<span class="okc">+${item.added}</span>` : ''}<span class="grow"></span>${item.added ? ibtn('wrap') + ibtn('search') : ''}${pnZed()}${ibtn('more')}`;
  if (item.kind === 'changes') return `<span class="b5">Changes vs main</span>${ic('chev-down', 'xs mu')}<span class="okc">+266</span><span class="delc">−5</span><span class="grow"></span>${ibtn('more')}`;
  return inline ? '<span class="grow"></span>' : '';
}
const sfLine = (html, h = 32) => `<div class="row" style="height:${h}px;flex:none;border-bottom:1px solid var(--b);padding:0 8px 0 10px;gap:7px;font-size:12px;white-space:nowrap;background:var(--ed)">${html}</div>`;

// The code itself, colored as the theme colors it, with this thread's lines marked.
const SF_CODE = [
  "<k>import type</k> { <t>Cart</t> } <k>from</k> <s>'./cart'</s>", '', "<k>export type</k> <t>PayResult</t> = {", '  <p>id</p>: <t>string</t>', "  <p>status</p>: <s>'paid'</s> | <s>'failed'</s>", '}', '',
  '<k>export async function</k> <f>pay</f>(<p>cart</p>: <t>Cart</t>): <t>Promise</t>&lt;<t>PayResult</t>&gt; {', "  <k>const</k> response = <k>await</k> <f>fetch</f>(<s>'/api/orders'</s>, {", "    <p>method</p>: <s>'POST'</s>,", "    <p>headers</p>: { <s>'content-type'</s>: <s>'application/json'</s> },", '    <p>body</p>: <t>JSON</t>.<f>stringify</f>({ <p>items</p>: cart.items, <p>total</p>: cart.total }),', '  })', '',
  '  <k>if</k> (!response.ok) {', '    <k>throw new</k> <t>Error</t>(<s>`Payment failed: ${response.status}`</s>)', '  }', '', '  <k>const</k> order = <k>await</k> response.<f>json</f>()', "  <k>return</k> { <p>id</p>: order.id, <p>status</p>: <s>'paid'</s> }", '}', '', '<c>// Called by the webhook once the bank confirms.</c>', '<k>export function</k> <f>receiptFor</f>(<p>result</p>: <t>PayResult</t>) {', '  <k>return</k> <s>`/receipts/${result.id}`</s>', '}',
];
const SF_COLORS = { k: 'tm', t: 'ty', s: 'tg', p: 'tr', f: 'tb', c: 'ph' };
const sfColor = (line) => line.replace(/<(k|t|s|p|f|c)>/g, (_, k) => `<span style="color:var(--${SF_COLORS[k]})">`).replace(/<\/(k|t|s|p|f|c)>/g, '</span>');
function sfCode({ from = 1, to = SF_CODE.length, marks = true, color = true, wrap = true, sel = null, diff = false } = {}) {
  const rows = [];
  for (let n = from; n <= to; n++) {
    const text = color ? sfColor(SF_CODE[n - 1]) : SF_CODE[n - 1].replace(/<\/?[a-z]>/g, '');
    if (diff && n === 15) rows.push(`<div class="sf-ln" style="background:rgba(208,114,119,.14)"><i></i><b></b><span style="color:#e5b1b4">  if (response.status !== 200) return null</span></div>`);
    const added = marks && ((n >= 8 && n <= 13) || n === 20);
    const changed = marks && n >= 15 && n <= 17;
    rows.push(`<div class="sf-ln ${wrap ? 'wrap' : ''}" style="${sel && n >= sel[0] && n <= sel[1] ? 'background:rgba(116,173,232,.2)' : diff && (added || changed) ? 'background:rgba(161,193,129,.11)' : ''}"><i style="background:${added ? 'var(--ok)' : changed ? 'var(--warn)' : 'none'}"></i><b>${n}</b><span>${text || ' '}</span></div>`);
  }
  return `<div class="sf-code">${rows.join('')}</div>`;
}

// A subthread's conversation. `top` goes above it (its task and result topic).
const sfTaskCard = (item) => `<div class="card" style="padding:9px 11px;font-size:13px;line-height:19px"><div class="xs mu" style="margin-bottom:3px">Task from “Checkout page with pay button”</div>${item.task}</div>`;
const sfStep = (icon, verb, what, end = '') => `<div class="row g2" style="font-size:13px;color:var(--mu)">${ic(icon, 'sm')}<span>${verb}</span><span class="mono-font sm trunc" style="color:var(--t)">${what}</span><span class="grow"></span>${end}</div>`;
function sfConversation({ item = sfPort, top = sfTaskCard(item), composer = true, w = 736 } = {}) {
  const tail = item.state === 'done' ? '<div class="pn-md"><p>Added nine tests for the cart, the pay button and the failed payment. All pass.</p></div>'
    : item.state === 'pending' ? `<div class="card" style="border-color:rgba(222,193,132,.5);padding:0;font-size:13px"><div class="row g2" style="height:32px;padding:0 10px;border-bottom:1px solid var(--bv)">${ic('alert', 'sm warnc')}Run <code class="mono-font">npm audit --omit=dev</code>?</div><div class="row g2" style="height:36px;padding:0 10px"><span class="btn sm primary">Allow Once</span><span class="btn sm">Deny</span></div></div>`
      : `${sfStep('terminal', 'Running', 'cargo test -p icons', '<span class="spin"></span>')}<div class="pn-meta">Working for 6m 12s</div>`;
  return `<div class="pn-fill" style="background:var(--ed)"><div class="pn-conv-col" style="width:min(${w}px,100%)"><div class="pn-messages">${top}${item.steps.map(([verb, what, added]) => sfStep(verb === 'Read' ? 'file' : 'pencil', verb, what, added ? `<span class="okc sm">${added}</span>` : '')).join('')}<div class="pn-md"><p>${item.words}</p></div>${tail}</div>${composer ? pnComposer('Message the subthread…', true) : ''}</div></div>`;
}
function sfBody(item, opts = {}) {
  if (item.kind === 'file') return `<div class="pn-fill" style="background:var(--ed)">${sfCode(opts)}</div>`;
  if (item.kind === 'changes') return pnChanges();
  if (item.kind === 'details') return `<div class="pn-fill" style="background:var(--panel)">${sfDetailsBody()}</div>`;
  return sfConversation({ item, ...opts });
}

// The details: the thread's rows, then its subthreads, drawn by the list topic's pick.
const sfDetailsBody = (opts = {}) => `<div class="col grow" style="min-height:0"><div class="none" style="padding:4px 0">${pnRowItem('laptop', 'This Mac', ic('folder', 'sm'))}${pnRowItem('branch', 'main', pnChev())}${pnRowItem('commit', 'Commit', pnChev())}${pnRowItem('file-diff', 'Changes', '<span class="okc sm">+266</span>&nbsp;<span class="delc sm">−5</span>')}${pnRowItem('folder', 'Files', pnChev(false))}</div><div class="grow" style="min-height:0;overflow:hidden;border-top:1px solid ${PN_HAIR}">${sfList(opts)}</div>${pnMeter('5-hour', .52, '48% left', 'var(--ok)')}${pnMeter('Weekly', .29, '71% left', 'var(--ok)')}<div style="height:6px"></div></div>`;
const sfAnswers = `<div class="row g2" style="padding:2px 0 6px 36px"><span class="btn sm primary">Allow Once</span><span class="btn sm">Deny</span></div>`;
const sfRow = (item, { open = false, answers = false } = {}) => `<div class="sf-row ${open ? 'on' : ''}">${sfIcon(item)}<div class="col grow" style="min-width:0"><div class="row g2"><span class="grow trunc b5" style="font-size:13px">${item.title}</span><span class="xs" style="flex:none;color:var(--${item.state === 'done' || item.state === 'working' ? 'ph' : SF_STATE[item.state][1]})">${item.state === 'pending' ? 'Needs you' : item.state === 'failed' ? 'Failed' : item.time}</span></div><span class="xs ph trunc">${item.note}</span></div></div>${answers && item.state === 'pending' ? sfAnswers : ''}`;
const sfList = ({ open = null, answers = true } = {}) => `${pnHeading('Subthreads · 1 needs you · 1 running')}${sfSubs.map((item) => sfRow(item, { open: open === item, answers })).join('')}`;

const sfWin = (parts, over = '') => pnWindow(parts, { w: SF_W, h: SF_H, over });
const sfSide = () => pnSidebar({ w: 260 });
const sfThread = (opts = {}) => pnThread({ panelOn: false, ...opts });
const sfColumn = (inner, w = 460) => `<div class="col none" style="width:${w}px;height:100%;border-left:1px solid var(--b);background:var(--ed);position:relative">${inner}</div>`;
const sfFull = (inner) => `<div class="col grow" style="height:100%;background:var(--ed);position:relative;min-width:0">${inner}</div>`;
const sfCrop = (inner, w, h) => frame(`<div class="col" style="width:100%;height:100%;background:var(--ed);position:relative;overflow:hidden">${inner}</div>`, { w, h });
