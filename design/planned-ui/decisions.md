# Planned UI: design decisions

Picked on the design board (`design/planned-ui/`, see `design/README.md`). Each section is the spec for that part: build the picked option as described, with the comments applied. Generated from `choices.json`; don't edit by hand.

## 1. Settings over the window: Not decided yet

*Settings*

**Today:** Settings takes the main area in place of the open thread: its sections list replaces the sidebar, and Back or × returns to the thread (`shell/navigation.rs`, `settings_page.rs`). Zed opens Settings in a window of its own; the user wants it on top of the current window, inside the app.

## 2. Search and Reset to Default: Not decided yet

*Settings · pick any*

**Today:** Settings has no search, and nothing marks a setting changed from its default or puts one back.

## 3. Running and queued subthreads in Lineage: Not decided yet

*Subthreads*

**Today:** The thread panel’s Lineage (`thread_inspector/lineage.rs`) lists the subthreads still working newest first, with the queued ones mixed in among them (both just “working”), then folds the finished ones under “Previous agents”. Each row is the bot icon with a dot while it runs, the title, and how long ago it started.

## 4. The “Started 8 subthreads” card: Not decided yet

*Subthreads*

**Today:** Where the parent delegated, the conversation shows one card for the subthreads it started together (`agent_view/subthreads.rs`): “Started 8 subthreads · 4 running”, then a row each with Stop while it runs, Queued, or how long it ran, and Open; six rows, then Show 2 more. Rows are ordered by state: running first, then queued, then the ended ones.

## 5. Subthreads at once: No limit: Not decided yet

*Subthreads*

**Today:** Settings › Subthreads › Subthreads at once is a stepper from 1 to 16, 4 by default (`settings_page/general.rs`); more wait their turn.

## 6. Stop on a thread with subthreads running: Not decided yet

*Subthreads*

**Today:** Stop in the composer ends the parent’s turn only; its subthreads keep running and the queued ones still start, each stopped one by one from its row. The app’s confirm dialog (`confirm_dialog.rs`, here logging out) has an icon, a title, a message, an optional box and two buttons.

## 7. Where Edit sits: Not decided yet

*Edit an earlier message*

**Today:** A sent message is a bubble at the right; under each finished reply are Copy, Fork from This Response, Reply to This Response, Start a Subchat and Read Aloud, then the time (`agent_view/reply_footer.rs`). A sent message can’t be edited. Sending an edit will replace the conversation from that message on: agentZ opens a new session handed the conversation before it, as Fork from This Response does (ACP can’t cut an agent’s conversation), and can put files back as they were before it (Revert’s checkpoints).

## 8. Editing in the composer: Not decided yet

*Edit an earlier message*

**Today:** A sent message is a bubble at the right; under each finished reply are Copy, Fork from This Response, Reply to This Response, Start a Subchat and Read Aloud, then the time (`agent_view/reply_footer.rs`). A sent message can’t be edited. Sending an edit will replace the conversation from that message on: agentZ opens a new session handed the conversation before it, as Fork from This Response does (ACP can’t cut an agent’s conversation), and can put files back as they were before it (Revert’s checkpoints).

## 9. Putting files back: Not decided yet

*Edit an earlier message*

**Today:** A sent message is a bubble at the right; under each finished reply are Copy, Fork from This Response, Reply to This Response, Start a Subchat and Read Aloud, then the time (`agent_view/reply_footer.rs`). A sent message can’t be edited. Sending an edit will replace the conversation from that message on: agentZ opens a new session handed the conversation before it, as Fork from This Response does (ACP can’t cut an agent’s conversation), and can put files back as they were before it (Revert’s checkpoints). Revert today puts a thread’s files back to a turn’s checkpoint.

## 10. What’s shown of the replaced part: Not decided yet

*Edit an earlier message*

**Today:** A sent message is a bubble at the right; under each finished reply are Copy, Fork from This Response, Reply to This Response, Start a Subchat and Read Aloud, then the time (`agent_view/reply_footer.rs`). A sent message can’t be edited. Sending an edit will replace the conversation from that message on: agentZ opens a new session handed the conversation before it, as Fork from This Response does (ACP can’t cut an agent’s conversation), and can put files back as they were before it (Revert’s checkpoints).

## 11. A turn refused or cut at the output limit: Not decided yet

*Thread*

**Today:** A turn that ends because the agent refused (ACP’s stop reason `refusal`) or hit its output-token limit (`max_tokens`) looks like any finished turn: “Worked for 41s”, then whatever came, then the reply’s buttons.

## 12. The thread’s agent was updated: Not decided yet

*Thread*

**Today:** When an agent is updated (Settings › Agents, or the registry), its open threads keep running the version they started with until their agent stops; nothing says so.

## 13. Remove pastures whose branch was merged: Not decided yet

*Storage*

**Today:** Settings › Storage › Cleaning up has “Remove merged worktrees” (the branch is in origin’s default branch), for worktrees only; pastures whose branch was merged stay until another rule takes them.

## 14. Clean build output: Not decided yet

*Storage · pick any*

**Today:** Settings › Storage lists each worktree and pasture with its size, and its trash removes the whole pasture. Build output (`target`, `.build`, `DerivedData`, `.turbo`) is most of a pasture’s size and can be built again.

## 15. Update Server couldn’t hand over: Not decided yet

*Server*

**Today:** Settings › Machines’ Update Server hands the terminals and agents to the new server. When that fails today, the app restarts the server anyway and says so in a system alert, “The server restarted to update”. With the server fix in progress, the old server will keep running instead, with everything in it, and the app must say so and offer Restart Server… (herdr asks whether to stop the old server). The image is Settings › Machines with an update waiting (Update Server and Restart Server… at the row’s right); the failure’s alert is a system dialog and isn’t in it.
