# Thread Timeline: design decisions

Picked on the design board (`design/thread-timeline/`, see `design/README.md`). Each section is the spec for that part: build the picked option as described, with the comments applied. Generated from `choices.json`; don't edit by hand.

## 1. The line at the head of a running turn: Not decided yet

*While it works*

**Today:** While a turn runs: “Working for 1m 56s ›” with no line under it, and under it only the latest tool call as a live line (“Running ./tooling/bundle-mac.sh…”). Everything else the turn did so far, its messages included, is folded away behind the chevron.

## 2. What shows under it while it works: Not decided yet

*While it works*

**Today:** While a turn runs: “Working for 1m 56s ›” with no line under it, and under it only the latest tool call as a live line (“Running ./tooling/bundle-mac.sh…”). Everything else the turn did so far, its messages included, is folded away behind the chevron.

## 3. A run of tool calls between messages: Not decided yet

*Tool calls*

**Today:** Inside a finished turn, each call is its own row. Before December 8, a run of calls folded to one line in t3code’s words, and you picked (tool-calls-2, 12B) the changes and “1 failed” at its end.

## 4. A tool call’s row and icon: Not decided yet

*Tool calls*

**Today:** Zed’s rows: the file’s own icon for reads and edits (your pick 1B in tool-calls), a terminal for commands, a hammer for others; the label in words.

## 5. Thinking: Not decided yet

*Tool calls*

**Today:** A thought is a row of its own: “Thinking” or “Thought” with a chevron, opening to the whole thought in muted text.

## 6. Images the work viewed: Not decided yet

*Tool calls*

**Today:** Every image the turn viewed shows under “Worked for”, even while the turn is folded.

## 7. The fold over a finished turn: Not decided yet

*A finished turn*

**Today:** Once the turn ends: “Worked for 21m 58s ›” and the changes (+318 −0), then every image the turn viewed as large thumbnails, even while the turn is folded, then the last reply. No line under the fold. Opened, the turn’s rows come back one by one; runs of tool calls between messages are no longer grouped (they were, before the December 8 switch to t3code’s fold).

## 8. The buttons under the reply: Not decided yet

*A finished turn*

**Today:** Under each turn’s reply: the turn’s time (⏱ 21m 59s), the model (✧, on hover), Copy, Fork from This Response, and Start a Subchat.
