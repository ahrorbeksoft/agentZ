# Mobile view: design decisions

Picked on the design board (`design/mobile-view/`, served by `design-board`). Each section is the spec for that part: build the picked option as described, with the comments applied. Generated from `choices.json`; don't edit by hand.

**Status: open.** 15 of 16 topics settled; still open: Tablets.

## 1. How the web app becomes a phone app: A. One adaptive GPUI app

*Strategy*

**Today:** agent.1lc.uz is the desktop app compiled to wasm by gpui_web. On a 390px phone it draws the desktop layout: the 290px sidebar stays open and the thread gets ~100px.

**A. One adaptive GPUI app** (from t3code web): The same wasm app reads the viewport’s width and swaps the shell’s layout: one pane, touch sizes and sheets below the phone breakpoint, split panes on tablets.

## 2. Breakpoints: A. Phone, tablet, desktop

*Strategy*

**Today:** None. The web app has the desktop’s one layout at every width; the sidebar is only closed by hand.

**A. Phone, tablet, desktop** (from iOS size classes): Below 640: one pane at a time. 640–1024: list and thread side by side, the sidebar an overlay in portrait. Above 1024: today’s desktop layout.

## 3. Header and switching views: B. Two-row header

*Navigation*

**Today:** A 36px title bar: sidebar toggle, “All projects” menu and the Agents | Workspaces switch; Settings and Usage in the sidebar footer. No account in the header.

**B. Two-row header** (from t3code desktop): Row one: project switcher and avatar; row two: Agents | Workspaces as a full-width segmented control, always visible.

## 4. Thread list and getting into a thread: C. Needs you, then the rest

*Navigation*

**Today:** The sidebar is a fixed 290px column beside the thread; at 390px it leaves the thread almost no room.

**C. Needs you, then the rest** (from herdr attention): The home screen sorts into three sections: Needs you (approvals, questions), Running, and Recent; a thread pushes in as in A.

## 5. Tablets: Not decided yet

*Navigation*

**Today:** The desktop layout: the 290px sidebar and the thread, desktop-sized; fine in landscape, cramped in portrait.

## 6. The conversation at 390px: A. Full-width text, folded work

*Thread*

**Today:** The desktop thread: centred column up to 850px with 40px side padding, 14px text, every tool call on its own line.

**A. Full-width text, folded work** (from Zed + t3code mobile): The agent’s text spans the width with 14px margins; your messages are bubbles at the right; a turn’s tool calls fold into one “Read 3 files, searched 2 times” line.

**Comment on A:** just like how deskop works, fold only after when finish, grouping and everything the same

## 7. Tool calls and diffs on a phone: A. Inline, scrolls sideways

*Thread*

**Today:** A tool call opens in place; its diff is a desktop-width block with long lines cut off at the edge.

**A. Inline, scrolls sideways** (from Zed): The diff opens inside the card at 12px mono; long lines scroll horizontally within it.

## 8. The composer and the keyboard: A. One line until focused

*Composer*

**Today:** The desktop composer bar: a text area over a row of chips (+, agent, account, usage, context ring, mode, model, effort, Send). On a phone the chips overflow.

**A. One line until focused** (from t3code web): At rest a single pill (+, “Message…”, mic, send); focused, it grows to the full composer with its controls, docked on the keyboard.

## 9. Agent, model and effort pickers; attachments and voice: A. One chip, one settings sheet

*Composer*

**Today:** Each chip opens a desktop popover menu above it (agent and account, model, effort, mode); + opens Add Context; dictation is the system’s, if any.

**A. One chip, one settings sheet** (from t3code mobile): A single “Opus 5.5 · High” chip opens a sheet with Agent, Model and Thinking together; + opens a sheet of Photo, File, Camera; the mic uses the keyboard’s dictation.

## 10. Approving commands and edits: A. Docked above the composer

*Approvals*

**Today:** An inline card in the thread with small buttons (Allow, Allow Always, Reject) and keyboard hints.

**A. Docked above the composer** (from t3code web): The request docks over the composer with its command and three 44px buttons in thumb reach, as t3code’s banner dock does; the thread scrolls freely behind it.

## 11. Questions, plans and attention from elsewhere: A. Question docked, banner for others

*Approvals*

**Today:** Questions are inline cards with option rows; other threads’ attention shows only as dots in the sidebar.

**A. Question docked, banner for others** (from t3code web + herdr): A question docks above the composer with its options as 48px rows; when another thread needs you, a slim banner drops under the header (“Devin on devbox1 needs approval ›”).

## 12. Settings on a phone: A. List that pushes pages

*Settings and dialogs*

**Today:** A Settings tab: a 220px nav of four groups beside the page; rows put the control at the right of a long description.

**A. List that pushes pages** (from iOS Settings / t3code mobile): Settings opens as a grouped list (account at the top); each section pushes its page with a back button; rows stack the control under long text.

## 13. Dialogs: Add Machine, New Thread, Sign In: A. Bottom sheets, full height when long

*Settings and dialogs*

**Today:** Centred modal dialogs 420–560px wide with buttons at the bottom right; on a phone they overflow the sides.

**A. Bottom sheets, full height when long** (from t3code mobile): Short dialogs (Sign In, confirm Archive) are bottom sheets; long ones (Add Machine with its QR scanner, New Thread) open as full-height sheets with Cancel and the action in the header.

## 14. Gestures: A. Swipe back + B. Swipe a thread to archive + C. Long-press for the thread menu + D. Pull to refresh + E. Swipe between Workspaces panes

*Touch · pick any*

**Today:** None: the web app takes clicks and scroll only; hover reveals row buttons, which a phone can’t do.

**A. Swipe back** (from iOS navigation): Swipe from the left edge to go back from a thread or a Settings page to the list (Safari’s own edge swipe is off in a home-screen app).

**B. Swipe a thread to archive** (from iOS Mail): Swipe a row left for Snooze and Archive; a full swipe archives (with Undo).

**C. Long-press for the thread menu** (from iOS context menu): Long-press a row (or a message) to get the desktop’s right-click menu: Rename, Pin, Mark Unread, Fork, Archive.

**D. Pull to refresh** (from iOS / Android lists): Pull the thread list down to reconnect to every machine and reload the list.

**E. Swipe between Workspaces panes** (from herdr): In Workspaces on a phone, one pane fills the screen; swipe sideways to the next pane (terminal, agent, server log).

## 15. Home-screen app and safe areas: A. Manifest, standalone, safe areas

*Touch*

**Today:** A plain page: no manifest or touch icon, no viewport-fit, so “Add to Home Screen” gives a bookmark that opens in Safari with its bars.

**A. Manifest, standalone, safe areas** (from t3code web): A web manifest (standalone, One Dark theme colour, agentZ icons), viewport-fit=cover with interactive-widget=resizes-content, and the header and composer padded by the safe-area insets.

## 16. Desktop-only chrome on touch screens: A. Hover buttons become visible or long-press + B. No keyboard hints + C. No window controls or resize handles + D. Bigger targets everywhere + E. No tooltips; labels instead

*Touch · pick any*

**Today:** The web app shows everything the desktop does: hover-only row buttons, keyboard hints (⌘K, ⌘,), tooltips, resize handles and the window-frame buttons agentZ draws itself on Linux.

**A. Hover buttons become visible or long-press** (from t3code web): Buttons that appear on hover (Pin, Archive on rows; Copy, Edit on messages) move into the long-press menu or show at rest where they matter.

**B. No keyboard hints** (from new): Hide shortcut hints (⌘K, ⌘N, ⌘,) in menus, empty states and tooltips when the device has no hardware keyboard.

**C. No window controls or resize handles** (from new): Drop the title bar’s drawn window buttons and sidebar/pane resize handles on phones and tablets.

**D. Bigger targets everywhere** (from Apple HIG): Under a coarse pointer every tap target is at least 44×44 and text at least 15px (16px in fields, so iOS doesn’t zoom in on focus).

**E. No tooltips; labels instead** (from new): Tooltips can’t show without hover, so icon-only buttons on phones get a text label or move into a labelled menu.
