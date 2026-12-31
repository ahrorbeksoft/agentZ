"""A minimal ACP agent over stdio, used by agent_thread's tests.

It answers initialize and session/new, and replies to every prompt by streaming
"Echo: <prompt>" and a completed tool call, then ending the turn. A prompt of
"permission" first asks the client for permission and reports the chosen option.
A prompt of "cli <tool> <json arguments>" runs the agentZ CLI its environment names
(AGENTZ_BIN_PATH) and replies "CLI: <output>". A prompt of "mcp" starts the first stdio MCP server given in session/new (or
session/load), calls its first tool, and replies "MCP: <tool result>"; "mcp <tool>
<json arguments>" calls that tool instead. With MOCK_MCP_ACP set, it announces that it takes
MCP servers on the ACP connection (MCP-over-ACP), and calls the first of those it's given with
`mcp/message` requests instead; "mcp-cancel <tool> <json arguments>" then cancels the call
(`$/cancel_request`) as soon as it's sent, and replies "MCP: error <code>" with the answer, and
"mcp-progress <tool> <json arguments>" replies "MCP: progress <count>", how many times the call
said it was still at work.
"mcp-reported <count> <tool> <json arguments>" is "mcp" with the call made that many times, each
reported first, as agents do. What's sent into the turn meanwhile is taken in once it ends.
"secret <json arguments>" calls agentZ's `agentz_secret_request` that way, reporting the call as Claude
Agent does (titled `mcp__agentz__agentz_secret_request`, the arguments as `rawInput`), and replies
"Secret: <status>"; once saved, with each file's length and SHA-256 ("Secret: saved, 7
characters, sha256 …", by field with `fields`), never the value. "secret-cancel <json>" cancels
the call as soon as it's sent, as "mcp-cancel" does (to a stdio server, with MCP's
`notifications/cancelled` once a `give-up` file is in the session's folder, and goes on with
its turn until an `end-turn` one is: "Secret: gave up"). The message agentZ sends once the user answers a
card its call no longer waits on is answered with "Secret: …" too. A prompt of "background" ends its turn at
once, then goes on streaming a "." every half second for six seconds, as Claude Agent's
background tasks report after the turn, and ends that with a usage update with its cost, as
Claude Agent ends each result. "workflow [seconds] [delay]" runs a workflow of three agents as Claude Code does,
written down in the agent's home (`mock_workflow.py`). "background-task [seconds]" runs a command in the background
for a second (or the seconds given) and ends its turn. Once the command is done, it says so a
word at a time with no prompt, as Claude Agent goes on when a background task ends (reporting
that it runs, then `idle`, on ACP v2), and ends with a usage update with its cost. On ACP v2
its tool call runs until the command ends, and every `idle` lists the command in `background`
by its terminal, as Claude Agent does. The command is `sleep <seconds>`, a timer; with
"server" it's `npm run dev`, which the agent leaves running, with "monitor" one it watches with
Claude's Monitor tool, whose result names no id, and with "unstoppable" it refuses to stop it.
"background-task [seconds] limit" uses the account's limit up as its turn ends, which fails
with "Usage limit reached", the command still running. "leave-running <command>" runs a shell
command in a session of its own, as Claude Code runs each, leaves it, saying nothing of it on
ACP but "Left running: <pid>.", and ends its turn. "subagents [seconds]" runs two
subagents at once, as Claude Agent does: to clients that take ACP's subagent sessions
(`clientCapabilities.subagents`) it runs them in those (`subagent_update`, with each prompt a
`session_message`), sending their searches, reads and reports in their own sessions, a step
every 0.2 seconds (or the seconds given); to others, each is one completed call with its
report. "subagents permission" has the first ask for permission in its session first, and
"subagents resume" then sends the first another message, which sets it working again.
"subagent-stop" runs one in ACP's sessions that searches until `session/cancel` stops it.
"proxy" names the proxy variables it was started with ("Proxy: <HTTPS_PROXY> <HTTP_PROXY>
<https_proxy> <http_proxy>", "none" for each unset), and "connect <host>" CONNECTs to
<host>:443 through HTTPS_PROXY with its credentials, replying "Connected: <host>" once the
proxy answers 200 and trying again every 0.2 seconds until then, as an agent does when its
vendor can't be reached, until the turn is cancelled. Its `--status`, `--usage` and `--login`
runs note HTTPS_PROXY, when set, in `proxies` in MOCK_HOME ("usage <url>").
A prompt of "refuse" ends its turn as refused (stop reason `refusal`), with nothing said, and
"max-tokens" starts a reply, then ends the turn at its output limit (`max_tokens`).
A prompt of "command-stream [chunks]" runs a command whose output streams in that many chunks
(200 by default), ten lines each, as Claude Agent streams a command's
(`_meta.terminal_output`), then streams a reply as long, a line a chunk, at 2 ms a chunk, and
ends the turn ("command-stream [chunks] permission" asks for permission in place of ending
it; with "gated", the command stops at a tenth of its chunks until a `stream-gate-1` file is in
the session's folder, and halfway until a `stream-gate-2` is, so a test can act on it while
it's surely running). A prompt of "slow" streams
"One two three four five" a word at a time, 200 ms apart, and "think" streams a thought a
word at a time, 500 ms apart, then replies. "stream <chunks> [ms] [tools]" streams a long
reply as an agent does, a few words a chunk, ms apart (20 by default), with that many file
reads (none by default) spread through it, each started, then completed with the file. Its
words go on through the session folder's Markdown files and its reads through the other
files there (up to 12 KB of each), so its turns differ as real ones do; with neither, it
repeats a sentence and 3 KB of made-up code. To a client that takes prompt suggestions,
"suggest [text]" replies, then suggests the text (or "Run the tests") as the next prompt, and
the next prompt withdraws it. To a client that takes ACP's notices, "notice" sends
a warning and a notice of a severity of its own, then replies; to one that takes compaction
updates, "/compact" (its compact command) compacts the context, streaming a summary, and
"compact-fail" fails to. "idle-compact" ends its turn, then on ACP v2 compacts by itself half
a second later (`running`, the compaction, `idle`), as Claude Agent does before its prompt
cache expires; "idle-compact fail" fails to. "write <path> <text>"
writes the text and a newline to the file, relative to the session's folder, and
"delete <path>" removes it. "terminal <command>" runs the command in a client
terminal (ACP's terminal/create), shows it in a tool call, waits for it to exit,
and replies "Terminal <exit code>: <output>", then releases it. "tool-call <json>" reports
the tool call (or array of them) in the JSON as completed, as given (title, kind, rawInput,
content, locations), and ends the turn. "big-tool-calls <count> <bytes>" reports that many
completed commands, each printing that many bytes and "Exit code 0", for a long thread.
"running" starts a command ("sleep 60", or the one
after "running ", which its input names too) that runs until the turn is cancelled, which it
then answers as cancelled, without ending the command's tool call. "ignore-cancel" starts a command the same way, but ignores `session/cancel`, as an
agent retrying a request it can't make may; it answers its prompt only once the next prompt
comes, as having ended. "hang" does the same without sending anything, as an agent whose
requests fail and retry. "network-error" starts a reply, then fails as a turn
does once an agent gives up on a lost connection; sent again, it's echoed. "crash", with a
file named in MOCK_CRASH_FILE that isn't there yet, makes it, starts a reply and exits; the
agent started again echoes it. "late-shell" answers its prompt,
then starts a command with a tool call update and completes it two seconds later, ending with
a usage update with its cost, as OpenCode's shell runs after its turn.

With MOCK_LOGIN_FILE set, sessions need that file to exist (otherwise they fail with
"authentication required" and a pairing code); "mock-login" creates
it, and so does the terminal login "mock-terminal-login", offered to clients that support
terminal logins: it runs this script with `--login`, which waits for Enter, then creates the
file and exits (with MOCK_BROWSER_OPEN set, it first opens a page with `xdg-open`). The other
logins, as real agents offer them:
- "mock-browser-login" (to clients that take URL elicitations) asks the client to open a
  URL, as Codex's device-code login does, and logs in once the client accepts.
- "mock-browser-open-login" (with MOCK_BROWSER_OPEN set) opens a page with `xdg-open` that
  sends the browser back to a callback on 127.0.0.1, as Devin's and Codex's browser logins do,
  and logs in once a request with a `code` arrives there. It fails if `xdg-open` does. With
  MOCK_SESSION_LOGS_IN set too, `session/new` starts this login on its own while it's logged
  out, and waits on it, as Antigravity's does with a login method in its settings.
- "mock-api-key" takes `_meta["api-key"]["apiKey"]`, as Codex's does.
- "mock-gateway" (to clients that set `auth._meta.gateway`) takes `_meta["gateway"]`
  with a `baseUrl`, as Claude Agent's does.
It answers ACP's `auth/status`, and reports every login and logout with `auth/status_update`.

MOCK_HOME is its home, as CLAUDE_CONFIG_DIR is Claude's: with it set, the login
MOCK_LOGIN_FILE asks for is the file `login` there instead. MOCK_API_KEY logs it in whatever
the file says, as an agent's API key variable does, unless it's "refused". In a home, it also
offers "mock-env-key", which logs in with that variable, as a login read from the environment
does. Run with
`--status`, it prints {"logged_in": …} and exits with 1 when logged out, as agents' own status
commands do. With MOCK_OPENS_LOGGED_OUT set, sessions open while it's logged out, as Claude
Agent's do, and their prompts fail with "authentication required" until it's logged in. Run with `--usage`, it prints what agentZ reads of an account: the email, plan and
a 5-hour window, of which each reply in the home uses 10% (kept in `usage` in MOCK_HOME). The
window resets in an hour, or at the time in seconds since the epoch in `resets_at` there, and
once that has passed, none of it is used. While all of it is, prompts fail with "Usage limit
reached", as agents' turns end at their limits. A `windows` file in MOCK_HOME (a JSON array of
{"label", "used_percent", "resets_in", "length"}, the last two in seconds) replaces that window
in `--usage` with those, to show several windows at different paces. An `email` file there
gives the login that email in place of mock@example.com, and while a `usage_fails` file is
there, `--usage` fails (it exits with 1). A `.mock/settings.json`
in MOCK_HOME with a list of `models` offers only those, as an organization's plan offers fewer.

With MOCK_HISTORY set too, each reply writes a line of Claude Code's transcript format to
`projects/<its folder, / as ->/<session>.jsonl` in MOCK_HOME, with the usage of a call on its
current model (1,000 tokens in, 2,000 read from the cache, 100 out), as Claude Code keeps its
history, for Stats to read.

A `limit_resets` file in MOCK_HOME holds how many limit resets the home has, as Codex grants
them: `--usage` reports them, the first expiring in 27 days. `--usage` with
AGENTZ_LIMIT_RESET_ATTEMPT set uses one instead, clearing the window, and prints the outcome
as Codex answers it: {"outcome": "reset"}, "nothingToReset" until the window is full,
"noCredit" without any left, or "alreadyRedeemed" for the attempt that last used one.

Context embedded in a prompt (an ACP resource, such as the handoff agentZ sends with a continued
thread's first message) is named at the end of the echo: "Echo: next [with agentz://handoff]".
So are resource links (their URIs) and images (their MIME types). With MOCK_IMAGES set, it
takes images. A prompt of "image" shows an image in a tool call's output and in its reply.

A prompt agentZ wrapped in its instructions (`<agentz_instructions>…</agentz_instructions>`
then `<user_request>…</user_request>`) runs as the request inside, and is recorded whole, as
agents replay it. "instructions" replies "Instructions: <marks>", a mark for each prompt so far,
itself included: "none" for one without them, "own-subagents" or "delegate-only" for the rule
for subagents they gave, "project:<file>" for a project instructions file it was told to read,
and "off:<skill>" for each project skill it was told not to use ("+" joining them).
"mcp-instructions" asks the MCP server on its ACP connection (`server/discover`) for its
instructions and replies "MCP instructions: <mark>".
"instructions-file" replies "Instructions file: <text>" with what `.mock/AGENTS.md` in
MOCK_HOME says, as an agent whose instructions file agentZ writes reads it.
"variable <name>" replies how long the value of that variable it was started with is ("Variable: 7
characters", or "Variable: none"), never the value.

A prompt of "form" asks the client to fill in a form (a session elicitation) and replies
"Form: <action> <content as JSON>". "question" and "questions" ask one question and two, as
Claude Agent's AskUserQuestion does for JetBrains AIR (an "Asking for your input" tool call,
then a form tied to it, each question followed by its "Other" field), and reply "Answer:
<action> <content as JSON>". "plan" asks to approve a plan as Claude Agent does (a permission
request on an "Approve Plan" tool call showing the plan, with its five choices; "Exited Plan
Mode" once allowed, which moves it from plan mode to default) and replies "Plan: <option>",
and "run-tests" asks to run `npm test` with
Claude Agent's Yes, "Yes, and don't ask again for npm test commands" and No, replying "Ran:
<option>". A No fails the tool call. "make-skill <name>" writes a SKILL.md for a skill of
that name in `.mock/skills` in MOCK_HOME, as an agent leaving a skill it made in its skills
folder does, and replies "Made the skill <name>".
"page" has an MCP tool ask the client to open a page
(a URL elicitation tied to its tool call) and replies "Page: <action>". "relogin" has its
login run out mid-turn: it forgets the login, then opens a login page with `xdg-open` and waits
on its callback (as "mock-browser-open-login" does), as `agy acp` does. Without MOCK_ANTIGRAVITY
the page is another site's, as one a command of the agent's opens (`wrangler login`).

It supports `session/close`, and with MOCK_CLOSED_FILE set, notes each closed session there.
With MOCK_DELETED_FILE set, it deletes sessions (`session/delete`), as Claude Agent does: it
notes each deleted session there and drops it from MOCK_SESSIONS_FILE's, and answers "Resource
not found" for one it deleted already. Its new sessions are then named "session-<pid>", so each
process's differ, as real agents' do.

With MOCK_MCP_HTTP set, it announces that it takes HTTP MCP
servers. A prompt of "mcp-servers" replies "MCP servers: <names>", with "(http)" after the
HTTP ones and "(acp)" after those on the ACP connection, or "MCP servers: none".

With MOCK_CHILD_PID_FILE set, it starts a long `sleep` as an agent starts a worker for each
session, and writes its process id to that file.

Given a path as its argument, it records the session's updates there, for `session/load` to
replay. That history belongs to the login that sent the session's first prompt (its email is
kept in `<path>.login`), and `session/load` fails with "Resource not found" for another login,
as agents keep a session with the account it ran on.

With MOCK_SESSIONS_FILE set, it lists the sessions in that file (`session/list`, two to a
page): a JSON array of ACP session infos, each with an optional "history" of session updates
that `session/load` replays for it. Listing needs a login, as sessions do.

With MOCK_FORK set, it forks sessions (`session/fork`), as Claude Agent does: the fork, named
"<session>-fork", knows the messages of the session it forks from its recorded history, which
"recall" names ("Remembered: hello, build the page"). With MOCK_FORK=fail, forking fails.
It names those a handoff agentZ embedded in a prompt told it too, from the handoff's
`<message from="user">` items.
With MOCK_QUOTA set, it reports its home's 5-hour window over ACP's quota (`mock_quota.py`):
the `quota` capability, `quota/status`, a `quota/status_update` after each reply, and the
quota-exceeded error (-32003, with the pool, meter and reset) at the limit in place of "Usage
limit reached". With MOCK_QUOTA=empty its snapshots have no pools.

With MOCK_NO_LOAD set it can't load sessions though it records a history, as an agent that
forks sessions without `session/load` or `session/resume` can't.

Its `agentInfo` says it's version 1.2.3, or the version in MOCK_AGENT_VERSION.

Its settings are the process's: a new process's sessions, loaded ones too, start on its own,
as Claude Agent's do. A prompt of "settings" replies "Settings: <model> <effort>", the ones
the turn runs on. With MOCK_SLOW_MODEL set, it answers a change of model a moment late, while
it answers other changes at once with the model as it was, as Claude Agent does. Changes of
model go in the order they came, each once the one before is answered. With MOCK_KEEPS_MODEL
(a file) it declines every change of model, answering with its own as it was, and notes each
in that file, a line each.

With MOCK_MODELS_FILE set to a JSON file of a `model` select's options — the array itself,
{"options", "efforts", "speeds"} (the last two maps from value prefix to the model's
Thinking and Speed choices), or a whole recorded session/new — it offers those models in
place of opus/sonnet/haiku, with Thinking and Speed rows as the file says, as Devin's
`model` option works (`mock_models.py`; `test_support/devin_models.json` is Devin's list,
trimmed). A model switch resets Thinking to the effort the value (or a fusion value's
lead) ends in, and Speed to what the model offers, as Devin's do.

With MOCK_SESSION_OPTIONS set (a file), it takes settings with `session/new` (`configOptions`,
ACP's `session/options`), in their order, and leaves alone those that don't fit an option it
offers then; a change of model resets its effort to medium. It notes each setting it took in
that file, a line each: "new model=opus" of `session/new`'s, "set model=opus" of a change.
Without it, `session/new` with settings fails, as they're only for agents that take them.

With MOCK_RESUME set, it resumes sessions (`session/resume`) without replaying them, as agents
that can't load sessions do. With MOCK_RESUME=fail, resuming fails.

With MOCK_ACTIVE_RESUME=fail, on ACP v2, the first resume of a session that's active on the
connection fails, as Claude Agent's does when its folders would change while it works (with
MOCK_ACTIVE_RESUME=login, for want of a login), and the session stays active: the agent goes on with "Still working.", asks a permission and a form
there, a permission for the running subagent of "subagent-stop", if any, and one it cancels.
It says how each was answered, such as " session: allow". Resumed again, it replays its
history, and that subagent's ("Searching."), says that its turn runs on, if one does, and goes
on with " Back." and the subagent with "Searching on.".

With MOCK_SCRIPTS set to a JSON object of prompts and the prompts above they stand for, such
as {"Add a checkout page": "demo"}, those prompts run their scripts, so a demo thread shows a
real-looking prompt.

With MOCK_ACP_V2 set, it speaks ACP v2 to a client that asks for it in `initialize`, as Claude
Agent's v2 surface does (with CLAUDE_AGENT_ACP_EXPERIMENTAL_V2): `auth/login` and
`auth/logout`, `session/resume` with `replayFrom` for a load (replaying whole user messages,
then `replay_complete`),
config options by `configId`, a prompt answered with its message id as it's taken in (after its
`user_message`, and followed by `running`) and its turn ended by an `idle` `state_update`,
tool calls as `tool_call_update`s, plans as `plan_update`s and permission requests about their
`subject`. It reports its state (`idle`) before it answers `session/new` or `session/resume`,
as v2 asks of a resume (and Claude Agent does), so before the client knows a new session's id.
A prompt sent while a turn runs waits for it to end, as Claude Agent queues one, and
a cancel ends it with -32800. Its work once a background task ended is `running` until its
`idle`. With MOCK_ACP_V2=reject, it refuses v2 with -32022, as an agent of v1 only does, and
with MOCK_ACP_V2=mislabeled it answers v2's `initialize` with v1's answer labeled version 2,
as Antigravity 1.5.2 does.

With MOCK_ANTIGRAVITY set to a version (such as "1.5.2" or "agy_acp_server_1.4.0"), it reports
itself as `agy acp` does ("Antigravity ACP Server", of that version), with its modes `default`,
`accept-edits`, `auto` and `plan`, both as modes and as the `mode` option, and refuses any
other mode (`yolo`), as `agy acp` does. Its "mode" prompt names the mode it's in, and
"interaction" asks a question as agy's native questions do, on the permission method with a
tool call id that starts with `interaction_`. From version 1.5.0, a prompt sent while the
"running" prompt runs steers its turn, as `agy acp` does: it answers the running prompt
`end_turn` and carries the turn on under the new one. A prompt that came with agentZ's
`agentz/steered` mark in its `_meta` names it in its echo, as it names context.

For account sync, MOCK_OAUTH_TOKEN logs it in as a long-lived token does Claude Code (unless
it's "refused"), and with it `--usage` reports no email or plan, as `claude auth status` omits
them with a token. Run with `--setup-token`, it makes one as `claude setup-token` does: it
prints a link to approve and then "Your OAuth token (valid for 1 year):" and a token starting
with `mock-oat01-`, and exits; with MOCK_SETUP_TOKEN_FAILS it exits with 1 and no token. Run
with `cli app-server`, it answers as Codex's app-server does: `account/read` with
`refreshToken: true` renews the login in MOCK_HOME's `auth.json` as Codex does (a new access
token, a JWT whose `exp` is an hour on, a new refresh token, `last_refresh` now; it fails
without that file, or with MOCK_RENEW_FAILS), and notes each renewal in `renewals` there.
"""
import json
import os
import re
import subprocess
import sys
import threading
import time
import urllib.error
import urllib.request

LOGIN_FILE = os.environ.get("MOCK_LOGIN_FILE")
if LOGIN_FILE and os.environ.get("MOCK_HOME"):
    LOGIN_FILE = os.path.join(os.environ["MOCK_HOME"], "login")
# Where `session/close` notes the sessions it closed, a line each.
CLOSED_FILE = os.environ.get("MOCK_CLOSED_FILE")
# Where `session/delete` notes the sessions it deleted, a line each.
DELETED_FILE = os.environ.get("MOCK_DELETED_FILE")
# The sessions `session/list` reports.
SESSIONS_FILE = os.environ.get("MOCK_SESSIONS_FILE")
SESSIONS_PER_PAGE = 2
# Prompts that run another prompt's script.
SCRIPTS = json.loads(os.environ.get("MOCK_SCRIPTS") or "{}")
# How much of its 5-hour limit the home has used, in percent: each reply uses 10.
USAGE_FILE = os.path.join(os.environ["MOCK_HOME"], "usage") if os.environ.get("MOCK_HOME") else None
# When the 5-hour window resets, in seconds since the epoch.
RESETS_AT_FILE = (os.path.join(os.environ["MOCK_HOME"], "resets_at")
                  if os.environ.get("MOCK_HOME") else None)
# The windows `--usage` reports instead of its 5-hour one.
WINDOWS_FILE = (os.path.join(os.environ["MOCK_HOME"], "windows")
                if os.environ.get("MOCK_HOME") else None)
# How many limit resets the home has, and the attempt that last used one.
LIMIT_RESETS_FILE = (os.path.join(os.environ["MOCK_HOME"], "limit_resets")
                     if os.environ.get("MOCK_HOME") else None)
LIMIT_RESET_ATTEMPT_FILE = (os.path.join(os.environ["MOCK_HOME"], "limit_reset_attempt")
                            if os.environ.get("MOCK_HOME") else None)
# The email the home's login has, in place of mock@example.com.
EMAIL_FILE = os.path.join(os.environ["MOCK_HOME"], "email") if os.environ.get("MOCK_HOME") else None
# While it's there, `--usage` fails, as a read does when the vendor doesn't answer.
USAGE_FAILS_FILE = (os.path.join(os.environ["MOCK_HOME"], "usage_fails")
                    if os.environ.get("MOCK_HOME") else None)


def stored_login():
    # A key overrides the stored login, refused or not.
    if os.environ.get("MOCK_API_KEY"):
        return os.environ["MOCK_API_KEY"] != "refused"
    if os.environ.get("MOCK_OAUTH_TOKEN"):
        return os.environ["MOCK_OAUTH_TOKEN"] != "refused"
    return not LOGIN_FILE or os.path.exists(LOGIN_FILE)


def set_reset():
    """The time in `resets_at`, if it's still to come."""
    try:
        with open(RESETS_AT_FILE) as file:
            resets_at = int(file.read())
    except (TypeError, OSError, ValueError):
        return None
    return resets_at if resets_at > time.time() else None


def resets_at():
    return set_reset() or int(time.time()) + 3600


def read_text(path):
    try:
        with open(path) as file:
            return file.read().strip()
    except (TypeError, OSError):
        return None


def email():
    return read_text(EMAIL_FILE) or "mock@example.com"


def limit_resets():
    try:
        return int(read_text(LIMIT_RESETS_FILE))
    except (TypeError, ValueError):
        return None


def use_limit_reset(attempt):
    """Codex's `account/rateLimitResetCredit/consume`."""
    if attempt == read_text(LIMIT_RESET_ATTEMPT_FILE):
        return "alreadyRedeemed"
    available = limit_resets() or 0
    if available <= 0:
        return "noCredit"
    # The real Codex had nothing to reset with 3% of its window used.
    if used_percent() < 100:
        return "nothingToReset"
    with open(LIMIT_RESETS_FILE, "w") as file:
        file.write(str(available - 1))
    with open(LIMIT_RESET_ATTEMPT_FILE, "w") as file:
        file.write(attempt)
    for path in (USAGE_FILE, RESETS_AT_FILE):
        try:
            os.remove(path)
        except FileNotFoundError:
            pass
    return "reset"


def stops_at_limit():
    return USAGE_FILE and used_percent() >= 100


def used_percent():
    # Past the reset the file names, the window starts again.
    if RESETS_AT_FILE and os.path.exists(RESETS_AT_FILE) and set_reset() is None:
        for path in (RESETS_AT_FILE, USAGE_FILE):
            try:
                os.remove(path)
            except FileNotFoundError:
                pass
        return 0
    try:
        with open(USAGE_FILE) as file:
            return int(file.read())
    except (TypeError, OSError, ValueError):
        return 0


def note_proxy(run):
    # Which route this run was given, for tests of an account's Network exit.
    if os.environ.get("MOCK_HOME") and os.environ.get("HTTPS_PROXY"):
        with open(os.path.join(os.environ["MOCK_HOME"], "proxies"), "a") as file:
            file.write(f"{run} {os.environ['HTTPS_PROXY']}\n")


def connect_through_proxy(host):
    """CONNECTs to host:443 through HTTPS_PROXY, with its credentials: the proxy's status."""
    import base64
    import socket
    from urllib.parse import urlsplit
    proxy = urlsplit(os.environ.get("HTTPS_PROXY", ""))
    try:
        with socket.create_connection((proxy.hostname, proxy.port), timeout=5) as connection:
            credentials = base64.b64encode(
                f"{proxy.username}:{proxy.password}".encode()).decode()
            connection.sendall((f"CONNECT {host}:443 HTTP/1.1\r\nHost: {host}:443\r\n"
                                f"Proxy-Authorization: Basic {credentials}\r\n\r\n").encode())
            answer = connection.recv(1024).decode(errors="replace")
            return int(answer.split()[1])
    except (OSError, ValueError, IndexError, TypeError):
        return None


if sys.argv[-1] == "--status":
    note_proxy("status")
    print(json.dumps({"logged_in": stored_login()}), flush=True)
    sys.exit(0 if stored_login() else 1)

if sys.argv[-1] == "--usage":
    note_proxy("usage")
    if not stored_login():
        print(json.dumps({"logged_in": False}), flush=True)
        sys.exit(0)
    if USAGE_FAILS_FILE and os.path.exists(USAGE_FAILS_FILE):
        sys.exit(1)
    if os.environ.get("AGENTZ_LIMIT_RESET_ATTEMPT"):
        outcome = use_limit_reset(os.environ["AGENTZ_LIMIT_RESET_ATTEMPT"])
        print(json.dumps({"outcome": outcome}), flush=True)
        sys.exit(0)
    used = used_percent()
    five_hours = {"secs": 5 * 3600, "nanos": 0}
    # A long-lived token doesn't say who it is.
    token_only = bool(os.environ.get("MOCK_OAUTH_TOKEN")) and not os.environ.get("MOCK_API_KEY")
    read = {"logged_in": True, "email": None if token_only else email(),
            "plan": None if token_only else "Pro",
            "windows": [{"label": "5-hour", "used_percent": used,
                         "resets_at": {"secs_since_epoch": resets_at(), "nanos_since_epoch": 0},
                         "length": five_hours}]}
    windows = read_text(WINDOWS_FILE)
    if windows:
        now = int(time.time())
        read["windows"] = [{"label": window["label"], "used_percent": window["used_percent"],
                            "resets_at": {"secs_since_epoch": now + window["resets_in"],
                                          "nanos_since_epoch": 0},
                            "length": {"secs": window["length"], "nanos": 0}}
                           for window in json.loads(windows)]
    if limit_resets():
        expires_at = int(time.time()) + 27 * 24 * 3600
        read["limit_resets"] = {"available": limit_resets(),
                                "next_expires_at": {"secs_since_epoch": expires_at,
                                                    "nanos_since_epoch": 0}}
    print(json.dumps(read), flush=True)
    sys.exit(0)

if sys.argv[-1] == "--setup-token":
    print("Approve the long-lived login at https://example.com/oauth/authorize?code=mock", flush=True)
    if os.environ.get("MOCK_SETUP_TOKEN_FAILS"):
        print("Login was cancelled.", flush=True)
        sys.exit(1)
    import secrets
    print("\nYour OAuth token (valid for 1 year):\n", flush=True)
    print("mock-oat01-" + secrets.token_urlsafe(24), flush=True)
    print("\nStore this token securely.", flush=True)
    sys.exit(0)

if sys.argv[-2:] == ["cli", "app-server"]:
    import base64

    def jwt(exp):
        def encode(value):
            return base64.urlsafe_b64encode(json.dumps(value).encode()).decode().rstrip("=")
        return encode({"alg": "none"}) + "." + encode({"exp": exp}) + ".signature"

    def answer(message, result=None, error=None):
        reply = {"id": message["id"]}
        if error:
            reply["error"] = {"code": -32603, "message": error}
        else:
            reply["result"] = result
        sys.stdout.write(json.dumps(reply) + "\n")
        sys.stdout.flush()

    home = os.environ.get("MOCK_HOME", "")
    auth_path = os.path.join(home, "auth.json")
    for line in sys.stdin:
        message = json.loads(line)
        method = message.get("method")
        if method == "initialize":
            answer(message, {"userAgent": "mock/1.2.3"})
        elif method == "account/read":
            if not os.path.exists(auth_path):
                answer(message, {"account": None, "requiresOpenaiAuth": True})
                continue
            if message["params"].get("refreshToken"):
                if os.environ.get("MOCK_RENEW_FAILS"):
                    answer(message, error="refresh token was already used")
                    continue
                with open(auth_path) as file:
                    auth = json.load(file)
                count = len(read_text(os.path.join(home, "renewals")) or "") + 1
                auth.setdefault("tokens", {})
                auth["tokens"]["access_token"] = jwt(int(time.time()) + 3600)
                auth["tokens"]["refresh_token"] = "rt-renewed-%d" % count
                auth["last_refresh"] = time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime())
                with open(auth_path, "w") as file:
                    json.dump(auth, file)
                with open(os.path.join(home, "renewals"), "a") as file:
                    file.write(".")
            answer(message, {"account": {"type": "chatgpt", "email": email(), "planType": "plus"},
                             "requiresOpenaiAuth": True})
    sys.exit(0)

if sys.argv[-1] == "--login":
    note_proxy("login")
    if os.environ.get("MOCK_BROWSER_OPEN"):
        # As `claude /login` does, before it offers a link to open by hand.
        subprocess.run(["xdg-open", "https://example.com/terminal-login"])
    # Says whether the key reached it, which an account's login leaves out.
    key = " with MOCK_API_KEY set" if os.environ.get("MOCK_API_KEY") else ""
    print(f"Press Enter to log in to the mock agent{key}.", flush=True)
    sys.stdin.readline()
    open(LOGIN_FILE, "w").close()
    print("Logged in.", flush=True)
    sys.exit(0)

if os.environ.get("MOCK_CHILD_PID_FILE"):
    worker = subprocess.Popen(["sleep", "600"])
    with open(os.environ["MOCK_CHILD_PID_FILE"], "w") as file:
        file.write(str(worker.pid))

# Optional path where conversations are recorded so `session/load` can replay them.
HISTORY_PATH = sys.argv[1] if len(sys.argv) > 1 else None
# The email of the login whose session the history is, beside it.
HISTORY_LOGIN_PATH = HISTORY_PATH + ".login" if HISTORY_PATH else None
# The session opened with `session/new` has had no prompt yet.
session_is_new = False
# The user's messages in the session the open one was forked from.
forked_messages = []

LONG_BUILD_OUTPUT = "".join(f"   Compiling page {n}/60\n" for n in range(1, 61))
# A 1×1 PNG, for the "image" prompt.
TINY_PNG = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg=="

next_request_id = 1000
pending = {}
# The "running" prompt, which ends only when it's cancelled.
running_turn = None
# The "ignore-cancel" prompt, which a cancel doesn't end: the next prompt does.
ignoring_turn = None
mcp_servers = []
session_cwd = os.getcwd()
settings = {"model": "sonnet", "effort": "medium", "mode": "default", "fast": False}
# The last late change of model (MOCK_SLOW_MODEL), which the next one waits for: Claude Agent
# applies a session's changes in the order they came (`serializeConfigurationChange`).
late_model_change = None
# Set by logout: sessions then need a login, until the process restarts.
logged_out = False
# Set once a "network-error" prompt has failed, so it goes through when sent again.
network_failed = False
# Whether the client takes ACP's subagent sessions (`clientCapabilities.subagents`).
standard_subagents = False
# Whether the client takes ACP's notices and compaction updates (`clientCapabilities.session`).
takes_notices = False
takes_compaction = False
# Whether the client takes predicted next prompts (`clientCapabilities.session.promptSuggestions`),
# and whether one is offered now: the next prompt withdraws it, as Claude Agent's does.
takes_suggestions = False
suggesting = False
compaction_count = 0
# The subagent of the "subagent-stop" prompt, which works until it's stopped: its session, the
# session it runs under, and the prompt's request id.
stoppable_subagent = None
# Sessions open on this connection, and whether the next resume of one fails
# (MOCK_ACTIVE_RESUME). What it asked since, by request id, with the session that says how
# it was answered.
active_sessions = set()
fails_active_resume = os.environ.get("MOCK_ACTIVE_RESUME") in ("fail", "login")
asked_unresumed = {}
# Background commands still running, by task id: an event set to stop each, and its name.
background_tasks = {}
background_task_count = 0
unstoppable_tasks = set()
# What runs in the background, by session, as v2's `state_update` lists it.
v2_background = {}
# The resources embedded in the prompt being answered.
prompt_resources = []
# What agentZ's instructions said in each prompt so far, as "instructions" names them.
instruction_marks = []
INSTRUCTIONS = re.compile(
    r"<agentz_instructions>\n(.*)\n</agentz_instructions>\n\n<user_request>\n(.*)\n</user_request>",
    re.S)


def instructions_mark(instructions):
    """What agentZ's instructions gave, as "instructions" names each part with "+" between
    them."""
    marks = []
    if "including when the child uses your agent and model" in instructions:
        marks.append("delegate-only")
    if "split off by yourself" in instructions:
        marks.append("own-subagents")
    file = re.search(r"project's instructions are in (\S+); read it first", instructions)
    if file:
        marks.append("project:" + file.group(1))
    for name in re.findall(r"Do not use the (\S+) skill in this project", instructions):
        marks.append("off:" + name)
    return "+".join(marks) or "other"


def offered_models():
    # An account's settings can offer fewer models, as an organization's plan does.
    models = [{"value": "opus", "name": "Opus"}, {"value": "sonnet", "name": "Sonnet"},
              {"value": "haiku", "name": "Haiku"}]
    try:
        with open(os.path.join(os.environ["MOCK_HOME"], ".mock", "settings.json")) as file:
            offered = json.load(file)["models"]
    except (KeyError, OSError, TypeError, ValueError):
        return models
    return [model for model in models if model["value"] in offered] or models


# `agy acp`'s name and version, with MOCK_ANTIGRAVITY.
ANTIGRAVITY = os.environ.get("MOCK_ANTIGRAVITY")
ANTIGRAVITY_MODES = [("default", "Default"), ("accept-edits", "Accept edits"), ("auto", "Auto"),
                     ("plan", "Plan")]

# MOCK_MODELS_FILE's catalog, which replaces the three fixed models, as Devin's `model`
# option does: the sibling module is imported only then, since some tests copy just this
# file. No bytecode: the copy's __pycache__ must not land in the repo's.
if os.environ.get("MOCK_MODELS_FILE"):
    sys.dont_write_bytecode = True
    from mock_models import ModelCatalog
    catalog = ModelCatalog(os.environ["MOCK_MODELS_FILE"])
    catalog.seed(settings)
else:
    catalog = None

# ACP's quota (MOCK_QUOTA), from its sibling module, imported only then as the models are.
if os.environ.get("MOCK_QUOTA"):
    sys.dont_write_bytecode = True
    import mock_quota
else:
    mock_quota = None

# Rewind (MOCK_REWIND), which ACP has on v2 only: cursors go to a client that takes rewinds.
MOCK_REWIND = os.environ.get("MOCK_REWIND")
takes_rewind = False
rewind_turn = 0
last_rewind_call = None

# Where it notes the settings its sessions take (MOCK_SESSION_OPTIONS).
SESSION_OPTIONS_FILE = os.environ.get("MOCK_SESSION_OPTIONS")


def antigravity_steers():
    version = (ANTIGRAVITY or "").removeprefix("agy_acp_server_").removeprefix("v")
    try:
        return tuple(int(part) for part in version.split(".")[:3]) >= (1, 5, 0)
    except ValueError:
        return False


def mode_options():
    if ANTIGRAVITY:
        return [{"value": value, "name": name} for value, name in ANTIGRAVITY_MODES]
    return [{"value": "default", "name": "Default"},
            {"value": "plan", "name": "Plan", "description": "Plan before editing"}]


def session_modes():
    return {"currentModeId": settings["mode"],
            "availableModes": [{"id": value, "name": name} for value, name in ANTIGRAVITY_MODES]}


def config_options():
    if catalog:
        models = catalog.options()
        if models and settings["model"] not in [model["value"] for model in models]:
            settings["model"] = models[0]["value"]
        options = [
            {"id": "mode", "name": "Mode", "category": "mode", "type": "select",
             "currentValue": settings["mode"],
             "options": mode_options()},
            {"id": "model", "name": "Model", "category": "model", "type": "select",
             "currentValue": settings["model"],
             "options": models},
            {"id": "thought_level", "name": "Thinking", "category": "thought_level",
             "type": "select", "currentValue": settings.get("thought_level"),
             "options": catalog.effort_options(settings["model"])},
        ]
        speeds = catalog.speed_options(settings["model"])
        if speeds:
            options.append({"id": "speed", "name": "Speed", "category": "model_config",
                            "type": "select", "currentValue": settings.get("speed"),
                            "options": speeds})
        options.append({"id": "fast", "name": "Fast", "type": "boolean",
                        "currentValue": settings["fast"]})
        return options
    models = offered_models()
    if settings["model"] not in [model["value"] for model in models]:
        settings["model"] = models[0]["value"]
    return [
        {"id": "mode", "name": "Mode", "category": "mode", "type": "select",
         "currentValue": settings["mode"],
         "options": mode_options()},
        {"id": "model", "name": "Model", "category": "model", "type": "select",
         "currentValue": settings["model"],
         "options": models},
        {"id": "effort", "name": "Effort", "category": "thought_level", "type": "select",
         "currentValue": settings["effort"],
         "options": [{"value": "low", "name": "Low"}, {"value": "medium", "name": "Medium"},
                     {"value": "high", "name": "High"}]},
        {"id": "fast", "name": "Fast", "type": "boolean", "currentValue": settings["fast"]},
    ]


def apply_config_value(config_id, value):
    """A session/set_config_option. A model switch also resets Thinking and Speed, as
    Devin's does."""
    if catalog and config_id == "model":
        catalog.apply_model(settings, value)
        return
    if SESSION_OPTIONS_FILE and config_id == "model" and settings["model"] != value:
        settings["effort"] = "medium"
    settings[config_id] = value


def note_setting(origin, config_id, value):
    if SESSION_OPTIONS_FILE:
        with open(SESSION_OPTIONS_FILE, "a") as file:
            file.write(f"{origin} {config_id}={value}\n")


def take_new_session_options(entries):
    """`session/new`'s settings. Returns why it refuses the session for them, if it does."""
    if not entries:
        return None
    if not SESSION_OPTIONS_FILE:
        return "configOptions without session/options"
    if v2 and any("type" not in entry for entry in entries):
        return "a value without its type"
    for entry in entries:
        config_id, value = entry["configId"], entry["value"]
        offered = next((option for option in config_options() if option["id"] == config_id), {})
        if offered.get("type") == "boolean":
            fits = isinstance(value, bool)
        else:
            fits = value in [choice["value"] for choice in offered.get("options", [])]
        if fits:
            apply_config_value(config_id, value)
            note_setting("new", config_id, value)
    return None


# Background work writes too.
send_lock = threading.Lock()

# ACP v2 (MOCK_ACP_V2), spoken once `initialize` asked for it.
ACP_V2 = os.environ.get("MOCK_ACP_V2")
v2 = False
# The prompt whose turn runs on v2, as (request id, session id). Prompts sent meanwhile wait in
# the queue, and the next is taken in once the turn ends (from `v2_ready`), except that one sent
# while `running` is in the foreground backgrounds that command and is taken in at once, as a
# steered message reaches Claude Agent.
v2_turn = None
v2_queue = []
v2_ready = []
v2_replayed = 0


def write(message):
    sys.stdout.write(json.dumps(message) + "\n")


def send(message):
    with send_lock:
        for line in (to_v2(message) if v2 else [message]):
            write(line)
        sys.stdout.flush()


def background_field(session_id):
    """v2's `background` list, once the session has run anything there."""
    if session_id in v2_background:
        return {"background": list(v2_background[session_id])}
    return {}


def send_state(session_id, state, **fields):
    """v2's report of the agent's foreground work, as Claude Agent sends it around its own."""
    if state == "idle" and "background" not in fields:
        fields.update(background_field(session_id))
    if v2:
        send({"jsonrpc": "2.0", "method": "session/update", "params": {
            "sessionId": session_id,
            "update": {"sessionUpdate": "state_update", "state": state, **fields}}})


def v2_options(options):
    return [{("configId" if key == "id" else key): value for key, value in option.items()}
            for option in options]


def v2_initialize(result):
    """v2's answer to `initialize`, for the v1 one."""
    capabilities = result["agentCapabilities"]
    prompt = capabilities.get("promptCapabilities") or {}
    mcp = capabilities.get("mcpCapabilities") or {}
    session = {"prompt": {key: {} for key in ("image", "embeddedContext") if prompt.get(key)},
               "mcp": {"stdio": {}, **{key: {} for key in ("http", "acp") if mcp.get(key)}}}
    for key in ("fork", "title", "delete", "options"):
        if key in (capabilities.get("sessionCapabilities") or {}):
            session[key] = {}
    methods = [{"type": method.get("type", "agent"), "methodId": method["id"],
                **{key: value for key, value in method.items() if key not in ("id", "type")}}
               for method in result["authMethods"]]
    return {"protocolVersion": 2, "info": result["agentInfo"],
            "capabilities": {"session": session, "auth": {"status": {}},
                             **({"quota": {}} if "quota" in capabilities else {}),
                             "_meta": result.get("_meta") or {}},
            "authMethods": methods}


def to_v2(message):
    """The v2 messages for a v1 one the mock sends."""
    global v2_turn, v2_replayed
    message = json.loads(json.dumps(message))
    method = message.get("method")
    if method is None:
        if v2_turn is not None and message.get("id") == v2_turn[0]:
            # The prompt was answered as it was taken in: its turn ends with `idle`.
            session_id = v2_turn[1]
            v2_turn = None
            if "error" in message:
                state = {"stopReason": "error", "error": message["error"]}
            else:
                state = message.get("result") or {}
            if v2_queue:
                v2_ready.append(v2_queue.pop(0))
            return [{"jsonrpc": "2.0", "method": "session/update", "params": {
                "sessionId": session_id,
                "update": {"sessionUpdate": "state_update", "state": "idle", **state,
                           **background_field(session_id)}}}]
        result = message.get("result")
        if isinstance(result, dict) and "agentCapabilities" in result:
            message["result"] = v2_initialize(result)
        elif isinstance(result, dict) and "configOptions" in result:
            result["configOptions"] = v2_options(result["configOptions"])
        return [message]
    params = message.get("params") or {}
    if method == "session/update":
        update = params["update"]
        kind = update.get("sessionUpdate")
        if kind == "tool_call":
            update["sessionUpdate"] = "tool_call_update"
        elif kind == "plan":
            params["update"] = {"sessionUpdate": "plan_update", "plan": {
                "type": "items", "planId": "plan", "entries": update["entries"]}}
        elif kind == "user_message_chunk":
            # v2 replays whole messages.
            v2_replayed += 1
            params["update"] = {"sessionUpdate": "user_message",
                                "messageId": f"replayed-{v2_replayed}",
                                "content": [update["content"]]}
        elif kind == "config_option_update":
            update["configOptions"] = v2_options(update["configOptions"])
    elif method == "session/request_permission":
        tool_call = params.pop("toolCall")
        params["title"] = tool_call.get("title") or "Allow this?"
        params["subject"] = {"type": "tool_call", "toolCall": tool_call}
    return [message]


def from_v2(message):
    """The v1 message the mock reads for one sent on v2, or None for a prompt that waits for the
    turn before it."""
    global running_turn, v2_turn
    method = message.get("method")
    params = message.get("params") or {}
    if method == "auth/login":
        message["method"] = "authenticate"
    elif method == "auth/logout":
        message["method"] = "logout"
    elif method == "session/resume" and "replayFrom" in params:
        message["method"] = "session/load"
    elif method == "session/cancel":
        for waiting in [waiting for waiting in v2_queue
                        if waiting["params"]["sessionId"] == params["sessionId"]]:
            v2_queue.remove(waiting)
            send({"jsonrpc": "2.0", "id": waiting["id"],
                  "error": {"code": -32800, "message": "Request cancelled"}})
    elif method == "session/prompt":
        if v2_turn is not None:
            active_id, active_session = v2_turn
            if running_turn == active_id and active_session == params["sessionId"]:
                # Claude Agent takes a message sent into a running command's turn: the command
                # goes on in the background, its turn ends, and the message is taken in at once
                # (agentZ's proxy in front of its Claude Code asks for that: `claude_steering`).
                running_turn = None
                v2_background.setdefault(active_session, []).append(
                    {"type": "terminal", "terminalId": "running-1",
                     "toolCallId": "running-1"})
                send({"jsonrpc": "2.0", "id": active_id,
                      "result": {"stopReason": "end_turn"}})
            if v2_turn is not None:
                v2_queue.append(message)
                return None
        v2_turn = (message["id"], params["sessionId"])
        message_id = f"user-{message['id']}"
        with send_lock:
            write({"jsonrpc": "2.0", "method": "session/update", "params": {
                "sessionId": params["sessionId"],
                "update": {"sessionUpdate": "user_message", "messageId": message_id,
                           "content": params["prompt"]}}})
            write({"jsonrpc": "2.0", "id": message["id"], "result": {"messageId": message_id}})
            write({"jsonrpc": "2.0", "method": "session/update", "params": {
                "sessionId": params["sessionId"],
                "update": {"sessionUpdate": "state_update", "state": "running"}}})
            sys.stdout.flush()
    return message


def incoming():
    """What the client sends, as v1 messages."""
    while True:
        while v2_ready:
            message = from_v2(v2_ready.pop(0))
            if message is not None:
                yield message
        line = sys.stdin.readline()
        if not line:
            return
        message = json.loads(line)
        if v2:
            message = from_v2(message)
            if message is None:
                continue
        yield message


def work_in_background(session_id):
    time.sleep(0.5)
    send_state(session_id, "running")
    for _ in range(12):
        time.sleep(0.5)
        send({"jsonrpc": "2.0", "method": "session/update", "params": {
            "sessionId": session_id, "update": text_chunk("agent_message_chunk", ".")}})
    send_result_cost(session_id)
    send_state(session_id, "idle", stopReason="end_turn")


def compact_when_idle(session_id, fails):
    global compaction_count
    time.sleep(0.5)
    send_state(session_id, "running")
    compaction_count += 1
    compaction = {"sessionUpdate": "compaction_update",
                  "compactionId": f"compaction-{compaction_count}"}
    update(session_id, {**compaction, "status": "in_progress"})
    time.sleep(0.2)
    if fails:
        update(session_id, {**compaction, "status": "failed", "error": "Rate limited."})
    else:
        update(session_id, {"sessionUpdate": "compaction_summary_chunk",
                            "compactionId": compaction["compactionId"],
                            "content": {"type": "text", "text": "The user said hello."}})
        update(session_id, {**compaction, "status": "completed"})
    send_state(session_id, "idle", stopReason="end_turn")


def run_late_shell(session_id):
    """As OpenCode starts a command after its turn ended: a tool call that begins with an update,
    then completes, and the result's cost."""
    time.sleep(0.5)
    send({"jsonrpc": "2.0", "method": "session/update", "params": {
        "sessionId": session_id, "update": {
            "sessionUpdate": "tool_call_update", "toolCallId": "late-shell",
            "title": "Running the sets", "kind": "execute", "status": "in_progress"}}})
    time.sleep(2)
    send({"jsonrpc": "2.0", "method": "session/update", "params": {
        "sessionId": session_id, "update": {
            "sessionUpdate": "tool_call_update", "toolCallId": "late-shell",
            "status": "completed"}}})
    send_result_cost(session_id)


def send_result_cost(session_id):
    """What Claude Agent sends as each result ends, its work after a turn's too."""
    send({"jsonrpc": "2.0", "method": "session/update", "params": {
        "sessionId": session_id, "update": {"sessionUpdate": "usage_update", "used": 1200,
                                            "size": 200_000,
                                            "cost": {"amount": 0.01, "currency": "USD"}}}})


def send_task_update(session_id, payload):
    send({"jsonrpc": "2.0", "method": "session/update",
          "params": {"sessionId": session_id, "update": payload}})


def run_background_task(session_id, task_id, tool_call_id, seconds, stop):
    stopped = stop.wait(seconds)
    background_tasks.pop(task_id, None)
    if v2:
        listed = v2_background.get(session_id, [])
        v2_background[session_id] = [item for item in listed
                                     if item.get("terminalId") != tool_call_id]
        send({"jsonrpc": "2.0", "method": "session/update", "params": {
            "sessionId": session_id,
            "update": {"sessionUpdate": "tool_call_update", "toolCallId": tool_call_id,
                       "status": "failed" if stopped else "completed"}}})
        # The list changed while it's idle.
        send_state(session_id, "idle")
    if stopped:
        return
    send_state(session_id, "running")
    for word in ["The", " command", " finished."]:
        update(session_id, text_chunk("agent_message_chunk", word))
        time.sleep(0.2)
    send_result_cost(session_id)
    send_state(session_id, "idle", stopReason="end_turn")


def start_workflow(request_id, session_id, seconds, delay=0):
    """A Workflow call, which on v1 is over once the run is launched and on v2 with the run."""
    # No cache of it beside the sources.
    sys.dont_write_bytecode = True
    import mock_workflow
    call_id = f"workflow-{request_id}"
    update(session_id, {"sessionUpdate": "tool_call", "toolCallId": call_id, "title": "Workflow",
                        "kind": "other", "status": "in_progress",
                        "_meta": {"claudeCode": {"toolName": "Workflow"}},
                        "rawInput": {"script": mock_workflow.SCRIPT}})

    def content(text):
        return [{"type": "content", "content": {"type": "text", "text": text}}]

    def tell(text, is_over):
        # Claude Agent tells of a run only on v2.
        if not v2:
            return
        if is_over:
            v2_background[session_id] = [item for item in v2_background.get(session_id, [])
                                         if item.get("toolCallId") != call_id]
        update(session_id, {"sessionUpdate": "tool_call_update", "toolCallId": call_id,
                            "title": "Workflow: Look over the checkout",
                            "content": content(text),
                            **({"status": "completed"} if is_over else {})})
        if is_over:
            send_state(session_id, "idle")

    launched = mock_workflow.launch(os.environ["MOCK_HOME"], session_id)
    if v2:
        v2_background.setdefault(session_id, []).append({"type": "tool_call",
                                                         "toolCallId": call_id})
    update(session_id, {"sessionUpdate": "tool_call_update", "toolCallId": call_id,
                        "content": content(launched),
                        **({} if v2 else {"status": "completed"})})
    update(session_id, text_chunk("agent_message_chunk", "Started the workflow."))
    send({"jsonrpc": "2.0", "id": request_id, "result": {"stopReason": "end_turn"}})
    stop = threading.Event()
    threading.Thread(target=mock_workflow.run, daemon=True,
                     args=(os.environ["MOCK_HOME"], session_id, seconds, tell, stop, delay)).start()


def listed_sessions():
    if not SESSIONS_FILE:
        return []
    with open(SESSIONS_FILE) as file:
        return json.load(file)


def load_history(session_id=None):
    for session in listed_sessions():
        if session["sessionId"] == session_id:
            return session.get("history", [])
    if HISTORY_PATH and os.path.exists(HISTORY_PATH):
        with open(HISTORY_PATH) as file:
            return json.load(file)
    return []


def list_sessions(params):
    sessions = [{key: value for key, value in session.items() if key != "history"}
                for session in listed_sessions()
                if params.get("cwd") in (None, session["cwd"])]
    start = int(params.get("cursor") or 0)
    result = {"sessions": sessions[start:start + SESSIONS_PER_PAGE]}
    if start + SESSIONS_PER_PAGE < len(sessions):
        result["nextCursor"] = str(start + SESSIONS_PER_PAGE)
    return result


def delete_session(request_id, session_id):
    deleted = (read_text(DELETED_FILE) or "").splitlines()
    if session_id in deleted:
        send({"jsonrpc": "2.0", "id": request_id,
              "error": {"code": -32002, "message": "Resource not found"}})
        return
    with open(DELETED_FILE, "a") as file:
        file.write(session_id + "\n")
    if SESSIONS_FILE:
        kept = [session for session in listed_sessions() if session["sessionId"] != session_id]
        with open(SESSIONS_FILE, "w") as file:
            json.dump(kept, file)
    send({"jsonrpc": "2.0", "id": request_id, "result": {}})


def record(payload):
    if HISTORY_PATH:
        history = load_history()
        history.append(payload)
        # Whole or not at all: another mock (a task's agent) may read it meanwhile.
        written = f"{HISTORY_PATH}.{os.getpid()}"
        with open(written, "w") as file:
            json.dump(history, file)
        os.replace(written, HISTORY_PATH)


def update(session_id, payload):
    record(payload)
    send({"jsonrpc": "2.0", "method": "session/update",
          "params": {"sessionId": session_id, "update": payload}})


def connect_until_cancelled(request_id, session_id, host):
    # As an agent does when its vendor can't be reached: it tries again until stopped.
    global running_turn
    while running_turn == request_id:
        if connect_through_proxy(host) == 200:
            if running_turn == request_id:
                running_turn = None
                update(session_id, text_chunk("agent_message_chunk", f"Connected: {host}"))
                send({"jsonrpc": "2.0", "id": request_id, "result": {"stopReason": "end_turn"}})
            return
        time.sleep(0.2)


def command_stream(request_id, session_id, words):
    """The "command-stream" prompt: a command's output, then a reply, each in many quick chunks."""
    global next_request_id
    chunks = int(words[1]) if len(words) > 1 and words[1].isdigit() else 200
    call = {"toolCallId": "stream-1", "_meta": {"claudeCode": {"toolName": "Bash"}}}
    update(session_id, {"sessionUpdate": "tool_call", **call, "title": "cargo test",
                        "kind": "execute", "status": "in_progress",
                        "rawInput": {"command": "cargo test"}})
    gates = {chunks // 10: "stream-gate-1", chunks // 2: "stream-gate-2"} if "gated" in words else {}
    started = time.monotonic()
    for chunk in range(chunks):
        if chunk in gates:
            wait_for_file(os.path.join(session_cwd, gates[chunk]))
            # On at the same pace from here.
            started = time.monotonic() - chunk * 0.002
        data = "".join(f"test case_{chunk}_{line} ... ok\n" for line in range(10))
        update(session_id, {"sessionUpdate": "tool_call_update", **call,
                            "_meta": {"terminal_output": {"terminal_id": "stream-1",
                                                          "data": data}}})
        keep_pace(started, chunk + 1, 0.002)
    update(session_id, {"sessionUpdate": "tool_call_update", **call, "status": "completed",
                        "_meta": {"terminal_exit": {"terminal_id": "stream-1",
                                                    "exit_code": 0}}})
    started = time.monotonic()
    for chunk in range(chunks):
        update(session_id, text_chunk("agent_message_chunk",
                                      f"Line {chunk} of the reply, which goes on a while.\n"))
        keep_pace(started, chunk + 1, 0.002)
    send_result_cost(session_id)
    if "permission" in words:
        next_request_id += 1
        pending[next_request_id] = (request_id, session_id, "permission")
        send({"jsonrpc": "2.0", "id": next_request_id, "method": "session/request_permission",
              "params": {"sessionId": session_id,
                         "toolCall": {"toolCallId": "call-2", "title": "Edit .env"},
                         "options": [
                             {"optionId": "allow", "name": "Allow once", "kind": "allow_once"},
                             {"optionId": "deny", "name": "Deny", "kind": "reject_once"}]}})
        return
    send({"jsonrpc": "2.0", "id": request_id, "result": {"stopReason": "end_turn"}})


def wait_for_file(path, limit=60):
    """Waits until `path` exists, or for `limit` seconds."""
    deadline = time.monotonic() + limit
    while not os.path.exists(path) and time.monotonic() < deadline:
        time.sleep(0.02)


def keep_pace(started, steps, seconds):
    """Waits until `steps` steps of `seconds` have passed since `started`. Sleeping `seconds`
    a step went far slower where a short sleep takes longer: macOS coalesces a background
    process's timers to about 20 ms, so 1500 steps of 2 ms took a minute, not 3 seconds."""
    ahead = started + steps * seconds - time.monotonic()
    if ahead > 0:
        time.sleep(ahead)


def text_chunk(kind, text):
    return {"sessionUpdate": kind, "content": {"type": "text", "text": text}}


STREAM_WORDS = ["The checkout", " page now", " reads the", " cart from", " the store,", " sums each",
                " line item", " and rounds", " the total", " once at", " the end.", "\n\n"]
STREAMED_FILE = "".join(f"    let line_{n} = cart.items[{n}].price * quantity;\n" for n in range(60))
# Where "stream" goes on from, through the session folder's files.
stream_position = {"words": 0, "reads": 0}


def stream_sources():
    """The session folder's Markdown split into chunks of a few words, and its other files."""
    try:
        names = sorted(name for name in os.listdir(session_cwd)
                       if os.path.isfile(os.path.join(session_cwd, name)))
    except OSError:
        names = []
    words = []
    for name in names:
        if name.endswith(".md"):
            words += re.findall(r"\S+\s*", read_text(os.path.join(session_cwd, name)) or "")
    chunks = ["".join(words[n:n + 4]) for n in range(0, len(words), 4)]
    return chunks or STREAM_WORDS, [name for name in names if not name.endswith(".md")]


def stream_reply(request_id, session_id, arguments):
    chunks = int(arguments[0]) if arguments else 100
    pause = float(arguments[1]) / 1000 if len(arguments) > 1 else 0.02
    tools = int(arguments[2]) if len(arguments) > 2 else 0
    words, files = stream_sources()
    reads_at = {chunks * (n + 1) // (tools + 1): n for n in range(tools)}
    for index in range(chunks):
        if index in reads_at:
            call_id = f"stream-{request_id}-{reads_at[index]}"
            if files:
                path = files[stream_position["reads"] % len(files)]
                stream_position["reads"] += 1
                text = (read_text(os.path.join(session_cwd, path)) or "")[:12_000]
            else:
                path, text = f"src/checkout/part_{reads_at[index]}.rs", STREAMED_FILE
            update(session_id, {"sessionUpdate": "tool_call", "toolCallId": call_id,
                                "title": f"Read {path}", "kind": "read", "status": "in_progress",
                                "rawInput": {"path": path}, "locations": [{"path": path}]})
            if pause:
                time.sleep(pause)
            update(session_id, {"sessionUpdate": "tool_call_update", "toolCallId": call_id,
                                "status": "completed",
                                "content": [{"type": "content",
                                             "content": {"type": "text", "text": text}}]})
        update(session_id, text_chunk("agent_message_chunk",
                                      words[stream_position["words"] % len(words)]))
        stream_position["words"] += 1
        if pause:
            time.sleep(pause)
    send({"jsonrpc": "2.0", "id": request_id, "result": {"stopReason": "end_turn"}})


def finish_prompt(request_id, session_id, prompt_text, chosen=None):
    global rewind_turn, last_rewind_call
    update(session_id, text_chunk("agent_message_chunk", "Echo: "))
    update(session_id, text_chunk("agent_message_chunk", prompt_text))
    if prompt_resources:
        update(session_id, text_chunk("agent_message_chunk",
                                      f" [with {', '.join(prompt_resources)}]"))
    call_id = f"call-{rewind_turn}" if MOCK_REWIND else "call-1"
    update(session_id, {"sessionUpdate": "tool_call", "toolCallId": call_id,
                        "title": "Read README.md", "kind": "read", "status": "completed"})
    if MOCK_REWIND:
        last_rewind_call = call_id
    if chosen is not None:
        update(session_id, text_chunk("agent_message_chunk", f" (chose {chosen})"))
    if USAGE_FILE:
        with open(USAGE_FILE, "w") as file:
            file.write(str(min(used_percent() + 10, 100)))
        if mock_quota:
            send(mock_quota.update(used_percent(), resets_at()))
    write_history(session_id)
    send({"jsonrpc": "2.0", "id": request_id, "result": {"stopReason": "end_turn"}})


def write_history(session_id):
    """A reply's call, as Claude Code writes it to its transcript (MOCK_HISTORY)."""
    if not (os.environ.get("MOCK_HISTORY") and os.environ.get("MOCK_HOME")):
        return
    # Unique across the agent's restarts, as a real call's ids are.
    call = f"{session_id}-{time.time_ns()}"
    folder = os.path.join(os.environ["MOCK_HOME"], "projects", session_cwd.replace("/", "-"))
    os.makedirs(folder, exist_ok=True)
    line = {"type": "assistant", "sessionId": session_id, "cwd": session_cwd,
            "requestId": f"req-{call}",
            "timestamp": time.strftime("%Y-%m-%dT%H:%M:%S.000Z", time.gmtime()),
            "message": {"id": f"msg-{call}", "model": settings["model"],
                        "content": [{"type": "text", "text": "Echo"}],
                        "usage": {"input_tokens": 1000, "cache_read_input_tokens": 2000,
                                  "cache_creation_input_tokens": 0, "output_tokens": 100}}}
    with open(os.path.join(folder, f"{session_id}.jsonl"), "a") as file:
        file.write(json.dumps(line) + "\n")



def client_request(method, params):
    """Sends a request to the client and reads stdin until its answer arrives."""
    global next_request_id
    next_request_id += 1
    request_id = next_request_id
    send({"jsonrpc": "2.0", "id": request_id, "method": method, "params": params})
    while True:
        reply = json.loads(sys.stdin.readline())
        if reply.get("id") == request_id and "method" not in reply:
            if "error" in reply:
                raise RuntimeError(reply["error"].get("message", "error"))
            return reply["result"]


SUBAGENTS = [
    {"name": "Find where the login view is drawn",
     "prompt": "Find the code that draws the login view in a thread.",
     "steps": [{"title": "Search for \"render_centered\"", "kind": "search"},
               {"title": "Read crates/app/src/agent_login.rs", "kind": "read"},
               {"title": "Read crates/app/src/agent_view.rs", "kind": "read"}],
     "report": "The thread's login is drawn by `AgentLogin::render_centered` in "
               "`crates/app/src/agent_login.rs`."},
    {"name": "Find how Add Account logs in",
     "prompt": "Find how the Add Account dialog logs an account in.",
     "steps": [{"title": "Search for \"LoginLayout::Dialog\"", "kind": "search"},
               {"title": "Read crates/app/src/settings_page.rs", "kind": "read"}],
     "report": "Add Account shows the same login in `LoginLayout::Dialog`."},
]


def session_message(child, sender, message_id, text):
    return {"sessionUpdate": "session_message", "messageId": message_id,
            "senderSessionId": sender, "recipientSessionId": child,
            "content": [{"type": "text", "text": text}]}


def ask_unresumed(session_id, name, method, params):
    """Asks the client something and reads on: how it's answered is said as it comes."""
    global next_request_id
    next_request_id += 1
    asked_unresumed[next_request_id] = (session_id, name)
    send({"jsonrpc": "2.0", "id": next_request_id, "method": method, "params": params})
    return next_request_id


def work_on_unresumed(session_id):
    """What an active session does on, once it couldn't be resumed."""
    def permission(name, asking_session):
        return ask_unresumed(session_id, name, "session/request_permission", {
            "sessionId": asking_session,
            "toolCall": {"toolCallId": f"{name}-call", "title": f"Edit {name}.txt"},
            "options": [{"optionId": "allow", "name": "Allow once", "kind": "allow_once"}]})
    update(session_id, text_chunk("agent_message_chunk", "Still working."))
    permission("session", session_id)
    if stoppable_subagent is not None:
        permission("subagent", stoppable_subagent[0])
    ask_unresumed(session_id, "form", "elicitation/create", {
        "sessionId": session_id, "mode": "form", "message": "Which one?",
        "requestedSchema": {"type": "object", "properties": {"name": {"type": "string"}}}})
    cancelled = permission("cancelled", session_id)
    send({"jsonrpc": "2.0", "method": "$/cancel_request", "params": {"requestId": cancelled}})


def subagent_state(child, state, **fields):
    return {"sessionUpdate": "subagent_update", "sessionId": child,
            "state": {"state": state, **fields}}


def run_standard_subagents(request_id, session_id, pause, asks_permission, resumes):
    """Two subagents at once, as an agent that implements ACP's subagent sessions runs them
    (Claude Agent's, to clients other than AIR): each announced with its title, working and
    stoppable, its prompt a message in its session (the second's streamed in chunks), and idle
    once done. With `resumes`, the first is sent another message once both are done, and works
    again."""
    sessions = [f"subagent-{request_id}-{index}" for index in range(len(SUBAGENTS))]
    for index, (subagent, child) in enumerate(zip(SUBAGENTS, sessions)):
        send_task_update(session_id, {"sessionUpdate": "subagent_update", "sessionId": child,
                                      "title": subagent["name"], "description": "Explore",
                                      "capabilities": {"cancel": {}},
                                      "state": {"state": "running"}})
        if index == 0:
            send_task_update(child, session_message(child, session_id, f"{child}-prompt",
                                                    subagent["prompt"]))
        else:
            words = subagent["prompt"].split(" ")
            for part in [" ".join(words[:3]) + " ", " ".join(words[3:])]:
                send_task_update(child, {"sessionUpdate": "session_message_chunk",
                                         "messageId": f"{child}-prompt",
                                         "senderSessionId": session_id,
                                         "recipientSessionId": child,
                                         "content": {"type": "text", "text": part}})
    if asks_permission:
        send_task_update(session_id, subagent_state(sessions[0], "requires_action"))
        client_request("session/request_permission", {
            "sessionId": sessions[0],
            "toolCall": {"toolCallId": f"{sessions[0]}-edit", "title": "Edit .env",
                         "kind": "edit", "status": "pending"},
            "options": [{"optionId": "allow", "name": "Allow once", "kind": "allow_once"},
                        {"optionId": "deny", "name": "Deny", "kind": "reject_once"}]})
        send_task_update(session_id, subagent_state(sessions[0], "running"))
        send_task_update(sessions[0], {"sessionUpdate": "tool_call_update",
                                       "toolCallId": f"{sessions[0]}-edit",
                                       "status": "completed"})
    for step in range(max(len(subagent["steps"]) for subagent in SUBAGENTS)):
        for subagent, child in zip(SUBAGENTS, sessions):
            if step >= len(subagent["steps"]):
                continue
            call_id = f"{child}-step-{step}"
            send_task_update(child, {"sessionUpdate": "tool_call", "toolCallId": call_id,
                                     "status": "in_progress", **subagent["steps"][step]})
            time.sleep(pause)
            send_task_update(child, {"sessionUpdate": "tool_call_update",
                                     "toolCallId": call_id, "status": "completed"})
    for subagent, child in zip(SUBAGENTS, sessions):
        send_task_update(child, text_chunk("agent_message_chunk", subagent["report"]))
        send_task_update(session_id, subagent_state(child, "idle", stopReason="end_turn"))
        time.sleep(pause)
    if resumes:
        child = sessions[0]
        send_task_update(session_id, subagent_state(child, "running"))
        send_task_update(child, session_message(child, session_id, f"{child}-again",
                                                "Find where it's styled too."))
        send_task_update(child, text_chunk("agent_message_chunk",
                                           "It's styled in the same file."))
        send_task_update(session_id, subagent_state(child, "idle", stopReason="end_turn"))
    update(session_id, text_chunk("agent_message_chunk", "Both subagents are done."))
    send({"jsonrpc": "2.0", "id": request_id, "result": {"stopReason": "end_turn"}})


def start_stoppable_subagent(request_id, session_id):
    """A subagent in ACP's subagent sessions that searches until it's stopped with
    `session/cancel` for its session, after which the turn goes on."""
    global stoppable_subagent
    child = f"subagent-{request_id}-0"
    send_task_update(session_id, {"sessionUpdate": "subagent_update", "sessionId": child,
                                  "title": "Search the whole disk",
                                  "capabilities": {"cancel": {}},
                                  "state": {"state": "running"}})
    send_task_update(child, session_message(child, session_id, f"{child}-prompt",
                                            "Search the whole disk for Rust files."))
    send_task_update(child, {"sessionUpdate": "tool_call", "toolCallId": f"{child}-search",
                             "title": "Search for \"*.rs\"", "kind": "search",
                             "status": "in_progress"})
    stoppable_subagent = (child, session_id, request_id)


def run_subagents(request_id, session_id, pause, asks_permission, resumes=False):
    """Two subagents at once, as Claude Agent runs them: in ACP's subagent sessions to a client
    that takes those, and as tool calls to the rest."""
    if standard_subagents:
        run_standard_subagents(request_id, session_id, pause, asks_permission, resumes)
        return
    for index, subagent in enumerate(SUBAGENTS):
        update(session_id, {"sessionUpdate": "tool_call",
                            "toolCallId": f"agent-{request_id}-{index}",
                            "title": subagent["name"], "kind": "think", "status": "completed",
                            "rawInput": {"description": subagent["name"],
                                         "prompt": subagent["prompt"],
                                         "subagent_type": "Explore"},
                            "content": [{"type": "content", "content": {
                                "type": "text", "text": subagent["report"]}}]})
    update(session_id, text_chunk("agent_message_chunk", "Both subagents are done."))
    send({"jsonrpc": "2.0", "id": request_id, "result": {"stopReason": "end_turn"}})


def logged_in():
    return not logged_out and stored_login()


def log_in():
    global logged_out
    logged_out = False
    if LOGIN_FILE:
        open(LOGIN_FILE, "w").close()


def auth_status():
    """ACP's `auth/status` answer, which `auth/status_update` reports too."""
    if logged_in():
        return {"state": "authenticated",
                "accounts": [{"label": "Mock Pro", "email": email(), "active": True}]}
    return {"state": "unauthenticated"}


def send_auth_status():
    send({"jsonrpc": "2.0", "method": "auth/status_update", "params": auth_status()})


def browser_open_login():
    """Opens the login page, as Devin and Codex do, and waits for the browser to come back to
    the callback it names. Returns why it failed, if it did."""
    import http.server
    import urllib.parse
    codes = []

    class Callback(http.server.BaseHTTPRequestHandler):
        def do_GET(self):
            query = urllib.parse.parse_qs(urllib.parse.urlparse(self.path).query)
            codes.append(query.get("code", [""])[0])
            self.send_response(200)
            self.end_headers()
            self.wfile.write(b"Logged in to the mock agent.")

        def log_message(self, *args):
            pass

    server = http.server.HTTPServer(("127.0.0.1", 0), Callback)
    callback = urllib.parse.quote(f"http://127.0.0.1:{server.server_port}/callback", safe="")
    # `agy acp` logs in with Google.
    page = "accounts.google.com/o/oauth2/v2/auth" if ANTIGRAVITY else "example.com/login"
    url = f"https://{page}?redirect_uri={callback}&state=mock"
    try:
        # Its output mustn't reach stdout, which is the client's.
        opened = subprocess.run(["xdg-open", url], stdout=subprocess.DEVNULL).returncode == 0
    except OSError:
        opened = False
    if not opened:
        server.server_close()
        return "Could not open browser for authentication"
    server.timeout = 120
    server.handle_request()
    server.server_close()
    return None if codes and codes[0] else "The login didn't finish"


def authenticate(request_id, params):
    global logged_out
    method_id = params.get("methodId")
    meta = params.get("_meta") or {}
    error = None
    if method_id == "mock-browser-login":
        answer = client_request("elicitation/create", {
            "mode": "url", "requestId": request_id, "elicitationId": "login-1",
            "url": "https://example.com/device?code=MOCK-1234",
            "message": "Enter code MOCK-1234 to log in to the mock agent."})
        if answer.get("action") == "accept":
            send({"jsonrpc": "2.0", "method": "elicitation/complete",
                  "params": {"elicitationId": "login-1"}})
        else:
            error = f"Login {answer.get('action')}"
    elif method_id == "mock-browser-open-login":
        error = browser_open_login()
    elif method_id == "mock-api-key":
        if not (meta.get("api-key") or {}).get("apiKey"):
            error = "No API key given"
    elif method_id == "mock-gateway":
        if not (meta.get("gateway") or {}).get("baseUrl"):
            error = "No gateway given"
    elif method_id == "mock-env-key":
        if not os.environ.get("MOCK_API_KEY"):
            error = "Set MOCK_API_KEY"
        elif not stored_login():
            error = "The key was refused"
    if error:
        send({"jsonrpc": "2.0", "id": request_id, "error": {"code": -32603, "message": error}})
        return
    if method_id == "mock-env-key":
        logged_out = False
    else:
        log_in()
    send({"jsonrpc": "2.0", "id": request_id, "result": {}})
    send_auth_status()


def ask_form(session_id):
    answer = client_request("elicitation/create", {
        "mode": "form", "sessionId": session_id,
        "message": "How should the mock agent greet you?",
        "requestedSchema": {"type": "object", "required": ["name"], "properties": {
            "name": {"type": "string", "title": "Name", "minLength": 1},
            "tone": {"type": "string", "title": "Tone", "oneOf": [
                {"const": "warm", "title": "Warm"}, {"const": "dry", "title": "Dry"}]},
            "times": {"type": "integer", "title": "Times", "minimum": 1, "maximum": 3},
            "loud": {"type": "boolean", "title": "Loud", "default": False}}}})
    return f"Form: {answer.get('action')} {json.dumps(answer.get('content'), sort_keys=True)}"


QUESTIONS = {
    "question": [
        {"header": "Approach", "question": "How should I port the icon picker?",
         "options": [("Design round first (Recommended)",
                      "Mock it on the board, then build what you pick."),
                     ("Port it as is", "Copy Zed's picker without changes.")]},
    ],
    "questions": [
        {"header": "Test runner", "question": "Which test runner should the tests use?",
         "options": [("Vitest", "Already used by src/cart: fast, runs in watch mode."),
                     ("Jest", "What the rest of the app uses.")]},
        {"header": "Cases", "question": "Which cases should the tests cover?", "multi": True,
         "options": [("Empty cart", ""), ("Discounts", "Percent and fixed amounts."),
                     ("Rounding", "Totals that end in half a cent."), ("Currencies", "")]},
    ],
}


def ask_questions(request_id, session_id, questions):
    """Asks as Claude Agent's AskUserQuestion does for JetBrains AIR: a tool call, then a form
    tied to it, each question's choices followed by an "Other" field for an answer of one's
    own."""
    call_id = f"ask-{request_id}"
    update(session_id, {"sessionUpdate": "tool_call", "toolCallId": call_id,
                        "title": "Asking for your input", "kind": "other", "status": "pending",
                        "content": [{"type": "content", "content": {
                            "type": "text", "text": question["question"]}}
                            for question in questions]})
    single = len(questions) == 1
    properties = {}
    for index, question in enumerate(questions):
        options = [{"const": label, "title": label, **({"description": description}
                                                        if description else {})}
                   for label, description in question["options"]]
        field = {"title": question["header"]}
        if not single:
            field["description"] = question["question"]
        if question.get("multi"):
            field.update({"type": "array", "items": {"anyOf": options}})
        else:
            field.update({"type": "string", "oneOf": options})
        properties[f"question_{index}"] = field
        properties[f"question_{index}_custom"] = {
            "type": "string", "title": "Other",
            "description": "Type your own answer, or add a note to the option you chose "
                           "above (optional).",
            "_meta": {"jetbrains": {"air": {"customAnswer": {
                "questionId": f"question_{index}", "isCustomAnswer": True}}}}}
    answer = client_request("elicitation/create", {
        "mode": "form", "sessionId": session_id, "toolCallId": call_id,
        "message": questions[0]["question"] if single else "Please answer the following questions.",
        "requestedSchema": {"type": "object", "properties": properties}})
    update(session_id, {"sessionUpdate": "tool_call_update", "toolCallId": call_id,
                        "status": "completed"})
    return f"Answer: {answer.get('action')} {json.dumps(answer.get('content'), sort_keys=True)}"


PLAN = ("## Port the icon picker\n\n1. Copy Zed's `IconPicker` into `crates/app`.\n"
        "2. Show it from the project's **Change Icon…** item.\n3. Keep the last icon picked.")


def ask_permission(request_id, session_id, tool_call, options, title_when_done=None):
    """Shows the tool call, asks permission for it as Claude Agent does, and ends it as the
    choice says: done, or failed for a No."""
    update(session_id, {"sessionUpdate": "tool_call", "status": "pending", **tool_call})
    answer = client_request("session/request_permission", {
        "sessionId": session_id, "toolCall": {"toolCallId": tool_call["toolCallId"]},
        "options": [{"optionId": option_id, "name": name, "kind": kind}
                    for option_id, name, kind in options]})
    chosen = (answer.get("outcome") or {}).get("optionId", "cancelled")
    allowed = any(option_id == chosen and kind.startswith("allow")
                  for option_id, _, kind in options)
    done = {"sessionUpdate": "tool_call_update", "toolCallId": tool_call["toolCallId"],
            "status": "completed" if allowed else "failed"}
    if allowed and title_when_done:
        done["title"] = title_when_done
    update(session_id, done)
    return chosen


def run_in_terminal(session_id, command):
    created = client_request("terminal/create", {"sessionId": session_id, "command": command,
                                                 "outputByteLimit": 10000})
    terminal_id = created["terminalId"]
    update(session_id, {"sessionUpdate": "tool_call", "toolCallId": "terminal-1",
                        "title": command, "kind": "execute", "status": "in_progress",
                        "content": [{"type": "terminal", "terminalId": terminal_id}]})
    exited = client_request("terminal/wait_for_exit",
                            {"sessionId": session_id, "terminalId": terminal_id})
    output = client_request("terminal/output", {"sessionId": session_id, "terminalId": terminal_id})
    client_request("terminal/release", {"sessionId": session_id, "terminalId": terminal_id})
    update(session_id, {"sessionUpdate": "tool_call_update", "toolCallId": "terminal-1",
                        "status": "completed"})
    return f"Terminal {exited.get('exitCode')}: {output['output'].strip()}"


MCP_OVER_ACP_META = {"io.modelcontextprotocol/protocolVersion": "2026-07-28",
                     "io.modelcontextprotocol/clientCapabilities": {}}


# How many progress notifications the last MCP request on the ACP connection got.
mcp_progress = 0


def mcp_message(server, method, params, cancel=False):
    """An MCP request to a server on the ACP connection, as an `mcp/message` to the client, and
    the client's whole answer."""
    global next_request_id, mcp_progress
    next_request_id += 1
    request_id = next_request_id
    mcp_id = f"mcp-{request_id}"
    mcp_progress = 0
    send({"jsonrpc": "2.0", "id": request_id, "method": "mcp/message",
          "params": {"serverId": server["serverId"], "requestId": mcp_id, "method": method,
                     "params": {**params, "_meta": {**MCP_OVER_ACP_META,
                                                    "progressToken": request_id}}}})
    if cancel:
        send({"jsonrpc": "2.0", "method": "$/cancel_request", "params": {"requestId": request_id}})
    while True:
        reply = json.loads(sys.stdin.readline())
        if reply.get("id") == request_id and "method" not in reply:
            result = reply.get("result", {}).get("result")
            if result is not None:
                # What MCP 2026-07-28 requires of a result, which Codex refuses one without.
                assert result["resultType"] == "complete", result
                if method in ("server/discover", "tools/list"):
                    assert result["ttlMs"] >= 0 and result["cacheScope"] == "private", result
            return reply
        if v2 and reply.get("method") == "session/prompt":
            # Sent into the turn, it's taken in once that ends.
            v2_ready.append(reply)
        sent = reply.get("params") or {}
        if (reply.get("method") == "mcp/message" and sent.get("requestId") == mcp_id
                and sent["method"] == "notifications/progress"
                and sent["params"] == {"progressToken": request_id,
                                       "progress": mcp_progress + 1}):
            mcp_progress += 1


def call_mcp_tool_over_acp(server, name, arguments, cancel):
    tools = mcp_message(server, "tools/list", {})["result"]["result"]["tools"]
    reply = mcp_message(server, "tools/call", {"name": name or tools[0]["name"],
                                               "arguments": arguments or {}}, cancel)
    if "error" in reply:
        return f"error {reply['error']['code']}"
    result = reply["result"]["result"]
    return "".join(block.get("text", "") for block in result["content"])


def call_http_mcp_tool(server, name, arguments):
    """Speaks MCP's streamable HTTP transport to a named `http` server: initialize (which
    keeps the session id it issues), then tools/call; the answer's `data:` payloads or
    JSON body come back as text."""
    try:
        return call_http_mcp_tool_inner(server, name, arguments)
    except Exception as error:
        return "error: " + str(error)


def call_http_mcp_tool_inner(server, name, arguments):
    session_id = None
    request_id = [0]

    def post(payload, notify=False):
        if not notify:
            request_id[0] += 1
            payload = dict(payload, id=request_id[0])
        req = urllib.request.Request(
            server["url"],
            data=json.dumps(payload).encode(),
            headers={"Content-Type": "application/json",
                     "Accept": "application/json, text/event-stream",
                     **({"Mcp-Session-Id": session_id} if session_id else {}),
                     **{h["name"]: h["value"] for h in server.get("headers", [])}},
            method="POST")
        try:
            return urllib.request.urlopen(req)
        except urllib.error.HTTPError as error:
            return error

    with post({"jsonrpc": "2.0", "method": "initialize",
               "params": {"protocolVersion": "2025-06-18", "capabilities": {},
                          "clientInfo": {"name": "mock-agent", "version": "0"}}}) as opened:
        session_id = opened.headers.get("Mcp-Session-Id")
        read_mcp_reply(opened)  # initialize's answer
    post({"jsonrpc": "2.0", "method": "notifications/initialized"}, notify=True).close()
    with post({"jsonrpc": "2.0", "method": "tools/call",
               "params": {"name": name or "", "arguments": arguments or {}}}) as opened:
        body = read_mcp_reply(opened)
    if "error" in body:
        return "error: " + body["error"].get("message", "unknown")
    return "".join(block.get("text", "") for block in body.get("result", {}).get("content", []))


def read_mcp_reply(opened):
    """The last JSON-RPC message of an MCP HTTP answer — its JSON body, or the `data:`
    payloads of its SSE stream."""
    if opened.headers.get("Content-Type", "").startswith("text/event-stream"):
        data, last = "", {}
        for raw in opened.read().decode().splitlines():
            if raw.startswith("data:"):
                data += raw[5:].lstrip()
            elif not raw.strip() and data:
                last = json.loads(data)
                data = ""
        if data:
            last = json.loads(data)
        return last
    return json.loads(opened.read() or b"{}")


# The stdio servers whose call was cancelled, which stay up.
kept_mcp_servers = []


def call_mcp_tool(name=None, arguments=None, cancel=False, server_name=None):
    """Speaks MCP to a server of the session: MCP-over-ACP for an `acp` one, the stdio
    transport (newline-delimited JSON-RPC) of the named stdio server — or the first,
    without a name — else streamable HTTP for an `http` one."""
    server = next((s for s in mcp_servers if s.get("type") == "acp"
                   and (server_name is None or s["name"] == server_name)), None)
    if server is not None:
        return call_mcp_tool_over_acp(server, name, arguments, cancel)
    server = next((s for s in mcp_servers if "command" in s
                   and (server_name is None or s["name"] == server_name)), None)
    if server is None:
        server = next((s for s in mcp_servers if s.get("type") == "http"
                       and (server_name is None or s["name"] == server_name)), None)
        if server is not None:
            return call_http_mcp_tool(server, name, arguments)
    if server is None:
        return "no MCP server" + (f" named {server_name}" if server_name else "")
    env = dict(os.environ)
    env.update({variable["name"]: variable["value"] for variable in server.get("env", [])})
    process = subprocess.Popen([server["command"], *server.get("args", [])], env=env,
                               stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True)

    def notify(method, params):
        process.stdin.write(json.dumps({"jsonrpc": "2.0", "method": method,
                                        "params": params}) + "\n")
        process.stdin.flush()

    def request(request_id, method, params):
        process.stdin.write(json.dumps({"jsonrpc": "2.0", "id": request_id,
                                        "method": method, "params": params}) + "\n")
        process.stdin.flush()
        return json.loads(process.stdout.readline())

    try:
        request(1, "initialize", {"protocolVersion": "2025-06-18", "capabilities": {},
                                  "clientInfo": {"name": "mock-agent", "version": "0"}})
        notify("notifications/initialized", {})
        tools = request(2, "tools/list", {})["result"]["tools"]
        if cancel:
            # Given up once the test has seen the call at work, the turn going on without it.
            process.stdin.write(json.dumps({"jsonrpc": "2.0", "id": 3, "method": "tools/call",
                                            "params": {"name": name, "arguments": arguments}})
                                + "\n")
            process.stdin.flush()
            wait_for_file(os.path.join(session_cwd, "give-up"))
            notify("notifications/cancelled", {"requestId": 3, "reason": "timed out"})
            wait_for_file(os.path.join(session_cwd, "end-turn"))
            # Its server stays up for the next call, as an agent's does.
            kept_mcp_servers.append(process)
            return "gave up"
        result = request(3, "tools/call", {"name": name or tools[0]["name"],
                                           "arguments": arguments or {}})["result"]
        return "".join(block.get("text", "") for block in result["content"])
    except Exception as error:
        return "error: " + str(error)
    finally:
        if process not in kept_mcp_servers:
            process.stdin.close()
            process.wait()


secret_calls = 0
# The marks of the message agentZ sends for a card answered after its call.
SECRET_ANSWERED = "The user answered your agentz_secret_request card "


def ask_for_secret(session_id, arguments, cancel):
    """Calls `agentz_secret_request` as Claude Agent reports an MCP call, and says what came back: the
    status, and for each saved file its length and SHA-256, never the value."""
    global secret_calls
    secret_calls += 1
    # Another after a restart of the agent, which starts the count again.
    call_id = f"secret-{os.getpid()}-{secret_calls}"
    update(session_id, {"sessionUpdate": "tool_call", "toolCallId": call_id,
                        "title": "mcp__agentz__agentz_secret_request", "kind": "other",
                        "status": "in_progress", "rawInput": json.loads(arguments)})
    answer = call_mcp_tool("agentz_secret_request", json.loads(arguments), cancel=cancel)
    update(session_id, {"sessionUpdate": "tool_call_update", "toolCallId": call_id,
                        "status": "completed",
                        "content": [{"type": "content",
                                     "content": {"type": "text", "text": answer}}]})
    return secret_outcome(answer)


def secret_outcome(answer):
    import hashlib
    try:
        result = json.loads(answer)
    except ValueError:
        return "Secret: " + answer

    def described(path):
        with open(path, "rb") as file:
            value = file.read()
        return f"{len(value.decode())} characters, sha256 {hashlib.sha256(value).hexdigest()}"

    if "file" in result:
        return f"Secret: {result['status']}, {described(result['file'])}"
    if "files" in result:
        return f"Secret: {result['status']}, " + "; ".join(
            f"{name} {described(path)}" for name, path in sorted(result["files"].items()))
    return f"Secret: {result.get('status')}"


for message in incoming():
    method = message.get("method")
    if (method == "session/new" and os.environ.get("MOCK_SESSION_LOGS_IN") and not logged_in()
            and browser_open_login() is None):
        log_in()
    if method is None and message.get("id") in asked_unresumed:
        session_id, name = asked_unresumed.pop(message["id"])
        result = message.get("result") or {}
        answer = ((message.get("error") or {}).get("code") or result.get("action")
                  or result["outcome"].get("optionId", "cancelled"))
        update(session_id, text_chunk("agent_message_chunk", f" {name}: {answer}"))
    elif method is None and "id" in message:
        request_id, session_id, prompt_text = pending.pop(message["id"])
        outcome = message.get("result", {}).get("outcome", {})
        finish_prompt(request_id, session_id, prompt_text, outcome.get("optionId", "cancelled"))
    elif (method == "initialize" and ACP_V2 == "reject"
          and message["params"].get("protocolVersion") == 2):
        send({"jsonrpc": "2.0", "id": message["id"],
              "error": {"code": -32022, "message": "Unsupported protocol version",
                        "data": {"requested": 2, "supported": [1]}}})
    elif (method == "initialize" and ACP_V2 == "invalid"
          and message["params"].get("protocolVersion") == 2):
        send({"jsonrpc": "2.0", "id": message["id"],
              "error": {"code": -32602, "message": "Invalid params"}})
    elif (method == "initialize" and ACP_V2 == "mislabeled"
          and message["params"].get("protocolVersion") == 2):
        send({"jsonrpc": "2.0", "id": message["id"],
              "result": {"protocolVersion": 2,
                         "agentInfo": {"name": "mock-agent", "version": "1.2.3"},
                         "agentCapabilities": {"loadSession": True}, "authMethods": []}})
    elif method == "initialize":
        v2 = (ACP_V2 not in (None, "", "mislabeled", "invalid", "reject")
              and message["params"].get("protocolVersion") == 2)
        auth_methods = [{"id": "mock-login", "name": "Log In",
                         "description": "Log in to the mock agent"}]
        capabilities = message["params"].get("clientCapabilities", {})
        standard_subagents = capabilities.get("subagents") is not None
        session_capabilities = capabilities.get("session") or {}
        takes_notices = session_capabilities.get("notices") is not None
        takes_compaction = session_capabilities.get("compaction") is not None
        # On v2 an agent reads v2's own capabilities.
        v2_session = (message["params"].get("capabilities") or {}).get("session") or {}
        takes_suggestions = ((v2_session if v2 else session_capabilities)
                             .get("promptSuggestions") is not None)
        takes_rewind = v2 and v2_session.get("rewind") is not None
        if capabilities.get("auth", {}).get("terminal"):
            auth_methods.append({"id": "mock-terminal-login", "name": "Log in in a terminal",
                                 "type": "terminal", "args": ["--login"]})
        if "url" in (capabilities.get("elicitation") or {}):
            auth_methods.append({"id": "mock-browser-login", "name": "Log in with a browser"})
        if os.environ.get("MOCK_BROWSER_OPEN"):
            auth_methods.append({"id": "mock-browser-open-login", "name": "Log in with your browser"})
        auth_methods.append({"id": "mock-api-key", "name": "Use an API key",
                             "_meta": {"api-key": {"provider": "mock"}}})
        if os.environ.get("MOCK_HOME"):
            auth_methods.append({"id": "mock-env-key", "name": "Mock API Key",
                                 "description": "Authenticate using a key set in MOCK_API_KEY."})
        if ((capabilities.get("auth") or {}).get("_meta") or {}).get("gateway"):
            auth_methods.append({"id": "mock-gateway", "name": "Use a gateway",
                                 "_meta": {"gateway": {"protocol": "anthropic"}}})
        session_capabilities = {"close": {}}
        if SESSIONS_FILE:
            session_capabilities["list"] = {}
        if os.environ.get("MOCK_FORK"):
            session_capabilities["fork"] = {}
        if os.environ.get("MOCK_RESUME"):
            session_capabilities["resume"] = {}
        if DELETED_FILE:
            session_capabilities["delete"] = {}
        if SESSION_OPTIONS_FILE:
            session_capabilities["options"] = {}
        agent_info = {"name": "mock-agent", "title": "Mock Agent",
                      "version": os.environ.get("MOCK_AGENT_VERSION", "1.2.3")}
        if ANTIGRAVITY:
            agent_info = {"name": "Antigravity ACP Server", "title": "Google Antigravity",
                          "version": ANTIGRAVITY}
        send({"jsonrpc": "2.0", "id": message["id"],
              "result": {"protocolVersion": 1,
                         "agentInfo": agent_info,
                         "agentCapabilities": {
                             "loadSession": ((HISTORY_PATH is not None or SESSIONS_FILE is not None)
                                             and not os.environ.get("MOCK_NO_LOAD")),
                             "sessionCapabilities": session_capabilities,
                             "promptCapabilities": {"embeddedContext": True,
                                                    "image": bool(os.environ.get("MOCK_IMAGES"))},
                             "mcpCapabilities": {"http": bool(os.environ.get("MOCK_MCP_HTTP")),
                                                 "acp": bool(os.environ.get("MOCK_MCP_ACP"))},
                             "auth": {"logout": {}, "status": {}},
                             **({"quota": {}} if mock_quota else {})},
                         "authMethods": auth_methods}})
        send_auth_status()
    elif method == "authenticate":
        authenticate(message["id"], message["params"])
    elif method == "logout":
        logged_out = True
        if LOGIN_FILE and os.path.exists(LOGIN_FILE):
            os.remove(LOGIN_FILE)
        send({"jsonrpc": "2.0", "id": message["id"], "result": {}})
        send_auth_status()
    elif (method in ("session/new", "session/load", "session/resume", "session/fork",
                     "session/list", "session/delete")
          and not logged_in() and not os.environ.get("MOCK_OPENS_LOGGED_OUT")):
        send({"jsonrpc": "2.0", "id": message["id"],
              "error": {"code": -32000, "message": "\n\nYour code: MOCK-1234\n\nClick Log In."}})
    elif (method == "session/new"
          and (refusal := take_new_session_options(message["params"].get("configOptions")))):
        send({"jsonrpc": "2.0", "id": message["id"],
              "error": {"code": -32602, "message": f"Invalid params: {refusal}"}})
    elif method == "session/new":
        mcp_servers = message["params"].get("mcpServers", [])
        session_cwd = message["params"].get("cwd", session_cwd)
        session_is_new = True
        new_session_id = f"session-{os.getpid()}" if DELETED_FILE else "session-1"
        send_state(new_session_id, "idle")
        active_sessions.add(new_session_id)
        result = {"sessionId": new_session_id, "configOptions": config_options()}
        if ANTIGRAVITY:
            result["modes"] = session_modes()
        send({"jsonrpc": "2.0", "id": message["id"], "result": result})
        send({"jsonrpc": "2.0", "method": "session/update", "params": {"sessionId": new_session_id, "update": {
            "sessionUpdate": "available_commands_update", "availableCommands": [
                {"name": "review", "description": "Review the current changes"},
                {"name": "init", "description": "Create an AGENTS.md for this project"},
                {"name": "compact", "description": "Summarize the conversation to free up context",
                 "input": {"hint": "optional focus"}}]}}})
    elif (method == "session/load" and not SESSIONS_FILE
          and read_text(HISTORY_LOGIN_PATH) not in (None, email())):
        send({"jsonrpc": "2.0", "id": message["id"],
              "error": {"code": -32002, "message": "Resource not found",
                        "data": {"details": "No conversation found with session ID: "
                                            + message["params"]["sessionId"]}}})
    elif (method == "session/load" and v2 and fails_active_resume
          and message["params"]["sessionId"] in active_sessions):
        fails_active_resume = False
        error = ({"code": -32000, "message": "Log in again"}
                 if os.environ["MOCK_ACTIVE_RESUME"] == "login" else
                 {"code": -32602, "message": "Workspace roots cannot change while work or input "
                                             "requests remain."})
        send({"jsonrpc": "2.0", "id": message["id"], "error": error})
        work_on_unresumed(message["params"]["sessionId"])
    elif method == "session/load":
        mcp_servers = message["params"].get("mcpServers", [])
        session_cwd = message["params"].get("cwd", session_cwd)
        session_id = message["params"]["sessionId"]
        for payload in load_history(session_id):
            send({"jsonrpc": "2.0", "method": "session/update",
                  "params": {"sessionId": session_id, "update": payload}})
        was_active = v2 and session_id in active_sessions
        child = stoppable_subagent[0] if was_active and stoppable_subagent is not None else None
        if child:
            # Its subagent's history comes with the session's.
            send_task_update(child, text_chunk("agent_message_chunk", "Searching."))
            send_task_update(child, {"sessionUpdate": "replay_complete"})
        if v2:
            # v2 marks where a resumed session's history ends and what's live begins.
            send({"jsonrpc": "2.0", "method": "session/update", "params": {
                "sessionId": session_id, "update": {"sessionUpdate": "replay_complete"}}})
        if was_active:
            update(session_id, text_chunk("agent_message_chunk", " Back."))
        if child:
            send_task_update(session_id, subagent_state(child, "running"))
            send_task_update(child, text_chunk("agent_message_chunk", "Searching on."))
        active_sessions.add(session_id)
        works = v2_turn is not None and v2_turn[1] == session_id
        send_state(session_id, "running" if works else "idle")
        send({"jsonrpc": "2.0", "id": message["id"], "result": {"configOptions": config_options()}})
    elif method == "session/resume" and os.environ.get("MOCK_RESUME") == "fail":
        send({"jsonrpc": "2.0", "id": message["id"],
              "error": {"code": -32002, "message": "Resource not found"}})
    elif method == "session/resume":
        mcp_servers = message["params"].get("mcpServers", [])
        session_cwd = message["params"].get("cwd", session_cwd)
        send_state(message["params"]["sessionId"], "idle")
        send({"jsonrpc": "2.0", "id": message["id"], "result": {"configOptions": config_options()}})
    elif method == "session/fork" and os.environ.get("MOCK_FORK") == "fail":
        send({"jsonrpc": "2.0", "id": message["id"],
              "error": {"code": -32603, "message": "Internal error"}})
    elif method == "session/fork":
        mcp_servers = message["params"].get("mcpServers", [])
        session_cwd = message["params"].get("cwd", session_cwd)
        source = message["params"]["sessionId"]
        forked_messages = [payload["content"]["text"] for payload in load_history(source)
                           if payload.get("sessionUpdate") == "user_message_chunk"]
        send({"jsonrpc": "2.0", "id": message["id"],
              "result": {"sessionId": source + "-fork", "configOptions": config_options()}})
    elif method == "session/list":
        send({"jsonrpc": "2.0", "id": message["id"], "result": list_sessions(message["params"])})
    elif method == "session/delete":
        delete_session(message["id"], message["params"]["sessionId"])
    elif method == "session/close":
        if CLOSED_FILE:
            with open(CLOSED_FILE, "a") as file:
                file.write(message["params"]["sessionId"] + "\n")
        active_sessions.discard(message["params"]["sessionId"])
        send({"jsonrpc": "2.0", "id": message["id"], "result": {}})
    elif method == "auth/status":
        send({"jsonrpc": "2.0", "id": message["id"], "result": auth_status()})
    elif method == "quota/status" and mock_quota:
        send({"jsonrpc": "2.0", "id": message["id"],
              "result": mock_quota.snapshot(used_percent(), resets_at())})
    elif method == "session/rewind" and MOCK_REWIND:
        if MOCK_REWIND == "fail":
            send({"jsonrpc": "2.0", "id": message["id"],
                  "error": {"code": -32602, "message": "Rewind refused"}})
        else:
            params = message["params"]
            if MOCK_REWIND != "no-update":
                update(params["sessionId"],
                       {"sessionUpdate": "session_rewound", "cursorId": params["cursorId"]})
            send({"jsonrpc": "2.0", "id": message["id"], "result": {}})
    elif method == "tool_call/cancel":
        # Stops a background command, as Claude Agent's Stop of a background task does.
        if message["params"]["toolCallId"] in unstoppable_tasks:
            send({"jsonrpc": "2.0", "id": message["id"],
                  "error": {"code": -32603, "message": "The task didn't stop"}})
        else:
            for stop, _, tool_call_id in list(background_tasks.values()):
                if tool_call_id == message["params"]["toolCallId"]:
                    stop.set()
            send({"jsonrpc": "2.0", "id": message["id"], "result": {}})
    elif method == "session/cancel":
        if (stoppable_subagent is not None
                and message["params"]["sessionId"] == stoppable_subagent[0]):
            child, parent, request_id = stoppable_subagent
            stoppable_subagent = None
            send_task_update(child, {"sessionUpdate": "tool_call_update",
                                     "toolCallId": f"{child}-search", "status": "failed"})
            send_task_update(parent, subagent_state(child, "idle", stopReason="cancelled"))
            update(parent, text_chunk("agent_message_chunk", "The subagent stopped."))
            send({"jsonrpc": "2.0", "id": request_id, "result": {"stopReason": "end_turn"}})
        elif running_turn is not None:
            send({"jsonrpc": "2.0", "id": running_turn, "result": {"stopReason": "cancelled"}})
            running_turn = None
    elif ((method == "session/set_mode" and message["params"]["modeId"]
           not in [value for value, _ in ANTIGRAVITY_MODES])
          or (method == "session/set_config_option" and ANTIGRAVITY
              and message["params"]["configId"] == "mode"
              and message["params"]["value"] not in [value for value, _ in ANTIGRAVITY_MODES])):
        send({"jsonrpc": "2.0", "id": message["id"],
              "error": {"code": -32602, "message": "Invalid params",
                        "data": "unknown mode"}})
    elif method == "session/set_mode":
        params = message["params"]
        settings["mode"] = params["modeId"]
        update(params["sessionId"], {"sessionUpdate": "current_mode_update",
                                     "currentModeId": settings["mode"]})
        update(params["sessionId"], {"sessionUpdate": "config_option_update",
                                     "configOptions": config_options()})
        send({"jsonrpc": "2.0", "id": message["id"], "result": {}})
    elif (method == "session/set_config_option" and os.environ.get("MOCK_SLOW_MODEL")
          and message["params"]["configId"] == "model"):
        def set_model_late(request_id, value, previous):
            if previous is not None:
                previous.join()
            time.sleep(0.3)
            apply_config_value("model", value)
            send({"jsonrpc": "2.0", "id": request_id, "result": {"configOptions": config_options()}})
        late_model_change = threading.Thread(
            target=set_model_late,
            args=(message["id"], message["params"]["value"], late_model_change), daemon=True)
        late_model_change.start()
    elif (method == "session/set_config_option" and os.environ.get("MOCK_KEEPS_MODEL")
          and message["params"]["configId"] == "model"):
        with open(os.environ["MOCK_KEEPS_MODEL"], "a") as file:
            file.write(message["params"]["value"] + "\n")
        send({"jsonrpc": "2.0", "id": message["id"], "result": {"configOptions": config_options()}})
    elif method == "session/set_config_option":
        params = message["params"]
        apply_config_value(params["configId"], params["value"])
        note_setting("set", params["configId"], params["value"])
        send({"jsonrpc": "2.0", "id": message["id"], "result": {"configOptions": config_options()}})
    elif (method == "session/prompt" and not logged_in()
          and os.environ.get("MOCK_OPENS_LOGGED_OUT")):
        # Its sessions open logged out, and it asks at the prompt, as Claude Agent does.
        send({"jsonrpc": "2.0", "id": message["id"],
              "error": {"code": -32000, "message": "Authentication required"}})
    elif method == "session/prompt":
        if session_is_new and HISTORY_LOGIN_PATH:
            with open(HISTORY_LOGIN_PATH, "w") as file:
                file.write(email())
        session_is_new = False
        params = message["params"]
        prompt_text = "".join(block.get("text", "") for block in params["prompt"]
                              if block.get("type", "text") == "text")
        # Context in the prompt (a handoff from another thread, mentions), named in the reply.
        prompt_resources = []
        for block in params["prompt"]:
            if block.get("type") == "resource":
                prompt_resources.append(block["resource"]["uri"])
                if block["resource"]["uri"] == "agentz://handoff":
                    forked_messages.extend(re.findall(
                        r'<message from="user"[^>]*>\n(.*?)\n</message>',
                        block["resource"].get("text", ""), re.S))
            elif block.get("type") == "resource_link":
                prompt_resources.append(block["uri"])
            elif block.get("type") == "image":
                prompt_resources.append(block["mimeType"])
        # agentZ's mark for its own v2 translation, which no agent should get.
        if "agentz/steered" in (params.get("_meta") or {}):
            prompt_resources.append("agentz/steered")
        # As an agent replays it: the instructions agentZ wrapped around it too.
        if MOCK_REWIND:
            rewind_turn += 1
            if last_rewind_call is not None and takes_rewind:
                update(params["sessionId"], {
                    "sessionUpdate": "cursor_update",
                    "cursorId": f"before-u{rewind_turn}",
                    "capabilities": {"rewind": {}},
                    "anchor": {
                        "type": "tool_call",
                        "toolCallId": last_rewind_call,
                        "position": "after",
                    },
                })
        record(text_chunk("user_message_chunk", prompt_text))
        wrapped = INSTRUCTIONS.fullmatch(prompt_text)
        if wrapped:
            instruction_marks.append(instructions_mark(wrapped.group(1)))
            prompt_text = wrapped.group(2)
        else:
            instruction_marks.append("none")
        prompt_text = SCRIPTS.get(prompt_text, prompt_text)
        if suggesting:
            suggesting = False
            update(params["sessionId"],
                   {"sessionUpdate": "prompt_suggestions_update", "suggestions": []})
        if ignoring_turn is not None:
            # It ended at last, long after it was asked to stop.
            send({"jsonrpc": "2.0", "id": ignoring_turn, "result": {"stopReason": "end_turn"}})
            ignoring_turn = None
        if running_turn is not None and ANTIGRAVITY and antigravity_steers():
            # `agy acp` carries the running turn on under the new prompt.
            update(params["sessionId"], {"sessionUpdate": "tool_call_update",
                                         "toolCallId": "running-1", "status": "completed"})
            send({"jsonrpc": "2.0", "id": running_turn, "result": {"stopReason": "end_turn"}})
            running_turn = None
        if stops_at_limit():
            send({"jsonrpc": "2.0", "id": message["id"],
                  "error": (mock_quota.exceeded_error(resets_at()) if mock_quota
                            else {"code": -32603, "message": "Usage limit reached"})})
        elif prompt_text == "network-error" and not network_failed:
            network_failed = True
            update(params["sessionId"], text_chunk("agent_message_chunk", "Let me"))
            send({"jsonrpc": "2.0", "id": message["id"],
                  "error": {"code": -32603, "message": "API Error: Connection error."}})
        elif prompt_text == "crash" and os.environ.get("MOCK_CRASH_FILE") \
                and not os.path.exists(os.environ["MOCK_CRASH_FILE"]):
            open(os.environ["MOCK_CRASH_FILE"], "w").close()
            update(params["sessionId"], text_chunk("agent_message_chunk", "Let me"))
            print("the agent crashed", file=sys.stderr, flush=True)
            os._exit(1)
        elif prompt_text.split()[:1] == ["command-stream"]:
            command_stream(message["id"], params["sessionId"], prompt_text.split())
        elif prompt_text == "permission":
            next_request_id += 1
            pending[next_request_id] = (message["id"], params["sessionId"], prompt_text)
            send({"jsonrpc": "2.0", "id": next_request_id, "method": "session/request_permission",
                  "params": {"sessionId": params["sessionId"],
                             "toolCall": {"toolCallId": "call-2", "title": "Edit .env"},
                             "options": [
                                 {"optionId": "allow", "name": "Allow once", "kind": "allow_once"},
                                 {"optionId": "deny", "name": "Deny", "kind": "reject_once"}]}})
        elif prompt_text == "interaction":
            next_request_id += 1
            pending[next_request_id] = (message["id"], params["sessionId"], prompt_text)
            send({"jsonrpc": "2.0", "id": next_request_id, "method": "session/request_permission",
                  "params": {"sessionId": params["sessionId"],
                             "toolCall": {"toolCallId": "interaction_1",
                                          "title": "Which database?"},
                             "options": [
                                 {"optionId": "postgres", "name": "Postgres",
                                  "kind": "allow_once"},
                                 {"optionId": "sqlite", "name": "SQLite",
                                  "kind": "allow_once"}]}})
        elif prompt_text == "settings":
            effort = settings["thought_level"] if catalog else settings["effort"]
            update(params["sessionId"], text_chunk(
                "agent_message_chunk", f"Settings: {settings['model']} {effort}"))
            send({"jsonrpc": "2.0", "id": message["id"], "result": {"stopReason": "end_turn"}})
        elif prompt_text == "mode":
            update(params["sessionId"], text_chunk("agent_message_chunk",
                                                   "Mode: " + settings["mode"]))
            send({"jsonrpc": "2.0", "id": message["id"], "result": {"stopReason": "end_turn"}})
        elif prompt_text == "recall":
            update(params["sessionId"], text_chunk(
                "agent_message_chunk",
                "Remembered: " + (", ".join(forked_messages) or "nothing")))
            send({"jsonrpc": "2.0", "id": message["id"], "result": {"stopReason": "end_turn"}})
        elif prompt_text == "instructions":
            update(params["sessionId"], text_chunk(
                "agent_message_chunk", "Instructions: " + " ".join(instruction_marks)))
            send({"jsonrpc": "2.0", "id": message["id"], "result": {"stopReason": "end_turn"}})
        elif prompt_text == "instructions-file":
            path = os.path.join(os.environ.get("MOCK_HOME", ""), ".mock", "AGENTS.md")
            try:
                with open(path) as file:
                    contents = file.read().strip()
            except OSError:
                contents = "none"
            update(params["sessionId"], text_chunk(
                "agent_message_chunk", "Instructions file: " + contents))
            send({"jsonrpc": "2.0", "id": message["id"], "result": {"stopReason": "end_turn"}})
        elif prompt_text == "mcp-instructions":
            server = next((s for s in mcp_servers if s.get("type") == "acp"), None)
            reply = mcp_message(server, "server/discover", {}) if server else None
            instructions = reply["result"]["result"]["instructions"] if reply else ""
            update(params["sessionId"], text_chunk(
                "agent_message_chunk", "MCP instructions: " + instructions_mark(instructions)))
            send({"jsonrpc": "2.0", "id": message["id"], "result": {"stopReason": "end_turn"}})
        elif prompt_text == "mcp-servers":
            names = [server["name"] + (f" ({server['type']})"
                                       if server.get("type") in ("http", "acp") else "")
                     for server in mcp_servers]
            update(params["sessionId"], text_chunk("agent_message_chunk",
                                                   "MCP servers: " + (", ".join(names) or "none")))
            send({"jsonrpc": "2.0", "id": message["id"], "result": {"stopReason": "end_turn"}})
        elif prompt_text.startswith(("secret ", "secret-cancel ")):
            command, arguments = prompt_text.split(" ", 1)
            update(params["sessionId"], text_chunk("agent_message_chunk",
                                                   ask_for_secret(params["sessionId"], arguments,
                                                                  command == "secret-cancel")))
            send({"jsonrpc": "2.0", "id": message["id"], "result": {"stopReason": "end_turn"}})
        elif prompt_text.startswith("mcp-reported "):
            _, count, name, arguments = prompt_text.split(" ", 3)
            arguments = json.loads(arguments)
            for call in range(int(count)):
                tool_call = {"toolCallId": f"mcp-{message['id']}-{call}"}
                update(params["sessionId"], {"sessionUpdate": "tool_call", **tool_call,
                                             "title": f"mcp__agentz__{name}", "kind": "other",
                                             "status": "in_progress", "rawInput": arguments})
                answer = call_mcp_tool(name, arguments)
                update(params["sessionId"], {"sessionUpdate": "tool_call_update", **tool_call,
                                             "status": "completed"})
                update(params["sessionId"], text_chunk("agent_message_chunk", "MCP: " + answer))
            send({"jsonrpc": "2.0", "id": message["id"], "result": {"stopReason": "end_turn"}})
        elif prompt_text.startswith(SECRET_ANSWERED):
            answer = prompt_text[prompt_text.index("{"):]
            update(params["sessionId"], text_chunk("agent_message_chunk",
                                                   secret_outcome(answer)))
            send({"jsonrpc": "2.0", "id": message["id"], "result": {"stopReason": "end_turn"}})
        elif (prompt_text in ("mcp", "mcp-cancel")
              or prompt_text.startswith(("mcp ", "mcp-cancel ", "mcp-progress "))):
            parts = prompt_text.split(" ", 2)
            name = parts[1] if len(parts) > 1 else None
            arguments = json.loads(parts[2]) if len(parts) > 2 else None
            answer = call_mcp_tool(name, arguments, cancel=parts[0] == "mcp-cancel")
            if parts[0] == "mcp-progress":
                answer = f"progress {mcp_progress}"
            update(params["sessionId"], text_chunk("agent_message_chunk", "MCP: " + answer))
            send({"jsonrpc": "2.0", "id": message["id"], "result": {"stopReason": "end_turn"}})
        elif prompt_text.startswith("cli "):
            # Runs the agentZ CLI the session's environment names (AGENTZ_BIN_PATH), with the
            # credential it was given; the credential is never printed.
            parts = prompt_text.split(" ", 2)
            output = subprocess.run([os.environ["AGENTZ_BIN_PATH"], "call", parts[1],
                                     parts[2] if len(parts) > 2 else "{}"],
                                    capture_output=True, text=True)
            update(params["sessionId"], text_chunk(
                "agent_message_chunk",
                "CLI: " + (output.stdout.strip() or f"exit {output.returncode}")))
            send({"jsonrpc": "2.0", "id": message["id"], "result": {"stopReason": "end_turn"}})
        elif prompt_text.startswith("mcp-show "):
            name = prompt_text[9:]
            found = next((s for s in mcp_servers if s["name"] == name), None)
            update(params["sessionId"], text_chunk(
                "agent_message_chunk", "MCP: " + json.dumps(found)))
            send({"jsonrpc": "2.0", "id": message["id"], "result": {"stopReason": "end_turn"}})
        elif prompt_text.startswith(("mcp-http ", "mcp-stdio ")):
            parts = prompt_text.split(" ", 3)
            server_name, tool = parts[1], (parts[2] if len(parts) > 2 else None)
            arguments = json.loads(parts[3]) if len(parts) > 3 else None
            update(params["sessionId"], text_chunk(
                "agent_message_chunk",
                "MCP: " + call_mcp_tool(tool, arguments, server_name=server_name)))
            send({"jsonrpc": "2.0", "id": message["id"], "result": {"stopReason": "end_turn"}})
        elif prompt_text == "late-shell":
            update(params["sessionId"], text_chunk("agent_message_chunk", "Started the sets."))
            send({"jsonrpc": "2.0", "id": message["id"], "result": {"stopReason": "end_turn"}})
            threading.Thread(target=run_late_shell, args=(params["sessionId"],),
                             daemon=True).start()
        elif prompt_text == "hang":
            ignoring_turn = message["id"]
        elif prompt_text == "ignore-cancel":
            update(params["sessionId"], {"sessionUpdate": "tool_call", "toolCallId": "ignoring-1",
                                         "title": "sleep 60", "kind": "execute",
                                         "status": "in_progress"})
            ignoring_turn = message["id"]
        elif prompt_text.startswith("variable "):
            value = os.environ.get(prompt_text.split()[1])
            described = "none" if value is None else f"{len(value)} characters"
            update(params["sessionId"], text_chunk("agent_message_chunk", f"Variable: {described}"))
            send({"jsonrpc": "2.0", "id": message["id"], "result": {"stopReason": "end_turn"}})
        elif prompt_text == "proxy":
            names = ["HTTPS_PROXY", "HTTP_PROXY", "https_proxy", "http_proxy"]
            proxies = " ".join(os.environ.get(name, "none") for name in names)
            update(params["sessionId"], text_chunk("agent_message_chunk", f"Proxy: {proxies}"))
            send({"jsonrpc": "2.0", "id": message["id"], "result": {"stopReason": "end_turn"}})
        elif prompt_text.startswith("connect "):
            running_turn = message["id"]
            threading.Thread(target=connect_until_cancelled,
                             args=(message["id"], params["sessionId"], prompt_text.split()[1]),
                             daemon=True).start()
        elif prompt_text == "running" or prompt_text.startswith("running "):
            command = prompt_text[len("running "):]
            update(params["sessionId"], {"sessionUpdate": "tool_call", "toolCallId": "running-1",
                                         "title": command or "sleep 60", "kind": "execute",
                                         "status": "in_progress",
                                         **({"rawInput": {"command": command}} if command
                                            else {})})
            running_turn = message["id"]
        elif prompt_text.startswith("tool-call "):
            calls = json.loads(prompt_text[len("tool-call "):])
            for index, call in enumerate(calls if isinstance(calls, list) else [calls]):
                update(params["sessionId"], {"sessionUpdate": "tool_call",
                                             "toolCallId": f"scripted-{message['id']}-{index}",
                                             "status": "completed", **call})
            send({"jsonrpc": "2.0", "id": message["id"], "result": {"stopReason": "end_turn"}})
        elif prompt_text.startswith("big-tool-calls "):
            count, size = (int(part) for part in prompt_text.split()[1:3])
            line = "a line the command printed\n"
            output = line * (size // len(line)) + "Exit code 0"
            for index in range(count):
                update(params["sessionId"], {
                    "sessionUpdate": "tool_call",
                    "toolCallId": f"big-{message['id']}-{index}",
                    "title": f"cat big-{index}.txt", "kind": "execute", "status": "completed",
                    "rawInput": {"command": f"cat big-{index}.txt"},
                    "content": [{"type": "content",
                                 "content": {"type": "text", "text": output}}]})
            send({"jsonrpc": "2.0", "id": message["id"], "result": {"stopReason": "end_turn"}})
        elif prompt_text.startswith("make-skill "):
            name = prompt_text[len("make-skill "):]
            folder = os.path.join(os.environ["MOCK_HOME"], ".mock", "skills", name)
            os.makedirs(folder, exist_ok=True)
            with open(os.path.join(folder, "SKILL.md"), "w") as file:
                file.write("---\nname: " + name + "\ndescription: Made by the mock.\n---\n\n"
                           + "Do " + name + ".\n")
            update(params["sessionId"], text_chunk("agent_message_chunk",
                                                   "Made the skill " + name))
            send({"jsonrpc": "2.0", "id": message["id"], "result": {"stopReason": "end_turn"}})
        elif prompt_text.startswith("write ") or prompt_text.startswith("delete "):
            parts = prompt_text.split(" ", 2)
            path = os.path.join(session_cwd, parts[1])
            if parts[0] == "write":
                os.makedirs(os.path.dirname(path), exist_ok=True)
                with open(path, "w") as file:
                    file.write((parts[2] if len(parts) > 2 else "") + "\n")
            else:
                os.remove(path)
            update(params["sessionId"], text_chunk("agent_message_chunk", f"Done: {parts[0]} {parts[1]}"))
            send({"jsonrpc": "2.0", "id": message["id"], "result": {"stopReason": "end_turn"}})
        elif prompt_text.startswith("terminal "):
            try:
                reply = run_in_terminal(params["sessionId"], prompt_text[len("terminal "):])
            except RuntimeError as error:
                reply = f"Terminal failed: {error}"
            update(params["sessionId"], text_chunk("agent_message_chunk", reply))
            send({"jsonrpc": "2.0", "id": message["id"], "result": {"stopReason": "end_turn"}})
        elif prompt_text == "form":
            reply = ask_form(params["sessionId"])
            update(params["sessionId"], text_chunk("agent_message_chunk", reply))
            send({"jsonrpc": "2.0", "id": message["id"], "result": {"stopReason": "end_turn"}})
        elif prompt_text in QUESTIONS:
            reply = ask_questions(message["id"], params["sessionId"], QUESTIONS[prompt_text])
            update(params["sessionId"], text_chunk("agent_message_chunk", reply))
            send({"jsonrpc": "2.0", "id": message["id"], "result": {"stopReason": "end_turn"}})
        elif prompt_text == "plan":
            # Planned in plan mode, which an approval leaves, as Claude Agent's ExitPlanMode
            # does.
            settings["mode"] = "plan"
            update(params["sessionId"], {"sessionUpdate": "config_option_update",
                                         "configOptions": config_options()})
            chosen = ask_permission(message["id"], params["sessionId"], {
                "toolCallId": f"plan-{message['id']}", "title": "Approve Plan",
                "kind": "switch_mode", "rawInput": {"plan": PLAN},
                "content": [{"type": "content", "content": {"type": "text", "text": PLAN}}]}, [
                ("exit-plan-clear-auto", "Yes, clear context (34% used) and use auto mode",
                 "allow_always"),
                ("exit-plan-auto", "Yes, and use auto mode", "allow_always"),
                ("exit-plan-bypass", "Yes, and bypass permissions", "allow_always"),
                ("exit-plan-default", "Yes, manually approve edits", "allow_once"),
                ("reject", "No, keep planning", "reject_once")], "Exited Plan Mode")
            if chosen.startswith("exit-plan"):
                settings["mode"] = "default"
                update(params["sessionId"], {"sessionUpdate": "config_option_update",
                                             "configOptions": config_options()})
            update(params["sessionId"], text_chunk("agent_message_chunk", f"Plan: {chosen}"))
            send({"jsonrpc": "2.0", "id": message["id"], "result": {"stopReason": "end_turn"}})
        elif prompt_text == "run-tests":
            chosen = ask_permission(message["id"], params["sessionId"], {
                "toolCallId": f"run-{message['id']}", "title": "npm test", "kind": "execute",
                "rawInput": {"command": "npm test"}}, [
                ("allow-once", "Yes", "allow_once"),
                ("allow-with-updates", "Yes, and don't ask again for npm test commands",
                 "allow_always"),
                ("reject", "No", "reject_once")])
            update(params["sessionId"], text_chunk("agent_message_chunk", f"Ran: {chosen}"))
            send({"jsonrpc": "2.0", "id": message["id"], "result": {"stopReason": "end_turn"}})
        elif prompt_text == "relogin":
            # Its login ran out mid-turn: it forgets it, then opens a login page and waits on
            # it, as `agy acp` does where it doesn't believe it runs over SSH.
            if LOGIN_FILE and os.path.exists(LOGIN_FILE):
                os.remove(LOGIN_FILE)
            update(params["sessionId"], text_chunk("agent_message_chunk", "Working"))
            error = browser_open_login()
            if error is None:
                log_in()
            update(params["sessionId"], text_chunk("agent_message_chunk", f"Relogin: {error}"))
            send({"jsonrpc": "2.0", "id": message["id"], "result": {"stopReason": "end_turn"}})
        elif prompt_text == "page":
            session_id = params["sessionId"]
            call_id = f"page-{message['id']}"
            update(session_id, {"sessionUpdate": "tool_call", "toolCallId": call_id,
                                "title": "mcp__linear__list_issues", "kind": "other",
                                "status": "in_progress"})
            answer = client_request("elicitation/create", {
                "mode": "url", "sessionId": session_id, "toolCallId": call_id,
                "elicitationId": f"linear-{message['id']}",
                "url": "https://linear.app/oauth/authorize?client_id=8f3c2a&redirect_uri="
                       "http%3A%2F%2F127.0.0.1%3A33418%2Fcallback&scope=read%2Cwrite&state=Zk2q",
                "message": "linear needs you to sign in to Linear and allow access."})
            if answer.get("action") == "accept":
                send({"jsonrpc": "2.0", "method": "elicitation/complete",
                      "params": {"elicitationId": f"linear-{message['id']}"}})
            update(session_id, {"sessionUpdate": "tool_call_update", "toolCallId": call_id,
                                "status": "completed"})
            update(session_id, text_chunk("agent_message_chunk", f"Page: {answer.get('action')}"))
            send({"jsonrpc": "2.0", "id": message["id"], "result": {"stopReason": "end_turn"}})
        elif prompt_text == "background":
            update(params["sessionId"], text_chunk("agent_message_chunk", "Working in the background"))
            send({"jsonrpc": "2.0", "id": message["id"], "result": {"stopReason": "end_turn"}})
            threading.Thread(target=work_in_background, args=(params["sessionId"],),
                             daemon=True).start()
        elif prompt_text.startswith("leave-running "):
            left = subprocess.Popen(["/bin/sh", "-c", prompt_text.split(" ", 1)[1]],
                                    stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL,
                                    stderr=subprocess.DEVNULL, start_new_session=True)
            update(params["sessionId"], text_chunk("agent_message_chunk", f"Left running: {left.pid}."))
            send({"jsonrpc": "2.0", "id": message["id"], "result": {"stopReason": "end_turn"}})
        elif prompt_text == "background-task" or prompt_text.startswith("background-task "):
            session_id = params["sessionId"]
            words = prompt_text.split()
            seconds = float(words[1]) if len(words) > 1 else 1
            # "limit" uses the account up as the turn ends, with the command still running.
            runs_into_limit = words[-1] == "limit"
            background_task_count += 1
            task_id = f"task-{background_task_count}"
            tool_call_id = f"bash-{background_task_count}"
            monitors = "monitor" in words
            command = ("tail -f build.log" if monitors
                       else "npm run dev" if "server" in words else f"sleep {seconds:g}")
            name = "Watch the build" if monitors else f"Sleep for {seconds:g} seconds"
            if v2:
                v2_background.setdefault(session_id, []).append(
                    {"type": "terminal", "terminalId": tool_call_id})
            update(session_id, {"sessionUpdate": "tool_call", "toolCallId": tool_call_id,
                                "title": command, "kind": "execute",
                                "status": "in_progress" if v2 else "completed",
                                # v2 lets the client stop it (`tool_call/cancel`).
                                **({"capabilities": {"cancel": {}}} if v2 else {}),
                                **({"name": "Monitor"} if monitors else {}),
                                "rawInput": {"command": command, "description": name,
                                             **({} if monitors else {"run_in_background": True})},
                                "content": [{"type": "content", "content": {
                                    "type": "text",
                                    "text": (f"Monitor started: {name}" if monitors else
                                             f"Command running in background with ID: {task_id}")
                                }}]})
            if "unstoppable" in words:
                unstoppable_tasks.add(tool_call_id)
            stop = threading.Event()
            background_tasks[task_id] = (stop, name, tool_call_id)
            if v2 and "server" in words:
                # What it prints takes the text's place, as Claude Agent's v2 surface has it.
                update(session_id, {"sessionUpdate": "tool_call_update",
                                    "toolCallId": tool_call_id, "content": [
                                        {"type": "content", "content": {
                                            "type": "text",
                                            "text": "```console\nready in 212 ms\n```"}}]})
            update(session_id, text_chunk("agent_message_chunk", "Started in the background."))
            if runs_into_limit and USAGE_FILE:
                with open(USAGE_FILE, "w") as file:
                    file.write("100")
                send({"jsonrpc": "2.0", "id": message["id"],
                      "error": {"code": -32603, "message": "Usage limit reached"}})
            else:
                send({"jsonrpc": "2.0", "id": message["id"], "result": {"stopReason": "end_turn"}})
            threading.Thread(target=run_background_task,
                             args=(session_id, task_id, tool_call_id, seconds, stop),
                             daemon=True).start()
        elif prompt_text == "workflow" or prompt_text.startswith("workflow "):
            start_workflow(message["id"], params["sessionId"],
                           *[float(word) for word in prompt_text.split()[1:] or ["1"]])
        elif prompt_text == "subagents" or prompt_text.startswith("subagents "):
            words = prompt_text.split()[1:]
            flags = ("permission", "resume")
            numbers = [word for word in words if word not in flags]
            pause = float(numbers[0]) if numbers else 0.2
            run_subagents(message["id"], params["sessionId"], pause, "permission" in words,
                          resumes="resume" in words)
        elif prompt_text == "subagent-stop":
            start_stoppable_subagent(message["id"], params["sessionId"])
        elif (prompt_text == "suggest" or prompt_text.startswith("suggest ")) and takes_suggestions:
            session_id = params["sessionId"]
            finish_prompt(message["id"], session_id, prompt_text)
            # After the turn's result, as Claude Agent predicts the next prompt once it ends.
            suggestion = prompt_text[len("suggest "):] or "Run the tests"
            suggesting = True
            update(session_id, {"sessionUpdate": "prompt_suggestions_update", "suggestions": [
                {"prompt": [{"type": "text", "text": suggestion}]}]})
        elif prompt_text == "notice" and takes_notices:
            session_id = params["sessionId"]
            update(session_id, {"sessionUpdate": "notice", "severity": "warning",
                                "title": "MCP server unavailable",
                                "description": "Continuing without it."})
            update(session_id, {"sessionUpdate": "notice", "severity": "maintenance",
                                "title": "Scheduled maintenance"})
            finish_prompt(message["id"], session_id, prompt_text)
        elif prompt_text in ("idle-compact", "idle-compact fail") and takes_compaction:
            session_id = params["sessionId"]
            update(session_id, text_chunk("agent_message_chunk", "Will compact when idle."))
            send({"jsonrpc": "2.0", "id": message["id"], "result": {"stopReason": "end_turn"}})
            threading.Thread(target=compact_when_idle,
                             args=(session_id, prompt_text.endswith("fail")),
                             daemon=True).start()
        elif prompt_text in ("/compact", "compact-fail") and takes_compaction:
            session_id = params["sessionId"]
            compaction_count += 1
            compaction = {"sessionUpdate": "compaction_update",
                          "compactionId": f"compaction-{compaction_count}"}
            update(session_id, {**compaction, "status": "in_progress"})
            time.sleep(0.2)
            if prompt_text == "compact-fail":
                update(session_id, {**compaction, "status": "failed",
                                    "error": "The summary didn't fit in the context."})
            else:
                for piece in ["The user wants a checkout page.", " The cart summary is done."]:
                    update(session_id, {"sessionUpdate": "compaction_summary_chunk",
                                        "compactionId": compaction["compactionId"],
                                        "content": {"type": "text", "text": piece}})
                    time.sleep(0.2)
                update(session_id, {**compaction, "status": "completed"})
            send({"jsonrpc": "2.0", "id": message["id"], "result": {"stopReason": "end_turn"}})
        elif prompt_text == "stream" or prompt_text.startswith("stream "):
            stream_reply(message["id"], params["sessionId"], prompt_text.split()[1:])
        elif prompt_text == "slow":
            for word in ["One", " two", " three", " four", " five"]:
                update(params["sessionId"], text_chunk("agent_message_chunk", word))
                time.sleep(0.2)
            send({"jsonrpc": "2.0", "id": message["id"], "result": {"stopReason": "end_turn"}})
        elif prompt_text == "refuse":
            send({"jsonrpc": "2.0", "id": message["id"], "result": {"stopReason": "refusal"}})
        elif prompt_text == "max-tokens":
            update(params["sessionId"], text_chunk(
                "agent_message_chunk", "Here's the migration: ALTER TABLE order_items ADD COLUMN"))
            send({"jsonrpc": "2.0", "id": message["id"], "result": {"stopReason": "max_tokens"}})
        elif prompt_text == "think":
            for word in ["The", " receipt", " rounds", " once,", " so", " sum", " the", " items",
                         " first", " and", " round", " at", " the", " end."]:
                update(params["sessionId"], text_chunk("agent_thought_chunk", word))
                time.sleep(0.5)
            update(params["sessionId"], text_chunk("agent_message_chunk", "It sums first, then rounds once."))
            send({"jsonrpc": "2.0", "id": message["id"], "result": {"stopReason": "end_turn"}})
        elif prompt_text == "image":
            session_id = params["sessionId"]
            image = {"type": "image", "mimeType": "image/png", "data": TINY_PNG}
            update(session_id, {"sessionUpdate": "tool_call", "toolCallId": "screenshot-1",
                                "title": "Take a screenshot", "kind": "other", "status": "completed",
                                "content": [{"type": "content", "content": image}]})
            update(session_id, {"sessionUpdate": "agent_message_chunk", "content": image})
            send({"jsonrpc": "2.0", "id": message["id"], "result": {"stopReason": "end_turn"}})
        elif prompt_text == "demo":
            session_id = params["sessionId"]
            update(session_id, text_chunk("agent_thought_chunk",
                                          "The user wants a checkout page. I'll look at the cart first."))
            update(session_id, {"sessionUpdate": "plan", "entries": [
                {"content": "Cart summary component", "priority": "high", "status": "completed"},
                {"content": "Orders API route", "priority": "high", "status": "completed"},
                {"content": "Wire the pay button", "priority": "medium", "status": "in_progress"},
                {"content": "End-to-end tests", "priority": "low", "status": "pending"}]})
            update(session_id, {"sessionUpdate": "tool_call", "toolCallId": "read-1",
                                "title": "Read src/app/cart/page.tsx", "kind": "read", "status": "completed",
                                "rawInput": {"path": "src/app/cart/page.tsx", "limit": 200},
                                "content": [{"type": "content", "content": {"type": "text", "text": "export default function Cart() {}"}}]})
            update(session_id, {"sessionUpdate": "tool_call", "toolCallId": "edit-1",
                                "title": "Edit src/app/checkout/page.tsx", "kind": "edit", "status": "completed",
                                "content": [{"type": "diff", "path": "src/app/checkout/page.tsx",
                                             "oldText": "export default function Checkout() {\n  return <div>TODO</div>\n}\n",
                                             "newText": "export default function Checkout() {\n  const cart = useCart()\n  return <CheckoutLayout cart={cart} />\n}\n"}]})
            update(session_id, {"sessionUpdate": "tool_call", "toolCallId": "run-1",
                                "title": "npm run build", "kind": "execute", "status": "completed",
                                "content": [{"type": "content", "content": {"type": "text", "text": "```\n> shop-landing@0.1.0 build\n> next build\n\n" + LONG_BUILD_OUTPUT + "✓ Compiled successfully\n```"}}]})
            update(session_id, {"sessionUpdate": "usage_update", "used": 91_200, "size": 200_000,
                                "cost": {"amount": 0.42, "currency": "USD"}})
            update(session_id, {"sessionUpdate": "session_info_update", "title": "Checkout page with pay button"})
            update(session_id, text_chunk("agent_message_chunk",
                "## Checkout page\n\nThe page builds. I split the work into:\n\n"
                "- a **cart summary** component\n- the `POST /api/orders` route\n- the pay button\n\n"
                "```tsx\nexport default function Checkout() {\n  const cart = useCart()\n  return <CheckoutLayout cart={cart} />\n}\n```\n\n"
                "Next I'll wire the pay button and add end-to-end tests."))
            send({"jsonrpc": "2.0", "id": message["id"], "result": {"stopReason": "end_turn"}})
        else:
            finish_prompt(message["id"], params["sessionId"], prompt_text)
