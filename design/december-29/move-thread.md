# Moving a thread to another machine: the plan

The user picked (December 29, "from t3code"): "Move a thread to another machine: with its conversation, its
branch and its unsaved changes, and go on there." Pictures: `img/14-move-thread.png` and, for a move an agent asks for,
`img/14b-move-asked.png`. The picks are A everywhere: a dialog (14.1), it waits for the user's message once it's there
(14.2), the rest as drawn (14.3), and an agent may ask for it: "Yes, with a card I accept. It never moves by itself:
nothing happens until you accept the card. Built after the rest." (14.4: "When the agent asks" below, step 11). Nothing
was built and no cargo was run. The git parts were tried with git 2.43 on scratch clones (results under "The work"). A
second agent then tried to break the plan; what it found is worked in, and listed at the end. "When the agent asks" came
after that, from reading agentZ's and t3code's code, and was checked the same way (the second list at the end).

## How t3code does it (origin/HEAD aeb0d6df6)

- `apps/server/src/peer/handoff/ThreadHandoff.ts`: the source's server drives, over a link its server has to the
  other one. States on the thread: `pending` (waits for the asking agent's turn), `departing` (takes no turns; with
  `confirmingImport` persisted before the import is sent), `departed` (reads only), `failed`. Retried every 30 s and
  after a restart until the other side says yes or no.
- `HandoffGit.ts`: one git bundle, commits no remote has plus a snapshot commit of the working tree and one of the
  index, 50 MB at most. Applied to a new worktree; undone when a step fails. A branch checked out there: the worktree
  is detached. A branch there with commits the sent one lacks: refused. LFS as pointers, submodules from their remotes.
- `HandoffScratch.ts`: a thread in no project sends its folder as a tar, less ignored files, `node_modules` and `.env*`;
  one whose folder is a git repository goes as a repository; a repository inside the folder is refused.
- `HandoffImport.ts`, `ThreadImportService.ts`: a new thread whose id comes from the source thread and the move, so a
  retry finds the first one. Only user and assistant messages go, 4 MB, then a prompt goes to the agent at once.
- The agent's ask, `t3_thread_handoff` (`mcp/toolkits/orchestrator/{tools,handlers}.ts`, `ThreadHandoff.propose`): it
  answers `proposed` at once ("End your turn: the thread moves if they accept and stays here if they decline. Do not ask
  again.") and puts a card in the turn, on every client (`HandoffRequestCard`): a machine to pick, Move and Not now. A
  newer ask closes the older one. Accepted while the turn runs, the move is `pending` until it ends; a message after the
  yes keeps the thread here, and a subagent still at work fails it. Its `continuationPrompt` starts the first turn there;
  without one the server says "Continue where it left off". The card doesn't show it. Declined, the agent hears nothing; a move
  that failed after the yes wakes it with the reason. An @-mention of a machine
  tells the agent which tool to use (`composerContextReferences.ts`). What its evals taught it: call the tool rather than
  ask in chat, stop at a safe point when the user is leaving, and a task to do there and report on is a delegate, not a
  move (#49066).
- Web client: "Continue on another machine…" in the thread's menu (dimmed while it runs), a dialog with a radio per
  machine and why one can't take it, "Add project and move" when the project isn't there, then a banner over the
  composer; the app opens the thread there. A list shows the old copy only when it can't list the new thread
  (`movedThreadCopyKeys`), and not when that one was archived or deleted.
- Fixes since, each a case to keep: a pinned thread stays pinned (#65119), the unsent message goes along (#59951), a
  lost answer keeps the source shut (#59547), the upload is kept until the import is written (#59535), the matching
  fork is picked (#67322), agents hear that the thread moved (#63021), a taken branch is named (#68276), a moved
  thread is listed once while its old machine is offline (#67617), Resume at reset stops on one that moved (#64892).

## What agentZ does differently, and why

| t3code | agentZ | Why |
|---|---|---|
| Servers linked to each other | The app passes everything between its two connections | The app is connected to every machine already, by any route: SSH, a paired one, Cloud Relay, Windows, a browser. Servers often can't reach each other. `relay_tool_call` and `login_pushes` do this today. |
| The source drives | The app drives; both servers keep enough to finish or undo without it | Follows from the above. |
| Bundle against `origin`; the other side fetches | Bundle against the commits the other side says it has | No network or git login needed there (unless it has none of the recent ones, or the files use submodules or Git LFS). |
| Whole bundle in memory, 50 MB | 64 KiB parts, 500 MB | Frames are 64 MB at most and shared with everything else on screen. |
| Messages only | The whole transcript, attachments, artifacts, per-turn checkpoints | They are what agentZ shows and reverts by; copying them is cheap. |
| Taken branch: detached; diverged: refused | A branch named after the thread | A worktree in agentZ always has a branch. Fewer refusals, nothing lost. |
| Sends "Continue…" at once | Waits for the user's message (14.2 A). A move the agent asked for goes on with what its card said, and only then | As switching agents does. And a yes covers what the card showed, nothing more. |
| A message after the yes keeps the thread here | It goes along | The queue moves with the thread here, and Cancel stands over the composer. |
| Moving back makes one more thread | The thread left there is taken up again | Its subthreads, subchats and forks name it by its id. And one copy a machine, so none to tell apart. |

Left out of t3code's: limited links and adopting, subagents' own branches, @-mentions of a machine. See "Not built".

## Behavior

**What can move.** A project's thread and a chat. Not offered: subthreads, subchats, drafts, terminal threads,
threads in no project, archived ones, one already moving. The menu item is dimmed while the thread or one of its subthreads works,
as t3code's; a card that only waits for the user doesn't dim it. With no other machine in the app the item isn't there (a second entry for the same `machine_id` isn't another).

**What goes along**

| | |
|---|---|
| Conversation | The whole transcript: entries, plans, turns, times, edits, compactions. What it names of the old machine is changed as "Names in the transcript" below says. |
| Images and files in messages | `attachments/<thread>/`, thumbnails left out. |
| Artifacts | Every one the thread published, all versions, files and picks, with the same id, so mentions and the agent's `artifactId` keep working (`thread_id` and `project_id` become the new ones). |
| Queued messages | In order, each with the id its client gave it (`message_id`), so one sent again still goes once. Their queue ids are new: those count per machine. They go to the agent there as they would have here, as soon as it's ready. |
| Message not sent yet | `unsent_text` and its mentions; the app saves the composer first (`save_unsent_text_now`). |
| Title, automatic title, pin and place, created and last active | As they are. It arrives read and not snoozed, with `woke_at` = now: Auto-archive there would otherwise put away a thread last active days ago as it arrives. |
| Continue at reset | Only when it goes on on the same login there (the synced copy, or the same email). Else the dialog says so under "Stops here". |
| Model, effort, mode | `Transcript::choices`, when the agent is the same there. The mode stays: both machines are the user's. |
| Branch, commits, staged and unstaged changes, new and deleted files | `git status` there reads as it did here, less the few files under "What doesn't". |
| Each turn's changes, Revert, Undo Revert, "Put back the files" | The `checkpoints`, `messages` and `revert-undo` refs go in the same bundle under the new thread's id. If they alone push it over the limit they're left, and a note says so. |

**What doesn't**
- The agent's own session: it belongs to an account's home and a folder, in the vendor's format. The next message
  brings the conversation as text (`HandoffSource::Moved`, below), as Resend with Context does: 64,000 bytes of it at
  most, and the agent reads the rest with `agentz_thread_read`.
- Secrets, MCP sign-ins, logins, environment settings, always-allowed tools. The thread gets the other machine's.
  `secret_requests` and `mcp_sign_in_cards` go empty, and the handoff says to ask again with `request_secret` when
  there were any. A secret in a queued message (`PromptPart::Secret`: a name and a path on the old machine) becomes
  the words "NAME (a secret that stayed on <old machine>; ask for it again)". agentZ's own cards (`setup_cards`) stay: they're in the running thread's
  state, not in the transcript, and what an open one would do is on this machine, so it's closed here ("Not answered").
- Files git ignores (`node_modules`, `.env`), and an `.env` or `.env.*` that is new and *not* ignored
  (`.env.example`, `.sample` and `.template` go). The dialog says ".env stays", so it must be true. So a checkpoint that
  holds such a file, from before it was ignored, stays too, and that turn shows no changes there. (Tried: it
  went along in the first plan, secret and all.)
- A git repository inside the folder that isn't a submodule, stashes, and edits git was told to overlook
  (`assume-unchanged`, `skip-worktree`). Named in the dialog when there are any.
- Subthreads and subchats stay on the old machine; their results are in the conversation. The handoff lists each
  subthread with its state, branch and that it stayed. They're under the old copy, which "Moved" in the conversation
  opens. Links to them before the move's line do nothing in the new one.
- What runs: the thread's agent, what it left running and the thread's terminals end once the thread is there, and
  not before: ending the agent ends what it left (`left_running.rs`), so a move that fails must not have ended it. The
  dialog names what still runs ("Stops here: pnpm dev").
- Forks and merges: `forked_from` goes, so Merge Back does too; a merge still waiting goes along as text. A fork of it
  that stayed can't be merged back while it's away: "That thread goes on on devbox1."

**The project there.** The same repository by `RepositoryIdentity::canonical_key` (primary remote) and the same path
in it, from the sessions the app holds already, so no request. Several: the one whose `origin` is the same, then the
newest; the row shows its folder, and a click on the folder lists the others. The repository but not that subfolder as
a project: it's added (`AddProject`) from that checkout. None: "Not there yet", with a field for the
folder (beside that machine's other projects, else `~/projects/<name>`), and Clone and Move. No remote at all: "This
project has no remote, so other machines can't tell their copy of it." Chats need no project.

**The folder there.** Always one of its own, as t3code: a pasture for a thread that worked in one, else a worktree. A
worktree also where that machine makes no pastures (`PastureSupport::Unsupported`), or only full copies of the whole
project, or the project there is itself a worktree (`copy_project` refuses it).
Never the project's own checkout, there or on the way back. It isn't touched.

**The branch there** (a worktree's; a pasture is its own repository, so its branch always keeps its name). It keeps
its name when it isn't the repository's default branch (`origin_default`), nobody has it checked out there and it has no
commits the sent one lacks (then it only moves forward). Otherwise `branch_for_title` through `free_branch`, and a note
over the composer: "It has a branch of its own here: agentz/rename-cart-lines" / "main is checked out in
~/projects/storefront on devbox1." The default branch counts as taken even when nobody has it checked out: a worktree
on `main` would keep the user from checking it out in the project. The upstream is set when that remote branch exists there.

**Agent and account there.** The same agent; its account is the synced copy of this one (`synced_from`, either way),
else the one with the same email, else that agent's account for new threads. Agent not installed there:
`agent_on_machine`'s, and the row says "Uses Codex", as New Thread's machine picker does. None installed: the row can't
be picked. Not logged in: it moves, and the login notice shows there as in any thread.

**Refused, with the reason in the dialog** (`Check`, run as it opens, and again by `Pack`)
- "The agent is working. Stop it or wait, then move it." The same for a question or permission that waits, a
  workspace being made or changed (`workspace_setups`, `moving_threads`), subthreads at work, a login that's open (`needs_agent`). `Check` says this apart from the rest (`working`), since an accepted move waits for it. A command left in the background doesn't count, it's in "Stops here"; a background subagent does.
  Nor does the thread's own queue, which goes along, or one of agentZ's cards: `has_work` leaves out the cards, but a thread with only held messages is "queued" to `thread_status`, so with that
  an accepted move with a message waiting would wait for itself for good.
- The folder isn't in a git repository with a commit. / It was cleaned up ("Send a message to make it again").
- A paused rebase, merge, cherry-pick or bisect, or conflicts (`Loss::Paused`'s words + ", so finish or stop it first").
- A submodule with changes or unpushed commits (`losses`' look at submodules). / A sparse checkout.
- Unpushed commits or changes that touch Git LFS files: "Push them first" (their contents aren't in git).
- Over 500 MB: names the size and the three largest files. / A shallow clone that shares no commit with the other
  machine: "Only part of the history is here. Run git fetch --unshallow first." (`Pack`, once it knows `have`.)

**After.** The app opens the thread there if the old one is still on screen, else only the list changes. A line in the
conversation: "Moved [laptop] This Mac → [server] devbox1". Machines are kept by `machine_id`: each app shows its own
name for that id, else the host name, since "This Mac" is another machine in another app.

**The old copy.** Nothing is deleted on the old machine. The thread there is shut (`Thread::has_moved`): it reads,
takes no messages, starts no agent, and its artifacts are left out of every list and can't be published to; `/a/<id>`
goes to `/m/<machine>/a/<id>`. So if the other machine is lost for good, everything up to the move is still here.
- **Listed once.** One function, `Machines::moved_copies`, used by `threads_where`, so every list, search and count
  agrees. The old copy is out while the app lists a thread that carries its move (`Thread::moves` names the id, so a
  thread that went on to a third machine counts), archived ones and an offline machine's from its kept copy too: the app
  shows those dimmed, and swapping cards as a connection drops would be worse. If that machine is connected and the
  thread is gone there (deleted), the old copy is in the Archived shelf, to read or delete. If this app doesn't know the
  new thread at all (a phone paired with one machine, a machine taken out), the old copy is listed as itself; not while the app still connects to that machine for the first time, or it would flash by at each start.
- **Getting to it.** A click on the old machine's name in the "Moved" line opens it, and so does Open on This Mac on the
  offline bar of a thread that moved from a connected machine.
- **Go On Here** makes it an ordinary thread again, on the folder as it was left. It's offered only where the new one
  can't be reached, and asks first: "It may also go on on devbox1. The two won't know of each other." Its queued messages come back into the composer, unsent, since the agent there may have had them.

**Moving back.** The same action. The old copy on that machine is taken up again: the same thread id, with the
conversation as it is now, so its subthreads, subchats, forks and links work again (subthread links by tool call id,
from the transcript kept there). If it left a worktree or pasture of its own, and that is exactly as it left it (same branch,
commit, index and files, nobody working there), it goes back into it, on its own branch, with its `.env`, and the
agent it had there goes on in its own session, told what happened since (all of it, when an earlier message was
edited meanwhile). Otherwise, and always when it left from the project's own checkout: a new worktree, as any move.
If the old copy was deleted or made live with Go On Here, it comes as a new thread.

### When the agent asks

"Move this to my server and run the tests there." The agent calls `agentz_thread_move`, a card shows in the thread, and
the user's yes moves it as the dialog's button does. It's one of agentZ's own cards (`SetupCard`, `tools/setup.rs`), as a login's
and a pairing's are, so its frame, "You asked: …", the line it leaves, the refusal after a no, Pending Approval, the
notification and the sound are there already.

**The tool.** `agentz_thread_move`, in the setup catalog as `Tier::Card`: declared to Claude, reached by the others with
`agentz_tool_search` and `agentz_tool_call`. Two arguments, both optional:
- `machine`: "By its name in orchestrator_capabilities' otherMachines. Leave it out when you can't tell which they mean: they
  pick in the card."
- `prompt`, 500 characters at most: "What you go on with there, in a few sentences, only if they want more done. The card
  shows it and the user accepts it too; the conversation goes along. Left out, the thread waits there for their message."

The description: "Ask the user, in a card, to move this thread to another of their machines, with its conversation, branch and
unsaved changes. For "move this to my server" or "go on there"; to have work done there and hear of it here, use delegate_task
with machine. Call it rather than asking in chat: at a safe point, without finishing first, if they're leaving; after the work
they want done here, if they said so. Then end your turn: it moves once they accept and the turn is over.", and the catalog's
"Only when the user asks; never because …" (`RULE`).

**It answers at once.** The other cards' tools wait up to 50 s; here the thread can only move once the turn is over, so waiting
would put it off. `{"status": "waiting_for_user", "threadId", "cardId", "tool", "note"}`, the note: "The user has a card to
accept. End your turn now: this thread moves to devbox1 once they accept and the turn is over, and stays here if they don't.
You won't hear which. Don't ask again." `Check` runs first, off the server's task, so the agent hears now what it can put right, and no
card shows that nobody could accept. One that isn't done in 30 s doesn't hold the call: the card shows, and runs its own.

| | The tool says, with no card |
|---|---|
| No app is open, a name nobody knows, a machine that's offline or needs an update (`PeerMachine::online` is false for both) | `remote_target`'s words: "Other machines are reached through the agentZ app, which isn't connected.", "There's no machine named vps. Machines: …", "devbox1 isn't connected." |
| No name, and no other machine is connected | "No other machine is connected." |
| This machine | "This thread is on devbox1 already." (There, the agent reads the ask in its conversation and could ask again.) |
| `Check` refuses: a paused rebase, a sparse checkout, … | `operation_failed` with its words. `working` doesn't count: the turn that asks runs. |
| The user said no, or cancelled the move, and hasn't written since | `user_declined`. One target for every machine, or it could ask for the next one. |
| The user said yes already | "This thread moves to devbox1 already." |
| No turn runs | "Only a running turn asks." Looked at again once `Check` is back, with the two rows above: the user may have pressed Stop, answered or moved it meanwhile, and a script the agent left behind has its credential for hours. |

When the project isn't there, or the machine has no agent, the card shows: the user settles that in it, as in the dialog (Clone
and Move, another machine).

**Who may ask.** A thread's own agent, for its own thread: there is no `threadId`. `catalog_caller` lets in the session's credential on
a top-level thread, a chat's too. What the agent runs in its turn has that credential as well (its own subagents, a script through
`AGENTZ_TOOL_TOKEN`), and gets the same card. A subthread and a subchat hear "Only top-level threads change agentZ; tell your
parent thread what's needed."; another machine's agent, a script outside a thread and an app outside agentZ have no credential.
`RunApprovedTool` takes no card's tool. Always Allow isn't offered: that's `Tier::Asks` only. "Approve everything in Bypass permissions" answers agents' own requests, never a card.

**The card** has the dialog's form in it (`MoveThreadForm`): the machines, what stays and stops, the folder to clone into, why it can't. So
the two never differ, and `Check` runs again while the card is open. The machine the agent named is picked, found by its `machine_id`; none named, the
first that has the project, as in the dialog. When the named one goes offline meanwhile, or this app doesn't have it, the button is gray and the reason is there:
"devbox1 is offline. Wait for it, or pick another." / "devbox1 isn't in this app. Pick another, or answer in one that has it." An app with no other machine says
"This app isn't connected to your other machines. Answer it in one that is.", with Not Now only. Nothing is picked in place of the named one.
New is one line, the first: "Goes on there: “<prompt>”". The card never takes the focus: Enter in the composer sends a message and nothing else, and no key answers it
(`takes_keys` stays the Confirm cards').

**What the user judges by.** A page or a file can talk the agent into asking, and `prompt` is then the attacker's text. So the card's own words are agentZ's, all but that one, which is
in quotes, whole and plain (no Markdown, no links). The server makes it one paragraph before it keeps it (line breaks and runs of spaces become a space) and takes out what doesn't show (control characters,
U+200B, U+202A to U+202E, U+2060 to U+2069, U+FEFF, U+E0000 to U+E007F), so it can't draw lines of its own under "Goes on there", or carry words the user didn't see. What the card shows is what is sent. "You asked: …" is the user's own last message,
so an ask they never made stands out, and the clone field names the repository, whose remote an agent could have changed.
"You asked" must hold the user's own words, on every card. So what `agentz_thread_edit` writes is marked as the
calling thread's (`prompts_from_agents`), as `agentz_thread_send`'s is, and `latest_user_message` passes it over.

**It goes on there only with what the card said.** With a `prompt`, that is the first message there, marked as the agent's own ("Agent" on its
bubble, where another thread's agent has that thread's name). Without one it waits, as 14.2 A. t3code always goes on, and its card doesn't show with what. Here "move this to
my server" spends nothing, and "move it and run the tests there" does what the user asked in one breath: they read those words and said yes to them.
The agent writes them because what's left at that moment stands in no message of the user's.

**After the yes** the card folds to "You accepted the move" and the thread is `Accepted`: an ordinary thread, still at work, with a
notice over the composer and Cancel. The app that sent the yes drives, as for a move from the dialog: once the thread is idle it asks `Check`, and when that no longer says `working`
(the turn, its subthreads and their results, a question), it goes on with Pack; one that finds it at work again sends the app back to waiting. A thread that's done moves at once.
- Messages into the running turn go as always. Queued ones wait and go along, after `prompt`: the order they'd have had here, the user's word last. One sent in the
  moment between the turn's end and Pack is queued too, or it would start a turn.
- A message from another thread's agent goes to the agent here, and the move waits for that turn.
- The turn is stopped, or ends at a usage limit: it's over, so the thread moves. That may be why it was asked.
- Cancel, in any app: it stays, and the line becomes "You cancelled it". What's queued goes to the agent here.
- It's archived or deleted, or a message before the ask is edited: the move is off, as the ask is.
- The app that said yes goes away, or the server restarts: `Failed`, as for a move that's sending. No other app takes it over: a thread must not leave hours after the yes.
- `Check` refuses by then, or the machine is gone: `Failed` with the reason. Try Again opens the dialog, with the "Goes on there" line.

**When it failed** nobody may be looking, so the thread says so in the list ("Couldn't move", `TurnFailure::CouldNotMove`, with a failed turn's sound and notification), from the dialog too. The agent
isn't told (t3code wakes it): the user has Try Again. What was queued was written for the other machine, so it stays queued while the error is up: Try Again takes it along; ×,
a new message or Send Now clears the error, `prompt` with it, and the queue goes to the agent here. So old words never go along with a later move from the menu.

**The card's other ends**

| | |
|---|---|
| Not Now | "You chose Not Now". The agent isn't told, as in t3code (after our other cards it is, which starts a turn): there's nothing left for it to do. |
| Nobody answers for a day | "Not answered", and no turn either. |
| It asks again, with another machine or other words | The old card folds ("Not answered") and a new one shows, as in t3code. Never changed in place: the yes names a card by its id, so it can't land on words that changed under the finger. |
| The user writes instead | The card stays, as the other cards do, and the agent does what they wrote. "No, to studio" makes it ask again. |
| The user moves it from the menu | The card folds to "You moved it". `prompt` isn't sent: the dialog didn't show it. |
| Another app answers first | It folds everywhere. A late yes hears "there's no open card" (`answer_setup_card`'s words). |
| A message before it is edited, the agent is switched, the thread is archived or deleted | It goes, as every setup card does then (as setup cards will from this release on). |
| The server restarts or is updated | "Not answered", as every setup card then, with no turn for this one. The user asks again, or uses the menu. |
| Nobody watches the thread | It waits: Pending Approval in the list, with the notification and sound of any approval. The turn's end a moment later isn't also told as "Completed" while a card waits, nor while an accepted move is ahead (`notice_attention`). |

**How agents know.** One sentence where they read of other machines, after "thread ids are per machine." in `prompt_instructions`: "Continuing
this thread there: `agentz_thread_move` (through `agentz_tool_call`), not a delegate."; in `mcp_instructions`: "agentz_thread_move, through
agentz_tool_call, moves this thread there." The rest is in the tool's description, which an agent reads when it needs it.

## The protocol

`crates/agentz_protocol/src/thread_move.rs`, `Request::MoveThread(MoveRequest)` and `Response::MoveThread(..)`, a
nested enum as `AccountSync`; taken only from `ClientKind::App` (`client_is_app`), so no agent's tool starts one. The next `PROTOCOL_VERSION` (8).

```rust
pub struct MoveId(String);                       // 32 hex, made by the app: every step is repeatable by it
pub struct MovedMachine { id: String, label: String, host: String }   // machine_id; the name tools' `machine` takes; the host name
pub enum MoveRequest {
    // On the machine the thread is on
    Check { thread_id },                         // -> Check { working, refusal, commits (up to 256), stays, stops }
    Accept { id, thread_id, card: u64, to: MovedMachine },   // the yes to that very card; refused once it's folded, or for this machine
                                                 // then Pack once `working` is over
    Pack { id, thread_id, to: MovedMachine, have: Vec<String> },   // -> Packed { files: Vec<PackedFile> }
    ReadPart { id, file: u32, offset: u64, length: u32 },   // -> Part { data } (base64)
    Confirm { id },                              // -> Confirmed { changed }; from here only the other machine's answer ends it
    Finish { id, thread_id /* there */ },
    Release { id, why: Release },                // Cancelled | Refused(String) | KeptHere | GoesOnHere | Dismissed
    // On the machine it goes to
    Prepare { id, project_id: Option<ProjectId>, commits: Vec<String> },   // -> Prepared { have }
    Receive { id, project_id, agent_id, account, files: Vec<PackedFile> },
    WritePart { id, file, offset, data },        // -> Written { received }
    Import { id, changed: Vec<String> },         // -> Imported { thread_id } | Refused(String); the same answer every time
    Drop { id },                                 // forgets it: a later Import is refused
}
pub struct PackedFile { path: String, size: u64, sha256: String }
```

`Release` is refused where it would be wrong: `Cancelled` once Confirming (it crossed with Confirm), `KeptHere` while the
app that sent Confirm is still connected, unless it's that app. `Confirm`, `Finish` and `ReadPart` for an id the thread
doesn't have now are refused too, so nothing late from an app that lost its connection does anything. An `Accepted` thread
takes `Pack` with that id and that machine only, and the app looks the machine up by `to.id` again when it goes on, never by its name or its place in the list.

`Request::CloneProject { url, path } -> Response::ProjectAdded` for Clone and Move. A login in the URL
(`https://token@…`) is taken out before it's sent.

On `projects::Thread` (both `#[serde(default)]`):

```rust
/// Set while the thread moves to another machine, and once it has.
pub moving_to: Option<ThreadMove>,   // id, machine: MovedMachine, state, left: Option<LeftFolder> (from Pack on), asked: Option<AskedMove>
pub enum MoveState { Accepted, Sending, Confirming { changed: Vec<String> }, Moved { thread_id }, Failed { reason } }
pub struct AskedMove { card: u64, prompt: Option<String> }   // an agent's card; Try Again's Pack keeps it
/// The moves that brought it here, oldest first: for the lines in the conversation, the lists and coming back.
pub moves: Vec<MovedFrom>,           // move id, from: MovedMachine, thread there, folder there, entries then, when, notes (kinds; the app words them)
```
`LeftFolder { path, branch, head, index_tree, tree }` is what was sent of the folder, for coming back. `Accepted` shuts nothing, so
what refuses a thread that moves asks `Thread::is_moving` (Sending, Confirming), never whether `moving_to` is set.

(`MoveId` and `MovedMachine` live in `projects`, which the protocol builds on.)

For the ask: `SetupKind::Move { machine: Option<MovedMachine>, prompt: Option<String> }`, which `asks_approval` and is
answered by `Accept` or `SetupAnswer::NotNow` and nothing else (`fits`); `PeerMachine::{id, host}`, so each app finds the machine under its own
name for it, and one that hasn't got it says its host name ("This Mac" is another machine there); `TurnFailure::CouldNotMove`.

**The order**, in one function both the app and the tests run: `agentz_client::thread_move::drive(source, target, plan, on_step)`,
generic over "send this request" so it has no GPUI or tokio in it (the web app runs it too; the clock is `web-time`, which that crate has).

```
app        source                                target
0  Accept  only when an agent asked: Accepted, then Check until it isn't `working`
1  Check   why not, what stays and stops, its commits
2  (CloneProject)                                clones, adds the project
3  Prepare                                       which of those commits a ref there reaches (fetches first, 30 s at
                                                 most, when it has none of the newest 20)
4  Pack    Sending: no messages, agent paused,
           snapshot, bundle, transcript -> moves/<id>/
5  Receive                                       moves/<id>/ made, sizes and paths checked
6  ReadPart -> WritePart, some on the way        each file's SHA-256 checked as it ends
7  Confirm looks at the folder again,
           Confirming, on disk before it answers
8  Import                                        workspace, checks, files, then the thread, on disk, then answers
9  Finish  Moved: ends what ran
```

**The agent is paused, not stopped,** from Pack on, with what a server update uses (`AgentThread::pause`, `resume`): what it
sent before is in the transcript, and nothing comes after. Its dev server goes on. Release resumes it, Finish ends it. One that doesn't pause in 5 s: "The agent is busy." With no agent running, one opened meanwhile only reads,
and that stand-in is dropped at Release so the next look starts the agent.

**The folder may change while it's sent** (an editor, a dev server). Confirm takes the tree again; what differs from what was packed is `changed`, and the
thread arrives with a note: "2 files changed on This Mac while it moved, and those changes stayed there: src/cart.ts, …". Not a refusal, or a build that writes would never let it go.

**Limits.** Parts of 64 KiB, base64. One on the way at first, one more each time a part comes back within a second,
half as many when it doesn't, 16 at most. So on 2 Mbit/s other messages wait about a second at worst, on a slower link
one part, and at 300 ms a round trip it reaches about 3 MB/s. (Four of 128 KiB, as first planned, held the line for 2 s at 2 Mbit/s and,
at 0.4 Mbit/s, past the 10 s after which the app gives a connection up, `PING_TIMEOUT`.) The parts are compressed as any frame, so base64 costs little. 500 MB a move
(`MAX_MOVE_BYTES`), 20,000 files. Parts are written off the server's task, one writer a move.

**Who may end it.** The source lets go only in two ways: before Confirm (nothing was asked of the other side), or
after an answer from the target. The target decides once and for good by `id`, and keeps each answer in
`moves/answers.json`: imported as thread 7 (also once that thread is deleted, or the old one would come back to life), or
refused and why. An id it doesn't know is refused, and noted. The file is never pruned (a line a move): an import it forgot
would be refused later, and make two live threads.

| What fails | Then |
|---|---|
| The app that said yes goes while the agent still works | Failed "The connection was lost", and the turn goes on. Try Again keeps what it goes on with, and what's queued waits ("When it failed" above). |
| The app quits or loses either machine before Confirm | The source sees its client go and releases: Failed "The connection was lost", composer back. The target drops an incomplete `moves/<id>/` when its client goes, and at its start; a complete one it keeps for a day. |
| Cancel (until Confirm) | `Drop` there, `Release` here. |
| The target can't: disk full, a git error, files that come out different, no agent | It undoes everything, keeps the refusal, answers why. `Release` with it. |
| No answer to Import, or the app quits after Confirm | The source stays shut. Any app connected to both sends `Import` again as it sees a Confirming thread (`Machines::settle_moves`): it joins an import that's running, or gets the answer kept. Then Finish or Release. Two apps at once do no harm. An import goes on without its client. |
| The source is gone before Finish | The thread is live there. The old one is still shut, so there's one. Settled when it's back. |
| The target never comes back | "Waiting to hear from devbox1." with Keep It Here, which asks first: "It may also go on on devbox1." |
| The source's server restarts | Accepted, Sending → Failed "The server restarted". Confirming waits as above. `plan_continuations` leaves Sending and Confirming alone; a turn that was cut under Accepted goes on as any does. |
| Either server is updated (`hand_off`) | `turns_blocking_hand_off` names a thread that moves or arrives, so Update asks as for a turn. Stopping gives a Sending one back; an Import or a Confirming one is waited for. Else the new server would undo an import the old one still runs. |
| The target's server dies in Import | The thread in `state.json` is the last thing written. At start, a `moves/<id>/` no thread names is undone by its `undo.json`, written before the first change: folder, branch and where it was, refs, and the files kept under the new thread's id (`transcripts/7.json`, attachments, handoff, queue, artifacts). Else the next new thread would get id 7 and open with this conversation. |
| The project or its worktree is removed meanwhile | `RemoveProject`, `RemoveWorkspace`, `SwitchBranch`, the cleanup and Auto-archive treat a moving thread as a working one; on the target the import checks the project again before it writes the thread. |

So the work is always whole in one place: the source changes nothing in its folder, ever, and its thread is only shut, not emptied.

**Words typed elsewhere.** Another app may have words in that thread's composer, or a message that comes back refused because it was sent as
the thread went. The bar in the composer's place must not hide them for good: an app that sees the thread Moved adds
them to the unsent text of the new one, after what's there.

## The work (git)

`agentz_server/src/moves/work.rs`, all with `NO_HOOKS`, private indexes and `child_process`.

*Pack*, in the repository's top folder (a pasture's is its own): tip = `HEAD`; index tree = `write-tree` of the user's index; tree = a copy of
that index, `add -A` of the top folder less what stays (new `.env`s, inner repositories), `write-tree` (from the index, not `HEAD`, so files added by force and exec bits are kept;
`checkpoints::snapshot_tree` starts from `HEAD` and from the project's subfolder, so this is its own function beside
it). Both trees become commits on the tip under `refs/agentz/moves/<id>/`, and `git bundle create --stdin` takes those,
the thread's `refs/agentz/checkpoints/<machine>/<thread>/*`, `refs/agentz/messages/…` and `refs/agentz/revert-undo/…`, less the commits the target
has. The refs go after. The commits offered in `Check` are the newest 64 ancestors, then every second, fourth, …, and
the remote-tracking tips.

*Which checkpoints stay*: the files each has that `HEAD` hasn't (`git diff --name-only --diff-filter=A`), through one `git check-ignore --no-index --stdin`.

*Apply, a worktree*: `bundle verify`, fetch into the target thread's names, pick the branch, `workspaces::create` (its new `at`
takes a commit and an existing branch, which it refuses today), `git read-tree --reset -u <snapshot>`, `git read-tree --reset <index>`, submodules as for any new
worktree. Then take the tree again and compare it with the sent one: different (names that differ only by case, a name
Windows can't have) → undone, "3 files can't be kept on win: a:b.txt, …". Line endings alone don't count.

*Apply, a pasture*: the copy first (`copy_project`), then the bundle into the copy's own repository, `switch_copy` with
`reset`, the two `read-tree`s, and `git clean -fd` (without `-x`: ignored files stay), since the copy brings the
changes and new files somebody has in that machine's checkout, which are not this thread's. The trees are compared, then `finish_pasture`.

*Coming back into the folder it left*: only a worktree or pasture of its own, when branch, head, index and tree equal `LeftFolder`,
`refuse_switch_while_working` passes, and no file the incoming tree adds lies there as an ignored one. The state before is kept under
`refs/agentz/moves/<id>/before` until the import is on disk, and put back if it fails.

Tried: 2 unpushed commits, 4 checkpoints and staged, unstaged, new, renamed, deleted, forced, symlinked, exec-bit and
CRLF files over a 1.7 MB repository made a 3 KB bundle; the clone there had no reachable remote; `git status` and the tree
were identical after; the return trip into the old folder too, `.env` kept. And:
- `read-tree -u`, with `-m` as well, silently overwrote an ignored `.env` that the incoming tree tracked, hence the check above.
- In a pasture's place, another's untracked file made the trees differ, so every such move would have been undone; the same after `clean -fd`.
- `add -A` over an inner repository records only a link to it (its files would be lost without a word), and with one that has no commit it fails altogether.
- A bundle from a shallow clone passes `bundle verify` and then fails to fetch where nothing is shared.

*Chats*: the folder's files as they are, less what a `.gitignore` in it names, `node_modules` and `.env*`; links and
special files refused, 500 MB with the rest. As in t3code, a folder that is a git repository goes as one, above, into a
new repository with no remote; a repository inside the folder stays, named in the dialog and the handoff, so the agent can clone it again.

## Names in the transcript

`moves/names.rs`, one pass, tested by itself, since each of these would otherwise point at something else there:
- **Paths** under the old folder and under the old `attachments/<thread>/` become the new ones, in locations, tool input
  and titles, links (`file://`, percent-encoded) and messages, so file links and tool rows work. Whole path parts only
  (`/p/shop` isn't in `/p/shop-old`), separators converted for Windows. Not in diffs' and outputs' own text: that is what was there.
- **Threads**: ids count per machine. `ThreadCreator::Thread(5)` in `prompts_from_agents` and `created_by` becomes the CLI's
  (it would name a stranger's thread as the sender), but the thread's own id becomes its new one: what it told itself stays "Agent" on the next move; announced tasks, `ToolCall::subthread` and marks of forks and merges go;
  `[@Title](agentz://thread/5)`, `PromptPart::Thread` and `Mentioned::Thread` become the plain "@Title".
  (Not `agentz://thread/<machine>/5`: that machine is a `MachineId::slug`, which only the app that wrote it understands.)
- **Accounts**: `ThreadAgent::account` in turns and handoff marks becomes none, and a mark of a switch between two accounts of one agent
  goes: it would show the names of that machine's accounts 1 and 2.
- **Secrets**: `agentz://secret/NAME?file=…` becomes the plain name.
- `instructions` go (the new session gets its own), and `usage` (a new session's context is empty).
- The same in `edits`, the messages an edit replaced.

## Files

- `agentz_protocol`: `thread_move.rs` (above); `thread/handoff.rs`: `HandoffSource::Moved { machine }`, one that `tells_everything`,
  and `moved_handoff`: "agentZ thread 7, “…”, moved here from sams-mac. Its files are in <new>; before, they were in
  <old> there. Ignored files such as .env and secrets stayed there." then the conversation.
- `agentz_client`: `thread_move.rs`, `drive`.
- `projects`: the two fields, `ProjectStore::{start_move, set_move_state, add_moved_thread, take_up_moved_thread}`, `Thread::has_moved`.
- `agentz_server/src/moves.rs` with `moves/{work,package,names,import,answers}.rs`, `server/thread_moves.rs` (requests, client
  gone, start-up). (`Server::moving_threads` is taken: threads going into a worktree on this machine.) Shut in three places, each with its reason: `ensure_takes_messages`; beside `kept_to_read` in
  `start_thread`, so opening it only reads; and one check in `dispatch.rs` for the requests that change a thread or its
  checkout (`EditMessage`, `RestoreCheckpoint`, `UndoRevert`, `ForkThread`, `ForkSubchat`, `MergeBack` from or into it, `SwitchAgent`, `SwitchBranch`, `GitCommit`, `ContinueAtReset`,
  `StartTerminal`, `DeleteThread` and `ArchiveThread` while it moves). `send_queued_messages`, `agent_upkeep`, `limit_waits`,
  `restarts`, `follow_ups`, `message_searches`, `auto_archive` treat a moved thread as an archived one. The thread tools answer
  `thread_moved`: "This thread goes on on devbox1 as thread 7; name that machine."
- Import follows `Server::fork_thread` (`create_thread_in_unstarted`, transcript, `continuations::save`, `set_handoffs`), with `state.json` last. The waits for the disk are off the server's task.
- `artifacts.rs`: `ArtifactStore::{export, adopt}` (`adopt` takes the place of the copy left there; an id another thread there has gets a new one); `pages.rs`: the redirect.
- `app`: `machines/thread_moves.rs` (runs `drive`, holds each move's step and bytes, `settle_moves` as machines come online,
  beside `sync_logins`, `moved_copies`), `move_thread_modal.rs`, `agent_view/moves.rs` (bar, notices, line), and small changes in
  `sidebar/thread_menu.rs`, `agent_view/header.rs`, `thread_inspector.rs`, `machines/thread_lists.rs`, `command_palette.rs`. The dialog's
  inside is a view of its own, `move_thread_form.rs` (`MoveThreadForm`: machines, lines, folder, reason, and the plan `drive` takes), so the card can have it.

For the ask (step 11):
- `projects`: `turn_failure.rs` (`CouldNotMove`, "Couldn't move"). `agent_thread`: `answer_setup_card` changes an open card only; Cancel changes the accepted one's line.
- `agentz_protocol`: `thread/setup_card.rs` (the kind), `tool_calls.rs` (`PeerMachine::{id, host}`), `setup/wordings.rs` ("Asked to move this thread").
- `agentz_server/src/server/tools`: `catalog/definitions.rs`, the tool written out, since `tool()` puts its own `machine` in; `catalog.rs`, where it joins
  `MACHINE_TARGET_TOOLS` and the `Tier::Card` branch asks that list before it refuses another machine; new `setup/move_thread.rs`: `ask_to_move` (from
  `raise_interactive`: `remote_target`, the refusal, `Check` through `spawn_then`, the same looks again, the open card folded, then `raise_setup_card` with no call waiting, so its
  `waiting` stays an `Option`) and `accept_move`. `interactive::decline` and `check_setup_cards` send the agent nothing for this kind, nor does the fold after a restart.
- `agentz_server` besides: `message_edits.rs` and `catalog/threads.rs` (the edit tool's message goes with `send_from`; the user's own edits as today); `server/thread_moves.rs` (Accepted, its client gone, Cancel, a Pack by hand folding the card, archived, deleted or edited meanwhile); `queue_requests.rs` and `message_ids.rs`
  (an accepted or failed thread's queue is held, a new message or Send Now ends a failed move); `moves/import.rs`: once the thread is on disk, `prompt` goes with `send_from` from the new thread itself, as `move_threads` does
  for a thread that goes into a worktree, and the queue follows as that turn ends. Only the import that makes the thread sends it, not one that's answered again; a crash right between leaves the thread waiting;
  at Finish `log_activity`, "Moved “Rename cart lines” to devbox1"; `orchestration_instructions.rs`. A chat asks for itself, so what 15-4 refuses a chat isn't this.
- `app`: new `setup_card/move_thread.rs` (body and foot; `SetupCardView` keeps the form while the card is open, as it does a login), `machines/sync.rs` (`sync_peers`
  sends the ids), `machines/thread_moves.rs` (`Accept`, and `Check` again once the thread is idle), `agent_view/moves.rs` (the notice), `agent_view/messages.rs`
  (`message_sender`: this very thread → "Agent", which a thread that went into a worktree gets too, in place of its own title), `project_store/attention.rs`.

## The UI
<!-- spec -->
Parts of the app only; the numbers are the picture's, which are the app's.

- **Start.** "Move to Another Machine…" after Reload Agent in the header's menu and after the Markdown items in the card's
  (`IconName::ArrowRightLeft`), dimmed while it works. The machine row in the panel: with another machine in the app it
  hovers as the other rows, shows the same icon 14 px before the folder's button, tooltip "Move to another machine", and a
  click opens the same dialog. `agent: move to another machine` in the palette. On a phone the item is in the thread's menu.
- **Dialog (14.1 A).** `dialog_surface(Card, px(480.))`, a bottom sheet on a phone. "Move to another machine" / "Its
  conversation, branch and unsaved changes go into a folder of its own there. Nothing is deleted here." (a chat: "Its conversation and files go along. …"). Machines in one frame (1 px `border`, 8 px
  corners, 4 px in), rows 32 px (44 in a sheet) as Add Project's: icon, name, the project's folder in 12 px muted, at the right "Uses
  Codex" with its logo, "Not there yet", or, disabled, "Offline", "Needs an update" (`MachineStatus::NeedsUpdate`) or "No agents installed", and a 14 px check on the picked one. The first that
  has the project is picked as it opens. ↑ ↓ and Enter work. Under it 12 px lines: "Stays here:
  files git ignores, like .env and node_modules." (then, when there are any, "1 stash", "vendor/kit, a repository of its own", "3 subthreads") and, in the warning color, "Stops here: pnpm dev, in this thread's
  terminal." (and "Continue at reset, 18:00"). For "Not there yet": "Clone github.com/sam/storefront into" over a field. Foot: Cancel, and "Move to devbox1"
  or "Clone and Move" (solid, December 29 topic 2 A). When it can't move: the reason with the red × over the foot, and the
  button disabled. While `Check` runs the button is disabled for a moment, no spinner before 300 ms (`quick_loading`).
- **While it moves.** The dialog closes. In the composer's place (`composer_place_bar`, `LoadCircle`): "Moving to devbox1 ·
  Packing", "· Sending 12 of 48 MB", "· Setting it up there" (also "· Cloning storefront"), with Cancel until Confirm. The card's status is
  "Moving", with the working mark. Another app on it sees "Moving to devbox1…".
- **Arrived.** The shared divider (December 29 topic 12.3): arrows icon, "Moved", the machines with their icons, 12 px muted. The old
  machine's name opens the copy left there, underlined on hover, tooltip "Open the copy on This Mac"; plain text while that machine
  isn't connected or the copy is gone. Notes (its branch, files that changed meanwhile, checkpoints left) are one gray notice (`ComposerNotice`, `Severity::Info`) with ×, gone for good once closed.
- **Couldn't.** `ComposerNotice`, `Severity::Error`: "Couldn't move to devbox1", the reason and "Everything is still here.", Try Again
  (opens the dialog on that machine) and ×, which clears it on every client (`Release`, `Dismissed`), as the next message does. In the list the thread is failed, "Couldn't move", with a failed turn's
  sound and notification. Messages in the queue stay there meanwhile.
- **The machine it's on is offline.** The offline bar as today, and at its right Open on This Mac when it moved from a connected machine.
- **The old copy.** `composer_place_bar`, ⓘ: "This thread moved to devbox1, which is offline." and Go On Here; with the machine
  online, "This thread moved to devbox1." and Open on devbox1; where the app doesn't know that machine, "This thread moved to devbox1." and Go On Here (which asks first, `confirm_dialog`). Confirming, with that machine not connected: "Waiting to hear from devbox1." and Keep It Here.
- **An agent asks (14.4 A,** `img/14b-move-asked.png`**).** A setup card, `SetupCardView`'s frame and paddings as they are, at the conversation's end: the Pending Approval
  icon, "Move this thread to another machine?", then in 13 px "Its conversation, branch and unsaved changes go into a folder of its own there. Nothing is deleted
  here." (a chat's as in the dialog). Under it the dialog's form, 8 px between its parts: the machines in their frame, on `editor_background`, with names in 13 px like the card's words; the
  clone field when needed; and its 12 px lines, first "Goes on there: “Run all the tests and fix what fails.”" (`IconName::PlayOutlined`, in `text`, in quotes, as plain text, never cut; not
  there without a `prompt`). Then "You asked: …" and, last, the reason it can't with the red ×: "devbox1 is offline. Wait for it, or pick another." (it stays picked, its row in the offline colors),
  "devbox1 isn't in this app. Pick another, or answer in one that has it." (none picked), or `Check`'s. Foot: "Not Now" (`Ghost`) and "Move to devbox1", "Clone and Move" or, with none picked, "Move"
  (`Primary`; gray while it can't). No keys, as on a pairing, and no Always Allow. It never takes the focus: ↑ ↓ and Enter are its own only once the user clicked or tabbed into it. Touch: rows 44 px, the rest as the other cards.
- **An app with no other machine.** In place of the form, 13 px: "This app isn't connected to your other machines. Answer it in one that is.", and only Not Now.
- **Accepted, the agent still at work.** The card is a line under "Asked to move this thread" (`answer_line`, ✓): "You accepted the move". Over the composer, which takes messages,
  `ComposerNotice`, `Severity::Info`: "Moves to devbox1 once the agent is done" and Cancel, no ×. The thread's card in the list stays as it is (Working). Then the bar "While it moves", from its first step on (cloning, or packing).
- **Its other lines.** ✕ "You chose Not Now", ✕ "You cancelled it", – "Not answered", ✓ "You moved it".
- **It's there, with something to do.** Under the "Moved" divider the folded bubble other agents' messages have (`render_folded_bubble`), sender "Agent", with the card's words; the agent works
  under it. Couldn't: the error as above, and the dialog Try Again opens has the "Goes on there" line too.
<!-- /spec -->

## Steps, in order

Each is one commit that builds and passes; nothing shows in the app before step 8.

1. **The state and the fence.** Fields, `MoveRequest`'s source half without packing, refusals, start-up. *Test* (one server,
   mock): while Sending a prompt, a queued message, a switch, a branch switch, a revert and `agentz_thread_send` are refused and a queued one waits;
   opening it starts no agent; `leave-running` still runs, and after Release the same agent (its process id) answers; the client going away releases it in Sending and not in Confirming; the same after a restart
   of `tests/binary.rs`' server; a hand-off names it; a late Cancel and Confirm are refused; a Cli client can't send any of it.
2. **The work, worktrees.** `moves/work.rs` on two temporary repositories. *Test*: the messy tree above comes out equal, status for
   status; no remote reachable; branch free, the default one, checked out, behind, diverged; detached `HEAD`; a project in a subfolder of its repository;
   a submodule; an inner repository with and without a commit; a file marked `skip-worktree`; a new `.env` and a checkpoint with one stay; each refusal; a failure at every step leaves the target's refs, worktrees and folders as they were.
3. **The work, pastures and chats.** *Test*: a pasture beside a checkout with changes and new files of its own; a machine without them; a project that's a worktree;
   a chat's folder, one that's a repository, one with a repository in it.
4. **The conversation.** Package, `names.rs`, import and `answers.json`, `drive`. *Test*, new `tests/thread_moves.rs`, two `TestServer`s with the mock and the driver between their
   clients, as `tests/machines.rs` relays: a thread with an image, an uploaded file, a pin, an unsent message, a message from another thread's agent, a switch of accounts, two turns with
   file changes (`write`), a model picked. There: same transcript and turns; Changes per turn, Revert and Undo Revert work; no name, thread or account of the other machine shows;
   the first message's echo names `agentz://handoff` and `recall` the earlier messages; the agent is in the new folder; the old one refuses with `thread_moved`. Another agent there. A tool row names `src/a.rs`, not the old folder. A thread idle for longer than Auto-archive's days stays.
5. **What hangs on it.** Artifacts, the queue, Continue at reset, `changed`, the limits. *Test*: a document and a decided design by id and picks there, out of the lists here; a queue goes on there, one message with a secret;
   a file written after Pack is named; a 40 MB file through a delayed 2 Mbit/s pipe, with a `Ping` answered within a second and a half meanwhile.
6. **Halfway.** *Test* with a source or target that drops the connection, or answers an error, at each of the nine steps in
   turn: after `settle` exactly one thread takes messages, its tree is the one sent, and no worktree, branch, ref or
   `moves/` folder is left. Import twice, and from two clients at once, gives one thread; Import after Drop is refused; Import after the thread there was deleted says imported; the target killed inside Import
   (`tests/binary.rs`), and the next thread made there is empty. A full disk: a small tmpfs where the test may mount one, else a data folder made read-only.
7. **The app: what moved.** `moved_copies`, the "Moved" line, the old copy's bar, the offline bar's button, notes, `settle_moves`. *Test* headless, with two clients holding given state: one card in the list for each
   of online, offline, archived, deleted, unknown machine, still connecting and moved on to a third; the old copy by the line; Go On Here asks; words in another app's composer turn up in the new thread's.
8. **The app: moving.** The item, the dialog, the bar while it moves, the error. *Test* headless: the item's presence and dimming, the rows (offline, needs an update, other agent, not there), keys, the bar's
   words by step, Cancel, the error (in the list too, gone with the next message) and Try Again, that the thread opens there only when it was on screen, the composer's text going along, phone and narrow sizes. Then screenshots, dark and light, beside the picture.
9. **Clone and Move.** `CloneProject`: into `.<name>.cloning` beside it, then renamed; `GIT_TERMINAL_PROMPT=0`, ssh in batch mode. *Test* against
   a local bare repository, a folder that's there, one that needs a login (its words in the dialog), and a failure later (the
   project stays, the notice says so).
10. **Coming back.** Taking the old copy up again, `LeftFolder`, the old session through `other_sessions` and `switch_handoff`. *Test*: there and back twice, one thread a machine, same branch,
   same folder, `.env` untouched, its subthread opens again, `MOCK_RESUME`'s session told only what's new; each thing that makes it a new worktree
   instead, the ignored file above and the project's own checkout among them; a failed import puts the folder and the old copy back.
11. **An agent asks.** The tool, the card, `Accepted`. *Test*, server (`tests/thread_moves.rs`, the mock's `mcp` prompts):
   `mcp agentz_thread_move {"machine": "devbox1", "prompt": "recall"}` and the same through `agentz_tool_call` answer `waiting_for_user` before the card is
   answered, the turn ends, the thread is in `blocked_threads`; called with the thread's credential while the mock's `running` turn runs, Accept leaves the turn alone, a queued message
   waits and doesn't keep the move from starting, and once the turn is stopped the thread moves: there the mock is asked `recall` first and names the earlier messages, that message's sender is the thread itself, then the queued
   one comes. Without `prompt` nothing runs there. Import answered twice sends it once. A chat asks and moves. A subthread at work: it moves after its result was told. Each row of the tool's table raises no card, a turn stopped while `Check` runs among them; a subthread, a subchat, a
   call without the credential, one relayed from another machine, `RunApprovedTool`, `Allow` for the card and an Accept from a Cli client are refused. Asked twice: one open card with the second machine, and a yes to the first is refused. Two yeses, one move. A Pack for another machine than the
   yes is refused. A prompt with line breaks, U+202E and tag characters is kept, shown and sent as the same one line. A thread whose last message another agent edited shows the user's own last one under "You asked", or nothing. Not Now and the day's end start no turn,
   and an ask for any machine is refused until the user writes, after Cancel too. Cancel, the client going, a restart (`tests/restarts.rs`): the thread takes messages here, and nothing is there; after the last two it's Failed, its queue waits, and goes here with the next message.
   Archived and edited while accepted: it stays, archived or at its new turn. An open card folds after a restart and a hand-off (`tests/handoff.rs`), with no turn.
   *Test*, app: the named machine picked by its id under another name, one this app doesn't have, one going offline while the card is up, another picked, Clone and Move, the "Goes on there" line whole at
   390 px, Enter in the composer and the Allow key leaving the card alone, Not Now, the notice and Cancel, a move by hand folding the card, "Agent" on the first bubble, one notification for a turn that ends on the card. Then screenshots beside `14b-move-asked.png`, dark and light.
12. **Finish.** `docs/architecture.md` (a section under Machines, the two fields, `moves/` under Data, the tool under Agent control), out of `docs/backlog.md`, the
   shortcut-free entries in search. By hand: this machine and devbox1 over SSH, one paired over the relay, the web app moving
   between two, a Windows server if one is at hand, with the mock agent only.

## Risks

- **Two live threads.** The one thing that must not happen by itself. Only Go On Here and Keep It Here can make them, and
  both ask first. Step 6 is the test for it.
- **The app must stay open while it sends.** t3code's needn't. Most moves are seconds (a few MB); for the rest the bar says how far it is.
  A phone's browser is stopped when the screen locks: the thread stays as it was, with Try Again. And its bytes go down and up through that device.
- **An agent talked into asking** by a page or a file. All it can do is show a card: agentZ's own words, the machine, what it would go on with, in quotes and whole, and the user's own last
  message ("What the user judges by"). Nothing leaves without the yes, and nothing runs there but those words. They run in the thread's mode, Bypass included, as they would here.
- **A yes long before the agent is done.** The app that gave it must stay open till then, or it's `Failed`. The agent is told to end its turn at once, so it's seconds as a rule; a phone that locks is where it will show.
- **Other work in a shared checkout.** A thread in the project's own folder sends the folder as it is, changes of others in it included, as
  Commit does today. They stay here as well.
- **A pasture there** is made from that machine's checkout: its `.env` and `node_modules` come with it, which is why it's kept.
- **Old copies pile up**: a transcript and attachments a move, and the worktree, which the cleanup rules keep while it holds unsaved changes. Storage lists the worktrees. Moving back takes the copy up again rather than adding one.
- **Long threads.** The transcript is rewritten once for its names (tens of MB at worst), off the server's task.
- **git older than 2.31** (`rev-parse --path-format`): already needed by checkpoints.

## Not built, on purpose

A move from the menu that waits for the turn to end (only an accepted one does); another app taking over an accepted move; a card that outlives the server (no other setup card does); an @-mention of a machine (t3code has one; the
agent has the names in `otherMachines`); changing the agent's words in the card (Not Now, and say so); several threads at once; `.env` files; subthreads' own branches; LFS contents; a transfer that goes on after a lost connection. Each fits on top without changing the above.

## What the check changed

| Was | Broke | Now |
|---|---|---|
| The agent stopped at Pack | Its dev server ended with it, though the move could still fail | Paused, ended at Finish |
| Artifacts and queue removed at Finish | "Nothing is deleted here" wasn't true, and a lost VPS took them along | Kept, hidden |
| Old copy shown whenever the new machine is offline | The app lists offline machines' threads, so there'd be two cards; and after a third machine or a way back, an old copy again | `moved_copies`, by move id |
| Coming back made another thread | Two copies on one machine, subthreads under the hidden one | The old one is taken up again |
| Coming back into the project's own checkout | Changes files under the user's editor; not needed for the pick | Only a worktree or pasture of its own |
| Pasture filled with `read-tree` only | Any new file in that machine's checkout made the move fail, or mixed in | `clean -fd` in the copy |
| Checkpoints sent whole; new `.env` sent | A secret travelled that the dialog says stays | Both stay |
| Files and inner repositories nobody named | Lost without a word, or `git add` failed | Named in the dialog |
| Thread, account and machine names kept as they were | They'd point at strangers there | "Names in the transcript" |
| `agentz://thread/<machine>/12` written by the server | That name is one app's own | Plain "@Title" |
| Queued messages "with their ids" | Queue ids count per machine and would repeat | The client's ids only |
| `undo.json` without the thread's files | After a crash the next new thread opened with this conversation | They're in it, and `state.json` is last |
| Refusal for an unknown id | A thread moved, then deleted there, came back to life here | Answers are kept |
| `attended` in the state | Needed a client to be seen going first | Any app may ask; the answer's the same |
| Four parts of 128 KiB | 2 s of silence at 2 Mbit/s (it said half a second); a slow link was given up as dead | Adapts, 1 to 16 of 64 KiB |
| Nothing on server updates, Auto-archive, edits while sending, words in another app | A new server could undo a running import; the thread was archived as it arrived; edits and words were left unseen | Each above |
| A worktree on `main` when nobody had it checked out | The user couldn't check `main` out there | The default branch counts as taken |
| Step 3 held package, import, artifacts, queue, chats and driver; step 5 the whole app | Too big for one commit | Steps 3 to 5, and 7 and 8 |

And of "When the agent asks":

| Was | Broke | Now |
|---|---|---|
| Asking again changed the open card in place | The yes named only the card, so one given as it changed took words nobody had read | A new card, with a new id |
| `prompt` shown as it came, 1,000 characters | Line breaks could draw "Stays here: …" lines of the agent's own, and characters that don't show would be sent | One quoted paragraph, 500, cleaned before it's kept |
| A thread with a queued message counted as at work (`thread_status`' "queued") | An accepted move with a message waiting never started | The queue doesn't count |
| After a failed move the queue went to the agent here | "Then deploy it", meant for the server, ran on the laptop, without the tests | It waits for Try Again, ×, a new message or Send Now |
| `prompt` kept for "Try Again" with no end | A move from the menu days later would have sent it | It goes with the error |
| Nothing on archiving, deleting or editing after the yes | Archiving stops the turn, so the thread left just then | The move is off |
| "You asked: …" taken for the user's words | An agent's edit of a message counted as the user's | What it writes is marked as the agent's |
| `Check` in the tool with nothing after it | Stop pressed meanwhile, and a card appeared for a turn that's over | Looked at again, and only a running turn asks |
| A failed move said so only in the thread | Accepted and left alone, the user found out by opening it | "Couldn't move" in the list, with a sound |
| "Pending Approval", then "Completed" two seconds later | Two notifications, the second untrue | One |
| Scripts and the agent's own subagents "have no credential" | They have the thread's (`AGENTZ_TOOL_TOKEN`, the shared connection) | Said so: they get the card too |
| Cards kept in the transcript, brought back after a restart | More state, ids that collide, an exception to the rule for every other card, for a rare case no other setup card has | They fold as every setup card does |
| `QueuedMessage::from`, `prompt` at the head of the queue | A second way for what a thread going into a worktree does already | `send_from` from the thread itself |
| The answered line named the machine | The server keeps the words, and "This Mac" is another machine on the phone | "You accepted the move" |
