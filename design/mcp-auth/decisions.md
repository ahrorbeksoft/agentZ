# Signing in to MCP servers once: design decisions

Picked on the design board (`design/mcp-auth/`, served by `design-board`). Each section is the spec for that part: build the picked option as described, with the comments applied. Generated from `choices.json`; don't edit by hand.

**Status: settled.** All 14 topics are decided. `design-board handoff mcp-auth` exports the picked mocks for building.

## 1. Sign-in on a server’s row: C. Only in Configure; the row has a tag

*On the MCP Servers page*

**Today:** Each remote row has the name, a Remote tag, its URL, “Not given to Cursor, which takes local servers only.”, the accounts menu, Configure, Uninstall and the switch. Nothing says whether the server needs a sign-in: agentZ gives agents the URL and headers, and each agent signs in by itself or fails (Claude Agent and Codex keep their own MCP tokens per account folder; Cursor never gets the server). The Configure form is Server Name, URL and Headers, Zed’s words; Zed’s OAuth client ID was left out.

**C. Only in Configure; the row has a tag** (from new, with Zed’s Configure form): The list shows a tag after Remote: Needs sign-in (yellow) or Signed in. Authenticate, Log Out and the details live in a new Sign-in section of the server’s Configure form (topic 2 C).

## 2. What a signed-in server shows, and Log Out: C. B’s line on the row, details in Configure

*On the MCP Servers page*

**Today:** Nothing: agentZ holds no sign-in. Zed shows only an outlined Log Out on a running server that signs in (none with an Authorization header).

**C. B’s line on the row, details in Configure** (from B, with a Sign-in section in Zed’s Configure form): The row has B’s one line and Log Out. The server’s Configure form gets a Sign-in section under Headers: on which machine it’s signed in, when, when it last renewed, the access granted, the authorization server and how agentZ registered with it, and Log Out (or Authenticate when it isn’t signed in). Saving a new URL signs it out, since the sign-in was for the old one.

## 3. A server an agent just added: the sign-in card: B. The add call waits on the card, then Claude goes on

*In the thread*

**Today:** Agents can’t add agentZ’s MCP servers yet, and agentZ signs nothing in. t3code shows such a card when an agent added a server for you (`McpSignInCard.tsx`): the server’s icon and address, “Sign in to <server>”, Sign in, and “The agent needs this sign-in to use the server. You’ll finish it in your browser.”, settling into a quiet “Signed in to <server> ✓” row once T3 holds the sign-in; its notice for that case always shows (`requested`), unlike the once-per-run one.

**B. The add call waits on the card, then Claude goes on** (from A’s card, waiting as agentZ’s questions do (agentz_pending_request)): Claude’s add call stays running while the card is up, and the thread shows it’s waiting on you (as a question does). Sign In runs the browser step; when it finishes, the card settles to “Signed in to linear ✓”, the call returns “linear is added and signed in”, and Claude goes on in the same turn. Not now returns “the user didn’t sign in yet” and leaves the card (and the row) to sign in later, which then works as A (a message tells Claude). After 10 minutes the call returns as Not now does, so no agent’s tool timeout ends it badly.

## 4. When a sign-in runs out during a thread: B. A notice in the thread with Authenticate

*In the thread*

**Today:** agentZ isn’t involved: the agent’s own MCP client gets a 401 and either asks you to sign in in its CLI (outside agentZ) or reports a failed tool call.

**B. A notice in the thread with Authenticate** (from t3code’s MCP sign-in notice (McpSignInNotices.ts, McpSignInCard.tsx)): As A, and the thread shows a notice once per turn, as t3code’s does: “linear needs a sign-in in agentZ” with Authenticate, which runs the same browser step (topic 5) from the thread. Once it’s signed in, the notice settles into a quiet “Signed in to linear ✓”, and the agent’s next call works; you can tell it to go on.

## 5. The browser step, on each kind of machine: A. On the machine’s server, forwarded over SSH

*Signing in*

**Today:** Zed’s sign-in (context_server oauth.rs) runs a callback server on `http://127.0.0.1:<any port>/callback` for two minutes, takes one request and shows “Authorization Successful. You can close this tab and return to Zed.” agentZ’s own browser logins for agents on SSH machines forward the `localhost` port the page names through the machine’s SSH connection (`ssh -O forward`), then open the page on the Mac (“Continue in your browser”, Copy Link, “Open <host>”). A machine reached only over this network or Tailscale has no such forward. t3code doesn’t listen at all: you paste back the address the browser lands on.

**A. On the machine’s server, forwarded over SSH** (from Zed’s loopback callback, with agentZ’s SSH browser logins (agent_login::loopback_forwards)): The machine’s server listens on `127.0.0.1:<port>/callback`, as Zed does. On This Mac the browser reaches it directly. On devbox1, the app forwards that port over the SSH connection first, as it does for Codex’s login. On proton (no SSH), nothing can forward it, so the dialog falls back to pasting the address (C).

## 6. Signing in from the web app: B. Paste-back in the web app only

*Signing in*

**Today:** The web app does almost everything the desktop app does (web-parity.md). Browser logins for agents there show the page to open; a `localhost` callback lands on the computer the browser runs on, where nothing listens unless that computer runs the machine’s server.

**B. Paste-back in the web app only** (from t3code’s dialog (topic 5 C), only where nothing can listen): The desktop app does topic 5’s pick; the web app shows t3code’s paste-back dialog.

## 7. How agentZ introduces itself to the server: B. agentZ’s own client document, then DCR, then a Client ID

*Signing in*

**Today:** The Remote form has no OAuth fields (“ACP has neither”). Zed tries its own metadata document first (`https://zed.dev/oauth/client-metadata.json`), then DCR, and keeps an optional `oauth.client_id` (and secret) in settings, asking “Enter your OAuth client secret, or leave empty for public clients” when needed. t3code uses DCR, else a client ID you add, saying “<server> needs a client you register with it. Add its client ID (and secret) to the server.”

**B. agentZ’s own client document, then DCR, then a Client ID** (from Zed’s order (CIMD_URL, determine_registration_strategy), agentZ’s document on agent.1lc.uz): agentZ publishes its client metadata at `https://agent.1lc.uz/oauth/client-metadata.json` (name agentZ, loopback redirects and topic 6’s callback page). A server that takes such documents knows agentZ by that address, with no registration at all; else DCR; else A’s Client ID fields, shown only once a sign-in has failed for want of a client, as Zed asks for a secret only when needed.

## 8. How agents use agentZ’s sign-in: B. agentZ stands between them (a proxy)

*How agents get it*

**Today:** `mcp_servers::for_session` gives each `session/new` the server’s URL and headers as written; agents that don’t announce HTTP get nothing. Each agent CLI signs in by itself with its own client and keeps the token in its own folder, where agentZ never looks.

**B. agentZ stands between them (a proxy)** (from t3code’s Labs MCP gateway (McpGateway.ts, McpGatewayHttp.ts): agents reach /mcp/up/&lt;name&gt;, T3 adds the token on the last hop): Agents never see linear’s token. Their session gets a server named `linear` that points at agentZ (topic 9 says how), with a credential for that session only. agentZ passes each request on to `mcp.linear.app` unchanged except for the `Authorization` header, which it fills with a token it renews before it ends, and once more on a 401. Responses and streams come back byte for byte. Local-only agents (Cursor) reach it through a local command, so they get remote servers too. This is agentZ calling your own MCP server with your own sign-in, not an agent vendor’s traffic: the HTTPS exit’s rule against standing in a vendor’s TLS doesn’t apply, and vendor traffic is never touched.

## 9. How agents reach agentZ’s proxy: A. A loopback HTTP relay, and a stdio bridge for local-only agents

*How agents get it*

**Today:** agentZ’s own `agentz` tools reach agents two ways: on the agent’s ACP connection (MCP-over-ACP, `mcp/message`, MCP’s stateless revision 2026-07-28 with no `initialize`), where an agent announces `mcpCapabilities.acp`; else as `agentz-server mcp-bridge`, a stdio MCP server that passes calls to the server. The server also runs a pages server on `127.0.0.1` (artifacts), whose port survives an update.

**A. A loopback HTTP relay, and a stdio bridge for local-only agents** (from t3code’s gateway (/mcp/up/&lt;name&gt;, a verbatim relay), with agentZ’s mcp-bridge): Agents that take HTTP get `http://127.0.0.1:<port>/mcp/up/linear` on the server’s loopback port, with a session credential as their Authorization header. agentZ relays requests and responses verbatim, SSE and `Mcp-Session-Id` included, swapping only the Authorization header. Cursor and other local-only agents get `agentz-server mcp-bridge --server linear`, which speaks MCP over stdio to the agent and posts each message to the same relay.

## 10. How proton and devbox1 use linear’s sign-in: B. This Mac owns it; others get access tokens

*Your other machines*

**Today:** Account sync (December 13): a login’s source machine alone renews it; other machines get copies without the refresh token, pushed by the app while it’s open, or pulled over the source’s network listener (TLS, its key pinned) when it’s closed, and ask the source for a renewal before the copy ends. The Agent HTTPS exit is a CONNECT tunnel through another machine, so traffic leaves from its address, TLS end to end.

**B. This Mac owns it; others get access tokens** (from account sync (Codex’s auth.json without its refresh token; pushes and pulls)): The machine you authenticated on owns the sign-in and alone renews it. Every other machine gets the access token only (never the refresh token), pushed while the app is open and pulled over This Mac’s network listener when it isn’t, as synced logins are; before it ends, or on a 401, a machine asks This Mac for a fresh one. Each machine’s own proxy (topic 9) adds it, so proton’s agents talk to linear straight from proton.

## 11. What linear’s row says on proton: C. Automatic: one sign-in reaches every machine

*Your other machines*

**Today:** Each machine’s page lists its servers; one Shared gave it is tagged Shared, with no Configure, Uninstall or switch. Nothing about sign-ins.

**C. Automatic: one sign-in reaches every machine** (from new, with account sync’s tags): Once you authenticate linear on any machine, every machine whose linear has the same URL uses that sign-in by itself. proton’s row says “Signed in through This Mac” with a “via This Mac” tag; its ⋯ (or the line’s button) has Authenticate Here Instead, and This Mac’s row says “Signed in here · used by proton and devbox1”. Log Out on This Mac signs out every machine using it (it asks first).

## 12. Shared servers, and the accounts menu: A. Shared carries the server; the sign-in is a machine’s

*Your other machines*

**Today:** Shared’s page lists Shared’s servers with no accounts menu (accounts are each machine’s); a machine’s page tags them Shared. Shared is kept in the app’s settings and pushed to machines as requests, headers as written. The accounts menu keeps a server out of some accounts’ sessions.

**A. Shared carries the server; the sign-in is a machine’s** (from Shared today, with topic 10 B and topic 11’s row): Shared never holds a token. Its row shows where it’s signed in, Zed’s “Set on” style: “Signed in on This Mac · proton and devbox1 use it”, the list on hover; Authenticate on the Shared page signs in on the machine you’re on (This Mac), and topic 10’s pick takes it to the others. The accounts menu is unchanged: an account it’s kept off gets no linear, signed in or not; one sign-in serves every account that gets it.

## 13. Headers and a sign-in on the same server: A. An Authorization header means no sign-in

*Other decisions*

**Today:** Headers are sent as written with each session. Zed offers Log Out only on an HTTP server without a static Authorization header (`has_static_auth_header`), so a header means “no sign-in”. t3code notes such a server as “Uses headers” and gives it to every agent.

**A. An Authorization header means no sign-in** (from Zed (has_static_auth_header), t3code’s “Uses headers”): A server with an `Authorization` header is never signed in: no Authenticate, and its row stays as today. Other headers always pass through the proxy, signed in or not. Adding an Authorization header to a signed-in server asks “Log out of linear? Its header will be used instead.”

## 14. Local servers’ secrets in Shared: B. <code>${NAME}</code> filled in on each machine

*Other decisions*

**Today:** Variables and headers are plain values in `mcp-servers.json` on each machine and in the app’s settings for Shared, shown in the form. t3code lets a value be `${NAME}`, filled in from the machine’s environment (its login shell’s) when a session starts (mcpEnvironmentReferences.ts).

**B. <code>${NAME}</code> filled in on each machine** (from t3code (mcpEnvironmentReferences.ts)): A value can be `${GITHUB_TOKEN}`: each machine fills it in from its own environment (the server’s login shell) when a session starts, so Shared carries only the name. The form says “Use ${NAME} to take a value from the machine’s environment.”, and a machine where it’s unset says so on the row (“GITHUB_TOKEN isn’t set on proton.”).
