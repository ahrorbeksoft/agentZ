# Planned UI: design decisions

Picked on the design board (`design/planned-ui/`, see `design/README.md`). Each section is the spec for that part: build the picked option as described, with the comments applied. Generated from `choices.json`; don't edit by hand.

## 1. Settings over the window: A. Large centered sheet

*Settings*

**Today:** Settings takes the main area in place of the open thread: its sections list replaces the sidebar, and Back or × returns to the thread (`shell/navigation.rs`, `settings_page.rs`). Zed opens Settings in a window of its own; the user wants it on top of the current window, inside the app.

**A. Large centered sheet** (from Zed’s settings window layout, as a sheet (new)): A sheet of about 980 × 620 over the dimmed window, its sections list at its left (226 px, as Zed’s) with the search at its top, the page at its right; × or Esc closes it, and so does a click on the dimmed app.

## 2. Search and Reset to Default: A. Search every setting + B. Reset to Default

*Settings · pick any*

**Today:** Settings has no search, and nothing marks a setting changed from its default or puts one back.

**A. Search every setting** (from Zed’s settings search): A “Search settings…” field at the top of the sections list. Typing matches every setting’s title and description (and its page’s and group’s names) and narrows both the list and the page to what matches; with nothing, the page says “No Results” and “No settings match "proxy"” (Zed’s words).

**B. Reset to Default** (from Zed’s settings (render_settings_item_layout)): A small ↶ after the title of a setting that differs from its default, tooltip “Reset to Default”; a click puts the default back. Nothing shows on settings at their default.

## 3. Running and queued subthreads in Lineage: A. Running, then Queued

*Subthreads*

**Today:** The thread panel’s Lineage (`thread_inspector/lineage.rs`) lists the subthreads still working newest first, with the queued ones mixed in among them (both just “working”), then folds the finished ones under “Previous agents”. Each row is the bot icon with a dot while it runs, the title, and how long ago it started.

**A. Running, then Queued** (from t3code’s start order, with agentZ’s groups (new)): Two groups under Lineage: Running, in the order they started (oldest first, so rows don’t jump), with how long each has run; then Queued, in the order they’ll start, with their place (Next, #2, …). Finished ones stay folded under Previous agents.

## 4. The “Started 8 subthreads” card: A. Start order, rows stay

*Subthreads*

**Today:** Where the parent delegated, the conversation shows one card for the subthreads it started together (`agent_view/subthreads.rs`): “Started 8 subthreads · 4 running”, then a row each with Stop while it runs, Queued, or how long it ran, and Open; six rows, then Show 2 more. Rows are ordered by state: running first, then queued, then the ended ones.

**A. Start order, rows stay** (from t3code’s subagent rows (start order)): Rows in the order the agent started them, for good; each row’s state changes in place: a spinner and Stop while it runs, a clock and Queued, a check and “Done · 4m 20s”, a cross and “Failed · 1m 35s”. The header counts “4 running · 2 queued”.

## 5. Subthreads at once: No limit: A. Step past 16

*Subthreads*

**Today:** Settings › Subthreads › Subthreads at once is a stepper from 1 to 16, 4 by default (`settings_page/general.rs`); more wait their turn.

**A. Step past 16** (from new): The stepper goes 1 … 16, then “No limit”; − from No limit goes back to 16.

## 6. Stop on a thread with subthreads running: A. Ask, with the box ticked

*Subthreads*

**Today:** Stop in the composer ends the parent’s turn only; its subthreads keep running and the queued ones still start, each stopped one by one from its row. The app’s confirm dialog (`confirm_dialog.rs`, here logging out) has an icon, a title, a message, an optional box and two buttons.

**A. Ask, with the box ticked** (from agentZ’s confirm dialog): With subthreads running or queued, Stop asks: “Stop “Speed up the checkout page”?”, “Its turn stops now.”, and a box, ticked, “Also stop its 6 subthreads (4 running, 2 queued)”; Cancel or Stop. Unticked, they go on. Without subthreads, Stop doesn’t ask.

## 7. Where Edit sits: A. Pencil under the message on hover

*Edit an earlier message*

**Today:** A sent message is a bubble at the right; under each finished reply are Copy, Fork from This Response, Reply to This Response, Start a Subchat and Read Aloud, then the time (`agent_view/reply_footer.rs`). A sent message can’t be edited. Sending an edit will replace the conversation from that message on: agentZ opens a new session handed the conversation before it, as Fork from This Response does (ACP can’t cut an agent’s conversation), and can put files back as they were before it (Revert’s checkpoints).

**A. Pencil under the message on hover** (from t3code’s “Edit from here” (TimelineUserMessageRow)): Hovering one of your messages shows a row under the bubble at the right: its time, a pencil (tooltip “Edit from Here”) and Copy. Off while the thread works.

## 8. Editing in the composer: C. Chip, and what goes dimmed

*Edit an earlier message*

**Today:** A sent message is a bubble at the right; under each finished reply are Copy, Fork from This Response, Reply to This Response, Start a Subchat and Read Aloud, then the time (`agent_view/reply_footer.rs`). A sent message can’t be edited. Sending an edit will replace the conversation from that message on: agentZ opens a new session handed the conversation before it, as Fork from This Response does (ACP can’t cut an agent’s conversation), and can put files back as they were before it (Revert’s checkpoints).

**C. Chip, and what goes dimmed** (from Zed’s edit overlay (thread_view), with A’s chip): A’s chip, and everything from the edited message on is dimmed (Zed covers it at 80%), so you see what sending replaces; a click on the dimmed part cancels.

## 9. Putting files back: B. A box in the editing chip

*Edit an earlier message*

**Today:** A sent message is a bubble at the right; under each finished reply are Copy, Fork from This Response, Reply to This Response, Start a Subchat and Read Aloud, then the time (`agent_view/reply_footer.rs`). A sent message can’t be edited. Sending an edit will replace the conversation from that message on: agentZ opens a new session handed the conversation before it, as Fork from This Response does (ACP can’t cut an agent’s conversation), and can put files back as they were before it (Revert’s checkpoints). Revert today puts a thread’s files back to a turn’s checkpoint.

**B. A box in the editing chip** (from new, with agentZ’s Revert checkpoints): Under the editing chip, an unticked box “Put back the 3 files changed since” (a click on the count lists them); sending with it ticked restores the checkpoint before the message, then sends. Absent when nothing changed since.

## 10. What’s shown of the replaced part: B. A folded divider

*Edit an earlier message*

**Today:** A sent message is a bubble at the right; under each finished reply are Copy, Fork from This Response, Reply to This Response, Start a Subchat and Read Aloud, then the time (`agent_view/reply_footer.rs`). A sent message can’t be edited. Sending an edit will replace the conversation from that message on: agentZ opens a new session handed the conversation before it, as Fork from This Response does (ACP can’t cut an agent’s conversation), and can put files back as they were before it (Revert’s checkpoints).

**B. A folded divider** (from agentZ’s handoff dividers (new)): Where the replaced part was, a divider “Edited · 2 messages replaced” with a chevron; opened, they show dimmed and read-only above the edited message.

## 11. A turn refused or cut at the output limit: B. A row where the turn ended

*Thread*

**Today:** A turn that ends because the agent refused (ACP’s stop reason `refusal`) or hit its output-token limit (`max_tokens`) looks like any finished turn: “Worked for 41s”, then whatever came, then the reply’s buttons.

**B. A row where the turn ended** (from t3code’s timeline rows (new)): A line at the end of the turn in the conversation: a red cross and “Claude Agent refused to respond” (Zed’s description on hover), or a warning and “Stopped at the output limit”. It stays with the turn.

## 12. The thread’s agent was updated: D. Restart by itself when idle

*Thread*

**Today:** When an agent is updated (Settings › Agents, or the registry), its open threads keep running the version they started with until their agent stops; nothing says so.

**D. Restart by itself when idle** (from new): No button: once the thread is idle, agentZ restarts its agent on the new version and resumes the session, with a divider in the conversation, “Claude Agent updated to 0.34.0”.

## 13. Remove pastures whose branch was merged: A. One rule for both

*Storage*

**Today:** Settings › Storage › Cleaning up has “Remove merged worktrees” (the branch is in origin’s default branch), for worktrees only; pastures whose branch was merged stay until another rule takes them.

**A. One rule for both** (from agentZ’s merged rule, widened): The rule becomes “Remove merged worktrees and pastures”: “Removes worktrees and pastures whose branch is merged into the project’s default branch.” The same checks keep any with changes or unpushed commits.

## 14. Clean build output: A. Clean every pasture + B. Clean one pasture + C. Clean idle pastures by itself

*Storage · pick any*

**Today:** Settings › Storage lists each worktree and pasture with its size, and its trash removes the whole pasture. Build output (`target`, `.build`, `DerivedData`, `.turbo`) is most of a pasture’s size and can be built again.

**A. Clean every pasture** (from cow clean (clean.rs)): A row in Cleaning up: “Clean build output”, “Deletes target, .build, DerivedData and .turbo in every pasture, keeping the pastures. 6.1 GB now.”, with Clean Now; after, “Freed 6.1 GB.” A pasture whose thread is working is skipped.

**B. Clean one pasture** (from cow clean <pasture>): Hovering a pasture’s row shows a broom beside the trash, “Clean Build Output (2.8 GB)”, which deletes only its build folders.

**C. Clean idle pastures by itself** (from new, beside the cleanup rules): A rule, “Clean build output of idle pastures”, After a day, After a week, After a month or Never, run with the other rules.

## 15. Update Server couldn’t hand over: A. Ask at once

*Server*

**Today:** Settings › Machines’ Update Server hands the terminals and agents to the new server. When that fails today, the app restarts the server anyway and says so in a system alert, “The server restarted to update”. With the server fix in progress, the old server will keep running instead, with everything in it, and the app must say so and offer Restart Server… (herdr asks whether to stop the old server). The image is Settings › Machines with an update waiting (Update Server and Restart Server… at the row’s right); the failure’s alert is a system dialog and isn’t in it.

**A. Ask at once** (from herdr’s “stop the old server now? [y/N]”): The app’s alert: “Couldn’t hand over to the new server”, “The server on This Mac is still v0.4.2, so nothing stopped. Restarting starts v0.4.3 and stops 2 running turns and 5 terminals.” and the error; Restart Server… or Keep Running.
