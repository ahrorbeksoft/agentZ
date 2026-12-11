# Usage in the Panel, Picker and Sidebar: design decisions

Picked on the design board (`design/usage-panel/`, see `design/README.md`). Each section is the spec for that part: build the picked option as described, with the comments applied. Generated from `choices.json`; don't edit by hand.

## 1. Where the usage sits in the panel: Not decided yet

*Thread panel*

**Today:** The panel’s foot has two meter rows under the blocks: Context (“229k / 1M”) and one usage row, the window the Usage setting picks (“5-hour 63% left”). Weekly and the model’s own windows aren’t shown; a click opens the account’s windows in a popover. (The red “couldn’t start” notice in the renders is only the test’s server-less client.)

## 2. How the windows are drawn: Not decided yet

*Thread panel*

**Today:** One row: label (“5-hour”), a 4 px bar of what’s left in green (amber at 20% or less, red when used up) and “63% left”. No reset time and no pace in the panel; both are in the popover.

## 3. The selected model’s pool: Not decided yet

*Thread panel*

**Today:** The panel always shows the account’s first pool. With Google Antigravity on Claude Opus 4.6 it shows “5-hour 78% left”, which is Gemini Models’ window, not the Claude and GPT models’ one Opus spends. Claude’s “Weekly · Fable” is never shown, even on Fable. Nothing maps a model to its pool today: Antigravity reports pools by name (“Gemini Models”, “Claude and GPT models”), Claude reports Fable’s window as “Weekly · Fable”.

## 4. Agents with several accounts: Not decided yet

*Thread panel*

**Today:** The panel shows only the thread’s own account’s window, with no name: with three Devin accounts you can’t tell which one it is, nor whether another has room.

## 5. Unknown, stale and used-up usage: Not decided yet

*Thread panel*

**Today:** When usage is unknown (an API-key login, an agent that doesn’t report it, a logged-out account) the usage row is simply missing. Used up shows “0% left” with an empty red bar; Use Reset (Codex) and the vendor’s page are in the popover.

## 6. Usage per pool in the models list: Not decided yet

*Model picker*

**Today:** The models list has no usage at all. The rail’s tab shows one % per agent or account, the window the Usage setting picks from the first pool: Antigravity’s tab says 78% (Gemini’s 5-hour) while Claude Opus 4.6, whose Claude and GPT pool has 50% weekly left, is selected. Claude’s Fable row says nothing about Weekly · Fable.

## 7. What the rail tab’s % means: Not decided yet

*Model picker*

**Today:** Each rail tab shows the agent or account’s icon and one %, the window the Usage setting picks (by default 5-hour unless a longer one is used up), always from the first pool, in red under 10% and as the reset day (“Dec 13”) when used up. Claude’s tab says 63% though Weekly has 28%.

## 8. A larger sidebar foot: Not decided yet

*Sidebar foot*

**Today:** A 36 px row at the bottom of the sidebar with three 28 px icon buttons at its left: Settings (gear), Usage (gauge) and Stats (bars), each named only by its tooltip (design/usage-stats topic 1 A, from t3code’s SidebarUtilityItem). The rest of the row is empty.

## 9. Usage and Stats as one sheet: Not decided yet

*Sidebar foot*

**Today:** Two sheets, opened by two foot buttons, joined by a “Limits | Activity & Cost” switch in each header: Usage (titled “Usage › All machines”, agent cards with pooled % and account rows) and Stats (titled “Stats › All machines › All agents”, range, Cost | Tokens, tiles, chart, cost by type, breakdown). Each keeps its own machine filter. (Stats is empty in the render: the test client has no server.)
