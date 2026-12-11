# Next ideas: design decisions

Picked on the design board (`design/next-ideas/`, see `design/README.md`). Each section is the spec for that part: build the picked option as described, with the comments applied. Generated from `choices.json`; don't edit by hand.

## 1. Searching what threads said: A. Messages in Go To

*Finding and moving*

**Today:** Go To (⌘P, `go_to_picker.rs`) and the sidebar’s search (`sidebar/search.rs`) match thread titles only, so “which thread did we decide X in?” means opening threads one by one. Inside a thread, Find (⌘F) already searches the conversation, with case, word and regex options. Each machine’s server keeps every thread’s transcript (`transcripts/<id>.json`), so a search can run on all machines at once. The image is today’s Go To for “pay button”: two title matches, nothing from inside the threads.

**A. Messages in Go To** (from t3code’s command palette (CommandPaletteThreadItems)): Typing in Go To also searches every thread’s messages, on every machine. Title matches stay first; under them, Messages: each row is the thread’s title with its project · machine at the right, and in place of the second line a snippet that starts “You:” or “Agent:”, the match in bold, and when that message was written. A title match isn’t repeated below. While machines answer, the foot says “Searching messages…”. Choosing a message opens its thread with Find already on the query, scrolled to that message.

## 2. Switching threads from the keyboard: A. Number keys, with hints while ⌘ is held

*Finding and moving*

**Today:** There’s no next or previous thread, and ⌘1–⌘9 go to workspace tabs, in Workspaces only (`spaces_view.rs`, as do ⌘⇧[ and ⌘⇧] for the tabs either side). In Agents the only keyboard way to another thread is Go To and typing its name.

**A. Number keys, with hints while ⌘ is held** (from t3code’s thread.jump and thread.previous/next): In Agents, ⌘1–⌘9 open the first nine cards in sidebar order, and ⌘⇧[ / ⌘⇧] the card above or below (in Workspaces they stay the tabs’). Holding ⌘ for 200 ms shows each card’s key at its bottom right, in place of its pin and terminal icons; a quick shortcut never flashes them, and letting go hides them.

## 3. Going through what waits for you: B. A Waiting list

*Finding and moving*

**Today:** agentZ knows what waits for you: approvals (Pending Approval), questions (Awaiting Input) and finished turns you haven’t seen (`project_store/attention.rs`), and the sidebar shows them on the cards. There’s no key that goes to the next one, and nothing says how long each has waited, though the server has the time each started (`busy_since`). herdr ranks blocked over unseen over working and has a key for the notification’s agent (prefix o); t3code puts the time beside the state (“Waiting 3m”).

**B. A Waiting list** (from herdr’s agent panel sorted by Priority): A Waiting button in the title bar with a count opens a list of everything that waits for you, oldest first: the state and how long, the title, project and machine. ↑↓ and ↵ open one, and the list stays open until you close it, so you go down it.

## 4. Several threads at once, and Mark Unread: A. ⌘-click to select, counts in the menu

*Finding and moving*

**Today:** A card’s menu (right-click) acts on that one thread: Pin, Rename, Archive, Snooze ▸, the checkout’s entries and Delete…. Read state is tracked by itself (`viewed.json`): a finished turn stays unseen until you open the thread, and there’s no way to put one back.

**A. ⌘-click to select, counts in the menu** (from t3code’s sidebar selection): ⌘-click adds or removes a card, ⇧-click selects the cards between. Selected cards are tinted; right-clicking one opens the menu for all of them: Pin (3), Snooze (3) ▸, Archive (3), Mark Unread (2), Delete (3)…. Esc, opening a thread or finishing an action clears the selection. Mark Unread, for a thread whose turn finished, is in the one-thread menu too.

## 5. Taking back a revert: B. Revert at once, then offer Undo

*Reviewing*

**Today:** The diff panel’s Revert (`diff_panel/actions.rs`) asks “Revert the latest turn?” (or “Revert all changes?”) and then puts the files back through the server’s checkpoints (`RestoreCheckpoint`). If it was the wrong turn there’s no way back: the prompt is the only safety net. The sidebar already has t3code’s undo notice (“Archived 2 threads, Undo”, ⌘Z) for archive, snooze and unpin.

**B. Revert at once, then offer Undo** (from Zed’s Reject All, which doesn’t ask): Revert acts at once, without the prompt, and the same toast as A offers Undo (⌘Z) for 10 seconds. Revert All too. The server keeps the pre-revert checkpoint until the thread’s next turn, and until then the panel’s Revert button turns into Undo Revert, so it works after the toast is gone too.

## 6. Reviewing a diff from the keyboard: A. Viewed and next

*Reviewing*

**Today:** The diff panel has a Viewed box on each file and counts them in its header (“0/3 viewed”, `diff_panel/header.rs`), but marking one is a click, nothing collapses a viewed file, and no key moves between files. Zed’s review steps hunk by hunk (Keep ⌘Y, Reject ⌘⌥Z, next and previous hunk); t3code’s diff has no viewed state or file keys.

**A. Viewed and next** (from Zed’s git panel Stage and Next (⌘Y), on agentZ’s Viewed boxes): With the panel focused, ⌥↓ marks the file at the top Viewed, collapses it and brings the next unviewed one to the top; ⌥↑ goes back a file, ⇧⌥↓ moves on without marking. The current file’s header is highlighted, and the header’s count says what’s left with the key beside it.

## 7. While the diff loads: A. File header skeletons

*Reviewing*

**Today:** Before its first load the diff panel says “Loading…” in plain text (`diff_panel.rs`). Loads are short on this Mac, longer on an SSH machine or after a big turn. While an agent starts, agentZ already pulses its “Loading…” label (Zed’s pulsating label). The image is the panel once loaded.

**A. File header skeletons** (from t3code’s DiffFileLoadingBoundary): Up to four placeholder file headers where the files will be: a dot, an icon square, a name bar of varying width and two count pills, each 32 px with a faint rule, pulsing slowly (2.4 s, in steps).

## 8. A thread as Markdown: A. Copy as Markdown, Open as Markdown

*Reviewing*

**Today:** A thread can’t leave agentZ as text: each message and reply has a Copy button, but there’s no copy or export of the whole thread, and the conversation is a virtualized list, so selecting all of it doesn’t work either. The thread’s title menu has Pin, Rename, Archive and Delete…; the server keeps every transcript (`transcripts/<id>.json`).

**A. Copy as Markdown, Open as Markdown** (from Zed’s Open Thread as Markdown): The title menu (and a card’s) gets Copy as Markdown and Open as Markdown. Both write Zed’s format: “## User” and “## Assistant” sections, thinking in <thinking>, each tool call as “**Tool Call: …**” with its status, a command’s output in a code block. Open writes it to a file named after the thread and opens it in your editor (the panel’s Open in Zed choice).

## 9. Cards that move by themselves: A. Cards slide to their new place

*Motion*

**Today:** Cards slide aside while you drag one (`slide_drag.rs`), but when a thread starts working and moves up, a new thread appears, or one is archived, the list redraws in place at once. The image is the sidebar; a still can’t show the jump.

**A. Cards slide to their new place** (from t3code’s sidebar motion (Sidebar.motion.ts)): A card that moves slides from where it was to where it lands; a new card fades in from 40 px above; an archived one fades out where it was, and the cards under it close the gap. All 150 ms, ease-out. Under Reduce Motion nothing moves. The drawing: “Draft the release notes” starts working and slides to the top as the others shift down.

## 10. Opening and closing: A. Height animates, everywhere

*Motion*

**Today:** Work groups (“Worked for 1m 12s”), tool calls’ details, the queue, permission cards and folded messages open and close at once: what’s below jumps by the whole height. GPUI has no layout animation of its own.

**A. Height animates, everywhere** (from t3code’s AnimatedHeight): Everything that opens or closes grows or shrinks to its new height in 200 ms, ease-out, clipped while it moves, so the reply under it slides instead of jumping. Under Reduce Motion it snaps as today.

## 11. Long errors: A. Three lines, then Show full error

*Motion*

**Today:** An error is shown whole in its callout (`agent_view/notices.rs`), in a box that scrolls past about six lines, as Zed’s does. Agents’ errors are often a JSON payload and a stack trace, so the callout pushes the conversation up and the message that matters (“Overloaded”) is in the middle of the JSON. The image is the mock agent’s overloaded error.

**A. Three lines, then Show full error** (from t3code’s error banner (ExpandableText, ThreadErrorBanner)): A JSON error is shown by its message (“Overloaded · 529”). Text longer than three lines, or with line breaks, is cut at three with “Show full error” under it, which opens the rest (“Show less” closes it). Copy still copies all of it.

## 12. Colors in code blocks: A. Colors, as Zed draws code blocks

*Replies*

**Today:** Code in replies is monochrome. The markdown renderer copied from Zed keeps its highlighting paths, but its language registry is a stub (`crates/markdown/src/language.rs`), so nothing colors the code. Zed highlights with tree-sitter and the theme’s syntax colors; t3code with Shiki. The copy button on code blocks is already Zed’s.

**A. Colors, as Zed draws code blocks** (from Zed’s agent panel code blocks): The fence’s language (tsx, rust, sh…) picks a highlighter and the theme’s syntax colors paint it; no header. Copy and Wrap appear at the top right on hover, as now. Unknown or missing languages stay plain.

## 13. The thread panel at large text sizes: C. Grows to 360 px, then shortens

*Thread panel*

**Today:** The thread panel is 280 px at the default text size, and since its foot’s rows are sized in rems it widens with the text so values like “7.53 GB / 8.00 GB” fit: 17.5 rem, 480 px at text size 24 (`thread_inspector.rs`). At 24 it then needs a 1,040 px thread view to sit beside the conversation, or it floats over it. The image is the panel at text size 24, beside the thread with the sidebar hidden; at 14 it’s the 280 px panel of the other topics’ images.

**C. Grows to 360 px, then shortens** (from t3code’s rem-sized panel, capped): It grows with the text up to 360 px (text size 18), and stays there. Past that the values shorten as B’s do and names truncate; up to 18 nothing changes from today.
