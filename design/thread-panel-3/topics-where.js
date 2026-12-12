// Topics 1 and 2: where arranging happens, and how the sortable list's rows look.

const P3_NOW = 'A right-click anywhere in the panel opens Zed’s context menu at the pointer, “Choose what to show” (t3code’s <code>ThreadDetailsItemsMenu</code>): the header “Show in thread details”, a check for each of the ten blocks (Machine and folder, Open in editor, Branch, Commit, Changes, Servers, Lineage, Chats, Usage limits, Machine load), a line, and Reset to default, dimmed while nothing differs from the default. A click toggles one block and closes the menu. Order is set only in the panel: a block’s grip shows in its section’s 10 px gutter on hover, and its first row’s icon drags it too; an accent line shows where it lands. Top or foot isn’t a choice: Usage limits and Machine load sit in the foot only while they end the order; dragged above another block, they join the rows above and scroll with them.';

// Today's menu: the checklist at the pointer.
const p3NowMenu = () => p3Menu(p3Lbl('Show in thread details') + [...P3_TOP, ...P3_BOTTOM].map((id) => p3Toggle(id)).join('') + p3Sep() + p3Entry('Reset to default', { dis: true }), { left: 396, top: 150, w: 220 });

// The list as the recommended picks draw it: Top and Bottom, grip, check, icon, name.
const p3List = ({ top = P3_TOP, bottom = P3_BOTTOM, per = {}, hidden = [], slot = false } = {}) => {
  const opts = (id) => ({ shown: !hidden.includes(id), ...(per[id] || {}) });
  return p3Lbl('Top') + top.map((id) => p3Item(id, opts(id))).join('') + p3Lbl('Bottom') + (bottom.length ? bottom.map((id) => p3Item(id, opts(id))).join('') : slot ? p3Slot() : '');
};

TOPICS.push({
  id: 'where', section: 'Arranging', title: 'Where arranging happens',
  size: 'wide', rec: 'A',
  now: P3_NOW,
  nowImg: 'img/now-menu.png',
  issues: ['The menu only shows and hides; ordering is a hover grip in the panel, and whether a block sits at the top or pinned to the foot follows from the order rather than being chosen.'],
  options: [
    { key: 'A', name: 'The right-click menu is the sortable list', from: 'new, on Zed’s ContextMenu and t3code’s checklist',
      desc: 'The same right-click opens the same menu at the pointer, now laid out as the panel is: a “Top” header with its blocks, a “Bottom” header with the foot’s, each row with a grip (on hover), its check, its icon and its name, then Reset to default. Dragging a row moves the block; a click on a row toggles it. The menu stays open while you arrange, and closes on Escape or a click outside, as Zed’s menus do.',
      good: 'Exactly where the user looks for it, and one place for showing, ordering and Top or Bottom; nothing new to find.',
      cost: 'A menu that doesn’t close on a click and takes drags is unusual; 10 rows plus two headers make it about 350 px tall.',
      mock: () => p3Scene(p3Panel(), p3Menu(p3List({ per: { branch: { hl: true } } }) + p3Sep() + p3Entry('Reset to default', { dis: true }), { left: 396, top: 120, w: 236 })) },
    { key: 'B', name: 'A menu item opens an Arrange Panel popover', from: 'macOS’s “Customize Toolbar…” menu item',
      desc: 'The right-click menu keeps the checklist and gains “Arrange Panel…” above Reset to default. It opens a popover beside the panel’s left edge, titled “Arrange Panel” with Done, holding the sortable list (Top and Bottom, grips, checks). Done, Escape or a click outside closes it.',
      good: 'The quick checklist stays a click away; arranging gets a surface made for dragging.',
      cost: 'Two places that show and hide blocks; one more click to reorder.',
      mock: () => p3Scene(p3Panel(), `<div class="pop" style="left:110px;top:60px;width:244px;padding:4px"><div class="row" style="height:30px;padding:0 4px 0 8px;font-size:13px;font-weight:600"><span class="grow">Arrange Panel</span><span class="row" style="height:22px;padding:0 9px;border-radius:5px;background:var(--sel);font-weight:500;font-size:12px">Done</span></div><div class="menu" style="position:static;border:0;box-shadow:none;padding:0;min-width:0">${p3List()}${p3Sep()}${p3Entry('Reset to default', { dis: true })}</div></div>${note('Right-click › Arrange Panel…', 'left:110px;top:44px')}`) },
    { key: 'C', name: 'Arrange in place', from: 'macOS’s toolbar customization (edit where it lives), new for a panel',
      desc: 'Right-click › “Arrange Panel” turns the panel itself into its editor: every block shows its grip and an eye at its right, hidden blocks come back dimmed in place, and a labeled rule, “Bottom”, splits the parts. A bar at the panel’s top says “Arranging” with Reset and Done.',
      good: 'You arrange the real blocks at their real size, so there’s no list to map onto the panel.',
      cost: 'A mode: the panel’s rows don’t work while it’s on; the lineage’s long rows make the drags long.',
      mock: () => p3Scene(p3InPlace()) },
    { key: 'D', name: 'A list in Settings › Appearance', from: 't3code’s Settings row (ThreadDetailsItemsRow) and agentZ’s Settings › Agents › Models list',
      desc: 'Settings › Appearance gets a “Thread panel” section: the sortable list with Top and Bottom, each row a grip, the block’s icon, its name and a switch, and a reset at the section’s heading. The right-click menu keeps its checklist and adds “Arrange in Settings…”.',
      good: 'The roomiest place, beside the app’s other lists that sort the same way (Models).',
      cost: 'Far from the panel: you can’t see the result while arranging, and it’s the opposite of what the user asked for.',
      mock: () => p3Settings() },
    { key: 'E', name: 'Keep today’s checklist', from: 't3code (today’s)',
      desc: 'The menu stays a checklist; ordering stays in the panel’s grips, and Top or Bottom keeps following the order.',
      good: 'Nothing to build.',
      cost: 'Doesn’t answer the ask.',
      mock: () => p3Scene(p3Panel(), p3NowMenu()) },
  ],
});

// C: the panel as its own editor. Each block keeps its real content, boxed, with a grip and an eye.
function p3InPlace() {
  const box = (id, { hidden = false } = {}) => `<div style="position:relative;margin:3px 0;border:1px solid var(--bv);border-radius:8px;${hidden ? 'opacity:.4' : ''}"><span style="position:absolute;left:-11px;top:9px;color:var(--mu)">${ic('grip', 'xs')}</span><span style="position:absolute;right:6px;top:8px;color:var(--mu)">${ic(hidden ? 'eye-off' : 'eye', 'sm')}</span><div style="padding-right:20px">${P3_DRAW[id]()}</div></div>`;
  const short = { lineage: () => p3Heading('Lineage · 3 running') + p3Sub('Subthread instructions for agents', '4m'), chats: P3_DRAW.chats };
  const drawShort = (id) => (short[id] ? `<div style="position:relative;margin:3px 0;border:1px solid var(--bv);border-radius:8px"><span style="position:absolute;left:-11px;top:6px;color:var(--mu)">${ic('grip', 'xs')}</span><span style="position:absolute;right:6px;top:5px;color:var(--mu)">${ic('eye', 'sm')}</span><div style="padding-right:20px">${short[id]()}</div></div>` : box(id, { hidden: id === 'servers' }));
  return `<div class="col none" style="width:280px;height:100%;background:var(--panel);border-left:1px solid var(--b)">
    <div class="row" style="height:32px;flex:none;padding:0 6px 0 12px;gap:6px;border-bottom:1px solid var(--b);font-size:12px"><span class="grow" style="color:var(--mu)">Arranging</span><span style="color:var(--ph);padding:0 6px">Reset</span><span class="row" style="height:22px;padding:0 9px;border-radius:5px;background:var(--ac);color:#fff">Done</span></div>
    <div class="grow" style="overflow:hidden;padding:4px 10px 4px 14px">${P3_TOP.map(drawShort).join('')}</div>
    <div class="row" style="height:20px;gap:6px;padding:0 10px;font-size:11px;color:var(--ph)"><span style="height:1px;width:10px;background:var(--b)"></span>Bottom<span class="grow" style="height:1px;background:var(--b)"></span></div>
    <div class="none" style="padding:0 10px 6px 14px">${P3_BOTTOM.map((id) => box(id)).join('')}</div></div>`;
}

// D: Settings › Appearance with a Thread panel section.
function p3Settings() {
  const nav = ['General', 'Appearance', 'Agents', 'Machines'].map((n) => `<div class="row" style="height:28px;padding:0 10px;border-radius:6px;font-size:13px;${n === 'Appearance' ? 'background:var(--sel)' : 'color:var(--mu)'}">${n}</div>`).join('');
  const list = `<div class="menu" style="position:static;box-shadow:none;width:100%">${p3Lbl('Top') + P3_TOP.map((id) => p3Item(id, { kind: 'switch', grip: 'always', shown: id !== 'servers' })).join('') + p3Lbl('Bottom') + P3_BOTTOM.map((id) => p3Item(id, { kind: 'switch', grip: 'always' })).join('')}</div>`;
  return frame(`<div class="row" style="height:100%;align-items:stretch"><div class="col none" style="width:180px;padding:12px 8px;gap:2px;background:var(--panel);border-right:1px solid var(--b)">${nav}</div>
    <div class="grow" style="padding:22px 28px;overflow:hidden"><div style="font-size:20px;margin-bottom:16px">Appearance</div>
    <div class="row" style="margin-bottom:4px"><span class="grow" style="font-weight:600;font-size:14px">Thread panel</span><span class="sm" style="color:var(--ph)">${ic('restart', 'xs')} Reset</span></div>
    <div class="sm" style="color:var(--mu);margin-bottom:10px">What the panel at a thread’s right shows, top to bottom. Right-click the panel for the same list.</div>
    <div style="width:360px">${list}</div></div></div>`, { w: 720, h: 560 });
}

TOPICS.push({
  id: 'list', section: 'Arranging', title: 'The sortable list',
  size: 'medium', rec: 'A',
  now: 'The menu’s rows are Zed’s toggleable entries: a check at the start and the block’s name, no icon, no grip. In the panel, a dragged block leaves a 40% copy where it was, a raised row with its grip and name follows the pointer, and a 2 px accent line marks where it lands (below the target when it moves down, above when it moves up).',
  nowImg: 'img/now-menu.png',
  options: [
    { key: 'A', name: 'Zed’s check rows with a grip; hidden rows dimmed in place', from: 'Zed’s ContextMenu toggles, the panel’s own drag',
      desc: 'Each row: a grip that shows while the row is hovered, the check (blank when hidden), the block’s icon, its name. A hidden block keeps its place, its name and icon dimmed. A drag works as the panel’s does: the row fades to 40%, a raised copy follows the pointer, and the accent line marks where it lands.',
      good: 'Looks like the menu it was and drags like the panel already does; a hidden block can still be moved.',
      cost: 'Grips hidden until hover: you discover the drag by hovering.',
      mock: () => p3Alone(p3Menu(p3List({ hidden: ['servers'], per: { commit: { faded: true }, lineage: { line: 'below' }, changes: { hl: true } } }), { left: 30, top: 14 }) + p3Lifted('commit', { left: 120, top: 226, w: 170 }), { h: 400 }) },
    { key: 'B', name: 'Grip, icon, name and a switch; hidden blocks in a Hidden group', from: 'agentZ’s Settings › Agents › Models (t3code’s model list)',
      desc: 'Each row: an always-shown grip, the icon, the name and a switch at the right. Switching a block off moves it to a “Hidden” group at the list’s end; switching it on puts it back at the end of the part it came from.',
      good: 'The same rows as the app’s other sortable list; the Top and Bottom parts list only what shows.',
      cost: 'Three groups in a menu; a hidden block loses its place.',
      mock: () => p3Alone(p3Menu(p3Lbl('Top') + p3Items(P3_TOP.filter((id) => id !== 'servers'), { kind: 'switch', grip: 'always' }, { open_in: { line: 'below' } }) + p3Lbl('Bottom') + p3Items(P3_BOTTOM, { kind: 'switch', grip: 'always' }) + p3Lbl('Hidden') + p3Item('servers', { kind: 'switch', grip: 'always', shown: false }), { left: 26, top: 14, w: 248 }), { h: 420 }) },
    { key: 'C', name: 'An eye at the right; grips always shown', from: 'new (layer lists in design tools)',
      desc: 'Each row: an always-shown grip, the icon, the name, and an eye at the right that hides it (crossed out when hidden). Hidden rows stay in place, dimmed.',
      good: 'The toggle reads as show or hide, not as a selection; every row says it can be dragged.',
      cost: 'Not how Zed’s menus mark a choice; the grips add a column of dots.',
      mock: () => p3Alone(p3Menu(p3Lbl('Top') + p3Items(P3_TOP, { kind: 'eye', grip: 'always' }, { servers: { shown: false }, chats: { line: 'above' } }) + p3Lbl('Bottom') + p3Items(P3_BOTTOM, { kind: 'eye', grip: 'always' }), { left: 30, top: 14 }), { h: 400 }) },
    { key: 'D', name: 'A’s rows, and the others make room', from: 't3code’s right panel tabs (dnd-kit sortable)',
      desc: 'A’s rows, but a drag lifts the row with a shadow and the rows below slide apart to open a gap where it will land, instead of the accent line.',
      good: 'The gap shows the result before you let go.',
      cost: 'Rows move under the pointer while dragging; the panel’s own drag still uses the line, so the two differ.',
      mock: () => p3Alone(p3Menu(p3Lbl('Top') + p3Items(['machine', 'open_in', 'branch', 'changes', 'servers'], {}, {}) + '<div style="height:26px"></div>' + p3Items(['lineage', 'chats']) + p3Lbl('Bottom') + p3Items(P3_BOTTOM), { left: 30, top: 14 }) + p3Lifted('commit', { left: 40, top: 168 }), { h: 400 }) },
  ],
});
