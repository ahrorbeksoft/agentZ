# Small and Wide: design decisions

Picked on the design board (`design/small-and-wide/`, served by `design-board`). Each section is the spec for that part: build the picked option as described, with the comments applied. Generated from `choices.json`; don't edit by hand.

**Status: open.** 4 of 31 topics settled; still open: The agent panel, part of the thread, A call that isn’t a file or a command, What an MCP call opens to, A subthread’s state, everywhere, Side, on a 13-inch MacBook, Side, on a wide monitor, Full: a file in the thread’s place, Full, on a wide monitor, Full: the top line and the way back, Full: the explorer, Full, for everything else, Which mode a click uses, What’s open once you’re back, How it opens, A file named in a message, What the small calls open to, While a call runs, Calls that say nothing to you, Web searches and pages, In the sidebar, In the conversation, Subthreads at work, in the conversation, What a subthread brings back, The agent’s own subagents, The list in the panel, An open subthread, and its result, Many at once.

## 1. Tabs: A. Soft tabs

*What’s in the panel · component, used by the topics after it*

**Today:** Boxed tabs with lines between them and six buttons at the right (+, Split Right, Split Down, Zoom, Full Screen, Hide).

**A. Soft tabs** (from Cursor 3, Arc, Safari): No boxes and no lines: the open tab is a soft shape, the rest are plain words. Each mark carries its state. At the right only +, Expand and Close.

**Provides:** `ui.bar`. Build these once and reuse them everywhere below.

## 2. Color in an opened file: C. Your theme’s colors

*What’s in the panel · component, used by the topics after it*

**Today:** One color for everything. On December 15 you chose plain code in messages; this is only about a file you open to read.

**C. Your theme’s colors** (from Zed): As the same file looks in Zed with the theme you picked.

**Provides:** `ui.code`. Build these once and reuse them everywhere below.

## 3. An opened file: A. A clean page

*What’s in the panel · component, used by the topics after it*

**Today:** A toolbar that starts with the path from the disk’s root, cut off at its left, “Read-only”, then lines at full length that run out of the panel.

**A. A clean page** (from Zed and Xcode, pared down; GitHub’s change bars): The name first, its folder dim after it. Lines wrap to the panel, numbers stay dim, and a thin bar marks what this thread added or changed.

**Provides:** `ui.file`. Build these once and reuse them everywhere below.

## 4. A terminal: B. A line about what runs

*What’s in the panel · component, used by the topics after it*

**Today:** The bare grid against the panel’s edge, in the terminal’s own background, titled “zsh” or the folder. A terminal can also open in the drawer under the chat.

**B. A line about what runs** (from VS Code’s tasks; Claude Desktop’s background tasks): While something runs, one line over the grid: the command, how long, the address it serves, Restart and Stop. At a bare prompt the line isn’t there.

**Provides:** `ui.term`. Build these once and reuse them everywhere below.

## 5. The agent panel, part of the thread: Not decided yet

*Side and Full · component, used by the topics after it*

**Today:** A column in another color with a line before it. What you open goes between the thread and it, or hides it.

## 6. A call that isn’t a file or a command: Not decided yet

*Tool calls · component, used by the topics after it*

**Today:** The tool’s raw name and a wrench: “ToolSearch”, “TaskStop”, “cloudflare-mcp: execute”. Files, commands and agentZ’s own tools already read as sentences.

## 7. What an MCP call opens to: Not decided yet

*Tool calls · component, used by the topics after it*

**Today:** Only the answer, as the server printed it: usually raw JSON. What the agent asked for isn’t there; it’s in “What the agent sent”, in the row’s menu.

## 8. A subthread’s state, everywhere: Not decided yet

*Subthreads · component, used by the topics after it*

**Today:** The agent’s logo has a blue dot while it runs, in the panel and on its tab. Waiting for you is the same blue dot; done, failed and stopped have none. In the conversation there’s a spinner, a warning sign, a check or a cross beside the logo instead.

## 9. Side, on a 13-inch MacBook: Not decided yet

*Side and Full*

**Today:** The agent panel hides and what you opened gets a 360 px strip.

## 10. Side, on a wide monitor: Not decided yet

*Side and Full*

**Today:** One panel up to about half the window, and empty space on both sides of the thread.

## 11. Full: a file in the thread’s place: Not decided yet

*Side and Full*

**Today:** Zoom and Full Screen make the panel bigger, with the thread gone and no file list beside it.

## 12. Full, on a wide monitor: Not decided yet

*Side and Full*

**Today:** 

## 13. Full: the top line and the way back: Not decided yet

*Side and Full*

**Today:** 

## 14. Full: the explorer: Not decided yet

*Side and Full*

**Today:** The explorer already takes over the agent panel, but the file then opens elsewhere.

## 15. Full, for everything else: Not decided yet

*Side and Full*

**Today:** Each full view has its own look, and the agent panel hides.

## 16. Which mode a click uses: Not decided yet

*Side and Full*

**Today:** Files always open in the panel. Subthreads follow a setting (Tab or Main view).

## 17. What’s open once you’re back: Not decided yet

*Side and Full*

**Today:** Nothing shows it. You open the panel again to see what’s in it.

## 18. How it opens: Not decided yet

*Side and Full*

**Today:** At once: everything jumps on the next frame.

## 19. A file named in a message: Not decided yet

*Side and Full*

**Today:** A link in the text, with the path as the agent wrote it.

## 20. What the small calls open to: Not decided yet

*Tool calls*

**Today:** The answer as sent: TaskStop and SendMessage open to one line of JSON, Monitor to instructions written for the agent, ToolSearch to “Tool: SendMessage”, a skill to “Launching skill: …” or nothing.

## 21. While a call runs: Not decided yet

*Tool calls*

**Today:** The row says “Running …” with a small spinner at its end. In a turn that’s still going, the last step is one line whose words shine. No time anywhere; a command’s output and its Stop show once you open it. What’s left running after a turn has its own line at the end, with a time and Stop.

## 22. Calls that say nothing to you: Not decided yet

*Tool calls*

**Today:** Each is a row like any other: “ToolSearch”, “Run manage_task”, “Listed MCP tools for linear”. Devin’s “Read shell” already joins its command’s row (tool-calls-3), and hooks that ran fine are hidden.

## 23. Web searches and pages: Not decided yet

*Tool calls*

**Today:** A search opens to its results as one block of text: names with long addresses in brackets. A page opens to the text the agent got, first a line about how it was fetched. Devin sends only “Found 6 results”, or nothing.

## 24. In the sidebar: Not decided yet

*A failed turn*

**Today:** A turn that ended with an error says “Completed”, in green.

## 25. In the conversation: Not decided yet

*A failed turn*

**Today:** Your message says “Not sent · Retry” although the agent had started to answer it, and a red callout over the composer says “The agent stopped with an error”, with a second Retry.

## 26. Subthreads at work, in the conversation: Not decided yet

*Subthreads*

**Today:** agentZ’s subthreads share a card with a row each: state, title, model, its latest line, how long, Stop and Open. The agent’s own subagents are cards of their own beside it. A question from any of them is another card, at the end of the conversation.

## 27. What a subthread brings back: Not decided yet

*Subthreads*

**Today:** A thin grey row, “Subthread finished: Write checkout tests … 2m 30s Open”, then the agent’s own reply. A click opens the result under it. Several that end together are one row, “4 subthreads finished”.

## 28. The agent’s own subagents: Not decided yet

*Subthreads*

**Today:** Different things: while one runs it’s a card with its steps; once it ends, a thin row with a robot. The panel lists it only while it runs, marked “Subagent”, then drops it. agentZ’s subthreads keep their row in both places. Opened, one of its own says at its foot that it takes no messages.

## 29. The list in the panel: Not decided yet

*Subthreads*

**Today:** “Lineage · 2 running”, then Running, Queued, and everything that ended folded under “Previous agents”. Two lines a row: the title, its latest line, how long.

## 30. An open subthread, and its result: Not decided yet

*Subthreads*

**Today:** As a tab in the panel it’s only its conversation, opened at the end: no state, no time, and Stop only in the composer. The task is a card at the very top. The result is its last message, and what it changed isn’t shown.

## 31. Many at once: Not decided yet

*Subthreads*

**Today:** Nothing. The list in the panel is the only place that has them all.
