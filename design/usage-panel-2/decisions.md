# The Thread Panel’s Usage Section: design decisions

Picked on the design board (`design/usage-panel-2/`, see `design/README.md`). Each section is the spec for that part: build the picked option as described, with the comments applied. Generated from `choices.json`; don't edit by hand.

## 1. The section’s heading: A. Aligned title, quiet extras

*Usage section*

**Today:** A 28 px row inset 20 px (the bars’ labels start at 14 px): the agent’s logo (one account) or the account’s color avatar (several), the account’s name in muted 12 px, “read 40m ago” in 10 px placeholder once the read is over 15 minutes old, and a bordered 20 px chip naming the pool (“Claude & GPT”) whose tooltip has the other pool’s numbers. Mocked from `usage.rs` (`render_heading`, `render_pool_chip`); the old `usage-panel` images predate it.

**A. Aligned title, quiet extras** (from OpenUsage DashboardProviderSection (title row) + t3code rows’ text color): The mark starts where the row labels do (14 px). The name is in the rows’ text color, medium weight, so it reads as the rows’ title. On the right, in 11 px placeholder: an old read as a clock and “40m” (“Read 40m ago” in its tooltip), and the pool as plain text with a dotted underline (the tooltip with the other pool stays). No border, so nothing looks clickable that isn’t. The plan stays in the popover.

## 2. A window row, and several: A. Calm bars, colored only when it warns

*Usage section*

**Today:** A 28 px row per window: the label (muted 12 px, its column at least 56 px and as wide as the longest label), a 4 px bar of what’s left in `element.background`, a 1.5 px muted tick 8 px tall where even spending would be, and the value (“63%”) in a column at least 36 px wide. Green, amber at 15% or less or ahead of pace, red at 10% or less. Machine load’s rows under it start their bars at the same place. Mocked from `render_meters`.

**A. Calm bars, colored only when it warns** (from t3code UsageRow (ThreadDetailsUsage)): As t3code: a 3 px track in `muted-foreground/20`, the fill in the text color at 80% while it’s healthy, amber or red (bar and value) only when it warns, and a 1 px tick 9 px tall across the bar. The same as Machine load’s muted bars, so the foot reads as one block.

**Comment on A:** show fable on when fable is in use

## 3. A used-up window: A. Faded row, the reset in red

*Usage section*

**Today:** The row keeps its bar: an empty track with only the even-spend tick (at 9% for a weekly window 15 hours from its reset) and “Used up” in red in a value column that widens for it. Under the rows, in 10 px placeholder, “Resets Sun 13:00 · in 15h 48m”, then Outlined small buttons: Use Reset (an account with limit resets) and Switch Account (an agent with other accounts, opening the picker). Mocked from `render_used_up`, as in your screenshot.

**A. Faded row, the reset in red** (from OpenUsage DashboardRowModel.isFaded + its reset lane): As OpenUsage: a used-up window with nothing to draw fades its row to half, drops the tick, and its reset (“15h 48m”) shows in red at the row’s end. The ways on follow in one line under it.

**Comment on A:** no switch, no use reset, can be done in the card, not here

## 4. No windows, and the first read: B. Each state with its way on

*Usage section*

**Today:** Under the heading, one row: “Usage” in the label column, then the reason in placeholder text (“Logged out”, “API key · no limits”, “Not reported”) and Refresh, an icon that shows only on hover (lit on the first one here). A read that failed says “Not reported” as well. While the first read is on its way, the row says “Reading…”, dimmed to half. Mocked from `render_unknown_row` and `render_reading_row`.

**B. Each state with its way on** (from OpenUsage Skeleton (loading rows) + new (Log In, Retry)): Every state says what it is and, where there’s one, what to do: Logged out with Log In (the account’s login, as Settings › Agents starts it); “API key · no limits” and “Not reported” as quiet text with no button; a failed read as “Couldn’t read usage” in amber with Retry always shown and the error in its tooltip. The first read draws placeholder rows (grey bars, no values) where the windows will be, as OpenUsage’s skeleton, without its shimmer.

**Comment on B:** so, no login button there

## 5. Hovering a row: D. The projection drawn on the bar

*Usage section*

**Today:** The row lights (a Subtle button’s hover) and GPUI’s tooltip follows the pointer, so it covers the rows under it: “Weekly: 28% left”, then muted the pace when it’s off course with OpenUsage’s projection (“Runs out in 1d 12h · ~31% over the limit at reset”), and “Resets Mon 10:00 · in 3d 4h”. Mocked from `window_tooltip`.

**D. The projection drawn on the bar** (from OpenUsage projection (pace_projection), drawn): While hovered, the bar shows where spending at this rate lands at the reset: a hatched span over what will be spent (here all of it, in red, since it runs out), and the short tooltip beside the panel with the reset.

## 6. The popover a click opens: C. One line a window

*Usage section*

**Today:** `UsagePopover`, 348 px, rounded 14 px, opened above the clicked row and right-aligned with it, so it covers the panel’s blocks and spills onto the conversation: the account’s avatar, name and plan pill with Usage ↗; pool tabs when there are several; each window on two lines (label and “63% left”, a 6 px bar with a hairline, “Resets in 2h 58m” and the pace note in red with a flame); limit resets and extra usage; a footer with “Read 2m ago” and a Refresh pill. Mocked from `popover.rs`.

**C. One line a window** (from OpenUsage DashboardProviderSection + DashboardMetricRow + PopoverFooter): As OpenUsage’s card: the header, then one 24 px row a window (label, bar, value, reset lane “3d 4h”), the pace note only under a row that’s off pace, extras, and a footer “Updated 2m ago” with Refresh. About half as tall; opens beside the panel as B.

## 7. Past the reset, and while it reads again: A. “Resetting”, and a spinner in the heading

*Usage section*

**Today:** Two more views the code has. Past a window’s reset, until the next read, the bar is empty with no tick but the value still shows the last read’s “4%” (its tooltip says “resetting”). While a Refresh is on its way, every row dims to half and each value says “Reading…”, which widens the value column so all the bars shrink. Mocked from `render_meters` (`is_resetting`, `reading`).

**A. “Resetting”, and a spinner in the heading** (from agentZ Limit rows (“resetting”) + OpenUsage PopoverFooter (“Updating…”)): Past its reset a row says “Resetting” across its bar column in muted text (as the popover and Limit rows already do), with no stale %. A Refresh keeps the rows as they are and shows a small spinner at the heading’s right until the read is in.
