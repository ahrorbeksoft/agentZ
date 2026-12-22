// The Small and Wide round's window: one layout for every mock and for try.html, so what's
// drawn is what the numbers say. Built on ../panels/mock-panels.js and ../side-and-full/kit.js.
Object.assign(ICONS, {
  expand2: '<path d="M15 3h6v6"/><path d="M9 21H3v-6"/><path d="m21 3-7 7"/><path d="m3 21 7-7"/>',
  minus: '<path d="M5 12h14"/>',
  columns: '<rect width="18" height="18" x="3" y="3" rx="2"/><path d="M9 3v18"/><path d="M15 3v18"/>',
  play: '<path d="m7 4 13 8-13 8Z"/>',
  screen: '<rect width="18" height="14" x="3" y="5" rx="2"/>',
  link: '<path d="M7 17 17 7"/><path d="M8 7h9v9"/>',
});

const swSub = { id: 'sub', kind: 'sub', title: 'Port the icon picker', state: 'working', time: '6m' };
const swSub2 = { id: 'sub2', kind: 'sub', title: 'Review the pay route', state: 'pending', time: '4m' };
const swPay = { id: 'file', kind: 'file', title: 'pay.ts', folder: 'src/lib' };
const swTerm = { id: 'term', kind: 'term', title: 'npm run dev', state: 'working', time: '12m' };
const swChanges = { id: 'changes', kind: 'changes', title: 'Changes' };
const SW_COLOR = { working: 'ac', done: 'ok', pending: 'warn', awaiting: 'pur', failed: 'del', queued: 'ph' };
const swBtn = (name) => ibtn(name, 'sm');
const swIcon = (item) => {
  if (item.kind === 'file') return pnFileIcon(item.title);
  if (item.kind === 'changes') return ic('file-diff', 'sm');
  if (item.kind === 'chat') return ic('chat', 'sm');
  if (item.kind === 'empty') return ic('plus', 'sm');
  if (item.kind === 'files') return ic('folder', 'sm');
  if (item.kind === 'media') return pnFileIcon(item.title);
  const mark = item.state ? `<b class="${item.state === 'working' ? 'sw-live' : ''}" style="background:var(--${SW_COLOR[item.state]})"></b>` : '';
  return `<span class="sw-av">${item.kind === 'term' ? ic('terminal', 'sm') : glyph(item.agent || 'claude', 'sm')}${mark}</span>`;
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

// Bodies other files add: a thread, an empty tab, a picture (stage-workspace.js).
const swKinds = {};
// What stands in for the component picks where there's no board (try.html).
let swDefaults = {};
const swUi = (ui) => ({ ...swDefaults, ...(ui || {}) });

const swBody = (item, ui, opts) => swKinds[item.kind] ? swKinds[item.kind](item, ui, opts) : item.kind === 'file' ? ui.file(ui, opts) : item.kind === 'term' ? ui.term(ui, opts) : item.kind === 'changes' ? pnChanges() : `<div class="sw-fill">${swSubTalk()}</div>`;
const swPanel = (ui, items, active, opts = {}) => `${ui.bar(items, active, opts)}<div class="sw-fill">${swBody(items[active], ui, opts)}</div>`;

const swSidebar = () => pnSidebar({ w: 270 });
const swRail = (thread = 0) => `<div class="sw-rail" style="border-right:1px solid var(--b)">${ibtn('plus')}${PN_THREADS.map((t, i) => `<span class="it ${i === thread ? 'on' : ''}" data-item="t${i}">${t.mono ? mono(t.mono, t.color) : ic('chat', 'mu')}${STATE[t.state] && t.state !== 'idle' ? `<b style="background:var(--${{ working: 'ac', pending: 'warn', awaiting: 'pur', done: 'ok' }[t.state]})"></b>` : ''}</span>`).join('')}<span class="grow"></span>${ibtn('settings')}</div>`;
function swDetails(thread = 0) {
  const row = (icon, label, end = '') => `<div class="sw-drow">${ic(icon, 'sm mu')}<span class="grow trunc">${label}</span>${end}</div>`;
  const agent = (item) => `<div class="sw-drow" style="padding-right:12px">${swIcon(item)}<span class="grow trunc">${item.title}</span><span class="xs" style="color:var(--${item.state === 'pending' ? 'warn' : 'ph'})">${item.state === 'pending' ? 'Needs you' : item.time}</span></div>`;
  return `<div class="col" style="height:100%;background:var(--sw-side,var(--panel));--sw-under:var(--sw-side,var(--panel));padding:4px 0"><div>${row('laptop', 'This Mac')}${row('branch', 'main')}${row('commit', 'Commit')}${row('file-diff', 'Changes', '<span class="okc sm">+266</span>&nbsp;<span class="delc sm">−5</span>')}${row('folder', 'Files')}</div><div class="sw-hd" style="border-top:1px solid ${PN_HAIR};margin-top:4px">${thread ? 'No subthreads' : 'Subthreads · 1 needs you'}</div>${thread ? '' : agent(swSub2) + agent(swSub)}<span class="grow"></span>${pnMeter('5-hour', .52, '48% left', 'var(--ok)')}${pnMeter('Weekly', .29, '71% left', 'var(--ok)')}</div>`;
}

// Where everything goes: the thread with its agent panel as one unit, then what's open. In Side
// it stands after the unit; in Full it takes the unit's place, with its own list where the agent
// panel was. Gives panes in pixels, below a 34 px title bar.
//   mode   side | full
//   small  how Side fits a laptop: A the sidebar folds, B the unit slides, C the agent
//          panel goes to its card view
//   wide   how Side uses a wide window: A one panel, B a column each, C one over the other
const SW_SMALL = 1640;
function swLayout({ mode = 'side', small = 'A', wide = 'B' } = {}, w, h, items) {
  const panes = [], tight = w < SW_SMALL, open = items.length > 0, last = items.length - 1;
  const add = (id, x, width, more = {}) => panes.push({ id, x: Math.round(x), w: Math.round(width), ...more });
  const bar = 270, agent = tight ? 250 : 280;
  if (!open || mode === 'full') {
    add('sidebar', 0, bar);
    add(open ? 'full' : 'unit', bar, w - bar, { items, active: last, agent });
  } else if (tight) {
    if (small === 'A') {
      const unit = 540 + agent;
      add('sidebar', 0, 56, { rail: true });
      add('unit', 56, unit, { agent });
      add('panel', 56 + unit, w - 56 - unit, { items, active: last, line: true });
    } else if (small === 'B') {
      const panel = 640, unit = 580 + agent;
      add('unit', w - panel - unit, unit, { agent });
      add('panel', w - panel, panel, { items, active: last, line: true });
      add('sidebar', 0, bar, { z: 2 });
    } else {
      const unit = 560;
      add('sidebar', 0, bar);
      add('unit', bar, unit, { agent: 0, card: true });
      add('panel', bar + unit, w - bar - unit, { items, active: last, line: true });
    }
  } else {
    add('sidebar', 0, bar);
    const room = w - bar - agent, columns = wide === 'B' ? Math.max(1, Math.min(items.length, Math.floor((room - 700) / 540))) : 1;
    const thread = Math.max(560, Math.min(860, room / (columns + 1))), each = (room - thread) / columns, from = bar + thread + agent;
    add('unit', bar, thread + agent, { agent });
    if (wide === 'C' && items.length > 1) {
      add('panel', from, each, { items: items.slice(0, -1), active: last - 1, line: true, height: Math.round((h - 34) * .58) });
      add('panel2', from, each, { items: [items[last]], active: 0, line: true, top: Math.round((h - 34) * .58), over: true });
    } else for (let i = 0; i < columns; i++) {
      const own = i === columns - 1 ? items.slice(i) : [items[i]];
      add(i ? `panel${i + 1}` : 'panel', from + each * i, each, { items: own, active: own.length - 1, line: true });
    }
  }
  return panes;
}

// What stands beside the open thing in Full, where the agent panel was.
const swSideRow = (icon, label, end = '', on = false) => `<div class="sw-drow" style="${on ? 'background:var(--sel);border-radius:6px;margin:0 6px;padding:0 6px' : ''}">${icon}<span class="grow trunc">${label}</span>${end}</div>`;
const swSideCol = (inner) => `<div class="col" style="height:100%;background:var(--sw-side,var(--panel));--sw-under:var(--sw-side,var(--panel));padding:4px 0;overflow:hidden">${inner}</div>`;
const swTree = () => `<div class="sw-tree">${pnTree({ kind: 'zed' })}</div>`;
const swSearch = '<div style="padding:4px 8px 6px"><div class="field" style="height:28px">' + ic('search', 'sm mu') + '<span class="grow ph">Search files</span></div></div>';
// The way back at the head of that column (topic full-back): a line of its own, or a button before
// the column's first line. Without a pick, and outside Full Screen, there's none.
const swBackTo = (thread, words) => `<div class="sw-return" data-back>${ic('chev-left', 'sm')}<span class="sw-av">${glyph(PN_THREADS[thread].agent, 'sm')}${thread ? '' : '<b class="sw-live" style="background:var(--ac)"></b>'}</span><span class="grow trunc">${words || PN_THREADS[thread].title}</span></div>`;
const swBacks = {
  A: (first, thread) => swBackTo(thread) + first,
  B: (first) => `<div class="sw-lead"><span class="ibtn" data-back>${ic('chev-left', 'sm')}</span><div class="grow" style="min-width:0">${first}</div></div>`,
};
const swHeadRow = (ui, first, thread = 0) => ui?.back ? ui.back(first, thread) : first;
const swExplorer = (ui, thread) => swSideCol(swHeadRow(ui, swSearch, thread) + swTree());
const swChangedRow = (name, folder, plus, minus = 0, on = false) => swSideRow(pnFileIcon(name), `${name} <span class="ph sm">${folder}</span>`, `<span class="okc sm">+${plus}</span>${minus ? `&nbsp;<span class="delc sm">−${minus}</span>` : ''}`, on);
const swCompanion = {
  media: (ui, thread) => swSideCol(swHeadRow(ui, swSearch, thread) + swTree().replace('pn-tree-row on', 'pn-tree-row')),
  file: swExplorer,
  changes: (ui, thread) => swSideCol(`${swHeadRow(ui, '<div class="sw-hd">5 files changed</div>', thread)}${swChangedRow('page.tsx', 'src/app/checkout', 38, 3, true)}${swChangedRow('CartSummary.tsx', 'src/components', 86)}${swChangedRow('PayButton.tsx', 'src/components', 92, 1)}${swChangedRow('pay.ts', 'src/lib', 24)}${swChangedRow('package.json', '', 26, 1)}`),
  term: (ui, thread) => swSideCol(`${swHeadRow(ui, '<div class="sw-hd">Terminals</div>', thread)}${swSideRow(swIcon(swTerm), 'npm run dev', '<span class="ph xs">:5173</span>', true)}${swSideRow(ic('terminal', 'sm mu'), 'zsh', '<span class="ph xs">storefront</span>')}${swSideRow(ic('plus', 'sm mu'), '<span class="mu">New Terminal</span>')}`),
  sub: (ui, thread) => swSideCol(`${swHeadRow(ui, ui?.back === swBacks.B ? '<div class="sw-hd">Subthread</div>' : '', thread)}<div>${swSideRow(ic('laptop', 'sm mu'), 'This Mac')}${swSideRow(ic('branch', 'sm mu'), 'icon-picker')}${swSideRow(ic('file-diff', 'sm mu'), 'Changes', '<span class="okc sm">+182</span>')}${swSideRow(ic('folder', 'sm mu'), 'Files')}</div><div class="sw-hd" style="border-top:1px solid ${PN_HAIR};margin-top:4px">Beside it</div>${swSideRow(swIcon(swSub), swSub.title, '<span class="ph xs">6m</span>', true)}${swSideRow(swIcon(swSub2), swSub2.title, '<span class="warnc xs">Needs you</span>')}`),
};

const swThreadHead = `${mono('ST', 'g')}<span class="mu">storefront</span><span class="ph">/</span><span class="trunc b5">Checkout page with pay button</span>`;
const swBack = (label = 'Checkout page', state = '<b class="sw-live" style="background:var(--ac)"></b>') => `<span class="sw-back">${ic('chev-left', 'sm')}<span class="sw-av">${glyph('claude', 'sm')}${state}</span><span class="trunc">${label}</span></span>`;
const swMain = (talk, foot) => `<div class="sw-conv"><div>${talk}</div></div>${foot}`;
const swHeadOf = (i) => i ? `${PN_THREADS[i].mono ? `${mono(PN_THREADS[i].mono, PN_THREADS[i].color)}<span class="mu">${PN_THREADS[i].project}</span>` : `${ic('chat', 'sm mu')}<span class="mu">Chat</span>`}<span class="ph">/</span><span class="trunc b5">${PN_THREADS[i].title}</span>` : swThreadHead;
const swUnitHtml = (pane, ui, { thread = 0, text, drawer = '' } = {}) => ui.unit({ head: `${swHeadOf(thread)}<span class="grow"></span>${swBtn('panel-right')}${swBtn('panel-bottom')}`, main: `${swMain(thread ? swOther(thread) : swTalk(), swComposer(text))}${drawer}`, side: swDetails(thread), w: pane.agent, card: pane.card });
// Full Screen: the way back is the header a subthread has today (the user's word), and there are
// no tabs. `foot` stands under what's open, `side` in place of its own list.
const swCrumbs = (item, thread = 0) => `<span class="sw-back" style="max-width:none;padding-right:4px">${ic('chev-left', 'sm')}<span class="sw-av">${glyph(PN_THREADS[thread].agent, 'sm')}${thread ? '' : '<b class="sw-live" style="background:var(--ac)"></b>'}</span>${PN_THREADS[thread].title}</span><span class="ph">/</span><span class="row g2" style="min-width:0;padding-left:4px">${swIcon(item)}<span class="b5 trunc">${item.title}</span>${item.folder ? `<span class="ph sm">${item.folder}</span>` : ''}</span><span class="grow"></span>${item.kind === 'file' ? `${swBtn('search')}${pnZed()}` : ''}${swBtn('more')}<span style="width:6px"></span>`;
function swFullHtml(pane, ui, { foot = '', side = null, head = null, main = null, thread = 0 } = {}) {
  const item = pane.items[pane.active];
  return `<div class="sw-fill ${item.kind === 'file' ? 'sw-named' : ''}">${ui.unit({ full: true, head: head ?? swCrumbs(item, thread), main: `${main ?? `<div class="sw-fill">${swBody(item, ui, { w: pane.w - pane.agent })}</div>`}${foot}`, side: side ?? (swCompanion[item.kind] || swCompanion.file)(ui, thread), w: pane.agent })}</div>`;
}
const swPaneHtml = (pane, ui, opts = {}) => {
  if (pane.id === 'sidebar') return pane.rail ? swRail(opts.thread) : swSidebar();
  if (pane.id === 'unit') return swUnitHtml(pane, ui, opts);
  if (pane.id === 'full') return swFullHtml(pane, ui, opts);
  return `${ui.bar(pane.items, pane.active, { w: pane.w })}<div class="sw-fill">${swBody(pane.items[pane.active], ui, { w: pane.w })}</div>`;
};
const swPaneClass = (pane) => `sw-pane ${pane.line ? 'line' : ''} ${pane.over ? 'over' : ''} ${pane.card ? 'card' : ''} ${pane.float || pane.sheet ? 'float' : ''}`;
const swPaneStyle = (pane) => `left:${pane.x}px;width:${pane.w}px;${pane.top != null ? `top:${pane.top}px;` : ''}${pane.height ? `height:${pane.height}px;bottom:auto;` : pane.card ? 'bottom:8px;' : ''}${pane.z ? `z-index:${pane.z};` : ''}${pane.sheet ? 'top:0;border-width:0 0 0 1px;border-radius:12px 0 0 0;' : ''}`;
const swTitlebar = (extra = '') => `<div class="titlebar">${lights()}${ic('sidebar', 'sm mu')}<span class="sm" style="color:var(--t)">All projects</span>${ic('chev-down', 'xs mu')}${extra || swModeBtn('side')}</div>`;
const swWindow = (body, { w, h, extra = '' }) => `<div class="m sw-win" style="width:${w}px;height:${h}px">${swTitlebar(extra)}<div class="sw-body">${body}</div></div>`;
function swStage(how, items, { w = 1440, h = 900, ui, extra = '', over = '', full = {} } = {}) {
  const u = swUi(ui);
  return swWindow(swLayout(how, w, h, items).map((pane) => `<div class="${swPaneClass(pane)}" style="${swPaneStyle(pane)}">${swPaneHtml(pane, u, full)}</div>`).join('') + over, { w, h, extra: extra || swModeBtn(how.mode || 'side') });
}
const swCrop = (inner, w, h, style = '') => frame(`<div class="col" style="width:100%;height:100%;background:var(--ed);position:relative;overflow:hidden;${style}">${inner}</div>`, { w, h });
