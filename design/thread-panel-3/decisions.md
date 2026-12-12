# Thread Panel 3: design decisions

Picked on the design board (`design/thread-panel-3/`, see `design/README.md`). Each section is the spec for that part: build the picked option as described, with the comments applied. Generated from `choices.json`; don't edit by hand.

## 1. Where arranging happens: A. The right-click menu is the sortable list

*Arranging*

**Today:** A right-click anywhere in the panel opens Zed’s context menu at the pointer, “Choose what to show” (t3code’s `ThreadDetailsItemsMenu`): the header “Show in thread details”, a check for each of the ten blocks (Machine and folder, Open in editor, Branch, Commit, Changes, Servers, Lineage, Chats, Usage limits, Machine load), a line, and Reset to default, dimmed while nothing differs from the default. A click toggles one block and closes the menu. Order is set only in the panel: a block’s grip shows in its section’s 10 px gutter on hover, and its first row’s icon drags it too; an accent line shows where it lands. Top or foot isn’t a choice: Usage limits and Machine load sit in the foot only while they end the order; dragged above another block, they join the rows above and scroll with them.

**A. The right-click menu is the sortable list** (from new, on Zed’s ContextMenu and t3code’s checklist): The same right-click opens the same menu at the pointer, now laid out as the panel is: a “Top” header with its blocks, a “Bottom” header with the foot’s, each row with a grip (on hover), its check, its icon and its name, then Reset to default. Dragging a row moves the block; a click on a row toggles it. The menu stays open while you arrange, and closes on Escape or a click outside, as Zed’s menus do.

## 2. The sortable list: C. An eye at the right; grips always shown

*Arranging*

**Today:** The menu’s rows are Zed’s toggleable entries: a check at the start and the block’s name, no icon, no grip. In the panel, a dragged block leaves a 40% copy where it was, a raised row with its grip and name follows the pointer, and a 2 px accent line marks where it lands (below the target when it moves down, above when it moves up).

**C. An eye at the right; grips always shown** (from new (layer lists in design tools)): Each row: an always-shown grip, the icon, the name, and an eye at the right that hides it (crossed out when hidden). Hidden rows stay in place, dimmed.

## 3. Top and Bottom: A. Two labeled groups you drag between

*Top and Bottom*

**Today:** There are no parts to choose. The panel draws the blocks in the saved order (`AppSettings::thread_panel_order`); Usage limits and Machine load (`at_foot`) sit in a foot under a line at the panel’s bottom only while they end that order, and any other block is always above. So a Branch can’t be pinned to the foot, and a meter moved up loses its place there.

**A. Two labeled groups you drag between** (from new, Zed’s menu headers): The list has a “Top” and a “Bottom” header. Dragging a row under Bottom pins the block to the panel’s foot; above, it’s in the top part. Any block can go to either part (Lineage and Chats: topic 4). The meters start in Bottom, as today, and in Top they’re ordinary sections. An empty part keeps its header and shows a dashed “Drag a block here” slot so it stays a drop target.

## 4. Lineage and Chats, which take the room left: B. A middle part of their own

*Top and Bottom*

**Today:** Lineage and Chats (`fills`) take whatever height the panel has left between the blocks above them and the foot, and scroll there with a scrollbar; a Lineage with 30 subthreads doesn’t push the foot away. Every other block keeps its own height.

**B. A middle part of their own** (from new): The list has three headers that match the panel: Top, “Fills the rest” (Lineage and Chats, which can be reordered there and only there) and Bottom. The other blocks go in Top or Bottom.

## 5. Dragging in the panel itself: A. Keep them, across the parts

*The panel*

**Today:** Each block has a grip in its section’s 10 px gutter, clear until the block is hovered, and its first row’s icon drags it too (the user’s ask of December 9, 2026). Dropping a meter above another block moves it out of the foot.

**A. Keep them, across the parts** (from agentZ’s panel today): The grips and icons still drag in the panel. A block dropped among Bottom’s blocks joins Bottom, and one dropped above them joins Top: the same setting the menu edits.

## 6. Reset and feedback: A. Reset to default + B. The panel changes live

*The panel · pick any*

**Today:** Reset to default ends the menu, dimmed while the order and every check are the defaults; it clears both. A check closes the menu, so the panel updates behind it; a drag in the panel saves on drop.

**A. Reset to default** (from t3code (today’s)): Reset to default stays at the list’s end, dimmed while nothing differs: it brings back the default order, Top and Bottom parts and every block.

**B. The panel changes live** (from macOS’s toolbar customization): Each check and drop saves at once and the panel beside the open menu redraws, so you see where a block lands while you keep arranging; the menu stays open, and opens beside the panel’s left edge rather than over it, so the panel stays in view.
