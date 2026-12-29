# 13. One name for each thing (settles w3-22, w4-38)

Picture `img/13-names.png`, drawn by `r13.js`: real screenshots with only the words drawn again. Two parts, each picked by
itself ("13.1 today" keeps that one).

## 13.1 Terminal or Shell

The rule for the name, in both options: `ThreadTerminal::name()` (`thread_terminals.rs:74`) is what runs in it, else the word, with
its number from the second on: number 1 → "Terminal", 2 → "Terminal 2". The number is the server's own (`ThreadTerminal::number`),
so a name never changes because another one opened or closed; after closing the first two, "Terminal 3" stays "Terminal 3", and the
count starts again once the thread has none (`highest_numbers`). It
reaches by itself: the agent panel's list, the tab and its tooltip, the header's crumb (`terminal_place.rs`), the phone's drawer.

**A (pick): "Terminal" everywhere.** The word is "Terminal". Also:
- `sidebar/thread_list_rows.rs:768` and `sidebar/phone_home.rs:310`: "Shells" → "Terminals" (words only; the saved fold state, the
  enum and the selectors can keep their names, or rename them in the same change).
- `terminal_thread_view.rs:277`: "login shell" → "Terminal", as the gray text after the title while nothing else is known. A
  command or the program's own title still shows there.
  **If 9 A or 9 B is picked too**, that gray text moves to the name's tooltip, and spec-09's "Shell" (a terminal named only after its
  project) becomes "Terminal": header "storefront / Terminal", tooltip "Terminal · ~/storefront". With 13.1 B or today it stays "Shell".
- `settings_page/restart_updates.rs:147`: "shells start fresh" → "terminals start fresh".
Stays "Shell": Settings › Terminals › Shell on Windows (`terminal_shell.rs`), which is the program you choose, and what agents call
their own background commands (`background_tasks.rs:177`).
Changes: the picked tabs' mocks (december-26 8 A) wrote "Shell" for an idle one; the shelf's name was never a round's question.
docs/architecture.md says Shells for the shelf at 862, 1123 and 1327. `terminal_drawer/tests.rs:173` reads the names.
**B: "Shell", with numbers.** The word is "Shell"; nothing else changes.

## 13.2 Add Project or Open Folder. One action, `OpenFolder` (Ctrl-O / ⌘O)

**A (pick): "Add Project…" everywhere.**
- `shell.rs:693` (welcome page), `main.rs:343` (the Mac's File menu), `shortcut_sheet.rs:203`: "Open Folder…" → "Add Project…".
  The icon stays `FolderOpen`.
- The command palette shows the action's own name ("agentz: open folder"): rename the action `OpenFolder` → `AddProject`, and give
  it `SEARCH_TERMS` "open folder" in `command_palette.rs`, so the old word still finds it.
- `project_switcher.rs:438`, with no projects: "Open a folder to add your first project" → "Add your first project".
- Already right: `project_switcher.rs:466`, `agent_view/new_thread.rs:289`, the dialog ("Add a project on …", `add_project_modal.rs`).
- Tests find the welcome page's row by its words: `welcome-Open Folder…` in `shell/draft_tests.rs` and `shell/mobile_tests.rs`.
- docs/architecture.md: 957, 3914, 4280 and 6850.
- "Open Folder" stays free for what opens a folder in Finder or the editor.
Changes empty-states 2 C (the word on the welcome page only). + with no projects stays New Thread (it asks for a project first).
**B: "Open Folder…" everywhere.** `project_switcher.rs:466` and `new_thread.rs:289` change instead, and the dialog: "Open a folder on…",
"Open a folder on {machine}", the phone's title "Open Folder". Changes chats 5 D (the word in the new thread's menu).
**In both** "Add Project" stays on a terminal's menu (`sidebar/thread_menu.rs:409`) and in the question before moving a thread (`:556`): they
make the folder you're already in a project, and open nothing.

Check after either: `grep -rn '"Open Folder\|"Add Project'` in `crates/app/src` (README.md and site/ don't use either word today).
