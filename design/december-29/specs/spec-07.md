# 7. Usage (settles w1-40, w4-41, w6-13; its picture also shows w4-14 and w2-18's one start for the panel's bars)

Picture: `img/07-usage.png`, drawn by `r7.js` (parts in `s67.js`). "Today" is the released 0.8.3 at 2x, with mock accounts. All paths under
`crates/app/src/` at 851e07b1. Three separate yes/no items; 7a also asks A, B or C for the mark. Gray buttons are 6a's.

## 7a. A limit looks the same everywhere (w1-40)

**One rule:** the bar, its number and its warning share `usage_tone(window, now)`: `success` fine, `warning` when it's used faster than it lasts (or 15% or less with no
known pace), `error` at 10% or less and when used up. No place has a color of its own, and the flame goes.

**Two sizes:**

| | Full | Small |
|---|---|---|
| Where | Usage's cards; the account's dialog; the account just added | the list of accounts; the agent panel; its popover; the composer's gauge popover |
| Number | "38% left", 14 px semibold; "Used up" as the red pill | "38%", 12 px; "Used up" in words (list), faded row (panel, popover) |
| Bar | 6 px | 4 px in the list, 3 px in the panel and popover, as today |
| Warning | "Runs out in 1h 50m", "~4% spare", "Runs out at reset", 12 px semibold in the tone, bottom left; "On pace" muted | popover: a line of its own under the bar, 11 px, in the tone; list and panel: none, it's in the tooltip |
| Reset | "resets in 2h 0m", 12 px muted, bottom right | "↻ 2h 0m", 10 to 11 px `text_placeholder`; the panel has none |

Build:
- `usage_limits.rs`: move `render_window_card` out of `usage_view/rows.rs` (~300) to `usage_limits/full_meter.rs`; `render_limit_windows` lays those cards out: side by side, 8 px
  apart, equal widths, wrapping, each at least 160 px (Usage keeps w2-45's 132 px). In the dialog (`account_limits.rs`, `account_dialog.rs` 574) that is two
  across in 523 px, and three across when there are three, where the reset wraps under the warning as it does in Usage. Same fill (`editor_background`), 1 px
  `border`, radius 8, 10 / 8 px inside. `render_window`, `LABEL_WIDTH` and `RESET_WIDTH` go. Droid's pool tabs stay over them.
- `render_pace_note` (popover): no `IconName::Flame`, color `usage_tone(..).text_color()` in place of Error / Warning, `capitalize(&note)`, 11 px, starts where the bar does.
- Popover's reset lane: `format_short_resets_in` ("↻ 1h 59m") in place of the bare "1h 59m"; `RESET_WIDTH` 44 → 52 px, 11 px. Its reset has no word beside it, so the ↻ says
  what the time is, as in the list. A used-up window's stays red.
- `meter.rs` `projection()`: the hatching takes `usage_tone` too (red under an amber row today).
- "~4% spare" keeps amber. The words agree in case: "Runs out in …" everywhere, also in tooltips (already capitalized) and `limit_notice.rs` if it says it.
- Keep: tooltips with the exact figures and pace, `limit-…` and `usage-…` selectors, "Resetting" past the reset, fading of used-up rows, the pooled numbers in Usage's
  headers, the hover card, Used up's pill.

**The mark** (a 1 px line, 3 px past the bar at the top and bottom, `text` at 75% as `bar_tick`; it stands at `window.time_left(now)`, where the bar would end with even use):
- **A (my pick), only when you go too fast:** draw it exactly when the window warns that it runs out: `matches!(pace(window, now), Some(Pace::RunsOut { .. }))`, in every
  place, Usage included. Then what's left is always behind the mark. Not `left < time_left`: that would mark a window in its first minutes, whose pace isn't
  trusted yet, under a green bar. One function decides, `meter::tick(window, now) -> Option<f32>`, used by `render_bar`, `render_meter_bar` and the full card. A healthy
  bar, a used-up one and one with "~4% spare" (still ahead of the mark) have none.
- **B, always:** as `render_bar` does today, in Usage too; used up has none.
- **C, never:** drop it everywhere; the tooltip keeps "38% left · 41% of the window left" and loses "The line is where even spending would be."
In A and B that tooltip line stays while the mark is drawn. The full card gets `render_bar`'s tooltip, since Usage's cards have none.

Changes: usage 1 D ("red when it will run out first", the flame), usage-panel-2 2 A (the mark across every bar), 5 D (the red hatching), 6 C (the reset
lane without ↻); A and B add the mark to usage-stats-2 3 A, which had taken it out as an "unexplained grey vertical tick": it now has a tooltip, and in A shows only
beside a warning. december-26 11 C (green while there's room) stays.
Must not break on a narrow window: the full cards wrap (one under the other in a phone's sheet), never cut their words.
Tests: one window drawn in the dialog, the list, the popover, the panel and Usage has one tone (compare the colors); the mark's rule for each `Pace`, for a window too young for
one, and used up.

## 7b. Pages with nothing to show yet (w4-41)

One part, `controls.rs` `empty_page(icon, title, words, buttons)`: centered both ways in the sheet's body, at most 440 px wide: icon 24 px `icon_placeholder`; 12 px; title
14 px semibold; 4 px; words 12 px muted, centered; 16 px; gray buttons (6a), 8 px apart. The sheet's header stays as it is (machines, the switch, ×; its switch at topic 2's 28 px).

**Limits** (`usage_view.rs` `render_body`, `agents.is_empty()`), icon `Gauge`:

| When | Title | Words | Button |
|---|---|---|---|
| No agent is installed on the machines shown | No agents yet | Install an agent and its limits show here. | Install an Agent… (Settings › Agents, the registry) |
| Agents, none reports limits (the picture) | No limits to show yet | Add an account for an agent that has limits, such as Claude Agent or Codex. | Add Account… |

Add Account… opens Settings › Agents on the first machine shown; with one agent that can report limits installed, its page with the Add Account dialog open
(`open_agent_accounts`, then `add_account`). While a machine is still connecting or reading (`render_status_line`'s "partial"), show only that line, never this message.
A machines menu that hides the machines with limits: words "The machines you picked have none.", no button.

**Activity & Cost** (`stats_view/body.rs` `render`), icon `ChartNoAxesColumn`: title "No usage yet", words "Costs and tokens show here once an agent has worked. You can also count the work
you did outside agentZ, in Claude Code or Codex.", buttons **New Thread** (closes the sheet, then `NewThread`) and **Include Work Outside agentZ** (turns
`StatsFilters::include_external` on; its tooltip is the switch's). It stands in place of the toolbar and the whole page.
- Only when there has been none at all: every machine shown has answered, every agent is shown, the range is empty and so is 90 days. When a shorter range is empty, ask
  `UsageStatsStore` once for `Quarter` before deciding; until it answers, keep today's page dimmed.
- With "Include work outside agentZ" already on, the words are only the first sentence, the second button goes, and the toolbar stays over the message, or the
  switch couldn't be turned off again.
- A range, or a pick of agents or machines, that is empty for now keeps usage-stats 17 A ("No usage in the past 24 hours." in the table) and the toolbar.
- $0.00 and "—" in Cache savings and Cache hit are muted, not green, when there is nothing (`figures.rs` tiles).

Changes: none of `design/empty-states`' picks (they're for the main area and the sidebar); usage-stats 17 A no longer covers an app with no usage at all.
In the picture the pages are at two thirds of their size, and the two messages under them at their real one.
Tests: each state shows its message and button; an empty 24h with usage in 90 days keeps the page.

## 7c. Calmer chart colors, made for each theme (w6-13)

Eight colors per surface, in this order, as Zed's `accents` in each theme's style, written by `assets/themes/src/curated.py` (then run it):

| | 1 blue | 2 teal | 3 amber | 4 purple | 5 pink | 6 green | 7 indigo | 8 orange |
|---|---|---|---|---|---|---|---|---|
| The four dark surfaces | `#429ef5` | `#00958c` | `#c79524` | `#ae87df` | `#c14a70` | `#67b16d` | `#686dd3` | `#bd6004` |
| The two light ones | `#2868c6` | `#0b968b` | `#b07d12` | `#7f4aa8` | `#d05779` | `#2b7d33` | `#7f80da` | `#b0440a` |

Checked: each has at least 3:1 on the card (`panel_background`) of all six surfaces. In this order, neighbors are at least 10.5 apart (OKLab ×100, 8 is the least) for red- and
green-blind eyes and 16.4 for others. A chart doesn't always draw them in this order (agents are stacked by their figures and some are left out): then any two are still at
least about 12 apart with full color sight, but some pairs are close for color-blind eyes (teal and pink 5, green and orange 4.5). So the parts of a bar are told apart
by more than color: **a 1 px gap in the card's color between them** (`chart.rs`, on each part but the lowest; none on a part under 2 px high), the legend with names and figures,
and the hover list, which names each. Don't reorder or replace a color without checking again.

- Agents: `stats_view/format.rs` `Names::new` already takes `accents().color_for_index(index)` by the agent menu's order, so nothing changes there but the values. Past eight it starts over
  (today past thirteen), which is acceptable; "an agent agentZ doesn't know" stays muted.
- Token types (`stats_view/figures.rs` 233–259): `accents` 0 to 3 in place of `terminal_ansi_blue / cyan / yellow / magenta`: Cache read blue, Input teal, Cache write amber, Output
  purple; Other stays `text_muted`. usage-stats-2 7 A's hues are kept.
- Also from these: the bars in Breakdown's Share column (they follow the agent). Not from these: limits (7a), Storage's bar, account colors.
- Other themes (Zed's and t3code's, not offered in Settings) keep the default list.
- **The bars stand on the line** (w4-14, `chart.rs` ~126): the line itself sits at the figure's top and its label is centered on it, so the lowest line is the bars'
  foot; cents on every figure of the axis or on none.

Changes: usage-stats 7 B only in the values of "their colors". Not taken: each agent's brand color, since Codex, Devin and Grok have only black or white.
Test: for the six curated themes, eight accents, each with 3:1 on `panel_background` (it can fail: today's lime has 1.17 on Warm Paper).

## Left out, because they need no pick (plain fixes in their own packages)

w2-45 (cards spill on a narrow window), w4-15 (words over the outlines in Limit windows), w4-16 (the plan as "…"), w4-17 (Activity & Cost doesn't say a machine is missing),
w4-18 (Breakdown's height), w4-34 (the fourth box alone), w7-17 (Usage's frame on a narrow window), w5-23 (the list of accounts at 900 px), w2-18 (bars in the panel start at
different places).
