// The three modes, and Workspace: a global workspace of panes, tabs only where you want them, from the user's words of
// December 22, 2026.
const wsTwoPanes = () => wsRow(wsLeaf('t0'), wsCol(wsLeaf('file'), wsLeaf('term'), .58), .52);
const wsBarOnly = (extra, menu = '', note = '') => () => frame(`<div class="col" style="width:100%;height:100%;background:var(--ed);position:relative">${swTitlebar(extra)}${menu}${note ? `<div class="sm mu" style="position:absolute;left:24px;bottom:18px;line-height:19px;max-width:560px">${note}</div>` : ''}</div>`, { w: 980, h: 250 });
TOPICS.push({
  id: 'modes', section: 'The three modes', title: 'Three modes, and the Workspaces tab', size: 'medium', rec: 'A',
  ask: 'As you said, Workspaces already has tabs, splits and dragging. The Workspace mode is built from it, not beside it. So where does each one live?',
  now: 'Threads and Workspaces at the top. Workspaces has its own sidebar, terminals and threads in panes, and saved layouts.',
  options: [
    { key: 'A', name: 'One switch with the three', from: 'Finder’s view buttons', desc: 'Threads | Workspaces becomes Full Screen | Side | Workspace. The Workspaces tab turns into the Workspace mode and keeps its splits, dragging, terminals and saved layouts; your workspaces are in the menu at the left. The same threads are in the sidebar in all three.', good: 'One place for everything, and you always see which mode you’re in.', cost: 'The Workspaces tab as it is today goes away.', mock: wsBarOnly(swModes('workspace'), '', 'Workspaces’ list of agents isn’t needed any more: the sidebar has every thread with its state.') },
    { key: 'B', name: 'Workspaces is the third mode', from: 'agentZ today', desc: 'Threads | Workspaces stays. Threads gets a small button for Full Screen or Side. Workspaces gets tabs in its panes, and your threads in its sidebar.', good: 'The top of the window stays as you know it.', cost: 'The three modes sit in two places.', mock: wsBarOnly(wsOldTabs(0, `<span class="ibtn on" style="margin-left:6px">${ic('panel-right', 'sm')}</span>`), wsMenu([['full', 'Full Screen', '⌥1'], ['side', 'Side', '⌥2', 1]], 14)) },
    { key: 'C', name: 'Three modes in Threads, Workspaces as is', from: 'VS Code’s layout button', desc: 'A button opens the three modes for Threads. The Workspaces tab isn’t touched.', good: 'Nothing you use today changes.', cost: 'Two places with panes and tabs that do nearly the same.', mock: wsBarOnly(wsOldTabs(0, `<span class="ibtn on" style="margin-left:6px">${ic('columns', 'sm')}</span>`), wsMenu([['full', 'Full Screen', '⌥1'], ['side', 'Side', '⌥2'], ['workspace', 'Workspace', '⌥3', 1]], 14)) },
  ],
});

// Full Screen
const swDrawer = `<div class="ws-drawer"><div class="row g2" style="height:30px;padding:0 10px;font-size:12px;border-bottom:1px solid var(--bv)">${swIcon(swTerm)}npm run dev<span class="grow"></span>${swBtn('plus')}${swBtn('expand2')}${swBtn('x')}</div><div class="sw-term">${SW_DEV}</div></div>`;
TOPICS.push({
  id: 'full-term', section: '1. Full Screen', title: 'The terminal', size: 'wide', rec: 'B',
  ask: '⌘J in a thread, with a server running.',
  now: 'A drawer under the conversation, with a button that makes it fill the thread’s area.',
  options: [
    { key: 'A', name: 'A drawer, as today', from: 'VS Code, t3code', desc: 'It stays under the conversation, and its Full Screen button puts it in the thread’s place.', good: 'Watch a command while you chat.', cost: 'The one thing in this mode that doesn’t take the thread’s place.', mock: (ui) => { const u = swUi(ui); return swWindow(`<div class="sw-pane" style="left:0;width:270px">${swSidebar()}</div><div class="sw-pane" style="left:270px;width:1170px">${swUnitHtml({ agent: 250 }, u, { drawer: swDrawer })}</div>`, { w: 1440, h: 900, extra: swModeBtn('full') }); } },
    { key: 'B', name: 'In the thread’s place, like the rest', from: 'your rule for this mode', desc: '⌘J shows the terminals where the thread was, with the list of them where the agent panel was. ⌘J again goes back.', good: 'One rule for everything.', cost: 'You see either the terminal or the chat.', mock: (ui) => swStage({ mode: 'full' }, [swTerm], { ...swSmall, ui}) },
  ],
});
const swStripShots = `<div class="ws-strip">${[1, 0, 0, 0].map((on) => `<span class="${on ? 'on' : ''}">${swShopShot}</span>`).join('')}<span class="vid">${swShopShot}<b>${ic('play', 'xs')}0:24</b></span></div>`;
const swMediaStage = (main) => (ui) => swStage({ mode: 'full' }, [wsItems.photo], { ...swSmall, ui, full: { main } });
TOPICS.push({
  id: 'media', section: '1. Full Screen', title: 'Pictures and videos', size: 'wide', rec: 'B',
  ask: 'A picture named in a message opens in the thread’s place too. A video has its play button and time line at the bottom.',
  now: 'A picture in a message opens over the window; one on the disk says “This file isn’t text”.',
  options: [
    { key: 'A', name: 'Just the picture', from: 'Quick Look', desc: 'It fits the space, on the plain background. Scroll or pinch to zoom.', good: 'Nothing around it.', cost: 'To the next one through the explorer.', mock: swMediaStage(null) },
    { key: 'B', name: 'With the others below', from: 'Photos, Telegram', desc: 'A strip has every picture and video of this thread. ← and → go through them.', good: 'Compare the agent’s screenshots quickly.', cost: 'Takes 84 px, only when there’s more than one.', mock: swMediaStage(`<div class="ws-media">${swShopShot}</div>${swStripShots}`) },
  ],
});

// Workspace
TOPICS.push({
  id: 'ws-panel', section: '2. Workspace', title: 'Where the agent panel goes', size: 'wide', rec: 'A',
  ask: `It follows the pane you’re in. The agent panel itself doesn’t change; the subthreads are in the sidebar in this mode. ${swTry}`,
  options: [
    { key: 'A', name: 'A status line, and the card', from: 'your idea; Zed’s status bar', desc: 'One line along the bottom says where the focused thread runs, its branch, its changes, who needs you and what’s left. A click on any of them does what it does today, and the button at the right opens the agent panel in its card view, shown here.', good: 'All the width is for your panes, and the line is always there.', cost: 'Usage bars and the machine’s load are a click away.', mock: (ui) => wsWindow(wsTwoPanes(), ui, { card: true }) },
    { key: 'B', name: 'Docked at the window’s right', from: 'Zed’s and Xcode’s right dock', desc: 'One agent panel for the whole window, at its right edge. It changes with the pane you’re in.', good: 'As you know it, always in full.', cost: '250 px less for panes, and it changes under you as you move between threads.', mock: (ui) => wsWindow(wsTwoPanes(), ui, { panel: 'dock' }) },
    { key: 'C', name: 'In each thread’s own pane', from: 'browsers’ toolbar in each window', desc: 'Every thread has a thin line under its title with its branch and changes. Its button opens the card over that thread, shown here.', good: 'With four threads side by side you see all four branches.', cost: 'A line in each pane, and files and terminals have none.', mock: (ui) => wsWindow(wsRow(wsLeaf('t0'), wsCol(wsLeaf('t2'), wsLeaf('term'), .58), .52), ui, { panel: 'pane', card: true }) },
  ],
});
const wsSideMock = (opts) => () => frame(`<div style="height:100%">${wsSidebar({ w: 300, focus: 't0', open: ['t0', 't2', 'sub'], ...opts })}</div>`, { w: 300, h: 640 });
TOPICS.push({
  id: 'ws-sidebar', section: '2. Workspace', title: 'Subthreads and chats in the sidebar', size: 'narrow', rec: 'A',
  ask: 'A thread or subthread is highlighted only while its own pane has the focus; in a file or a terminal, nothing is. A thin mark shows which ones have a pane. A click goes to it, or opens the thread. All of them can be dragged.',
  now: 'The sidebar has only threads; what belongs to one is in its agent panel.',
  options: [
    { key: 'A', name: 'Under the threads you have open', from: 'Zed’s project panel, Slack’s threads', desc: 'A thread with a pane shows its subthreads and chats, a line each. The others only show how many they have; a click on the number unfolds them. The highlight is only on the thread, subthread or chat whose pane really has the focus: a focused subthread doesn’t light up its thread, and a file or a terminal lights up nothing.', good: 'The list stays short and shows what you’re working on.', cost: 'The list grows as you open a thread.', mock: wsSideMock({ subs: 'open' }) },
    { key: 'B', name: 'Under every thread, always', from: 'VS Code’s file tree', desc: 'Every thread shows everything that belongs to it.', good: 'Nothing hidden.', cost: 'Ten threads with five subthreads each is a very long list.', mock: wsSideMock({ subs: 'all', open: ['t2'], focus: 't2' }) },
    { key: 'C', name: 'In their own part below', from: 'Mail’s sidebar', desc: 'The threads stay as they are. Below them is a part with the subthreads and chats of the thread you’re in.', good: 'The threads never move.', cost: 'Your eye goes to the bottom for them.', mock: wsSideMock({ subs: 'apart' }) },
  ],
});
TOPICS.push({
  id: 'ws-files', section: '2. Workspace', title: 'The file explorer', size: 'wide', rec: 'A',
  ask: 'A file you pick opens where a clicked thread would (its own topic).',
  options: [
    { key: 'A', name: 'The sidebar’s other side', from: 'Zed’s and VS Code’s project panel', desc: 'Two buttons at the bottom left turn the sidebar from threads to files and back.', good: 'Takes no room from your panes.', cost: 'Threads or files, not both at once.', mock: (ui) => wsWindow(wsTwoPanes(), ui, { face: 'files', focus: 'file' }) },
    { key: 'B', name: 'A pane of its own', from: 'IntelliJ’s and Eclipse’s views', desc: 'Files is a pane like any other. Put it where you like, as narrow as you like.', good: 'Threads and files both in view, laid out your way.', cost: 'You arrange it yourself, and it takes a pane.', mock: (ui) => wsWindow(wsRow(wsLeaf('files'), wsRow(wsLeaf('t0'), wsLeaf('file'), .5), .2), ui, { focus: 'file' }) },
    { key: 'C', name: 'Beside the file', from: 'Full Screen mode here', desc: 'A file’s pane has the explorer at its right, as in Full Screen.', good: 'The same in every mode.', cost: 'Two files side by side show it twice.', mock: (ui) => wsWindow(wsRow(wsLeaf('t0'), wsLeaf('file'), .44), ui, { focus: 'file', over: `<div class="sw-pane line" style="left:950px;right:0;top:36px;--sw-side:var(--panel)">${swExplorer()}</div>` }) },
  ],
});
const wsEmptyMock = (ui) => frame(`<div class="row" style="width:100%;height:100%;gap:18px;background:#22252b;padding:14px;align-items:stretch">${[[true, 'With a project picked'], [false, 'With All projects']].map(([project, label]) => `<div class="col grow" style="min-width:0"><div class="xs mu" style="padding:0 2px 6px">${label}</div><div class="col grow" style="border:1px solid var(--b);border-radius:9px;overflow:hidden;background:var(--ed)">${wsPaneHtml(wsLeaf('empty'), swUi(ui), { project, on: true })}</div></div>`).join('')}</div>`, { w: 1080, h: 470 });
TOPICS.push({
  id: 'ws-empty', section: '2. Workspace', title: 'An empty pane', component: true, size: 'medium', rec: 'A',
  ask: 'What a new tab or a new split shows until you choose. With no project picked, a file explorer has nothing to show, so it offers your projects first.',
  options: [
    { key: 'A', name: 'A short list', from: 'Zed’s welcome page', desc: 'New Thread, Browse Files, New Terminal and Changes with their keys, then your recent threads. Without a project: your projects, New Chat and New Terminal.', good: 'Teaches the shortcuts, and one click does it.', cost: 'Only the few things listed.', ui: { empty: wsEmpty.A }, mock: wsEmptyMock },
    { key: 'B', name: 'A search field', from: 'Arc’s and Raycast’s new tab', desc: 'Type to go to any thread or file, or to start something. Recent ones are under it.', good: 'The fastest with the keyboard.', cost: 'You have to know what you’re looking for.', ui: { empty: wsEmpty.B }, mock: wsEmptyMock },
    { key: 'C', name: 'Large buttons', from: 'Warp, Notion', desc: 'A big button for each thing a pane can hold, and your projects when none is picked.', good: 'Easy to hit, clear at a glance.', cost: 'Heavier, with no way back to recent threads.', ui: { empty: wsEmpty.C }, mock: wsEmptyMock },
  ],
});
const wsDropTree = () => wsRow(wsLeaf('t0'), wsLeaf('file'), .5);
// Near the window's edge the label is at the pointer's left.
const wsHand = (x, y, verb) => `<div style="position:absolute;left:${x}px;top:${y}px;z-index:31">${sgCursor}</div><div style="position:absolute;right:${1170 - x - 8}px;top:${y + 26}px;z-index:30">${wsChip('t2', verb)}</div>`;
const wsTour = `<div class="ws-zone tour"></div><div class="ws-tour">${sgCursor}<div style="position:absolute;left:16px;top:16px">${['Open Here', 'Split Right', 'Split Down'].map((verb, i) => `<div class="ws-verb v${i}">${wsChip('t2', verb)}</div>`).join('')}</div></div>`;
const wsCross = `<div class="ws-cross">${['', 'up', '', 'left', 'mid', 'right on', '', 'down', ''].map((c) => `<span class="${c}">${c ? wsPicDrop(c.split(' ')[0]) : ''}</span>`).join('')}</div>`;
function wsPicDrop(to) { const r = { up: [3, 3, 22, 10], down: [3, 15, 22, 10], left: [3, 3, 10, 22], right: [15, 3, 10, 22], mid: [3, 3, 22, 22] }[to]; return `<svg width="28" height="28" viewBox="0 0 28 28"><rect x="2" y="2" width="24" height="24" rx="4" fill="none" stroke="currentColor" opacity=".5"/><rect x="${r[0]}" y="${r[1]}" width="${r[2]}" height="${r[3]}" rx="3" fill="currentColor"/></svg>`; }
TOPICS.push({
  id: 'ws-drop', section: '2. Workspace', title: 'Dropping a thread into the workspace', size: 'wide', rec: 'A',
  ask: `“Fix flaky login test” is dragged from the sidebar. On the message box it’s still a mention. ${swTry}`,
  now: 'Workspaces lights up half of a pane as you move one pane over another. The middle swaps the two. A thread from the sidebar can’t be dropped there.',
  options: [
    { key: 'A', name: 'The part it will take lights up', from: 'Zed; Workspaces here', desc: 'The middle opens it in that pane, in place of what’s there. Near an edge, that half lights up and it splits there: right, down, left or up. The label in your hand says which. It plays in a loop.', good: 'You see the exact place, and it’s how Workspaces works already.', cost: 'You learn the edges by trying.', mock: (ui) => wsWindow(wsDropTree(), ui, { over: wsTour }) },
    { key: 'B', name: 'Five targets in the middle', from: 'Visual Studio, Unity', desc: 'A small cross appears in the pane you’re over: up, down, left, right, and the pane itself in the middle.', good: 'All five choices are plain to see.', cost: 'You aim at small targets, and it covers the text.', mock: (ui) => wsWindow(wsDropTree(), ui, { over: `<div class="ws-zone" style="left:877px;top:0;width:293px;height:802px"></div>${wsCross}${wsHand(925, 420, 'Split Right')}` }) },
    { key: 'C', name: 'The panes make room', from: 'niri, iPadOS', desc: 'The panes move aside as you hover, and an empty one opens where the thread will land.', good: 'You see the finished layout before you let go.', cost: 'Everything moves while you’re still aiming.', mock: (ui) => wsWindow(wsRow(wsLeaf('t0'), wsRow(wsLeaf('file'), wsLeaf('empty'), .54), .38), ui, { over: `<div style="position:absolute;left:837px;right:0;top:0;bottom:0;background:var(--ed);display:flex"><div class="sg-room">${wsItems.t2.title}</div></div>${wsHand(960, 480, 'Split Right')}` }) },
  ],
});

// Calmer, from the user's word: "panes not having tabs by default … like our workspaces"; and then: tabs, but above the panes, and in them only if you turn them on.
const wsThree = () => wsRow(wsLeaf('t0'), wsCol(wsLeaf('file'), wsLeaf('term'), .58), .52);
const wsCropPane = (ui) => frame(`<div style="position:relative;width:100%;height:100%;overflow:hidden">${wsWindow(wsThree(), ui, { w: 1300, h: 700 })}</div>`, { w: 1300, h: 700 });
TOPICS.push({
  id: 'ws-pane', section: '2. Workspace', title: 'A pane, without tabs', component: true, size: 'wide', rec: 'A',
  ask: 'A pane holds one thing. The tabs are above, for the whole workspace, as in Workspaces. This is the line at its top; you drag the pane by it.',
  now: 'In Workspaces: the icon, the title, then the agent or folder, the state’s dot, Split Right, Split Down, Zoom and Close. The pane you’re in has a blue outline.',
  options: [
    { key: 'A', name: 'As in Workspaces', from: 'agentZ today', desc: 'The same line. The buttons are in the pane you’re in; the others show theirs as the pointer comes over them.', good: 'You know it already, and both places look the same.', cost: 'A line, a different background and an outline for each pane.', ui: { pane: wsHeads.A }, mock: wsCropPane },
    { key: 'B', name: 'Only a title', from: 'Ghostty, Things', desc: 'The title on the pane’s own background: no line, no outline. The pane you’re in has the bright title. The agent or folder shows on hover, and so do the buttons.', good: 'The quietest: what you read is all there is.', cost: 'With four panes you look a moment longer for the one you’re in.', ui: { pane: wsHeads.B }, mock: wsCropPane },
  ],
});
TOPICS.push({
  id: 'ws-open', section: '2. Workspace', title: 'Clicking a thread that has no pane yet', size: 'wide', rec: 'A',
  ask: `A thread that has a pane just gets the focus, and its tab comes to the front. Another one needs a place. You picked A before there were tabs at the top, so C is new: keep A or change it. Shown after a click on “Fix flaky login test”; a file you click in a message does the same. ${swTry}`,
  options: [
    { key: 'A', name: 'In the pane you’re in, with ‹', from: 'browsers; Full Screen here', desc: 'It takes the place of what was there, and ‹ at the pane’s left goes back to it. ⌘-click, or dragging it, opens it beside; dropped on the tabs at the top, it gets a tab.', good: 'Your panes stay as you laid them out.', cost: 'What was there is out of sight until you go back. It keeps running.', mock: (ui) => { const tree = wsThree(); tree.kids[0] = { ...wsLeaf('t2'), back: ['t0'] }; return wsWindow(tree, ui, { focus: 't2' }); } },
    { key: 'B', name: 'In a new pane beside it', from: 'niri; tiling window managers', desc: 'The pane you’re in splits, and the thread gets the new half. Once a half would be under 420 px, it takes the pane’s place as in A.', good: 'Nothing ever goes away by itself.', cost: 'A few clicks and the window is full of small panes to close.', mock: (ui) => wsWindow(wsRow(wsRow(wsLeaf('t0'), wsLeaf('t2'), .5), wsCol(wsLeaf('file'), wsLeaf('term'), .58), .66), ui, { focus: 't2' }) },
    { key: 'C', name: 'In a new tab', from: 'browsers; your first words for this mode', desc: 'It gets a tab of its own at the top, filling the workspace. The panes you had are in their tab, untouched.', good: 'Nothing is covered or squeezed, and there’s nothing to go back from.', cost: 'Looking through five threads leaves five tabs.', mock: (ui) => wsWindow(wsLeaf('t2'), ui, { focus: 't2', at: 1, others: [wsThree(), ...wsOthers()] }) },
  ],
});
const wsTabSheet = (ui) => { const u = swUi(ui); return frame(`<div style="background:var(--ed);height:100%">${wsTabBar(u, [wsThree(), wsLeaf('t1'), wsRow(wsLeaf('t3'), wsLeaf('page')), wsLeaf('t2')], 0)}${wsHeads.A(wsItems.t0, { on: true })}</div>`, { w: 1080, h: 110 }); };
TOPICS.push({
  id: 'ws-tab', section: '2. Workspace', title: 'The tabs at the top', component: true, size: 'wide', rec: 'B',
  ask: 'Tabs belong to the workspace, as in Workspaces: each one holds its own set of panes. + opens a new one, and a thread dropped on the bar gets a tab. What does a tab say? Here the first has a thread, a file and a terminal. A name you give one always wins.',
  now: 'In Workspaces: a number, or the name you gave it.',
  options: [
    { key: 'A', name: 'A number', from: 'agentZ today, tmux', desc: 'As in Workspaces: 1, 2, 3, until you name one.', good: 'Short, and the same in both places.', cost: 'You can’t tell what’s in a tab, or which one needs you.', ui: { tab: wsTabNames.A }, mock: wsTabSheet },
    { key: 'B', name: 'What’s in it, and how many more', from: 'browsers, Ghostty', desc: 'The thread’s mark with its state and its title, or the file’s if there’s no thread. +2 says there are two more panes.', good: 'Named by itself, and you see what works and what waits.', cost: 'The other panes are only a number.', ui: { tab: wsTabNames.B }, mock: wsTabSheet },
    { key: 'C', name: 'A mark for each pane', from: 'Arc’s split tabs', desc: 'A small mark for each pane with its state, then the thread’s title.', good: 'You see all that’s in a tab without opening it.', cost: 'Wider, and busier with four panes.', ui: { tab: wsTabNames.C }, mock: wsTabSheet },
  ],
});
const wsTabbed = (folded) => wsRow({ ...wsLeaf('t0', 'page', 'changes', 't1'), active: 0 }, wsCol({ ...wsLeaf('t2', 'login', 't3', 'file'), active: 3, folded: folded ? ['t2'] : [] }, wsLeaf('term'), .58), .56);
const wsTabbedMock = (tabs) => (ui) => wsWindow(wsTabbed(tabs !== 'plain'), ui, { focus: 't0', tabs, ...(tabs === 'both' ? { others: [wsLeaf('t4')] } : { others: [] }) });
TOPICS.push({
  id: 'ws-tabs-on', section: '2. Workspace', title: 'With tabs in the panes turned on', size: 'wide', rec: 'A',
  ask: `Settings › Appearance › Tabs in Panes, off at first. Off, it’s the tabs at the top and plain panes. On, it’s the grouped tabs from the first drawing. ${swTry}`,
  options: [
    { key: 'A', name: 'Grouped by thread, in the panes', from: 'the first drawing of this mode; Chrome’s and Safari’s tab groups', desc: 'The bar at the top is gone, and each pane has its own tabs. A thread’s subthreads, files, terminals and changes stand with it in one group, and one you open from it joins that group. The arrow at a group’s end folds it to the thread with how many more there are (“Fix flaky login test +1” here); closing a folded group closes all of it. Drag a tab along the bar, to another pane, or to an edge to split. Turning it on puts your other tabs into the pane you’re in; turning it off gives each its tab at the top again.', good: 'Ten tabs become three things, and you always see what belongs to which thread.', cost: 'You no longer switch between whole sets of panes. A tab leaves its group once you drag it to another pane.', mock: wsTabbedMock('grouped') },
    { key: 'B', name: 'Grouped, and the tabs at the top stay', from: 'A, with the Workspaces bar', desc: 'As A, but the bar at the top stays and each of its tabs holds its own set of panes.', good: 'Sets of panes, and groups in each.', cost: 'Two bars, one on the other.', mock: wsTabbedMock('both') },
    { key: 'C', name: 'In the panes, not grouped', from: 'Zed', desc: 'As A, but with the boxed tabs side by side in the order you opened them.', good: 'The simplest bar.', cost: 'With several threads you can’t tell which file is whose.', mock: wsTabbedMock('plain') },
  ],
});
