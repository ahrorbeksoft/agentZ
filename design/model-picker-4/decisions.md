# Model Picker & Usage Popover: design decisions

Picked on the design board (`design/model-picker-4/`, see `design/README.md`). Each section is the spec for that part: build the picked option as described, with the comments applied. Generated from `choices.json`; don't edit by hand.

## 1. Popover structure & agent switcher: A. Sleek 44 px icon rail + clean model list

*Model Picker*

**Today:** A 2-column popover with a 100 px left rail packed with usage percentages (`63%`, `78%`, `4%`, dimmed `Dec 13`), pool usage headings (`5h 78% · Wk 34%`), per-model `93%` badges, and an Effort + footer stack that disappears on Favorites or agents without Effort — making the popover jump in height every time you switch tabs.

**A. Sleek 44 px icon rail + clean model list** (from t3code rail (Neutral Dark)): Strict fixed `388 × 336 px` popover across every tab. A quiet 44 px recessed icon rail holds Favorites and each agent/account icon (colored badges for Devin accounts, zero percentages, zero dimming, full name on hover and in the top-right header). Model rows and group headings are completely free of usage numbers.

## 2. Where and how Effort selection lives: Not decided yet

*Model Picker*

**Today:** A full-width bordered 5-segment Effort bar (`Low | Medium | High | Xhigh | Max`) with an `Effort Opus 5.5` header sits inside the bottom of the model picker. It adds ~62 px of boxed chrome to agents that support Effort and vanishes completely on Favorites or models without Effort.

## 3. Surface, rows & spacing (Neutral Dark): Not decided yet

*Model Picker*

**Today:** Inherits Zed’s generic `elevation_3` chrome: tight 28 px rows, 11–12 px muted labels, hard opaque borders between sections, and smaller radius — making it look visually disconnected from the Neutral Dark composer card (`#272b33`, 14–16 px radius, comfortable 14 px typography).

## 4. Model switches & Manage (Fast, Ultracode, Manage…): Not decided yet

*Model Picker*

**Today:** A boxed bottom toolbar packs a two-segment `[Standard | Fast]` pill, an `Ultracode` toggle pill, and `⚙ Manage…` on agent tabs — and disappears completely on the Favorites tab.

## 5. Usage popover layout & pool grouping: B. Pool tabs at top + spacious 2-line rows

*Usage Popover*

**Today:** `UsagePopover` flattens every pool into each row’s label (`5-hour · Ge…`, `Weekly · Gem…`, `Weekly · Clau…`) inside a narrow 140 px left column, squishing the progress bars and breaking row alignment whenever `~5% spare` stacks under `resets in 21h 25m`.

**B. Pool tabs at top + spacious 2-line rows** (from t3code / Linear segmented tabs): A clean 2-tab switcher under the header (`Gemini Models` | `Claude & GPT`, with a subtle red status dot on `Claude & GPT` because it’s used up) shows one pool at a time with spacious 2-line bars.

## 6. Header, pace indicator & footer: A. Clean separated header & hairline footer

*Usage Popover*

**Today:** Header shows the avatar and email with no divider separating it from the rows; `~5% spare` stacks below the reset time; footer puts `Read 23m ago` on the left and `↻ Refresh` on the right with no hairline separator.

**A. Clean separated header & hairline footer** (from Neutral Dark (app-redesign)): Avatar + `alexu3b@gmail.com` + subtle `AI Pro` pill separated from the body by a `rgba(255,255,255,.08)` hairline; pace note (`~5% spare`) right-aligned on the window’s meta line; dedicated `38 px` hairline footer with `Read 23m ago` and a soft pill `↻ Refresh` button.
