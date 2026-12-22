// The live page: one set of threads in the three modes. Everything drawn is stage.js's and
// stage-workspace.js's; here is only what clicks, keys and drags do.
swDefaults.code = swTone('theme'); swDefaults.bar = swBars.B; swDefaults.term = swTerms.A; swDefaults.file = swFiles.A; // the user's picks
const $ = (q) => document.querySelector(q), stage = $('#stage'), room = $('#room'), held = $('#held');
const THINGS = [['sub', 'Subthread'], ['changes', 'Changes'], ['file', 'File'], ['photo', 'Picture'], ['term', 'Terminal']];
const FITS = {
  small: { A: 'Sidebar folds', B: 'Thread slides', C: 'Agent panel as a card' }, wide: { A: 'One panel', B: 'A column each', C: 'One over the other' },
  name: { A: 'Tabs: 1, 2, 3', B: 'What’s in them', C: 'Marks' }, click: { here: 'Click: this pane', tab: 'New tab', beside: 'New pane' }, tabs: { off: 'Tabs at the top', grouped: 'Grouped, in the panes', both: 'Both', plain: 'In the panes, not grouped' },
};
const HINTS = { full: 'Click a file, Changes or a subthread. Esc goes back. Threads drop on the message box only.', side: 'Drag a thread to the right edge or the message box.', workspace: 'Drag threads or a pane’s title, also onto the tabs. ⌘-click opens beside. Drag the borders.' };
const start = new URLSearchParams(location.search);
const fresh = () => ({ mode: 'full', w: 1440, small: 'A', wide: 'B', panel: 'status', back: 'A', head: 'A', name: 'B', click: 'here', tabs: 'off', zoom: null, menu: false, thread: 0, open: [], wtabs: [{ tree: wsRow(wsLeaf('t0'), wsLeaf('file'), .54), focus: null }, { tree: wsLeaf('t1'), focus: null }, { tree: wsRow(wsLeaf('t3'), wsLeaf('term')), focus: null }], at: 0, face: 'threads', card: false, project: true, notes: {} });
const state = fresh();
// The tab at the top you're in: its panes, and the one with the focus.
for (const part of ['tree', 'focus']) Object.defineProperty(state, part, { get: () => state.wtabs[state.at][part], set: (value) => { state.wtabs[state.at][part] = value; } });
Object.assign(state, { mode: start.get('mode') || 'full', w: Number(start.get('w')) || 1440 });
if (start.get('open')) state.open = start.get('open').split(',');
const topBar = () => ['grouped', 'plain'].includes(state.tabs) ? 0 : WS_TABS;
const height = () => Math.max(820, Math.round(Math.min(1400, state.w * .6)));
const leaves = (tree = state.tree) => tree.tabs ? [tree] : tree.kids.flatMap(leaves);
const focused = () => { const all = leaves(); if (!all.includes(state.focus)) state.focus = all[0]; return state.focus; };
const shownOf = (leaf) => leaf.tabs[leaf.active];
let scale = 1, edges = [], panes = [];

stage.innerHTML = `<div class="top" style="display:contents"></div><div class="sw-body"></div>`;
const body = stage.querySelector('.sw-body');
// Each pane keeps its element, so it moves rather than jumps.
const keys = new WeakMap(); let lastKey = 0;
const keyOf = (leaf) => { if (!keys.has(leaf)) keys.set(leaf, `p${++lastKey}`); return keys.get(leaf); };
function put(key, cls, style, html, from) {
  let el = body.querySelector(`[data-pane="${key}"]`);
  const isNew = !el || el.dataset.gone;
  if (!el) { el = document.createElement('div'); el.dataset.pane = key; body.append(el); }
  delete el.dataset.gone;
  if (el.html !== html) { el.innerHTML = html; el.html = html; }
  el.className = cls;
  if (isNew) { el.style.cssText = `${style};${from || ''}opacity:0`; el.getBoundingClientRect(); }
  el.style.cssText = style;
  return key;
}
const noteOf = (id) => state.notes[id] ? `<span class="sw-file" style="height:22px">${swIcon(wsItems[state.notes[id]])}&nbsp;${wsItems[state.notes[id]].title}</span> ` : undefined;
function draw() {
  const h = height(), H = h - 34, seen = [], ui = swDefaults, mode = state.mode;
  ui.back = swBacks[state.back]; ui.pane = wsHeads[state.head]; ui.tab = wsTabNames[state.name];
  if (!leaves().includes(state.zoom)) state.zoom = null;
  // Each group's tabs stand together, whichever way they came.
  if (['grouped', 'both'].includes(state.tabs)) for (const l of leaves()) { const shown = shownOf(l); l.tabs = wsGrouped(l.tabs).flat(); l.active = l.tabs.indexOf(shown); l.folded = (l.folded || []).filter((key) => l.tabs.filter((id) => wsGroupOf(id) === key).length > 1 && (wsGroupOf(shown) !== key || shown === wsGrouped(l.tabs).find((g) => wsGroupOf(g[0]) === key)[0])); }
  controls(); // First: the buttons may take another line, which leaves less room.
  scale = Math.min(1, (room.clientWidth - 32) / state.w, (room.clientHeight - 24) / h);
  stage.style.cssText = `width:${state.w}px;height:${h}px;transform:translate(-50%,-50%) scale(${scale})`;
  stage.querySelector('.top').innerHTML = swTitlebar(swModeBtn(mode)).replace('All projects', state.project ? 'storefront' : 'All projects') + (state.menu ? wsModeMenu(mode, 8) : '');
  edges = [];
  if (mode === 'workspace') {
    const foot = state.panel === 'status' ? WS_STATUS : 0, dock = state.panel === 'dock' ? 260 : 0, bar = 270;
    const focus = shownOf(focused()), open = state.wtabs.flatMap((t) => leaves(t.tree)).flatMap((l) => l.tabs), of = wsItems[focus].of || focus;
    const thread = wsItems[of]?.kind === 'thread' ? wsItems[of].thread : 0;
    ({ panes, edges } = wsRects(state.zoom || state.tree, bar, topBar(), state.w - bar - dock, H - foot - topBar()));
    if (topBar()) seen.push(put('wbar', 'sw-pane', `left:${bar}px;width:${state.w - bar - dock}px;height:${topBar()}px;bottom:auto;z-index:2;`, wsTabBar(ui, state.wtabs.map((t) => t.tree), state.at)));
    seen.push(put('sidebar', 'sw-pane', `left:0;width:${bar}px;bottom:${foot}px;z-index:3;`, wsSidebar({ focus, open, face: state.face })));
    for (const r of panes) seen.push(put(keyOf(r.leaf), `sw-pane ${panes.length > 1 && r.leaf === state.focus ? 'ws-focus' : ''}`, `left:${r.x}px;top:${r.y}px;width:${r.w}px;height:${r.h}px;bottom:auto;${r.x > bar ? 'border-left:1px solid var(--b);' : ''}${r.y > topBar() ? 'border-top:1px solid var(--b);' : ''}`, wsPaneHtml(r.leaf, ui, { on: r.leaf === state.focus, tabs: state.tabs !== 'off' && state.tabs, text: noteOf(shownOf(r.leaf)), project: state.project })));
    if (dock) seen.push(put('dock', 'sw-pane line', `left:${state.w - dock}px;width:${dock}px;--sw-side:var(--panel);`, swDetails(thread)));
    if (foot) seen.push(put('status', '', '', wsStatus(of, { face: state.face, card: state.card })));
    if (foot && state.card) seen.push(put('card', 'sw-card', `top:auto;bottom:${foot + 8}px;`, swDetails(thread)));
    edges.forEach((e, i) => seen.push(put(`edge${i}`, `ws-edge ${e.row ? 'row' : 'col'}`, `left:${e.x}px;top:${e.y}px;${e.row ? `height:${e.h}px` : `width:${e.w}px`}`, '')));
  } else {
    const items = state.open.map((id) => wsItems[id]), shown = mode === 'full' ? items.slice(-1) : items;
    panes = swLayout(state, state.w, h, shown);
    for (const pane of panes) {
      const html = pane.id === 'sidebar' && !pane.rail ? wsSidebar({ focus: `t${state.thread}`, nested: false }) : swPaneHtml(pane, ui, { thread: state.thread, text: pane.id === 'unit' ? noteOf(`t${state.thread}`) : undefined });
      // Full Screen fades in, as picked; in Side it comes from the right.
      seen.push(put(pane.id, swPaneClass(pane), swPaneStyle(pane), html, pane.id === 'unit' || pane.id === 'sidebar' || mode === 'full' ? '' : `left:${state.w}px;`));
    }
  }
  for (const el of body.querySelectorAll('[data-pane]')) if (!seen.includes(el.dataset.pane) && !el.dataset.gone) {
    el.dataset.gone = '1'; el.style.opacity = '0'; el.style.pointerEvents = 'none';
    setTimeout(() => el.dataset.gone && el.remove(), 200);
  }
}
function controls() {
  const size = state.w < SW_SMALL ? 'small' : 'wide', sets = state.mode === 'workspace' ? (!topBar() ? ['tabs'] : ['tabs', 'name', 'click']) : state.mode === 'side' ? [size] : [];
  $('#modes').innerHTML = SW_MODES.map(([id, , name], i) => `<button data-mode="${id}" class="${state.mode === id ? 'on' : ''}">${i + 1} ${name}</button>`).join('');
  $('#hint').textContent = HINTS[state.mode];
  $('#fitname').textContent = state.mode === 'side' ? (size === 'small' ? 'Small window:' : 'Wide window:') : '';
  $('#fits').innerHTML = sets.flatMap((set) => Object.entries(FITS[set]).map(([key, name]) => `<button data-set="${set}" data-fit="${key}" class="${state[set] === key ? 'on' : ''}">${name}</button>`)).join('');
  $('#out').textContent = `${state.w} px`; $('#width').value = state.w;
  $('#sizes').querySelectorAll('button').forEach((b) => b.classList.toggle('on', Number(b.dataset.w) === state.w));
  const open = state.mode === 'workspace' ? leaves().flatMap((l) => l.tabs) : state.open;
  $('#things').innerHTML = THINGS.map(([id, name]) => `<button data-id="${id}" class="${open.includes(id) ? 'on' : ''}">${name}</button>`).join('');
}

// Workspace: tabs and panes
// The tabs move between the top and the panes, and nothing open is lost.
function setTabs(kind) {
  const leaf = focused();
  if (kind === 'grouped' || kind === 'plain') {
    const rest = state.wtabs.filter((_, i) => i !== state.at).flatMap((t) => leaves(t.tree)).flatMap((l) => l.tabs).filter((id) => id !== 'empty');
    state.wtabs = [state.wtabs[state.at]]; state.at = 0; leaf.tabs.push(...rest);
  }
  if (kind === 'off') for (const tab of [...state.wtabs]) for (const l of leaves(tab.tree)) {
    const shown = shownOf(l);
    for (const id of l.tabs) if (id !== shown && id !== 'empty') state.wtabs.push({ tree: wsLeaf(id), focus: null });
    l.tabs = [shown]; l.active = 0;
  }
  state.tabs = kind;
}
function dropTab(i) {
  if (state.wtabs.length === 1) { state.wtabs = [{ tree: wsLeaf('empty'), focus: null }]; return; }
  state.wtabs.splice(i, 1);
  if (state.at > i || state.at >= state.wtabs.length) state.at = Math.max(0, state.at - 1);
}
function newTab(id, at = state.wtabs.length) { state.wtabs.splice(at, 0, { tree: wsLeaf(id), focus: null }); state.at = at; }
// Takes something out of where it is, in whichever tab, leaving you in the tab you're in.
function takeOut(id) {
  const from = find(id);
  if (!from) return;
  const mine = state.wtabs[state.at];
  state.at = from[2]; closeTab(from[0], from[1]);
  state.at = Math.max(0, state.wtabs.indexOf(mine));
}
function closeTab(leaf, index) {
  leaf.tabs.splice(index, 1);
  if (leaf.active > index || leaf.active >= leaf.tabs.length) leaf.active = Math.max(0, leaf.active - 1);
  if (leaf.tabs.length) return;
  const parentOf = (tree) => tree.tabs ? null : tree.kids.includes(leaf) ? tree : parentOf(tree.kids[0]) || parentOf(tree.kids[1]);
  const parent = parentOf(state.tree);
  if (!parent) { if (state.wtabs.length > 1) dropTab(state.at); else { leaf.tabs = ['empty']; leaf.active = 0; } return; }
  const other = parent.kids[parent.kids[0] === leaf ? 1 : 0];
  // The one beside it takes the room, keeping its own pane.
  if (state.tree === parent) state.tree = other;
  else { const above = (tree) => tree.tabs ? null : tree.kids.includes(parent) ? tree : above(tree.kids[0]) || above(tree.kids[1]); const up = above(state.tree); up.kids[up.kids.indexOf(parent)] = other; }
  state.focus = leaves(other)[0];
}
function split(leaf, to, id) {
  const made = wsLeaf(id), row = to === 'left' || to === 'right', first = to === 'left' || to === 'up';
  const node = (row ? wsRow : wsCol)(...(first ? [made, leaf] : [leaf, made]));
  if (state.tree === leaf) state.tree = node;
  else { const parentOf = (tree) => tree.tabs ? null : tree.kids.includes(leaf) ? tree : parentOf(tree.kids[0]) || parentOf(tree.kids[1]); const up = parentOf(state.tree); up.kids[up.kids.indexOf(leaf)] = node; }
  state.focus = made;
}
// Without tabs, what was there waits behind ‹.
function showIn(leaf, id) {
  const was = shownOf(leaf);
  leaf.back = [...(leaf.back || []), was].filter((x) => x !== 'empty' && x !== id);
  leaf.tabs[leaf.active] = id; state.focus = leaf;
}
function goBack(leaf) {
  let id = leaf.back.pop();
  while (id && find(id)) id = leaf.back.pop();
  if (id) leaf.tabs[leaf.active] = id;
}
const tabbed = (leaf) => state.tabs !== 'off' || leaf.tabs.length > 1;
function addTab(leaf, id, at = leaf.active + 1) {
  if (shownOf(leaf) === 'empty' && id !== 'empty') { leaf.tabs[leaf.active] = id; } else { leaf.tabs.splice(at, 0, id); leaf.active = at; }
  state.focus = leaf;
}
const find = (id) => { for (const [at, tab] of state.wtabs.entries()) for (const leaf of leaves(tab.tree)) { const i = leaf.tabs.indexOf(id); if (i >= 0) return [leaf, i, at]; } return null; };
// A click goes to the pane there is, or opens it where you are.
function openTab(id, beside = false) {
  const there = id === 'empty' ? null : find(id);
  if (there) { state.at = there[2]; there[0].active = there[1]; state.focus = there[0]; } else {
    const leaf = focused(), r = panes.find((p) => p.leaf === leaf);
    if (beside || (state.click === 'beside' && !tabbed(leaf) && shownOf(leaf) !== 'empty' && r?.w >= 840)) split(leaf, 'right', id);
    else if (state.click === 'tab' && topBar() && shownOf(leaf) !== 'empty') newTab(id, state.at + 1); else if (tabbed(leaf)) addTab(leaf, id); else showIn(leaf, id);
  }
}

const go = (id, beside) => {
  if (state.mode === 'workspace') openTab(id, beside);
  else if (/^t\d$/.test(id)) { state.thread = Number(id[1]); state.open = []; }
  else state.open = state.mode === 'full' ? [id] : [...state.open.filter((x) => x !== id), id];
  draw();
};
const setMode = (mode) => { if (mode === 'full') state.open = state.open.slice(-1); state.mode = mode; state.menu = false; draw(); };

$('#modes').onclick = (e) => { const b = e.target.closest('button'); if (b) setMode(b.dataset.mode); };
$('#fits').onclick = (e) => { const b = e.target.closest('button'); if (!b) return; if (b.dataset.set === 'tabs') setTabs(b.dataset.fit); else state[b.dataset.set] = b.dataset.fit; draw(); };
$('#sizes').onclick = (e) => { const b = e.target.closest('button'); if (b) { state.w = Number(b.dataset.w); draw(); } };
$('#things').onclick = (e) => { const b = e.target.closest('button'); if (!b) return; const id = b.dataset.id; if (state.mode !== 'workspace' && state.open.includes(id)) { state.open = state.open.filter((x) => x !== id); draw(); } else go(id); };
$('#reset').onclick = () => { const { mode, w } = state; Object.assign(state, fresh(), { mode, w }); draw(); };
$('#width').oninput = (e) => { stage.classList.add('drag'); state.w = Number(e.target.value); draw(); };
$('#width').onchange = () => stage.classList.remove('drag');

// A folded group hides tabs, so a tab says which one it is.
const indexOf = (tab) => tab.dataset.i ? Number(tab.dataset.i) : [...tab.parentElement.querySelectorAll('.sw-tab')].indexOf(tab);
let dragged = false;
stage.onclick = (e) => {
  if (dragged) return;
  const at = (q) => e.target.closest(q), beside = e.metaKey || e.ctrlKey, ws = state.mode === 'workspace';
  if (at('[data-modes]')) { state.menu = !state.menu; return draw(); }
  if (at('.menu')) { const rows = at('.menu').children, i = [...rows].findIndex((row) => row.contains(e.target)); return i >= 0 && setMode(SW_MODES[i][0]); }
  if (state.menu) { state.menu = false; return draw(); }
  if (at('.titlebar')) { if (/storefront|All projects/.test(e.target.textContent) && e.target.classList.contains('sm')) { state.project = !state.project; draw(); } return; }
  if (at('[data-face]')) { state.face = at('[data-face]').dataset.face; return draw(); }
  if (at('[data-card]')) { state.card = !state.card; return draw(); }
  if (at('.sw-back, [data-back]')) { state.open = []; return draw(); }
  if (at('[data-project]')) { state.project = true; return draw(); }
  if (at('[data-wnew]')) { newTab('empty'); return draw(); }
  if (at('[data-wtab]')) { const i = Number(at('[data-wtab]').dataset.wtab); if (at('.x')) dropTab(i); else state.at = i; return draw(); }
  if (at('[data-new]')) return go(at('[data-new]').dataset.new);
  if (at('[data-item]')) return go(at('[data-item]').dataset.item, beside);
  const el = at('[data-pane]'), leaf = ws && leaves().find((l) => keyOf(l) === el?.dataset.pane);
  if (leaf) state.focus = leaf;
  const act = leaf && at('[data-act]')?.dataset.act;
  if (act) {
    if (act === 'back') goBack(leaf); else if (act === 'zoom') state.zoom = state.zoom ? null : leaf; else if (act === 'close') closeTab(leaf, leaf.active); else { state.zoom = null; split(leaf, act, 'empty'); }
    return draw();
  }
  if (leaf && at('[data-fold]')) {
    const key = at('[data-fold]').dataset.fold, folded = leaf.folded || [];
    if (folded.includes(key)) leaf.folded = folded.filter((k) => k !== key);
    else { leaf.folded = [...folded, key]; if (wsGroupOf(shownOf(leaf)) === key) leaf.active = leaf.tabs.findIndex((id) => wsGroupOf(id) === key); }
    return draw();
  }
  const tab = at('.sw-tab'), end = at('.sw-end .ibtn');
  if (tab) {
    const i = indexOf(tab);
    if (leaf) {
      const key = wsGroupOf(leaf.tabs[i]);
      if (at('.x') && leaf.folded?.includes(key)) { for (const id of leaf.tabs.filter((x) => wsGroupOf(x) === key)) closeTab(leaf, leaf.tabs.indexOf(id)); return draw(); }
      if (at('.x')) closeTab(leaf, i); else leaf.active = i; return draw(); }
    const item = panes.find((p) => p.id === el.dataset.pane)?.items[i];
    if (item) { state.open = state.open.filter((x) => x !== item.id); if (!at('.x')) state.open.push(item.id); draw(); }
    return;
  }
  if (end) {
    const i = [...end.parentElement.children].indexOf(end);
    if (leaf) { if (i === 0) addTab(leaf, 'empty', leaf.tabs.length); if (i === 1) split(leaf, 'right', 'empty'); return draw(); }
    if (i === 1) return setMode('full');
    if (i === 2) { const gone = panes.find((p) => p.id === el.dataset.pane).items.map((item) => item.id); state.open = state.open.filter((id) => !gone.includes(id)); return draw(); }
    return;
  }
  if (at('.sw-file')) return go(/page/.test(at('.sw-file').textContent) ? 'page' : 'file', beside);
  const words = at('.sw-drow, .sw-steps > div, .pn-tree-row')?.textContent.trim() || '';
  if (/^Port the icon/.test(words)) return go('sub', beside);
  if (/^Review the pay/.test(words)) return go('sub2', beside);
  if (/^Changes/.test(words)) return go('changes', beside);
  if (/^Files/.test(words)) { if (ws) { state.face = 'files'; state.card = false; return draw(); } return go('file'); }
  if (/^pay\.ts/.test(words)) return go('file', beside);
  if (/^page\.tsx/.test(words)) return go('page', beside);
  if (leaf) draw();
};

// Dragging: a thread, a subthread or a tab; or a border between two panes.
const place = (e) => { const r = body.getBoundingClientRect(); return { x: (e.clientX - r.left) / scale, y: (e.clientY - r.top) / scale }; };
const inside = (p, r) => p.x >= r.x && p.x < r.x + r.w && p.y >= r.y && p.y < r.y + r.h;
const rectOf = (el) => { const r = el.getBoundingClientRect(), b = body.getBoundingClientRect(); return { x: (r.left - b.left) / scale, y: (r.top - b.top) / scale, w: r.width / scale, h: r.height / scale }; };
function target(id, e) {
  const p = place(e), isThread = ['thread', 'sub', 'chat'].includes(wsItems[id].kind);
  if (p.x < 0 || p.y < 0) return null;
  for (const el of isThread ? body.querySelectorAll('[data-pane]:not([data-gone]) .pn-composer') : []) {
    const r = rectOf(el);
    if (!inside(p, r)) continue;
    const pane = el.closest('[data-pane]').dataset.pane, leaf = leaves().find((l) => keyOf(l) === pane), to = state.mode === 'workspace' ? shownOf(leaf) : `t${state.thread}`;
    return to === id ? null : { verb: 'Mention', zone: r, do: () => { state.notes[to] = id; if (leaf) state.focus = leaf; } };
  }
  if (state.mode === 'side') {
    if (p.x < state.w - 200 || id === `t${state.thread}`) return null;
    const x = state.open.length ? panes.filter((q) => /^panel/.test(q.id)).pop().x : state.w - 420;
    return { verb: 'Open in Side', zone: { x, y: 0, w: state.w - x, h: height() - 34 }, do: () => { state.open = [...state.open.filter((x) => x !== id), id]; } };
  }
  if (state.mode !== 'workspace') return null;
  const there = find(id), take = () => takeOut(id);
  if (p.y < topBar() && p.x >= 270) {
    if (there && state.wtabs[there[2]].tree === there[0] && there[0].tabs.length === 1) return null;
    const tabs = [...body.querySelectorAll('[data-wtab]')].map(rectOf), at = tabs.filter((t) => t.x + t.w / 2 < p.x).length;
    return { verb: 'New Tab', zone: { x: at ? tabs[at - 1].x + tabs[at - 1].w - 1 : 270, y: 4, w: 2, h: topBar() - 8 }, do: () => { take(); newTab(id, at); } };
  }
  const r = panes.find((q) => inside(p, q));
  if (!r) return null;
  const alone = there && there[0] === r.leaf && r.leaf.tabs.length === 1;
  if (p.y < r.y + 40 && tabbed(r.leaf)) {
    const tabs = [...body.querySelectorAll(`[data-pane="${keyOf(r.leaf)}"] .sw-tab`)].map(rectOf);
    const before = tabs.filter((t) => t.x + t.w / 2 < p.x).length, x = before ? tabs[before - 1].x + tabs[before - 1].w + 1 : r.x + 6;
    const at = before ? indexOf(body.querySelectorAll(`[data-pane="${keyOf(r.leaf)}"] .sw-tab`)[before - 1]) + 1 : 0;
    return { verb: there ? 'Move Tab' : 'New Tab', zone: { x, y: r.y + 7, w: 2, h: 26 }, do: () => { const i = there?.[0] === r.leaf ? there[1] : -1; if (alone) return; if (i >= 0) { r.leaf.tabs.splice(i, 1); r.leaf.tabs.splice(i < at ? at - 1 : at, 0, id); r.leaf.active = r.leaf.tabs.indexOf(id); state.focus = r.leaf; } else { take(); r.leaf.tabs.splice(at, 0, id); r.leaf.active = at; state.focus = r.leaf; } } };
  }
  if (alone) return null;
  // Near an edge it splits there; Zed takes the nearest fifth.
  const far = { left: (p.x - r.x) / r.w, right: (r.x + r.w - p.x) / r.w, up: (p.y - r.y) / r.h, down: (r.y + r.h - p.y) / r.h };
  const [to, share] = Object.entries(far).sort((a, b) => a[1] - b[1])[0];
  if (share > .25) return there?.[0] === r.leaf ? null : tabbed(r.leaf) ? { verb: there ? 'Move Here' : 'New Tab', zone: r, do: () => { take(); addTab(r.leaf, id, r.leaf.tabs.length); } }
    : there?.[2] === state.at ? { verb: 'Swap', zone: r, do: () => { const mine = shownOf(r.leaf); there[0].tabs[there[1]] = mine; r.leaf.tabs[r.leaf.active] = id; state.focus = r.leaf; } }
    : { verb: 'Open Here', zone: r, do: () => { take(); showIn(r.leaf, id); } };
  const half = { left: { ...r, w: r.w / 2 }, right: { ...r, x: r.x + r.w / 2, w: r.w / 2 }, up: { ...r, h: r.h / 2 }, down: { ...r, y: r.y + r.h / 2, h: r.h / 2 } }[to];
  return { verb: `Split ${to[0].toUpperCase()}${to.slice(1)}`, zone: half, do: () => { if (there?.[0] === r.leaf) { r.leaf.tabs.splice(there[1], 1); r.leaf.active = Math.max(0, Math.min(r.leaf.active, r.leaf.tabs.length - 1)); } else take(); split(r.leaf, to, id); } };
}
let drag = null;
const zoneEl = document.createElement('div'); zoneEl.className = 'ws-zone';
function mark(over) {
  if (over) { const z = over.zone; zoneEl.style.cssText = `left:${z.x}px;top:${z.y}px;width:${z.w}px;height:${z.h}px;${over.verb === 'Mention' ? 'border-radius:12px' : z.w < 4 ? 'background:var(--ac);box-shadow:none' : ''}`; if (!zoneEl.isConnected) body.append(zoneEl); } else zoneEl.remove();
}
function endDrag(e, cancelled = false) {
  if (!drag) return;
  const done = drag; drag = null;
  document.body.classList.remove('grabbing'); stage.classList.remove('drag'); mark(null);
  if (!done.on || done.edge) return;
  dragged = true; setTimeout(() => { dragged = false; });
  if (done.over && !cancelled) { held.hidden = true; done.over.do(); return draw(); }
  // Nothing took it: back to where it was picked up.
  held.classList.add('home'); held.style.transform = `translate(${done.x}px,${done.y}px)`;
  setTimeout(() => { held.hidden = true; held.classList.remove('home'); }, 190);
}
stage.addEventListener('pointerdown', (e) => {
  if (e.button || e.target.closest('.x')) return;
  const edge = e.target.closest('.ws-edge');
  if (edge) { drag = { edge: edges[Number(edge.dataset.pane.slice(4))], on: true }; stage.classList.add('drag'); return e.preventDefault(); }
  const row = e.target.closest('[data-item]'), tab = state.mode === 'workspace' && !e.target.closest('[data-wtab]') && e.target.closest('.sw-tab'), head = state.mode === 'workspace' && !e.target.closest('.ibtn') && e.target.closest('.ws-ph');
  let id = row?.closest('[data-pane=sidebar]') && row.dataset.item;
  if (tab) { const leaf = leaves().find((l) => keyOf(l) === tab.closest('[data-pane]').dataset.pane); id = leaf.tabs[indexOf(tab)]; if (id === 'empty') id = null; }
  if (head) { id = shownOf(leaves().find((l) => keyOf(l) === head.closest('[data-pane]').dataset.pane)); if (id === 'empty') id = null; }
  if (id) drag = { id, x: e.clientX, y: e.clientY, on: false };
});
addEventListener('pointermove', (e) => {
  if (!drag) return;
  if (drag.edge) { const p = place(e), g = drag.edge, at = ((g.row ? p.x : p.y) - g.from) / g.size, least = Math.min(.45, (g.row ? 320 : 160) / g.size); g.tree.at = Math.max(least, Math.min(1 - least, at)); const { tree } = g; draw(); drag.edge = edges.find((x) => x.tree === tree) || g; return; }
  if (!drag.on && Math.hypot(e.clientX - drag.x, e.clientY - drag.y) < 5) return;
  drag.on = true; document.body.classList.add('grabbing');
  drag.over = target(drag.id, e); mark(drag.over);
  held.hidden = false; held.classList.remove('home');
  const item = wsItems[drag.id];
  held.innerHTML = `<div class="sg-chip">${swIcon(item)}<span class="trunc">${item.title}</span>${drag.over ? `<span class="sg-verb">${drag.over.verb}</span>` : ''}</div>`;
  held.style.transform = `translate(${Math.min(e.clientX + 14, innerWidth - held.offsetWidth - 8)}px,${Math.min(e.clientY + 14, innerHeight - 44)}px)`;
});
addEventListener('pointerup', (e) => endDrag(e));
addEventListener('pointercancel', (e) => endDrag(e, true));
addEventListener('keydown', (e) => {
  if (e.key === 'Escape') { if (drag) return endDrag(e, true); state.card = false; state.menu = false; state.zoom = null; if (state.mode !== 'workspace') state.open = []; return draw(); }
  if (e.metaKey || e.ctrlKey || e.altKey || e.target.id === 'width') return;
  const mode = SW_MODES[Number(e.key) - 1];
  if (mode) return setMode(mode[0]);
  if (e.key === 'ArrowLeft') state.w = Math.max(1200, state.w - 100); else if (e.key === 'ArrowRight') state.w = Math.min(3440, state.w + 100); else return;
  draw();
});
addEventListener('resize', draw);
if (start.get('tabs')) setTabs(start.get('tabs'));
draw();
