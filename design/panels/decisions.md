# Panels: design decisions

Picked on the design board (`design/panels/`, see `design/README.md`). Each section is the spec for that part: build the picked option as described, with the comments applied. Generated from `choices.json`; don't edit by hand.

## 1. The panel as a card: A. t3code’s card

*Agent panel*

**Today:** The thread panel is a column docked at the thread’s right, under the header: 280 px (`INSPECTOR_WIDTH`; up to 360 px at text size 18), a border at its left, its blocks in Top, the room left (Lineage and Chats) and Bottom. The header’s panel button shows or hides it (`agent::ToggleThreadDetails`); every thread opens with it shown, and hiding isn’t remembered (`is_inspector_open: true` on each `AgentView`). It is a card in one case only: where it would leave the conversation narrower than 560 px (`MIN_INSPECTOR_CONVERSATION_WIDTH`) it hides, and the button floats it over the conversation, 12 px in from the top right (`INSPECTOR_GAP`), until a click outside or Escape. Until December 8 it was always a floating card, 272 px; `design/thread-panel` topic 1 A docked it. t3code has no docked column and no switch: its details are always this card (`ThreadDetailsCard`), shown by the header’s button, or a popover where it doesn’t fit.

**A. t3code’s card** (from t3code’s ThreadDetailsCard (threadDetailsCardLayout.ts)): A 280 px card 12 px in from the conversation’s top right, 16 px corners, as tall as its blocks and never taller than the view less 24 px (Lineage scrolls inside). It stays open; the conversation’s column moves left to stay 32 px clear of it (t3code’s `DETAILS_CARD_CLEARANCE`), and where even that doesn’t fit it becomes today’s popover.

## 2. Switching between card and docked: A. A setting in Settings › Appearance

*Agent panel*

**Today:** The thread panel is a column docked at the thread’s right, under the header: 280 px (`INSPECTOR_WIDTH`; up to 360 px at text size 18), a border at its left, its blocks in Top, the room left (Lineage and Chats) and Bottom. The header’s panel button shows or hides it (`agent::ToggleThreadDetails`); every thread opens with it shown, and hiding isn’t remembered (`is_inspector_open: true` on each `AgentView`). It is a card in one case only: where it would leave the conversation narrower than 560 px (`MIN_INSPECTOR_CONVERSATION_WIDTH`) it hides, and the button floats it over the conversation, 12 px in from the top right (`INSPECTOR_GAP`), until a click outside or Escape. Until December 8 it was always a floating card, 272 px; `design/thread-panel` topic 1 A docked it. So there is nothing to switch: the width of the window decides. t3code has no such switch either (its details are always a card); what it makes optional is the card’s content, in Settings › Appearance (`ThreadDetailsItemsRow`) and the card’s right-click menu.

**A. A setting in Settings › Appearance** (from t3code’s Settings rows for the details card (ThreadDetailsItemsRow); agentZ’s Settings › Subthreads › Where they open): A row “Thread panel” with Docked | Card, for every thread. The header’s button keeps showing and hiding whichever it is.

## 3. The handle between panels: A. Zed’s invisible edge

*Resizing*

**Today:** Only two edges drag today. The Changes panel’s left edge (`diff-resize-edge`, a 6 px strip, `RESIZE_EDGE_SIZE`, as Zed’s docks; nothing drawn, only the cursor) sets its width from 280 px (`MIN_DIFF_PANEL_WIDTH`) up to what leaves the thread 320 px (`MIN_THREAD_WIDTH`); it opens 520 px wide. The terminal drawer’s top edge sets its height from 100 px (`MIN_DRAWER_HEIGHT`; 280 px to start). Everything else is fixed: the sidebar 290 px (`SIDEBAR_WIDTH`; ⌘B hides it), the thread panel 280 px (`INSPECTOR_WIDTH`), a subthread’s side panel 400 px (`SIDE_THREAD_WIDTH`). In the Workspaces view the panes’ dividers drag (`DraggedSplit`). Nothing folds by dragging, and a double-click on an edge does nothing.

**A. Zed’s invisible edge** (from Zed’s docks (dock.rs, RESIZE_HANDLE_SIZE); agentZ’s Changes edge today): A 6 px strip over each border, nothing drawn: the cursor turns to ↔ and the border follows the drag. It stops at the panel’s minimum; a double-click puts the panel back to its default width.

## 4. When they don’t all fit: B. Shrink first, then hide

*Resizing*

**Today:** Each panel has its own rule. The thread panel hides once the conversation would be under 560 px beside it (then its button floats it as a card). A subthread opens in the main view where the 400 px side panel would leave under 400 px. Changes narrows to 280 px, and fills the thread’s area where it would leave the thread under 320 px. The sidebar becomes a drawer in a narrow window. So at 1440 px, opening Changes (520) leaves the thread 630 px and the thread panel hides.

**B. Shrink first, then hide** (from VS Code’s grid; Zed’s docks clamp before they close): Before anything hides, the panels shrink toward their minimums, the tabbed panel first, then the agent panel, then the sidebar (360, 240, 220), and grow back as room returns; the widths you set are kept. Only when the minimums don’t fit does A’s order apply.

## 5. What remembers the widths: B. Each thread’s own, saved + also A. One width per panel, saved

*Resizing*

**Today:** Only the Changes panel has a width to remember, and each thread keeps its own, with whether it’s shown and full screen, for as long as the app runs (`Shell::diff_layouts`); a relaunch starts every thread at 520 px, closed. The drawer’s height lasts as long as its thread’s view. Whether the sidebar is hidden is saved in the settings (`is_sidebar_hidden`).

**B. Each thread’s own, saved** (from agentZ’s Changes layout today (Shell::diff_layouts), kept across launches): The sidebar has one width; the agent panel and the tabbed panel are remembered per thread, as Changes is now, and saved with the thread so they come back after a relaunch.

**Also take from A. One width per panel, saved** (from Zed’s docks; t3code’s chat_thread_sidebar_width and preview-panel-width in local storage): The sidebar, the agent panel and the tabbed panel each have one width for the whole app, saved in the settings on this device. Every thread shows them at those widths; which panels a thread has open stays its own.

**Comment on B:** default one, but both are saved in the device doesn't move to another device

**Comment on A:** lets make this an optional one

## 6. What opens in it: B. Subthreads + A. Changes + C. Side chats + D. Other threads + E. Files + F. Terminal

*Tabbed panel · pick any*

**Today:** There is no tabbed panel. Three separate things open at a thread’s right. The Changes panel (⌘D, the panel’s Changes row; `diff_panel.rs`, held by `Shell`), right of everything, 520 px, with its own full-screen button. A subthread or subchat clicked in Lineage opens in a 400 px side panel that takes the thread panel’s place (`agent_view/side_thread.rs`: its agent’s logo, title, time, Open Full Screen and ×, over its conversation and composer), one at a time. The terminal is a drawer under the conversation (⌘J). Any other thread opens only in the main view, replacing the one there. Files open outside the app, in the editor picked in Open in (`open_in_editor.rs`). t3code’s right panel is the model (`RightPanelTabs`, `rightPanelStore.ts`): one tabbed panel whose tabs are the diff, files, a file, a side chat or subagent, a terminal, a browser preview.

**B. Subthreads** (from agentZ’s subthread side panel today; t3code’s thread surface): A subthread opens as a tab with its conversation and its own composer, in place of the 400 px side panel; several can be open, each tab showing its state.

**A. Changes** (from agentZ’s Changes panel today; t3code’s diff surface): Today’s Changes panel as a tab: its scope menu, files, hunks, Viewed and Revert as they are. ⌘D and the panel’s Changes row open or select the tab.

**C. Side chats** (from t3code’s side chat (useSideChat.ts), which opens in its right panel): A subchat (/btw, Start Subchat, a row in Chats) opens as a tab beside the thread it asks about, with its composer focused.

**D. Other threads** (from your ask; new (Zed opens any item in a pane; t3code only its linked threads)): Any thread from the sidebar can show as a tab: live, with its composer, its requests answerable there. Its tab carries its agent’s icon and attention state.

**E. Files** (from t3code’s file surface; Zed’s editor tabs): A file opened from the explorer, a file link in the conversation or a diff’s header opens as a tab in the viewer (its own topic).

**F. Terminal** (from t3code’s terminal surface; not in your list): The thread’s terminals as tabs here, beside the bottom drawer or in place of it (⌘J would select the tab).

## 7. Where a subthread or side chat opens: A. The setting stays: Tab or Main view

*Tabbed panel*

**Today:** Settings › Subthreads › Where they open (`subthread_open_target`; `design/composer-subthreads` topic 6 C, t3code’s `sideThreadOpenTarget`): Side panel (the default) or Main view. A click on a subthread or subchat opens it there; ⌘-click or a middle click opens it in the other place. The side panel is 400 px in the thread panel’s place, one thread at a time, and has Open Full Screen; it falls back to the main view in a Workspaces pane or where the view is under 800 px. A new /btw subchat always opens in the main view (a subthread in the main view today).

**A. The setting stays: Tab or Main view** (from agentZ today (Settings › Subthreads › Where they open); t3code’s sideThreadOpenTarget): The setting’s “Side panel” becomes “Tab”. A click opens the subthread or side chat as a tab in the tabbed panel (opening the panel if it’s closed); ⌘-click or a middle click opens it in the main view, with the breadcrumb header. With Main view selected, the two swap.

## 8. The tab bar: A. Workspaces’ tabs

*Tabbed panel*

**Today:** The only tab bar is the Workspaces view’s (`spaces_view/tabs.rs`): 36 px, as every toolbar, tabs with a state dot and a name, a border at each tab’s right, the selected one on the editor’s background, + at the end; a dragged tab slides along the bar, raised. The Changes panel and the subthread side panel each have a 36 px header of their own instead.

**A. Workspaces’ tabs** (from agentZ’s Workspaces tab bar (spaces_view/tabs.rs); Zed’s TabBar): The Workspaces bar: 36 px, so its border lines up with the thread’s header and the sidebar’s search; each tab its kind’s icon (a spinner or dot for a thread’s state) and title, × on the selected one and on hover; +, then Split, Full Screen and Close at the right. Tabs slide when dragged, as there.

## 9. Whose tabs they are: A. Each thread’s own

*Tabbed panel*

**Today:** Each thread keeps its own right side: its Changes panel as it was left, shown or hidden (`Shell::diff_layouts`), and its side panel’s subthread (`AgentView::side_thread`). Switching threads in the sidebar switches both. Nothing from one thread shows beside another.

**A. Each thread’s own** (from t3code’s rightPanelStore (surfaces by thread); agentZ’s Changes layout today): Every thread has its own tabs, selected tab and open state. Switching threads switches the whole panel; coming back finds it as you left it.

## 10. Dragging a thread into the panel: A. The whole panel takes the drop

*Threads beside threads*

**Today:** A thread’s card drags in the sidebar (`sidebar/drag.rs`, `DraggedThread`): raised, it slides among the cards to reorder, pin or unpin (Pinned, Active and Archived show as places to drop), and it stays in the sidebar’s column however far right the pointer goes. With the pointer over the open thread, its composer washes accent, and letting go there makes the dragged thread an @-mention (`mention_dropped_thread`). Nowhere else takes it: there is no way to see a second thread beside the open one outside the Workspaces view, where a pane’s header drags over a 3×3 grid (`pane_drop_edge`). t3code’s right panel takes no dropped threads either (only files dropped on the chat).

**A. The whole panel takes the drop** (from Zed (a tab or project entry dropped anywhere on a pane); the closed-panel outline is new): While a card is held, the tabbed panel washes accent and says “Open beside”; dropping anywhere on it adds the thread as a new tab, selected. With the panel closed, its outline appears at the window’s right edge as the drag starts, and dropping there opens it.

## 11. Several tabs at once on a big screen: A. Workspaces’ split panes, with tabs

*Threads beside threads*

**Today:** Beside a thread, one thing shows at a time: Changes or one subthread. The Workspaces view is where several show: a tab is a tree of split panes (`agentz_protocol::layout`, herdr’s `TileLayout`), each pane with a header and Split Right, Split Down, Zoom and Close; dividers drag; a pane’s header drags onto another pane’s edge or middle. A pane there holds one shell or thread, not tabs.

**A. Workspaces’ split panes, with tabs** (from agentZ’s Workspaces panes (agentz_protocol::layout); Zed’s panes): The panel is a tree of groups, as a Workspaces tab is a tree of panes: each group has its own tab bar with Split Right, Split Down, Zoom and Close; dividers drag; a tab drags to another group’s bar or edge. The focused group has the accent outline.

## 12. Where the explorer lives in the agent panel: None of these

*Files*

**Today:** Nothing yet: agentZ never shows a project’s files. The thread panel has the folder (This Mac, with Reveal in Finder) and Open in, which opens the checkout in an editor (`open_in_editor.rs`, ⇧⌘O). A file path in the conversation or a tool call, and a file’s header in Changes, open that file in the editor too. Files are listed only as you type @ in the composer (`mention_menu.rs`: Files & Directories, fuzzy, flat). Zed’s file icons are already in the app (`assets/icons/file_icons`, 96 of them, picked by the icon theme; tool calls use them, `tool_calls.rs`). t3code’s explorer is a tab of its right panel (the `files` surface, `FileBrowserPanel`): a resizable tree column (256 px; 160–560) beside the file it shows.

**Note:** i want File Explorer button somewhere (draggable like other items, and it opens, and shows the file exploerer in the agent panel (as a hole with back button or soething somehwere)

## 13. The tree’s rows: A. Zed’s project panel

*Files*

**Today:** Nothing yet: agentZ never shows a project’s files. The thread panel has the folder (This Mac, with Reveal in Finder) and Open in, which opens the checkout in an editor (`open_in_editor.rs`, ⇧⌘O). A file path in the conversation or a tool call, and a file’s header in Changes, open that file in the editor too. Files are listed only as you type @ in the composer (`mention_menu.rs`: Files & Directories, fuzzy, flat). Zed’s file icons are already in the app (`assets/icons/file_icons`, 96 of them, picked by the icon theme; tool calls use them, `tool_calls.rs`).

**A. Zed’s project panel** (from Zed’s project panel (project_panel.rs; file_icons, folder icons, git_status, indent_size 20)): 24 px rows, 20 px indent with faint guides, folder icons and the icon theme’s file icons, no chevrons. Git status colors the name: modified amber, added green, ignored dim; a folder takes the color of what changed inside.

## 14. Finding a file: D. Flat fuzzy results

*Files*

**Today:** Nothing yet: agentZ never shows a project’s files. The thread panel has the folder (This Mac, with Reveal in Finder) and Open in, which opens the checkout in an editor (`open_in_editor.rs`, ⇧⌘O). A file path in the conversation or a tool call, and a file’s header in Changes, open that file in the editor too. Files are listed only as you type @ in the composer (`mention_menu.rs`: Files & Directories, fuzzy, flat). Zed’s file icons are already in the app (`assets/icons/file_icons`, 96 of them, picked by the icon theme; tool calls use them, `tool_calls.rs`). Go To (⌘P) finds workspaces, tabs, panes and threads, and what threads said, not files.

**D. Flat fuzzy results** (from agentZ’s @ menu (mention_menu.rs, Files & Directories); Zed’s file finder): The field of A, but typing replaces the tree with a flat ranked list: the name, then its folder dimmed, matched letters marked, as @ lists files. Arrows and Enter open one.

## 15. The file viewer: read-only or not: B. Read-only, with lines you can send to the agent

*Files*

**Today:** Nothing yet: agentZ never shows a project’s files. The thread panel has the folder (This Mac, with Reveal in Finder) and Open in, which opens the checkout in an editor (`open_in_editor.rs`, ⇧⌘O). A file path in the conversation or a tool call, and a file’s header in Changes, open that file in the editor too. Files are listed only as you type @ in the composer (`mention_menu.rs`: Files & Directories, fuzzy, flat). Zed’s file icons are already in the app (`assets/icons/file_icons`, 96 of them, picked by the icon theme; tool calls use them, `tool_calls.rs`). The pieces that exist: syntax highlighting for the conversation’s code blocks (tree-sitter grammars and Zed’s highlight queries, `markdown/src/language`), and a text input for the composer (`text_input`). Zed’s `editor` crate isn’t among the crates agentZ copies.

**B. Read-only, with lines you can send to the agent** (from t3code’s quote selection (ReadOnlySourceQuoteSelection, fileCommentAnnotations); Zed’s “add selection to thread”): A, and selecting lines offers Add to prompt (⌘L): the composer gets a mention of the file and lines (pay.ts:12–16), so “change this” points at the code.

**Comment on B:** plus markdown preview (if md, and preview by default)
