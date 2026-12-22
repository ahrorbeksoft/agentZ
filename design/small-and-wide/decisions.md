# Small and Wide: design decisions

Picked on the design board (`design/small-and-wide/`, served by `design-board`). Each section is the spec for that part: build the picked option as described, with the comments applied. Generated from `choices.json`; don't edit by hand.

**Status: open.** 42 of 43 topics settled; still open: Many at once.

## 1. Back, in the column at the right: A. A line with the thread’s name

*1. Full Screen · component, used by the topics after it*

**Today:** The explorer has a close button in the agent panel; the way back from a subthread is only in the header.

**A. A line with the thread’s name** (from macOS and iPhone sidebars; t3code’s subthread header): The first line is ‹, the agent with its state, and the thread’s name. All of it can be clicked. The search and the files start under it.

**Provides:** `ui.back`. Build these once and reuse them everywhere below.

## 2. An empty pane: A. A short list

*2. Workspace · component, used by the topics after it*

**Today:** 

**A. A short list** (from Zed’s welcome page): New Thread, Browse Files, New Terminal and Changes with their keys, then your recent threads. Without a project: your projects, New Chat and New Terminal.

**Provides:** `ui.empty`. Build these once and reuse them everywhere below.

## 3. A pane, without tabs: A. As in Workspaces

*2. Workspace · component, used by the topics after it*

**Today:** In Workspaces: the icon, the title, then the agent or folder, the state’s dot, Split Right, Split Down, Zoom and Close. The pane you’re in has a blue outline.

**A. As in Workspaces** (from agentZ today): The same line. The buttons are in the pane you’re in; the others show theirs as the pointer comes over them.

**Provides:** `ui.pane`. Build these once and reuse them everywhere below.

## 4. The tabs at the top: B. What’s in it, and how many more

*2. Workspace · component, used by the topics after it*

**Today:** In Workspaces: a number, or the name you gave it.

**B. What’s in it, and how many more** (from browsers, Ghostty): The thread’s mark with its state and its title, or the file’s if there’s no thread. +2 says there are two more panes.

**Provides:** `ui.tab`. Build these once and reuse them everywhere below.

## 5. Tabs: B. Tabs on a line

*What’s in the panel · component, used by the topics after it*

**Today:** Boxed tabs with lines between them and six buttons at the right (+, Split Right, Split Down, Zoom, Full Screen, Hide).

**B. Tabs on a line** (from Zed; agentZ today, tidied): Today’s tabs with states, titles that shrink properly and three buttons.

**Provides:** `ui.bar`. Build these once and reuse them everywhere below.

## 6. Color in an opened file: C. Your theme’s colors

*What’s in the panel · component, used by the topics after it*

**Today:** One color for everything. On December 15 you chose plain code in messages; this is only about a file you open to read.

**C. Your theme’s colors** (from Zed): As the same file looks in Zed with the theme you picked.

**Provides:** `ui.code`. Build these once and reuse them everywhere below.

## 7. An opened file: A. A clean page

*What’s in the panel · component, used by the topics after it*

**Today:** A toolbar that starts with the path from the disk’s root, cut off at its left, “Read-only”, then lines at full length that run out of the panel.

**A. A clean page** (from Zed and Xcode, pared down; GitHub’s change bars): The name first, its folder dim after it. Lines wrap to the panel, numbers stay dim, and a thin bar marks what this thread added or changed.

**Provides:** `ui.file`. Build these once and reuse them everywhere below.

## 8. A terminal: A. Only the terminal

*What’s in the panel · component, used by the topics after it*

**Today:** The bare grid against the panel’s edge, in the terminal’s own background, titled “zsh” or the folder. A terminal can also open in the drawer under the chat.

**A. Only the terminal** (from Ghostty): The panel’s own background and even margins. Its tab says what runs and whether it’s alive.

**Provides:** `ui.term`. Build these once and reuse them everywhere below.

## 9. A call that isn’t a file or a command: A. A sentence, the server last

*Tool calls · component, used by the topics after it*

**Today:** The tool’s raw name and a wrench: “ToolSearch”, “TaskStop”, “cloudflare-mcp: execute”. Files, commands and agentZ’s own tools already read as sentences.

**A. A sentence, the server last** (from agentZ’s rows today; t3code): What it did, what it acted on, then dimmer the server and what came of it. An MCP tool’s name turns into words: create_issue is “Created issue”.

**Provides:** `ui.callRow`. Build these once and reuse them everywhere below.

## 10. What an MCP call opens to: A. The answer in words

*Tool calls · component, used by the topics after it*

**Today:** Only the answer, as the server printed it: usually raw JSON. What the agent asked for isn’t there; it’s in “What the agent sent”, in the row’s menu.

**A. The answer in words** (from agentZ’s own tools today): The answer’s fields as lines, a list one item a line. “Request” at the foot unfolds what was asked.

**Provides:** `ui.callBody`. Build these once and reuse them everywhere below.

## 11. A subthread’s state, everywhere: A. A ring that turns, a sign when it stops

*Subthreads · component, used by the topics after it*

**Today:** The agent’s logo has a blue dot while it runs, in the panel and on its tab. Waiting for you is the same blue dot; done, failed and stopped have none. In the conversation there’s a spinner, a warning sign, a check or a cross beside the logo instead.

**A. A ring that turns, a sign when it stops** (from new, from the ring macOS turns round an app while it updates): A ring turns round the agent’s logo while it works and is dashed while it’s queued. When it needs you or ends, a small sign sits at the corner: !, ✓, × or a square. Only needing you and failing keep a colored ring.

**Provides:** `ui.subState`, `ui.subWord`. Build these once and reuse them everywhere below.

## 12. Three modes, and the Workspaces tab: C. Three modes in Threads, Workspaces as is

*The three modes*

**Today:** Threads and Workspaces at the top. Workspaces has its own sidebar, terminals and threads in panes, and saved layouts.

**C. Three modes in Threads, Workspaces as is** (from VS Code’s layout button): A button opens the three modes for Threads. The Workspaces tab isn’t touched.

## 13. A file in the thread’s place: A. Nothing

*1. Full Screen*

**Today:** Zoom and Full Screen make the panel bigger, with the thread gone and no file list beside it.

**A. Nothing** (from Zed, Xcode): Only the file and its explorer. Back’s mark shows whether the agent works or needs you.

**Drawn with:** Back, in the column at the right A. A line with the thread’s name, An empty pane A. A short list, A pane, without tabs A. As in Workspaces, The tabs at the top B. What’s in it, and how many more, Tabs B. Tabs on a line, Color in an opened file C. Your theme’s colors, An opened file A. A clean page, A terminal A. Only the terminal, A call that isn’t a file or a command A. A sentence, the server last, What an MCP call opens to A. The answer in words, A subthread’s state, everywhere A. A ring that turns, a sign when it stops.

## 14. The explorer beside a file: A. The whole project

*1. Full Screen*

**Today:** The explorer already takes over the agent panel, but the file then opens elsewhere.

**A. The whole project** (from Zed’s project panel): The tree as it is today, opened to the file you’re in.

**Drawn with:** Back, in the column at the right A. A line with the thread’s name, An empty pane A. A short list, A pane, without tabs A. As in Workspaces, The tabs at the top B. What’s in it, and how many more, Tabs B. Tabs on a line, Color in an opened file C. Your theme’s colors, An opened file A. A clean page, A terminal A. Only the terminal, A call that isn’t a file or a command A. A sentence, the server last, What an MCP call opens to A. The answer in words, A subthread’s state, everywhere A. A ring that turns, a sign when it stops.

**Comment on A:** Back button on top??

## 15. How it opens: C. It fades in

*1. Full Screen*

**Today:** At once: everything jumps on the next frame.

**C. It fades in** (from Things, Stripe’s dashboard): The thread fades into the file in place.

**Drawn with:** Back, in the column at the right A. A line with the thread’s name, An empty pane A. A short list, A pane, without tabs A. As in Workspaces, The tabs at the top B. What’s in it, and how many more, Tabs B. Tabs on a line, Color in an opened file C. Your theme’s colors, An opened file A. A clean page, A terminal A. Only the terminal, A call that isn’t a file or a command A. A sentence, the server last, What an MCP call opens to A. The answer in words, A subthread’s state, everywhere A. A ring that turns, a sign when it stops.

## 16. The terminal: B. In the thread’s place, like the rest

*1. Full Screen*

**Today:** A drawer under the conversation, with a button that makes it fill the thread’s area.

**B. In the thread’s place, like the rest** (from your rule for this mode): ⌘J shows the terminals where the thread was, with the list of them where the agent panel was. ⌘J again goes back.

**Drawn with:** Back, in the column at the right A. A line with the thread’s name, An empty pane A. A short list, A pane, without tabs A. As in Workspaces, The tabs at the top B. What’s in it, and how many more, Tabs B. Tabs on a line, Color in an opened file C. Your theme’s colors, An opened file A. A clean page, A terminal A. Only the terminal, A call that isn’t a file or a command A. A sentence, the server last, What an MCP call opens to A. The answer in words, A subthread’s state, everywhere A. A ring that turns, a sign when it stops.

## 17. Pictures and videos: B. With the others below

*1. Full Screen*

**Today:** A picture in a message opens over the window; one on the disk says “This file isn’t text”.

**B. With the others below** (from Photos, Telegram): A strip has every picture and video of this thread. ← and → go through them.

**Drawn with:** Back, in the column at the right A. A line with the thread’s name, An empty pane A. A short list, A pane, without tabs A. As in Workspaces, The tabs at the top B. What’s in it, and how many more, Tabs B. Tabs on a line, Color in an opened file C. Your theme’s colors, An opened file A. A clean page, A terminal A. Only the terminal, A call that isn’t a file or a command A. A sentence, the server last, What an MCP call opens to A. The answer in words, A subthread’s state, everywhere A. A ring that turns, a sign when it stops.

## 18. Where the agent panel goes: A. A status line, and the card

*2. Workspace*

**Today:** 

**A. A status line, and the card** (from your idea; Zed’s status bar): One line along the bottom says where the focused thread runs, its branch, its changes, who needs you and what’s left. A click on any of them does what it does today, and the button at the right opens the agent panel in its card view, shown here.

**Drawn with:** Back, in the column at the right A. A line with the thread’s name, An empty pane A. A short list, A pane, without tabs A. As in Workspaces, The tabs at the top B. What’s in it, and how many more, Tabs B. Tabs on a line, Color in an opened file C. Your theme’s colors, An opened file A. A clean page, A terminal A. Only the terminal, A call that isn’t a file or a command A. A sentence, the server last, What an MCP call opens to A. The answer in words, A subthread’s state, everywhere A. A ring that turns, a sign when it stops.

**Comment on A:** showing the shit based on the focus of course

## 19. Subthreads and chats in the sidebar: A. Under the threads you have open

*2. Workspace*

**Today:** The sidebar has only threads; what belongs to one is in its agent panel.

**A. Under the threads you have open** (from Zed’s project panel, Slack’s threads): A thread with a pane shows its subthreads and chats, a line each. The others only show how many they have; a click on the number unfolds them. The highlight is only on the thread, subthread or chat whose pane really has the focus: a focused subthread doesn’t light up its thread, and a file or a terminal lights up nothing.

**Comment on A:** but only in workspaces mode

## 20. The file explorer: A. The sidebar’s other side

*2. Workspace*

**Today:** 

**A. The sidebar’s other side** (from Zed’s and VS Code’s project panel): Two buttons at the bottom left turn the sidebar from threads to files and back.

**Drawn with:** Back, in the column at the right A. A line with the thread’s name, An empty pane A. A short list, A pane, without tabs A. As in Workspaces, The tabs at the top B. What’s in it, and how many more, Tabs B. Tabs on a line, Color in an opened file C. Your theme’s colors, An opened file A. A clean page, A terminal A. Only the terminal, A call that isn’t a file or a command A. A sentence, the server last, What an MCP call opens to A. The answer in words, A subthread’s state, everywhere A. A ring that turns, a sign when it stops.

## 21. Dropping a thread into the workspace: A. The part it will take lights up

*2. Workspace*

**Today:** Workspaces lights up half of a pane as you move one pane over another. The middle swaps the two. A thread from the sidebar can’t be dropped there.

**A. The part it will take lights up** (from Zed; Workspaces here): The middle opens it in that pane, in place of what’s there. Near an edge, that half lights up and it splits there: right, down, left or up. The label in your hand says which. It plays in a loop.

**Drawn with:** Back, in the column at the right A. A line with the thread’s name, An empty pane A. A short list, A pane, without tabs A. As in Workspaces, The tabs at the top B. What’s in it, and how many more, Tabs B. Tabs on a line, Color in an opened file C. Your theme’s colors, An opened file A. A clean page, A terminal A. Only the terminal, A call that isn’t a file or a command A. A sentence, the server last, What an MCP call opens to A. The answer in words, A subthread’s state, everywhere A. A ring that turns, a sign when it stops.

## 22. Clicking a thread that has no pane yet: C. In a new tab

*2. Workspace*

**Today:** 

**C. In a new tab** (from browsers; your first words for this mode): It gets a tab of its own at the top, filling the workspace. The panes you had are in their tab, untouched.

**Drawn with:** Back, in the column at the right A. A line with the thread’s name, An empty pane A. A short list, A pane, without tabs A. As in Workspaces, The tabs at the top B. What’s in it, and how many more, Tabs B. Tabs on a line, Color in an opened file C. Your theme’s colors, An opened file A. A clean page, A terminal A. Only the terminal, A call that isn’t a file or a command A. A sentence, the server last, What an MCP call opens to A. The answer in words, A subthread’s state, everywhere A. A ring that turns, a sign when it stops.

## 23. With tabs in the panes turned on: B. The same, with boxed tabs

*2. Workspace*

**Today:** 

**B. The same, with boxed tabs** (from Zed; your pick in Tabs): All as in A, drawn with the tabs you picked for the panel in Side.

**Drawn with:** Back, in the column at the right A. A line with the thread’s name, An empty pane A. A short list, A pane, without tabs A. As in Workspaces, The tabs at the top B. What’s in it, and how many more, Tabs B. Tabs on a line, Color in an opened file C. Your theme’s colors, An opened file A. A clean page, A terminal A. Only the terminal, A call that isn’t a file or a command A. A sentence, the server last, What an MCP call opens to A. The answer in words, A subthread’s state, everywhere A. A ring that turns, a sign when it stops.

## 24. Side, on a 13-inch MacBook: C. The agent panel goes to card view

*3. Side*

**Today:** The agent panel hides and what you opened gets a 360 px strip.

**C. The agent panel goes to card view** (from agentZ today, in a narrow window): While something is open the agent panel is its card, shown here open: the header’s button brings it over the thread, and a click outside puts it away.

**Drawn with:** Back, in the column at the right A. A line with the thread’s name, An empty pane A. A short list, A pane, without tabs A. As in Workspaces, The tabs at the top B. What’s in it, and how many more, Tabs B. Tabs on a line, Color in an opened file C. Your theme’s colors, An opened file A. A clean page, A terminal A. Only the terminal, A call that isn’t a file or a command A. A sentence, the server last, What an MCP call opens to A. The answer in words, A subthread’s state, everywhere A. A ring that turns, a sign when it stops.

## 25. Side, on a wide monitor: A. One panel with tabs + also B. A column for each

*3. Side*

**Today:** One panel up to about half the window, and empty space on both sides of the thread.

**A. One panel with tabs** (from Cursor, Zed): The same as on the MacBook, only wider.

**Drawn with:** Back, in the column at the right A. A line with the thread’s name, An empty pane A. A short list, A pane, without tabs A. As in Workspaces, The tabs at the top B. What’s in it, and how many more, Tabs B. Tabs on a line, Color in an opened file C. Your theme’s colors, An opened file A. A clean page, A terminal A. Only the terminal, A call that isn’t a file or a command A. A sentence, the server last, What an MCP call opens to A. The answer in words, A subthread’s state, everywhere A. A ring that turns, a sign when it stops.

**Also take from B. A column for each** (from Are.na, TweetDeck): Each thing gets its own column while there’s room; after that they become tabs in the last one.

## 26. A file named in a message: A. A small chip

*In every mode*

**Today:** A link in the text, with the path as the agent wrote it.

**A. A small chip** (from Cursor, Notion’s mentions): The file’s icon and name, and the line if the agent gave one. The folder shows on hover; a click opens the file there.

## 27. What you hold: B. The card in the list, a small label outside

*Grabbing a thread*

**Today:** The card never leaves the sidebar. It only slides up and down there while your hand is somewhere else, so nothing is under the pointer.

**B. The card in the list, a small label outside** (from t3code): In the sidebar it’s the raised card. As you leave, it shrinks into a label with the agent and title beside the pointer, and the list goes back to how it was.

**Drawn with:** Back, in the column at the right A. A line with the thread’s name, An empty pane A. A short list, A pane, without tabs A. As in Workspaces, The tabs at the top B. What’s in it, and how many more, Tabs B. Tabs on a line, Color in an opened file C. Your theme’s colors, An opened file A. A clean page, A terminal A. Only the terminal, A call that isn’t a file or a command A. A sentence, the server last, What an MCP call opens to A. The answer in words, A subthread’s state, everywhere A. A ring that turns, a sign when it stops.

## 28. Showing where it can go: B. Both, faintly, as you leave the sidebar

*Grabbing a thread*

**Today:** A red outline lies over half of the agent panel the whole time, with “Open beside” on top of your subthreads, even for the thread that’s already open.

**B. Both, faintly, as you leave the sidebar** (from VS Code, Notion): Both places get a thin dashed outline and a name; the one you’re over fills in.

**Drawn with:** Back, in the column at the right A. A line with the thread’s name, An empty pane A. A short list, A pane, without tabs A. As in Workspaces, The tabs at the top B. What’s in it, and how many more, Tabs B. Tabs on a line, Color in an opened file C. Your theme’s colors, An opened file A. A clean page, A terminal A. Only the terminal, A call that isn’t a file or a command A. A sentence, the server last, What an MCP call opens to A. The answer in words, A subthread’s state, everywhere A. A ring that turns, a sign when it stops.

## 29. In Side: opening it beside: A. Room opens where it will be

*Grabbing a thread*

**Today:** A 240 px red box over the agent panel.

**A. Room opens where it will be** (from Arc’s split view, niri): The thread and its agent panel move over, and an empty column opens after them with the thread’s name. Move away and it closes.

**Drawn with:** Back, in the column at the right A. A line with the thread’s name, An empty pane A. A short list, A pane, without tabs A. As in Workspaces, The tabs at the top B. What’s in it, and how many more, Tabs B. Tabs on a line, Color in an opened file C. Your theme’s colors, An opened file A. A clean page, A terminal A. Only the terminal, A call that isn’t a file or a command A. A sentence, the server last, What an MCP call opens to A. The answer in words, A subthread’s state, everywhere A. A ring that turns, a sign when it stops.

## 30. Moving it in the list: A. Still until you cross

*Grabbing a thread*

**Today:** Picking a card up opens two labels at once, so the whole list jumps before you’ve moved.

**A. Still until you cross** (from iOS’ Reminders): Picking up moves nothing; the cards only make room as you pass them. The labels Pinned and Active come up once you reach the other group.

## 31. Letting go: B. It fades where you let go

*Grabbing a thread*

**Today:** It’s gone on the next frame, and the list jumps back.

**B. It fades where you let go** (from t3code): The label fades out under your hand, wherever that is.

**Drawn with:** Back, in the column at the right A. A line with the thread’s name, An empty pane A. A short list, A pane, without tabs A. As in Workspaces, The tabs at the top B. What’s in it, and how many more, Tabs B. Tabs on a line, Color in an opened file C. Your theme’s colors, An opened file A. A clean page, A terminal A. Only the terminal, A call that isn’t a file or a command A. A sentence, the server last, What an MCP call opens to A. The answer in words, A subthread’s state, everywhere A. A ring that turns, a sign when it stops.

## 32. What the small calls open to: C. The same facts sheet for all

*Tool calls*

**Today:** The answer as sent: TaskStop and SendMessage open to one line of JSON, Monitor to instructions written for the agent, ToolSearch to “Tool: SendMessage”, a skill to “Launching skill: …” or nothing.

**C. The same facts sheet for all** (from Raycast’s details; agentZ’s own tools): Every one opens to a short list: a name dim at the left, its value at the right.

**Drawn with:** A call that isn’t a file or a command A. A sentence, the server last.

## 33. While a call runs: B. And its last line under it

*Tool calls*

**Today:** The row says “Running …” with a small spinner at its end. In a turn that’s still going, the last step is one line whose words shine. No time anywhere; a command’s output and its Stop show once you open it. What’s left running after a turn has its own line at the end, with a time and Stop.

**B. And its last line under it** (from Claude Code; Codex): As A, with one dim line under the row: the last thing it printed, changing in place. It goes when the call ends.

**Drawn with:** A call that isn’t a file or a command A. A sentence, the server last.

## 34. Calls that say nothing to you: B. A smaller, dimmer line

*Tool calls*

**Today:** Each is a row like any other: “ToolSearch”, “Run manage_task”, “Listed MCP tools for linear”. Devin’s “Read shell” already joins its command’s row (tool-calls-3), and hooks that ran fine are hidden.

**B. A smaller, dimmer line** (from Linear’s activity list): Still one line each, but smaller, dimmer and without an icon.

**Drawn with:** A call that isn’t a file or a command A. A sentence, the server last.

## 35. Web searches and pages: A. A list with site icons

*Tool calls*

**Today:** A search opens to its results as one block of text: names with long addresses in brackets. A page opens to the text the agent got, first a line about how it was fetched. Devin sends only “Found 6 results”, or nothing.

**A. A list with site icons** (from t3code’s links; ChatGPT’s sources): One line a result: the site’s icon, the title, the site. A click opens it in the browser. A page opens to its text, drawn, not printed.

**Drawn with:** A call that isn’t a file or a command A. A sentence, the server last.

## 36. In the sidebar: D. The reason is the state

*A failed turn*

**Today:** A turn that ended with an error says “Completed”, in green.

**D. The reason is the state** (from agentZ’s “Pending Approval”, “Awaiting Input”): The red pill says what went wrong in two words: “Connection lost”, “Limit reached”. It stays until you retry or send something.

## 37. In the conversation: A. The error where the reply stopped

*A failed turn*

**Today:** Your message says “Not sent · Retry” although the agent had started to answer it, and a red callout over the composer says “The agent stopped with an error”, with a second Retry.

**A. The error where the reply stopped** (from Zed’s thread error; t3code’s failed turn): A red box ends the reply: what went wrong, Retry and Copy. No callout, and nothing under your message. “Not sent” stays for a message that got no reply at all.

## 38. Subthreads at work, in the conversation: A. One card, a line each

*Subthreads*

**Today:** agentZ’s subthreads share a card with a row each: state, title, model, its latest line, how long, Stop and Open. The agent’s own subagents are cards of their own beside it. A question from any of them is another card, at the end of the conversation.

**A. One card, a line each** (from Zed’s subagent card; GitHub’s checks list): agentZ’s subthreads and the agent’s own share one card. A line says what each does now, and a question is answered in its line. Rows stay in the order they started.

**Drawn with:** A subthread’s state, everywhere A. A ring that turns, a sign when it stops.

## 39. What a subthread brings back: B. A quoted card

*Subthreads*

**Today:** A thin grey row, “Subthread finished: Write checkout tests … 2m 30s Open”, then the agent’s own reply. A click opens the result under it. Several that end together are one row, “4 subthreads finished”.

**B. A quoted card** (from a quoted message in Slack; GitHub’s linked pull requests): The result’s first three lines, the files it changed and what you can do next, with the state’s color down the side. Results that come together sit one under another.

**Drawn with:** A subthread’s state, everywhere A. A ring that turns, a sign when it stops.

**Comment on B:** i hope it doesn't get really big if the result is big you know, no change files, a smaller card maybe, only one line result or something, name, one line result, etc

## 40. The agent’s own subagents: A. The same rows, kept for good

*Subthreads*

**Today:** Different things: while one runs it’s a card with its steps; once it ends, a thin row with a robot. The panel lists it only while it runs, marked “Subagent”, then drops it. agentZ’s subthreads keep their row in both places. Opened, one of its own says at its foot that it takes no messages.

**A. The same rows, kept for good** (from t3code’s subagents panel): Same card, same rows, same list, kept after they end. A row says “Subagent”, and has Stop only when its agent allows it. Opened, its foot says why it takes no messages, as today. Its changes count as the parent’s, so its row has no lines changed.

**Drawn with:** A subthread’s state, everywhere A. A ring that turns, a sign when it stops.

## 41. The list in the panel: B. A tree that never moves

*Subthreads*

**Today:** “Lineage · 2 running”, then Running, Queued, and everything that ended folded under “Previous agents”. Two lines a row: the title, its latest line, how long.

**B. A tree that never moves** (from VS Code’s file tree; t3code’s nesting): One line each, in the order they started, for good. One that started others folds. The state is only in the mark and the word.

**Drawn with:** A subthread’s state, everywhere A. A ring that turns, a sign when it stops.

## 42. An open subthread, and its result: A. Task on a line, then the result

*Subthreads*

**Today:** As a tab in the panel it’s only its conversation, opened at the end: no state, no time, and Stop only in the composer. The task is a card at the very top. The result is its last message, and what it changed isn’t shown.

**A. Task on a line, then the result** (from new, from t3code’s subagent card): The breadcrumb’s line also has the state, the time and Stop. Under it the task is one line that opens. Once it’s done, its result comes next with the files it changed, and the work follows below.

**Drawn with:** A subthread’s state, everywhere A. A ring that turns, a sign when it stops.

## 43. Many at once: None of these

*Subthreads*

**Today:** Nothing. The list in the panel is the only place that has them all.
