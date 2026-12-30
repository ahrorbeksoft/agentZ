# agentZ

A native app for macOS and Linux for working with coding agents over the [Agent Client Protocol](https://agentclientprotocol.com)
(ACP): install agents from the ACP Registry, open threads with them across several projects and
machines, in their own worktrees or pastures, alongside real terminals. A background server on
each machine keeps the agents running. It is built on GPUI, Zed's UI framework.

This file is for any agent continuing the work. Read it before changing anything.

## Where the design comes from

- **Zed** (`references/zed`, a read-only clone, gitignored) is the source for the `ui`
  components, themes, and the agent thread UI (`crates/agent_ui` there). Agent behavior should
  match Zed's: read Zed's code first and copy its behavior and wording.
  Settings' descriptions are the exception: they have one plain voice of their own (the rule
  is over `render_row_description` in `settings_page/rows.rs`).
- **GPUI** (`references/gpui`, a read-only clone of `zed-industries/gpui`, gitignored,
  Apache-2.0) is where GPUI lives now: it moved out of Zed into its own repository, and Zed
  depends on it by git revision (`gpui = { git = …, rev = … }` in Zed's `Cargo.toml`), so
  `references/zed` no longer has `gpui`, its platform crates or `sum_tree`. Port GPUI fixes
  from there. Its crates are renamed against the copies in `crates/` (`gpui_platform_macos`
  for `gpui_macos`, and likewise `_apple`, `_linux`, `_ios`, `_web` and `_windows`;
  `gpui_renderer_wgpu` and `gpui_renderer_d3d11` for `gpui_wgpu` and `gpui_d3d11`; a new
  `gpui_scheduler`), so find a change by its file, not its crate path.
- **t3code** (`references/t3code`, a read-only clone, gitignored) is the model for the sidebar,
  thread cards, details popover, settings layout and search. Archiving replaces t3code's
  "settle".
- **herdr** (`references/herdr`, a read-only clone, gitignored, Apache-2.0) is the model for
  background servers, attention states, split panes and SSH machines.
- **Ovoz** (`~/projects/dictation`, the user's standalone dictation app, read-only from here)
  is where dictation's speech crates and recording helper come from; agentZ's dictation is its
  own, in the composer only (`design/dictation-2`). **Dictator** (`references/dictator`, a
  read-only clone of `TelegramMessenger/Dictator`, gitignored, MIT) is the model for its
  microphone handling.
- **Telegram Android** (github.com/DrKLO/Telegram 13.4.6, not cloned; its `DictationRecognizer`
  and `DictationModels`) is the model for dictation's speech recognition with Telegram's
  tinyasr and tinylid, which are vendored unmodified in `crates/tinyasr`, tinylid a module of it
  (GPL-3.0-or-later, models included): which pack and languages a dictation starts in, when
  tinylid moves it, the stop's verdict, and the packs offered.
- **cow** (`references/cow`, a read-only clone, gitignored, MIT) is the model for copy-on-write
  workspaces, which cow calls pastures (instant APFS copies of a project for each thread).
- **OpenUsage** (`references/openusage`, a read-only clone of `robinebers/openusage`,
  gitignored, MIT) is the model for reading an account's usage from the vendor's API with the
  agent's stored login: which requests, sent as it sends them.
- **Don't invent extras.** Build what was asked, the way Zed or t3code does it. If neither has
  it, keep it minimal and say what you chose.

agentZ is a *lean port*, not a fork. The Zed and GPUI crates it needs (gpui, ui, theme,
markdown, rope, …) are copied into `crates/` at the same relative paths as in Zed before GPUI
moved out, and Zed's `Cargo.lock` is reused. Never path-depend on `references/`. To port
something from Zed or GPUI, read it there and rewrite it here without pulling in its dependency
closure (Zed's `agent_ui` alone needs ~155 crates).

## Layout

[`docs/architecture.md`](docs/architecture.md) maps the whole app: the architecture, agentZ's
own crates (everything else in `crates/` is copied from Zed), the data files, and every feature
with the modules it lives in and the reference it was taken from. Read the feature's section
before changing it, and keep the document current when you add or change a feature.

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

## Build, run, test

- **Build:** `cargo build` builds the app and `agentz-server`. The app looks for the server next
  to its own executable (or at `AGENTZ_SERVER_BIN`) and starts it if nothing listens on
  `server.sock`. This machine has no full Xcode, so Metal shaders compile at runtime (the
  `runtime_shaders` feature, on by default in `crates/app`).
- **Run:**
  ```sh
  pkill -f "target/debug/agentz$"
  # Only after changing the server: hands its terminals and agents to the new binary.
  ./target/debug/agentz-server update
  python3 -c 'import os, subprocess; env = {k: v for k, v in os.environ.items() if not k.startswith(("CLAUDE", "FACTORY_", "AGENTZ_")) and k != "AI_AGENT"}; subprocess.Popen(["./target/debug/agentz"], env=env, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, start_new_session=True)'
  ```
  Relaunch a development build this way to try a change. Your own session's variables
  (`CLAUDECODE`, `CLAUDE_CODE_*`, Droid's `FACTORY_*`, agentZ's `AGENTZ_*`, …) must not reach
  it: the server it starts passes them to every terminal, and a `claude` run there then thinks
  it's your child session. A plain `open` of the app passes them on too. A plain `nohup … & disown` can be
  killed along with the shell that started it; `start_new_session` avoids that. The server keeps
  running when the app quits, and logs to `logs/server.log` in the data directory.
  `agentz-server update` does what Settings › Machines' Update Server does: the running
  server hands its terminals and agents, turns in progress included, to the binary installed
  at its own path now, and exits (`update --latest [version]` has it download that GitHub
  release's server over its binary first, checked against `SHA256SUMS`; tests point
  `AGENTZ_RELEASES_URL` at a fake release, `releases::test_support`, never at GitHub). It
  prints the outcome; when handing off fails, the old server keeps running and it exits with
  the reason (`--stop-running-turns` stops turns that can't be handed over, which it names). `agentz-server stop` ends the server, its terminals and every
  turn in progress; use it only when a full stop is really wanted. With the boot service
  installed (Settings › General › Keep running, or `agentz-server service install`), `start`
  and `stop` go through it, and its launcher follows `update`'s handoff. `agentz-server
  status` shows whether the server runs, what runs in it, the service and the log, without
  starting anything. Never install the boot service on this Mac or in a machine's real data
  directory to try something, which replaces the user's: try the launcher with `service run`
  on a scratch `AGENTZ_DATA_DIR`, as `tests/binary.rs` does. `agentz-server pair` prints a
  code, link and QR code for a device to pair with over the network and waits for it;
  `agentz-server devices` lists the paired devices and `devices revoke <name>` removes one
  (Network access in `docs/architecture.md`). Don't turn network access on in the user's
  data directory to try them: use a scratch one, with `{"port": 0}` in its
  `network/settings.json`, as `tests/binary.rs` does. The server runs the `tailscale` CLI for
  Tailscale (`AGENTZ_TAILSCALE`, empty for none): tests give it a fake script
  (`tests/network/tailscale.rs`) or none (`tests/binary.rs`), never the real one, and never
  run `tailscale serve` or change Tailscale's settings on this Mac.
- **The user's own app is `/Applications/agentZ.app`**, and its server is the one your session
  runs on. **Never replace it, relaunch it or hand off its server unless the user asks you
  to** (the user's word of December 21, 2026), releases included: they update it themselves
  from the published release. A bundle built here has no `AGENTZ_RELEASE_TAG`, so once it's
  in `/Applications` the app stops updating itself ("This is a local build"), which is how
  0.7.6 was kept from them. When they do ask, `tooling/bundle-mac.sh` (about a minute for a
  change), then swap the bundle in and relaunch it the same way:
  ```sh
  tmp=$(mktemp -d /tmp/az-install.XXXX)
  ditto target/bundle/agentZ.app "$tmp/agentZ.app"
  mv /Applications/agentZ.app "$tmp/previous.app" && mv "$tmp/agentZ.app" /Applications/agentZ.app
  pkill -f "^/Applications/agentZ.app/Contents/MacOS/agentz$"
  # Only if the server changed (compare `shasum` of the two `agentz-server`s first).
  /Applications/agentZ.app/Contents/MacOS/agentz-server update
  python3 -c '…same as above…' # with "/Applications/agentZ.app/Contents/MacOS/agentz"
  ```
  Its running server keeps the old binary until it hands off, and handing off keeps every
  turn in progress, this session's too. A published app there also updates itself from
  GitHub's releases (Releases and installing in `docs/architecture.md`); a development build
  (`target/debug`) only checks and shows a release, so it never replaces a checkout. If `update` fails, the old server keeps running: tell
  the user why, and leave a restart (`agentz-server stop`, which ends every turn) to them.
- **Check:**
  ```sh
  cargo fmt --all
  cargo clippy -p app -p agent_thread -p projects -p registry -p releases -p text_input \
    -p agentz_protocol -p agentz_server -p agentz_client -p child_process --all-targets
  cargo test -p app -p agent_thread -p projects -p registry -p releases -p agentz_protocol \
    -p agentz_server -p agentz_client -p child_process -p code_highlight -p gpui_web -p icons \
    -p mermaid_render -p mermaid_svg -p search_folding -p speech -p text_input
  ```
  `cargo clippy --workspace` fails on a gpui example that needs an unported crate; that's
  expected.
- **GPUI tests** need `--features gpui_platform/runtime_shaders` (see Testing below).
- **Linux:** this Mac can't build or run the Linux app, so it's built and checked on the user's
  SSH machine `devbox1` (Ubuntu, with Rust and GUI build packages installed for it), in its
  clone at `/root/projects/agentZ`: pull what's pushed, or copy uncommitted changes over it
  (`git ls-files` with `rsync`), and `cargo build -p app` there. Run the app with
  its own `AGENTZ_DATA_DIR` (never `~/.agentz`: that machine's real server keeps its data
  there). To see it, run it under `Xvfb :99` (drive it with `xdotool`, capture with `import
  -window root`) or, for the window frame agentZ draws itself, under headless sway
  (`WLR_BACKENDS=headless WLR_RENDERER=pixman sway`, capture with `grim`). Cap a release build's
  memory (`systemd-run --user --scope -p MemoryMax=5500M`): that machine has 7 GB and the user's
  agents. Code behind `cfg(not(target_os = "macos"))` only compiles there.
- **Disk:** keep `target` for fast incremental builds (the user's word of December 8, 2026:
  "we have plenty space … i want faster builds"). Check `df -h ~` before long build sessions,
  and run `cargo clean --profile dev` only when about 20 GB or less is free, never just
  because `target` is big. It's safe (a running app or server keeps working), and a full
  `cargo build` then takes about 2 minutes.
- **proton-cloud's disk is 48 GB.** The user's agentZ machine `proton-cloud` (SSH host `proton`,
  Ubuntu x86_64) works in its clone at `~/projects/agentZ`. Its `target/debug` grew to 37 GB
  there and filled the disk, and every agent on that machine then failed ("ENOSPC: no space left
  on device"). On it, check `df -h ~` and `du -sh target` before each build, and run
  `cargo clean --profile dev` whenever `target` is over 15 GB or less than 15 GB is free.

## Rules from the user

- **Never send prompts to the user's real agents** (Claude, Codex, Devin, OpenCode, …). That
  spends their usage. Test with `crates/agent_thread/test_support/mock_agent.py`. Starting an agent
  or sending `initialize` is fine. Logging the user out of a real agent is not.
- **Never steal focus or the mouse.** Don't bring windows to the front while the user is working.
  See Testing for how to take screenshots.
- **Speed before size.** Never make the app or its server slower to make a download smaller
  (the user's word of October 22, 2026): no `opt-level = "s"` or `"z"`, nor anything else
  that trades speed for bytes. Stripping symbols and LTO are fine.
- **No backwards compatibility.** The user updates the app and every machine's server together.
  Change the protocol, requests, state files and settings freely: no fallbacks for older servers
  or apps, no old fields kept. What's in the user's data directory is changed as t3code does (the
  user's word of December 30, 2026): a numbered step in `agentz_server/src/migrations.rs` rewrites
  it once as the server starts, and the rest of the code knows only the new form. A field that's
  only added needs no step: it gets `#[serde(default)]`, so an old file still loads.
- **Every login is agentZ's.** agentZ never runs an agent on its own login, the one its CLI
  shares, nor an agent it can't keep accounts for (the user's word of December 8, 2026):
  threads from before on an agent's own login are kept to read (Accounts in
  `docs/architecture.md`). Don't bring back an External account or a way around it. One-shot
  CLI runs that aren't agents in threads (thread titles, dictation clean-up) are the exception:
  they keep using each CLI's own login, never an agentZ account (the user's word of December
  16, 2026).
- **ACP v2 comes first.** agentZ asks every agent for v2, with no switch, and speaks v1 with
  those that don't know it yet (the user's word of December 30, 2026, in place of the
  Experimental switch since October 23). The SDK speaks v1, and `agent_thread/src/acp_v2.rs`
  rewrites the messages for an agent that answers v2 (ACP v2 in `docs/architecture.md`).
- **UI changes start on the design board.** Before changing the UI, give the user designs to
  pick from: a round on the local design board (`design/README.md`), with the current state
  screenshotted beside them. A round's `design/<round>/decisions.md` is the spec: build what
  was picked, with the user's comments, and nothing more. The Workspaces round
  (`design/workspaces/`) is decided; `progress.md` there tracks what's built and what's next.
- **Commit after each finished change** with a clear, imperative message that explains why, and
  push it (`git push origin main`) right after.
- Answer briefly and plainly. Say what you couldn't verify.

## Code conventions

From Zed's guidelines, which this code follows:

- Prefer correctness and clarity. No `unwrap()`. Propagate errors with `?`, log with `.log_err()`,
  and never discard them silently with `let _ =`.
- Comments explain *why*, not what. Full words in names. No `mod.rs` files.
- Use variable shadowing to scope clones into closures and async blocks.
- GPUI: use the inner `cx` inside `update` closures. Never update an entity while it's being
  updated. Store, detach or await every `Task`. Call `cx.notify()` when render output changes.
- Match the surrounding code's style.
- **Keep files small, split by feature** (the user's word of December 8, 2026: no files with
  thousands of lines). Put new code in the module of its feature, or a new one beside it, and
  aim for files of 300 to 1,000 lines, never over about 1,200, tests included. A file that
  grows past that gets split into feature submodules (`foo.rs` with `foo/bar.rs`; a crate
  root gets them beside it), with a `//!` comment saying what each holds. An `impl` block in
  a child module reaches its type's private fields, so a type's methods can be split by
  feature too; keep what siblings call `pub(super)`, and tests in `tests.rs` or `tests/`.

## Testing

- **What to keep:** `docs/good-tests.md` lists the tests that caught a real mistake; don't
  delete or weaken one. A new test must be able to fail for a mistake in our own code: none for
  what the types prove, a dependency's behavior, a removed feature staying gone, or what
  another test asserts already.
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
- **The app against a scratch server:** set `AGENTZ_DATA_DIR` to a short temporary directory
  (`mktemp -d /tmp/az.XXXX`: `server.sock`'s path must fit in `SUN_LEN`, which the scratchpad's
  doesn't) and put
  the mock agent in its `agents/custom.json`. The app starts a server for that directory. Stop it
  afterwards with `AGENTZ_DATA_DIR=<dir> ./target/debug/agentz-server stop`.
- **UI behavior (hover, layout, focus, timing):** headless GPUI tests in `crates/app`
  (`gpui` with `test-support` is a dev-dependency). `sidebar::view_tests` is the example:
  - `crate::init_for_test` sets up themes and key bindings without the user's settings;
    `ServerClient::new_for_test` is a client that never connects, holding given state (add what
    a test needs), and `machines::init_for_test` makes it the machines' only client. Then
    `cx.add_window_view`.
  - Probe with `.debug_selector(..)` (a no-op outside tests) and `cx.debug_bounds("name")`. Drive
    it with `simulate_click`, `simulate_keystrokes` (which also checks key bindings),
    `simulate_mouse_move` and `executor().advance_clock(..)`.
- **Screenshots without bothering the user:**
  - Temporarily remove `cx.activate(true)`, and set `focus: false` and
    `kind: gpui::WindowKind::PopUp` in `main.rs`, with bounds about 1160×740 in a corner of the
    primary display.
  - Drive the app with temporary code (open settings, select a section), using demo data via
    `AGENTZ_DATA_DIR=<scratch>/data`.
  - Find the window id through `CGWindowListCopyWindowInfo` by the scratch app's pid (not the
    user's app, which may be running too). Don't filter on layer 0, because PopUp windows sit
    higher.
  - Capture with `screencapture -x -o -l <id>`, then restore every patched file.
  - A plain background window never draws, so its screenshot is blank or stale.
  - Without the Screen Recording permission, `screencapture` fails. Render headlessly instead,
    in a temporary ignored test in `crates/app`: `HeadlessAppContext::with_platform` with
    `gpui_apple::AppleTextSystem`, the app's `Assets` and
    `gpui_platform::current_headless_renderer`, then save the frame with `image` (temporary
    dev-dependencies: `gpui_platform` with `test-support`, `gpui_apple` with `font-kit`,
    `image`). A test under `shell/` can open Settings through the app's own code. Revert all
    of it, `Cargo.lock` included.

## Pitfalls already hit

- **A list keeps the heights it measured above the view.** It measures the rows above the view
  ahead of time and keeps that height until a row is drawn, so a row whose height changes later
  (its markdown parses in the background) must be remeasured (`ListState::remeasure_items`), or
  the conversation jumps as it scrolls into view.
- **Group hover:** an absolutely positioned child with `visible_on_hover` works, but test hover
  headlessly before blaming it.
- **Scrollbars** (`vertical_scrollbar_for`) must be attached to a *non-scrolling* wrapper around
  the element that has `.overflow_y_scroll().track_scroll(..)`, as in Zed. Otherwise they scroll
  away with the content.
- **`flex_1` inside an auto-height popover** collapses to zero height. Give the list a `max_h`
  instead.
- **`Callout` ignores `.icon()`** and always draws its severity's icon.
- **GPUI tooltips always follow the cursor.** The sidebar's details popover is a custom anchored,
  deferred element, so it can sit beside the row.
- **Actions need a focused element under the shell.** When the focused element disappears (for
  example the open thread is deleted), `window.dispatch_action` starts at the window's root, above
  `Shell`'s `on_action` handlers, and New Thread and similar actions do nothing. Move focus back to
  the shell whenever a focused view is removed.
- **Lines are `border`, never `border_variant`.** A theme can make `border_variant` darker
  than the panel (One Dark Pro Night Flat, once among agentZ's, had #181a1f on #1f2227), so
  rules and dividers drawn in it show as dark grooves where Zed's visible dividers, in
  `border`, are light. agentZ's own twenty themes don't, but a line has one color.
- **The built-in fallback theme is also called "One Dark".** Compare themes with `Arc::ptr_eq`,
  not by name.
- **Some npm agents ship a native binary as their `bin`** (Factory Droid). `registry::runs_with_node`
  decides whether to run it through `node`.
- **ACP reports an agent's settings only inside a session**, and has no login-status request.
  Opening an agent's Settings panel opens an empty session (no prompt). If it works, the agent is
  logged in, and its settings are learned; "authentication required" means it's logged out. The
  method shown ("Logged in with ChatGPT") is the one last used from agentZ.
- **Agent status comes from ACP and the agent's own commands.** Some agents' sessions open while
  they're logged out (Claude, Devin), so their description (`crates/agentz_server/src/accounts/`)
  names their own status command as the login check. Read a stored login only where nothing else
  gives the quota (`design/accounts/plan.md`, reader kind 7), and never change, refresh or copy
  it: every agent stores its login differently, and many vendors' refresh tokens work once, so
  a refresh by agentZ logs the agent out. The one exception is Antigravity's, which the user
  allowed on December 10, 2026 for Antigravity only (the rule holds for every other agent):
  its reader runs the official `agy usage --json`, as OpenUsage does, on a copy of the agent's
  login file (`antigravity-oauth-token`) in the account's `usage-home`, made before each read
  and removed as the account logs out, as t3code does, so the CLI's renewal never writes the
  login the agent runs on; it runs where `open` does nothing. Google asks that its quota not be
  polled, so it's never read every 5 minutes: only after a login or a turn, at its resets (as
  an app opens, for one passed meanwhile) and on Refresh (`no_usage_polling`; the user's word of
  December 19, 2026, as "Resetting" stayed until the next turn). Don't read an agent's terminal UI for its quota.
  Account sync is the other exception, by the user's spec of December 13, 2026
  (`design/account-sync/spec.md`), for these agents and ways only: Claude's long-lived
  `setup-token` login, which agentZ makes itself; Devin's `credentials.toml`; Codex's
  `auth.json`, renewed only on its source by Codex's own app-server (`account/read` with
  `refreshToken: true`) and sent to other machines with `refresh_token: ""`; and API keys.
  Antigravity's login never leaves its machine (Account sync in `docs/architecture.md`); an
  account there may only exit through another machine's Agent HTTPS exit, a plain CONNECT
  tunnel with TLS end to end to the vendor (never a reverse proxy, a vendor base URL pointed
  at agentZ, or rotating accounts on a 429).
- **MCP sign-ins are agentZ's own, one per machine.** agentZ never reads, copies or renews
  the MCP sign-ins an agent CLI keeps for itself (Claude Code's, Codex's, …). Those agentZ
  makes (`mcp-sign-ins.json`, Settings › MCP Servers) are kept by the machine's server,
  renewed only there, and never sent to another machine (the user's word of December 14,
  2026: each machine signs in by itself), shown, logged, or put in a session's config, a
  transcript or a tool's output. Agents get only the relay's per-session credential. The
  relay talks to the user's own MCP servers with the user's own sign-in, not an agent
  vendor's traffic, so the HTTPS exit's rule against standing in a vendor's TLS doesn't
  apply, and it never carries vendor traffic.
- **Threads from older builds may lack `session_id` or `model`.** They fill in the next time the
  thread is opened.
- **`agentz-server proxy` must not wait for stdin when it exits.** Tokio reads stdin on a
  blocking thread and dropping the runtime waits for it, so the SSH session stayed open after
  the server quit. It ends with `shutdown_background`.
- **A stopped terminal event loop must not keep its PTY.** alacritty's `tty::Pty` registers a
  SIGCHLD handler that writes a byte to a socket its loop reads. Once the loop stops, nothing
  reads it, and on macOS the handler blocks when it's full, freezing every thread that takes a
  SIGCHLD: the whole server. `Terminal::end` drops a stopped loop's PTY at once.
- **An ended terminal must not keep its event loop's sender.** `EventLoopSender` holds the
  loop's poller (an epoll, an eventfd and a timerfd). An agent's terminals stay as long as
  their thread, so a long thread's commands used up the server's 1024 descriptors, and every
  new terminal, agent and usage read then failed with "No file descriptors available".
- **A release build doesn't see a new asset by itself.** rust-embed embeds each file with
  `include_bytes!`, which tracks the files it found but not new ones, so an incremental release
  build kept the older set and a new icon drew nothing. `crates/assets/build.rs` rebuilds the
  crate when anything in `assets/` changes.
- **A running server outlives its binary.** Installing renames the new binary into place, so an
  older server keeps running; it reports the hash beside its executable at start
  (`ServerWelcome::build`), and the app compares it with the installed one.
- **On macOS a pipe can outlive its process.** Without `pipe2`, Rust makes a pipe
  close-on-exec only after creating it, so a process another thread starts meanwhile (an
  agent, a terminal's shell, an `ssh`) inherits its end and holds it open for as long as it
  runs. Waiting for the end of a command's output then hangs long after the command exited (a
  `git rev-parse` reading a task's changes hung, and the task's parent never heard of its
  end), and a command reading its input to the end never sees the end of a pipe we closed.
  Run commands for their output with `child_process` (clippy forbids `output` and
  `wait_with_output`), give a command what it reads to the end with `child_process::input`,
  and end a long-running child's stream with its exit, as the SSH proxy's does.
- **A server started from an account's agent inherits the account's folder.** That agent runs
  with its home variable (Droid's `FACTORY_HOME_OVERRIDE`) set to `accounts/<agent>/<id>/`, and
  one that relaunched the app with `open` passed it to every server after. External threads
  then ran in that account's folder: their sessions didn't load ("Conversation not loaded"),
  and new ones were written there, lost once a clean server took over. The server drops such
  variables as it starts (`agentz_server::inherited_account_variables`).
- **Closing a connection with something unread resets it.** What was just written can be lost
  then: a server refusing an app of another version answered and closed with the app's first
  requests unread, and the app, hearing nothing, showed the machine as offline after an
  update. End the writing, then read until the other side closes (`connection.rs`'
  `hang_up`), and pass on what was read before an error (`proxy.rs`).
- **A child's piped output must be read.** `cloudflared` ran with a `stderr` pipe nobody read,
  and froze for good once an outage's log filled its 64 KB, running with no connection. Give
  a long-running child `Stdio::null()` for what isn't read.
- **Claude Code stopped backgrounding a command for a steer.** 2.1.337 moved a running
  command to the background when a message arrived; 2.1.341 waits for it with any priority,
  so a steer or a task's result sat behind a build for minutes. The adapter offers no way to
  ask over ACP, so the server runs itself as Claude Agent's `CLAUDE_CODE_EXECUTABLE`
  (`claude_steering`, the real CLI in `AGENTZ_CLAUDE_CLI`) and sends Claude Code's
  `background_tasks` as a message arrives. Never steer by `session/cancel` or `send_now`:
  both end the command. The mock's `running` backgrounding stands for that proxy.
- **An app's own path moves when its update is swapped in.** On Linux `current_exe` follows
  the running file to `.agentz.app.previous`, so the app's server binary there is the old
  one; an Update hands This Mac's server off to the server in the installed app by its path
  (`updates/plan.rs`), not to `server_binary()`. Tests never make a bare connection
  (`server_client/bare_update.rs` refuses under `cfg(test)`): a test client's socket would
  be the user's own server's.
- **A copied settings file can carry a login.** Claude Code's `settings.json` can log it in by
  itself (`apiKeyHelper`, `env.ANTHROPIC_BASE_URL` for a gateway, other clouds' switches), and
  the server's environment had the same gateway from a Claude session that relaunched the
  app. A new subscription account that copied the user's `~/.claude/settings.json` came up
  logged in with the CLI's key. Name such settings in `login_settings` and such variables in
  `login_variables` (`accounts/claude.rs`).
- **The web app's text follows the browser's operating system** (`gpui_web/src/text_style.rs`):
  CoreGraphics-like on a Mac (unhinted, thickened, plain blending, grayscale), the Linux
  app's elsewhere. To compare it with the macOS app without a screenshot, draw a view with
  both on a Mac (`crates/gpui_wgpu/tests/mac_app_parity.rs`); `design/ui-polish/web-rendering`
  has the measurements and a capture harness for Linux and Chrome on the Mac box.
- **Headless Chrome isn't a display.** `Emulation.setDeviceMetricsOverride`'s scale raises
  `devicePixelRatio` but not the device-pixel box a real display reports. The page sizes its
  canvas by the ratio then (`gpui_web/src/canvas_size.rs`; before, an emulated phone at
  ratio 3 drew three times too large), but for what a device really reports start Chrome
  with `--force-device-scale-factor`. On the Linux boxes it has no WebGPU
  (WebGL2 on SwiftShader, which needs `--enable-unsafe-swiftshader`, and so no LCD text); on
  the Mac box it has WebGPU on Metal. Its synthetic wheel events always say `wheelDeltaY`
  ±120, whatever the delta.
