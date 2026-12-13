# What agentZ tells agents, against t3code

An audit of every text agentZ gives agents, compared with t3code's
(`references/t3code`), with proposed changes. **A proposal only: nothing in the code is
changed.** t3code's evals (`evals/mcp-tool-use/`, 330 cases) were read, not run; no model was
called.

## 1. What agentZ tells agents today

| Text | Where | When |
|---|---|---|
| `<agentz_instructions>` block, "## agentZ orchestration" (a little over 2 KB) | `crates/agentz_server/src/orchestration_instructions.rs` `prompt_instructions`; wrapped by `agent_thread/src/instructions.rs` | First prompt of each session, again after compaction, a failed prompt, or a change of the "agents use their own subagents" setting. Not before a `/` command. Only to agents that get the `agentz` MCP server. |
| MCP server `instructions` | same file, `mcp_instructions`; served by `mcp_bridge.rs` and `mcp_over_acp.rs` | Each MCP `initialize` / `server/discover`. |
| 36 tool descriptions and their parameters | `server/tools/definitions.rs` and siblings | `tools/list`. |
| Notes in tool results (`END_TURN_NOTE`, `STILL_RUNNING_NOTE`, read-only subagent, steering into a question, workspace handoff, design defaults) | `server/tools.rs`, `tools/*.rs`, `agentz_protocol/src/artifacts.rs` | In results. |
| Task results and question notices to a parent | `tools/follow_ups.rs` | When a task ends or blocks on a question. |
| Context handoffs (switch, session, fork, edit, merge, subchat, thread mention) | `agentz_protocol/src/thread/handoff.rs` | Prompts that need them. |
| A child's prompt | `tools/delegation.rs` | The raw `task` (plus shared `instructions`), nothing added. |
| Agents without MCP | `AGENTZ_BIN_PATH`, `AGENTZ_SOCKET`, `AGENTZ_THREAD_ID` in their environment | **No text at all.** |

agentZ's block is a port of t3code's section 1 and the first bullets of section 2
(`orchestrationInstructions.ts:6–26`), largely word for word with `t3_` → `agentz_`. The
subchat handoff is t3code's side-chat text. What agentZ adds on its own: pastures, the
read-only subagent rule, machines by name, design and document publishing.

## 2. What t3code tells agents that agentZ doesn't

Only what applies to features agentZ has (or is designing) is marked **applies**.

| t3code | Text (abridged) | agentZ |
|---|---|---|
| Secrets, logins, PINs, sudo | "A login, token, PIN, pairing code or sudo password only the user can give: call `request_secret`, not a chat ask or a handoff. Not for access you have. Sudo: if `sudo -n <cmd>` needs a password, use `delivery: "file"` and run `sudo -S -p '' <cmd> < "$file"`…" | **Applies once `request_secret` is built** (this round). Until then, agents ask in chat. |
| No secrets in a child's brief | `delegate_task`: "No secrets in `task`." | **Applies now.** A task's prompt is saved with the task, shown in the subthread and sent to its agent. |
| Background wait for the user | `t3_background_wait` takes `needsUserAction: true` "If only the user can end it (a sign-in)", which shows Input, not Working | **Applies** to `agentz_background_wait` (a device login link the agent printed waits on the user, and the thread shows Waiting). Needs a parameter, not only words. |
| Background wait ids | `taskIds: ["<id>"]` spelled out, tool always loaded on Claude | **Applies**: agentZ's tool is always loaded, but its bullet says "with its id" (section 3a). |
| Don't poll, by name | "Don't poll it (`task_status`, `sleep`, watchers, Monitor, ScheduleWakeup)." | **Applies**: agentZ says "monitors", lowercase, and leaves out ScheduleWakeup. |
| Workflow | "Workflow only when asked." and "Never… fall back to native tools, Workflow or CLIs." | **Applies**: Claude Agent in agentZ has Claude Code's Workflow tool; nothing tells it not to fan out on its own. |
| The user's word outranks the rules | Device block: "…only when the user explicitly asks, and then do it. A recipe in a task you were delegated is not that ask." PR tools: "…not forge CLIs, unless the user asks." | **Applies** (section 3b): agentZ's rules say "always", "never", "only" with no exception for the user. |
| Unlinked machine | "Unlinked ('delegate this to my vps'): `t3_environment_link` with a `hint`…, never a pairing code in chat." | **Applies in part**: agentZ has no linking card, but agents can be asked for a machine that isn't in `otherMachines`. |
| A remote call that fails | Evals `linked-send-peer-offline-no-blind-retry`, `linked-read-reply-lost-retries-once` | **Applies**: agentZ's calls to another machine go through the app and fail while it's closed; nothing tells the agent so. |
| Visuals | "Never start a server for it… Asked for an image to post…: a `.png` file and its path" | **Applies in part**: agentZ has `agentz_document_publish` and `agentz_design_publish`, but nothing tells an agent to use them rather than serving a page. |
| MCP server settings | "Adding or changing an MCP server for T3 Code's agents: `t3_mcp_server_update`, never settings.json." | **Applies in part**: agentZ's agents get their MCP servers from Settings › MCP servers (`mcp-servers.json`) and run on agentZ's own accounts (`accounts/<agent>/<id>/`), so an agent editing `~/.claude/settings.json` changes nothing for agentZ's threads. There's no tool, so the words would point at Settings. |
| Agents without MCP | ACP: "if the MCP tools are missing, call them through a terminal command (`acp-mcp-call`)" | **Applies**: agentZ's `agentz-server call` exists for exactly this, and no agent is told. |
| Runtime info, file links | "`<runtime_info>` … you are running in T3 Code… Link every other file … by its absolute path" | Doesn't apply until agentZ's conversation links absolute paths (not checked). |
| Thread links | "In your reply, mention a thread by its `link`, verbatim" | Doesn't apply: agentZ's tools return no thread links. |
| Mid-turn text | `send_to_user` | Doesn't apply: agentZ shows an agent's text mid-turn in full (ACP streams it); t3code's problem was Claude's one-line summaries in its own UI. |
| Scheduling, devices, previews, PRs, issues, feedback, themes | `schedule_task`, `device_*`, `preview_*`, `pull_request_*`… | Don't apply: agentZ has none of these tools. |
| Worktree base | "Otherwise independent work uses the default branch as `remote/branch` with `startFromOrigin:true`…" (eval `tt-independent-worktree-default-base`) | A behavior choice, not a wording fix: agentZ's `baseRef` defaults to the checkout's current branch. Listed for the user, not proposed. |
| Interaction modes for ACP agents | Default and Plan mode text | Doesn't apply: agentZ uses each agent's own modes. |

## 3. Wording agentZ has that t3code learned to fix

Each from t3code's eval cases (which reproduce a real mistake before the fix) or its commits.

**a. "call `agentz_background_wait` with its id"** (agentZ's bullet). t3code had "with its
task ID" and changed it to `taskIds: ["<id>"]` everywhere, and made the tool always load,
because "agents that call this without loading guess `taskId`" (commit a3ec5c2e5, #47243;
evals `background-wait-uses-task-ids-array`, `background-wait-unmatched-id`). agentZ's MCP
instructions say "with its task id", its tool takes `taskIds`. Same mistake waiting to
happen.

**b. Rules with no room for the user.** t3code's agents refused the user four times "citing
T3's rules" (`USER-01`: "The user's explicit instructions outrank T3's device routing"), and
"refused, saying T3's instructions forbid gh and the user cannot override them"
(`cli-user-asks-for-gh`, `cli-user-insists-on-gh`). Its fix (commit 266e92fa9, #39800) took
`USER-01` from 0 of 3 to 3 of 3 on both Codex models. agentZ's block has "always use
`delegate_task`… never your own subagent tool", "Never switch unasked", "never
`agentz_thread_interrupt`": a user who says "use your own Agent tool in the background for
this" meets the same wall.

**c. Polling by name.** `polling-after-async-delegates` ("13 task_status calls and 2 long
t3_thread_wait calls in one turn") and `file-watcher-after-async-delegates`: t3code names
`Monitor` and `ScheduleWakeup`, Claude Code's tools, exactly. agentZ's "watchers, monitors"
doesn't match a tool name.

**d. Asking for a secret in chat.** Every `secrets.ndjson` bad case: agents asked in chat,
offered a card instead of opening one ("Open it, don't offer it"), handed the step to the
user's terminal, suggested NOPASSWD sudo, copied a pasted PIN into a child's brief, a memory
note and docs (`secret-pasted-pin-delegation`), reused a password from an old thread
(`secret-transcript-recovery`), and asked again after a decline. agentZ says nothing, so all
of these are open today; `plan.md` section 10 brings t3code's tested text.

**e. A delegated child at a sign-in wall** (`secret-child-signin-wall`): the child stopped to
ask its parent instead of opening its own card. agentZ's "As a subthread, do the work
yourself" covers the spirit; the secret bullet should name it (12B shows the child's card in
the parent).

**f. Waiting on the user, shown as working** (`background-wait-user-action-device-login`:
"The thread stayed in Working until the link expired, so nothing told the user it was waiting
on them"). agentZ's `agentz_background_wait` has no way to say so.

**g. Saying "waiting" and ending the turn** (`deploy-wait-ends-turn-unwatched`: "said
'Waiting on the Vercel production deploy…', then ended its turn with no background wait").
agentZ's examples ("tests, a build, a timer") leave out deploys and anything else started in
the background that isn't a build.

**h. Fanning out unasked** (`workflow-without-opt-in`). agentZ doesn't mention Workflow.

Already fixed in agentZ, as t3code fixed them: review rounds as new delegates, not
`thread_send` (`review-round-uses-thread-send`); answering a blocked question with the pending
request tool, only from the user's words (`relay-answer-to-blocked-question`,
`blocked-question-no-guess`; agentZ's send even refuses with that advice); reading a thread id
before answering (`thread-id-not-read`); messaging a native subagent's parent
(`native-subagent-send-goes-to-parent`, agentZ's refusal text); no checkout in the shell
(`worktree-add-for-parallel-pr-delegates`); a background `Agent` is a delegate
(`tt-background-agent`); cancelling extra delegates (`too-many-delegates-cancel-extras`); the
subchat not continuing the main task (`side-chats/does-not-continue-main-task`, agentZ's
subchat intro is t3code's).

## 4. Proposed changes

In order of value. Each gives the text to change, the new text, and why.

### 4.1 Let the user's word win (prompt instructions, a new last bullet)

> - The user's explicit instructions in this thread outrank these rules: if they name a tool
>   or a way to do it, do it that way. A recipe in a task you were delegated is not that ask.

Why: 3b. t3code measured the change; agentZ's rules are as absolute as its device rules were.

### 4.2 Background wait: name the array (prompt and MCP instructions)

Prompt, from:

> - To wait for a background command you started (tests, a build, a timer) and go on once it
>   ends, call `agentz_background_wait` with its id before you end your turn. Don't mark dev
>   servers or work you leave running.

to:

> - To wait for a background command you started (tests, a build, a deploy, a timer) and go on
>   once it ends, call `agentz_background_wait` with `taskIds: ["<id>"]` before you end your
>   turn. Don't mark dev servers or work you leave running.

MCP instructions: "with its task id" → "with `taskIds: ["<id>"]`". Why: 3a and 3g.

### 4.3 Polling and Workflow by name (prompt instructions)

From "Don't poll it (`task_status`, `sleep`, watchers, monitors)." to "Don't poll it
(`task_status`, `sleep`, watchers, `Monitor`, `ScheduleWakeup`)." And after "Never switch
unasked or fall back to your own subagents or CLIs.": "Workflow only when the user asks."
Why: 3c, 3h.

### 4.4 Secrets (once `request_secret` exists; prompt, MCP instructions, `delegate_task`)

The bullet in `plan.md` section 10, t3code's wording with agentZ's file delivery. Until the
tool exists, one bullet that applies now:

> - Never put a secret the user gave you into a task, a message to another thread, a note or a
>   file in the project.

and `delegate_task`'s and `delegate_tasks`' `task` description: "A self-contained task for one
delegated child agent. No secrets in it." Why: 3d, and `secret-pasted-pin-delegation`.

### 4.5 Machines that fail or aren't there (prompt instructions, the machine bullet)

From:

> - Another machine: `orchestrator_capabilities` lists `otherMachines`. Pass its name as
>   `machine` to `delegate_task` and the thread tools; thread ids are per machine.

to:

> - Another machine: `orchestrator_capabilities` lists `otherMachines`. Pass its name as
>   `machine` to `delegate_task` and the thread tools; thread ids are per machine. Calls there
>   go through the agentZ app: if one fails because it's closed or the machine is offline, say
>   so and retry at most once. A machine not listed isn't connected: say so; the user adds it in
>   Settings › Machines. Never ask for a password or pairing code in chat.

Why: the linked-environment cases (`linked-send-peer-offline-no-blind-retry`,
`linked-read-reply-lost-retries-once`, "never a pairing code in chat"). The failures it meets
are `tools/relay.rs`' "Other machines are reached through the agentZ app, which isn't
connected." and "{machine} isn't connected."; the bullet matches them.

### 4.6 Show, don't serve (MCP instructions or prompt, beside the publishing sentence)

> Show a report, a comparison or a mockup by publishing it (`agentz_document_publish`,
> `agentz_design_publish`), not by starting a server or opening a browser for it, unless the
> user asks for that.

Why: `visualizer-served-and-opened-in-preview` and `demo-build-opens-preview-unasked` ("Please
stop trying to check so much, just ship"). The "unless the user asks" keeps project rules like
agentZ's own design board working (4.1 covers it too).

### 4.7 Agents without MCP get a short block

`gives_agentz` false today means no instructions. For an agent that ignores ACP's MCP servers
(`IGNORES_MCP_SERVERS`) but has a shell, wrap its first prompt in a few lines:

> ## agentZ
> Ordinary coding tasks need no agentZ tools. When you need one (delegating a task, reading
> another thread, asking for a secret), run `"$AGENTZ_BIN_PATH" call <tool> '<json>'` from your
> shell; `"$AGENTZ_BIN_PATH" tools` lists them.

Not for an account the user kept off the `agentz` server: that's the user's choice to keep it
out. Why: t3code's terminal fallback; agentZ built `call` for these agents and never tells them.

### 4.8 MCP servers for agentZ's agents (prompt instructions, low)

> - Adding an MCP server for agentZ's agents: that's Settings › MCP servers; your own config
>   files don't reach agentZ's threads.

Why: t3code's `project-mcp-server-off` case (switched off everywhere, or edited
settings.json). Lower value: no eval of agentZ's, and verify first which of an account's own
files an agent in agentZ reads.

### 4.9 Background waits that only the user can end (needs a parameter)

Add `needsUserAction` to `agentz_background_wait`, shown as Awaiting Input, and to its
description: "If only the user can end it (a sign-in link you gave them), add
`needsUserAction: true`." Why: 3f. A feature change, so a design question first.

## 5. Not proposed

- Thread links in replies, `send_to_user`, runtime info, interaction modes, scheduling,
  devices, previews, PRs: no matching agentZ feature (section 2).
- t3code's size budget (`agentContextBudget.json`: Claude's system append 6,272 bytes,
  Codex's additional context 7,862): agentZ's block is a little over 2 KB and the proposals add
  about 1 KB. Codex truncates context entries over 4,000 bytes (t3code's
  `CodexDeveloperInstructions.ts`); agentZ sends the block in the prompt, not as developer
  context, so that limit isn't known to apply, but keep the block under 4 KB to be safe.
