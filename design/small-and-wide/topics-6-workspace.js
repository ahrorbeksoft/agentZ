// The three modes, and Workspace: a global workspace of tabs and panes, from the user's words of
// December 22, 2026.
const wsTwoPanes = () => wsRow(wsLeaf('t0'), wsCol(wsLeaf('page', 'file'), wsLeaf('term'), .58), .52);
const wsBarOnly = (extra, menu = '', note = '') => () => frame(`<div class="col" style="width:100%;height:100%;background:var(--ed);position:relative">${swTitlebar(extra)}${menu}${note ? `<div class="sm mu" style="position:absolute;left:24px;bottom:18px;line-height:19px;max-width:560px">${note}</div>` : ''}</div>`, { w: 980, h: 250 });
const wsPic = (kind) => `<svg width="54" height="36" viewBox="0 0 54 36"><rect x=".5" y=".5" width="53" height="35" rx="4" fill="none" stroke="#59606e"/><rect x="1" y="1" width="11" height="34" rx="3" fill="#59606e" opacity=".55"/>${kind === 'full' ? '<rect x="15" y="4" width="36" height="28" rx="2" fill="#74ade8" opacity=".7"/>' : kind === 'side' ? '<rect x="15" y="4" width="17" height="28" rx="2" fill="#59606e"/><rect x="34" y="4" width="17" height="28" rx="2" fill="#74ade8" opacity=".7"/>' : '<rect x="15" y="4" width="17" height="28" rx="2" fill="#74ade8" opacity=".7"/><rect x="34" y="4" width="17" height="13" rx="2" fill="#74ade8" opacity=".7"/><rect x="34" y="19" width="17" height="13" rx="2" fill="#74ade8" opacity=".7"/>'}</svg>`;
const wsMenu = (list, right) => `<div class="menu" style="position:absolute;z-index:5;right:${right}px;top:38px;width:250px;padding:5px">${list.map(([id, name, key, on]) => `<div class="row g3" style="height:48px;padding:0 9px;border-radius:7px;font-size:13px;${on ? 'background:var(--sel)' : ''}">${wsPic(id)}<span class="grow">${name}</span><kbd>${key}</kbd></div>`).join('')}</div>`;
const wsOldTabs = (on, button = '') => `<div class="viewtabs"><span class="${on ? '' : 'on'}">Threads</span><span class="${on ? 'on' : ''}">Workspaces</span></div>${button}`;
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
    { key: 'A', name: 'A drawer, as today', from: 'VS Code, t3code', desc: 'It stays under the conversation, and its Full Screen button puts it in the thread’s place.', good: 'Watch a command while you chat.', cost: 'The one thing in this mode that doesn’t take the thread’s place.', mock: (ui) => { const u = swUi(ui); return swWindow(`<div class="sw-pane" style="left:0;width:270px">${swSidebar()}</div><div class="sw-pane" style="left:270px;width:1170px">${swUnitHtml({ agent: 250 }, u, { drawer: swDrawer })}</div>`, { w: 1440, h: 900, extra: swModes('full') }); } },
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
  ask: `It follows the tab you’re in. The agent panel itself doesn’t change; the subthreads are in the sidebar in this mode. ${swTry}`,
  options: [
    { key: 'A', name: 'A status line, and the card', from: 'your idea; Zed’s status bar', desc: 'One line along the bottom says where the focused thread runs, its branch, its changes, who needs you and what’s left. A click on any of them does what it does today, and the button at the right opens the agent panel in its card view, shown here.', good: 'All the width is for your tabs, and the line is always there.', cost: 'Usage bars and the machine’s load are a click away.', mock: (ui) => wsWindow(wsTwoPanes(), ui, { card: true }) },
    { key: 'B', name: 'Docked at the window’s right', from: 'Zed’s and Xcode’s right dock', desc: 'One agent panel for the whole window, at its right edge. It changes with the tab you’re in.', good: 'As you know it, always in full.', cost: '250 px less for tabs, and it changes under you as you move between threads.', mock: (ui) => wsWindow(wsTwoPanes(), ui, { panel: 'dock' }) },
    { key: 'C', name: 'In each thread’s own tab', from: 'browsers’ toolbar in each window', desc: 'Every thread has a thin line under its tab with its branch and changes. Its button opens the card over that thread, shown here.', good: 'With four threads side by side you see all four branches.', cost: 'A line in each pane, and files and terminals have none.', mock: (ui) => wsWindow(wsRow(wsLeaf('t0'), wsCol(wsLeaf('t2'), wsLeaf('term'), .58), .52), ui, { panel: 'pane', card: true }) },
  ],
});
const wsSideMock = (opts) => () => frame(`<div style="height:100%">${wsSidebar({ w: 300, focus: 't0', open: ['t0', 't2', 'sub'], ...opts })}</div>`, { w: 300, h: 640 });
TOPICS.push({
  id: 'ws-sidebar', section: '2. Workspace', title: 'Subthreads and chats in the sidebar', size: 'narrow', rec: 'A',
  ask: 'The thread you’re in is highlighted, and a thin mark shows which ones have a tab. A click goes to its tab, or opens one. All of them can be dragged.',
  now: 'The sidebar has only threads; what belongs to one is in its agent panel.',
  options: [
    { key: 'A', name: 'Under the threads you have open', from: 'Zed’s project panel, Slack’s threads', desc: 'A thread with a tab shows its subthreads and chats, a line each. The others only show how many they have; a click on the number unfolds them.', good: 'The list stays short and shows what you’re working on.', cost: 'The list grows as you open a thread.', mock: wsSideMock({ subs: 'open' }) },
    { key: 'B', name: 'Under every thread, always', from: 'VS Code’s file tree', desc: 'Every thread shows everything that belongs to it.', good: 'Nothing hidden.', cost: 'Ten threads with five subthreads each is a very long list.', mock: wsSideMock({ subs: 'all', open: ['t2'], focus: 't2' }) },
    { key: 'C', name: 'In their own part below', from: 'Mail’s sidebar', desc: 'The threads stay as they are. Below them is a part with the subthreads and chats of the thread you’re in.', good: 'The threads never move.', cost: 'Your eye goes to the bottom for them.', mock: wsSideMock({ subs: 'apart' }) },
  ],
});
TOPICS.push({
  id: 'ws-files', section: '2. Workspace', title: 'The file explorer', size: 'wide', rec: 'A',
  ask: 'A file you pick opens as a tab in the pane you’re in.',
  options: [
    { key: 'A', name: 'The sidebar’s other side', from: 'Zed’s and VS Code’s project panel', desc: 'Two buttons at the bottom left turn the sidebar from threads to files and back.', good: 'Takes no room from your tabs.', cost: 'Threads or files, not both at once.', mock: (ui) => wsWindow(wsTwoPanes(), ui, { face: 'files', focus: 'file' }) },
    { key: 'B', name: 'A tab of its own', from: 'IntelliJ’s and Eclipse’s views', desc: 'Files is a tab like any other. Put it where you like, for example in a narrow pane.', good: 'Threads and files both in view, laid out your way.', cost: 'You arrange it yourself, and it takes a pane.', mock: (ui) => wsWindow(wsRow(wsLeaf('files'), wsRow(wsLeaf('t0'), wsLeaf('page', 'file'), .5), .2), ui, { focus: 'file' }) },
    { key: 'C', name: 'Beside the file', from: 'Full Screen mode here', desc: 'A file’s tab has the explorer at its right, as in Full Screen.', good: 'The same in every mode.', cost: 'Two files side by side show it twice.', mock: (ui) => wsWindow(wsRow(wsLeaf('t0'), wsLeaf('page', 'file'), .44), ui, { focus: 'file', over: `<div class="sw-pane line" style="left:950px;right:0;top:40px;--sw-side:var(--panel)">${swExplorer()}</div>` }) },
  ],
});
const wsEmptyMock = (ui) => frame(`<div class="row" style="width:100%;height:100%;gap:18px;background:#22252b;padding:14px;align-items:stretch">${[[true, 'With a project picked'], [false, 'With All projects']].map(([project, label]) => `<div class="col grow" style="min-width:0"><div class="xs mu" style="padding:0 2px 6px">${label}</div><div class="col grow" style="border:1px solid var(--b);border-radius:9px;overflow:hidden;background:var(--ed)">${wsPaneHtml(wsLeaf('t0', 'empty'), swUi(ui), { project })}</div></div>`).join('')}</div>`, { w: 1080, h: 470 });
TOPICS.push({
  id: 'ws-empty', section: '2. Workspace', title: 'An empty tab', component: true, size: 'medium', rec: 'A',
  ask: '+ or ⌘T, and what a new split shows. With no project picked, a file explorer has nothing to show, so it offers your projects first.',
  options: [
    { key: 'A', name: 'A short list', from: 'Zed’s welcome page', desc: 'New Thread, Browse Files, New Terminal and Changes with their keys, then your recent threads. Without a project: your projects, New Chat and New Terminal.', good: 'Teaches the shortcuts, and one click does it.', cost: 'Only the few things listed.', ui: { empty: wsEmpty.A }, mock: wsEmptyMock },
    { key: 'B', name: 'A search field', from: 'Arc’s and Raycast’s new tab', desc: 'Type to go to any thread or file, or to start something. Recent ones are under it.', good: 'The fastest with the keyboard.', cost: 'You have to know what you’re looking for.', ui: { empty: wsEmpty.B }, mock: wsEmptyMock },
    { key: 'C', name: 'Large buttons', from: 'Warp, Notion', desc: 'A big button for each kind of tab, and your projects when none is picked.', good: 'Easy to hit, clear at a glance.', cost: 'Heavier, with no way back to recent threads.', ui: { empty: wsEmpty.C }, mock: wsEmptyMock },
  ],
});
const wsDropTree = () => wsRow(wsLeaf('t0'), wsLeaf('page', 'file'), .5);
// Near the window's edge the label is at the pointer's left.
const wsHand = (x, y, verb) => `<div style="position:absolute;left:${x}px;top:${y}px;z-index:31">${sgCursor}</div><div style="position:absolute;right:${1170 - x - 8}px;top:${y + 26}px;z-index:30">${wsChip('t2', verb)}</div>`;
const wsTour = `<div class="ws-zone tour"></div><div class="ws-tour">${sgCursor}<div style="position:absolute;left:16px;top:16px">${['New Tab', 'Split Right', 'Split Down'].map((verb, i) => `<div class="ws-verb v${i}">${wsChip('t2', verb)}</div>`).join('')}</div></div>`;
const wsCross = `<div class="ws-cross">${['', 'up', '', 'left', 'mid', 'right on', '', 'down', ''].map((c) => `<span class="${c}">${c ? wsPicDrop(c.split(' ')[0]) : ''}</span>`).join('')}</div>`;
function wsPicDrop(to) { const r = { up: [3, 3, 22, 10], down: [3, 15, 22, 10], left: [3, 3, 10, 22], right: [15, 3, 10, 22], mid: [3, 3, 22, 22] }[to]; return `<svg width="28" height="28" viewBox="0 0 28 28"><rect x="2" y="2" width="24" height="24" rx="4" fill="none" stroke="currentColor" opacity=".5"/><rect x="${r[0]}" y="${r[1]}" width="${r[2]}" height="${r[3]}" rx="3" fill="currentColor"/></svg>`; }
TOPICS.push({
  id: 'ws-drop', section: '2. Workspace', title: 'Dropping a thread into the workspace', size: 'wide', rec: 'A',
  ask: `“Fix flaky login test” is dragged from the sidebar. On the message box it’s still a mention. ${swTry}`,
  now: 'Workspaces lights up half of a pane as you move one pane over another. A thread from the sidebar can’t be dropped there.',
  options: [
    { key: 'A', name: 'The part it will take lights up', from: 'Zed; Workspaces here', desc: 'The middle or the tab bar adds a tab. Near an edge, that half lights up and it splits there: right, down, left or up. The label in your hand says which. It plays in a loop.', good: 'You see the exact place, and it’s how Workspaces works already.', cost: 'You learn the edges by trying.', mock: (ui) => wsWindow(wsDropTree(), ui, { over: wsTour }) },
    { key: 'B', name: 'Five targets in the middle', from: 'Visual Studio, Unity', desc: 'A small cross appears in the pane you’re over: up, down, left, right, and a tab in the middle.', good: 'All five choices are plain to see.', cost: 'You aim at small targets, and it covers the text.', mock: (ui) => wsWindow(wsDropTree(), ui, { over: `<div class="ws-zone" style="left:877px;top:0;width:293px;height:838px"></div>${wsCross}${wsHand(925, 420, 'Split Right')}` }) },
    { key: 'C', name: 'The panes make room', from: 'niri, iPadOS', desc: 'The panes move aside as you hover, and an empty one opens where the thread will land.', good: 'You see the finished layout before you let go.', cost: 'Everything moves while you’re still aiming.', mock: (ui) => wsWindow(wsRow(wsLeaf('t0'), wsRow(wsLeaf('page', 'file'), wsLeaf('empty'), .54), .38), ui, { over: `<div style="position:absolute;left:837px;right:0;top:0;bottom:0;background:var(--ed);display:flex"><div class="sg-room">${wsItems.t2.title}</div></div>${wsHand(960, 480, 'Split Right')}` }) },
  ],
});
const wsTabOf = (item, on, lead = '') => `<div class="sw-tab ${on ? 'on' : ''}" ${swTabFlex(item)}>${lead}${swIcon(item)}<span class="t">${item.title}</span>${on ? `<span class="x">${ic('x', 'xs')}</span>` : ''}</div>`;
const wsTabIds = ['t0', 'file', 'term', 't2', 't4'];
const wsApiFile = { kind: 'file', title: 'pay.ts', mono: 'AP', color: 't' };
const wsTabRow = (inner) => swSheet([['Two projects open, each with a pay.ts', `<div class="sw-bar sw-pills">${inner}${wsEnd}</div>`]], 900, 104);
const wsMono = (item) => item.mono ? `<span class="ws-mono">${mono(item.mono, item.color)}</span>` : '';
TOPICS.push({
  id: 'ws-tabs', section: '2. Workspace', title: 'Tabs from several projects', size: 'wide', rec: 'B',
  ask: 'The workspace holds everything, so tabs of different threads and projects stand side by side. Drawn for your soft tabs.',
  options: [
    { key: 'A', name: 'As they are', from: 'Zed, browsers', desc: 'The icon with its state, and the title.', good: 'The cleanest.', cost: 'Two files with one name look the same.', mock: () => wsTabRow([...wsTabIds.map((id) => wsItems[id]), wsApiFile].map((item, i) => wsTabOf(item, i === 0)).join('')) },
    { key: 'B', name: 'With the project’s mark', from: 'the sidebar’s cards here', desc: 'The project’s letters come before the icon, only while tabs of more than one project are open.', good: 'You know where each belongs, and one project stays clean.', cost: '22 px more for each tab.', mock: () => wsTabRow([...wsTabIds.map((id) => wsItems[id]), wsApiFile].map((item, i) => wsTabOf(item, i === 0, wsMono(item))).join('')) },
    { key: 'C', name: 'Grouped by thread', from: 'Chrome’s and Safari’s tab groups', desc: 'A thread’s files and terminals stand with it in one group. A click on the group’s end folds it to the thread alone, and they close together.', good: 'Ten tabs become three things.', cost: 'A tab leaves its group once you drag it to another pane.', mock: () => wsTabRow(`<div class="ws-group">${['t0', 'file', 'term'].map((id, i) => wsTabOf(wsItems[id], i === 0)).join('')}</div><div class="ws-group">${wsTabOf(wsItems.t2)}${wsTabOf(wsApiFile)}</div>${wsTabOf(wsItems.t4)}`) },
  ],
});
