# Usage and Stats: design decisions

Picked on the design board (`design/usage-stats/`, see `design/README.md`). Each section is the spec for that part: build the picked option as described, with the comments applied. Generated from `choices.json`; don't edit by hand.

## 1. Settings, Usage and Stats at the sidebar’s bottom: Not decided yet

*Sidebar*

**Today:** The sidebar ends in one row, ⚙ Settings, across its width (`sidebar/parts.rs` `render_footer_item`); while Settings is open, its own sidebar ends in a Back row of the same layout, so the two land under the pointer. The snoozed-threads notice (“Snoozed 2 threads, Undo”) sits over that row. Usage is a page inside Settings (Agents › Usage); there are no stats.

## 2. How Usage and Stats open: Not decided yet

*Sidebar*

**Today:** Usage is a page of Settings, which takes the main area in place of the open thread (`shell/navigation.rs`); you picked Settings to become a large centered sheet over the window (`design/planned-ui` topic 1 A), not built yet. t3code opens Settings and Usage the same way, as large modals over the last view (`AppRouteModal`, `isAppModalPage`), Usage being one page with Cost, Tokens and Limits tabs; only its Pull requests and Issues take the main area, with Back in the sidebar.

## 3. The Usage view: Not decided yet

*Usage*

**Today:** Settings › Usage (`settings_page/usage.rs`, usage round topic 2 A): a card per agent with a table, a column per window and a row per account (avatar, name, plan and email, a cell per window: % left and ↻ reset over a bar colored by pace, with a hairline for even spending), “All N accounts” first with the mean. Under the tables, the limit timeline (`usage_timeline.rs`): a lane per account, two weeks from today. It shows one machine at a time, by the machine picker in its header.

## 4. One account on several machines: Not decided yet

*Usage*

**Today:** Each machine’s server keeps its own accounts and reads them (`server/usage_reads.rs`), so one login on three machines is three accounts, read three times, each on its machine’s page. t3code pools limits per provider across environments and counts the same login once, by its agent and email (else a fingerprint of the credential), and by its workspace where it has one (`usageLimits.ts` `accountKey`).

## 5. Limit resets and usage credits in the view: Not decided yet

*Usage*

**Today:** Only on the agent’s Account tab and in the gauge’s popover: “1 limit reset available · expires in 26d 23h” with Use Reset (`usage_limits::render_limit_resets`), and “Usage credits · $228.60 of $500.00 left this month” with Manage ↗ (`render_extra_usage`). The Usage page’s rows open the Account tab. t3code’s Limits page shows reset credits in each account’s segment popover, with Use reset.

## 6. The Stats view: Not decided yet

*Stats*

**Today:** Nothing yet. agentZ shows a thread’s context fill and, from ACP, a turn’s cost while it runs, but keeps no history of tokens or cost. t3code’s Usage page (`UsagePage.tsx`): the range (Past 24h, 7 days, 30 days, 90 days) and Cost | Tokens | Limits in its header; a big total with its sessions and “API estimate”, a line per provider with its share, and the daily (hourly for 24h) chart beside them; Totals (Processed tokens, Cached input, Uncached input, Output, Cache savings); Tokens or Cost by type; a Breakdown table by Model or Day. `npx ccusage` prints a table of days with Input, Output, Cache Create, Cache Read, Total Tokens and Cost.

## 7. The chart over time: Not decided yet

*Stats*

**Today:** Nothing yet. t3code’s `UsageProviderChart` draws a curved line per provider (the first filled under it), by day, or by hour for Past 24h, with a hover readout and a table for screen readers.

## 8. Cost and tokens: Not decided yet

*Stats*

**Today:** Nothing yet. t3code’s header has Cost | Tokens (and Limits): the total, the agents’ lines, the chart and the breakdown’s bars follow it, the other figure shown small beside each (“75% of cost · 1.41B tokens”). Keys C and T switch.

## 9. Cache: Not decided yet

*Stats*

**Today:** Nothing yet. t3code’s Totals have Cached input, Uncached input and Cache savings (what the cache reads would have cost as plain input), a Tokens by type bar, and a model’s cache hit rate in its dialog (`cacheHitRate`: cache reads over all input, cache writes counting as misses). ccusage shows Cache Create and Cache Read columns.

## 10. A model’s details: Not decided yet

*Stats*

**Today:** Nothing yet. t3code’s model rows open `UsageModelDialog`: the model, its provider and share of cost, figures (Cost, Tokens, Per 1M tokens, Cache hit), Cost by type and Tokens by type, and Set price for one it can’t price.

## 11. Machine and agent filters: Not decided yet

*Both views*

**Today:** Settings › Usage has the Agents page’s machine picker in its header: one machine at a time. t3code’s Usage header is a breadcrumb: Usage › its environment menu (All environments, or a pick of them, each with its status: Scanning…, Unavailable, Update required; and Model prices) › its provider menu (All providers, ticking providers off).

## 12. Saying the cost isn’t a bill: Not decided yet

*Both views*

**Today:** Nothing yet. t3code writes “API estimate” after the total’s sessions, with ⓘ for the share it couldn’t price, and its docs say estimates reflect API-equivalent rates, not your subscription bill.

## 13. Loading, partial and empty: Not decided yet

*Both views*

**Today:** Nothing yet. t3code dims the figures that are still coming, says “Totals are partial while selected environments scan.”, marks each environment in its menu (Scanning…, Refreshing…, Unavailable, Update required), counts a transcript folder two environments share once (“Counted once across environments sharing a transcript directory”), and says “No activity in this window.” in an empty table.

## 14. What else t3code’s page has: Not decided yet

*Both views · pick any*

**Today:** Nothing yet. t3code’s Usage page has keys (`usageShortcuts.ts`), a Refresh button, Model prices to set a price or map a model to another (`UsagePriceOverrides.tsx`), and remembers its range and tab (`usagePagePreferences.ts`).
