// The Workspace mode: panes tiled as the Workspaces tab's are, one thing in each unless you add tabs, with the threads and what belongs to
// them in the sidebar. The same drawing for the mocks and for try.html.
//   a tree is { tabs: [item ids], active } or { dir: 'row' | 'col', at: .5, kids: [tree, tree] }
const WS_STATE = { working: 'working', pending: 'pending', awaiting: 'awaiting', done: 'done' };
const wsItems = Object.fromEntries([
  ...PN_THREADS.map((t, i) => ({ id: `t${i}`, kind: 'thread', thread: i, title: t.title, agent: t.agent, state: WS_STATE[t.state], project: t.project, mono: t.mono, color: t.color })),
  ...[swSub, swSub2, swPay, swTerm, swChanges, { id: 'page', kind: 'file', title: 'page.tsx', folder: 'src/app/checkout' }, { id: 'photo', kind: 'media', title: 'checkout.png', folder: 'public' }, { id: 'chat', kind: 'chat', title: 'Why the cart reloads twice', state: 'done' }].map((item) => ({ ...item, project: 'storefront', mono: 'ST', color: 'g', of: 't0' })),
  { id: 'files', kind: 'files', title: 'Files', project: 'storefront', mono: 'ST', color: 'g', of: 't0' },
  { id: 'login', kind: 'file', title: 'login.test.ts', folder: 'tests', project: 'api', mono: 'AP', color: 't', of: 't2' },
  { id: 'empty', kind: 'empty', title: 'New Pane' },
].map((item) => [item.id, item]));

// What the other threads say.
const WS_TALK = [null,
  ['Move the shop to Next.js 15.', 'The upgrade is ready. The cart page used a synchronous <span class="mono-font sm">cookies()</span>, which 15 no longer has, so I changed it. I need to run the codemod to finish.', [['pencil', 'Edited <span class="mono-font sm">src/app/cart/page.tsx</span>', '+12'], ['terminal', 'Wants to run <span class="mono-font sm">npx @next/codemod</span>', '']]],
  ['The login test fails about one time in ten. Find out why.', 'It waits for the token with a fixed delay. On a busy machine the token comes later than that. I can wait for the request itself, or make the delay longer. Which do you want?', [['search', 'Searched for <span class="mono-font sm">waitForTimeout</span>', ''], ['terminal', 'Ran <span class="mono-font sm">npm test -- login</span> 40 times', '']]],
  ['Cover the rate limiter with tests.', 'Eleven tests, all passing. They cover the burst, the refill and two clients at once.', [['pencil', 'Edited <span class="mono-font sm">limiter.test.ts</span>', '+184'], ['terminal', 'Ran <span class="mono-font sm">npm test</span>', '']]],
  ['Write the release notes for 0.9 from these commits.', 'Here’s a first draft: checkout, faster search and nine fixes. Tell me what to leave out.', []],
];
const swOther = (i) => { const [ask, answer, steps] = WS_TALK[i]; return `${pnBubble(ask)}${steps.length ? `<div class="sw-steps">${steps.map(([icon, words, n]) => `<div>${ic(icon, 'sm')}<span class="trunc">${words}</span><span class="grow"></span><span class="okc sm">${n}</span></div>`).join('')}</div>` : ''}<div class="pn-md"><p>${answer}</p></div>`; };

const swShopShot = '<svg class="ws-shot" viewBox="0 0 640 400"><rect width="640" height="400" fill="#f6f4ef"/><rect width="640" height="44" fill="#fff"/><circle cx="28" cy="22" r="8" fill="#e2725b"/><rect x="44" y="17" width="74" height="10" rx="3" fill="#2f2f33"/><rect x="40" y="76" width="150" height="16" rx="4" fill="#2f2f33"/><g fill="#fff"><rect x="40" y="112" width="330" height="70" rx="10"/><rect x="40" y="194" width="330" height="70" rx="10"/><rect x="40" y="276" width="330" height="70" rx="10"/><rect x="396" y="112" width="204" height="200" rx="10"/></g><rect x="54" y="124" width="46" height="46" rx="8" fill="#f1c27d"/><rect x="54" y="206" width="46" height="46" rx="8" fill="#9fc5b8"/><rect x="54" y="288" width="46" height="46" rx="8" fill="#a9b4e0"/><g fill="#c9c6bd"><rect x="114" y="134" width="120" height="9" rx="3"/><rect x="114" y="152" width="70" height="8" rx="3"/><rect x="114" y="216" width="140" height="9" rx="3"/><rect x="114" y="234" width="60" height="8" rx="3"/><rect x="114" y="298" width="100" height="9" rx="3"/><rect x="114" y="316" width="80" height="8" rx="3"/><rect x="414" y="132" width="90" height="9" rx="3"/><rect x="414" y="156" width="168" height="8" rx="3"/><rect x="414" y="176" width="168" height="8" rx="3"/></g><rect x="414" y="256" width="168" height="38" rx="9" fill="#e2725b"/><rect x="474" y="271" width="48" height="9" rx="3" fill="#fff"/></svg>';
const wsLink = (icon, label, key = '', id = '') => `<div class="ws-link" ${id ? `data-new="${id}"` : ''}>${ic(icon, 'sm mu')}<span class="grow">${label}</span>${key ? `<kbd>${key}</kbd>` : ''}</div>`;
const wsRecent = (i) => `<div class="ws-link" data-item="t${i}">${swIcon(wsItems[`t${i}`])}<span class="grow trunc">${PN_THREADS[i].title}</span><span class="ph xs none">${['now', '12m', '1h', '3h', 'Mon'][i]}</span></div>`;
const wsProjectRow = (m, c, name, path) => `<div class="ws-link" data-project="${name}">${mono(m, c)}<span class="grow">${name}</span><span class="ph xs none">${path}</span></div>`;
// An empty tab: with a project picked, and with none.
const wsEmpty = {
  A: (project) => project
    ? `<div class="ws-empty"><div><div class="row g2" style="padding:0 8px 8px;font-size:14px">${mono('ST', 'g')}<span class="b5">storefront</span></div>${wsLink('chat', 'New Thread', '⌘N', 't0')}${wsLink('folder', 'Browse Files', '⌘⇧E', 'page')}${wsLink('terminal', 'New Terminal', '⌘J', 'term')}${wsLink('file-diff', 'Changes', '⌘D', 'changes')}<div class="sw-hd" style="padding:14px 8px 4px">Recent threads</div>${wsRecent(0)}${wsRecent(1)}</div></div>`
    : `<div class="ws-empty"><div><div class="sw-hd" style="padding:0 8px 4px">Projects</div>${wsProjectRow('ST', 'g', 'storefront', '~/projects')}${wsProjectRow('AP', 't', 'api', 'Devbox 1')}${wsLink('plus', '<span class="mu">Add Project</span>')}<div class="sw-hd" style="padding:14px 8px 4px">Without a project</div>${wsLink('chat', 'New Chat', '⌘⇧N', 't4')}${wsLink('terminal', 'New Terminal', '⌘J', 'term')}</div></div>`,
  B: (project) => `<div class="ws-empty"><div style="width:min(440px,88%)"><div class="field" style="height:42px;border-radius:10px;font-size:14px;padding:0 12px">${ic('search', 'sm mu')}<span class="grow ph">${project ? 'Go to a thread or file, or run something' : 'Go to a thread or project'}</span></div><div style="padding-top:8px">${project ? `${wsRecent(0)}<div class="ws-link">${pnFileIcon('pay.ts')}<span class="grow">pay.ts</span><span class="ph xs">src/lib</span></div>${wsRecent(1)}${wsLink('terminal', 'New Terminal', '⌘J')}` : `${wsRecent(0)}${wsRecent(2)}${wsProjectRow('ST', 'g', 'storefront', '~/projects')}${wsProjectRow('AP', 't', 'api', 'Devbox 1')}`}</div></div></div>`,
  C: (project) => { const tile = (icon, name, key) => `<div class="ws-tile">${ic(icon)}<span>${name}</span><kbd>${key}</kbd></div>`; return `<div class="ws-empty"><div style="width:min(400px,88%)">${project ? `<div class="ws-tiles">${tile('chat', 'Thread', '⌘N')}${tile('folder', 'Files', '⌘⇧E')}${tile('terminal', 'Terminal', '⌘J')}${tile('file-diff', 'Changes', '⌘D')}</div>` : `<div class="ws-tiles">${tile('chat', 'Chat', '⌘⇧N')}${tile('terminal', 'Terminal', '⌘J')}</div><div class="sw-hd" style="padding:14px 8px 4px">Or start in a project</div>${wsProjectRow('ST', 'g', 'storefront', '~/projects')}${wsProjectRow('AP', 't', 'api', 'Devbox 1')}`}</div></div>`; },
};
Object.assign(swDefaults, { empty: wsEmpty.A });
Object.assign(swKinds, {
  thread: (item, ui, opts = {}) => swMain(item.thread ? swOther(item.thread) : swTalk(), swComposer(opts.text)),
  chat: (item, ui, opts = {}) => swMain(`${pnBubble('Why does the cart reload twice?')}<div class="pn-md"><p>The provider mounts in the layout and again in the page. The second one reads storage once more. Keep the layout’s and drop the other.</p></div>`, swComposer(opts.text || 'Message the subchat…')),
  empty: (item, ui, { project = true } = {}) => ui.empty(project),
  files: () => `<div class="sw-fill" style="padding-top:8px;background:var(--ed)">${swSearch}${swTree()}</div>`,
  media: () => `<div class="ws-media">${swShopShot}</div>`,
});

const wsLeaf = (...tabs) => ({ tabs, active: tabs.length - 1 });
const wsRow = (a, b, at = .5) => ({ dir: 'row', at, kids: [a, b] }), wsCol = (a, b, at = .5) => ({ dir: 'col', at, kids: [a, b] });
function wsRects(tree, x, y, w, h, out = { panes: [], edges: [] }) {
  if (tree.tabs) { out.panes.push({ leaf: tree, x, y, w, h }); return out; }
  const row = tree.dir === 'row', a = Math.round((row ? w : h) * tree.at);
  out.edges.push({ tree, row, x: row ? x + a : x, y: row ? y : y + a, w: row ? 0 : w, h: row ? h : 0, from: row ? x : y, size: row ? w : h });
  wsRects(tree.kids[0], x, y, row ? a : w, row ? h : a, out);
  return wsRects(tree.kids[1], row ? x + a : x, row ? y : y + a, row ? w - a : w, row ? h : h - a, out);
}
// A pane's line when it has no tabs (topic ws-pane): what's in it, where, and its buttons.
const wsBtn = (name, act) => `<span class="ibtn" data-act="${act}">${ic(name, 'sm')}</span>`;
const wsActs = `<div class="ws-acts">${wsBtn('split', 'right')}${wsBtn('split-v', 'down')}${wsBtn('maximize', 'zoom')}${wsBtn('x', 'close')}</div>`;
const wsSays = (item) => item.kind === 'thread' ? (item.agent === 'codex' ? 'Codex' : 'Claude Agent') : item.folder || (item.kind === 'sub' || item.kind === 'chat' ? 'Checkout page with pay button' : item.kind === 'empty' ? '' : item.project || '');
const wsHeads = {
  A: (item, { on, back }) => `<div class="ws-ph ${on ? 'on' : ''}">${back ? wsBtn('chev-left', 'back') : ''}${swIcon(item)}<span class="t">${item.title}</span><span class="d">${wsSays(item)}</span><span class="grow"></span>${wsActs}</div>`,
  B: (item, { on, back }) => `<div class="ws-ph bare ${on ? 'on' : ''}">${back ? wsBtn('chev-left', 'back') : ''}${swIcon(item)}<span class="t">${item.title}</span><span class="grow"></span>${wsActs}</div>`,
};
const wsEnd = `<div class="sw-end">${swBtn('plus')}${swBtn('columns')}${swBtn('expand2')}</div>`;
// Tabs in groups, as this mode was first drawn: a thread with its subthreads, files, terminals and
// changes in one. The group's end folds it to its first tab.
const wsGroupOf = (id) => wsItems[id].of || id;
function wsGrouped(ids) { const by = new Map(); for (const id of ids) by.set(wsGroupOf(id), [...(by.get(wsGroupOf(id)) || []), id]); return [...by.values()].map((group) => group.sort((a, b) => (b === wsGroupOf(b)) - (a === wsGroupOf(a)))); }
function wsGroupBar(items, active, folded = []) {
  // Long titles give way first; short ones only once those are at their least.
  const gives = (isLong) => isLong ? 'flex-shrink:1000;min-width:104px' : 'flex-shrink:1;min-width:34px';
  const tab = (id, i, more = '') => { const on = i === active; return `<div class="sw-tab ${on ? 'on' : ''}" data-i="${i}" style="${gives(items[i].title.length > 16)}">${swIcon(items[i])}<span class="t">${items[i].title}</span>${more}${on ? `<span class="x">${ic('x', 'xs')}</span>` : ''}</div>`; };
  const ids = items.map((item) => item.id);
  const html = wsGrouped(ids).map((group) => {
    const key = wsGroupOf(group[0]), isFolded = folded.includes(key), at = (id) => ids.indexOf(id);
    if (group.length === 1) return tab(group[0], at(group[0]));
    return `<div class="ws-group" style="flex-shrink:${group.some((id) => items[at(id)].title.length > 16) ? 1000 : 1}">${isFolded ? tab(group[0], at(group[0]), `<span class="ph sm none" data-fold="${key}">+${group.length - 1}</span>`) : group.map((id) => tab(id, at(id))).join('') + `<span class="ws-fold" data-fold="${key}">${ic('chev-left', 'xs')}</span>`}</div>`;
  }).join('');
  return `<div class="sw-bar sw-pills">${html}${swEnd}</div>`;
}
const wsPaneHtml = (leaf, ui, { text, project, head = '', on = false, tabs = false } = {}) => {
  const items = leaf.tabs.map((id) => id === 'empty' && (tabs || leaf.tabs.length > 1) ? { ...wsItems.empty, title: 'New Tab' } : wsItems[id]), item = items[leaf.active];
  // `tabs`: 'grouped' or 'plain' (in the panes, with none at the top), or 'both' (grouped, and at the top).
  const isTabbed = tabs || items.length > 1;
  const top = isTabbed ? (tabs === 'plain' ? ui.bar : wsGroupBar)(items, leaf.active, leaf.folded).replace(swEnd, wsEnd) : ui.pane(item, { on, back: leaf.back?.length });
  return `${top}${head}<div class="sw-fill ${item.kind === 'file' && !isTabbed ? 'sw-named' : ''}" style="position:relative">${swBody(item, ui, { text, project })}</div>`;
};
const wsPaneStyle = (r, lines = true) => `left:${r.x}px;top:${r.y}px;width:${r.w}px;height:${r.h}px;bottom:auto;${lines && r.x ? 'border-left:1px solid var(--b);' : ''}${lines && r.y ? 'border-top:1px solid var(--b);' : ''}`;

Object.assign(swDefaults, { pane: wsHeads.A });

// The sidebar: a card for each thread, and what belongs to it under it. `subs` says whose:
// 'open' (threads with a pane), 'all', or 'apart' (in a section of their own).
const wsSubRow = (id, on, isOpen) => { const item = wsItems[id]; return `<div class="ws-sub ${on ? 'on' : ''} ${isOpen ? 'open' : ''}" data-item="${id}">${swIcon(item)}<span class="grow trunc">${item.title}</span><span class="xs none" style="color:var(--${item.state === 'pending' ? 'warn' : 'ph'})">${item.state === 'pending' ? 'Needs you' : item.time || ''}</span></div>`; };
function wsSidebar({ focus = 't0', open = [], subs = 'open', nested = true, face = 'threads', w = 270 } = {}) {
  const rows = ['sub2', 'sub', 'chat'].map((id) => wsSubRow(id, focus === id, open.includes(id))).join('');
  const shows = subs === 'all' || (subs === 'open' && (open.includes('t0') || ['sub', 'sub2', 'chat'].some((id) => open.includes(id))));
  const cards = PN_THREADS.map((t, i) => `<div data-item="t${i}" class="${open.includes(`t${i}`) ? 'ws-open' : ''}">${pnThreadCard(t, { active: focus === `t${i}` })}</div>${!i && nested && shows ? `<div class="ws-subs">${rows}</div>` : ''}`).join('');
  const body = face === 'files' ? `<div class="row g2" style="height:32px;padding:0 12px;font-size:13px">${mono('ST', 'g')}<span class="b5">storefront</span>${ic('chev-down', 'xs mu')}</div>${swTree()}` : `${cards}${nested && subs === 'apart' ? `<div class="sw-hd" style="margin-top:6px;border-top:1px solid ${PN_HAIR}">Subthreads and chats</div>${rows}` : ''}`;
  return `<div class="col none" style="width:${w}px;height:100%;background:var(--panel);border-right:1px solid var(--b)"><div class="sb-head">${ic('search', 'sm')}<span class="grow sm">${face === 'files' ? 'Search files' : 'Search…'}</span>${ibtn('plus')}</div><div class="grow col" style="min-height:0;overflow:hidden;padding:2px 0">${body}</div>${nested ? '' : `<div class="sb-foot">${ic('settings', 'sm')}<span class="sm">Settings</span><span class="grow"></span>${ic('gauge', 'sm')}<span class="sm">Usage</span></div>`}</div>`;
}
// The line along the bottom: the sidebar's two faces, then the focused tab's thread.
function wsStatus(focus = 't0', { face = 'threads', card = false } = {}) {
  const item = wsItems[focus] || wsItems.t0, i = item.kind === 'thread' ? item.thread : 0, t = PN_THREADS[i], it = (icon, words, cls = '', attr = '') => `<span class="ws-st ${cls}" ${attr}>${icon ? ic(icon, 'xs') : ''}${words}</span>`;
  return `<div class="ws-status">${it('list', '', face === 'threads' ? 'on' : '', 'data-face="threads"')}${it('folder', '', face === 'files' ? 'on' : '', 'data-face="files"')}<i></i>${it(t.machine === 'Devbox 1' ? 'server' : 'laptop', t.machine)}${t.chat ? '' : it('branch', ['main', 'next-15', 'fix-login', 'limiter-tests'][i]) + it('file-diff', `<span class="okc">+${[266, 48, 9, 184][i]}</span><span class="delc">−${[5, 31, 4, 0][i]}</span>`)}<span class="grow"></span>${i ? '' : it('bot', '2 <span class="warnc">1 needs you</span>')}${it('gauge', '48% left')}${it('settings', '')}${it('panel-right', '', card ? 'on' : '', 'data-card')}</div>`;
}
const WS_STATUS = 28;
// The workspace's own tabs, above the panes as in the Workspaces tab: each holds a set of panes.
const wsLeaves = (tree) => tree.tabs ? [tree] : tree.kids.flatMap(wsLeaves);
const wsHolds = (tree) => wsLeaves(tree).map((leaf) => wsItems[leaf.tabs[leaf.active]]);
// How a tab is named (topic ws-tab): by number, by what's first in it, or with a mark for each pane.
const wsNamed = (items) => items.find((item) => item.kind === 'thread') || items[0];
const wsTabNames = {
  A: (items, i) => `<span class="t">${i + 1}</span>`,
  B: (items) => { const item = wsNamed(items); return `${swIcon(item)}<span class="t">${item.id === 'empty' ? 'New Tab' : item.title}</span>${items.length > 1 ? `<span class="n">+${items.length - 1}</span>` : ''}`; },
  C: (items) => { const first = wsNamed(items); return `<span class="row g1 none">${[first, ...items.filter((item) => item !== first)].slice(0, 4).map(swIcon).join('')}</span><span class="t">${first.id === 'empty' ? 'New Tab' : first.title}</span>`; },
};
Object.assign(swDefaults, { tab: wsTabNames.B });
const WS_TABS = 36;
const wsTabBar = (ui, trees, at) => `<div class="sw-bar sw-lined ws-tabs">${trees.map((tree, i) => `<div class="sw-tab ${i === at ? 'on' : ''}" data-wtab="${i}">${ui.tab(wsHolds(tree), i)}${i === at ? `<span class="x">${ic('x', 'xs')}</span>` : ''}</div>`).join('')}<span class="grow"></span><span class="ibtn" style="align-self:center;margin-right:8px" data-wnew>${ic('plus', 'sm')}</span></div>`;
// Two more tabs, beside the one a mock is about.
const wsOthers = () => [wsLeaf('t1'), wsRow(wsLeaf('t3'), wsLeaf('page'))];
// The whole window. `panel`: 'status' (a line along the bottom), 'dock' (docked at the right,
// for the focused thread) or 'pane' (a line in each thread's own pane).
function wsWindow(tree, ui, { w = 1440, h = 900, focus = 't0', panel = 'status', subs = 'open', face = 'threads', card = false, over = '', bar = 270, project = true, others = wsOthers(), at = 0, tabs = false, extra = swModeBtn('workspace') } = {}) {
  const u = swUi(ui), foot = panel === 'status' ? WS_STATUS : 0, dock = panel === 'dock' ? 250 : 0, H = h - 34;
  const top = ['grouped', 'plain'].includes(tabs) ? 0 : WS_TABS;
  const { panes } = wsRects(tree, 0, 0, w - bar - dock, H - foot - top), trees = [...others.slice(0, at), tree, ...others.slice(at)], open = trees.flatMap(wsLeaves).flatMap((leaf) => leaf.tabs);
  const line = (item) => panel === 'pane' && item.kind === 'thread' ? `<div class="ws-inpane">${ic('branch', 'xs')}${item.thread ? 'fix-login' : 'main'}<span class="okc">+${item.thread ? 9 : 266}</span>${item.thread ? '' : `<span class="row g1">${ic('bot', 'xs')}2</span>`}<span class="grow"></span>${ic('panel-right', 'xs')}</div>` : '';
  const html = panes.map((r) => { const on = r.leaf.tabs[r.leaf.active] === focus; return `<div class="sw-pane ${on && panes.length > 1 ? 'ws-focus' : ''}" style="${wsPaneStyle({ ...r, x: r.x })}">${wsPaneHtml(r.leaf, u, { on, tabs, project, head: line(wsItems[r.leaf.tabs[r.leaf.active]]) })}${panel === 'pane' && on && card ? `<div class="sw-card" style="top:78px">${swDetails()}</div>` : ''}</div>`; }).join('');
  return swWindow(`<div class="sw-pane" style="left:0;width:${bar}px;bottom:${foot}px">${wsSidebar({ focus, open, subs, face, nested: true })}</div>${top ? `<div style="position:absolute;left:${bar}px;right:${dock}px;top:0">${wsTabBar(u, trees, at)}</div>` : ''}<div style="position:absolute;left:${bar}px;right:${dock}px;top:${top}px;bottom:${foot}px;overflow:hidden">${html}${over}</div>${dock ? `<div class="sw-pane line" style="right:0;width:${dock}px;--sw-side:var(--panel)">${swDetails()}</div>` : ''}${foot ? wsStatus(focus, { face, card }) : ''}${foot && card ? `<div class="sw-card" style="top:auto;bottom:${foot + 8}px">${swDetails()}</div>` : ''}`, { w, h, extra });
}

// The switch between the modes, in the title bar.
const SW_MODES = [['full', 'screen', 'Full Screen'], ['side', 'panel-right', 'Side'], ['workspace', 'columns', 'Workspace']];
const swModes = (on) => `<div class="viewtabs ws-modes">${SW_MODES.map(([id, icon, name]) => `<span class="${on === id ? 'on' : ''}" data-mode="${id}">${ic(icon, 'xs')}${name}</span>`).join('')}</div>`;
// As picked: a button beside Threads and Workspaces opens the three; Workspaces stays as it is.
const wsPic = (kind) => `<svg width="54" height="36" viewBox="0 0 54 36"><rect x=".5" y=".5" width="53" height="35" rx="4" fill="none" stroke="#59606e"/><rect x="1" y="1" width="11" height="34" rx="3" fill="#59606e" opacity=".55"/>${kind === 'full' ? '<rect x="15" y="4" width="36" height="28" rx="2" fill="#74ade8" opacity=".7"/>' : kind === 'side' ? '<rect x="15" y="4" width="17" height="28" rx="2" fill="#59606e"/><rect x="34" y="4" width="17" height="28" rx="2" fill="#74ade8" opacity=".7"/>' : '<rect x="15" y="4" width="17" height="28" rx="2" fill="#74ade8" opacity=".7"/><rect x="34" y="4" width="17" height="13" rx="2" fill="#74ade8" opacity=".7"/><rect x="34" y="19" width="17" height="13" rx="2" fill="#74ade8" opacity=".7"/>'}</svg>`;
const wsMenu = (list, right) => `<div class="menu" style="position:absolute;z-index:5;right:${right}px;top:38px;width:250px;padding:5px">${list.map(([id, name, key, on]) => `<div class="row g3" style="height:48px;padding:0 9px;border-radius:7px;font-size:13px;${on ? 'background:var(--sel)' : ''}">${wsPic(id)}<span class="grow">${name}</span><kbd>${key}</kbd></div>`).join('')}</div>`;
const wsOldTabs = (on, button = '') => `<div class="viewtabs"><span class="${on ? '' : 'on'}">Threads</span><span class="${on ? 'on' : ''}">Workspaces</span></div>${button}`;
const wsModeMenu = (on, right = 14) => wsMenu(SW_MODES.map(([id, , name], i) => [id, name, `⌥${i + 1}`, id === on]), right);
const swModeBtn = (on) => wsOldTabs(0, `<span class="ibtn on" style="margin-left:6px" data-modes>${ic(SW_MODES.find(([id]) => id === on)[1], 'sm')}</span>`);
const wsChip = (id, verb) => `<div class="sg-chip">${swIcon(wsItems[id])}<span class="trunc">${wsItems[id].title}</span><span class="sg-verb">${verb}</span></div>`;
