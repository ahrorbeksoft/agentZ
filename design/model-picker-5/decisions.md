# Model Picker (t3code 3-Column & Mode Inside): design decisions

Picked on the design board (`design/model-picker-5/`, see `design/README.md`). Each section is the spec for that part: build the picked option as described, with the comments applied. Generated from `choices.json`; don't edit by hand.

## 1. 3-column card & icon rail: B. t3code 3-column with colored account squares

*Model Picker*

**Today:** A 2-column popover with a 100 px usage-heavy left rail (`28%`, `50%`, `4%`, dimmed `Dec 13`), pool usage headings (`5h 78% · Wk 34%`), per-model `93%` badges, and a boxed bottom Effort strip that disappears on Favorites or non-Effort models — resizing the popover height on tab switches.

**B. t3code 3-column with colored account squares** (from t3code + agentZ account badges): Identical `560 × 356 px` 3-column geometry, right-edge accent indicator, and docked Thinking/Mode column — but keeps agentZ’s existing colored rounded-square account tiles in the rail and rows instead of 2-letter dark corner badges.

## 2. One Mode control inside the picker (fixing t3code’s duplicate access bug): A. Mode & Speed rows in the right column under Effort; zero footer bar

*Model Picker*

**Today:** In latest t3code (`ComposerModelEffort.tsx`), ACP `Session Mode` renders as an `OptionMenuRow` in the right column and a separate `PermissionsMenu` (`Full access ⌃` / `Supervised ⌃`) renders in `ComposerPickerFooter` — creating two competing access/mode controls inside the same popup. Meanwhile in agentZ today, Mode sits permanently in the composer footer even though people rarely change it.

**A. Mode & Speed rows in the right column under Effort; zero footer bar** (from t3code right column (bug fixed)): Matches the user’s screenshot cleanly with zero footer bar and zero duplicate permissions control. Below Effort + hairline: `Mode / YOLO ›` (opens a clean side flyout with `YOLO`, `Plan`, `Ask`, `Auto`), `Speed / Standard ›`, and an inline `Ultracode` switch row when the model offers it. `⚙` Manage Models stays pinned quietly at the bottom of the 44 px left rail.

## 3. Right column on Favorites, Search & models without Effort: A. Quiet "No effort levels" above Mode & Speed; active model on Favorites

*Model Picker*

**Today:** Today, switching to Favorites or a model without Effort removes the entire Effort section, visibly collapsing the popover height and shifting controls under the cursor.

**A. Quiet "No effort levels" above Mode & Speed; active model on Favorites** (from t3code NoEffortRow): Follows t3code’s exact `NoEffortRow`: when the selected model has no Effort levels (e.g. `Haiku 5.5`), the column shows a calm `No effort levels` row above the hairline + `Mode` and `Speed`. On Favorites and Search, the column stays bound to the currently selected model so you can still adjust Effort & Mode without leaving Favorites.

## 4. Composer footer once Mode moves inside the picker: A. Clean model chip; quiet tinted Plan badge appears only in Plan mode

*Composer*

**Today:** The composer footer permanently shows a separate Mode selector chip beside the model chip, even though most threads stay in your default mode (`YOLO` / `Auto`) and rarely change.

**A. Clean model chip; quiet tinted Plan badge appears only in Plan mode** (from t3code + agentZ Plan cue): In everyday default mode (`YOLO` / `Auto`), the composer footer is ultra-clean: `[paperclip]` `[✻ Opus 5.5 · High ⌄]` … `[context ring]` `[↑]`. The moment you switch to Plan (via picker or `⇧Tab`), a quiet violet-tinted `Plan ×` pill appears right beside the chip so you can see and exit Plan mode in one click.

## 5. Multi-account icons & row details in rail + list: C. Colored rounded-square tile (agentZ current multi-account badge)

*Accounts & Rows*

**Today:** Multi-account agents (like two Claude or two Antigravity accounts) currently show monochrome white logos inside colored rounded squares, while single-account agents show full-color brand logos.

**C. Colored rounded-square tile (agentZ current multi-account badge)** (from agentZ current): Keeps agentZ’s existing multi-account style: white brand glyph centered inside a rounded square filled with the account’s color — no miniature 2-letter text anywhere in the rail, rows, or composer chip.
