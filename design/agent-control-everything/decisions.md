# Agents controlling all of agentZ: design decisions

Picked on the design board (`design/agent-control-everything/`, served by `design-board`). Each section is the spec for that part: build the picked option as described, with the comments applied. Generated from `choices.json`; don't edit by hand.

**Status: settled.** All 16 topics are decided. `design-board handoff agent-control-everything` exports the picked mocks for building.

## 1. How the agent waits for you: C. Waits while it’s short, then wakes the agent

*Setting things up in the thread*

**Today:** Nothing waits on you from agentZ’s side: every card in a thread today is the agent’s own (a permission, a question, a page to open), sent over ACP, and the agent’s turn waits on its answer. agentZ’s tools never ask you anything. A wait that outlasts a tool call is done today with a message agentZ sends in your place, hidden, as when subthreads end (the agentZ tools round, topic 13 A), which starts the agent’s next turn.

**C. Waits while it’s short, then wakes the agent** (from A and B together): The call waits up to 50 seconds (under every agent’s timeout), as in A: a quick yes, or a key pasted, goes on in the same turn. If you’re not done by then it answers “waiting for you; you’ll be told when it’s done”, the agent ends its turn as in B, and agentZ’s hidden message wakes it once you finish.

## 2. Logging an agent’s account in, in the thread: A. Ask first, then the login in the same card

*Setting things up in the thread*

**Today:** Agents can’t install agents or add accounts. A login shows in a thread only when the thread’s own agent asks for one (the Login round’s card where the reply would be, its methods as rows, each method’s step in the card with Back). Adding an account and logging it in are in Settings › Agents › Codex and the Add Account dialog. The image is today’s login in a thread.

**A. Ask first, then the login in the same card** (from your words (“Sign in to <agent> here?”), then the Login round’s card): A card asks “Sign in to Codex here?”, naming the account and the machine, with Not now and Sign In. Sign In turns the same card into the Login round’s login card: Codex’s methods as rows; the browser step with the host and Copy link; the terminal step; or, for an API key, the Secrets round’s key card. Once logged in, the card folds to a line (“Logged in to Codex as alex@hey.com · Plus”) and the agent goes on.

## 3. Signing in to an MCP server, in the thread: A. The page card, with Sign In

*Setting things up in the thread*

**Today:** Agents can’t add MCP servers. A server that needs a sign-in is signed in by each agent CLI by itself, if at all; the MCP sign-in round is designing agentZ’s own sign-in in Settings › MCP Servers (Authenticate on the row, the browser step, Log Out). A page to open in a thread today is the agent’s URL elicitation card (the image).

**A. The page card, with Sign In** (from the Agents’ requests round (topic 8 A: the host first, the address folded)): Under the agent’s “Added the MCP server linear” row, the card the Agents’ requests round picked for a page to open: “linear needs you to sign in”, the host big with its lock, the address folded, and Sign In, which starts the MCP sign-in round’s browser flow (the same one as Settings’ Authenticate). While you’re in the browser: “Waiting for you in the browser at linear.app…”, Cancel, Copy link, Open again. Done: a line “Signed in to linear”, and the agent checks the server and tells you.

## 4. A yes for something that exposes your machine or copies a login: B. A card saying what changes, and why it asks

*Setting things up in the thread*

**Today:** agentZ never asks on its own. An agent’s own permission request is its tool’s row with its choices under it as plain lines (a check for once, a double check for always, a red × for no), which the Agents’ requests round kept as is (the image). Turning on the exit or syncing an account is done in Settings › Sharing and on the account’s card.

**B. A card saying what changes, and why it asks** (from Zed’s elicitation card (the Agents’ requests round’s card), with its permission keys): The elicitation card, its icon a shield. Title: what will happen (“Turn on the HTTPS exit for proton?”). Body: what it changes, a line each (where it listens, which machine may use it, what passes through), then dim, the message of yours that led to it (“You asked: …”), so a request you didn’t make stands out. Deny and Allow, with ⌘⌥Z and ⌘Y. After: a line “You allowed it” under the row.

## 5. Not now, a failed browser step, and a closed card: C. A no ends it; a failure keeps the card

*Setting things up in the thread*

**Today:** For an agent’s own requests: Deny sends the no and the row says “Denied”, with a line “You denied it” (the Agents’ requests round, topics 3 D and 10 A); the agent decides what next. A login that fails in today’s card shows its error in the card, which stays.

**C. A no ends it; a failure keeps the card** (from A and B together): Not now, Deny and Cancel end it as in A (folded to a line, the agent told, no asking again until your next message). A failed browser step keeps the card as in B, with Try again; the agent hears only once you succeed or give up. A card left open for a day folds to “Not answered”, and the agent is told.

## 6. On your other machines, and in the web app: A. The same card wherever you look; it says which machine

*Setting things up in the thread*

**Today:** A login for an account on another machine runs there: a browser login’s page opens on the device you’re using, and its callback reaches the machine through agentZ (as logins over SSH do today, `tests/browser.rs`). The web app shows the same thread cards as the app. A tool call naming another machine goes through the app, so it works only while the app is open.

**A. The same card wherever you look; it says which machine** (from today’s logins on other machines, and the MCP sign-in round’s web-app topic): Every app and web app showing the thread shows the card; the first answer wins and the others fold. The card names the machine it acts on when that’s not the thread’s (“on proton”, “This Mac’s settings”). Browser steps open on the device you answer from; the callback reaches the machine through agentZ, as logins on other machines do. In the web app, where a page on 127.0.0.1 can’t reach your phone, the step asks you to paste back the address the browser ended on, as the MCP sign-in round’s web topic does.

## 7. The tools: one per action, grouped, a settings tree, or found by search: D. Found by search, run through one tool

*What agents get*

**Today:** 36 tools, one per action, each with its own schema (`tools/definitions.rs`), the biggest `agentz_design_publish` (6,300 characters) and `delegate_task` (5,400). The same list goes to every session. t3code has 102 tools: Claude gets them all (its ToolSearch defers them), Antigravity and Copilot get four plus `tool_search` and `tool_call`, and t3code fails CI when its list grows past 64,033 bytes. The image: Settings › MCP Servers today, where agentZ’s own tools are the built-in “agentz” server.

**D. Found by search, run through one tool** (from t3code (tool_search and tool_call, its deferred tools)): The new tools are written one per action (as A, small and plain) but not declared. Declared are today’s tools plus `agentz_tool_search` (“find agentZ’s tools for agents, accounts, skills, MCP servers, machines, sharing, settings…”), which returns up to 10 tools with their schemas, and `agentz_tool_call` (name and arguments), which runs any of them. Claude Agent gets them all as ordinary tools, since its own ToolSearch already defers them. Today’s largest tools (design publish, artifacts, workspaces) can move behind the search too.

## 8. How agents learn the tools exist, and when to use them: A. A short paragraph in agentZ’s instructions

*What agents get*

**Today:** agentZ adds its instructions block (“## agentZ orchestration”, about 3,100 characters) to the first prompt of every session, and again after compaction: when to delegate, how to wait, workspaces, other machines. The MCP server sends its own instructions too (about 2,900 characters). Neither mentions settings. t3code’s block has one line for this kind of thing: “Adding or changing an MCP server for T3 Code’s agents: t3_mcp_server_update, never settings.json.”

**A. A short paragraph in agentZ’s instructions** (from t3code’s orchestration instructions): Five lines added to the block (about 600 characters), and the same in the MCP server’s instructions: what agentZ can set up, to use its tools and never files or commands, to search for them, that a card may need the user, and to act only on the user’s own words. Each tool’s description repeats the last rule.

## 9. Settings the app keeps: A. The server asks the app, as relayed calls do

*What agents get*

**Today:** Calls naming another machine already go through the app: the server sends `Event::RelayToolCall` to the last app that connected, and waits for `Request::RelayToolResult`; it works only while an app is open. The app only forwards them to the other server; it never does anything itself. The image: Settings › General, whose Updates, Projects and Keep running rows are all the app’s (the red line under Keep running is the test stand-in for the boot service).

**A. The server asks the app, as relayed calls do** (from agentZ’s relay (tools/relay.rs), reversed): Tools for the app’s settings are answered by the app: the server sends the call to an open app (the one you used last), which changes its setting, pushes it to every server as today, and answers. With no app open anywhere, the tool fails: “agentZ isn’t open on any of your devices; this setting is kept by the app.” Keep running and adding a machine over SSH work the same way, since the app runs them.

## 10. Which actions run, which ask you first, which stay yours: A. By what it does

*Approvals*

**Today:** Today’s tools never ask: an agent may start threads, message them, run commands and type into terminals as you could, within its thread’s project and with no more room than its thread. Deleting threads and answering permissions are left to you (there’s no tool). t3code has no approval card for its settings tools; it lets only threads in full-access or default mode change settings. Zed asks for every tool by default, and always asks before an edit to its settings files. The image: Settings › Sharing on This Mac, whose switches each expose the machine.

**A. By what it does** (from Zed (always asks before editing its own settings), with agentZ’s rule that deleting threads stays yours): Fixed for each action, by its kind (the table). Changes that stay on your machines and undo easily run; anything that exposes a machine, copies a login, removes something or spends runs only after your yes; a few stay yours alone. Logins, sign-ins and keys are always their own cards.

## 11. Remembering a yes: A. No always: every one asks every time

*Approvals*

**Today:** Agents’ own permissions offer their own “always” choices (Claude Agent’s “Yes, and don’t ask again for npm test commands”), which the agent keeps. Zed offers “Always for ” in its dropdown and keeps it in `agent.tool_permissions`; t3code has no always-allow at all (“T3 Code prompts you every time”).

**A. No always: every one asks every time** (from t3code (“There is no always allow option”)): The cards have Deny and Allow only. What asks is rare and serious (exposing, copying, removing, spending), so it always asks.

## 12. Which threads may use them: C. B, and another machine’s thread always asks

*Approvals*

**Today:** Every session gets the same 36 tools; chats get fewer (23) and relayed calls fewer still, checked when called. A subthread can do what its parent can, never more. A call naming another machine runs there as a relayed call; its server knows it came from elsewhere, not from which thread.

**C. B, and another machine’s thread always asks** (from B, with agentZ’s relayed calls): As B, and a call that changes a machine other than the thread’s own shows a yes card even for what runs without one at home, naming both (“A thread on devbox1 wants to change This Mac”). Logins, sign-ins and keys are cards anyway.

## 13. Guards against prompt injection: A. The yes card for what exposes or copies

*Safety · pick any*

**Today:** Today’s tools can’t change settings, so there’s nothing to guard beyond the thread’s project and its mode. agentZ already marks what agents start (“Started by the agent in …”) and keeps them to no more room than their thread. t3code’s rule: injection within the agent’s mode is the agent’s concern; going above it is t3code’s.

**A. The yes card for what exposes or copies** (from Zed (settings edits always ask)): Topic 10’s Asks tier never runs without your yes, whatever the agent was told, and never offers “always”. The card says what it opens or copies in plain words, so an odd request is obvious.

## 14. Where you see what agents changed, and undo it: C. B, and Undo on the row

*Safety*

**Today:** Nothing keeps it. Threads an agent started say so on their card; messages an agent sent show who sent them. Everything else is only in the calling thread’s own tool rows. The sidebar has Undo for its own actions (snooze, archive, unpin), and t3code has nothing of the kind.

**C. B, and Undo on the row** (from B, with the sidebar’s Undo): As B, and each row that changed something ends in Undo (beside its result) for as long as it can be undone; the page shows it too.

## 15. The CLI’s thread id: A. A per-session token for the CLI too

*Safety*

**Today:** The MCP bridge and MCP-over-ACP carry a per-session credential, so the server knows the thread for certain. The CLI carries only `AGENTZ_THREAD_ID` (`ToolCaller::Thread`), or no thread at all from a terminal (`ToolCaller::Directory`).

**A. A per-session token for the CLI too** (from the MCP bridge’s credential): Agents’ shells get `AGENTZ_TOOL_TOKEN`, the same per-session credential the bridge has, in place of the bare thread id; `call` sends it. Calls with no token (a terminal you opened) may read and run today’s tools, never the changing ones.

## 16. Secrets in a tool’s arguments: A. Secret fields only through the key card

*Safety*

**Today:** Only you set them, in Settings’ fields; an API-key login goes to the agent through ACP and agentZ doesn’t store it. The Secrets round (`design/secrets`) is designing `request_secret`: a private card that takes a value the agent never sees.

**A. Secret fields only through the key card** (from the Secrets round’s request_secret (t3code’s private card)): Tools take a secret field by name only (“OPENAI_API_KEY: ask the user”); agentZ shows the Secrets round’s card and stores what you type where the setting keeps it. A value that looks like a key in an argument is refused (“Ask for it with a key card; don’t pass secrets”).
