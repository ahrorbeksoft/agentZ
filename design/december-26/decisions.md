# Your list of December 26: design decisions

Picked on the design board (`design/december-26/`, served by `design-board`). Each section is the spec for that part: build the picked option as described, with the comments applied. Generated from `choices.json`; don't edit by hand.

**Status: settled.** All 15 topics are decided. `design-board handoff december-26` exports the picked mocks for building.

## 1. The side panel’s icon: A. In the title bar, at its right end

*One layout with a side panel · component, used by the topics after it*

**Today:** The title bar has Full Screen, Side and Workspace, with keys ⌘⌥1 to ⌘⌥3. Only in Side does the thread’s header have the panel’s icon, and the panel’s own × hides it too.

**A. In the title bar, at its right end** (from VS Code and Xcode; agentZ’s sidebar icon): The sidebar’s icon is at the left end, the panel’s at the right. It’s always in the same place, whatever is open. ⌘⌥B does the same, as in Zed and t3code. Goes: the switch and its three keys, the icon in the thread’s header, the panel’s ×.

**Provides:** `ui.panelIcon`. Build these once and reuse them everywhere below.

## 2. Opening something: A. It moves what’s open beside the thread

*One layout with a side panel*

**Today:** The mode decides. Full Screen puts a file in the thread’s place, Side opens the panel by itself, and Workspace gives it a new tab at the top.

**A. It moves what’s open beside the thread** (from agentZ’s switch today, from Full Screen to Side): Click the icon over a file and the thread comes back with the file beside it. Click it again and you have the thread alone; the tabs are kept. A subthread, a chat, the changes and a terminal do the same. Goes: Side’s habit of opening the panel by itself.

**Drawn with:** The side panel’s icon A. In the title bar, at its right end.

## 3. The panel, full screen: A. The thread is the first tab

*One layout with a side panel*

**Today:** Full Screen on the panel covers the thread: only the panel’s tabs are left. Threads next to each other are Workspace’s.

**A. The thread is the first tab** (from your words; a browser’s pinned tab): It comes first and has no ×, as it’s the thread you’re in. Its header goes, since the tab has its name, and Details moves to the end of the tabs. Splits stay: Split Right, Split Down, or drag a tab to an edge. The tab you were in stays in front, and leaving full screen puts the thread back. Goes: Workspace, whose tabs and splits these are.

**Drawn with:** The side panel’s icon A. In the title bar, at its right end.

## 4. Going to another thread: A. The panel stays as it is, with that thread’s tabs

*One layout with a side panel*

**Today:** In Side the panel is each thread’s own: it opens and closes by itself as you click through the sidebar. In Workspace a click opens the thread in a new tab, next to the others.

**A. The panel stays as it is, with that thread’s tabs** (from Zed’s docks, which are the window’s and not a file’s): Closed, open or full screen is one state for the whole app, set only by the icon. The tabs are each thread’s. One with nothing opened yet shows its changes; a chat has none, so it shows alone. To see two threads at once, drag one from the sidebar onto the panel, as today. Goes: the panel’s state for each thread.

**Drawn with:** The side panel’s icon A. In the title bar, at its right end.

## 5. What goes with Workspace: A. All of it

*One layout with a side panel*

**Today:** Workspace is a mode of its own: workspaces with tabs at the top, each split in panes, lines under each thread in the sidebar, and a status line in place of the agent panel.

**A. All of it** (from your words): Splits stay, as part of the panel. Everything else goes or is somewhere already: the table names each thing. Goes: workspaces, saved layouts, the lines in the sidebar, the status line, Tabs in panes.

## 6. What’s left for Settings: A. Nothing

*One layout with a side panel*

**Today:** Panels has Thread panel, Panel widths, Tabs in panes and Reset layout. The three modes aren’t in Settings; the switch is the only place.

**A. Nothing** (from new): The icon is the only control, and it stays as you left it. Goes: Tabs in panes.

## 7. The way back from a terminal: A. Above it: the thread’s title

*Terminals in the agent panel*

**Today:** In Full Screen a click on a terminal swaps the whole agent panel for a list of terminals, with a line back to the thread over it. In Side it opens in a drawer under the conversation.

**A. Above it: the thread’s title** (from agentZ’s chats and subthreads; t3code’s breadcrumb): The header says project, thread, terminal, as it does for a chat. A click on the thread’s title goes back, and so does ⌘J. Esc stays the terminal’s. Goes: the list of terminals that took the agent panel’s place, with its line back.

**Drawn with:** The side panel’s icon A. In the title bar, at its right end.

## 8. A terminal beside the thread: A. A tab for each terminal

*Terminals in the agent panel*

**Today:** In Side a click on a terminal opens a drawer under the conversation, unless the terminals were moved to the panel’s one Terminal tab, which has a strip of its own for several.

**A. A tab for each terminal** (from t3code’s right panel, Zed’s terminal tabs): Its tab has its name and a dot while it runs. A click on its row goes to its tab. Closing the tab leaves it running; × in the list ends it. On a laptop the agent panel is behind Details while the side panel is open, as for everything else. Goes: the drawer under the conversation, the Terminal tab and its strip.

**Drawn with:** The side panel’s icon A. In the title bar, at its right end.

## 9. CPU, memory, swap and disk: C. Swap on Memory’s bar

*Agent panel*

**Today:** CPU is a percentage; Memory and Disk are “used / total”. There’s no swap. On your 8 GB Mac, Memory always reads 8.00 GB / 8.00 GB, because the memory macOS compresses is counted twice. That number is being fixed on its own: it will be “Memory Used”, as in Activity Monitor.

**C. Swap on Memory’s bar** (from new): Memory’s bar goes on into swap, in a dimmer tone: “94% + 3.1 GB”. No row of its own. Removes the amounts from the rows.

## 10. When a row turns amber or red: A. Each by what matters for it

*Agent panel*

**Today:** The rows take a color only when work on the machine has to wait, never for being full. On a Mac that leaves CPU plain even at 100%: nothing there tells agentZ that work waits for it. Memory follows macOS’s own warning, and Disk turns amber under 20 GB or 15% left, whichever is less, and red under 5 GB or 5%.

**A. Each by what matters for it** (from agentZ’s Context bar for CPU, Activity Monitor for memory): CPU by how busy it was for the last 15 seconds, at the same marks as the Context bar in this panel. Memory and Swap together, when the system itself says memory is short: the yellow and the red in Activity Monitor. Disk as today. Removes the rule that a busy CPU stays plain while work gets through.

## 11. The usage bars: left or used?: C. Green while there’s plenty

*Agent panel*

**Today:** The usage bars show what’s left, and the machine’s bars over them show what’s used. So a full bar is good news in one block and bad news in the other. Usage already has colors: amber at 15% left or when you spend too fast for the reset, red at 10% left.

**C. Green while there’s plenty** (from agentZ until December 12): Still what’s left, but the bar and its number are green until they turn amber or red. Removes the plain look you picked for them.

## 12. The file list: A. One line on top, a line between

*Agent panel*

**Today:** Files gives the whole panel to the list, as in your picture: “‹ Details” right on top of the search field, then folders and files as one run of equal rows. The five folders whose names start with a dot come first.

**A. One line on top, a line between** (from t3code’s Files panel; the file list in agentZ’s own Workspace): The way back and the search share the top line, with a rule under it. Then the folders, a thin line, and the files. The dot folders come last among the folders, dimmed. Removes the Details row and the box around the search.

## 13. What replaces the turning ring: A. The icon, with a still dot

*Subthreads*

**Today:** A blue ring turns round the agent’s icon while a subthread works. It’s one mark, in seven places: the card in the main thread, the agent panel’s list (the lineage), a subthread’s header, its tab, its pane’s header in Workspace, the lines under a thread in Workspace’s sidebar, and the list of agents in Workspace’s status line. Needing you and failing have a still ring in amber or red with a small sign; done has a green check and no ring. The card you get by pointing at a row in the panel has a spinner that stands still; it takes the new mark too.

**A. The icon, with a still dot** (from t3code’s subagents; the dot agentZ’s threads already have): No rings at all. A blue dot at the icon’s corner while it works, and today’s small signs for the rest: ! when it needs you, ✓ done, × failed. Removes the turning ring and the amber and red ones.

## 14. Working, on the sidebar’s cards: B. A dashed circle that doesn’t turn

*Sidebar*

**Today:** A card at work has a small spinner beside Working. Every other state has a still dot. The phone’s list has the same spinner, without the word; it follows what you pick.

**B. A dashed circle that doesn’t turn** (from t3code’s sidebar): A 14 px dashed circle in the spinner’s place. Removes the spinner.

## 15. The dictation button: B. An outline, and today’s bars

*Composer*

**Today:** A microphone on a fill so faint that it reads as a bare icon. While you talk it becomes a wider red pill, with five bars that jump to your voice and a stop square. While the last words are written down it’s a spinner. The context ring before it goes, as you asked, so it isn’t drawn here.

**B. An outline, and today’s bars** (from agentZ today): The same outline, and today’s red pill while you talk, with its bars. The microphone fades while the last words are written down. Removes the spinner.

---

*Written by hand from here on: what the user asked for in words on December 27, 2026, after the picks. `design-board decisions` would drop it, so don't run it on this round.*

## 16. One icon for each status

**The user's words:** "make the status of threads consistent, I chose a dashed circle for working, other shit like completed should be something like same sized done icon or something, for awaiting input there should be something you know, so it feels and looks consistent".

Every status of a thread has an icon of its own, 14 px, an outline in the status's color, in place of the 6 px dots (`img/statuses.png`; lucide's, which t3code draws its own notifications with):

| Status | Icon | Color, as today |
|---|---|---|
| Working | dashed circle, still (topic 14 B) | blue |
| Awaiting Input | ? in a circle | purple |
| Pending Approval | ! in a circle | amber |
| Completed | check in a circle | green |
| Failed, in whatever words it says why | × in a circle | red |
| Waiting | clock | muted |

It's the same icon wherever a thread's status shows by itself: the sidebar's cards, the phone's list and thread header, and the project switcher. Where the status is a mark at the corner of an agent's icon (tabs, the line back), threads and subthreads have the same small marks, those of topic 13 A: a dot while it works, !, ✓ and ×; with ? for Awaiting Input.

## 17. Dragging the panel's tabs

**The user's words:** "I wanna be able to drag any tab inside that panel to organize things or maybe split etc you know".

*Any* tab: a file, the changes, each terminal, a subthread, a chat, another thread, and in full screen the thread's own tab too. This is what the panel's tabs do already (`design/panels`, topics 8 A and 11 A), for all of them, beside the thread and in full screen alike:

- Along its line of tabs, to put them in another order.
- Onto another group's line of tabs, or the middle of another group, to go in with its tabs.
- To an edge of a group, its own included, to split it there. The half it would take lights up.

The thread's own tab is first and has no ×, as picked in topic 3, until it's dragged; then it stays where it was put, for that thread. Leaving full screen puts the thread back beside the panel, and the next full screen has its tab where it was. Letting go anywhere else, or Escape, changes nothing.
