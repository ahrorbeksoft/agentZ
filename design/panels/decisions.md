# Panels: design decisions

Picked on the design board (`design/panels/`, see `design/README.md`). Each section is the spec for that part: build the picked option as described, with the comments applied. Generated from `choices.json`; don't edit by hand.

## 1. The panel as a card: Not decided yet

*Agent panel*

**Today:** The thread panel is a column docked at the thread’s right, under the header: 280 px (`INSPECTOR_WIDTH`; up to 360 px at text size 18), a border at its left, its blocks in Top, the room left (Lineage and Chats) and Bottom. The header’s panel button shows or hides it (`agent::ToggleThreadDetails`); every thread opens with it shown, and hiding isn’t remembered (`is_inspector_open: true` on each `AgentView`). It is a card in one case only: where it would leave the conversation narrower than 560 px (`MIN_INSPECTOR_CONVERSATION_WIDTH`) it hides, and the button floats it over the conversation, 12 px in from the top right (`INSPECTOR_GAP`), until a click outside or Escape. Until December 8 it was always a floating card, 272 px; `design/thread-panel` topic 1 A docked it. t3code has no docked column and no switch: its details are always this card (`ThreadDetailsCard`), shown by the header’s button, or a popover where it doesn’t fit.

## 2. Switching between card and docked: Not decided yet

*Agent panel*

**Today:** The thread panel is a column docked at the thread’s right, under the header: 280 px (`INSPECTOR_WIDTH`; up to 360 px at text size 18), a border at its left, its blocks in Top, the room left (Lineage and Chats) and Bottom. The header’s panel button shows or hides it (`agent::ToggleThreadDetails`); every thread opens with it shown, and hiding isn’t remembered (`is_inspector_open: true` on each `AgentView`). It is a card in one case only: where it would leave the conversation narrower than 560 px (`MIN_INSPECTOR_CONVERSATION_WIDTH`) it hides, and the button floats it over the conversation, 12 px in from the top right (`INSPECTOR_GAP`), until a click outside or Escape. Until December 8 it was always a floating card, 272 px; `design/thread-panel` topic 1 A docked it. So there is nothing to switch: the width of the window decides. t3code has no such switch either (its details are always a card); what it makes optional is the card’s content, in Settings › Appearance (`ThreadDetailsItemsRow`) and the card’s right-click menu.

## 3. The handle between panels: Not decided yet

*Resizing*

**Today:** Only two edges drag today. The Changes panel’s left edge (`diff-resize-edge`, a 6 px strip, `RESIZE_EDGE_SIZE`, as Zed’s docks; nothing drawn, only the cursor) sets its width from 280 px (`MIN_DIFF_PANEL_WIDTH`) up to what leaves the thread 320 px (`MIN_THREAD_WIDTH`); it opens 520 px wide. The terminal drawer’s top edge sets its height from 100 px (`MIN_DRAWER_HEIGHT`; 280 px to start). Everything else is fixed: the sidebar 290 px (`SIDEBAR_WIDTH`; ⌘B hides it), the thread panel 280 px (`INSPECTOR_WIDTH`), a subthread’s side panel 400 px (`SIDE_THREAD_WIDTH`). In the Workspaces view the panes’ dividers drag (`DraggedSplit`). Nothing folds by dragging, and a double-click on an edge does nothing.

## 4. When they don’t all fit: Not decided yet

*Resizing*

**Today:** Each panel has its own rule. The thread panel hides once the conversation would be under 560 px beside it (then its button floats it as a card). A subthread opens in the main view where the 400 px side panel would leave under 400 px. Changes narrows to 280 px, and fills the thread’s area where it would leave the thread under 320 px. The sidebar becomes a drawer in a narrow window. So at 1440 px, opening Changes (520) leaves the thread 630 px and the thread panel hides.

## 5. What remembers the widths: Not decided yet

*Resizing*

**Today:** Only the Changes panel has a width to remember, and each thread keeps its own, with whether it’s shown and full screen, for as long as the app runs (`Shell::diff_layouts`); a relaunch starts every thread at 520 px, closed. The drawer’s height lasts as long as its thread’s view. Whether the sidebar is hidden is saved in the settings (`is_sidebar_hidden`).

## 6. What opens in it: Not decided yet

*Tabbed panel · pick any*

**Today:** There is no tabbed panel. Three separate things open at a thread’s right. The Changes panel (⌘D, the panel’s Changes row; `diff_panel.rs`, held by `Shell`), right of everything, 520 px, with its own full-screen button. A subthread or subchat clicked in Lineage opens in a 400 px side panel that takes the thread panel’s place (`agent_view/side_thread.rs`: its agent’s logo, title, time, Open Full Screen and ×, over its conversation and composer), one at a time. The terminal is a drawer under the conversation (⌘J). Any other thread opens only in the main view, replacing the one there. Files open outside the app, in the editor picked in Open in (`open_in_editor.rs`). t3code’s right panel is the model (`RightPanelTabs`, `rightPanelStore.ts`): one tabbed panel whose tabs are the diff, files, a file, a side chat or subagent, a terminal, a browser preview.

## 7. Where a subthread or side chat opens: Not decided yet

*Tabbed panel*

**Today:** Settings › Subthreads › Where they open (`subthread_open_target`; `design/composer-subthreads` topic 6 C, t3code’s `sideThreadOpenTarget`): Side panel (the default) or Main view. A click on a subthread or subchat opens it there; ⌘-click or a middle click opens it in the other place. The side panel is 400 px in the thread panel’s place, one thread at a time, and has Open Full Screen; it falls back to the main view in a Workspaces pane or where the view is under 800 px. A new /btw subchat always opens in the main view (a subthread in the main view today).

## 8. The tab bar: Not decided yet

*Tabbed panel*

**Today:** The only tab bar is the Workspaces view’s (`spaces_view/tabs.rs`): 36 px, as every toolbar, tabs with a state dot and a name, a border at each tab’s right, the selected one on the editor’s background, + at the end; a dragged tab slides along the bar, raised. The Changes panel and the subthread side panel each have a 36 px header of their own instead.

## 9. Whose tabs they are: Not decided yet

*Tabbed panel*

**Today:** Each thread keeps its own right side: its Changes panel as it was left, shown or hidden (`Shell::diff_layouts`), and its side panel’s subthread (`AgentView::side_thread`). Switching threads in the sidebar switches both. Nothing from one thread shows beside another.

## 10. Dragging a thread into the panel: Not decided yet

*Threads beside threads*

**Today:** A thread’s card drags in the sidebar (`sidebar/drag.rs`, `DraggedThread`): raised, it slides among the cards to reorder, pin or unpin (Pinned, Active and Archived show as places to drop), and it stays in the sidebar’s column however far right the pointer goes. With the pointer over the open thread, its composer washes accent, and letting go there makes the dragged thread an @-mention (`mention_dropped_thread`). Nowhere else takes it: there is no way to see a second thread beside the open one outside the Workspaces view, where a pane’s header drags over a 3×3 grid (`pane_drop_edge`). t3code’s right panel takes no dropped threads either (only files dropped on the chat).

## 11. Several tabs at once on a big screen: Not decided yet

*Threads beside threads*

**Today:** Beside a thread, one thing shows at a time: Changes or one subthread. The Workspaces view is where several show: a tab is a tree of split panes (`agentz_protocol::layout`, herdr’s `TileLayout`), each pane with a header and Split Right, Split Down, Zoom and Close; dividers drag; a pane’s header drags onto another pane’s edge or middle. A pane there holds one shell or thread, not tabs.

## 12. Where the explorer lives in the agent panel: Not decided yet

*Files*

**Today:** Nothing yet: agentZ never shows a project’s files. The thread panel has the folder (This Mac, with Reveal in Finder) and Open in, which opens the checkout in an editor (`open_in_editor.rs`, ⇧⌘O). A file path in the conversation or a tool call, and a file’s header in Changes, open that file in the editor too. Files are listed only as you type @ in the composer (`mention_menu.rs`: Files & Directories, fuzzy, flat). Zed’s file icons are already in the app (`assets/icons/file_icons`, 96 of them, picked by the icon theme; tool calls use them, `tool_calls.rs`). t3code’s explorer is a tab of its right panel (the `files` surface, `FileBrowserPanel`): a resizable tree column (256 px; 160–560) beside the file it shows.

## 13. The tree’s rows: Not decided yet

*Files*

**Today:** Nothing yet: agentZ never shows a project’s files. The thread panel has the folder (This Mac, with Reveal in Finder) and Open in, which opens the checkout in an editor (`open_in_editor.rs`, ⇧⌘O). A file path in the conversation or a tool call, and a file’s header in Changes, open that file in the editor too. Files are listed only as you type @ in the composer (`mention_menu.rs`: Files & Directories, fuzzy, flat). Zed’s file icons are already in the app (`assets/icons/file_icons`, 96 of them, picked by the icon theme; tool calls use them, `tool_calls.rs`).

## 14. Finding a file: Not decided yet

*Files*

**Today:** Nothing yet: agentZ never shows a project’s files. The thread panel has the folder (This Mac, with Reveal in Finder) and Open in, which opens the checkout in an editor (`open_in_editor.rs`, ⇧⌘O). A file path in the conversation or a tool call, and a file’s header in Changes, open that file in the editor too. Files are listed only as you type @ in the composer (`mention_menu.rs`: Files & Directories, fuzzy, flat). Zed’s file icons are already in the app (`assets/icons/file_icons`, 96 of them, picked by the icon theme; tool calls use them, `tool_calls.rs`). Go To (⌘P) finds workspaces, tabs, panes and threads, and what threads said, not files.

## 15. The file viewer: read-only or not: Not decided yet

*Files*

**Today:** Nothing yet: agentZ never shows a project’s files. The thread panel has the folder (This Mac, with Reveal in Finder) and Open in, which opens the checkout in an editor (`open_in_editor.rs`, ⇧⌘O). A file path in the conversation or a tool call, and a file’s header in Changes, open that file in the editor too. Files are listed only as you type @ in the composer (`mention_menu.rs`: Files & Directories, fuzzy, flat). Zed’s file icons are already in the app (`assets/icons/file_icons`, 96 of them, picked by the icon theme; tool calls use them, `tool_calls.rs`). The pieces that exist: syntax highlighting for the conversation’s code blocks (tree-sitter grammars and Zed’s highlight queries, `markdown/src/language`), and a text input for the composer (`text_input`). Zed’s `editor` crate isn’t among the crates agentZ copies.
