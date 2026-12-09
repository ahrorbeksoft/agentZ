# Usage and Stats: design decisions

Picked on the design board (`design/usage-stats/`, see `design/README.md`). Each section is the spec for that part: build the picked option as described, with the comments applied. Generated from `choices.json`; don't edit by hand.

## 1. Settings, Usage and Stats at the sidebar’s bottom: A. Icons in a row

*Sidebar*

**Today:** The sidebar ends in one row, ⚙ Settings, across its width (`sidebar/parts.rs` `render_footer_item`); while Settings is open, its own sidebar ends in a Back row of the same layout, so the two land under the pointer. The snoozed-threads notice (“Snoozed 2 threads, Undo”) sits over that row. Usage is a page inside Settings (Agents › Usage); there are no stats.

**A. Icons in a row** (from t3code’s SidebarUtilityItem (SidebarChrome.tsx)): Today’s row becomes three 28 px icon buttons at its left, as t3code’s sidebar foot: ⚙ Settings, the gauge Usage (Settings’ Usage icon) and a bar chart Stats (t3code’s Usage icon), each named by its tooltip. The row keeps its height; the snooze notice stays over it.

## 2. How Usage and Stats open: B. A sheet each

*Sidebar*

**Today:** Usage is a page of Settings, which takes the main area in place of the open thread (`shell/navigation.rs`); you picked Settings to become a large centered sheet over the window (`design/planned-ui` topic 1 A), not built yet. t3code opens Settings and Usage the same way, as large modals over the last view (`AppRouteModal`, `isAppModalPage`), Usage being one page with Cost, Tokens and Limits tabs; only its Pull requests and Issues take the main area, with Back in the sidebar.

**B. A sheet each** (from Settings’ sheet (planned-ui 1 A)): Usage and Stats each open their own sheet of that size, with their own name in its header and no switch; going from one to the other is closing it and clicking the other button.

## 3. The Usage view: D. A card per account

*Usage*

**Today:** Settings › Usage (`settings_page/usage.rs`, usage round topic 2 A): a card per agent with a table, a column per window and a row per account (avatar, name, plan and email, a cell per window: % left and ↻ reset over a bar colored by pace, with a hairline for even spending), “All N accounts” first with the mean. Under the tables, the limit timeline (`usage_timeline.rs`): a lane per account, two weeks from today. It shows one machine at a time, by the machine picker in its header.

**D. A card per account** (from agentZ’s Account tab card (usage round 4 A)): Every account as the Account tab’s card, two to a row, grouped by agent: the avatar, name, plan, its machines, a row per window (“59% left”, bar, “resets in 3d 3h”, pace), then its limit resets and usage credits.

## 4. One account on several machines: A. One row, its machines named

*Usage*

**Today:** Each machine’s server keeps its own accounts and reads them (`server/usage_reads.rs`), so one login on three machines is three accounts, read three times, each on its machine’s page. t3code pools limits per provider across environments and counts the same login once, by its agent and email (else a fingerprint of the credential), and by its workspace where it has one (`usageLimits.ts` `accountKey`).

**A. One row, its machines named** (from t3code’s accountKey (agent + email)): One row per agent and email (and plan, as Add Account tells logins apart), its machines named under it; the newest read of them is shown, and its tooltip says which machine read it and when. Its own name is the first machine’s Rename.

## 5. Limit resets and usage credits in the view: A. A line under the row

*Usage*

**Today:** Only on the agent’s Account tab and in the gauge’s popover: “1 limit reset available · expires in 26d 23h” with Use Reset (`usage_limits::render_limit_resets`), and “Usage credits · $228.60 of $500.00 left this month” with Manage ↗ (`render_extra_usage`). The Usage page’s rows open the Account tab. t3code’s Limits page shows reset credits in each account’s segment popover, with Use reset.

**A. A line under the row** (from agentZ’s Account card lines): Under the account’s row in the table, a muted line with the ticket icon: “1 limit reset available · expires in 26d 23h” and Use Reset (which asks first), or the credits with Manage ↗. A click elsewhere on the row opens the account on its agent’s page, as today.

## 6. The Stats view: A. t3code’s page, more breakdowns

*Stats*

**Today:** Nothing yet. agentZ shows a thread’s context fill and, from ACP, a turn’s cost while it runs, but keeps no history of tokens or cost. t3code’s Usage page (`UsagePage.tsx`): the range (Past 24h, 7 days, 30 days, 90 days) and Cost | Tokens | Limits in its header; a big total with its sessions and “API estimate”, a line per provider with its share, and the daily (hourly for 24h) chart beside them; Totals (Processed tokens, Cached input, Uncached input, Output, Cache savings); Tokens or Cost by type; a Breakdown table by Model or Day. `npx ccusage` prints a table of days with Input, Output, Cache Create, Cache Read, Total Tokens and Cost.

**A. t3code’s page, more breakdowns** (from t3code’s UsagePage): t3code’s layout: the total, “412 sessions · API estimate ⓘ” and a line per agent at the left, the daily chart at the right; then Totals, cost by type, and the Breakdown table, whose switch adds agentZ’s Agent, Account, Machine and Project to t3code’s Model and Day, with a Cache hit column.

## 7. The chart over time: B. Stacked bars per agent

*Stats*

**Today:** Nothing yet. t3code’s `UsageProviderChart` draws a curved line per provider (the first filled under it), by day, or by hour for Past 24h, with a hover readout and a table for screen readers.

**B. Stacked bars per agent** (from ccusage’s and most billing pages’ daily bars): A bar a day, its height the day’s cost (or tokens), stacked by agent in their colors; hovering one lists the day’s agents with their figures.

## 8. Cost and tokens: A. Cost | Tokens switch

*Stats*

**Today:** Nothing yet. t3code’s header has Cost | Tokens (and Limits): the total, the agents’ lines, the chart and the breakdown’s bars follow it, the other figure shown small beside each (“75% of cost · 1.41B tokens”). Keys C and T switch.

**A. Cost | Tokens switch** (from t3code’s metric tabs (usageShortcuts.ts)): Cost | Tokens in the header, Cost first; the total, the agents’ lines, the chart and the bars follow it, the other figure small under each. Remembered between visits.

## 9. Cache: B. A’s, with the hit rate

*Stats*

**Today:** Nothing yet. t3code’s Totals have Cached input, Uncached input and Cache savings (what the cache reads would have cost as plain input), a Tokens by type bar, and a model’s cache hit rate in its dialog (`cacheHitRate`: cache reads over all input, cache writes counting as misses). ccusage shows Cache Create and Cache Read columns.

**B. A’s, with the hit rate** (from t3code’s totals, its cacheHitRate as a figure and column): A’s totals with Cache hit rate among them (89%), and a Cache hit column in every breakdown, by agent, model, account, machine or project, so a low one stands out.

## 10. A model’s details: A. A dialog

*Stats*

**Today:** Nothing yet. t3code’s model rows open `UsageModelDialog`: the model, its provider and share of cost, figures (Cost, Tokens, Per 1M tokens, Cache hit), Cost by type and Tokens by type, and Set price for one it can’t price.

**A. A dialog** (from t3code’s UsageModelDialog): A dialog over the sheet: the model with its agent and “62% of cost”, then Cost, Tokens, Per 1M tokens and Cache hit; Cost by type and Tokens by type. A row of another breakdown (an agent, a machine) opens the same for it.

## 11. Where External usage is turned on: A. In Stats’ agent menu

*External usage*

**Today:** Nothing yet. agentZ runs every agent on an account it keeps (`Server::runs_on`); the agents’ own homes (`~/.claude`, `~/.codex`, …) hold the threads from before that, kept to read, and whatever the user ran outside agentZ. t3code reads an agent’s history only once allowed: a dialog the first time Usage opens, “Show agent usage? T3 Code reads these from each agent, system-wide. Pick which agents to allow.”, with a switch per agent per environment and what it reads, and the same switch as Settings › Providers › Usage access (`UsageAccessDialog.tsx`, `ProviderInstanceCard.tsx`).

**A. In Stats’ agent menu** (from t3code’s provider filter, with its Usage access switch): “All agents ⌄” in the Stats header lists the agents to show, then, under a line, External usage: a switch per agent with the folder it reads (“~/.claude · on every machine”). On, that agent’s External shows; the choice is the app’s, for every machine, and machines read their own homes only when asked for it.

## 12. How External shows in Stats: A. Beside agentZ’s, never in it

*External usage*

**Today:** Nothing yet. t3code counts every allowed history together, with no line between its own threads and the agent’s other use.

**A. Beside agentZ’s, never in it** (from new, from t3code’s per-provider lines): The big total stays agentZ’s; under it, “+ $509.70 External”. Each agent’s line has its External under it, tagged; the chart stacks it hatched above its agent; the Account breakdown lists “Claude Agent External” after the accounts; Totals are agentZ’s, with External’s in a muted second line.

## 13. agentZ’s threads from before accounts: A. External: the login decides

*External usage*

**Today:** A thread with no account ran on the agent’s own login before December 8; it’s kept to read and its agent never starts (`Server::kept_to_read`). Its history is in the agent’s own home, beside the user’s use outside agentZ.

**A. External: the login decides** (from new): They count as External, since they ran on the own login, but under their agentZ project in the Project breakdown. Off with External, like the rest of that home.

## 14. External in the Usage view: B. Nothing

*External usage*

**Today:** Usage shows the accounts agentZ keeps, each read by its agent’s reader (`accounts/readers.rs`). Every reader runs the agent’s CLI (`auth status`, `get_usage`, the app-server, `agy usage`) or sends its stored key; doing that with the own login would be agentZ using it, which “Every login is agentZ’s” rules out. The usage round’s External account row, tagged “Outside”, went with the External account.

**B. Nothing** (from Today): Usage stays about agentZ’s accounts; External is a Stats thing only.

## 15. Machine and agent filters: A. Breadcrumb menus

*Both views*

**Today:** Settings › Usage has the Agents page’s machine picker in its header: one machine at a time. t3code’s Usage header is a breadcrumb: Usage › its environment menu (All environments, or a pick of them, each with its status: Scanning…, Unavailable, Update required; and Model prices) › its provider menu (All providers, ticking providers off).

**A. Breadcrumb menus** (from t3code’s UsageEnvironmentFilter and UsageProviderFilter): After the view’s name, “All machines ⌄” and (on Stats) “All agents ⌄”, each a menu of ticks: All, then every machine with its icon and state (Scanning…, Can’t be reached, Update required), or every agent. Picks are kept.

## 16. Saying the cost isn’t a bill: C. A note at the foot

*Both views*

**Today:** Nothing yet. t3code writes “API estimate” after the total’s sessions, with ⓘ for the share it couldn’t price, and its docs say estimates reflect API-equivalent rates, not your subscription bill.

**C. A note at the foot** (from new): A muted line at the bottom of the page: “Costs are API-equivalent estimates from published prices, not your bill. Prices from LiteLLM, updated Dec 10.”

## 17. Loading, partial and empty: A. Dimmed figures and a line

*Both views*

**Today:** Nothing yet. t3code dims the figures that are still coming, says “Totals are partial while selected environments scan.”, marks each environment in its menu (Scanning…, Refreshing…, Unavailable, Update required), counts a transcript folder two environments share once (“Counted once across environments sharing a transcript directory”), and says “No activity in this window.” in an empty table.

**A. Dimmed figures and a line** (from t3code’s usageLoadingState): Figures still coming are dimmed; a line under the header says “Totals are partial while proton scans.” or “devbox1 can’t be reached; its usage isn’t counted.” An empty range says “No usage in the past 24 hours.” in the table.

## 18. What else t3code’s page has: B. Refresh + C. Set a model’s price + D. Remember range and tab

*Both views · pick any*

**Today:** Nothing yet. t3code’s Usage page has keys (`usageShortcuts.ts`), a Refresh button, Model prices to set a price or map a model to another (`UsagePriceOverrides.tsx`), and remembers its range and tab (`usagePagePreferences.ts`).

**B. Refresh** (from t3code’s RefreshIcon button): A ↻ in the header: Usage reads every account again (Refresh Usage), Stats asks every machine to rescan now instead of using its last scan; it spins while they work.

**C. Set a model’s price** (from t3code’s UsagePriceOverrides): For a model with no published price (Devin’s swe-2): Set price in its dialog, per million input, output, cache read and cache write tokens, or Map to another model’s prices; kept on that machine’s server.

**D. Remember range and tab** (from t3code’s usagePagePreferences.ts): The range, Cost or Tokens, the breakdown and the filters are kept in the app’s settings, so the views open as they were left.
