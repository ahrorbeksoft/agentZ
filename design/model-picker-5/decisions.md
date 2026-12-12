# Model Picker (t3code 3-Column & Mode Inside): design decisions

Picked on the design board (`design/model-picker-5/`, see `design/README.md`). Each section is the spec for that part: build the picked option as described, with the comments applied. Generated from `choices.json`; don't edit by hand.

## 1. 3-column card & icon rail: Not decided yet

*Model Picker*

**Today:** A 2-column popover with a 100 px usage-heavy left rail (`28%`, `50%`, `4%`, dimmed `Dec 13`), pool usage headings (`5h 78% · Wk 34%`), per-model `93%` badges, and a boxed bottom Effort strip that disappears on Favorites or non-Effort models — resizing the popover height on tab switches.

## 2. One Mode control inside the picker (fixing t3code’s duplicate access bug): Not decided yet

*Model Picker*

**Today:** In latest t3code (`ComposerModelEffort.tsx`), ACP `Session Mode` renders as an `OptionMenuRow` in the right column and a separate `PermissionsMenu` (`Full access ⌃` / `Supervised ⌃`) renders in `ComposerPickerFooter` — creating two competing access/mode controls inside the same popup. Meanwhile in agentZ today, Mode sits permanently in the composer footer even though people rarely change it.

## 3. Right column on Favorites, Search & models without Effort: Not decided yet

*Model Picker*

**Today:** Today, switching to Favorites or a model without Effort removes the entire Effort section, visibly collapsing the popover height and shifting controls under the cursor.

## 4. Composer footer once Mode moves inside the picker: Not decided yet

*Composer*

**Today:** The composer footer permanently shows a separate Mode selector chip beside the model chip, even though most threads stay in your default mode (`YOLO` / `Auto`) and rarely change.

## 5. Multi-account icons & row details in rail + list: Not decided yet

*Accounts & Rows*

**Today:** Multi-account agents (like two Claude or two Antigravity accounts) currently show monochrome white logos inside colored rounded squares, while single-account agents show full-color brand logos.
