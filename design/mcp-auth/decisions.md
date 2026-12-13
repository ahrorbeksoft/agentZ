# Signing in to MCP servers once: design decisions

Picked on the design board (`design/mcp-auth/`, see `design/README.md`). Each section is the spec for that part: build the picked option as described, with the comments applied. Generated from `choices.json`; don't edit by hand.

## 1. Sign-in on a server’s row: Not decided yet

*On the MCP Servers page*

**Today:** Each remote row has the name, a Remote tag, its URL, “Not given to Cursor, which takes local servers only.”, the accounts menu, Configure, Uninstall and the switch. Nothing says whether the server needs a sign-in: agentZ gives agents the URL and headers, and each agent signs in by itself or fails (Claude Agent and Codex keep their own MCP tokens per account folder; Cursor never gets the server). The Configure form is Server Name, URL and Headers, Zed’s words; Zed’s OAuth client ID was left out.

## 2. What a signed-in server shows, and Log Out: Not decided yet

*On the MCP Servers page*

**Today:** Nothing: agentZ holds no sign-in. Zed shows only an outlined Log Out on a running server that signs in (none with an Authorization header).

## 3. A server an agent just added: the sign-in card: Not decided yet

*In the thread*

**Today:** Agents can’t add agentZ’s MCP servers yet, and agentZ signs nothing in. t3code shows such a card when an agent added a server for you (`McpSignInCard.tsx`): the server’s icon and address, “Sign in to <server>”, Sign in, and “The agent needs this sign-in to use the server. You’ll finish it in your browser.”, settling into a quiet “Signed in to <server> ✓” row once T3 holds the sign-in; its notice for that case always shows (`requested`), unlike the once-per-run one.

## 4. When a sign-in runs out during a thread: Not decided yet

*In the thread*

**Today:** agentZ isn’t involved: the agent’s own MCP client gets a 401 and either asks you to sign in in its CLI (outside agentZ) or reports a failed tool call.

## 5. The browser step, on each kind of machine: Not decided yet

*Signing in*

**Today:** Zed’s sign-in (context_server oauth.rs) runs a callback server on `http://127.0.0.1:<any port>/callback` for two minutes, takes one request and shows “Authorization Successful. You can close this tab and return to Zed.” agentZ’s own browser logins for agents on SSH machines forward the `localhost` port the page names through the machine’s SSH connection (`ssh -O forward`), then open the page on the Mac (“Continue in your browser”, Copy Link, “Open <host>”). A machine reached only over this network or Tailscale has no such forward. t3code doesn’t listen at all: you paste back the address the browser lands on.

## 6. Signing in from the web app: Not decided yet

*Signing in*

**Today:** The web app does almost everything the desktop app does (web-parity.md). Browser logins for agents there show the page to open; a `localhost` callback lands on the computer the browser runs on, where nothing listens unless that computer runs the machine’s server.

## 7. How agentZ introduces itself to the server: Not decided yet

*Signing in*

**Today:** The Remote form has no OAuth fields (“ACP has neither”). Zed tries its own metadata document first (`https://zed.dev/oauth/client-metadata.json`), then DCR, and keeps an optional `oauth.client_id` (and secret) in settings, asking “Enter your OAuth client secret, or leave empty for public clients” when needed. t3code uses DCR, else a client ID you add, saying “<server> needs a client you register with it. Add its client ID (and secret) to the server.”

## 8. How agents use agentZ’s sign-in: Not decided yet

*How agents get it*

**Today:** `mcp_servers::for_session` gives each `session/new` the server’s URL and headers as written; agents that don’t announce HTTP get nothing. Each agent CLI signs in by itself with its own client and keeps the token in its own folder, where agentZ never looks.

## 9. How agents reach agentZ’s proxy: Not decided yet

*How agents get it*

**Today:** agentZ’s own `agentz` tools reach agents two ways: on the agent’s ACP connection (MCP-over-ACP, `mcp/message`, MCP’s stateless revision 2026-07-28 with no `initialize`), where an agent announces `mcpCapabilities.acp`; else as `agentz-server mcp-bridge`, a stdio MCP server that passes calls to the server. The server also runs a pages server on `127.0.0.1` (artifacts), whose port survives an update.

## 10. How proton and devbox1 use linear’s sign-in: Not decided yet

*Your other machines*

**Today:** Account sync (December 13): a login’s source machine alone renews it; other machines get copies without the refresh token, pushed by the app while it’s open, or pulled over the source’s network listener (TLS, its key pinned) when it’s closed, and ask the source for a renewal before the copy ends. The Agent HTTPS exit is a CONNECT tunnel through another machine, so traffic leaves from its address, TLS end to end.

## 11. What linear’s row says on proton: Not decided yet

*Your other machines*

**Today:** Each machine’s page lists its servers; one Shared gave it is tagged Shared, with no Configure, Uninstall or switch. Nothing about sign-ins.

## 12. Shared servers, and the accounts menu: Not decided yet

*Your other machines*

**Today:** Shared’s page lists Shared’s servers with no accounts menu (accounts are each machine’s); a machine’s page tags them Shared. Shared is kept in the app’s settings and pushed to machines as requests, headers as written. The accounts menu keeps a server out of some accounts’ sessions.

## 13. Headers and a sign-in on the same server: Not decided yet

*Other decisions*

**Today:** Headers are sent as written with each session. Zed offers Log Out only on an HTTP server without a static Authorization header (`has_static_auth_header`), so a header means “no sign-in”. t3code notes such a server as “Uses headers” and gives it to every agent.

## 14. Local servers’ secrets in Shared: Not decided yet

*Other decisions*

**Today:** Variables and headers are plain values in `mcp-servers.json` on each machine and in the app’s settings for Shared, shown in the form. t3code lets a value be `${NAME}`, filled in from the machine’s environment (its login shell’s) when a session starts (mcpEnvironmentReferences.ts).
