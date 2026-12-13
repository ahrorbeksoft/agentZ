# Account sync and the source-machine HTTPS exit — the user's spec

The user's request of December 13, 2026, word for word. It changes AGENTS.md's rule that agentZ
never copies or refreshes an agent's stored login, for the agents and in the ways named here
only: Claude's `setup-token`, Devin's `credentials.toml`, Codex's `auth.json` (refreshed by the
source alone, sent to targets with `refresh_token: ""`) and API keys. Antigravity's login is
never copied across machines.

---

Implement two cleanly separated, composable features in `agentZ`:
1. **Cross-Machine Account Sync** (with automatic refreshed-token sync) for `claude-acp`, `codex-acp`, `devin`, and API-key accounts.
2. **Optional Source-Machine HTTPS Exit Proxy** (split-routed `HTTP CONNECT` tunnel) so synced or local accounts on another machine (e.g., a temporary VPS) can route AI traffic through the source machine's residential IP while keeping `git`/`cargo`/`npm`/`apt` direct at full VPS speed.

Read `CLAUDE.md` / `AGENTS.md` and `docs/architecture.md` first and follow all existing `agentZ` conventions, UI patterns, and test/clippy commands.

---

### Hard Safety & Scope Rules (Non-Negotiable)
- **NO HTTP reverse proxy / MITM / credential-swapping proxy.** Never point `ANTHROPIC_BASE_URL`, `chatgpt_base_url`, or any vendor API endpoint at `agentz-server`, never decrypt/rewrite vendor HTTP requests, never spoof headers or TLS fingerprints, and never auto-rotate accounts on `429`. Every CLI must run unmodified and negotiate end-to-end TLS directly with its official vendor endpoint.
- **NO copying Antigravity OAuth tokens (`antigravity-oauth-token`) across machines.** For `antigravity-acp`, credential sync is disallowed; only allow attaching the optional source-machine HTTPS Exit Proxy so native `agy acp --login` and inference exit from the source machine's IP.
- Frame the UX strictly as syncing **your own accounts across your own machines**, not sharing accounts with other people.

---

### Verified CLI Behaviors (Already Tested Empirically)
Design directly around these verified behaviors on the current CLIs (`claude` 2.1.339 / `claude-acp` 0.117.1, `codex-cli` 0.173.0, `devin` 3000.16.16, `agy` 1.5.26):
1. **Authenticated `HTTP CONNECT` proxy (`HTTPS_PROXY` + `HTTP_PROXY` with `http://user:pass@host:port`)** works with zero leaks on all four CLIs (no `NODE_USE_ENV_PROXY` needed, though setting `HTTPS_PROXY`, `HTTP_PROXY`, `https_proxy`, `http_proxy` together is best practice).
2. **Verified vendor host allowlist for split-routing** (route these through the source machine's exit proxy; route all other hosts like `github.com`, `crates.io`, `npmjs.org`, OS repos directly from the target machine):
   - **Claude (`claude-acp`):** `api.anthropic.com`, `*.anthropic.com`, `claude.ai`, `*.claude.ai`, `platform.claude.com` (optional: `http-intake.logs.us5.datadoghq.com` or let telemetry go direct).
   - **Codex (`codex-acp`):** `chatgpt.com`, `*.chatgpt.com`, `auth.openai.com`, `api.openai.com`, `*.openai.com`.
   - **Devin (`devin`):** `server.codeium.com`, `*.codeium.com`, `api.devin.ai`, `app.devin.ai`, `static.devin.ai`, `*.devin.ai`.
   - **Antigravity (`antigravity-acp`):** `aicode.googleapis.com`, `daily-cloudcode-pa.googleapis.com`, `oauth2.googleapis.com`, `www.googleapis.com`, `play.googleapis.com`, `*.googleapis.com`, `accounts.google.com`, `lh3.googleusercontent.com`.
3. **Claude (`claude-acp`) token sync quirk:**
   - The bundled `claude-acp` CLI supports `claude setup-token` (long-lived `CLAUDE_CODE_OAUTH_TOKEN`).
   - In an empty `CLAUDE_CONFIG_DIR` with `CLAUDE_CODE_OAUTH_TOKEN` set, `claude auth status --json` succeeds with `"loggedIn": true, "authMethod": "oauth_token"`, **but omits `email` and `subscriptionType`**. Therefore, carry identity metadata (`email`, `name`, `plan`) from the source account's `AccountStatus` into the synced account (live `rate_limits` still work via `get_usage` or from the source).
4. **Codex (`codex-acp`) `auth.json` schema quirk (critical):**
   - **NEVER omit `tokens.refresh_token`** from a synced `auth.json`: Codex fails to deserialize it and reports `account: null, requiresOpenaiAuth: true`.
   - **Set `"tokens": { ..., "refresh_token": "" }` (empty string)** and keep `"last_refresh"` set to the source's refresh timestamp on synced copies! Codex parses `refresh_token: ""` cleanly as a logged-in ChatGPT account while making it impossible for a synced machine to race and burn the source's single-use refresh token.
   - `tokens.access_token` is a standard JWT with a numeric `exp` claim: decode `exp` on the source to proactively refresh before expiry (and before Codex's 8-day `last_refresh` threshold).
5. **Devin (`devin`):** Copying **only** `$XDG_DATA_HOME/devin/credentials.toml` into an empty isolated home (`XDG_CONFIG_HOME` + `XDG_DATA_HOME`) works immediately with full identity and quota reads; the `windsurf_api_key` session token does not rotate.

---

### Feature 1: Account Sync & Automatic Refreshed-Token Sync

#### Architecture & Existing Codebase Touchpoints
Reuse `agentZ`'s existing structures rather than inventing parallel ones:
- `crates/agentz_protocol/src/accounts.rs` & `crates/agentz_protocol/src/request.rs`
- `crates/agentz_server/src/accounts.rs`, `src/server/account_requests.rs`, `src/server/agent_commands.rs`
- `crates/app/src/machines/sync.rs` (`Machines`, `MachineProfile`, `machine_id`, `saved_addresses`, `Peers`)
- `crates/app/src/settings_page/account_card.rs`, `accounts_tab.rs`, `network_access.rs`

#### Data Model
- Extend `Account` in `agentz_protocol::accounts`:
  - On a **source (local)** account:
    - `sync_targets`: list of target `machine_id`s synced from this account, each with a revocable `sync_token` (or token hash) and `allow_exit_proxy: bool`.
    - `credential_revision: u64`: monotonic version bumped whenever credentials change or refresh.
  - On a **synced (target)** account:
    - `sync_source: Option<SyncedAccountSource>` containing `{ source_machine_id, source_label, source_account_id, synced_revision, use_source_proxy, source_endpoint, sync_token }`.
    - Target accounts still get their own local `accounts/<agent_id>/<account_id>/` folder for **local** sessions, transcripts, skills, MCP servers, and Stats history—only credentials (and optional proxy routing) sync from the source.

#### Per-Agent Credential Sync Rules
- **`claude-acp`:** Sync the official `CLAUDE_CODE_OAUTH_TOKEN` (generated via `claude setup-token` on the source; provide a clean flow in `agentZ` to run/capture it if not yet created) stored with `0600` perms in the target's account folder. Inject `CLAUDE_CODE_OAUTH_TOKEN` in `Server::agent_command` (preserving `AgentDescription::apply` stripping of all other `login_variables`), and inherit `email`/`name`/`plan` from the source's `AccountStatus`.
- **`devin`:** Sync `$XDG_DATA_HOME/devin/credentials.toml` (`0600` perms) to the target's isolated home.
- **`codex-acp`:** Sync `CODEX_HOME/auth.json` (`0600` perms) with **source-owned refresh**:
  - Source acquires a per-account file lock before refreshing `auth.json` proactively (triggered from JWT `exp` / before Codex's 8-day `last_refresh` window, or on-demand when a target reports expiry/`401`), writes atomically, and bumps `credential_revision`.
  - When exporting `auth.json` to synced targets, replace `tokens.refresh_token` with `""` (empty string—never omit the key!) so targets can never burn the single-use refresh token.
  - Watch the source's `auth.json` (mtime + SHA-256) as well so refreshes done by local Codex runs on the source also bump `credential_revision` and sync out automatically.
- **API-key accounts (any agent with `key_login`):** Sync `agentz-api-key` (`0600` perms).
- **`antigravity-acp`:** Explicitly disallow credential sync; only allow attaching the optional HTTPS exit proxy below.

#### Transport for Automatic Token-Refresh Sync
- **App open:** `Machines` (`crates/app/src/machines/sync.rs`) observes `credential_revision` changes on the source and pushes updated credential bundles to connected target servers over existing SSH/peer RPCs immediately.
- **App closed / headless VPS:** Expose authenticated endpoints on the source's Tailscale/LAN listener (reusing `agentz_protocol::network` / `Settings › Sharing` access controls):
  - `GET /account-sync/credential/<agent_id>/<account_id>` (returns latest credential bundle + `credential_revision` + identity metadata)
  - `POST /account-sync/refresh/<agent_id>/<account_id>` (for Codex: asks source to acquire its lock, refresh if `access_token` is expired/stale, bump `credential_revision`, and return the fresh `refresh_token: ""` bundle)
  - Target `agentz-server` checks/pulls the latest revision before starting a thread (and when a Codex JWT `exp` is nearing expiry or a session reports `401`).
- **Revocation / Cleanup:** Clicking "Stop syncing" on source or removing the account on target deletes the synced credential file on target and revokes the `sync_token` on source.

---

### Feature 2: Optional Source-Machine HTTPS Exit Proxy (Split-Routed)

#### Source Machine (`agentz-server`)
- Add an opt-in `HTTP CONNECT` exit proxy listener inside `agentz-server`, integrated with existing `Settings › Sharing` (`agentz_protocol::network` Tailscale/LAN settings):
  - Bind **only** to the configured Tailscale/LAN interface (never `0.0.0.0`).
  - Require `Proxy-Authorization: Basic ...` using revocable per-client/per-sync credentials.
  - Follow the persistent port + `OwnedFd` socket handoff pattern from `crates/agentz_server/src/pages.rs` so active tunnels survive server updates/restarts.
  - Enforce the AI vendor host allowlist above on `CONNECT <host>:443` so the exit proxy cannot be abused as an open general proxy.
  - Forward raw TCP bytes bidirectionally (`tokio::io::copy_bidirectional`) with zero TLS termination.

#### Target Machine (`agentz-server`) — Local Split-Routing Proxy
- When any account on the target machine has `use_source_proxy = true` (or selects another machine as its network exit), run a lightweight loopback (`127.0.0.1:<port>`) `HTTP CONNECT` proxy inside the target's `agentz-server` and inject `HTTPS_PROXY`, `HTTP_PROXY`, `https_proxy`, `http_proxy` into that account's spawned agent command (`Server::agent_command`), login commands, and usage readers:
  - **Allowlisted AI vendor domains** → chained via authenticated `CONNECT` through the source machine's exit proxy (**exits with source machine's IP**).
  - **All other domains** (`github.com`, `crates.io`, `npmjs.org`, `pypi.org`, OS package repos, etc., used by tools/bash spawned by the agent) → connected **direct** from the target machine at full speed.
- Make this exit-proxy selector available both:
  1. As an optional toggle on synced accounts (`Route AI traffic through <Source Machine>`), and
  2. Standalone on any local account (including `antigravity-acp` logged in natively on a VPS).

---

### UI Changes (`crates/app/src/settings_page/`)
Follow `agentZ`'s existing settings design (`account_card.rs`, `accounts_tab.rs`, `sharing.rs`, `network_access.rs`):
1. **On a local account card (for supported agents):** Add a **"Sync to machines…"** popover/menu listing other configured `agentZ` machines, with checkboxes to sync/unsync and a per-target **"Route AI traffic through this machine"** switch.
2. **On a synced account card:** Display a clean subtitle/badge (`Synced from <Machine>` and `via <Machine> IP` when proxy is enabled), last synced state/error, a toggle for the source HTTPS exit proxy, a manual "Sync now" action, and "Remove" (which cleanly wipes local synced creds).
3. **On any local account card (including Antigravity):** Add an optional **"Network exit"** dropdown (`Direct (this machine)` or `<Machine>` for any connected machine with exit proxy enabled).
4. **In `Settings › Sharing` (`network_access.rs`):** Add a switch to allow this machine to act as an **Agent HTTPS Exit** over Tailscale/LAN (default off, showing active port/interface and authorized synced targets).

---

### Testing, Verification & Docs
1. **Unit & integration tests:**
   - Loopback split-proxy tests verifying AI domains tunnel through a mock upstream `CONNECT` server while non-AI domains connect directly, unauthorized `Proxy-Authorization` returns `407`, and non-allowlisted domains on the source exit proxy return `403`.
   - Account sync & revision tests for Claude (`CLAUDE_CODE_OAUTH_TOKEN` + inherited identity metadata), Devin (`credentials.toml`), Codex (`auth.json` with `refresh_token: ""` sanitization, JWT `exp` check, locked refresh + revision bump + watcher sync), API keys, and rejection of Antigravity token copy.
   - Revocation tests ensuring unsyncing removes target credentials and rejects subsequent proxy/pull requests.
2. **Checks (per `CLAUDE.md`):**
   - Run `cargo fmt --all`
   - Run the workspace `cargo clippy` command from `CLAUDE.md`
   - Run `cargo test` for `agentz_protocol`, `agentz_server`, `agentz_client`, and `app` (with `--features gpui_platform/runtime_shaders` for GPUI tests).
3. **Documentation:** Update `docs/architecture.md` with the new account sync and split-routed HTTPS exit proxy design.
