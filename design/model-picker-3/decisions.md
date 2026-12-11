# Model picker & composer (round 3): design decisions

Picked on the design board (`design/model-picker-3/`, see `design/README.md`). Each section is the spec for that part: build the picked option as described, with the comments applied. Generated from `choices.json`; don't edit by hand.

## 1. Unified popover layout: B. t3code 3-column card: left icon rail + models + docked Effort column

*Popover shape*

**Today:** Two floating menus side by side (agents/favorites on the left, models + search + Effort + switches on the right) plus a third floating Effort submenu. Separate menus invite diagonal mouse misses and take up a lot of width.

**B. t3code 3-column card: left icon rail + models + docked Effort column** (from t3code ModelPickerContent + ModelPickerSidebar): One ~510 px popover: narrow 44 px icon rail on the left (★ Favorites, each agent/account with usage bar, Settings at bottom), search + scrollable models in the middle, and a dedicated Effort column on the right with full vertical level names.

## 2. Multiple accounts and usage in the tab bar: C. Icon + exact % pill on every tab

*Agents & usage*

**Today:** Each account of a multi-account agent (like three Devin accounts) has its own colored badge and usage percentage (4%, 3%, Dec 13).

**C. Icon + exact % pill on every tab** (from dashboard tabs): Each tab in the top bar shows the agent/account icon with its remaining % right beside it (“100%”, “15%”, “4%”, “3%”, “Dec 13”). Full email appears on hover.

## 3. Effort control style: A. Segmented pill bar with header (“Effort   Opus 5.5”)

*Bottom controls*

**Today:** Effort is a row (“Effort High ›”) at the bottom of the models menu that opens a third floating submenu.

**A. Segmented pill bar with header (“Effort   Opus 5.5”)** (from t3-clawd model-picker.gif): A quiet “Effort” + active model header above a full-width rounded segmented track (Low · Medium · High · Xhigh · Max). One click switches effort with immediate highlight.

## 4. Bottom toolbar (Fast mode, Ultracode, Manage): B. “[Standard | Fast]” pill pair + “[Ultracode]” pill + “Manage…”

*Bottom controls*

**Today:** Plain switch rows (“Fast mode”, “Ultracode”) stacked above a divider and “Manage Models…”.

**B. “[Standard | Fast]” pill pair + “[Ultracode]” pill + “Manage…”** (from t3-clawd exact footer (no bolt)): Matches t3-clawd’s footer bar directly (without the bolt icon before Fast): a two-segment “Standard | Fast” pill, an “Ultracode” toggle pill, and “⚙ Manage…” at the right.

## 5. Initial tab and search scope: A. Open on current agent; typing searches across all agents

*Search & favorites*

**Today:** Opening the picker shows the current agent’s models with search scoped only to that agent.

**A. Open on current agent; typing searches across all agents** (from t3code + current-agent focus): Clicking the chip opens directly on the current thread’s agent/account tab (so its models and Effort are right in front of you; ★ Favorites is the first tab one click away, and ⌘1–⌘9 still work globally). Typing in “Search models…” immediately searches every agent & account at once, showing each match’s icon and account name.

## 6. Composer footer & item placement: B. t3code balanced: attach, model & mode (with icon) on left; mic & send on right

*Composer*

**Today:** Inside the card: bare “+”, “Λ Gemini 4 Neon · High ⌄” and bare “YOLO ⌄” at the left; a smaller muted mic icon and a big blue paper-plane circle at the right. Machine and branch sit in a strip below.

**B. t3code balanced: attach, model & mode (with icon) on left; mic & send on right** (from t3code ComposerFooterControls): Every control aligns on one 30 px baseline inside the card: paperclip (28 px hover circle), model chip (“✻ Opus 5.5 · High ⌄”), and mode chip with icon (“⊘ YOLO ⌄”) on the left; matched 30 px mic circle and crisp high-contrast ↑ Send circle on the right. Machine & branch stay quiet below.

## 7. Send, Stop and Steer buttons: A. High-contrast ↑ circle + Steer pill & soft-red ■ circle while working

*Composer*

**Today:** A blue circular paper-plane button when ready to send, and a tinted red square Stop button while working.

**A. High-contrast ↑ circle + Steer pill & soft-red ■ circle while working** (from t3code ComposerPrimaryActions): Ready to send: crisp light foreground circle with dark ↑ arrow (dimmed when empty). While working: soft-red circular ■ Stop button; when you type mid-turn, a “Steer ↵” pill appears beside Stop.

## 8. Dictation button (idle & listening): A. Matched 30 px mic circle → compact red live-bars pill while listening

*Composer*

**Today:** A small 22 px muted microphone IconButton sitting beside the 30 px Send button.

**A. Matched 30 px mic circle → compact red live-bars pill while listening** (from t3code / macOS voice button): At rest: a crisp 30 px circular ghost button with a centered mic icon matching Send’s exact height. While listening: expands smoothly into a soft-red pill with live audio level bars and a stop icon.

## 9. Attach button and Mode chip: A. Paperclip icon + Mode chip with status icon (tinted in Plan mode)

*Composer*

**Today:** Bare “+” button for adding files/images/threads, and plain text “YOLO ⌄” for the agent’s permission mode.

**A. Paperclip icon + Mode chip with status icon (tinted in Plan mode)** (from t3code & t3-clawd): Replace bare “+” with a crisp paperclip in a 28 px hover circle; give the Mode chip a small mode icon (“⊘ YOLO ⌄”, “🛡 Ask ⌄”, tinted blue/amber when in “Plan ⌄” so plan mode stands out immediately).
