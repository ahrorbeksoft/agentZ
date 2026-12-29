# 9. Headers (settles w3-21, w4-42, w3-14; with them w3-15; 46-6 and 33-4 touch the same buttons)

Picture `img/09-headers.png`, drawn by `r9.js`. Every thread's header is: project tile and name (or its parent), "/", the thread's name with ⌄. The name opens the thread's menu; a double click renames.
The main header of an agent's thread stays as it is, with Details at its end (consistency 7).

## A (my pick): the same everywhere

**A terminal thread** (`terminal_thread_view.rs`, `render_toolbar`). Height, padding, color and rule stay (`TOOLBAR_HEIGHT` 36, `px_2`, `title_bar_background`, `border`); the gap goes from 6 to 4 px, as an agent thread's.
- Start: `render_home_crumb` with its slash, as an agent thread's (tile 14 px, name 12 px muted, a click = New Thread there; with no project the folder's crumb). Then the title button (`TitleButton`:
  12 px, `text`, ⌄ 12 px muted, hover `ghost_element_hover`, `ghost_element_selected` while open) with a 14 px muted terminal icon, 6 px, before the name, as `render_terminal_crumbs` has it (december-26 7 A).
  `TitleButton` is private to `agent_view/header.rs` and has no icon: share it and give it an optional one.
- Name: the thread's title. When that is just the project's name (a shell in the project's folder is named after it) it's the word topic 13.1 settles, "Terminal" (A there, as drawn) or "Shell" (B), so it isn't
  "storefront / storefront". A renamed one, one in a subfolder, a command and an agent CLI keep their title. Only here: the sidebar's row keeps its name. Rename starts from the real title.
- "login shell" or the command, and the title a program gives its window: in the name's tooltip ("login shell · ~/storefront"), not in the line. (With 13.1 A "login shell" is "Terminal" everywhere, so only the folder is left.)
- End, left to right, only what applies: "Exited with code 1" (12 px muted) and Restart (as today's outlined one) once its shell has ended; then the changes count (`render_changes_button`'s outlined
  +12 −3, accent while Changes is open) while `changes.files > 0`, so after an agent CLI's turn changed something here. No bare ±, no ×.
- The name's menu, muted 14 px icons: Rename (`Pencil`), Restart (`RotateCw`; not while an agent CLI runs; asks first while a program runs in a plain shell, 46-6), Changes (`Diff`, Ctrl-D),
  Add Project (`Plus`; only when its sidebar menu has it: its folder is in no project yet) | Close Terminal (`Close`, Ctrl-Shift-W / Cmd-W; asks while a program runs, as now). It takes the place of the sidebar menu's Delete…, the same act.
- Rename: the field in the name's place, as an agent thread's (`render_rename_input`; `ProjectStore::set_custom_title`, Escape puts it back).
- What the count opens is 33-4's question (it counts all turns, a click opens the latest one).
- In the thread's own tab (full screen): `add_title_items` gives the same menu, so Restart and Close Terminal stay reachable; at the end of the tabs `render_tab_tools` has "Exited…" and Restart only once ended, and the count.
- Open as a tab (it's another thread there), it keeps this header under the tabs, as it keeps its toolbar today.
| Today | In A |
|---|---|
| Restart, always there | the name's menu; a button once the shell has ended |
| ± | the name's menu, Ctrl-D, the panel's + menu; the count stays in the header |
| × | the name's menu, Ctrl-Shift-W / Cmd-W |
| login shell, window title | the name's tooltip |

**A thread in a tab** (`agent_view/subthread_head.rs`, `render_crumb_line`): the line shows for every agent thread in a tab, not only `is_subthread`.
- `CRUMB_LINE_HEIGHT` and `file_viewer/render.rs`'s `HEADER_HEIGHT` (34) go: `TOOLBAR_HEIGHT` (36) for all, as Changes (w3-15). `px_2`, gap 4, rule `border`, on the conversation's color, as now.
- Subthread and subchat: "‹ parent" (12 px muted, a click opens the parent) / name ⌄. Another thread: `render_home_crumb` / name ⌄, with the machine's name when it's on another one (`project_label` does it).
  The slash is `render_crumb_slash` (muted) in all; this line's is the paler placeholder color today.
- The name is 12 px `text` like the main header's (13 px medium today), the same `TitleButton`. In a group narrower than 380 px the parent gives way first, as now, and the project shows only its tile: pass
  `render_home_crumb` the width with this line's own limit, 380, not `PROJECT_ICON_WIDTH`'s 400.
- No Details in it: a thread in a tab has no panel, and the strip under its composer says where it runs. The "Subthread" / "Subchat" tag stays in the main header only.
- The own tab in full screen still has no line, as its tab is its header (december-26 3 A); one that is a subthread or subchat has its parent line there (a subthread has it now, a subchat gets it).

**A subthread's or subchat's own menu** (new, on its name in the main header too, which has none today). `title_items`, `header_title`, `start_rename` and `apply_rename` act on `header_thread`, the parent, for these: give them the
thread itself here. Rename, Regenerate Title, Copy as Markdown, Open as Markdown, Reload Agent (each as for any thread) | Delete… (a subchat only; a subthread goes with its parent). No Pin, no Archive. The subchat row's Delete… in Details stays.
The tab's right-click menu has only a tab's things (topic 8).

## B: only what's missing

The terminal's header starts as in A, and Restart, ± (or its count) and × stay at its end as today; "login shell" goes to the tooltip; its menu has Rename and the three again.
A subchat in a tab gets the subthread's line, both without a menu. Another thread in a tab gets no line: its title's items lead its tab's right-click menu
(`AgentView::add_title_items`, as the own tab), so every entry there has an icon (w3-29). w3-15 (36 px) in both options.

## Must not break

Cmd-W / Ctrl-Shift-W on a terminal thread (as a tab: topic 8). `opens_with_the_changes_last_read` (the count doesn't pop in and move things). `cmd_w_closes_the_terminal_thread`, `a_terminal_threads_tab_has_its_tools`
(`shell/side_panel_tests.rs`), `agent_view/tests/open_subthread.rs` and `delegation.rs` look for `close-terminal`, `own-tab-tools`, `subthread-crumb-line`: update what they find, keep what they check (closing is reachable and asks,
Restart is there once the shell ended, the line names the parent). The phone's header is its own and stays.
docs/architecture.md: Terminals ("so does the × at the right end of its header"), the panel's tabs.
