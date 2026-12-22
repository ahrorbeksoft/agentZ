// The Small and Wide round's window: one layout for every mock and for try.html, so what's
// drawn is what the numbers say. Built on ../panels/mock-panels.js and ../side-and-full/kit.js.
Object.assign(ICONS, {
  expand2: '<path d="M15 3h6v6"/><path d="M9 21H3v-6"/><path d="m21 3-7 7"/><path d="m3 21 7-7"/>',
  minus: '<path d="M5 12h14"/>',
  columns: '<rect width="18" height="18" x="3" y="3" rx="2"/><path d="M9 3v18"/><path d="M15 3v18"/>',
  play: '<path d="m7 4 13 8-13 8Z"/>',
  link: '<path d="M7 17 17 7"/><path d="M8 7h9v9"/>',
});

const swSub = { id: 'sub', kind: 'sub', title: 'Port the icon picker', state: 'working', time: '6m' };
const swSub2 = { id: 'sub2', kind: 'sub', title: 'Review the pay route', state: 'pending', time: '4m' };
const swPay = { id: 'file', kind: 'file', title: 'pay.ts', folder: 'src/lib' };
const swTerm = { id: 'term', kind: 'term', title: 'npm run dev', state: 'working', time: '12m' };
const swChanges = { id: 'changes', kind: 'changes', title: 'Changes' };
const SW_COLOR = { working: 'ac', done: 'ok', pending: 'warn', failed: 'del', queued: 'ph' };
const swBtn = (name) => ibtn(name, 'sm');
const swIcon = (item) => {
  if (item.kind === 'file') return pnFileIcon(item.title);
  if (item.kind === 'changes') return ic('file-diff', 'sm');
  if (item.kind === 'chat') return ic('chat', 'sm');
  const mark = item.state ? `<b class="${item.state === 'working' ? 'sw-live' : ''}" style="background:var(--${SW_COLOR[item.state]})"></b>` : '';
  return `<span class="sw-av">${item.kind === 'term' ? ic('terminal', 'sm') : glyph('claude', 'sm')}${mark}</span>`;
};
const swChip = (name, line = '', cls = '') => `<span class="sw-file ${cls}">${pnFileIcon(name)}${name}${line ? `<i>:${line}</i>` : ''}</span>`;

// The thread: the same conversation in every width.
function swTalk({ chip = swChip } = {}) {
  const step = (icon, words, end = '') => `<div>${ic(icon, 'sm')}<span class="trunc">${words}</span><span class="grow"></span>${end}</div>`;
  const row = (item, note) => `<div style="height:28px">${swIcon(item)}<span class="trunc" style="color:var(--t)">${item.title}</span><span class="trunc ph" style="flex:1 1 0">${note}</span><span class="xs" style="flex:none;color:var(--${item.state === 'pending' ? 'warn' : 'ph'})">${item.state === 'pending' ? 'Needs you' : item.time}</span></div>`;
  return `${pnBubble('What’s in the shop so far? I haven’t opened it since spring.')}
    <div class="sw-steps">${step('file', 'Read <span class="mono-font sm">README.md</span>')}${step('folder', 'Listed <span class="mono-font sm">src</span>', '<span class="xs ph">14 files</span>')}</div>
    <div class="pn-md"><p>A product list, a product page and a cart that survives a reload. There’s no way to pay yet: the cart’s button goes nowhere.</p><p>The tests cover the cart. Nothing covers the product page, and two packages are a major version behind.</p></div>
    ${pnBubble('Leave the packages for now.')}
    <div class="pn-md"><p>All right. I’ll start with paying, since the rest depends on it.</p></div>
    ${pnBubble('Add the checkout page with a pay button. The cart is there already.')}
    <div class="pn-md"><p>I’ll read how the cart keeps its items, then build the page.</p></div>
    <div class="sw-steps">${step('file', 'Read <span class="mono-font sm">src/cart/store.ts</span>')}${step('search', 'Searched for <span class="mono-font sm">useCart</span>', '<span class="xs ph">6 results</span>')}${step('pencil', 'Edited <span class="mono-font sm">src/app/checkout/page.tsx</span>', '<span class="okc sm">+118</span>')}${step('terminal', 'Ran <span class="mono-font sm">npm test</span>', '<span class="xs ph">14s</span>')}</div>
    <div class="pn-md"><h2>Checkout page</h2><p>The page builds and its tests pass. The request is in ${chip('pay.ts', '8')}, and the page in ${chip('page.tsx')} calls it once.</p><ul><li>a <b>cart summary</b> with the total</li><li>the <b>POST /api/orders</b> route</li><li>the pay button, off while a payment runs</li></ul></div>
    ${pnBubble('Good. Port the icon picker too, and have someone review the pay route.')}
    <div class="sw-steps">${row(swSub, 'Running cargo test -p icons')}${row(swSub2, 'Wants to run npm audit')}</div>
    <div class="pn-md"><p>Both are at work. Next I’ll add the end-to-end test for a failed payment.</p></div>`;
}
const swComposer = (text = 'Message the agent…') => `<div class="sw-foot">${pnComposer(text)}</div>`;
const swThread = ({ head = true, end = '', shelf = '', over = '', chip } = {}) => `${head ? `<div class="sw-head">${mono('ST', 'g')}<span class="mu">storefront</span><span class="ph">/</span><span class="trunc b5">Checkout page with pay button</span><span class="grow"></span>${end}</div>` : ''}<div class="sw-conv"><div>${swTalk({ chip })}</div></div>${shelf}${swComposer()}${over}`;
const swSubTalk = () => `<div class="sw-conv"><div>
    <div class="card" style="padding:9px 12px;font-size:13px;line-height:20px;color:var(--mu)">Port the icon picker from Zed: the grid, the search field and keyboard moves. Keep the icons we have.</div>
    <div class="sw-steps"><div>${ic('file', 'sm')}Read <span class="mono-font sm">icon_picker.rs</span></div><div>${ic('pencil', 'sm')}<span class="trunc">Edited <span class="mono-font sm">src/components/IconPicker.tsx</span></span><span class="grow"></span><span class="okc sm">+118</span></div></div>
    <div class="pn-md"><p>Zed draws the grid as a uniform list with eight icons a row. Ours has a few hundred, so I’ll do the same and keep one row ahead.</p></div>
    <div class="sw-steps"><div>${ic('search', 'sm')}Searched for <span class="mono-font sm">IconName</span><span class="grow"></span><span class="xs ph">31 results</span></div><div>${ic('pencil', 'sm')}Edited <span class="mono-font sm">icon_grid.rs</span><span class="grow"></span><span class="okc sm">+64</span></div><div>${ic('terminal', 'sm')}Ran <span class="mono-font sm">cargo check</span><span class="grow"></span><span class="xs ph">21s</span></div></div>
    <div class="pn-md"><p>The grid and the search field are in place. The keyboard moves are next; I’m checking them against Zed’s.</p></div>
    <div class="sw-steps"><div>${ic('terminal', 'sm')}Running <span class="mono-font sm">cargo test -p icons</span><span class="grow"></span><span class="spin"></span></div></div></div></div>${swComposer('Message the subthread…')}`;

// The code, colored three ways. Lines 8 to 13 are new and 15 to 17 changed.
const SW_CODE = SF_CODE;
const SW_TONES = {
  plain: {},
  quiet: { c: '#7d8290', s: '#a9b8a0', k: '#a9afbc' },
  theme: { k: 'var(--tm)', t: 'var(--ty)', s: 'var(--tg)', p: 'var(--tr)', f: 'var(--tb)', c: '#7d8290' },
};
const swTone = (tone) => (line) => line.replace(/<(k|t|s|p|f|c)>/g, (_, k) => `<span style="${SW_TONES[tone][k] ? `color:${SW_TONES[tone][k]}` : ''}">`).replace(/<\/(k|t|s|p|f|c)>/g, '</span>');
function swLines(color, { from = 1, to = SW_CODE.length, sel = null, cls = null, marks = true } = {}) {
  let html = '';
  for (let n = from; n <= to; n++) {
    const kind = cls || (marks ? (n >= 8 && n <= 13 ? 'new' : n >= 15 && n <= 17 ? 'chg' : '') : '');
    html += `<div class="sw-ln ${kind} ${sel === n ? 'sel' : ''}"><b>${n}</b><span>${color(SW_CODE[n - 1]) || ' '}</span></div>`;
  }
  return html;
}
const SW_DEV = `<span class="ph">~/storefront</span> <span class="purc">main</span> <span class="okc">❯</span> npm run dev

  <span class="okc">VITE v7.1.2</span>  ready in 412 ms

  <span class="okc">➜</span>  Local:   <span style="color:var(--tb)">http://localhost:5173/</span>
  <span class="okc">➜</span>  Network: use --host to expose

<span class="ph">10:42:07</span> <span style="color:var(--tb)">[vite]</span> <span class="okc">hmr update</span> /src/app/checkout/page.tsx
<span class="ph">10:42:19</span> <span style="color:var(--tb)">[vite]</span> <span class="okc">hmr update</span> /src/lib/pay.ts
<span class="ph">10:43:02</span> POST /api/orders <span class="okc">200</span> in 38ms
<span class="sw-cursor"></span>`;

// What stands in for the component picks where there's no board (try.html).
let swDefaults = {};
const swUi = (ui) => ({ ...swDefaults, ...(ui || {}) });

const swBody = (item, ui, opts) => item.kind === 'file' ? ui.file(ui, opts) : item.kind === 'term' ? ui.term(ui, opts) : item.kind === 'changes' ? pnChanges() : `<div class="sw-fill">${swSubTalk()}</div>`;
const swPanel = (ui, items, active, opts = {}) => `${ui.bar(items, active, opts)}<div class="sw-fill">${swBody(items[active], ui, opts)}</div>`;

const swSidebar = () => pnSidebar({ w: 270 });
const swRail = () => `<div class="sw-rail" style="border-right:1px solid var(--b)">${ibtn('plus')}${PN_THREADS.map((t, i) => `<span class="it ${i === 0 ? 'on' : ''}">${t.mono ? mono(t.mono, t.color) : ic('chat', 'mu')}${STATE[t.state] && t.state !== 'idle' ? `<b style="background:var(--${{ working: 'ac', pending: 'warn', awaiting: 'pur', done: 'ok' }[t.state]})"></b>` : ''}</span>`).join('')}<span class="grow"></span>${ibtn('settings')}</div>`;
function swDetails() {
  const row = (icon, label, end = '') => `<div class="sw-drow">${ic(icon, 'sm mu')}<span class="grow trunc">${label}</span>${end}</div>`;
  const agent = (item) => `<div class="sw-drow" style="padding-right:12px">${swIcon(item)}<span class="grow trunc">${item.title}</span><span class="xs" style="color:var(--${item.state === 'pending' ? 'warn' : 'ph'})">${item.state === 'pending' ? 'Needs you' : item.time}</span></div>`;
  return `<div class="col" style="height:100%;background:var(--panel);--sw-under:var(--panel);padding:4px 0"><div>${row('laptop', 'This Mac')}${row('branch', 'main')}${row('commit', 'Commit')}${row('file-diff', 'Changes', '<span class="okc sm">+266</span>&nbsp;<span class="delc sm">−5</span>')}${row('folder', 'Files')}</div><div class="sw-hd" style="border-top:1px solid ${PN_HAIR};margin-top:4px">Subthreads · 1 needs you</div>${agent(swSub2)}${agent(swSub)}<span class="grow"></span>${pnMeter('5-hour', .52, '48% left', 'var(--ok)')}${pnMeter('Weekly', .29, '71% left', 'var(--ok)')}</div>`;
}

// Where everything goes. `idea` is the letter of topics 5 and 6; `items` are what's open, the
// last one opened last. Gives panes in pixels, below a 34 px title bar.
const SW_SMALL = 1700;
function swLayout(idea, w, h, items) {
  const panes = [];
  const add = (id, x, width, more = {}) => panes.push({ id, x: Math.round(x), w: Math.round(width), ...more });
  const small = w < SW_SMALL, open = items.length > 0;
  const details = !small && w >= 2200 && idea !== 'C' ? 280 : 0;
  if (idea === 'A') { // Everything makes room
    const side = small && open ? 56 : 270;
    let room = w - side - details;
    add('sidebar', 0, side, { rail: side === 56 });
    if (!open) add('thread', side, room);
    else {
      const thread = Math.max(560, Math.min(760, room / 2));
      room -= thread;
      const count = Math.max(1, Math.min(items.length, Math.floor(room / 540)));
      add('thread', side, thread);
      for (let i = 0; i < count; i++) {
        const own = i === count - 1 ? items.slice(i) : [items[i]];
        add(own[0].id, side + thread + (room / count) * i, room / count, { items: own, active: own.length - 1, line: true });
      }
    }
    if (details) add('details', w - details, details, { line: true });
  } else if (idea === 'B') { // A strip that slides
    const side = 270, gap = 8, view = w - side - details, column = Math.min(640, view - 60);
    const total = (items.length + 1) * (column + gap) + gap;
    const slide = Math.max(0, total - view);
    const left = open ? side - slide : side;
    if (!open) add('thread', side + gap, view - gap * 2, { card: true, top: gap });
    else {
      const wide = total < view ? (view - gap) / (items.length + 1) - gap : column;
      add('thread', left + gap, wide, { card: true, top: gap });
      items.forEach((item, i) => add(item.id, left + gap + (i + 1) * (wide + gap), wide, { items: [item], active: 0, card: true, top: gap }));
    }
    add('sidebar', 0, side, { z: 2 });
    if (details) add('details', w - details, details, { line: true, z: 2 });
  } else if (idea === 'C') { // The chat steps aside
    const side = small && open ? 56 : 270;
    add('sidebar', 0, side, { rail: side === 56 });
    if (!open) add('thread', side, w - side);
    else if (small) {
      add(items[0].id, side, w - side, { items, active: items.length - 1, line: true });
      add('thread', w - 400 - 16, 400, { float: true, top: h - 34 - 500 - 16, height: 500, z: 4, chat: true });
    } else {
      const chat = 440, room = w - side - chat, count = Math.max(1, Math.min(items.length, Math.floor(room / 700)));
      for (let i = 0; i < count; i++) {
        const own = i === count - 1 ? items.slice(i) : [items[i]];
        add(own[0].id, side + (room / count) * i, room / count, { items: own, active: own.length - 1, line: i > 0 });
      }
      add('thread', w - chat, chat, { line: true, chat: true });
    }
  } else if (idea === 'D') { // One place with tabs
    const side = 270, room = w - side - details, chat = { id: 'chat', kind: 'chat', title: 'Checkout page' };
    add('sidebar', 0, side);
    if (!open) add('thread', side, room);
    else if (small) add(items[0].id, side, room, { items: [chat, ...items], active: items.length });
    else {
      add('thread', side, room / 2);
      add(items[0].id, side + room / 2, room / 2, { items, active: items.length - 1, line: true });
    }
    if (details) add('details', w - details, details, { line: true });
  } else { // A sheet over the thread
    const side = 270, room = w - side - details;
    add('sidebar', 0, side);
    if (!open) add('thread', side, room);
    else if (small) {
      add('thread', side, room, { scrim: true });
      add(items[0].id, w - Math.min(room - 130, 960), Math.min(room - 130, 960), { items, active: items.length - 1, sheet: true, z: 4 });
    } else {
      const panel = Math.min(1100, room * .48);
      add('thread', side, room - panel);
      add(items[0].id, side + room - panel, panel, { items, active: items.length - 1, line: true });
    }
    if (details) add('details', w - details, details, { line: true });
  }
  return panes;
}
const swPaneHtml = (pane, ui) => {
  if (pane.id === 'sidebar') return pane.rail ? swRail() : swSidebar();
  if (pane.id === 'details') return swDetails();
  if (pane.id === 'thread') {
    if (pane.chat) return `<div class="sw-line" style="height:40px;font-size:13px">${ic('chat', 'sm mu')}<span class="b5 trunc">Checkout page with pay button</span><span class="grow"></span>${pane.float ? swBtn('minus') : ''}${swBtn('expand2')}</div>${swThread({ head: false })}`;
    return `${swThread({ end: `${swBtn('panel-right')}${swBtn('panel-bottom')}` })}${pane.scrim ? '<div class="sw-scrim"></div>' : ''}`;
  }
  const item = pane.items[pane.active];
  return `${ui.bar(pane.items, pane.active, { w: pane.w })}<div class="sw-fill">${item.kind === 'chat' ? swThread({ head: false }) : swBody(item, ui, { w: pane.w })}</div>`;
};
const swPaneClass = (pane) => `sw-pane ${pane.line ? 'line' : ''} ${pane.card ? 'card' : ''} ${pane.float || pane.sheet ? 'float' : ''}`;
const swPaneStyle = (pane) => `left:${pane.x}px;width:${pane.w}px;${pane.top != null ? `top:${pane.top}px;` : ''}${pane.height ? `height:${pane.height}px;bottom:auto;` : pane.card ? 'bottom:8px;' : ''}${pane.z ? `z-index:${pane.z};` : ''}${pane.sheet ? 'top:0;border-width:0 0 0 1px;border-radius:12px 0 0 0;' : ''}`;
const swTitlebar = (extra = '') => `<div class="titlebar">${lights()}${ic('sidebar', 'sm mu')}<span class="sm" style="color:var(--t)">All projects</span>${ic('chev-down', 'xs mu')}<div class="viewtabs"><span class="on">Threads</span><span>Workspaces</span></div>${extra}</div>`;
const swWindow = (body, { w, h, extra = '' }) => `<div class="m sw-win" style="width:${w}px;height:${h}px">${swTitlebar(extra)}<div class="sw-body">${body}</div></div>`;
function swStage(idea, items, { w = 1440, h = 900, ui, extra = '', over = '' } = {}) {
  const u = swUi(ui);
  return swWindow(swLayout(idea, w, h, items).map((pane) => `<div class="${swPaneClass(pane)}" style="${swPaneStyle(pane)}">${swPaneHtml(pane, u)}</div>`).join('') + over, { w, h, extra });
}
const swCrop = (inner, w, h, style = '') => frame(`<div class="col" style="width:100%;height:100%;background:var(--ed);position:relative;overflow:hidden;${style}">${inner}</div>`, { w, h });
