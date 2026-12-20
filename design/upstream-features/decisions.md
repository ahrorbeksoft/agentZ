# Features from the references (Dec 21): design decisions

Picked on the design board (`design/upstream-features/`, served by `design-board`). Each section is the spec for that part: build the picked option as described, with the comments applied. Generated from `choices.json`; don't edit by hand.

**Status: open.** 0 of 13 topics settled; still open: Only when a thread needs you, ⌃Tab and ⌃⇧Tab switch threads, Show only some machines’ threads, Recent searches in the sidebar search, Add a secret to your message, A /fork command, Background work details, Stop a push, Words dictation should spell your way, Pause an account, A branch name that’s taken, Faster worktree checkouts, Going back to an agent after another one compacted.

## 1. Only when a thread needs you: Not decided yet

*Notifications*

**Today:** Settings › Notifications has Volume, Sound when finished (default When in another thread), Sound when input is needed (default Always), and one switch, Notify when agentZ isn’t focused, for every kind of system notification (`Shell::notify_attention`). Each sound can already be set to Never on its own; system notifications can’t be split by kind. A failed turn notifies as Finished: agentZ has no failure kind (`ThreadStatus` has Completed, Waiting, Working, AwaitingInput and PendingApproval).

## 2. ⌃Tab and ⌃⇧Tab switch threads: Not decided yet

*Threads*

**Today:** ⌘⇧[ and ⌘⇧] open the card above or below the open one in the sidebar’s order (Previous Thread, Next Thread in `sidebar/switching.rs`), stopping at the first and last card; ⌘1–⌘9 open the first nine, and holding ⌘ shows their keys. ⌃Tab isn’t bound in the shell. agentZ keeps a list of recently opened threads (`Shell::recent_threads`) but only to keep their views loaded.

## 3. Show only some machines’ threads: Not decided yet

*Threads*

**Today:** The title bar’s project picker (`project_switcher.rs`) lists All projects, Chats, then each machine’s projects under its name; picking one shows that project only. There’s no way to show every project of some machines. The Usage and Stats sheets have an “All machines ⌄” filter in their header (`sheet_header::machine_filter`).

## 4. Recent searches in the sidebar search: Not decided yet

*Threads*

**Today:** The sidebar’s search (`sidebar/search.rs`) replaces the thread list with results while there’s a query; focused and empty, it shows the thread list. Nothing is remembered between searches.

## 5. Add a secret to your message: Not decided yet

*Composer*

**Today:** A secret reaches an agent only when it asks: its `request_secret` card saves the value to an owner-only file (`secret_files.rs`, `secrets/files/`, deleted after 24 hours) and the agent gets the path. A key you paste into a message goes into the conversation, the agent’s vendor and its session files. The paperclip’s Add Context menu has Files & Directories, Threads, Artifacts and Image; the / menu has the agent’s commands and /btw.

## 6. A /fork command: Not decided yet

*Composer*

**Today:** Fork from This Response sits beside Copy under a finished reply (not in a subthread) and makes “ fork” with the conversation up to there, then opens it (`agent_view/forks.rs`). The / menu lists the agent’s own commands and agentZ’s /btw, which yields to an agent’s own /btw.

## 7. Background work details: Not decided yet

*Thread*

**Today:** Work an agent left running is a line ending the conversation (`agent_view/background_tasks_section.rs`): “Waiting on 2 commands” with their names dimmed, Details once there’s more than one, and Stop for all. Details opens a popover (`background_tasks.rs`) with a row each: a spinner, the name, “Shell · Waiting · 1m 12s”, and Stop.

## 8. Stop a push: Not decided yet

*Thread*

**Today:** The thread panel’s Commit block (`thread_inspector/git.rs`) has a message, Commit & Push and Commit. While it runs, the row shows a spinner and both buttons are off; a push can’t be stopped and runs until git gives up (`git_actions.rs`, with no password prompt). The Commit block shows by default; the panel’s blocks can each be hidden.

## 9. Words dictation should spell your way: Not decided yet

*Dictation*

**Today:** Settings › Dictation has Dictation (shortcut, mode, when I finish, tones, microphone), the languages, and Clean-up (Clean up dictations, Provider, Model, Reasoning effort, Instructions, Try It). There’s no vocabulary: recognized text goes in as tinyasr hears it, and the clean-up prompt (`dictation/cleanup.rs`, built-in or your own instructions) knows none of your words. tinyasr takes no word hints that I found, so a vocabulary can only work after recognition.

## 10. Pause an account: Not decided yet

*Accounts*

**Today:** Settings › Agents › an agent › Account lists its accounts as lines; a line opens its card (avatar, name, plan, limits, When a limit is reached, ⋯). The ⋯ menu has Rename…, Use for New Threads, Color, Refresh Usage, Open Usage Page, Show in Finder, Log Out and Remove Account…. Setting one aside means Log Out (its login is gone) or Remove (everything is gone); otherwise its usage is still read and it’s still offered.

## 11. A branch name that’s taken: Not decided yet

*Worktrees*

**Today:** Making a worktree or pasture checks the branch first and refuses a taken one: “the branch `fix-login` already exists; choose another name” (`workspaces.rs`, lines 85–98). That goes for New Worktree, an agent’s `workspaceStrategy.branch` in agentz_thread_launch and delegate_task, and agentz_workspace_handoff’s `branch`. Without a name the branch is agentz/, which doesn’t collide. An agent that picks a name like fix-login fails and has to try again.

## 12. Faster worktree checkouts: Not decided yet

*Worktrees*

**Today:** A new worktree runs plain `git worktree add ` (`workspaces.rs`), which checks files out with one worker unless your git config sets `checkout.workers`. Pastures copy the folder instead (clonefile on macOS), so they don’t change.

## 13. Going back to an agent after another one compacted: Not decided yet

*Agent switching*

**Today:** Switching agents keeps the old agent’s session (`thread_details.rs` lines 144–152, `other_sessions`, with how many entries it had seen). Switching back resumes that session and hands it what came since. If the other agent compacted meanwhile, Claude still resumes its own session from before, with the whole history the compaction dropped, plus a handoff of everything since.
