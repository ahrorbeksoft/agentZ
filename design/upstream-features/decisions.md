# Features from the references (Dec 21): design decisions

Picked on the design board (`design/upstream-features/`, served by `design-board`). Each section is the spec for that part: build the picked option as described, with the comments applied. Generated from `choices.json`; don't edit by hand.

**Status: settled.** All 13 topics are decided. `design-board handoff upstream-features` exports the picked mocks for building.

## 1. Only when a thread needs you: A. t3code’s switch, sounds too

*Notifications*

**Today:** Settings › Notifications has Volume, Sound when finished (default When in another thread), Sound when input is needed (default Always), and one switch, Notify when agentZ isn’t focused, for every kind of system notification (`Shell::notify_attention`). Each sound can already be set to Never on its own; system notifications can’t be split by kind. A failed turn notifies as Finished: agentZ has no failure kind (`ThreadStatus` has Completed, Waiting, Working, AwaitingInput and PendingApproval).

**A. t3code’s switch, sounds too** (from t3code 13df8580d (“Only when a thread needs you”)): A switch under System notifications: on, finished turns raise no system notification and play no finished sound; approvals and questions still do. Off by default. The Finished sound row dims while it’s on.

## 2. ⌃Tab and ⌃⇧Tab switch threads: A. Sidebar order, wrapping

*Threads*

**Today:** ⌘⇧[ and ⌘⇧] open the card above or below the open one in the sidebar’s order (Previous Thread, Next Thread in `sidebar/switching.rs`), stopping at the first and last card; ⌘1–⌘9 open the first nine, and holding ⌘ shows their keys. ⌃Tab isn’t bound in the shell. agentZ keeps a list of recently opened threads (`Shell::recent_threads`) but only to keep their views loaded.

**A. Sidebar order, wrapping** (from t3code 14ff392f7): ⌃Tab opens the next card and ⌃⇧Tab the previous one, in the order ⌘1–⌘9 count; past the last card it goes back to the first. ⌘⇧[ and ⌘⇧] wrap the same way, as t3code’s now do. In a focused terminal ⌃Tab stays the terminal’s.

## 3. Show only some machines’ threads: A. Machines in the project picker

*Threads*

**Today:** The title bar’s project picker (`project_switcher.rs`) lists All projects, Chats, then each machine’s projects under its name; picking one shows that project only. There’s no way to show every project of some machines. The Usage and Stats sheets have an “All machines ⌄” filter in their header (`sheet_header::machine_filter`).

**A. Machines in the project picker** (from t3code 16397d2fb, 31a06fa58): A Machines group at the bottom of the project picker, open while some are hidden: All machines and a check for each, This Mac marked This machine. The button says “All projects · 2 machines”. When the filter hides every thread, the list says so with Show all machines.

## 4. Recent searches in the sidebar search: A. Listed inline while empty

*Threads*

**Today:** The sidebar’s search (`sidebar/search.rs`) replaces the thread list with results while there’s a query; focused and empty, it shows the thread list. Nothing is remembered between searches.

**A. Listed inline while empty** (from t3code 07d005265): Focusing the empty search shows Recent searches in the list’s place, newest first, each with ↖; ↑ ↓ and Enter pick one, a click fills it in. Clear search history under them. Typing shows results as today.

## 5. Add a secret to your message: A. Secret… and /secret, with a dialog

*Composer*

**Today:** A secret reaches an agent only when it asks: its `request_secret` card saves the value to an owner-only file (`secret_files.rs`, `secrets/files/`, deleted after 24 hours) and the agent gets the path. A key you paste into a message goes into the conversation, the agent’s vendor and its session files. The paperclip’s Add Context menu has Files & Directories, Threads, Artifacts and Image; the / menu has the agent’s commands and /btw.

**A. Secret… and /secret, with a dialog** (from t3code 431cfeb14): Secret… in the paperclip’s menu and /secret in the / menu open Add a secret: Value (masked, with Show) and Name (filled in from a known key shape, letters, digits and underscores), then Add to message. The message shows a key chip named OPENAI_API_KEY; the agent gets “OPENAI_API_KEY (saved in `…/secrets/files/…`; read it inside commands and never print it)”, the same file a request_secret answer makes.

## 6. A /fork command: A. /fork forks from the last reply

*Composer*

**Today:** Fork from This Response sits beside Copy under a finished reply (not in a subthread) and makes “ fork” with the conversation up to there, then opens it (`agent_view/forks.rs`). The / menu lists the agent’s own commands and agentZ’s /btw, which yields to an agent’s own /btw.

**A. /fork forks from the last reply** (from t3code aafbbc2b5, cadb3f253, 9d4864c19): /fork in the / menu, “Fork from the last response”; Enter forks at once from the last finished reply, as its Fork from This Response would, and opens the fork. Not offered while the agent works or waits on an approval or a question, nor in a subthread; offered in a /btw side chat. An agent’s own /fork wins, as with /btw (t3code hides the agent’s instead).

## 7. Background work details: A. Unfolds under the line

*Thread*

**Today:** Work an agent left running is a line ending the conversation (`agent_view/background_tasks_section.rs`): “Waiting on 2 commands” with their names dimmed, Details once there’s more than one, and Stop for all. Details opens a popover (`background_tasks.rs`) with a row each: a spinner, the name, “Shell · Waiting · 1m 12s”, and Stop.

**A. Unfolds under the line** (from t3code 3f787bcd1, without its output): Details unfolds the rows under the line, in the conversation, and becomes Hide. Rows hang off the line under a Commands (or Tasks) label, each with its time, Waiting, and Stop. Details also shows for one task whose name is cut off.

## 8. Stop a push: A. Stop while it pushes

*Thread*

**Today:** The thread panel’s Commit block (`thread_inspector/git.rs`) has a message, Commit & Push and Commit. While it runs, the row shows a spinner and both buttons are off; a push can’t be stopped and runs until git gives up (`git_actions.rs`, with no password prompt). The Commit block shows by default; the panel’s blocks can each be hidden.

**A. Stop while it pushes** (from t3code 2becd9857): While pushing, the buttons give way to “Pushing… 6s” and Stop. Stop ends git’s push; the commit stays, and a push the remote already took isn’t undone. The outcome says “Committed a1b2c3d; push stopped”.

## 9. Words dictation should spell your way: B. A table of terms

*Dictation*

**Today:** Settings › Dictation has Dictation (shortcut, mode, when I finish, tones, microphone), the languages, and Clean-up (Clean up dictations, Provider, Model, Reasoning effort, Instructions, Try It). There’s no vocabulary: recognized text goes in as tinyasr hears it, and the clean-up prompt (`dictation/cleanup.rs`, built-in or your own instructions) knows none of your words. tinyasr takes no word hints that I found, so a vocabulary can only work after recognition.

**B. A table of terms** (from new, over Dictator’s term (written, heard)): The same behavior as A, entered as rows: Written, and Sounds like (optional, several separated by commas), with Add Term and a × on each.

## 10. Pause an account: A. An Enabled switch on its card

*Accounts*

**Today:** Settings › Agents › an agent › Account lists its accounts as lines; a line opens its card (avatar, name, plan, limits, When a limit is reached, ⋯). The ⋯ menu has Rename…, Use for New Threads, Color, Refresh Usage, Open Usage Page, Show in Finder, Log Out and Remove Account…. Setting one aside means Log Out (its login is gone) or Remove (everything is gone); otherwise its usage is still read and it’s still offered.

**A. An Enabled switch on its card** (from OpenUsage 235cdf5, ecfa390): An Enabled row on the account’s card. Off, the account keeps its login, name, color and settings; its usage isn’t read; it’s left out of the Usage sheet, the composer’s gauge, the agent pickers and orchestrator_capabilities, and no new thread or limit switch goes to it (a paused default hands New Threads to the next account). Its line says Paused. Threads already on it keep it. Turning it back on reads its usage again.

## 11. A branch name that’s taken: B. A suffix for agents only

*Worktrees*

**Today:** Making a worktree or pasture checks the branch first and refuses a taken one: “the branch `fix-login` already exists; choose another name” (`workspaces.rs`, lines 85–98). That goes for New Worktree, an agent’s `workspaceStrategy.branch` in agentz_thread_launch and delegate_task, and agentz_workspace_handoff’s `branch`. Without a name the branch is agentz/, which doesn’t collide. An agent that picks a name like fix-login fails and has to try again.

**B. A suffix for agents only** (from new, t3code’s suffix for agents): Agents’ names get the free suffix as in A, and their tool answer names the branch made (“branch: fix-login-2”). New Worktree keeps refusing a name you typed, saying so as you type, so you choose.

## 12. Faster worktree checkouts: A. Build it

*Worktrees*

**Today:** A new worktree runs plain `git worktree add ` (`workspaces.rs`), which checks files out with one worker unless your git config sets `checkout.workers`. Pastures copy the folder instead (clonefile on macOS), so they don’t change.

**A. Build it** (from t3code e2088b0b0): Run it as `git -c checkout.workers=N worktree add …`: N is the number of cores, capped at 6 on macOS (APFS serializes metadata writes, so more workers only contend), and 0 (one per core) on Linux and Windows. A `checkout.workers` in your own git config wins.

## 13. Going back to an agent after another one compacted: B. A new session after a compaction

*Agent switching*

**Today:** Switching agents keeps the old agent’s session (`thread_details.rs` lines 144–152, `other_sessions`, with how many entries it had seen). Switching back resumes that session and hands it what came since. If the other agent compacted meanwhile, Claude still resumes its own session from before, with the whole history the compaction dropped, plus a handoff of everything since.

**B. A new session after a compaction** (from t3code 2d59394e6): A finished compaction by another agent retires the sessions from before it: switching back starts Claude on a new session with a handoff of the thread as it stands after the compaction (its summary and what came after). Without a compaction in between, it resumes as today.
