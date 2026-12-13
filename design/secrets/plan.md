# Secret requests: technical plan

The plan for building what this round's recommended options describe. It's written against
the recommendations, so read it alongside `decisions.md` once the user has picked, and change
whatever their picks change. The model is t3code's `request_secret`
(`references/t3code`: `packages/contracts/src/secretRequest.ts`,
`apps/server/src/secrets/SecretRequests.ts`, `apps/server/src/mcp/OrchestratorMcpService.ts`
`requestSecret`, `apps/web/src/components/chat/SecretRequestCard.tsx`,
`evals/mcp-tool-use/cases/secrets.ndjson`). Where agentZ differs, it says so and why.

**Recommended picks this plan assumes:** card 1A (agentZ's card frame, t3code's contents),
fields 2A, link 3A, input 4A, answered 5B, delivery 6A (file only), pasted 7A (`value`),
records 8A (`value` hidden), lifetime 9B (24 h or sooner), machine 10A, remember 11A (never),
subthreads 12B (in the parent too), attention 13A (as a question), outcomes 14A (t3code's
notes), timeout 15A (10 min, up to 60).

## The rule everything follows

The value goes, once, from the card's field to the thread's server, which writes it to a
private file and forgets it. It is never in: thread state or events sent to apps, the
transcript, `server.log`, a handoff, an export, an error message, a tool result, or the
agent's prompt. The agent sees the file's path and reads it only inside the command that
needs it. Every test below checks this by searching the bytes for the value.

## 1. The MCP tool

Named `request_secret`, as t3code names it (agentZ keeps t3code's names for tools it took as
they are: `delegate_task`, `task_status`, `orchestrator_capabilities`), so agents trained on
either recognize it.

- `crates/agentz_protocol/src/mcp_servers.rs`: add `("request_secret", "Ask for a secret")` to
  `AGENTZ_TOOLS` (37 entries). `crates/app/src/tool_calls.rs`: an `OwnTool` with the lock icon
  and the verbs "Asking for" / "Asked for", the label as what it acted on.
- `crates/agentz_server/src/server/tools/secret_requests.rs` (new): its definition, its arm,
  and the waiting. The definition goes in `definitions.rs` beside the others, with
  `"_meta": {"anthropic/alwaysLoad": true}` as `agentz_background_wait` has (t3code's comment:
  "agents that never load this one ask in chat").
- In `CHAT_TOOLS` too: a chat runs commands in its own folder and can need a token.

**Description** (t3code's, tested by its evals; only "T3 tool" and the reference removed):

> Ask the user for secrets in a private card, one value per single-line field; never combine
> values in one. Open it, don't offer it. Returns `file`: an owner-only file to read only
> inside the command that uses it, e.g. `adb pair <ip:port> "$(cat <file>)"`. Never print,
> copy or move it. Asked how to give you a secret: call this now. Sign-in or setup page:
> `url`. A secret the user pasted in this thread, for a subthread or a script: `value`. Never
> from an old thread.

**Input schema** (parameter descriptions are t3code's unless marked):

| Parameter | Type | Description |
|---|---|---|
| `label` (required) | string, ≤ 80 | Card title, such as "GitHub webhook secret". |
| `reason` (required) | string, ≤ 600 | What it is for and where to get it. A link goes in `url`. |
| `url` | http(s) URL | Sign-in or setup page for the value. Shown as a button. |
| `placeholder` | string | The field's placeholder. |
| `fields` | 1–8 of `{name, label, placeholder?, secret?}`, names `^[A-Za-z][A-Za-z0-9_]{0,31}$`, unique | Values only the user has, in one card, e.g. email + password. Returns `files` by name. `secret: false` shows the typed value, e.g. an email. |
| `value` | string | Pasted in this thread; no card. |
| `timeoutMs` | integer 1000–3600000 | How long the card waits. Default 10 minutes. (agentZ's wording, as `agentz_thread_wait`'s.) |
| `clientRequestId` | string | Retry key: a retry with the same key returns the same file. |

No `delivery`: agentZ has no tool that takes a reference (topic 6), so every answer is a file.
If 6B is picked, add `delivery: "file" | "secretRef"` and section 6 below.

**Results** (JSON objects, as `mcp_tools::call_result` returns them, text and
`structuredContent`):

```json
{"status": "saved", "file": "/…/secrets/files/7f3a…c91e", "deletedAt": "2026-12-15T15:42:00Z",
 "note": "Read it only inside the command that uses it; never print, copy or move it."}
{"status": "saved", "files": {"email": "/…/a1…", "password": "/…/b2…"}, "deletedAt": "…", "note": "…"}
{"status": "declined", "note": "The user declined. Don't ask for it in chat or another way; say what's blocked and go on without it."}
{"status": "cancelled", "note": "The card closed as the turn ended. Ask again with a new clientRequestId only if the secret is still needed."}
{"status": "timed_out", "note": "No answer in time. Don't ask in chat; ask again with a new clientRequestId only if it is still needed."}
```

Failures (`failure(code, message)`, shown to the agent as `agentZ: …`):

- `invalid_input`: "`fields` and `value` don't go together: a pasted value is one secret."
- `capability_denied`: "Only a thread's agent can ask for a secret. From a shell, pass --thread."
  (a `ToolCaller::Directory` or relayed caller: there's no thread to show the card in).
- `invalid_input`: "`url` must be an http or https address." (t3code: "so an agent cannot make
  the card open another scheme").
- `parent_not_active` for a call from a thread with no turn running and no CLI caller: "Asking
  for a secret needs a turn in progress." (t3code's rule; the CLI is the exception, section 9.)

## 2. Waiting for the answer

It reuses the waiting tool calls `agentz_thread_wait` uses (`server/tools.rs`
`Step::Wait`, `PendingToolCall`, `answer_waiting_tool_calls` re-running on every
`send_changes`, `wake_at` for the deadline):

1. First run: validate, then with `value`, write the file (section 4) and return `saved` at
   once. Otherwise add a `SecretRequest` to the thread (section 3), keyed by `clientRequestId`
   or a new id, and return `Step::Wait(timeout)`.
2. Each re-run looks the request up: still pending, keep waiting; `Saved`, return the paths;
   `Declined`/`Cancelled`, return the note; past the deadline, mark it `TimedOut`, close the
   card and return the note.
3. A call whose client went away (the agent cancelled it over MCP-over-ACP, or the bridge
   died) is dropped by `answer_waiting_tool_calls` today. Add a hook there that closes its
   request as `Cancelled`, so the card never outlives the only call that can hand over the file
   (t3code's `acquireUseRelease` finaliser, "the card must not outlive it").
4. Stopping the turn (`Interrupt`), the user sending a message that ends the turn (not a
   steer: a queued message behind a waiting call isn't a cancel), the agent's process ending,
   and a session reload all close pending requests as `Cancelled` (t3code's
   `dismissPendingSecretRequests`).
5. A save that races a cancel: the server takes the answer only while the request is pending;
   otherwise it answers the app "The agent that asked has stopped, so this secret can't be
   used." and writes nothing.

`clientRequestId` goes through `ToolResults` as for other mutations, so a retry after a lost
reply returns the same file instead of a second card.

**Unverified: each agent's MCP tool timeout.** t3code raised Claude's to 65 minutes
(`CLAUDE_T3_MCP_TOOL_TIMEOUT_MS`, "request_secret can wait an hour; exceed Claude's default
60 s timeout") and Codex's (`CODEX_T3_MCP_TOOL_TIMEOUT_SEC`), and added a direct-only server
for Codex so Code Mode doesn't run blocking tools. agentZ sets neither, yet
`agentz_thread_wait` waits 10 minutes by default, so check, without prompting a real agent,
how long Claude Agent, Codex and the others let an `agentz` call run (their ACP adapters'
sources and `session/new` MCP options). Where an agent gives up first, its call is cancelled
and the card closes as `Cancelled`, which is safe but useless; the fix there is the agent's
own timeout setting, as t3code did.

## 3. Protocol and state

`crates/agentz_protocol/src/thread/secret_request.rs` (new):

```rust
pub struct SecretRequest {
    pub id: u64,                       // per thread, as elicitations' ids
    pub tool_call_id: Option<acp::ToolCallId>, // the agent's tool call, when it reported one
    pub label: SharedString,
    pub reason: SharedString,
    pub url: Option<SharedString>,     // checked http(s)
    pub placeholder: Option<SharedString>,
    pub fields: Vec<SecretField>,      // empty for one value
    pub status: SecretStatus,          // Pending, Saved { deleted_at }, Declined, Cancelled, TimedOut, Deleted
    pub asked_at: DateTime<Utc>,
    pub answered_at: Option<DateTime<Utc>>,
}
pub struct SecretField { pub name: SharedString, pub label: SharedString, pub placeholder: Option<SharedString>, pub secret: bool }
```

- `ThreadState::secret_requests: Vec<SecretRequest>`. The server sets it (as it sets
  `task_notices`) through an `AgentThread` method in `agent_thread`, so it reaches apps in
  `Event::Thread` updates and the transcript keeps the answered ones (`Transcript` gets
  `#[serde(default)] secret_requests`, so old transcripts load). None of it holds a value.
- `ThreadView::is_awaiting_input` also counts a pending secret request. That one change gives
  the sidebar's Awaiting Input, the Waiting list, the notification and sound, `thread_status`'s
  `waiting_for_input`, keep-awake letting the machine sleep, and `unfinished-work.json`'s
  `waits_on_user` (topic 13A).
- `agentz_pending_request` and `tell_parents_of_questions` read elicitations only, so a
  secret request is left out of both without a change: no agent can read or answer it. Add a
  test that keeps it so.

Requests (`crates/agentz_protocol/src/request.rs`):

```rust
AnswerSecretRequest { connection: ConnectionId, request: u64, answer: SecretAnswer },
DeleteSecretFiles { connection: ConnectionId, request: u64 },   // Delete now (5B)

pub enum SecretAnswer { Save { values: BTreeMap<String, SecretValue> }, Decline }
pub struct SecretValue(String); // Debug and Display print "(hidden)"; Drop zeroizes (zeroize is in Cargo.lock)
```

`SecretValue`'s own `Debug` matters: errors format requests with `{:?}`
(`account_requests.rs`'s "not an account request: {request:?}"), and a derived `Debug` would
put the value in an error the app shows and may log. The answer's errors are a closed set of
t3code's messages, never `anyhow` chains that might quote the request: "This secret request no
longer exists.", "This secret request was already answered.", "The agent that asked has
stopped, so this secret can't be used.", "Could not store the secret.". The app shows only
those, and "Could not answer the request. Try again." for anything else (t3code's
`secretRequestFailureMessage`, "so the typed value can never surface in the UI").

## 4. Files

- Folder: `<data>/secrets/files/` (`paths::secrets_dir()`), created `0700`, its parent too;
  the server checks the mode at start and fixes it.
- A file per value: a random 32-hex name, written as `<name>.partial` with
  `O_CREAT | O_EXCL` and mode `0600`, then renamed (`projects::write_durably` already does
  `0600` and the rename; it gets an exclusive-create mode for this). The value never touches
  any other file. With fields, one file per field.
- `<data>/secrets/index.json` (0600, no values): each file's thread, request, field and
  `deleted_at`, so files can be deleted per thread.
- Deleted (topic 9B), whichever is first: 24 hours after saving, by a sweep at the server's
  start and every hour (t3code's); when the thread is archived (by the user or
  `auto_archive.rs`) or deleted; on Delete now. A file that's gone marks its request
  `Deleted`. Files the index doesn't know are deleted by the sweep too.
- A server update (`agentz-server update`) leaves the files and index where they are; the new
  server reads the index. A request still pending at handoff: check how waiting tool calls
  cross a handoff today (`hand_off.rs`; the bridge reconnects, `mcp_bridge.rs` 85–96). If they
  don't, close pending requests as `Cancelled` before handing off, which tells the agent to ask
  again.
- On Linux and macOS alike; Windows' server isn't a target here.

## 5. The app

- `crates/app/src/secret_card.rs` (new), beside `elicitation_card.rs`: the card of 1A. Its
  frame comes from the elicitation card (header with the lock, body, footer); the body is the
  reason, `Open {host}` (3A: http(s) only, the address shown under it), and per value a
  `TextInput::masked()` (4A) with the eye from `agent_login/steps.rs`
  (`login-reveal-key`'s Show/Hide); `secret: false` fields are plain. Save securely sits beside
  one field, in the footer for several. Footer: the shield and t3code's note, "Kept out of
  chat, in a private file only this thread's commands can read, for 24 hours" ("private
  files" with fields), and Decline.
- Saving reads the inputs, clears them at once (as `agent_login::stop_entering` does, "keys
  and headers are secrets"), sends `AnswerSecretRequest` over the thread's own `ServerClient`
  (`thread_entity.rs` `request()`), and puts nothing back on failure but the message (t3code
  restores the values in a browser; agentZ's inputs are its own, so the user pastes again).
- The tool's row hides while the card shows, as a question's does, and once answered shows
  "Asked for {label}" with "Saved · kept until {time}" and Delete now on hover (5B),
  "Declined", "Request ended", "No answer in time", "Deleted".
- `agent_view/conversation.rs` places the cards after permissions and elicitations.
- Subthreads (12B): `AgentView::sync_blocked_subthreads` (`agent_view/subthreads.rs`) also
  follows subthreads with a pending secret request, and `render_subthread_permissions`'s
  neighbor draws their cards headed "{subthread} asks". Answering one sends the request over
  the subthread's machine's client (`Machines::working_thread`). `ThreadStatus` makes Awaiting
  Input subthread-aware for secret requests (`project_store.rs` `thread_status` checks only
  the thread itself for input today), and the server sets it with a subthread-aware setter
  as `is_thread_or_subthread_blocked` does.
- The web app renders the same card from the same code (10A); `text_input` already builds
  for wasm. Nothing to add, but test it there once.
- Typing in the card never goes to the composer: the composer's focus redirect skips it.

## 6. If 6B (references) is picked

`delivery: "secretRef"` keeps the value in the server's memory (not disk: a reference spent by
agentZ's own tools within the turn needn't survive a restart) under `secret-ref:<32 hex>`,
for 24 hours, one use, usable only by the asking thread (t3code: "A `secretRef` can only be
used from the thread that asked for it."). `agentz_command_run` and `agentz_terminal_start`
get `env: {NAME: string | {secretRef, prefix?}}`; the server resolves and spends the ref as it
starts the process. Spending deletes the value first and hands it over only if that worked
(t3code's `consume`). A handoff carries unspent refs to the new server in its state, or drops
them (the agent asks again).

## 7. `value` (topic 7A)

`request_secret` with `value` and no `fields` writes the file and returns at once, no card,
keyed by `clientRequestId` so a retry returns the same file. agentZ keeps every tool call's
input (`raw_input`), so the server tells `agent_thread` to hide it: when a tool call's title or
`rawInput` names `request_secret` (Claude reports `mcp__agentz__request_secret`; others their
own forms, matched in `tool_calls.rs`' `OwnTool` lookup), `value` in its input is replaced by
`"(hidden)"` before the entry is stored or sent. The agent's own session files keep what it
sent; agentZ can't change those (said on the card's topic).

## 8. What else must never carry the value

- `server.log`: tool calls aren't logged today; keep it so, and don't add the request to
  any log line. Test: run every flow with a known value and search the log.
- `agentz_thread_read`, handoffs, thread mentions, Markdown export: they read the
  transcript, which never has it.
- `agentz_pending_request`: never lists secret requests (section 3).
- Errors: section 3.
- Crash reports, if any are added later: the value lives in one `SecretValue`, zeroized on drop.

## 9. Agents without MCP, and scripts: `agentz-server call`

`agentz-server call request_secret '{"label": …, "reason": …}'` from an agent's shell runs as
`ToolCaller::Thread(AGENTZ_THREAD_ID)` and shows the card in that thread; the CLI waits for
the answer on the socket like any waiting call, and prints the result JSON. The turn check is
skipped for the CLI caller (its agent is mid-turn, but agentZ may not see a tool call for it).
A plain directory caller (no `AGENTZ_THREAD_ID`, no `--thread`) is refused (section 1). The
socket's `0600` is the only credential, as for every `call` (`main.rs`); a local process of
the same user could already read the files, so this adds nothing new to trust.

Today agents without MCP get no instructions at all (`gives_agentz` false), so they don't
know `call` exists. `instructions-audit.md` proposes a short block for them; until then this
path serves scripts and agents told about it.

## 10. Instructions

One bullet in `prompt_instructions` (`orchestration_instructions.rs`), after the
background-wait bullet, adapted from t3code's (its sudo recipe was tested in three eval cases):

> - A login, token, PIN, pairing code or sudo password only the user can give: call
>   `request_secret`, not a chat ask or a handoff. Not for access you have. Sudo: if
>   `sudo -n <cmd>` needs a password, run `sudo -S -p '' <cmd> < "$file"` with the file it
>   returns; the password takes stdin, so give other input as a file argument.

and in `mcp_instructions`: "request_secret asks the user for a secret in a private card and
returns a file only your commands read." `delegate_task`'s description gains "No secrets in
`task`: pass a file from request_secret." (t3code's "No secrets in `task`."). The audit lists
the rest.

## 11. Tests (never a real agent)

**The mock** (`crates/agent_thread/test_support/mock_agent.py`): a prompt
`secret <json>` sends a `tool_call` session update titled `mcp__agentz__request_secret` with
the JSON as `rawInput` (as Claude Agent reports an MCP call), calls the tool as `mcp <tool>
<json>` does (bridge or MCP-over-ACP), sends a `tool_call_update` with the result as content,
and replies "Secret: <status>". When saved, it reads each file and replies with its length
and SHA-256 ("Secret: saved, 40 characters, sha256 9f2c…"), never the value, so tests check
delivery without the value reaching the transcript through the mock. `secret-cancel <json>`
cancels the call as soon as it's sent, as `mcp-cancel` does. Document both in its docstring
and `AGENTS.md`'s list.

Because the mock's tool call blocks until the answer, server tests answer from the test's own
client connection (`Request::AnswerSecretRequest`), as a user would from the app.

**Server** (`crates/agentz_server/src/tests/secret_requests.rs`, new, and
`tests/agent_control.rs`):

1. `secret {"label": …}` → the thread's state has a pending request with label, reason, url;
   the thread is `waiting_for_input` in `agentz_thread_list`; `agentz_pending_request list`
   doesn't list it.
2. Save → the mock replies with the right length and hash; the file is `0600`, its folder
   `0700`; the tool result has `file` and no value.
3. The value appears nowhere: search `transcripts/<id>.json`, every `Event` sent to every
   client after the save (serialized), `server.log`, `agentz_thread_read` with
   `view: activity`, and an error from answering twice.
4. Decline, timeout (`timeoutMs: 1000` with the test clock), stop the turn, `secret-cancel`
   → each status and its exact note; the card closes as each says.
5. `fields` → `files` by name, one card, the `secret: false` field marked plain.
6. `value` → no card, a file, the transcript's `raw_input` has `"value": "(hidden)"`.
7. `clientRequestId` retried → the same file, one card.
8. Lifetime: the sweep deletes a file whose `saved_at` is 24 h old (an injected clock);
   archiving and deleting the thread delete its files; `DeleteSecretFiles` deletes and marks
   `Deleted`.
9. A subthread (`delegate_task` with task `secret {…}`) → the parent shows awaiting input;
   answering over the parent's connection reaches the subthread; the parent's agent gets no
   question notice.
10. CLI: `agentz-server call request_secret` with `AGENTZ_THREAD_ID` shows the card and
    prints the result once answered; without a thread it's refused (`tests/agent_control.rs`'s
    CLI test, or `tests/binary.rs` on a scratch data folder).
11. `SecretValue`'s `Debug` prints `(hidden)` (unit test in `agentz_protocol`).
12. A server update with a saved file (`tests/binary.rs`' handoff test): the file and index
    survive; a pending request behaves as section 4 decides.

**App** (headless GPUI tests, `crates/app/src/secret_card/tests.rs`): the card renders with a
masked input (`is_masked`), the eye shows and hides it, Save sends `AnswerSecretRequest` and
empties the field, Decline sends `Decline`, the answered row shows each status and Delete now,
a subthread's request shows in its parent, and the composer doesn't take keys typed in the
card.

## 12. Docs

`docs/architecture.md`: a "Secret requests" feature section (modules, data files, the rule,
t3code as the source), `secrets/` in the data table, `request_secret` in Agent control's tool
list, and Awaiting Input counting secret requests. `AGENTS.md`: the mock's new prompts.

## 13. Not decided here, or unverified

- Each agent's MCP tool timeout (section 2). Read their adapters' code; don't prompt them.
- How waiting tool calls cross a server handoff (section 4).
- Whether Claude Agent reports `rawInput` for MCP tool calls before or after it runs them
  (the hiding of `value` must happen on the first update that carries it).
- t3code's eval runner fakes the card (`saved` at once) and doesn't model cancel or timeout;
  its cases tell how agents misuse the tool, not how the card behaves.
