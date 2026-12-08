# Thread Panel 2: design decisions

Picked on the design board (`design/thread-panel-2/`, served by `design-board`). Each section is the spec for that part: build the picked option as described, with the comments applied. Generated from `choices.json`; don't edit by hand.

**Status: open.** 5 of 6 topics settled; still open: Where a subchat opens.

## 1. The terminal’s toggle: A. Bottom-panel icon

*Header*

**Today:** A sent thread’s panel: This Mac, Open in Zed, Terminal · main, Commit, Changes vs origin/main · New Subchat (and the lineage) · Claude Agent ⋯ · Context, all in one scrolling list. The header has Terminal, then the panel’s toggle.

**A. Bottom-panel icon** (from Zed’s and VS Code’s layout toggles): The same drawing as the panel’s toggle with the bar at the bottom, filled while the terminal is open; a dot while a command runs hidden.

## 2. One look for both panels: A. Icon rows in both

*The panel*

**Today:** A new thread’s panel: Machine, Checkout and Branch as label and value rows, then Open in Zed and Terminal, on a darker background than the sent thread’s.

**A. Icon rows in both** (from the sent thread’s panel, t3code’s ThreadDetailsPanel): The new thread’s pickers become the sent thread’s rows: This Mac ⌄, Local ⌄, Open in Zed, then main ⌄; the same background and rules.

**Comment on A:** use lineage thread icons just like in t3code, (no new subchat needed), and lineaage icon is also incorrect here

## 3. The agent row: A. Gone

*The panel*

**Today:** A row between the lineage and Context: the agent’s icon, its name and ⋯ with Reauthenticate, Log Out… and Reload Agent.

**A. Gone** (from the user’s word): No agent row; its options move into the title’s ⌄ menu (Reauthenticate, Log Out…, Reload Agent). The composer already names the agent.

## 4. Context and usage at the foot: A. Two bars

*The panel*

**Today:** Context is the panel’s last row and scrolls away with the rest; usage is a “62%” button beside the agent in the composer.

**A. Two bars** (from t3code’s context bar, twice): Context 326k / 1M and 5-hour 62% left as two bars under a rule; usage opens the account’s windows on click, and the composer’s gauge goes.

**Note:** (Picked in chat: “context, usage A”; the board wouldn’t take the pick.)

## 5. Where a subchat opens: None of these

*Subchats*

**Today:** New Subchat in the panel forks the thread and opens the subchat full screen, in place of the thread, with a breadcrumb back to it. There’s no /btw.

**Note:** it is started with /btw and then looks like any other subthread in t3code you know that can be back to the parent via lineage or header title presss or card press on the left sidebar

## 6. Starting a subchat: A. /btw only

*Subchats*

**Today:** New Subchat at the end of the lineage; Start Subchat in the title’s menu and under each finished reply.

**A. /btw only** (from t3code’s /side and /btw): “/btw why …” in the composer starts one and sends the question; the New Subchat row goes. The title’s menu and the reply’s Start Subchat stay.
