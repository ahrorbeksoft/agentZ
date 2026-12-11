# Next ideas: design decisions

Picked on the design board (`design/next-ideas/`, see `design/README.md`). Each section is the spec for that part: build the picked option as described, with the comments applied. Generated from `choices.json`; don't edit by hand.

## 1. Searching what threads said: Not decided yet

*Finding and moving*

**Today:** Go To (⌘P, `go_to_picker.rs`) and the sidebar’s search (`sidebar/search.rs`) match thread titles only, so “which thread did we decide X in?” means opening threads one by one. Inside a thread, Find (⌘F) already searches the conversation, with case, word and regex options. Each machine’s server keeps every thread’s transcript (`transcripts/<id>.json`), so a search can run on all machines at once. The image is today’s Go To for “pay button”: two title matches, nothing from inside the threads.

## 2. Switching threads from the keyboard: Not decided yet

*Finding and moving*

**Today:** There’s no next or previous thread, and ⌘1–⌘9 go to workspace tabs, in Workspaces only (`spaces_view.rs`, as do ⌘⇧[ and ⌘⇧] for the tabs either side). In Agents the only keyboard way to another thread is Go To and typing its name.

## 3. Going through what waits for you: Not decided yet

*Finding and moving*

**Today:** agentZ knows what waits for you: approvals (Pending Approval), questions (Awaiting Input) and finished turns you haven’t seen (`project_store/attention.rs`), and the sidebar shows them on the cards. There’s no key that goes to the next one, and nothing says how long each has waited, though the server has the time each started (`busy_since`). herdr ranks blocked over unseen over working and has a key for the notification’s agent (prefix o); t3code puts the time beside the state (“Waiting 3m”).

## 4. Several threads at once, and Mark Unread: Not decided yet

*Finding and moving*

**Today:** A card’s menu (right-click) acts on that one thread: Pin, Rename, Archive, Snooze ▸, the checkout’s entries and Delete…. Read state is tracked by itself (`viewed.json`): a finished turn stays unseen until you open the thread, and there’s no way to put one back.

## 5. Taking back a revert: Not decided yet

*Reviewing*

**Today:** The diff panel’s Revert (`diff_panel/actions.rs`) asks “Revert the latest turn?” (or “Revert all changes?”) and then puts the files back through the server’s checkpoints (`RestoreCheckpoint`). If it was the wrong turn there’s no way back: the prompt is the only safety net. The sidebar already has t3code’s undo notice (“Archived 2 threads, Undo”, ⌘Z) for archive, snooze and unpin.

## 6. Reviewing a diff from the keyboard: Not decided yet

*Reviewing*

**Today:** The diff panel has a Viewed box on each file and counts them in its header (“0/3 viewed”, `diff_panel/header.rs`), but marking one is a click, nothing collapses a viewed file, and no key moves between files. Zed’s review steps hunk by hunk (Keep ⌘Y, Reject ⌘⌥Z, next and previous hunk); t3code’s diff has no viewed state or file keys.

## 7. While the diff loads: Not decided yet

*Reviewing*

**Today:** Before its first load the diff panel says “Loading…” in plain text (`diff_panel.rs`). Loads are short on this Mac, longer on an SSH machine or after a big turn. While an agent starts, agentZ already pulses its “Loading…” label (Zed’s pulsating label). The image is the panel once loaded.

## 8. A thread as Markdown: Not decided yet

*Reviewing*

**Today:** A thread can’t leave agentZ as text: each message and reply has a Copy button, but there’s no copy or export of the whole thread, and the conversation is a virtualized list, so selecting all of it doesn’t work either. The thread’s title menu has Pin, Rename, Archive and Delete…; the server keeps every transcript (`transcripts/<id>.json`).

## 9. Cards that move by themselves: Not decided yet

*Motion*

**Today:** Cards slide aside while you drag one (`slide_drag.rs`), but when a thread starts working and moves up, a new thread appears, or one is archived, the list redraws in place at once. The image is the sidebar; a still can’t show the jump.

## 10. Opening and closing: Not decided yet

*Motion*

**Today:** Work groups (“Worked for 1m 12s”), tool calls’ details, the queue, permission cards and folded messages open and close at once: what’s below jumps by the whole height. GPUI has no layout animation of its own.

## 11. Long errors: Not decided yet

*Motion*

**Today:** An error is shown whole in its callout (`agent_view/notices.rs`), in a box that scrolls past about six lines, as Zed’s does. Agents’ errors are often a JSON payload and a stack trace, so the callout pushes the conversation up and the message that matters (“Overloaded”) is in the middle of the JSON. The image is the mock agent’s overloaded error.

## 12. Colors in code blocks: Not decided yet

*Replies*

**Today:** Code in replies is monochrome. The markdown renderer copied from Zed keeps its highlighting paths, but its language registry is a stub (`crates/markdown/src/language.rs`), so nothing colors the code. Zed highlights with tree-sitter and the theme’s syntax colors; t3code with Shiki. The copy button on code blocks is already Zed’s.

## 13. The thread panel at large text sizes: Not decided yet

*Thread panel*

**Today:** The thread panel is 280 px at the default text size, and since its foot’s rows are sized in rems it widens with the text so values like “7.53 GB / 8.00 GB” fit: 17.5 rem, 480 px at text size 24 (`thread_inspector.rs`). At 24 it then needs a 1,040 px thread view to sit beside the conversation, or it floats over it. The image is the panel at text size 24, beside the thread with the sidebar hidden; at 14 it’s the 280 px panel of the other topics’ images.
