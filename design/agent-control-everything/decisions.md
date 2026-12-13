# Agents controlling all of agentZ: design decisions

Picked on the design board (`design/agent-control-everything/`, see `design/README.md`). Each section is the spec for that part: build the picked option as described, with the comments applied. Generated from `choices.json`; don't edit by hand.

## 1. How the agent waits for you: Not decided yet

*Setting things up in the thread*

**Today:** Nothing waits on you from agentZ’s side: every card in a thread today is the agent’s own (a permission, a question, a page to open), sent over ACP, and the agent’s turn waits on its answer. agentZ’s tools never ask you anything. A wait that outlasts a tool call is done today with a message agentZ sends in your place, hidden, as when subthreads end (the agentZ tools round, topic 13 A), which starts the agent’s next turn.

## 2. Logging an agent’s account in, in the thread: Not decided yet

*Setting things up in the thread*

**Today:** Agents can’t install agents or add accounts. A login shows in a thread only when the thread’s own agent asks for one (the Login round’s card where the reply would be, its methods as rows, each method’s step in the card with Back). Adding an account and logging it in are in Settings › Agents › Codex and the Add Account dialog. The image is today’s login in a thread.

## 3. Signing in to an MCP server, in the thread: Not decided yet

*Setting things up in the thread*

**Today:** Agents can’t add MCP servers. A server that needs a sign-in is signed in by each agent CLI by itself, if at all; the MCP sign-in round is designing agentZ’s own sign-in in Settings › MCP Servers (Authenticate on the row, the browser step, Log Out). A page to open in a thread today is the agent’s URL elicitation card (the image).

## 4. A yes for something that exposes your machine or copies a login: Not decided yet

*Setting things up in the thread*

**Today:** agentZ never asks on its own. An agent’s own permission request is its tool’s row with its choices under it as plain lines (a check for once, a double check for always, a red × for no), which the Agents’ requests round kept as is (the image). Turning on the exit or syncing an account is done in Settings › Sharing and on the account’s card.

## 5. Not now, a failed browser step, and a closed card: Not decided yet

*Setting things up in the thread*

**Today:** For an agent’s own requests: Deny sends the no and the row says “Denied”, with a line “You denied it” (the Agents’ requests round, topics 3 D and 10 A); the agent decides what next. A login that fails in today’s card shows its error in the card, which stays.

## 6. On your other machines, and in the web app: Not decided yet

*Setting things up in the thread*

**Today:** A login for an account on another machine runs there: a browser login’s page opens on the device you’re using, and its callback reaches the machine through agentZ (as logins over SSH do today, `tests/browser.rs`). The web app shows the same thread cards as the app. A tool call naming another machine goes through the app, so it works only while the app is open.

## 7. The tools: one per action, grouped, a settings tree, or found by search: Not decided yet

*What agents get*

**Today:** 36 tools, one per action, each with its own schema (`tools/definitions.rs`), the biggest `agentz_design_publish` (6,300 characters) and `delegate_task` (5,400). The same list goes to every session. t3code has 102 tools: Claude gets them all (its ToolSearch defers them), Antigravity and Copilot get four plus `tool_search` and `tool_call`, and t3code fails CI when its list grows past 64,033 bytes. The image: Settings › MCP Servers today, where agentZ’s own tools are the built-in “agentz” server.

## 8. How agents learn the tools exist, and when to use them: Not decided yet

*What agents get*

**Today:** agentZ adds its instructions block (“## agentZ orchestration”, about 3,100 characters) to the first prompt of every session, and again after compaction: when to delegate, how to wait, workspaces, other machines. The MCP server sends its own instructions too (about 2,900 characters). Neither mentions settings. t3code’s block has one line for this kind of thing: “Adding or changing an MCP server for T3 Code’s agents: t3_mcp_server_update, never settings.json.”

## 9. Settings the app keeps: Not decided yet

*What agents get*

**Today:** Calls naming another machine already go through the app: the server sends `Event::RelayToolCall` to the last app that connected, and waits for `Request::RelayToolResult`; it works only while an app is open. The app only forwards them to the other server; it never does anything itself. The image: Settings › General, whose Updates, Projects and Keep running rows are all the app’s (the red line under Keep running is the test stand-in for the boot service).

## 10. Which actions run, which ask you first, which stay yours: Not decided yet

*Approvals*

**Today:** Today’s tools never ask: an agent may start threads, message them, run commands and type into terminals as you could, within its thread’s project and with no more room than its thread. Deleting threads and answering permissions are left to you (there’s no tool). t3code has no approval card for its settings tools; it lets only threads in full-access or default mode change settings. Zed asks for every tool by default, and always asks before an edit to its settings files. The image: Settings › Sharing on This Mac, whose switches each expose the machine.

## 11. Remembering a yes: Not decided yet

*Approvals*

**Today:** Agents’ own permissions offer their own “always” choices (Claude Agent’s “Yes, and don’t ask again for npm test commands”), which the agent keeps. Zed offers “Always for ” in its dropdown and keeps it in `agent.tool_permissions`; t3code has no always-allow at all (“T3 Code prompts you every time”).

## 12. Which threads may use them: Not decided yet

*Approvals*

**Today:** Every session gets the same 36 tools; chats get fewer (23) and relayed calls fewer still, checked when called. A subthread can do what its parent can, never more. A call naming another machine runs there as a relayed call; its server knows it came from elsewhere, not from which thread.

## 13. Guards against prompt injection: Not decided yet

*Safety · pick any*

**Today:** Today’s tools can’t change settings, so there’s nothing to guard beyond the thread’s project and its mode. agentZ already marks what agents start (“Started by the agent in …”) and keeps them to no more room than their thread. t3code’s rule: injection within the agent’s mode is the agent’s concern; going above it is t3code’s.

## 14. Where you see what agents changed, and undo it: Not decided yet

*Safety*

**Today:** Nothing keeps it. Threads an agent started say so on their card; messages an agent sent show who sent them. Everything else is only in the calling thread’s own tool rows. The sidebar has Undo for its own actions (snooze, archive, unpin), and t3code has nothing of the kind.

## 15. The CLI’s thread id: Not decided yet

*Safety*

**Today:** The MCP bridge and MCP-over-ACP carry a per-session credential, so the server knows the thread for certain. The CLI carries only `AGENTZ_THREAD_ID` (`ToolCaller::Thread`), or no thread at all from a terminal (`ToolCaller::Directory`).

## 16. Secrets in a tool’s arguments: Not decided yet

*Safety*

**Today:** Only you set them, in Settings’ fields; an API-key login goes to the agent through ACP and agentZ doesn’t store it. The Secrets round (`design/secrets`) is designing `request_secret`: a private card that takes a value the agent never sees.
