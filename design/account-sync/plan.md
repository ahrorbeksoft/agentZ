# Account sync and the HTTPS exit: plan

What the round in this folder stands on: the user's spec (`spec.md`) fitted to agentZ as it is
on December 13, 2026. The round decides what it looks like and the open behavior choices; this
says where each part would live. The spec's hard safety rules and its verified CLI behaviors
are kept as written. Its file paths, names, endpoints and transport are adapted below, each
change named.

## What there is today

- **Accounts** are per machine: `agents/accounts.json`, a folder per account
  (`accounts/<agent>/<id>/`), a description per agent (`agentz_server/src/accounts/*.rs`)
  naming its home variables, login variables, login check and usage reader.
  `Server::agent_command` (`server/agent_commands.rs`) builds the agent's command and
  environment; `AgentDescription::apply` strips every login variable.
- **agentZ never copies or refreshes a stored login**, except Antigravity's usage copy (AGENTS.md).
  The spec changes that rule for Claude's `setup-token`, Devin's `credentials.toml`, Codex's
  `auth.json` (refreshed only on the machine it came from, copied with `refresh_token: ""`) and
  API keys. AGENTS.md's rule needs that exception written in when this is built.
- **Machines** talk only through the app (`crates/app/src/machines/`): the app connects to
  each server over its socket, this network, Tailscale or SSH. Servers never connect to each
  other.
- **Network access** (`agentz_server/src/network/`): one TLS port (7400) on this network's
  addresses and/or the tailnet address, the server's own key pinned by apps at pairing, device
  tokens, Revoke in Settings › Sharing (`settings_page/network_access.rs`). Plain connections
  are taken only from `127.0.0.1`.
- **Ports that survive an update**: the pages server and the network listener keep their port
  and hand the bound socket to the next server (`pages.rs`, `OwnedFd`).

## Account sync

1. **On the source account** (`agentz_protocol::accounts::Account`): its sync targets (machine
   id, a token whose hash only is kept, whether it may use the exit) and a credential revision,
   bumped when the login changes. **On the synced account**: where it came from (machine id and
   name, account id, revision synced, the token, whether it uses the exit). A synced account
   has its own folder for its own sessions, skills, MCP servers and Stats; only the login comes
   from the source. Its email, name and plan come from the source's last read (Claude's
   long-lived login doesn't report them).
2. **What's copied, per agent** (each file mode 0600 in the target account's folder):
   Claude's long-lived token, run with `CLAUDE_CODE_OAUTH_TOKEN` (the one login variable not
   stripped for it); Devin's `credentials.toml` alone, in its `XDG_DATA_HOME`; Codex's
   `auth.json` with `tokens.refresh_token` set to `""` (never removed) and the source's
   `last_refresh` kept; an API key account's `agentz-api-key`. Antigravity refuses: no sync
   item, and the server rejects a sync request for it.
3. **Claude's long-lived token**: made by `claude setup-token` on the source, in the account's
   own folder (round topic 2), kept there, mode 0600.
4. **Codex's renewal**: on the source only. Who renews is round topic 7. Either way the source
   watches its `auth.json` (mtime and SHA-256) and bumps the revision when anything renews it,
   and reads the access token's `exp` to renew ahead of it and of Codex's 8-day
   `last_refresh`.
5. **Transport** (round topic 8). The spec's push over the app's machine connections is
   requests the app forwards between servers. **Changed from the spec:** its pull is not plain
   HTTP endpoints but the same framed, TLS-pinned protocol the network listener already
   speaks. The target's server connects to the source's listener like a paired device, with
   the sync token in its hello, and asks for the latest login or a Codex renewal. Pinning and
   revocation come with it.
6. **Revoke**: Stop syncing (source) or Remove (target) deletes the target's copied file and
   revokes the token on the source; later pulls and exit requests with it are refused.

## The HTTPS exit

1. **On the source** (`agentz_server/src/network/exit.rs`, new): an `HTTP CONNECT` listener,
   off by default (Sharing, round topic 5), only on the addresses This network and Tailscale
   listen on (never `0.0.0.0`). It has its own port (7401 or the next free one), kept and handed
   to the next server as the others are, so tunnels survive an update. It requires
   `Proxy-Authorization: Basic` with a password per target machine. It allows only `CONNECT
   <allowed host>:443` (round topic 9), answering 407 without a valid password and 403 for any
   other host, then copies bytes both ways (`copy_bidirectional`). No TLS is ended and nothing
   is read.
2. **On the target**: a loopback `CONNECT` proxy in its server (`127.0.0.1:<port>`), started
   while any account uses an exit. Allowed hosts are chained through the source's exit; every
   other host connects directly. The account's agent, login terminal and usage reader get
   `HTTPS_PROXY`, `HTTP_PROXY`, `https_proxy` and `http_proxy` pointing at it. No vendor
   address is changed (no `ANTHROPIC_BASE_URL`, no `chatgpt_base_url`), and nothing switches
   accounts on a 429.
3. **Any local account** can pick an exit (round topic 4), Antigravity's included.

## Tests (from the spec)

Loopback proxy tests with a mock upstream `CONNECT` server: allowed hosts through it, others
direct, 407 and 403. Sync tests per agent, run with the mock agent: Claude's token and identity,
Devin's file, Codex's blanked refresh token, `exp`, the renewal and the watcher; API keys;
Antigravity refused; revocation. No test talks to a real vendor or a real agent's login.
