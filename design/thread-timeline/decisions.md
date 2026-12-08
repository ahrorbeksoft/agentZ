# Thread Timeline: design decisions

Picked on the design board (`design/thread-timeline/`, see `design/README.md`). Each section is the spec for that part: build the picked option as described, with the comments applied. Generated from `choices.json`; don't edit by hand.

## 1. The line at the head of a running turn: A. t3code’s working row

*While it works*

**Today:** While a turn runs: “Working for 1m 56s ›” with no line under it, and under it only the latest tool call as a live line (“Running ./tooling/bundle-mac.sh…”). Everything else the turn did so far, its messages included, is folded away behind the chevron.

**A. t3code’s working row** (from t3code WorkingTimelineRow): “Working for 1m 56s” in muted text, counting each second, no chevron, and a full-width hairline under it; the turn shows below it as it happens.

## 2. What shows under it while it works: A. The turn as it will read

*While it works*

**Today:** While a turn runs: “Working for 1m 56s ›” with no line under it, and under it only the latest tool call as a live line (“Running ./tooling/bundle-mac.sh…”). Everything else the turn did so far, its messages included, is folded away behind the chevron.

**A. The turn as it will read** (from t3code work-live and thinking rows): Its messages in full, each finished run of tool calls as one line, the running call as a live line with a shimmer, and “Thinking” with the brain at the end while nothing else runs.

**Comment on A:** but i guess, it is grouped you know, and collapsed only the last call and the last thinking (if it is recent shown), when clicked all the tool calls in this group is shown you know

## 3. A run of tool calls between messages: A. t3code’s words

*Tool calls*

**Today:** Inside a finished turn, each call is its own row. Before December 8, a run of calls folded to one line in t3code’s words, and you picked (tool-calls-2, 12B) the changes and “1 failed” at its end.

**A. t3code’s words** (from t3code work-toggle row): The icon of what it mostly did (a hammer when mixed) and “Read 2 files, ran 1 command, and performed 1 other action”; a click opens its rows under it, scrolling past 18 rem. A lone call is just its row.

## 4. A tool call’s row and icon: A. t3code’s icons by kind

*Tool calls*

**Today:** Zed’s rows: the file’s own icon for reads and edits (your pick 1B in tool-calls), a terminal for commands, a hammer for others; the label in words.

**A. t3code’s icons by kind** (from t3code workEntryIconName): An eye for reads, a pen-in-square for edits, a terminal for commands, a magnifier for code searches, a globe for the web, a wrench for other tools, a bot for subagents; muted, 16 px; the time shows on hover at the right; a failed call gets a red ✕.

## 5. Thinking: A. t3code’s thought rows

*Tool calls*

**Today:** A thought is a row of its own: “Thinking” or “Thought” with a chevron, opening to the whole thought in muted text.

**A. t3code’s thought rows** (from t3code ReasoningTraceContent): A thought is a row in its group: the brain, “Thought”, then its first lines in muted text, up to 4 lines; a click shows all of it. While it thinks, “Thinking” shimmers. A run of only thoughts reads “Thought (×3)”.

## 6. Images the work viewed: A. Under the run, inside the fold

*Tool calls*

**Today:** Every image the turn viewed shows under “Worked for”, even while the turn is folded.

**A. Under the run, inside the fold** (from t3code viewed-images row): Thumbnails sit at the end of the run that read them, shown while that run is closed. Folded under “Worked for”, the turn shows none.

## 7. The fold over a finished turn: A. t3code’s turn fold

*A finished turn*

**Today:** Once the turn ends: “Worked for 21m 58s ›” and the changes (+318 −0), then every image the turn viewed as large thumbnails, even while the turn is folded, then the last reply. No line under the fold. Opened, the turn’s rows come back one by one; runs of tool calls between messages are no longer grouped (they were, before the December 8 switch to t3code’s fold).

**A. t3code’s turn fold** (from t3code TurnFoldTimelineRow): “Worked for 21m 58s ›” in muted text with a hairline under it and the time on hover at the right; the reply below. Opened: the turn’s messages and runs in order. A stopped turn reads “You stopped after 3m 4s”.

## 8. The buttons under the reply: B. t3code’s, with Subchat

*A finished turn*

**Today:** Under each turn’s reply: the turn’s time (⏱ 21m 59s), the model (✧, on hover), Copy, Fork from This Response, and Start a Subchat.

**B. t3code’s, with Subchat** (from t3code + agentZ’s Subchat): A’s buttons with Start a Subchat after Reply.
