# Model Picker & Usage Popover: design decisions

Picked on the design board (`design/model-picker-4/`, see `design/README.md`). Each section is the spec for that part: build the picked option as described, with the comments applied. Generated from `choices.json`; don't edit by hand.

## 1. Popover structure & agent switcher: Not decided yet

*Model Picker*

**Today:** A 2-column popover with a 100 px left rail packed with usage percentages (`63%`, `78%`, `4%`, dimmed `Dec 13`), pool usage headings (`5h 78% · Wk 34%`), per-model `93%` badges, and an Effort + footer stack that disappears on Favorites or agents without Effort — making the popover jump in height every time you switch tabs.

## 2. Where and how Effort selection lives: Not decided yet

*Model Picker*

**Today:** A full-width bordered 5-segment Effort bar (`Low | Medium | High | Xhigh | Max`) with an `Effort Opus 5.5` header sits inside the bottom of the model picker. It adds ~62 px of boxed chrome to agents that support Effort and vanishes completely on Favorites or models without Effort.

## 3. Surface, rows & spacing (Neutral Dark): Not decided yet

*Model Picker*

**Today:** Inherits Zed’s generic `elevation_3` chrome: tight 28 px rows, 11–12 px muted labels, hard opaque borders between sections, and smaller radius — making it look visually disconnected from the Neutral Dark composer card (`#272b33`, 14–16 px radius, comfortable 14 px typography).

## 4. Model switches & Manage (Fast, Ultracode, Manage…): Not decided yet

*Model Picker*

**Today:** A boxed bottom toolbar packs a two-segment `[Standard | Fast]` pill, an `Ultracode` toggle pill, and `⚙ Manage…` on agent tabs — and disappears completely on the Favorites tab.

## 5. Usage popover layout & pool grouping: Not decided yet

*Usage Popover*

**Today:** `UsagePopover` flattens every pool into each row’s label (`5-hour · Ge…`, `Weekly · Gem…`, `Weekly · Clau…`) inside a narrow 140 px left column, squishing the progress bars and breaking row alignment whenever `~5% spare` stacks under `resets in 21h 25m`.

## 6. Header, pace indicator & footer: Not decided yet

*Usage Popover*

**Today:** Header shows the avatar and email with no divider separating it from the rows; `~5% spare` stacks below the reset time; footer puts `Read 23m ago` on the left and `↻ Refresh` on the right with no hairline separator.
