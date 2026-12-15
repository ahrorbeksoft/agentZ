// Topics 6 to 9: the tabbed panel. What opens in it, where a click on a subthread or side chat
// opens, its tab bar, and whose tabs they are.

const PN_NOW_RIGHT = 'There is no tabbed panel. Three separate things open at a thread’s right. The Changes panel (⌘D, the panel’s Changes row; <code>diff_panel.rs</code>, held by <code>Shell</code>), right of everything, 520 px, with its own full-screen button. A subthread or subchat clicked in Lineage opens in a 400 px side panel that takes the thread panel’s place (<code>agent_view/side_thread.rs</code>: its agent’s logo, title, time, Open Full Screen and ×, over its conversation and composer), one at a time. The terminal is a drawer under the conversation (⌘J). Any other thread opens only in the main view, replacing the one there. Files open outside the app, in the editor picked in Open in (<code>open_in_editor.rs</code>).';

const pnTabChanges = { kind: 'changes', title: 'Changes' };
const pnTabSub = { kind: 'subthread', title: 'Port the icon picker', state: 'working' };
const pnTabChat = { kind: 'chat', title: 'Why does pay() return null?' };
const pnTabThread = { kind: 'thread', title: 'Fix flaky login test', state: 'awaiting' };
const pnTabFile = { kind: 'file', title: 'pay.ts', git: 'A' };
const pnOneTab = (tabs, active, body) => pnRow(pnTabs({ w: 520, tabs, active, body }), { w: 520, h: 520 });

TOPICS.push({
  id: 'kinds', section: 'Tabbed panel', title: 'What opens in it',
  size: 'medium', type: 'multi', rec: 'ABCDE',
  ask: 'A new panel right of the agent panel, with tabs. A to E are what you listed; F and G are things agentZ has that could move in too.',
  now: PN_NOW_RIGHT + ' t3code’s right panel is the model (<code>RightPanelTabs</code>, <code>rightPanelStore.ts</code>): one tabbed panel whose tabs are the diff, files, a file, a side chat or subagent, a terminal, a browser preview.',
  nowImg: 'img/now-wide-1920.png',
  issues: ['Changes and a subthread can’t be told apart as “the thing on the right”: they open in different places with different chrome.', 'Only one subthread shows at a time, and no other thread can show beside the open one.'],
  options: [
    { key: 'A', name: 'Changes', from: 'agentZ’s Changes panel today; t3code’s diff surface',
      desc: 'Today’s Changes panel as a tab: its scope menu, files, hunks, Viewed and Revert as they are. ⌘D and the panel’s Changes row open or select the tab.',
      good: 'The panel you already use becomes the first tab; nothing about it changes.',
      cost: 'Its full-screen button becomes the panel’s.',
      mock: () => pnOneTab([pnTabChanges, pnTabSub, pnTabFile], 0, pnChanges()) },
    { key: 'B', name: 'Subthreads', from: 'agentZ’s subthread side panel today; t3code’s thread surface',
      desc: 'A subthread opens as a tab with its conversation and its own composer, in place of the 400 px side panel; several can be open, each tab showing its state.',
      good: 'Watch two subthreads work without closing one; the agent panel stays in view.',
      cost: 'The side panel’s header (title, time, Open Full Screen) has to find a place in or under the tab.',
      mock: () => pnOneTab([pnTabChanges, pnTabSub, { kind: 'subthread', title: 'Write checkout tests', state: 'done' }], 1, pnSub({ kind: 'subthread' })) },
    { key: 'C', name: 'Side chats', from: 't3code’s side chat (useSideChat.ts), which opens in its right panel',
      desc: 'A subchat (/btw, Start Subchat, a row in Chats) opens as a tab beside the thread it asks about, with its composer focused.',
      good: 'A side question stays beside what it’s about; today /btw takes the whole view.',
      cost: 'On a narrow window it still has to open in the main view.',
      mock: () => pnOneTab([pnTabChanges, pnTabChat], 1, pnSub({ kind: 'chat' })) },
    { key: 'D', name: 'Other threads', from: 'your ask; new (Zed opens any item in a pane; t3code only its linked threads)',
      desc: 'Any thread from the sidebar can show as a tab: live, with its composer, its requests answerable there. Its tab carries its agent’s icon and attention state.',
      good: 'Two threads side by side without the Workspaces view.',
      cost: 'A thread can then be open in two places (the main view and a tab); its panel and Changes belong to the main one only.',
      mock: () => pnOneTab([pnTabChanges, pnTabThread], 1, pnSub({ kind: 'thread' })) },
    { key: 'E', name: 'Files', from: 't3code’s file surface; Zed’s editor tabs',
      desc: 'A file opened from the explorer, a file link in the conversation or a diff’s header opens as a tab in the viewer (its own topic).',
      good: 'Read what the agent wrote without leaving the app.',
      cost: 'A new viewer to build; Open in Zed stays for real editing.',
      mock: () => pnOneTab([pnTabChanges, pnTabSub, pnTabFile], 2, pnFile()) },
    { key: 'F', name: 'Terminal', from: 't3code’s terminal surface; not in your list',
      desc: 'The thread’s terminals as tabs here, beside the bottom drawer or in place of it (⌘J would select the tab).',
      good: 'A tall terminal beside the conversation suits logs and dev servers.',
      cost: 'Two homes for the terminal unless the drawer goes; you kept the drawer in design/thread-panel (topic 2, Keep Terminal) and gave it tabs in design/thread-terminals.',
      mock: () => pnOneTab([pnTabChanges, { kind: 'terminal', title: 'npm run dev' }], 1, pnTerm()) },
    { key: 'G', name: 'Artifacts', from: 'agentZ’s Artifacts (documents, designs, live previews); t3code’s preview surface; not in your list',
      desc: 'A document, design or live preview the agent published opens as a tab instead of a window or the browser.',
      good: 'The page the agent is building sits beside the conversation that changes it.',
      cost: 'Artifacts open in the browser today; showing one in the panel needs a web view, which the desktop app doesn’t have.',
      mock: () => pnOneTab([pnTabChanges, { kind: 'artifact', title: 'Checkout flow' }], 1, pnArtifact()) },
  ],
});

// The whole window with a subthread somewhere: the scene of the "where it opens" options.
const pnOpenScene = (tabs, over = '') => pnWindow(pnSidebar() + pnThread() + pnAgent(pnDetails()) + tabs, { w: 1680, h: 860, over });

TOPICS.push({
  id: 'open', section: 'Tabbed panel', title: 'Where a subthread or side chat opens',
  size: 'wide', rec: 'A',
  ask: 'You said: “subthreads inside as tabs, if not selected fullscreen”. I read it as A: a tab, unless full screen is what’s selected in the setting. B to E are the other readings. In all of them the main view keeps t3code’s layout as you decided: the breadcrumb header (project / parent / subthread and its pill) and the count on the parent’s card.',
  now: 'Settings › Subthreads › Where they open (<code>subthread_open_target</code>; <code>design/composer-subthreads</code> topic 6 C, t3code’s <code>sideThreadOpenTarget</code>): Side panel (the default) or Main view. A click on a subthread or subchat opens it there; ⌘-click or a middle click opens it in the other place. The side panel is 400 px in the thread panel’s place, one thread at a time, and has Open Full Screen; it falls back to the main view in a Workspaces pane or where the view is under 800 px. A new /btw subchat always opens in the main view (<a href="img/now-subthread-full-1440.png" target="_blank" style="color:inherit">a subthread in the main view today</a>).',
  nowImg: 'img/now-side-thread-1440.png',
  issues: ['The side panel replaces the thread panel, so the lineage you clicked in disappears.', 'One subthread at a time.'],
  options: [
    { key: 'A', name: 'The setting stays: Tab or Main view', from: 'agentZ today (Settings › Subthreads › Where they open); t3code’s sideThreadOpenTarget',
      desc: 'The setting’s “Side panel” becomes “Tab”. A click opens the subthread or side chat as a tab in the tabbed panel (opening the panel if it’s closed); ⌘-click or a middle click opens it in the main view, with the breadcrumb header. With Main view selected, the two swap.',
      good: 'Your earlier decision, unchanged, with the tabbed panel in the side panel’s place.',
      cost: 'A setting most people never find; ⌘-click is the only quick way to the other place.',
      mock: () => pnOpenScene(pnTabs({ tabs: [pnTabChanges, pnTabSub], active: 1, body: pnSub({ kind: 'subthread' }) }), note('Settings › Subthreads › Where they open: Tab · Main view', 'left:1200px;top:500px')) },
    { key: 'B', name: 'Always a tab; full screen from the tab', from: 't3code’s tab menu (Open in main view); agentZ’s Open Full Screen button',
      desc: 'No setting. A click always opens a tab. The tab’s content keeps Open Full Screen at its top right, and the tab’s right-click menu has Open in Main View; either moves it to the main view with the breadcrumb header.',
      good: 'One behavior to learn, and the way to full screen is on the thing itself.',
      cost: 'Drops a setting you asked for; two clicks to get a subthread full screen.',
      mock: () => pnOpenScene(pnTabs({ tabs: [pnTabChanges, pnTabSub], active: 1, body: pnSub({ kind: 'subthread', head: true }) }), pnMenu([{ label: 'Open in Main View', hl: true }, '-', 'Close', 'Close Others', 'Close to the Right', 'Close All'], { left: 1262, top: 36, w: 200 })) },
    { key: 'C', name: 'A preview tab, kept on a second click', from: 'Zed’s and VS Code’s preview tabs; t3code’s preview file tabs (double-click keeps)',
      desc: 'A click opens the subthread in a preview tab, its title in italics, which the next subthread you click reuses. A double-click, or typing in its composer, keeps the tab. ⌘-click opens it in the main view.',
      good: 'Clicking down the lineage to look at each subthread doesn’t leave ten tabs behind.',
      cost: 'Italic-means-temporary is an editor habit; a subthread you meant to keep can be replaced.',
      mock: () => pnOpenScene(pnTabs({ tabs: [pnTabChanges, { kind: 'subthread', title: 'Port the icon picker', state: 'working', preview: true }], active: 1, body: pnSub({ kind: 'subthread' }) }), note('Italic: a preview, reused by the next click', 'left:1300px;top:500px')) },
    { key: 'D', name: 'A tab if the panel is open, full screen if not', from: 'new: the other reading of “if not selected”',
      desc: 'While the tabbed panel is showing, a click adds a tab. While it’s closed, a click opens the subthread in the main view with the breadcrumb header, and the panel stays closed. ⌘-click does the opposite.',
      good: 'Never opens a panel you closed; needs no setting.',
      cost: 'The same click does two things, depending on a panel you may not be looking at.',
      mock: () => pnWindow(pnSidebar() + pnThread({ crumbs: ['Checkout page with pay button', 'Port the icon picker', 'Subthread'], conv: 'sub' }) + pnAgent(pnDetails()), { w: 1680, h: 860, over: note('The tabbed panel was closed, so it opened here', 'left:700px;top:420px') }) },
    { key: 'E', name: 'Full screen, with Open Beside on the row', from: 'Zed’s Open to the Side; agentZ before the side panel',
      desc: 'A click opens the subthread in the main view with the breadcrumb header, as before the side panel. Each Lineage row and each row of a “Started subthreads” card shows a split button on hover that opens it as a tab instead.',
      good: 'The plain click is the simple one; beside is a visible button, not a modifier key.',
      cost: 'Makes full screen the default, the opposite of what you picked in topic 6 C.',
      mock: () => pnWindow(pnSidebar() + pnThread() + pnAgent(pnDetails({ hoverSub: true })), { w: 1680, h: 860, over: note('Hover: open it beside, as a tab', 'left:1180px;top:262px') }) },
  ],
});

const PN_BAR_TABS = [pnTabChanges, pnTabSub, pnTabChat, { kind: 'file', title: 'pay.ts', git: 'A', preview: true }, pnTabThread];
const pnBar = (bar) => pnRow(pnTabs({ w: 680, bar, tabs: PN_BAR_TABS, active: 1, body: pnSub({ kind: 'subthread' }) }), { w: 680, h: 400 });

TOPICS.push({
  id: 'tabbar', section: 'Tabbed panel', title: 'The tab bar',
  size: 'medium', rec: 'A',
  ask: 'Five tabs: Changes, a running subthread (selected), a side chat, a file being previewed, another thread waiting for input.',
  now: 'The only tab bar is the Workspaces view’s (<code>spaces_view/tabs.rs</code>): 36 px, as every toolbar, tabs with a state dot and a name, a border at each tab’s right, the selected one on the editor’s background, + at the end; a dragged tab slides along the bar, raised. The Changes panel and the subthread side panel each have a 36 px header of their own instead.',
  nowImg: 'img/now-workspaces-1440.png',
  options: [
    { key: 'A', name: 'Workspaces’ tabs', from: 'agentZ’s Workspaces tab bar (spaces_view/tabs.rs); Zed’s TabBar',
      desc: 'The Workspaces bar: 36 px, so its border lines up with the thread’s header and the sidebar’s search; each tab its kind’s icon (a spinner or dot for a thread’s state) and title, × on the selected one and on hover; +, then Split, Full Screen and Close at the right. Tabs slide when dragged, as there.',
      good: 'One tab bar in the app, with its dragging already built.',
      cost: 'Tabs are wide: five fit in 680 px only by truncating.',
      mock: () => pnBar('ws') },
    { key: 'B', name: 't3code’s pills', from: 't3code’s RightPanelTabs',
      desc: '24 px pills in the 36 px bar: 6 px corners, 12 px text, at most 144 px wide, the selected one filled; a file being previewed in italics; a quiet + after the last.',
      good: 'Compact, and reads as part of the panel rather than a second window.',
      cost: 'A second tab style beside Workspaces’; 12 px titles truncate early.',
      mock: () => pnBar('pills') },
    { key: 'C', name: 'Zed’s editor tabs', from: 'Zed’s Tab and TabBar (32 px, file icons, git status, preview tabs)',
      desc: 'Zed’s tabs: 32 px, the file’s icon from the icon theme, the title colored by git status for files, a × on every tab, italics for a preview.',
      good: 'Right for files; familiar to anyone coming from Zed.',
      cost: '32 px doesn’t line up with the 36 px headers beside it; a × on every tab is busy for threads.',
      mock: () => pnBar('zed') },
    { key: 'D', name: 'Icons, the selected one named', from: 'new; pinned tabs in browsers',
      desc: 'Tabs that aren’t selected shrink to 28 px icon squares with their state dot; the selected one shows its title and ×. Hovering an icon names it.',
      good: 'Ten tabs fit in a 360 px panel; states stay visible.',
      cost: 'Three subthreads look identical until hovered.',
      mock: () => pnBar('icons') },
    { key: 'E', name: 'A rail down the right edge', from: 'JetBrains’ tool window stripes; VS Code’s activity bar',
      desc: 'No bar on top: a 36 px rail of tab icons down the panel’s right edge, the selected one marked; the content gets the full height under a one-line caption.',
      good: 'Tabs never run out of width; the content starts higher.',
      cost: 'Icons only, as D; a rail at the window’s edge reads as app navigation, not tabs.',
      mock: () => pnBar('rail') },
  ],
});

// Schematic widths (not the real ones: the tabs' names have to be readable), so no numbers.
const pnOwnerCols = (names, off = false) => [{ kind: 'sidebar', w: 200 }, { kind: 'conv', w: off ? 1280 : 380 }, { kind: 'agent', w: 200 }, { kind: 'tabs', w: 900, tabs: names, off }];

TOPICS.push({
  id: 'owner', section: 'Tabbed panel', title: 'Whose tabs they are',
  size: 'wide', rec: 'C',
  ask: 'You open Changes and a subthread beside “Checkout page…”, drag “Fix flaky login test” in to watch it, then click “Rate limiter tests” in the sidebar. What does the tabbed panel show now?',
  now: 'Each thread keeps its own right side: its Changes panel as it was left, shown or hidden (<code>Shell::diff_layouts</code>), and its side panel’s subthread (<code>AgentView::side_thread</code>). Switching threads in the sidebar switches both. Nothing from one thread shows beside another.',
  issues: ['With other threads as tabs, “each thread’s own” means the thread you’re watching vanishes as soon as you open a third.'],
  options: [
    { key: 'A', name: 'Each thread’s own', from: 't3code’s rightPanelStore (surfaces by thread); agentZ’s Changes layout today',
      desc: 'Every thread has its own tabs, selected tab and open state. Switching threads switches the whole panel; coming back finds it as you left it.',
      good: 'Changes, subthreads and files always belong to the thread beside them.',
      cost: 'A thread you dragged in shows only beside the thread you dropped it next to.',
      mock: () => pnMinis([
        { label: 'Checkout page…', cols: pnOwnerCols(['Changes', 'Port…', 'Fix flaky…']), caption: 'Its tabs' },
        { label: 'Click Rate limiter tests', cols: pnOwnerCols([], true), caption: 'It has none: the panel is closed' },
        { label: 'Back to Checkout page…', cols: pnOwnerCols(['Changes', 'Port…', 'Fix flaky…']), caption: 'As you left it' },
      ], { w: 780, h: 280, nums: false }) },
    { key: 'B', name: 'The window’s', from: 'Zed’s panes (tabs belong to the window)',
      desc: 'One set of tabs for the window, whichever thread is in the main view. Changes follows the main thread; subthreads, files and dragged-in threads stay until closed.',
      good: 'What you put there stays there.',
      cost: 'One thread’s subthreads and files sit beside another thread; tabs pile up.',
      mock: () => pnMinis([
        { label: 'Checkout page…', cols: pnOwnerCols(['Changes', 'Port…', 'Fix flaky…']), caption: 'The window’s tabs' },
        { label: 'Click Rate limiter tests', cols: pnOwnerCols(['Changes', 'Port…', 'Fix flaky…']), caption: 'Same tabs; Changes is now this thread’s' },
        { label: 'Back to Checkout page…', cols: pnOwnerCols(['Changes', 'Port…', 'Fix flaky…']), caption: 'Same tabs' },
      ], { w: 780, h: 280, nums: false }) },
    { key: 'C', name: 'The thread’s, and pinned ones that stay', from: 'new; pinned tabs in browsers, on t3code’s per-thread panel',
      desc: 'As A, but a tab can be pinned (its menu, or a small pin on it): a pinned tab stays in the panel whichever thread is open. A thread dragged in starts pinned; Changes, subthreads, side chats and files start unpinned.',
      good: 'A thread’s own things follow it, and the thread you’re watching stays in view.',
      cost: 'Two kinds of tab to understand; the pin needs a mark.',
      mock: () => pnMinis([
        { label: 'Checkout page…', cols: pnOwnerCols(['Changes', 'Port…', '📌Fix flaky…']), caption: 'Its tabs, and one pinned' },
        { label: 'Click Rate limiter tests', cols: pnOwnerCols(['📌Fix flaky…']), caption: 'Only the pinned tab stays' },
        { label: 'Back to Checkout page…', cols: pnOwnerCols(['Changes', 'Port…', '📌Fix flaky…']), caption: 'As you left it' },
      ], { w: 780, h: 280, nums: false }) },
    { key: 'D', name: 'The project’s', from: 'new',
      desc: 'One set of tabs per project: every thread of storefront shows the same panel, and Changes follows the open thread. Another project’s threads, and chats, have their own.',
      good: 'Files and a watched thread stay while you move among a project’s threads.',
      cost: 'A subthread of one thread sits beside its sibling; changing project still drops the watched thread.',
      mock: () => pnMinis([
        { label: 'storefront: Checkout page…', cols: pnOwnerCols(['Changes', 'Port…', 'Fix flaky…']), caption: 'storefront’s tabs' },
        { label: 'api: Rate limiter tests', cols: pnOwnerCols([], true), caption: 'api has none: closed' },
        { label: 'storefront: Upgrade Next.js', cols: pnOwnerCols(['Changes', 'Port…', 'Fix flaky…']), caption: 'storefront’s tabs again' },
      ], { w: 780, h: 280, nums: false }) },
  ],
});
