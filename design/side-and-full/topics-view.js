// Topics 1 to 4: the bar over what's open, what full view is, how you switch, and where the
// details go once something is open.

const SF_ITEMS = [sfDetails, sfPort, sfPay];
const sfBarSheet = (ui) => frame(`<div class="col" style="width:100%;gap:18px;background:var(--panel);padding:14px 0">
  ${[['One subthread, side', [sfPort], 0, false], ['A file beside it, side', [sfPort, sfPay], 1, false], ['Full', [sfPort, sfPay], 0, true]].map(([label, items, active, full]) => `<div><div class="xs mu" style="padding:0 12px 5px">${label}</div><div style="border:1px solid var(--b);border-width:1px 0;background:var(--ed)">${ui.bar(items, active, { full, back: false })}</div></div>`).join('')}
</div>`, { w: 560, h: 330 });

TOPICS.push({
  id: 'bar', section: 'Side and full', title: 'The bar over what’s open', component: true, size: 'medium', rec: 'A',
  ask: 'Every screen after this one is drawn with your pick.',
  now: 'A tab bar with up to six buttons at its right (+, Split Right, Split Down, Zoom, Full Screen, Hide). A subthread has nothing under it: no state, no time, no Stop, no way to the main view. A file has a toolbar that starts with its path from the disk’s root.',
  nowImg: 'img/now-subthread-1440.png',
  issues: ['A subthread’s tab doesn’t say if it’s working, done, failed or waiting for you.', 'With two tabs at a laptop’s width, the selected tab’s × slides under the +.', 'The first tab’s icon is cut off at its left.', 'Two of the six buttons split the panel, which there’s no room for below about 1,900 px.'],
  options: [
    { key: 'A', name: 'Tabs, and one line about it', from: 't3code’s right panel tabs; Zed’s subagent title bar',
      desc: 'Tabs stay. At their right only Side | Full and ×. Under them one line about what’s open: a subthread’s state, time, model and Stop; a file’s path and tools. Splitting moves to a tab’s right-click menu and dragging.',
      good: 'You can always tell what you’re looking at and what it’s doing.', cost: 'A second line, 32 px.',
      ui: { bar: (items, active, { full = false, back = full } = {}) => `${sfTabs(items, active, `${sfSeg(full)}${ibtn('x')}`, back)}${items[active].kind === 'details' ? '' : sfLine(sfInfo(items[active]))}` },
      mock: sfBarSheet },
    { key: 'B', name: 'One line; tabs from the second', from: 'new; browsers that hide a lone tab',
      desc: 'With one thing open the bar is its title and state on a single line. Tabs come only once a second thing is open.',
      good: 'The least chrome for the usual case, one subthread or one file.', cost: 'The bar changes height as the second tab comes.',
      ui: { bar: (items, active, { full = false, back = full } = {}) => items.length > 1 ? `${sfTabs(items, active, `${sfSeg(full)}${ibtn('x')}`, back)}${items[active].kind === 'details' ? '' : sfLine(sfInfo(items[active]))}` : sfLine(`${back ? sfBack : ''}${sfIcon(items[0])}<span class="b5 trunc" style="font-size:13px">${items[0].title}</span>${sfInfo(items[0], { inline: true })}${sfSeg(full)}${ibtn('x')}`, 36) },
      mock: sfBarSheet },
    { key: 'C', name: 'A title that’s a menu', from: 't3code’s thread title menu; agentZ’s breadcrumb',
      desc: 'No tabs. The title opens a menu of everything open, with states, and ‹ › step through them.',
      good: 'Nothing to manage and no truncated tabs.', cost: 'What else is open is one click away, not in sight.',
      ui: { bar: (items, active, { full = false, back = full } = {}) => { const item = items[active]; return sfLine(`${back ? `${sfBack}<span class="ph">/</span>` : ''}${ibtn('chev-left', 'sm')}${ibtn('chev-right', 'sm')}${sfIcon(item)}<span class="b5 trunc" style="font-size:13px">${item.title}</span>${ic('chev-down', 'xs mu')}<span class="xs ph">${items.length > 1 ? `${active + 1} of ${items.length}` : ''}</span>${sfInfo(item, { inline: true })}${sfSeg(full)}${ibtn('x')}`, 36); } },
      mock: sfBarSheet },
    { key: 'D', name: 'Today’s, tidied', from: 'agentZ today',
      desc: 'The tab bar and its buttons as they are, with the cut-off icon and the hidden × fixed.',
      good: 'Nothing to learn again.', cost: 'Still says nothing about a subthread.',
      ui: { bar: (items, active, { full = false, back = full } = {}) => `${sfTabs(items, active, `${ibtn('split')}${ibtn('split-v')}${ibtn(full ? 'shrink' : 'expand')}${ibtn('x')}`, back)}${items[active].kind === 'file' ? sfLine(sfInfo(items[active])) : ''}` },
      mock: sfBarSheet },
  ],
});

const sfFullBody = sfConversation({ item: sfPort });
TOPICS.push({
  id: 'full', section: 'Side and full', title: 'What full view is', size: 'wide', rec: 'A',
  ask: 'The same for everything that opens: a subthread, a side chat, a file, Changes, a terminal.',
  now: 'Two different things. A tab’s ⤢ stretches the panel over the thread, with no way back in sight but the same small icon. ⌘-click (or a setting) opens a subthread in the main view instead, under a breadcrumb, and leaves the panel. Files have only the first.',
  nowImg: 'img/now-file-full.png',
  issues: ['Two kinds of full that look and behave differently.', 'In full screen nothing says which thread you came from.'],
  options: [
    { key: 'A', name: 'It grows over the thread', from: 't3code’s maximized right panel; Notion’s side peek and full page',
      desc: 'Side | Full switches the same tab in place, scroll and draft kept. In Full, “‹ Checkout page…” leads the bar and goes back, as Escape does. The main-view way goes: this is it.',
      good: 'One idea for everything, and one key to flip it.', cost: 'The parent’s conversation is hidden while it’s full.',
      mock: (ui) => sfWin(sfSide() + sfFull(`${ui.bar([sfPort, sfPay], 0, { full: true })}${sfFullBody}`)) },
    { key: 'B', name: 'A sheet over the window', from: 'agentZ’s Settings and Usage; Notion’s center peek',
      desc: 'Full opens a sheet almost the window’s size, with everything dimmed behind it. Escape, × or a click outside closes it.',
      good: 'Clearly temporary: read the file, close it, and you’re where you were.', cost: 'Can’t switch threads in the sidebar while it’s open; poor for a long talk with a subthread.',
      mock: (ui) => sfWin(sfSide() + sfThread(), `<div class="sf-scrim"></div><div class="sf-sheet">${ui.bar([sfPort, sfPay], 0, { full: true, back: false })}${sfFullBody}</div>`) },
    { key: 'C', name: 'Three sizes: side, half, full', from: 'macOS window tiling; new',
      desc: 'The switch gets a middle step, half the space each, for reading code beside the talk. Shown: half.',
      good: 'Code gets 580 px without losing the thread.', cost: 'One more state; dragging the edge does the same.',
      mock: (ui) => sfWin(sfSide() + sfThread() + sfColumn(`${ui.bar([sfPay], 0, {}).replace(sfSeg(false), pnSeg(['Side', 'Half', 'Full'], 1))}${sfBody(sfPay)}`, 590)) },
    { key: 'D', name: 'Full is the main view', from: 'agentZ’s ⌘-click today; t3code’s Open in main view',
      desc: 'Full moves it into the main view with the breadcrumb, and it leaves the panel. Side brings it back beside its parent. A file gets a main view too.',
      good: 'It’s a real place: details, header and shortcuts work as in any thread.', cost: 'The other tabs aren’t with it; a file as a main view is new.',
      mock: () => sfWin(sfSide() + pnThread({ panelOn: false, crumbs: ['Checkout page with pay button', 'Port the icon picker', 'Subthread'], conv: 'sub' })) },
  ],
});

TOPICS.push({
  id: 'switch', section: 'Side and full', title: 'Switching between side and full', size: 'medium', type: 'multi', rec: 'ABCD',
  ask: 'Pick any.',
  now: 'The ⤢ icon in the tab bar. No shortcut. ⌘-click a subthread’s row for the other kind of full.',
  options: [
    { key: 'A', name: 'A shortcut, and Escape back', from: 't3code’s rightPanel.toggleMaximized',
      desc: '⇧⌘↩ (Ctrl-Shift-Enter) flips the open tab. Escape in Full goes back to Side, never stopping a turn.', good: 'The fastest way.', cost: 'One more shortcut.',
      mock: (ui) => sfCrop(`${ui.bar([sfPort], 0, { full: true })}<div class="col grow" style="align-items:center;justify-content:center;gap:12px">${keycap('⇧ ⌘ ↩')}<span class="sm mu">Side ⇄ Full</span>${keycap('esc')}<span class="sm mu">Back to Side</span></div>`, 460, 260) },
    { key: 'B', name: 'Double-click its tab', from: 'macOS title bars; new',
      desc: 'A double-click on the tab, or on the bar, flips it.', good: 'No aiming at a small button.', cost: 'Hidden until you know it.',
      mock: (ui) => sfCrop(`${ui.bar([sfPort, sfPay], 1, {})}${sfBody(sfPay, { to: 9 })}${pnCursor('pointer', { left: 210, top: 16 })}<span class="overlay-note" style="left:300px;top:130px">Double-click</span>`, 460, 260) },
    { key: 'C', name: 'Each kind remembers its size', from: 'new',
      desc: 'Files you last read in Full open in Full; subthreads you last had at the side open at the side. On this device.', good: 'After a day it does what you want without a setting.', cost: 'Replaces “Where they open” in Settings; a click’s result depends on last time.',
      mock: () => sfCrop(`<div class="col" style="padding:14px;gap:6px;font-size:13px">${[['Subthreads', 0], ['Side chats', 0], ['Files', 1], ['Changes', 1]].map(([name, on]) => `<div class="row" style="height:36px;border-bottom:1px solid var(--bv)"><span class="grow">${name}</span><span class="xs ph" style="margin-right:10px">last opened</span>${pnSeg(['Side', 'Full'], on)}</div>`).join('')}</div>`, 460, 200) },
    { key: 'D', name: '⌘-click opens in the other', from: 'agentZ today, for subthreads',
      desc: 'On a subthread’s row, a file link or a file in the tree: a click opens it at its usual size, ⌘-click in the other.', good: 'Already there for subthreads; files join.', cost: 'None worth naming.',
      mock: () => sfCrop(`<div style="padding:16px" class="pn-md"><p>I moved the request into <span style="color:var(--ac)">src/lib/pay.ts</span> and the button only calls it.</p></div>${pnCursor('pointer', { left: 236, top: 28 })}<span class="overlay-note" style="left:60px;top:76px">⌘-click: open in Full</span>`, 460, 130) },
    { key: 'E', name: 'Drag the edge to snap', from: 'Zed’s docks; window snapping',
      desc: 'Dragging the panel’s left edge past two thirds of the width snaps it to Full; dragging back leaves it.', good: 'One gesture for every width.', cost: 'Easy to do by accident.',
      mock: (ui) => sfCrop(`<div class="row grow" style="align-items:stretch"><div style="width:120px;background:rgba(116,173,232,.12);border-right:2px solid var(--ac)"></div><div class="col grow">${ui.bar([sfPay], 0, {})}${sfBody(sfPay, { to: 8 })}</div></div>${pnCursor('ew', { left: 112, top: 110 })}`, 460, 240) },
  ],
});

const sfStrip = (on) => `<div class="sf-strip">${[['list', 'Details'], ['file-diff', 'Changes'], ['folder', 'Files'], ['subagent', 'Subthreads'], ['terminal', 'Terminal']].map(([icon, name]) => `<span class="ibtn ${name === on ? 'on' : ''}">${ic(icon, 'sm')}${name === 'Subthreads' ? '<span class="sf-badge">1</span>' : ''}</span>`).join('')}</div>`;
TOPICS.push({
  id: 'columns', section: 'Side and full', title: 'The details, once something’s open', size: 'wide', rec: 'A',
  ask: 'A laptop’s window is 1,440 px. Sidebar, thread, details and panel don’t fit in it side by side.',
  now: 'At 1,440 px the details panel disappears the moment a subthread opens, and with it the list you clicked in, Files, Changes and Commit. At 1,600 px it stays but jumps 470 px to the left, so the next click lands on something else.',
  nowImg: 'img/now-subthread-1440.png',
  issues: ['Opening a second subthread or a file takes finding the details button first.', 'The floating card then covers the conversation.', 'What you clicked moves from under the pointer.'],
  options: [
    { key: 'A', name: 'Details is the first tab', from: 't3code’s one right panel; new',
      desc: 'One column at the right, never two. Details is its first tab, only an icon, and can’t be closed; what you open comes after it. On a wide window you can drag Details out beside, as any tab.',
      good: 'Nothing disappears or jumps, and the thread keeps 720 px.', cost: 'Details and a subthread aren’t in sight together on a laptop; one click apart.',
      mock: (ui) => sfWin(sfSide() + sfThread() + sfColumn(`${ui.bar(SF_ITEMS, 1, {})}${sfConversation({ item: sfPort })}`, 460)) },
    { key: 'B', name: 'A strip of icons', from: 'VS Code’s activity bar; JetBrains’ tool window stripes',
      desc: 'A 44 px strip stays at the window’s right edge: Details, Changes, Files, Subthreads (with how many need you), Terminal. A click shows that in the column beside it.',
      good: 'Everything is always one click away, in the same place.', cost: '44 px always taken, and icons to learn.',
      mock: (ui) => sfWin(sfSide() + sfThread() + sfColumn(`${ui.bar([sfPort, sfPay], 0, {})}${sfConversation({ item: sfPort })}`, 440) + sfStrip('Subthreads')) },
    { key: 'C', name: 'Details stay put at the edge', from: 'new; the order your Panels round had, turned around',
      desc: 'Details keep the window’s right edge and what you open comes between them and the thread. On a laptop the sidebar folds away to make the room.',
      good: 'The list never moves, so you can click down it.', cost: 'Folds your sidebar on a laptop; four columns when it’s back.',
      mock: (ui) => sfWin(sfThread() + sfColumn(`${ui.bar([sfPort, sfPay], 0, {})}${sfConversation({ item: sfPort })}`, 440) + pnAgent(sfDetailsBody({ open: sfPort }), { w: 280 })) },
    { key: 'D', name: 'Details fold into the thread’s header', from: 't3code’s details popover',
      desc: 'While something is open, the header carries the details as chips: branch, changes, subthreads. Each opens its part as a menu.',
      good: 'The room goes to the two conversations.', cost: 'The header gets busy, and usage and load are out of sight.',
      mock: (ui) => sfWin(sfSide() + sfThread({ over: `<div class="row g2" style="position:absolute;right:70px;top:7px;background:var(--title);padding-left:8px"><span class="chip">${ic('branch', 'xs')}main</span><span class="chip"><span class="okc">+266</span><span class="delc">−5</span></span><span class="chip" style="color:var(--warn)">${ic('subagent', 'xs')}4 · 1 needs you</span></div>` }) + sfColumn(`${ui.bar([sfPort, sfPay], 0, {})}${sfConversation({ item: sfPort })}`, 460)) },
  ],
});
