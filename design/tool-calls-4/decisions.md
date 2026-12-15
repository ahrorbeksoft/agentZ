# Tool calls, from your sessions: design decisions

Picked on the design board (`design/tool-calls-4/`, served by `design-board`). Each section is the spec for that part: build the picked option as described, with the comments applied. Generated from `choices.json`; don't edit by hand.

**Status: settled.** All 10 topics are decided. `design-board handoff tool-calls-4` exports the picked mocks for building.

## 1. A row: A. A sentence

*Components · component, used by the topics after it*

**Today:** A sentence in one gray: “Read src/…”, “Ran ”, with the place, line range and counts dimmer after it. Picked in tool-calls-2; tool-calls-3 put a command’s description in place of the command.

**A. A sentence** (from t3code, today): The verb and what it acted on in the rows’ gray, code in the code font, details dimmer after.

**Provides:** `ui.row`. Build these once and reuse them everywhere below.

## 2. How a row says it failed: B. Icons

*Components · component, used by the topics after it*

**Today:** A red ✕ for a failed call; nothing for a command that exited with an error, since agentZ doesn’t read Devin’s or Antigravity’s exit codes. tool-calls-3 picked the exit code at the row’s end, red for errors and dim for grep’s “nothing found”.

**B. Icons** (from t3code): A red ✕ for errors, dim signs for the rest; the words on hover.

**Provides:** `ui.marks`. Build these once and reuse them everywhere below.

## 3. What holds an opened call: C. A block under the row

*Components · component, used by the topics after it*

**Today:** The row becomes a card’s header and the output its body (tool-calls-2’s pick, Zed’s card); a failed command’s border is dashed red.

**C. A block under the row** (from t3code): The row stays a row; the output is its own rounded block under it.

**Provides:** `ui.card`. Build these once and reuse them everywhere below.

## 4. A file’s lines: B. Numbers, no header

*Components · component, used by the topics after it*

**Today:** As the agent printed them, in a code block: Claude Agent’s “95⇥…” and Antigravity’s “Showing lines 1-43 of 43 / 1: …” with their numbers in the text. In October these had numbers in a gutter; that went on December 8 with the ACP SDK move.

**B. Numbers, no header** (from new): Just the lines with their numbers; the row already says which file and lines.

**Provides:** `ui.fileView`. Build these once and reuse them everywhere below.

## 5. A command’s output: B. The command, then its output

*Components · component, used by the topics after it*

**Today:** Zed’s terminal card: a header with the command, its folder, time, exit code if it failed and Copy, over the output. A script shows on one line in that header.

**B. The command, then its output** (from t3code): The command as a block with a $, colored; the output under it; the exit code at its foot.

**Provides:** `ui.terminal`. Build these once and reuse them everywhere below.

## 6. What a read opens to: C. Reads don’t open

*What opens · component, used by the topics after it*

**Today:** Whatever the agent sent: Claude Agent’s numbered lines, Antigravity’s “Showing lines…” and “1: …”, Devin’s “280 lines” or, loaded again, nothing, so it opens to the read’s JSON. Devin’s sed reads open as a command.

**C. Reads don’t open** (from tool-calls-2’s first pick): A read is a row with its file and range; only an image opens.

**Provides:** `ui.readBody`. Build these once and reuse them everywhere below.

## 7. Calls with nothing to show: A. No chevron; say so in the row

*What opens · component, used by the topics after it*

**Today:** A command that printed nothing has a chevron and opens to nothing (808 of Claude Agent’s, 289 of Devin’s). A call with only its input opens to it as JSON: Devin’s grep and find, skills, Antigravity’s web searches.

**A. No chevron; say so in the row** (from t3code (“No output.”)): They don’t open. A command ends in “no output”; a search says its results weren’t sent.

**Provides:** `ui.empty`. Build these once and reuse them everywhere below.

## 8. Every tool ever called, from each agent: A. All closed

*From your sessions*

**Today:** Today, approximately, from what agentZ stored of the same calls.

**A. All closed** (from today): Every call starts closed; click to open.

**Drawn with:** A command’s output B. The command, then its output, A row A. A sentence, How a row says it failed B. Icons, What holds an opened call C. A block under the row, What a read opens to C. Reads don’t open, Calls with nothing to show A. No chevron; say so in the row.

## 9. A real turn from each agent: A. Every call a row

*From your sessions*

**Today:** Today, approximately: each call’s row as agentZ stored it.

**A. Every call a row** (from Zed): The calls one under another, nothing folded.

**Drawn with:** A row A. A sentence, How a row says it failed B. Icons, What holds an opened call C. A block under the row, A command’s output B. The command, then its output, What a read opens to C. Reads don’t open, Calls with nothing to show A. No chevron; say so in the row.

## 10. Seeing exactly what an agent sent: A. “What the agent sent” on a row

*From your sessions*

**Today:** Nowhere in the app: only the input, as “Input”. Everything in this round was found by loading the sessions again by hand.

**A. “What the agent sent” on a row** (from Zed’s View Raw Input, new): A row’s menu opens a panel tab with that call’s messages, first to last, as JSON.

**Drawn with:** A row A. A sentence, How a row says it failed B. Icons, What holds an opened call C. A block under the row.
