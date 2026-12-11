# Usage and Stats (Readability): design decisions

Picked on the design board (`design/usage-stats-2/`, see `design/README.md`). Each section is the spec for that part: build the picked option as described, with the comments applied. Generated from `choices.json`; don't edit by hand.

## 1. Content width, typography & surfaces: B. Elevated soft cards (max 960 px, bold scale)

*Scale & Canvas*

**Today:** Both Usage and Stats stretch edge-to-edge across the full 1,400 px sheet with no max-width. Almost every label, percentage, and countdown is `LabelSize::XSmall` (10–11 px) in dim `Color::Placeholder`, KPI numbers are 20–22 px, bars are 5 px hairlines, and hollow 1 px borders sit directly on the flat sheet background.

**B. Elevated soft cards (max 960 px, bold scale)** (from macOS / Linear style): Tighter 960 px centered column with higher-contrast elevated surfaces, soft top inner highlight, 15–16 px body text, 34 px bold numbers, 12 px rounded pill meters, and generous 20 px card padding.

## 2. Usage page layout & hierarchy: A. Unified agent cards (pooled header + roomy rows)

*Usage*

**Today:** Three stacked layers repeat the same agents: a 3-tile summary strip on top, bordered agent tables with fixed 3-column 5 px bars in the middle (leaving two-thirds of Devin blank and wrapping Antigravity’s 4th window awkwardly), and the Limit windows timeline underneath.

**A. Unified agent cards (pooled header + roomy rows)** (from new): Removes the redundant top summary strip. Each agent is one substantial card: a bold header bar showing its pooled remaining % (30 px) and status pill, followed by generous full-width account rows whose window meters adapt cleanly to 1, 3, or 4 windows.

## 3. Limit meters, pace warnings & colors: A. Thick 10 px bar + 3-tier color (Blue / Amber / Red)

*Usage*

**Today:** 5 px bars with 10–11 px text and an unexplained grey vertical tick. Bright red triggers on `78% left` and `50% left` when burning ahead of pace (even without a “runs out” explanation), while Devin’s `2%` top tile is amber and `Used up` tints the entire empty track red.

**A. Thick 10 px bar + 3-tier color (Blue / Amber / Red)** (from new): 10 px rounded bar filled with % left, bold 16 px percentage, and clear 3-tier color: Blue when on pace, Amber when burning faster than pace (like 78% left running out in 2h 27m), and Red strictly for critically low (≤10%) or Used up (clean empty track + red badge).

## 4. Limit windows timeline & reset schedule: A. 7-day rolling window (starts 2d ago) + % left fill

*Usage*

**Today:** A 14-day calendar grid starting today. Bars fill with what’s used (opposite of the bars above), so weekly windows that opened 5–6 days ago clip their fill off-screen — Claude’s `93% left` and Antigravity’s `34% left` look identically empty. Emails truncate at 168 px, the “now” line cuts through floating labels, Claude shows Fable (93%) instead of Weekly (28%), and 80% of the chart is two empty future weeks.

**A. 7-day rolling window (starts 2d ago) + % left fill** (from Timeline, fixed): Shows 2 days back + 7 days ahead (9 days instead of 14) so active windows have real width. Bars fill consistently with % left, account column widens to 250 px with 24 px avatars, labels sit cleanly beside short bars (never under the “now” line), and the tightest weekly window (Weekly 28%) is shown.

## 5. Stats overview & page layout: A. Hero primary tile + 4 crisp stat cards (1,040 px canvas)

*Stats*

**Today:** Five identical hollow 1 px tiles with tiny 11 px labels and 20 px values stretched across 1,400 px, a flat 210 × 1,350 px bar chart, a monochrome grey noodle bar, and a wide sparse table with values 1,100 px away from row names.

**A. Hero primary tile + 4 crisp stat cards (1,040 px canvas)** (from new): Leads with a larger accented hero card for the active metric (`2.01B` tokens or `$295.50` cost at 34 px bold, with the other figure right below it), beside 4 elevated secondary tiles (24 px bold, 13 px labels), followed by a taller framed chart and compact breakdown.

## 6. Activity chart (Hourly / Daily): A. Taller rounded bars + visible gridlines, 4h ticks & totals in legend

*Stats*

**Today:** 210 px tall stretched across 1,350 px, nearly invisible gridlines, raw max ticks (`276M` / `138M`) in 10 px, only three X-axis labels (`00:00`, `12:00`, `23:00`), sharp unrounded bars, and no baseline under empty hours.

**A. Taller rounded bars + visible gridlines, 4h ticks & totals in legend** (from ccusage / modern billing charts): Framed 260 px chart with visible dashed horizontal gridlines at clean round ticks (`0`, `100M`, `200M`, `300M`) in 12 px, X-axis ticks every 4 hours, subtle rounded bar tops, crisp baseline, and agent totals right in the legend.

## 7. Tokens & Cost by type: A. Distinct colors + 14 px bar + 4 stat blocks with %

*Stats*

**Today:** One thin 1,350 px bar rendered in four nearly identical shades of grey/white (`Input`, `Cache read`, `Cache write`, `Output`) with tiny 11 px grey dots underneath.

**A. Distinct colors + 14 px bar + 4 stat blocks with %** (from new): Assigns four clean, distinct muted colors (Blue = Cache read, Teal = Input, Amber = Cache write, Purple = Output) to a 14 px rounded segmented bar, with four crisp 14 px stat blocks below showing both count and % share.

## 8. Breakdown table: A. Framed 1,040 px table + dedicated Share bar column

*Stats*

**Today:** Full 1,350 px width with tiny 12 px row text on the far left and numbers 1,100 px away on the far right. A short 180 px blue bar floats underneath the name with no background track (looking like a stray underline at 100%). On `24h`, the `Day` tab shows a single redundant row.

**A. Framed 1,040 px table + dedicated Share bar column** (from new): 48 px tall rows inside a framed card, 14.5 px primary names with agent icons, and a proper Share column combining a 130 px tracked progress bar with the percentage right next to Cost, Tokens, and Cache hit. Defaults to Model on 24h (with Hour in place of single-row Day).
