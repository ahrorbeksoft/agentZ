# Testing agentZ

What `AGENTS.md`'s Testing section has no room for: Codex reads only the first 32 KB of a
project's instructions. The rules are there; this is how the mock agent and the tests that use it
work.

## Adding the mock agent

Agents run from a fixed command go in `agents/custom.json` in the data directory and show as
installed: `{"mock": {"name": "Mock", "command": {"path": "/usr/bin/python3", "args":
["…/mock_agent.py"], "env": {}}}}`. agentZ runs an agent only on accounts it keeps, so give
it accounts, `"accounts": {"home_variables": {"MOCK_HOME": ""}, "login_variables":
["MOCK_API_KEY"]}` (and `"skills_folders": [".mock/skills"]` there for agentZ's skills to be
linked into them; `"outside_skills_folders"` names folders outside its home the agent also
reads — scanned for Import from Agents, but agentZ never links into them, like
`~/.agents/skills`; and `"commands_folders": [".mock/commands"]` for the commands Import
from Agents offers), then add one in Settings ›
Agents › Mock, or write it to
`agents/accounts.json` (`{"mock": {"accounts": [{"id": 1}], "last_id": 1}}`).

## The tests

- **Unit and integration:** `agent_thread` tests drive the real mock agent process (login, logout,
  reload, defaults, history replay). Extend the mock when you need a protocol feature; it speaks
  JSON-RPC over stdio in a few lines of Python. Its prompts `permission`, `mcp` (or
  `mcp <tool> <json>`), `slow`, `demo`, `form`, `write <path> <text>`, `delete <path>`,
  `tool-call <json>` (tool calls as given, as any agent would send them) and
  `big-tool-calls <count> <bytes>` (that many finished commands, each printing that much, for
  a long thread) script different
  turns (see its docstring), `stream <chunks> [ms] [reads]` streams a long reply with file
  reads through it, its words and files taken from the session folder's (Markdown for the
  words) so turns differ as real ones do, `command-stream [chunks] [permission] [gated]` streams
  a command's output as Claude Agent does, then a reply, each in that many quick chunks (and
  asks for permission at the end; `gated` holds the command at a tenth and at half its chunks
  until `stream-gate-1` and `stream-gate-2` files are in the session folder, so a test acts
  while it surely runs), and `network-error` fails its first turn as a lost connection
  does, `crash`, with `MOCK_CRASH_FILE` (a path with no file yet), exits in the middle of its
  first reply, `refuse` and `max-tokens` end a turn refused or at the output limit, and
  `running` leaves a command running until the turn is stopped (`ignore-cancel` does too, but ignores the stop
  and answers only with the next prompt; `hang` does so sending nothing at all). `make-skill <name>`
  writes a `SKILL.md` for a skill of that name in `.mock/skills` in `MOCK_HOME`, as an agent
  leaving a skill it made there does, and replies "Made the skill <name>". `relogin` has its login
  run out mid-turn and opens a login page with `xdg-open`, as `agy acp` does. `question` and
  `questions` ask as Claude Agent's AskUserQuestion does, `plan` asks to approve a plan (and
  leaves plan mode once approved), `run-tests` asks to run a command, and `page` asks to open
  a page. `notice` sends ACP notices, `suggest [text]` predicts the next prompt once its turn
  ends (for a client that takes prompt suggestions; the next prompt withdraws it), and `/compact` compacts the context with a summary
  (`compact-fail` fails to), and `idle-compact` compacts by itself half a second after its
  turn on v2, as Claude Agent does before its prompt cache expires (`idle-compact fail`
  fails to). `settings` names the model and effort the turn runs on, and
  with `MOCK_SLOW_MODEL` it answers a model change late, as Claude Agent does
  (`MOCK_KEEPS_MODEL`, a file, declines each one, keeping its own model, and notes it there). With
  `MOCK_MODELS_FILE` (a JSON file of a `model` select's options — the array itself,
  `{"options", "efforts", "speeds"}` prefix maps of each model's Thinking and Speed
  choices, or a recorded `session/new`; `test_support/devin_models.json` is Devin's list,
  trimmed, and `mock_models.py` reads the file) it offers those models with their Thinking
  and Speed rows, and a model switch resets Thinking to the effort the value (or a fusion
  value's lead) ends in, as Devin's does. With
  `MOCK_AGENT_VERSION` its `agentInfo` names that version. For account sync,
  `MOCK_OAUTH_TOKEN` logs it in as Claude's long-lived token does, with no email or plan in
  `--usage`; `--setup-token` prints a `mock-oat01-` token as `claude setup-token` does
  (`MOCK_SETUP_TOKEN_FAILS` fails it); and `cli app-server` answers as Codex's app-server,
  where `account/read` with `refreshToken: true` renews `auth.json` in its home and notes it
  in `renewals` (`MOCK_RENEW_FAILS` fails it). `background-task [seconds]` leaves a command running
  as Claude Agent does, then goes on with no prompt once it ends (reported as running, then
  `idle`, on v2, where its tool call runs until the command ends, every `idle` lists the
  command in `background`, and `tool_call/cancel` stops it; the command is `sleep`, a timer,
  or with `server`, `npm run dev`; `background-task 4 limit` uses the account's limit up as
  its turn ends, the command still running). `workflow [seconds] [delay]` runs a workflow of three agents (`mock_workflow.py`), the first
  starting `delay` seconds after the launch, which it writes
  down in its home as Claude Code does. `leave-running <command>` leaves a real one
  running in a session of its own, as Claude Code runs commands, naming only its process id
  ("Left running: 4242."). `subagents [seconds]` runs two subagents at once in ACP's subagent sessions, as
  Claude Agent does (`subagents permission` has the first ask for permission, and
  `subagents resume` then sends the first more work; `subagent-stop` runs one there that
  searches until it's stopped).
  A prompt agentZ wrapped in its instructions runs as the request inside, and
  `instructions` names, for each prompt so far, whether it brought them and which rule for
  subagents they gave, the `project:<file>` a project instructions file was told and each
  `off:<skill>` a project kept off (`mcp-instructions` asks the MCP server on its ACP
  connection). `instructions-file` replies with what `.mock/AGENTS.md` in MOCK_HOME says, as
  an agent whose instructions file agentZ writes reads it.
  It answers ACP's `auth/status` and reports logins with `auth/status_update`.
  With `MOCK_LOGIN_FILE` in its env it needs a login, and
  offers every kind: plain, terminal, browser (a page to open), API key and gateway; with
  `MOCK_BROWSER_OPEN` too, a browser login that runs `xdg-open` and waits on a `127.0.0.1`
  callback, as Devin's and Codex's do (`tests/browser.rs` drives it as on an SSH machine), and
  with `MOCK_SESSION_LOGS_IN` as well, its `session/new` starts that login on its own while
  it's logged out, as Antigravity's does. It
  names context embedded in a prompt in its echo ("Echo: next [with agentz://handoff]"). With
  `MOCK_SESSIONS_FILE` (a JSON array of ACP session infos, each with an optional `history` to
  replay) it answers `session/list`, two sessions a page, and loads them, for thread import.
  With `MOCK_FORK` it forks sessions (`session/fork`; `fail` fails them), and `recall` names
  the messages the fork's source had ("Remembered: hello"), from the history path, and the
  user's messages a handoff in its prompt told it (as an edited message's brings). With
  `MOCK_RESUME` it resumes sessions (`session/resume`, no replay; `fail` fails them). With
  `MOCK_DELETED_FILE` it deletes sessions (`session/delete`), noting each there and dropping
  it from `MOCK_SESSIONS_FILE`'s ("Resource not found" for one deleted already), and names its
  new sessions `session-<pid>`. With
  `MOCK_ACP_V2` it speaks ACP v2 to a client that asks for it, as Claude Agent's v2 surface
  does, reporting its state before it answers `session/new` or `session/resume` (`reject`
  refuses v2 with `-32022`, as an agent of v1 only does, `invalid` calls the request's params
  invalid, as an older one may, and `mislabeled` answers v2 with v1's
  answer labeled version 2, as Antigravity 1.5.2 does). With `MOCK_ANTIGRAVITY` (a version) it reports itself as
  `agy acp`, with its four modes, refusing `yolo`; its `mode` prompt names its mode,
  `interaction` asks an Antigravity question, and from 1.5.0 a prompt sent while `running`
  runs steers the turn as `agy acp` does. Its
  `mcp-servers` prompt names the MCP servers its session got ("MCP servers: github,
  linear (http)"), and with `MOCK_MCP_HTTP` it announces that it takes HTTP ones.
  `mcp-show <name>` answers the session's whole `mcpServers` entry for a server as JSON,
  `mcp-http <name> [tool] [json]` calls a tool on its `http` server of that name over
  MCP's streamable HTTP (the OAuth sign-in tests' relay at `/mcp/up/`), and
  `mcp-stdio <name> [tool] [json]` does the same by spawning its `command` server — the
  `mcp-bridge --server <name>` stdio copy of a routed remote, which POSTs each stdin
  JSON-RPC line to the session's route (`AGENTZ_MCP_PORT`, `AGENTZ_MCP_TOKEN`) and
  answers its SSE `data:` payloads or JSON back as lines. With
  `MOCK_MCP_ACP` it takes MCP servers on its ACP connection (MCP-over-ACP), and its `mcp`
  prompts call agentZ's tools there with `mcp/message`; `mcp-cancel <tool> <json>` cancels
  the call as soon as it's sent ("MCP: error -32800"), and `mcp-progress <tool> <json>` counts
  how often the call said it was still at work ("MCP: progress 4"). `secret <json>` calls
  `agentz_secret_request` that way, reported as Claude Agent reports an MCP call, and answers
  "Secret: <status>", once saved with each file's length and SHA-256, never the value, as it
  answers the message agentZ sends for a card answered after its call; `secret-cancel <json>`
  cancels the call as soon as it's sent, or through the bridge once a `give-up` file is in the
  session folder, going on with its turn until an `end-turn` one is.
  For accounts, `MOCK_HOME` is its home (the login is then `login` there) and `MOCK_API_KEY`
  logs it in (unless it's `refused`), as does its `mock-env-key` login in a home, which reads
  that variable as a key login does; the server tests' mock is described with
  all three, so it can have accounts. Run with `--status`, it prints `{"logged_in": …}` as
  agents' status commands do, and with `MOCK_OPENS_LOGGED_OUT` its sessions open while it's
  logged out, as Claude Agent's do, and their prompts ask for the login. Run with `--usage`, it prints a read of its account
  (email, plan, a 5-hour window that each reply in the home fills by 10%); once it's full,
  prompts fail with "Usage limit reached" until it resets (`resets_at` in the home sets
  when, in seconds since the epoch), and a `windows` file there (a JSON array of `label`,
  `used_percent`, `resets_in` and `length`, in seconds) replaces that window with those, for
  several windows at different paces. A `usage_fails` file there makes `--usage` fail, as a
  read does when the vendor doesn't answer. An `email` file there gives its login that email in place
  of mock@example.com, and a session recorded with a history path (its argument) then loads
  only for the login that prompted it, as agents keep sessions per account. A `limit_resets` file (a
  count) gives it Codex's limit resets, which `--usage` with `AGENTZ_LIMIT_RESET_ATTEMPT`
  uses, answering with Codex's outcome. A `models` list in
  `.mock/settings.json` in its home limits the models it offers, as a plan can. With
  `MOCK_HISTORY` too, each reply appends a line of Claude Code's transcript format to
  `projects/<folder>/<session>.jsonl` in its home, for Stats (`tests/usage_stats.rs`, whose
  mock names that history in its description and its own home as a temporary folder).
  For a Network exit, its `proxy` prompt names the proxy variables it was started with
  ("Proxy: <HTTPS_PROXY> <HTTP_PROXY> <https_proxy> <http_proxy>", `none` for each unset),
  `connect <host>` CONNECTs to the host's port 443 through `HTTPS_PROXY` with its credentials,
  trying again every 0.2 seconds until the proxy answers 200 or the turn is stopped, as an
  agent does whose requests fail, and its `--status`, `--usage` and `--login` runs each note
  `<run> <HTTPS_PROXY>` in a `proxies` file in its home (`tests/https_exit.rs`).
- **The web app over a slow path:** `tooling/web-latency.sh` (Linux, unprivileged) runs the
  ignored `agentz_server` test `web_latency`: the real server with the mock and a long
  thread, a browser's WebSocket through a proxy that delays it (300 ms round trip, 2 Mbit/s),
  then under `tc netem` in a network namespace for TCP's own costs. It prints each phase's
  time, round trips, and bytes raw and compressed, reopening a thread from its copy and
  reconnecting after a turn ran meanwhile included (`tests/web_latency/resume.rs`).
- **Server:** `agentz_server` tests run the server in-process over in-memory streams with the
  mock agent as a custom agent, with an account (`AccountId(1)`, in `accounts/mock/1/` of the
  test's data directory, where `MOCK_HOME` points) unless the test wrote its own
  `agents/accounts.json` (`give_the_mock_an_account`); `tests/binary.rs` runs the real
  binary against a temporary data directory. The mock loads sessions only with a history
  path (its argument): a test that restarts the server and expects a thread's session to
  load gives it one, or the thread's next message fails as Lost History (`tests::restarts`). `agentz_client` tests reattach to a turn in
  progress.
- **Agent control:** `agentz_server` tests call the tools as a thread (`Request::CallTool`) for
  their behavior and policy; `tests/agent_control.rs` has the mock agent call them through the
  real `mcp-bridge`, and runs `call` as a thread's shell would, and
  `agents_call_tools_on_their_acp_connection` has it call them on its ACP connection. The
  mock's `cli` prompt runs `agentz-server call` with the credential its session's environment
  holds (`AGENTZ_TOOL_TOKEN`, which is never printed).
  Delegated tasks run the mock agent too, so a task's prompt is a mock script (`hello`,
  `slow`, `permission`).
