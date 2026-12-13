# Secret requests: design decisions

Picked on the design board (`design/secrets/`, see `design/README.md`). Each section is the spec for that part: build the picked option as described, with the comments applied. Generated from `choices.json`; don't edit by hand.

## 1. The card in the thread: A. agentZ’s card, t3code’s contents

*The card*

**Today:** No tool asks for a secret. An agent can ask in chat, and the user pastes the value into a message; or through an ACP form (an MCP server’s elicitation, the mock’s `form`), which agentZ draws as its form card with plain text fields. Either way the value goes into the agent’s context, its vendor’s logs and its session files, and agentZ’s transcript keeps it: in the message, or on the row of a form tied to a tool call (`ToolAnswer::Answered`, “You answered: …”). The only masked field in the app is the API-key login’s (`TextInput::masked`, with Show Key).

**A. agentZ’s card, t3code’s contents** (from agentZ’s form card (elicitation_card.rs) with t3code’s SecretRequestCard.tsx inside): The card frame questions and forms already use (header, body, footer), with a lock in the header. Inside, t3code’s: what it’s for and where to get it, an Open button for the page, one masked field with Save securely beside it, and a footer saying where the value goes, with Decline. The tool’s row stays hidden while the card shows, as a question’s does.

## 2. Several values at once: A. One card with a field each

*The card*

**Today:** An ACP form can have several fields, each a plain text input.

**A. One card with a field each** (from t3code request_secret’s fields (1 to 8, each masked unless secret: false)): Each value has its label and its own field; one that isn’t secret (an email) shows what’s typed. Save securely moves to the footer and saves them all; each value goes to its own file.

## 3. The page to get it from: A. An Open button, the address under it

*The card*

**Today:** A form card shows its message as text; a link in it is plain text. A page an agent asks to open (an ACP URL elicitation) has its own card with an Open button.

**A. An Open button, the address under it** (from t3code SecretRequestCard (url, “Open {host}”)): The tool’s `url` (http or https only) becomes “Open dash.cloudflare.com”, which opens the browser; the full address shows under it so the user sees where it goes. Without `url`, the one link in the reason is used.

## 4. The masked field and paste: A. Dots, with Show

*The card*

**Today:** agentZ’s `TextInput` can be masked: a dot a character, copy and cut off, paste on. Only the API-key login uses it, with an eye button (Show Key, Hide Key) and the input cleared once it’s sent.

**A. Dots, with Show** (from agentZ’s API-key login (TextInput::masked, Show Key); t3code’s field): Dots as the value is typed or pasted (⌘V), with the eye to show it and hide it again. Copy and cut stay off while masked. The field is cleared as it’s sent. Password managers are told not to fill it.

## 5. What stays once it’s answered: B. The row, and when the file goes

*The card*

**Today:** An answered question becomes its tool’s row with the answer under it (“Asked: …”, then the answers). A form’s answer stays on its row.

**B. The row, and when the file goes** (from t3code’s row, with agentZ’s file lifetime (topic Lifetime)): As A, with when the value’s file is deleted (“kept until 15:42 tomorrow”), and, on hover, Delete now, which deletes the file at once. After that, “Deleted”.

## 6. How the agent uses the value: A. A private file its commands read

*Delivery*

**Today:** Nothing exists. agentZ’s tools that run things are `agentz_command_run` and `agentz_terminal_start`; agents mostly use their own shell tool. Every agent gets `AGENTZ_THREAD_ID`, `AGENTZ_SOCKET` and `AGENTZ_BIN_PATH` in its environment, fixed when it starts.

**A. A private file its commands read** (from t3code request_secret delivery: "file"): The thread’s server writes the value to an owner-only file (`0600` in a `0700` folder in its data folder) and the tool returns only its path. The agent reads it inside the command that needs it: `CLOUDFLARE_API_TOKEN="$(cat "$file")" wrangler deploy`, or `sudo -S -p '' apt-get install -y … < "$file"`. The tool’s description and instructions say never to print or copy it. agentZ has no tool that takes a reference yet, so this is the only delivery at first.

## 7. A secret the user already pasted in chat: A. Save it to a file with value

*Delivery*

**Today:** Nothing guides it. A delegated task’s prompt is saved with the task, shown in the subthread and sent to its agent.

**A. Save it to a file with value** (from t3code request_secret value (“Pasted in this thread; no card.”)): `request_secret` with `value` shows no card: it writes the value to the same private file and returns its path, which the agent passes to the subthread or the script in place of the secret. agentZ hides `value` in the tool call it keeps (topic What’s kept).

## 8. What’s kept about a request: A. The request and its outcome; value hidden

*Delivery*

**Today:** agentZ’s transcript (`transcripts/<id>.json`, 0600) keeps every tool call’s input (`raw_input`) and its output text, and a form’s answer when it’s tied to a tool call. `agentz_thread_read`, a handoff to another agent and Markdown export all read from it. `server.log` never logs tool calls or their arguments. A pending form lives in memory only.

**A. The request and its outcome; value hidden** (from t3code (only status is recorded), plus hiding value, which agentZ needs because it keeps raw input): Kept: the request (label, reason, page, field names), who answered and when, the outcome, and the file’s path. Never kept: the value, in the transcript, the log, the thread’s state sent to apps or a handoff. The tool call’s input keeps every argument but `value`, shown as “(hidden)”. The value reaches the server once, from the card, and lives only in the file. Errors never repeat what was typed.

## 9. How long the file lasts: B. 24 hours, or sooner

*Storage*

**Today:** Nothing like it. Server state survives an update (`agentz-server update` hands off to the new binary); files in the data folder survive a restart.

**B. 24 hours, or sooner** (from t3code’s 24 hours, plus agentZ’s thread lifecycle): As A, but deleted at once when the thread is archived or deleted, or when the user clicks Delete now on its row (topic What stays). A server that’s stopped deletes overdue files when it starts.

## 10. Which machine, and answering from elsewhere: A. Only on the thread’s machine, from any app

*Storage*

**Today:** The app connects to each machine’s server itself: a local socket (0600), SSH, or this network and Tailscale with TLS pinned at pairing; the web app over `wss://` through `tailscale serve` (TLS ends at tailscaled on that machine, then loopback) or `ws://127.0.0.1`. Servers never talk to each other. A thread’s cards render from its own server’s state, and answers go back over the same connection.

**A. Only on the thread’s machine, from any app** (from agentZ’s connections, as every answer goes): The card shows wherever the thread does: the app on any machine, the web app. Save sends the value over that machine’s connection, already encrypted, to the thread’s server, which writes the file there, where the agent’s commands run. The app keeps nothing and clears the field. No other machine ever has it.

## 11. Remembering a secret for next time: A. Never: each request asks

*Storage*

**Today:** agentZ keeps API keys for accounts in their folders (0600) and has a Keychain wrapper (gpui_apple) the server doesn’t use. It runs no secret manager.

**A. Never: each request asks** (from t3code without a secret provider set up): Every request is answered fresh; nothing outlives its file.

## 12. A subthread asks: B. In the parent too, as permissions are

*Who and when*

**Today:** A subthread’s permission shows in its parent’s conversation too (`render_subthread_permissions`), and the parent shows Pending Approval. A subthread’s question shows only in the subthread; the parent’s agent is woken (“Delegated task 3 is blocked on a question…”) and may answer it with `agentz_pending_request` when the answer follows from the user’s instructions. Subthreads make no sound or notification; their requests show on their top-level thread.

**B. In the parent too, as permissions are** (from agentZ’s subthread permissions (render_subthread_permissions), with t3code’s user-only rule): The card shows in the subthread and in its parent’s conversation, headed “Deploy staging asks”, and can be answered in either; answered in one, it goes from both. The value goes to the subthread’s file on the subthread’s machine. As in A, no agent can read or answer it.

## 13. While it waits: A. As a question does

*Who and when*

**Today:** A question or form waiting shows as Awaiting Input (purple) on the thread’s card in the sidebar, in the title bar’s Waiting list, as a system notification “Waiting for your input” while agentZ isn’t in front, and with the input sound (Always by default). `agentz_thread_list` reports `waiting_for_input`; the machine may sleep while a thread only waits on the user.

**A. As a question does** (from agentZ’s Awaiting Input (t3code’s Input, herdr’s states)): Everything a waiting question does: Awaiting Input on the thread and in the Waiting list, the notification, the sound. The server counts a waiting secret request as awaiting input.

## 14. Declined, timed out, cancelled: what the agent reads: A. t3code’s notes

*Who and when*

**Today:** A declined form returns ACP’s `decline` with no words; agents often ask again in chat.

**A. t3code’s notes** (from t3code SECRET_REQUEST_UNSAVED_NOTE, worded for agentZ): Each ending returns `{"status": …, "note": …}`. Declined: the user chose not to; don’t ask again in chat or another way; say what’s blocked and go on without it. Cancelled (the turn was stopped, or the user sent a message that ended it): ask again with a new `clientRequestId` only if still needed. Timed out: don’t ask in chat; ask again only if still needed.

## 15. How long the card waits: A. 10 minutes, up to an hour

*Who and when*

**Today:** `agentz_thread_wait` waits 10 minutes by default and 60 at most (`DEFAULT_WAIT`, `MAX_WAIT`); a waiting call ends when its client goes (the agent cancelled it, its bridge died). t3code raised Claude’s and Codex’s MCP tool timeouts to 65 minutes for this tool; whether every agent agentZ runs waits that long isn’t verified.

**A. 10 minutes, up to an hour** (from t3code (timeoutMs: default 10 min, 1 s to 60 min)): The card waits 10 minutes unless the agent asks for longer (`timeoutMs`, at most 60 minutes), then returns `timed_out`. The card closes as “No answer in time”. Stopping the turn, or the user sending a message that ends it, closes it as `cancelled`.
