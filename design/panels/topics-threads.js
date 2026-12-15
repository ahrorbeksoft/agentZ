// Topics 10 and 11: dragging a thread from the sidebar into the tabbed panel, and showing
// several tabs at once on a big screen.

// A 1680 px window: sidebar 0–290, thread 290–880, agent panel 880–1160, tabbed panel 1160–1680.
const pnDragScene = (tabs, over) => pnWindow(pnSidebar({ lifted: 2 }) + pnThread() + pnAgent(pnDetails()) + tabs, { w: 1680, h: 860, over });

TOPICS.push({
  id: 'drag', section: 'Threads beside threads', title: 'Dragging a thread into the panel',
  size: 'wide', rec: 'A',
  ask: '“Fix flaky login test” is dragged from the sidebar. Where can it be dropped to open beside the thread, and what shows while it’s held? In every option, dropping it on the composer still mentions it, and dragging within the sidebar still reorders and pins. The mocks draw the card under the pointer once it leaves the sidebar; today it stays in the sidebar’s column.',
  now: 'A thread’s card drags in the sidebar (<code>sidebar/drag.rs</code>, <code>DraggedThread</code>): raised, it slides among the cards to reorder, pin or unpin (Pinned, Active and Archived show as places to drop), and it stays in the sidebar’s column however far right the pointer goes. With the pointer over the open thread, its composer washes accent, and letting go there makes the dragged thread an @-mention (<code>mention_dropped_thread</code>). Nowhere else takes it: there is no way to see a second thread beside the open one outside the Workspaces view, where a pane’s header drags over a 3×3 grid (<code>pane_drop_edge</code>). t3code’s right panel takes no dropped threads either (only files dropped on the chat).',
  nowImg: 'img/now-drag-thread-1440.png',
  issues: ['A second thread can only be opened in place of the first.'],
  options: [
    { key: 'A', name: 'The whole panel takes the drop', from: 'Zed (a tab or project entry dropped anywhere on a pane); the closed-panel outline is new',
      desc: 'While a card is held, the tabbed panel washes accent and says “Open beside”; dropping anywhere on it adds the thread as a new tab, selected. With the panel closed, its outline appears at the window’s right edge as the drag starts, and dropping there opens it.',
      good: 'The biggest target; no aiming.',
      cost: 'No say in where the tab lands in the bar; the outline appears on every sidebar drag, also when you only mean to reorder.',
      mock: () => pnDragScene(pnTabs({ body: pnChanges(), drop: { zone: 'all', label: 'Open beside' } }), pnLifted({ left: 1230, top: 300 })) },
    { key: 'B', name: 'Onto the tab bar', from: 'browsers’ tab strips; agentZ’s Workspaces tab drag',
      desc: 'Only the tab bar takes the drop: an accent line shows between two tabs where the new one will go. The panel’s content doesn’t react. The panel has to be open.',
      good: 'You choose the tab’s place; dragging over the panel’s content does nothing by accident.',
      cost: 'A 36 px target, and no way to open a closed panel by dragging.',
      mock: () => pnDragScene(pnTabs({ body: pnChanges(), drop: { zone: 'bar', at: 0 } }), pnLifted({ left: 1265, top: 16, hang: true })) },
    { key: 'C', name: 'Workspaces’ zones', from: 'agentZ’s Workspaces pane drag (pane_drop_edge, find_pane_drop); Zed’s pane drops',
      desc: 'The Workspaces grid over the panel: the middle adds a tab; an edge makes a new group on that side (see the next topic), previewed a quarter of a second after the pointer stops, as panes are.',
      good: 'One gesture for a tab or a split, already learned in Workspaces.',
      cost: 'Only makes sense with groups; the middle is a ninth of the panel, so a plain “open beside” needs aim.',
      mock: () => pnDragScene(pnTabs({ body: pnChanges(), drop: { zone: 'grid', at: 'right', label: 'New group' } }), pnLifted({ left: 1410, top: 500 })) },
    { key: 'D', name: 'Halves of the window', from: 'iPadOS Split View; Windows Snap',
      desc: 'While a card is held over the thread’s side of the window, two halves show: “Open here” over the main view (it replaces the open thread, as a click does) and “Open beside” over the right half (a tab, opening the panel if needed).',
      good: 'Works the same with the panel open or closed, and offers the plain open too.',
      cost: 'Covers the whole window with targets during a drag; the composer’s mention drop sits inside “Open here”.',
      mock: () => pnDragScene(pnTabs({ body: pnChanges() }), pnGhost({ left: 290, top: 0, w: 695, h: 826, label: 'Open here', dim: true }) + pnGhost({ left: 985, top: 0, w: 695, h: 826, label: 'Open beside' }) + pnLifted({ left: 1230, top: 520 })) },
    { key: 'E', name: 'A strip at the right edge', from: 'new; macOS Stage Manager’s edge strip, Arc’s split-view drop',
      desc: 'As a drag starts, a 64 px strip slides in at the window’s right edge: “Open beside”. Dropping on it adds a tab (opening the panel if it’s closed). Nothing else in the window changes during the drag.',
      good: 'Small and always in the same place; the panel’s content and the composer stay as they are.',
      cost: 'A long drag across the window to a thin target; one more thing sliding in.',
      mock: () => pnDragScene(pnTabs({ body: pnChanges() }), pnGhost({ left: 1616, top: 0, w: 64, h: 826, label: 'Open beside', vertical: true }) + pnLifted({ left: 1330, top: 330 })) },
  ],
});

// A 1920 px window: sidebar 290, thread 560, agent panel 280, tabbed panel 790.
const pnBigScene = (tabs) => pnWindow(pnSidebar() + pnThread({ w: 560 }) + pnAgent(pnDetails()) + tabs, { w: 1920, h: 980 });
const pnGroup = (tabs, active, body, focus = false) => pnTabs({ grow: true, bare: true, tabs, active, body, focus });

TOPICS.push({
  id: 'groups', section: 'Threads beside threads', title: 'Several tabs at once on a big screen',
  size: 'wide', rec: 'A',
  ask: 'On a 1920 px window the tabbed panel can be 790 px or more. How does it show Changes, a subthread and a file at the same time? Proposed floor: a group is never under 360 px, so a second column is offered from 720 px.',
  now: 'Beside a thread, one thing shows at a time: Changes or one subthread. The Workspaces view is where several show: a tab is a tree of split panes (<code>agentz_protocol::layout</code>, herdr’s <code>TileLayout</code>), each pane with a header and Split Right, Split Down, Zoom and Close; dividers drag; a pane’s header drags onto another pane’s edge or middle. A pane there holds one shell or thread, not tabs.',
  nowImg: 'img/now-workspaces-1440.png',
  issues: ['A big display shows one diff or one subthread in a column, with the rest of the panel’s tabs hidden behind it.'],
  options: [
    { key: 'A', name: 'Workspaces’ split panes, with tabs', from: 'agentZ’s Workspaces panes (agentz_protocol::layout); Zed’s panes',
      desc: 'The panel is a tree of groups, as a Workspaces tab is a tree of panes: each group has its own tab bar with Split Right, Split Down, Zoom and Close; dividers drag; a tab drags to another group’s bar or edge. The focused group has the accent outline.',
      good: 'The model and the code agentZ already has; any arrangement is possible.',
      cost: 'The most machinery; each group’s bar costs 36 px, and stacked groups get short on a laptop.',
      mock: () => pnBigScene(pnTabs({ grow: true, bar: 'none', body: pnSplit('h', 0.5, pnGroup([pnTabChanges], 0, pnChanges(), true), pnSplit('v', 0.55, pnGroup([pnTabSub, pnTabThread], 0, pnSub({ kind: 'subthread' })), pnGroup([pnTabFile], 0, pnFile()))) })) },
    { key: 'B', name: 'Columns only', from: 'VS Code’s editor groups side by side; Zed’s Split Right',
      desc: 'Groups sit side by side only, up to three, each with its own tab bar; Split Right on a bar adds one, and a tab drags between bars. Nothing stacks.',
      good: 'Covers “two things side by side” with one button and no tree to reason about.',
      cost: 'No short group under a tall one (a terminal or a small file under a diff).',
      mock: () => pnBigScene(pnTabs({ grow: true, bar: 'none', body: pnSplit('h', 0.5, pnGroup([pnTabChanges, pnTabFile], 0, pnChanges(), true), pnGroup([pnTabSub, pnTabThread], 0, pnSub({ kind: 'subthread' }))) })) },
    { key: 'C', name: 'One tab bar, several tabs shown', from: 't3code’s shift-click selection of several tabs (RightPanelTabs; there it moves and closes them together); showing them together is new',
      desc: 'One bar. Shift-click a second tab to show it beside the first: shown tabs are underlined, and the content tiles them evenly (two side by side, three as two over one, four as a grid). A plain click goes back to one.',
      good: 'No groups to manage: tabs stay one list, and “show these together” is one gesture.',
      cost: 'No control over sizes or which goes where; shift-click isn’t discoverable.',
      mock: () => pnBigScene(pnTabs({ grow: true, tabs: [{ ...pnTabChanges, sel: true }, { ...pnTabSub, sel: true }, pnTabFile, pnTabThread], active: 0, body: pnSplit('h', 0.5, pnChanges(), pnSub({ kind: 'subthread' })) })) },
    { key: 'D', name: 'Preset layouts', from: 'Windows Snap Layouts; tmux’s and herdr’s preset layouts; agentZ’s saved Workspaces layouts',
      desc: 'A layout button at the bar’s right opens five presets: Single, Columns, Rows, Main + side, Grid. Picking one tiles the first tabs into its slots; clicking a tab puts it in the focused slot.',
      good: 'Two clicks to a tidy arrangement; nothing to drag.',
      cost: 'Which tab lands in which slot has to be learned; fixed proportions.',
      mock: () => pnBigScene(pnTabs({ grow: true, tabs: [pnTabChanges, pnTabSub, pnTabFile, pnTabThread], active: 0, body: pnSplit('h', 0.6, pnChanges(), pnSplit('v', 0.5, pnSub({ kind: 'subthread' }), pnFile())), over: pnLayoutPicker({ left: 470, top: 40 }) })) },
    { key: 'E', name: 'One big, the rest as live thumbnails', from: 'new; macOS Stage Manager, a video call’s speaker view',
      desc: 'The selected tab fills the panel; the other tabs show as live thumbnails in a 200 px strip at its right (a thread’s last lines and state, a file’s top). A click swaps one in.',
      good: 'You see every thread’s state and motion without giving any of them real room.',
      cost: 'Thumbnails are too small to read; it watches, it doesn’t work side by side.',
      mock: () => pnBigScene(pnTabs({ grow: true, tabs: [pnTabChanges, pnTabSub, pnTabFile, pnTabThread], active: 0, body: `<div class="tile h" style="flex:1;min-height:0">${cell(pnChanges())}${pnStrip([pnTabSub, pnTabFile, pnTabThread])}</div>` })) },
  ],
});
