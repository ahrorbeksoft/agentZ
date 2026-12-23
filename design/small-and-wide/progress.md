# Small and Wide: progress

What the user decided after picking (these win over `decisions.md`, which is generated from the
picks), and what's built.

## Decided after the picks (December 22, 2026)

- **12, the switch:** option A, not C. One switch in the title bar, Full Screen | Side |
  Workspace. The separate Workspaces tab goes once Workspace mode has everything it does.
- **25, Side on a wide window:** tabs first. Things open as tabs in one panel; a tab gets a
  column of its own only by Split Right or by dragging it out.
- **22 and 23, tabs:** the workspace's tabs are at the top, and panes have none. With tabs in
  panes turned on (a setting, off at first) there is no bar at the top, and each pane has boxed
  tabs, never grouped by thread.
- **43, many at once:** nothing.
- **12, the keys:** ⌘⌥1, ⌘⌥2 and ⌘⌥3 (Ctrl+Alt on Linux), not ⌥1 to ⌥3, which type characters.
- **36, notifying:** a failed turn notifies and sounds as a thread that needs the user, also with
  Only when a thread needs you.
- **37, after a Retry:** the red box goes once the Retry works.
- **27 to 31, dragging:** Escape cancels it, whatever is held.

## Built

- [x] 1, 12 to 16, 24, 25: the switch, Full Screen and Side
- [x] 27 to 31: dragging threads
- [x] 36, 37: failed turns
- [x] 5 to 8, 17, 26: files, tabs, pictures and terminals
- [x] 9, 10, 32 to 35: tool calls
- [x] 11, 38 to 42: subthreads
- [x] 2 to 4, 18 to 23: Workspace mode, which takes over the Workspaces view

## Changed after using 0.8.0 (December 23, 2026)

The user's words after trying it. They win over the picks and the decisions above.

- **42, an open subthread:** back to how it was in 0.7.6. The task is the first message's card at
  the top of the conversation, the result is only the last message, and it opens at the end. No
  task line, no result or changed files over the work. The header (project / parent / subthread,
  its state, time and Stop) stays as built.
- **41, the list in the agent panel:** the groups are back: Running, Queued, and "Previous agents",
  folded with its count. The rows keep their new look. An agent's own subagents stay, under
  Previous agents once they end.
- **1, the way back in the column at the right:** not in a subthread, whose Lineage has its parent.
  It stays over files, changes and terminals, with the agent's logo in color.
- **13, the header over what's open in Full Screen:** as a subthread's: project / thread / what's
  open. No ‹ and no agent logo before the thread's title; a click on the title still goes back.
- **16 and 8, terminals:** the header's terminal button goes, in every mode. The agent panel lists
  the thread's terminals, in Full Screen and in Side. In Workspace they are under their thread in
  the sidebar, as its subthreads are. `/terminal` starts one in any thread. ⌘J stays.
- **38 and 39, the cards in the conversation:** stay as they are. The user saw them beside
  0.7.6's and said everything is fine now.

- [x] 42, 41, 1, 13. Opened from a subthread, a thing's header has its parent too: project /
  parent / subthread / what's open.
- [x] Terminals
