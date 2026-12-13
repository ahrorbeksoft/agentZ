# Secret requests: design decisions

Picked on the design board (`design/secrets/`, see `design/README.md`). Each section is the spec for that part: build the picked option as described, with the comments applied. Generated from `choices.json`; don't edit by hand.

## 1. The card in the thread: Not decided yet

*The card*

**Today:** No tool asks for a secret. An agent can ask in chat, and the user pastes the value into a message; or through an ACP form (an MCP server’s elicitation, the mock’s `form`), which agentZ draws as its form card with plain text fields. Either way the value goes into the agent’s context, its vendor’s logs and its session files, and agentZ’s transcript keeps it: in the message, or on the row of a form tied to a tool call (`ToolAnswer::Answered`, “You answered: …”). The only masked field in the app is the API-key login’s (`TextInput::masked`, with Show Key).

## 2. Several values at once: Not decided yet

*The card*

**Today:** An ACP form can have several fields, each a plain text input.

## 3. The page to get it from: Not decided yet

*The card*

**Today:** A form card shows its message as text; a link in it is plain text. A page an agent asks to open (an ACP URL elicitation) has its own card with an Open button.

## 4. The masked field and paste: Not decided yet

*The card*

**Today:** agentZ’s `TextInput` can be masked: a dot a character, copy and cut off, paste on. Only the API-key login uses it, with an eye button (Show Key, Hide Key) and the input cleared once it’s sent.

## 5. What stays once it’s answered: Not decided yet

*The card*

**Today:** An answered question becomes its tool’s row with the answer under it (“Asked: …”, then the answers). A form’s answer stays on its row.

## 6. How the agent uses the value: Not decided yet

*Delivery*

**Today:** Nothing exists. agentZ’s tools that run things are `agentz_command_run` and `agentz_terminal_start`; agents mostly use their own shell tool. Every agent gets `AGENTZ_THREAD_ID`, `AGENTZ_SOCKET` and `AGENTZ_BIN_PATH` in its environment, fixed when it starts.

## 7. A secret the user already pasted in chat: Not decided yet

*Delivery*

**Today:** Nothing guides it. A delegated task’s prompt is saved with the task, shown in the subthread and sent to its agent.

## 8. What’s kept about a request: Not decided yet

*Delivery*

**Today:** agentZ’s transcript (`transcripts/<id>.json`, 0600) keeps every tool call’s input (`raw_input`) and its output text, and a form’s answer when it’s tied to a tool call. `agentz_thread_read`, a handoff to another agent and Markdown export all read from it. `server.log` never logs tool calls or their arguments. A pending form lives in memory only.

## 9. How long the file lasts: Not decided yet

*Storage*

**Today:** Nothing like it. Server state survives an update (`agentz-server update` hands off to the new binary); files in the data folder survive a restart.

## 10. Which machine, and answering from elsewhere: Not decided yet

*Storage*

**Today:** The app connects to each machine’s server itself: a local socket (0600), SSH, or this network and Tailscale with TLS pinned at pairing; the web app over `wss://` through `tailscale serve` (TLS ends at tailscaled on that machine, then loopback) or `ws://127.0.0.1`. Servers never talk to each other. A thread’s cards render from its own server’s state, and answers go back over the same connection.

## 11. Remembering a secret for next time: Not decided yet

*Storage*

**Today:** agentZ keeps API keys for accounts in their folders (0600) and has a Keychain wrapper (gpui_apple) the server doesn’t use. It runs no secret manager.

## 12. A subthread asks: Not decided yet

*Who and when*

**Today:** A subthread’s permission shows in its parent’s conversation too (`render_subthread_permissions`), and the parent shows Pending Approval. A subthread’s question shows only in the subthread; the parent’s agent is woken (“Delegated task 3 is blocked on a question…”) and may answer it with `agentz_pending_request` when the answer follows from the user’s instructions. Subthreads make no sound or notification; their requests show on their top-level thread.

## 13. While it waits: Not decided yet

*Who and when*

**Today:** A question or form waiting shows as Awaiting Input (purple) on the thread’s card in the sidebar, in the title bar’s Waiting list, as a system notification “Waiting for your input” while agentZ isn’t in front, and with the input sound (Always by default). `agentz_thread_list` reports `waiting_for_input`; the machine may sleep while a thread only waits on the user.

## 14. Declined, timed out, cancelled: what the agent reads: Not decided yet

*Who and when*

**Today:** A declined form returns ACP’s `decline` with no words; agents often ask again in chat.

## 15. How long the card waits: Not decided yet

*Who and when*

**Today:** `agentz_thread_wait` waits 10 minutes by default and 60 at most (`DEFAULT_WAIT`, `MAX_WAIT`); a waiting call ends when its client goes (the agent cancelled it, its bridge died). t3code raised Claude’s and Codex’s MCP tool timeouts to 65 minutes for this tool; whether every agent agentZ runs waits that long isn’t verified.
