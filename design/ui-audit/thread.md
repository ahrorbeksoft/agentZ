# UI audit: the thread (December 15, 2026)

Scope, after the user's narrowing: rounds decided on December 8 or later are checked against
their `decisions.md`; older rounds report real bugs only (clipped or overlapping text, broken
behavior, wrong state). No restyling, type-scale or layout changes are proposed.

How it was seen: a dev build of `agentz-cb05ccbc` on the Linux box, under Xvfb at 1440×900,
dark theme (Neutral Dark), against a scratch data directory with the mock agent (no real
agents). Screenshots are in `img/`. Nothing was run on the Mac, so the Mac's native dialogs and
fonts weren't seen. Sizes: S (an hour or less), M (half a day), L (more).

Recent rounds by decision date: thread-timeline, thread-panel, thread-panel-2 (December 8),
thread-panel-3, prompt-suggestions (December 12), thread-callouts (December 14). Every other
round of this audit is from October.

## Recent rounds

### thread-timeline (December 8)

1. **A turn with tool calls and no reply looks empty.** Decided: a finished turn folds its
   work under "Worked for …" above the reply. Now: when the agent ran tools and wrote no
   reply, the whole turn is one "Worked for 0s ›" line, with nothing under it, so it reads
   as if nothing happened (`img/thread-timeline-no-reply-turn.png`,
   `crates/app/src/agent_view/work_groups.rs:209`). Fix: leave a turn's last run open (or show
   its last step) when no reply follows it. **Bug, M.** *Fixed: the turn's last run stays
   under the head, and only the work before it folds.*
2. **Thoughts draw no row by default.** Decided, topic 5 A: "Thinking" shimmers while it
   thinks, then a "Thought" row with up to 4 lines of preview ("Thought (×3)" when merged).
   Now: thoughts draw no row at all unless Settings › Threads › Show thinking is on, which is
   off by default (`crates/app/src/agent_view.rs:712-716`, from commit 8bf32628 on the same
   day). Fix: confirm with the user which one stands; if 5 A, default Show thinking to on.
   **Mismatch, S.**
3. **A subagents turn has no "Worked for" head** while the other turns do
   (`img/thread-subagents-running.png`). Minor; noted only.
4. Topic 3 A (the run's line shows only icon, words and time) matches
   (`img/thread-timeline-finished-turn.png`). Topic 6 (images in the timeline) wasn't seen.

### thread-callouts (December 14)

1. **A failed turn's callout has no Retry.** Decided, topic 2 A: Retry as a Filled button on
   the callout's title line. Now: a network error's callout, joined to the composer's top as
   topic 1 C asked, has no Retry; it's only the small "Not sent · Retry" link under the user's
   bubble (`img/thread-callouts-error-in-composer.png`,
   `crates/app/src/agent_view/notices.rs:165-205`; the Filled Retry exists only for the
   verification error at `notices.rs:644-670`). Fix: give the turn-failed callout the same
   Filled Retry on its title line. **Mismatch, M.** *Fixed.*
2. Topic 1 C (error joined to the composer card) is built and matches.
3. Topic 3 (the MCP sign-in card) wasn't seen: the mock offers no MCP server that needs one.

### thread-panel and thread-panel-2 (December 8)

1. **A new thread's branch has no picker.** Decided, topic 2 A: the branch as "main ⌄",
   which opens the branch picker. Now: "main" has no chevron and a click only shows the
   folder's tooltip; the picker exists only for a planned worktree's "From"
   (`img/thread-panel-new-thread-branch-no-picker.png`,
   `crates/app/src/agent_view/checkout_pickers.rs:29-66`, `render_strip_branch` returns a
   `static_chip` in `ChipStyle::PanelRow`). Fix: use the branch picker for the local checkout
   too. **Mismatch, M.** *Fixed: it's the sent thread's branch row, with its picker.*
2. **"Local" is centred in its row.** The checkout row's label sits midway between its icon
   and chevron, where every other panel row is left-aligned
   (`img/thread-panel-new-thread.png`, `img/thread-panel-new-thread-checkout.png`;
   `checkout_pickers.rs`, the PanelRow chip with `full_width`). Fix: left-align the label, as
   the machine row does. **Bug, S.** *Fixed.*
3. **A chat offers "Reveal" of its folder.** Decided (chats, topic 8 A): a chat's folder is
   never shown. Now: a chat's panel shows the machine row with its folder's Reveal
   (`img/chats-2-chat-thread.png`, `crates/app/src/agent_view/thread_panel.rs:197-212`,
   `render_machine_block`). Fix: drop the Reveal and path for chats, as the branch block
   already does (`thread_panel.rs:234`). **Bug, S.** *Fixed.*
4. Not verified: topic 2's comment asking for t3code's lineage icons. Topic 4's Context bar
   isn't in the panel, but thread-panel-3's block list leaves it out, so it's likely
   superseded.

### thread-panel-3 (December 12)

The arrange menu matches: Top, Fills the rest and Bottom, grips, icons, the eye, Reset, opened
beside the panel's left edge (`img/thread-panel-3-arrange-menu.png`). Nothing to fix.

### prompt-suggestions (December 12)

1. The suggestion in the placeholder with an outlined `⇥ Tab` key matches topic 1 A
   (`img/prompt-suggestions-offer.png`).
2. **The key cap is bright without the pointer.** Decided: it brightens under the pointer.
   Now its text is already at full strength at rest
   (`crates/app/src/agent_view/prompt_suggestion.rs:13`). Fix: muted at rest, bright on hover.
   **Mismatch, S.** *Fixed: the placeholder's color at rest, and it dims again as the pointer
   leaves the composer.*

## Older rounds: bugs only

### thread-terminals

1. **Confirm dialogs on Linux are white and unthemed.** Closing a running terminal tab (and
   deleting a thread, removing an artifact, the thread menu's confirms) uses
   `window.prompt`, and nothing sets a prompt builder, so Linux draws GPUI's white fallback
   dialog over a dark theme (`img/thread-terminals-close-prompt-linux.png`;
   `crates/app/src/terminal_drawer.rs:184`, `agent_view/header.rs:568`,
   `artifacts_list.rs:574`, `sidebar/thread_menu.rs:552,570,611`). Fix: a themed prompt
   through `cx.set_prompt_builder`, as Zed's `ui_prompt` does. The Mac shows native alerts, so
   this is Linux and web only. **Bug, M.**

### session-notices

1. **Notices span the whole thread width.** Session notices and "Conversation not loaded" run
   from 381 to 1233 px while the conversation and composer run from 440 to 1175
   (`img/session-notices-callouts-wide.png`, `img/draft-cards-draft-label.png`). Fix: give
   them the conversation column's max width. **Bug, S.** *Fixed for session notices and
   "Conversation not loaded".*
2. **An opened compaction summary is cut off.** Opening "Context Compacted" puts its summary
   under the notices, clipped, and the "Scroll to end" pill sits over the "Context Compacted"
   label (`img/session-notices-summary-under-notices.png`;
   `crates/app/src/agent_view/conversation.rs:435`). Fix: remeasure the row when it opens and
   scroll it into view. **Bug, M.** *Fixed.*

### thread-search

1. **A match inside a long run stays hidden.** Going to a match inside a work run opens the
   run but doesn't scroll the run's own scroll box (18 rem tall), so the counter says 1/10
   while the match is out of sight (`img/thread-search-match-hidden-in-run.png`;
   `crates/app/src/agent_view/find.rs:372-420`, which scrolls only the list). Fix: also scroll
   the run's box to the matching step. **Bug, M.** *Fixed.*

### chats

1. **Chats say "thread".** With Chats picked: the sidebar's empty state says "No threads yet"
   (`crates/app/src/sidebar/thread_list_rows.rs:611`), the + tooltip says "New Thread", and
   the header reads "Chat / New thread" (`img/chats-new-chat-screen.png`). Fix: say "chat" in
   all three when the view is Chats. **Bug, S.** *Fixed.*

### empty-states and new thread

1. **Stray space before "?".** The new thread screen's headline reads "What should we build
   in  storefront ⌄ ?" with a gap before the question mark (`img/thread-panel-new-thread.png`,
   `crates/app/src/agent_view/new_thread.rs:162`). Fix: no gap between the picker and "?".
   **Bug, S.** *Fixed.*

### draft-cards

1. A draft row with typed text has an empty third line (`img/draft-cards-draft-row.png`).
   **Bug, S.**

### artifacts

1. The publish card in the conversation is 520 px wide and starts about 19 px left of the
   text column (`img/artifacts-card-in-thread.png`; `crates/app/src/tool_calls.rs:159`). Fix:
   align it to the column. **Bug, S.** *Fixed, the earlier versions' line too.*

### thread (messages)

1. The user's bubble turns typed straight quotes into curly ones, so a pasted command or JSON
   no longer reads as typed. **Bug, S.** *Fixed: the user's messages keep typed quotes,
   dashes and dots.*
2. Not confirmed: answering a two-question form seemed to send only the first answer
   (`img/thread-question-card.png`). Worth a test before a fix. *Checked: both answers are
   sent (the mock replied `Answer: accept {"question_0": "Jest", "question_1": ["Discounts",
   "Rounding"]}`), and a test now covers it; nothing to fix.*

### tool-calls, tool-calls-2

Since December 8 (commit 4c8f5efb) agentZ parses no agent's own titles, so MCP tools show raw
names (`mcp__github__create_issue`), a created file shows as "Edited", and fetch and search
output show raw (`img/tool-calls-2-*.png`). That was deliberate, so it isn't listed as a bug.
Permission and plan cards worked (`img/thread-permission-card.png`,
`img/tool-calls-2-plan-card.png`, `img/tool-calls-2-plan-approved.png`).

## Couldn't see

- The macOS look itself: nothing ran on the Mac.
- live-preview, forked-thread, images in tool calls and the timeline, the MCP sign-in card.
- The artifacts page in the browser (headless Chrome didn't render it).
- thread-narrow at desktop sizes: under 480 px the app switches to the phone layout, which
  other audits own.

## Top fixes, ranked

Fixed on December 15, 2026, with before and after screenshots in
`design/ui-polish/thread-bugs/`; 7 was left as it is and 11 is another change's.

1. A turn with tool calls and no reply looks empty (thread-timeline, M). **Fixed.**
2. A failed turn's callout has no Filled Retry (thread-callouts 2 A, M). **Fixed.**
3. A new thread's branch has no "main ⌄" picker (thread-panel 2 A, M). **Fixed.**
4. Notices span the whole thread width, past the conversation column (S). **Fixed.**
5. An opened compaction summary is clipped, and Scroll to end covers its label (M). **Fixed.**
6. Find doesn't scroll a run's own box to the match (M). **Fixed.**
7. Thoughts draw no row by default against topic 5 A; confirm which stands (S).
8. A chat's panel shows its folder with Reveal (S). **Fixed.**
9. "Local" is centred in the checkout row (S). **Fixed.**
10. Chats say "No threads yet", "New Thread" and "New thread" (S). **Fixed.**
11. Linux confirm dialogs are unthemed white (M; not on the Mac).
12. Stray space before "?" on the new thread headline (S). **Fixed.**
13. Prompt suggestion's Tab key cap is bright at rest (S). **Fixed.**
14. The artifact card sits 19 px left of the text column (S). **Fixed.**
15. User bubbles turn straight quotes curly (S). **Fixed.**
