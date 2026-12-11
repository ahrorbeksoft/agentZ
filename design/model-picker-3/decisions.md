# Model picker & composer (round 3): design decisions

Picked on the design board (`design/model-picker-3/`, see `design/README.md`). Each section is the spec for that part: build the picked option as described, with the comments applied. Generated from `choices.json`; don't edit by hand.

## 1. Unified popover layout: Not decided yet

*Popover shape*

**Today:** Two floating menus side by side (agents/favorites on the left, models + search + Effort + switches on the right) plus a third floating Effort submenu. Separate menus invite diagonal mouse misses and take up a lot of width.

## 2. Multiple accounts and usage in the tab bar: Not decided yet

*Agents & usage*

**Today:** Each account of a multi-account agent (like three Devin accounts) has its own colored badge and usage percentage (4%, 3%, Dec 13).

## 3. Effort control style: Not decided yet

*Bottom controls*

**Today:** Effort is a row (“Effort High ›”) at the bottom of the models menu that opens a third floating submenu.

## 4. Bottom toolbar (Fast mode, Ultracode, Manage): Not decided yet

*Bottom controls*

**Today:** Plain switch rows (“Fast mode”, “Ultracode”) stacked above a divider and “Manage Models…”.

## 5. Initial tab and search scope: Not decided yet

*Search & favorites*

**Today:** Opening the picker shows the current agent’s models with search scoped only to that agent.

## 6. Composer footer & item placement: Not decided yet

*Composer*

**Today:** Inside the card: bare “+”, “Λ Gemini 4 Neon · High ⌄” and bare “YOLO ⌄” at the left; a smaller muted mic icon and a big blue paper-plane circle at the right. Machine and branch sit in a strip below.

## 7. Send, Stop and Steer buttons: Not decided yet

*Composer*

**Today:** A blue circular paper-plane button when ready to send, and a tinted red square Stop button while working.

## 8. Dictation button (idle & listening): Not decided yet

*Composer*

**Today:** A small 22 px muted microphone IconButton sitting beside the 30 px Send button.

## 9. Attach button and Mode chip: Not decided yet

*Composer*

**Today:** Bare “+” button for adding files/images/threads, and plain text “YOLO ⌄” for the agent’s permission mode.
