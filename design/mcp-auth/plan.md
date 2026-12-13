# Signing in to MCP servers once: plan

What the round in this folder stands on, written on December 14, 2026 against the code as it
is. The board decides what it looks like and the open behavior choices; this says where each
part would live, for the recommended picks (topics 1 A, 2 C, 3 B, 4 B, 5 B, 6 C, 7 B, 8 B,
9 A, 10 B, 11 C, 12 A, 13 A, 14 B). Where another pick changes the plan, it says how.

There are two ways into one sign-in: the server's row in Settings › MCP Servers (topic 1),
and a card in the thread when an agent added a server that needs one (topic 3, the user's
word of December 14, 2026, for agents adding servers themselves in the parallel round
`design/agent-control-everything`). Both start and finish the same sign-in on the same
machine; nothing below is per entry point.

## What there is today

- **Servers** (`agentz_protocol::mcp_servers`, `agentz_server::mcp_servers`,
  `server/mcp_server_requests.rs`): `mcp-servers.json` in the server's data directory, a list
  of `McpServer { name, enabled, transport, kept_off }`, `McpTransport::{Local, Remote { url,
  headers }, Agentz}`. `mcp_servers::for_session` turns the enabled ones that reach an account
  into ACP servers for `session/new`; `agent_thread::servers_the_agent_takes` drops HTTP and
  SSE servers an agent doesn't announce. Requests: `SaveMcpServer`, `DeleteMcpServer`,
  `SetMcpServerEnabled`, `SetMcpServerKeptOff`; event `Event::McpServers`.
- **The page** (`settings_page/mcp_servers.rs`, `mcp_servers/form.rs`): Zed's rows and form,
  Shared's servers (`shared_settings.rs`, `Machines::sync_shared_settings`, pushed one request
  at a time, `MachineSharing::mcp_servers_given`).
- **agentZ's own tools** reach agents over MCP-over-ACP (`server/mcp_over_acp.rs`, stateless
  revision 2026-07-28) or `agentz-server mcp-bridge` (stdio, `AGENTZ_MCP_TOKEN` naming the
  thread). Both are agentZ answering, never relaying.
- **The pages server** (`pages.rs`) listens on `127.0.0.1` with a port and token kept across
  restarts and handoffs (the socket is handed over).
- **Account sync** (`server/account_sync.rs`, `network/synced_logins.rs`,
  `agentz_client::network::pull_synced_login`, `machines/login_pushes.rs`): a source machine
  renews, targets get copies without a refresh token, pushed while the app is open, pulled
  over the source's network listener (TLS pinned, `NetworkHello::SyncedLogin`, a token per
  target in `agentz-sync-targets.json`, 0600) when it isn't.
- **Browser logins on SSH machines** (`agentz_server::browser`, `agent_login::loopback_forwards`,
  `agentz_client::ssh::HeldForward`).
- **No HTTP client problem**: the server already has `http_client`, `reqwest_client`,
  `rustls`, `ring`, `sha2`, `base64`, `url`, `tokio`.

## Rule to write into AGENTS.md

Beside "Agent status comes from ACP and the agent's own commands": agentZ never reads, copies
or renews the MCP sign-ins an agent CLI keeps for itself (Claude Code's, Codex's, …). MCP
sign-ins agentZ makes are its own: kept by the server, renewed only on the machine that made
them, never shown, logged, or put in a session's config, a transcript or a tool's output. The
MCP proxy talks to the user's own MCP servers with the user's own sign-in; it is not an agent
vendor's traffic, so the HTTPS exit's rule against standing in a vendor's TLS doesn't apply,
and the proxy never carries vendor traffic.

## Storage

- `mcp-sign-ins.json` in the server's data directory, mode 0600 (written atomically, as
  `exit-routes.json` is), keyed by server name **and** URL, so a changed URL is signed out:

  ```rust
  struct McpSignIn {
      server: String,
      url: String,                 // the canonical server URI it was granted for (resource)
      issuer: Url,                 // refresh only goes to this issuer's token endpoint
      token_endpoint: Url,
      client: OAuthClientRegistration, // client_id, issued client_secret (DCR) or none (CIMD)
      access_token: String,
      refresh_token: Option<String>,   // None on a machine that got the sign-in from another
      expires_at: Option<SystemTime>,
      scopes: Vec<String>,             // as granted, for topic 2
      signed_in_at: SystemTime,
      renewed_at: SystemTime,
      source: SignInSource,            // Here, or From { machine_id, machine_name } (topic 10 B)
  }
  ```

  Zed keeps its session in the keychain. agentZ's server runs headless on Linux VPSes and
  keeps synced logins as 0600 files already, so files it is; `Debug` redacts every secret,
  as Zed's types do.
- A client the user enters (topic 7's Client ID and Secret) goes in `McpTransport::Remote` as
  `oauth: Option<OAuthClient { client_id, client_secret }>` with `#[serde(default)]`; Shared
  carries the client ID, never a secret (a secret is per machine, like topic 14 C's values).
- The clients see only `McpSignInStatus { state, signed_in_at, renewed_at, scopes, issuer,
  via: Option<machine name>, used_by: Vec<machine name>, error }` per server, in
  `Event::McpServers` beside each `McpServer` (a new field, `#[serde(default)]`).

## Signing in (port of Zed's `oauth.rs`)

New module `agentz_server::mcp_auth` (split by feature: `discovery.rs`, `registration.rs`,
`flow.rs`, `tokens.rs`, `tests/`), ported from `references/zed/crates/context_server/src/oauth.rs`
without its dependency closure: Zed's `http_client` trait is already in agentZ, so the port
keeps it; `async_trait`, `parking_lot` and `futures` are already dependencies; the PKCE
challenge uses `ring::rand` and `sha2` in place of `rand`. Port, near verbatim:

- `require_https_or_loopback`, `validate_oauth_url` (every endpoint HTTPS, or loopback).
- `parse_www_authenticate` (RFC 6750 and 9728's `resource_metadata`, `scope`, `error`).
- `protected_resource_metadata_urls`, `auth_server_metadata_urls` (RFC 9728 and 8414 well-known
  orders, OIDC fallback), `fetch_protected_resource_metadata`, `fetch_auth_server_metadata`,
  `discover`.
- `canonical_server_uri`, `select_scopes` (WWW-Authenticate's scope, else the resource's
  `scopes_supported`).
- `determine_registration_strategy` and `resolve_client_registration`: agentZ's CIMD URL
  (`https://agent.1lc.uz/oauth/client-metadata.json`, topic 7 B) when the authorization server
  says `client_id_metadata_document_supported`, else DCR (`dcr_registration_body`,
  `perform_dcr`), else the configured client, else `ClientNeeded` (topic 7's fields).
- `generate_pkce_challenge`, `build_authorization_url` (with `resource`, RFC 8707),
  `token_exchange_params`, `exchange_code`, `token_refresh_params`, `refresh_tokens`,
  `TokenResponse::into_tokens`, `OAuthTokenError` (`invalid_grant` means signed out).
- From t3code's `McpClientOAuth.ts`, two guards Zed lacks: refresh only goes to the issuer
  that granted the token, and Google's `access_type=offline` + `prompt=consent`.

Not ported: Zed's keychain (`credentials_provider`), `oauth_callback_server` (the app catches
the callback, below) and the context-server transport.

The CIMD document is a static JSON beside the web app (`site/web`), published with it:
`client_id` its own URL, `client_name` "agentZ", `redirect_uris`
`["http://127.0.0.1/callback", "https://agent.1lc.uz/oauth/callback"]` (loopback ports are
free per RFC 8252), `grant_types` `authorization_code` and `refresh_token`,
`token_endpoint_auth_method` `none`. Publishing it is an outward step for when this is built.

### The browser step (topic 5 B, topic 6 C)

1. The client sends `Request::McpSignIn(McpSignInRequest::Start { server, redirect })`, where
   `redirect` is `Loopback { port }` (the desktop app has bound `127.0.0.1:<port>` first and
   holds it) or `WebApp` (`https://agent.1lc.uz/oauth/callback`).
2. The server discovers, registers with that redirect URI, makes state and verifier, keeps a
   `PendingSignIn` (10 minutes, one per server, a second Start replaces it) and answers
   `McpSignInStarted { authorization_url }`.
3. The app opens it (the "Continue in your browser" panel, Copy Link, Open <host>), as
   `agent_login` does. Its listener takes one `GET /callback`, answers Zed's
   `oauth_callback_page("Authorization Successful", "You can close this tab and return to
   agentZ.")` and closes. In the web app, `/oauth/callback` posts `{code, state}` on a
   `BroadcastChannel("agentz-oauth")` to the tab that started it.
4. The client sends `McpSignInRequest::Complete { server, callback_url }`; the server checks
   the state against the pending one, exchanges the code, writes `mcp-sign-ins.json`, emits
   `Event::McpServers`, and ends open relays to that server (`serverChanged`, as t3code does).
5. `Cancel` drops the pending sign-in. With topic 5 C or 6 B, step 3 is a pasted address and
   step 4 is the same `Complete`.

`LogOut { server }` deletes the sign-in here, tells machines using it (below) and, where the
authorization server offers RFC 7009 revocation, revokes the refresh token.

## The proxy (topic 8 B, topic 9 A)

- **Relay** (`agentz_server::mcp_proxy`, on the pages server's loopback port, path
  `/mcp/up/<server>`): `for_session` gives an agent that takes HTTP the server as
  `http://127.0.0.1:<pages port>/mcp/up/<name>` with `Authorization: Bearer <session
  credential>` (the thread's tool credential, as `agentz` uses, so a call has a thread, an
  account and its kept-off list). The relay checks the credential and that the server still
  reaches that account (t3code's `gatewayStillAllows`), then forwards the request verbatim
  to the upstream URL: the method, body (capped at 8 MB), `Accept`, `Content-Type`,
  `Last-Event-ID`, `Mcp-*` headers (the session id only once the relay has seen the upstream
  issue it to that credential), plus the server's configured headers, with its own
  `Authorization: Bearer <access token>`. Responses stream back as they come (SSE included),
  only `Content-Type` and `Mcp-*` headers kept. t3code's `McpGatewayHttp.ts` is the model.
- **Tokens**: before forwarding, a token within 60 seconds of `expires_at` is renewed (one
  renewal per server at a time, a keyed lock as t3code's `refreshLock`); on a 401 the relay
  renews once and retries; if renewal fails with `invalid_grant` (or a machine without the
  refresh token can't get one), the sign-in turns `Expired`, the relay answers 401 with an
  MCP error the agent can repeat ("agentZ's sign-in to linear has ended …"), and the thread
  gets topic 4's notice (`Event::ThreadNotice`-like entry, once per turn, t3code's
  `McpSignInNotices`).
- **Local-only agents**: `agentz-server mcp-bridge --server <name>` (the same binary, a new
  mode of `mcp_bridge.rs`) speaks newline JSON-RPC on stdio and posts each message to the
  relay with the session credential from its environment, reading SSE responses back into
  lines; it keeps the `Mcp-Session-Id` the relay returns. `servers_the_agent_takes` then
  keeps remote servers for agents without `mcpCapabilities.http`, turned into this stdio
  server; "Not given to Cursor" goes. Agents in `IGNORES_MCP_SERVERS` still get none.
- **Where it applies**: only servers agentZ holds a sign-in for (here or through another
  machine) go through the relay. Servers with an Authorization header (topic 13 A) or no
  sign-in keep today's direct path, except for local-only agents, which can get any remote
  server through the bridge (a choice to confirm when building; it costs nothing extra).
- With topic 9 B, the relay's forwarding sits behind `mcp_over_acp.rs` instead, and needs a
  translation between MCP's stateless revision and the upstream's sessions; not planned.

## In the thread (topic 3 B, topic 4 B)

- **One sign-in, two ways in.** The card and the row send the same
  `McpSignInRequest::Start { server, redirect }` to the thread's machine, which keeps one
  `PendingSignIn` per server: a second Start (from the other place) replaces the first, and
  both show the status the server reports in `Event::McpServers` (`Authenticating`, then
  `SignedIn`), so finishing in either settles both; Cancel in either cancels it. The card is a
  view of that status for one server, not a sign-in of its own.
- **When an agent adds a server** (the parallel round's add tool, on `agentz` like the other
  tools): saving it probes it (Protocol, below). If it needs a sign-in, the add call stays
  running and the thread gets an `McpSignInCard { server, requested_by: tool_call_id }`
  entry under the call, shown even if the user dismissed sign-in notices (t3code's
  `requested`). The thread's attention state is waiting, as a pending question's is.
  - Signed in: the call returns `{"added": "linear", "signedIn": true}`, the card settles
    into "Signed in to linear ✓", and the agent goes on in the same turn.
  - Not now, or 10 minutes pass: the call returns `{"added": "linear", "signedIn": false,
    "note": "The user hasn't signed in yet; agentZ will tell you when they do."}` (well under
    agents' tool timeouts). The card stays; signing in later (card or row) sends the agent a
    message as a delegated task's result is sent (`tools/follow_ups.rs`): mid-turn where the
    agent takes messages, else queued as its next prompt.
  - How the new server reaches the running session (ACP fixes a session's servers at
    `session/new`) is the parallel round's; the sign-in doesn't depend on it.
- **When a sign-in ends mid-thread** (topic 4 B): the relay's 401 path adds the same card
  without `requested_by`, once per turn, unless the user turned that server's notices off.
- **Tests**: the mock agent gets an `mcp-add <name> <url>` prompt that calls the add tool;
  a server test drives it against the fake OAuth server, finishes the sign-in through
  `Complete` and checks the call's answer, the card's entry, and that a Start from the
  Settings side completes the same pending sign-in. An app test renders the card's states.

## Other machines (topic 10 B, topic 11 C, topic 12 A)

- The machine that ran the browser step is the sign-in's **source**; it alone has the refresh
  token and renews. Any of the user's machines whose server of the same name has the same
  canonical URL uses it automatically (topic 11 C), unless it has its own sign-in
  (Authenticate Here Instead) or was told not to.
- **Copies** are `McpSignIn` with `refresh_token: None` and `source: From { … }`. While the app
  is open it pushes each renewal (`Machines::sync_mcp_sign_ins`, beside `sync_logins`: an
  `ExportMcpSignIn` on the source, `StoreMcpSignIn` on the target). With it closed, the
  target pulls from the source's network listener, extending account sync's pull
  (`NetworkHello::SyncedLogin` gains a `McpSignIn { server, url }` ask; same per-target token,
  TLS pinned, machine id checked first): before forwarding with a token within 5 minutes of
  its end, on a 401, and every 5 minutes while one runs within 15 minutes of its end. The
  source answers with its current access token, renewing first if it's within 10 minutes.
- **Why not Shared**: Shared lives in the app's settings and is pushed as written, so every
  machine would hold the refresh token and renew it. Rotating refresh tokens (OAuth 2.1, and
  most hosted MCP servers' authorization servers) sign out every machine but the first to
  renew, and reuse detection revokes the whole grant, the source's included. Shared carries
  only the server (and a client ID).
- **The rows**: `McpSignInStatus.via` ("Signed in through This Mac") and `used_by` ("used by
  proton and devbox1"), which the source learns from pulls and pushes. Log Out on the source
  asks first and sends `McpSignInGone` to targets (pushed or at their next pull, which the
  source refuses), as account sync's `SourceStopped`.
- With topic 10 C, the target's relay forwards each request to the source's relay over the
  paired link instead of holding a token; with 10 D, B plus the target's relay dialing the
  upstream through the source's Agent HTTPS exit (CONNECT), which needs the exit's host list
  to admit the MCP server's host for that grant.

## Protocol

- `Request::McpSignIn(McpSignInRequest::{Start, Complete, Cancel, LogOut, UseFrom { server,
  machine }, SignInHere { server }})`; answers `McpSignInStarted`, `Ok`.
- `McpServer` gains `sign_in: Option<McpSignInStatus>` in `Event::McpServers` (states
  `NeedsSignIn`, `Authenticating`, `SignedIn`, `Expired`, `ClientNeeded`, `Error(String)`,
  `None` for servers that don't sign in). A server's need is learned by a probe when it's
  saved and when a session starts: an unauthenticated `POST` of `initialize` (or the stateless
  revision's `server/discover`), whose 401 `WWW-Authenticate` starts discovery, as Zed's
  `AuthRequired` does.
- Account sync's network messages gain the MCP ask and answer above.
- `McpTransport::Remote` gains `oauth: Option<OAuthClient>`; variables and headers may hold
  `${NAME}` (topic 14 B), filled from the server's login shell environment in
  `for_session` and the relay, a missing one noted on the row.

## Tests (never a real MCP or OAuth server)

- **A fake authorization and MCP server** in `agentz_server`'s tests (`tests/mcp_auth/fake.rs`):
  a tokio HTTP server on `127.0.0.1:0` that serves RFC 9728 and 8414 metadata, DCR (and a
  switch for CIMD-only and no-registration), `/authorize` that redirects at once with a code
  (the test plays the browser by following the redirect to the app's loopback listener or
  posting `Complete`), `/token` with PKCE checks, rotating refresh tokens with reuse detection
  (a reused one revokes the grant), short expiries, and an MCP endpoint that needs a bearer
  token, issues `Mcp-Session-Id`, streams SSE and counts what it saw. Ported unit tests from
  Zed's `oauth.rs` test module (URL building, header parsing, strategy) come with the port.
- **Server tests**: sign in (`Start` → follow → `Complete`), the status event; the relay
  forwards a tool call with the upstream token and never the session credential; renewal
  before expiry and on a 401; `invalid_grant` turns it Expired and the thread gets the notice;
  a changed URL signs out; Log Out; kept-off accounts are refused by the relay; a credential
  from another thread can't use another session's `Mcp-Session-Id`.
- **The mock agent**: `MOCK_MCP_HTTP` already names its servers; add an `mcp-http <server>
  <tool> <json>` prompt that calls an HTTP MCP server given in its session (as a real agent
  would) and an `mcp-stdio …` one that starts a stdio server, so `tests/agent_control.rs`-style
  tests run the real relay and the real `mcp-bridge --server`.
- **Two servers**: account sync's two-server tests (`tests/account_sync*`) gain an MCP
  sign-in pushed and pulled, renewed only on the source, a target asking near expiry, and
  the refresh token never reaching the target's file (asserted on disk, 0600).
- **App**: headless GPUI tests for the row's states, Authenticate's panel, the Configure
  form's Sign-in section, and the thread notice, with `ServerClient::new_for_test` holding
  statuses.

## Order

1. `mcp_auth` port with the fake server and its unit tests; `mcp-sign-ins.json`.
2. Sign-in requests, the app's loopback callback, the row and the form (topics 1, 2, 5, 7).
3. The relay and `mcp-bridge --server`; sessions routed through it (topics 8, 9, 13).
4. The thread's sign-in card for a server an agent added (topic 3), and the notice when a
   sign-in ends (topic 4), on the same card.
5. Other machines over account sync's push and pull (topics 10, 11, 12).
6. The web app's callback page and the CIMD document on agent.1lc.uz (topics 6, 7), and
   `${NAME}` values (topic 14).
7. AGENTS.md's rule and `docs/architecture.md`'s MCP Servers section.
