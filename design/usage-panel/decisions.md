# Usage in the Panel, Picker and Sidebar: design decisions

Picked on the design board (`design/usage-panel/`, see `design/README.md`). Each section is the spec for that part: build the picked option as described, with the comments applied. Generated from `choices.json`; don't edit by hand.

## 1. Where the usage sits in the panel: A. Grow the foot: a Usage section above Context

*Thread panel*

**Today:** The panel’s foot has two meter rows under the blocks: Context (“229k / 1M”) and one usage row, the window the Usage setting picks (“5-hour 63% left”). Weekly and the model’s own windows aren’t shown; a click opens the account’s windows in a popover. (The red “couldn’t start” notice in the renders is only the test’s server-less client.)

**A. Grow the foot: a Usage section above Context** (from t3code ThreadDetailsUsage (thread details’ “Usage limits” rows)): The foot keeps its place and grows: a small heading with the account (and the pool when there are several), then one 28 px meter row per window (5-hour, Weekly), each with its reset under it, then Context. A click on a row still opens the account’s popover.

## 2. How the windows are drawn: B. Bars with a pace tick

*Thread panel*

**Today:** One row: label (“5-hour”), a 4 px bar of what’s left in green (amber at 20% or less, red when used up) and “63% left”. No reset time and no pace in the panel; both are in the popover.

**B. Bars with a pace tick** (from OpenUsage pace / Usage sheet): Same rows, one line each, with a thin tick on the track where even spending would be now; the reset shows on hover.

## 3. The selected model’s pool: A. Only the model’s pool, named in a chip

*Thread panel*

**Today:** The panel always shows the account’s first pool. With Google Antigravity on Claude Opus 4.6 it shows “5-hour 78% left”, which is Gemini Models’ window, not the Claude and GPT models’ one Opus spends. Claude’s “Weekly · Fable” is never shown, even on Fable. Nothing maps a model to its pool today: Antigravity reports pools by name (“Gemini Models”, “Claude and GPT models”), Claude reports Fable’s window as “Weekly · Fable”.

**A. Only the model’s pool, named in a chip** (from t3code usageLimits (windows filtered by the thread’s model)): The panel shows the windows that limit the selected model and follows the model chip as it changes. A pool is matched by its name (a Gemini model → “Gemini Models”, any other → “Claude and GPT models”); a window named for a model (“Weekly · Fable”) shows only on that model, beside the account’s shared 5-hour and Weekly. A chip in the heading names the pool (“Claude & GPT”); its tooltip lists the other pool’s numbers.

## 4. Agents with several accounts: A. The thread’s account, named, and a line for the rest

*Thread panel*

**Today:** The panel shows only the thread’s own account’s window, with no name: with three Devin accounts you can’t tell which one it is, nor whether another has room.

**A. The thread’s account, named, and a line for the rest** (from t3code ThreadDetailsUsage + Usage sheet): The heading names the thread’s account (its color avatar and label); under its rows one quiet line says what the others have: “2 other accounts · ci-bot 61%”, which opens the Usage sheet at that agent.

## 5. Unknown, stale and used-up usage: A. Say why, and what to do when it’s used up

*Thread panel*

**Today:** When usage is unknown (an API-key login, an agent that doesn’t report it, a logged-out account) the usage row is simply missing. Used up shows “0% left” with an empty red bar; Use Reset (Codex) and the vendor’s page are in the popover.

**A. Say why, and what to do when it’s used up** (from t3code ThreadDetailsUsage (“Unavailable” row) + agentZ limit notice): Unknown: one muted row “Usage · Not reported” (or “API key · no limits”, “Logged out”), with Refresh on hover. Reading: the rows show dimmed with “Reading…”. A read older than 15 minutes adds “read 40m ago” to the heading. Used up: the row says “Used up · resets Sun 13:00” in red, and under it the buttons the limit notice has: Use Reset (when the account has one) and Switch Account.

## 6. Usage per pool in the models list: A. Pool headings with their %, only when there are pools

*Model picker*

**Today:** The models list has no usage at all. The rail’s tab shows one % per agent or account, the window the Usage setting picks from the first pool: Antigravity’s tab says 78% (Gemini’s 5-hour) while Claude Opus 4.6, whose Claude and GPT pool has 50% weekly left, is selected. Claude’s Fable row says nothing about Weekly · Fable.

**A. Pool headings with their %, only when there are pools** (from new, the panel’s pool (topic 3) in the list): An agent with several pools groups its models under a quiet heading per pool with that pool’s tightest window: “Gemini Models 5h 78% · Wk 34%”, “Claude and GPT models 5h 100% · Wk 50%”. Claude (one pool) has no headings; Fable’s own window shows as a % at the end of Fable’s row. Same tiers and colors as the panel.

## 7. What the rail tab’s % means: A. The tightest window of the pool in use

*Model picker*

**Today:** Each rail tab shows the agent or account’s icon and one %, the window the Usage setting picks (by default 5-hour unless a longer one is used up), always from the first pool, in red under 10% and as the reset day (“Dec 13”) when used up. Claude’s tab says 63% though Weekly has 28%.

**A. The tightest window of the pool in use** (from the panel’s pool (topic 3), Usage sheet’s tightest window): The tab shows the lowest % among the windows that limit its current model: for the thread’s tab, the selected model; for the others, the model that account would start on. Claude reads 28% (Weekly), Antigravity on Opus reads 50%. Same tiers and colors as the panel; used up keeps the reset day.

## 8. A larger sidebar foot: A. Labeled buttons: Settings and Usage

*Sidebar foot*

**Today:** A 36 px row at the bottom of the sidebar with three 28 px icon buttons at its left: Settings (gear), Usage (gauge) and Stats (bars), each named only by its tooltip (design/usage-stats topic 1 A, from t3code’s SidebarUtilityItem). The rest of the row is empty.

**A. Labeled buttons: Settings and Usage** (from t3code SidebarUtilityItem, with labels): A 44 px foot with two 32 px buttons, each with its icon and name: “Settings” and “Usage” (Stats folds into Usage, topic 9).

## 9. Usage and Stats as one sheet: None of these

*Sidebar foot*

**Today:** Two sheets, opened by two foot buttons, joined by a “Limits | Activity & Cost” switch in each header: Usage (titled “Usage › All machines”, agent cards with pooled % and account rows) and Stats (titled “Stats › All machines › All agents”, range, Cost | Tokens, tiles, chart, cost by type, breakdown). Each keeps its own machine filter. (Stats is empty in the render: the test client has no server.)

**Note:** one sheet already
