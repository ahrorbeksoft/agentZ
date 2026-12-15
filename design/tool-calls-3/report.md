# Tool calls: what agents send, what agentZ shows, what it loses

December 16, 2026. The design round for what changes how rows look is `design/tool-calls-3/`
(10 topics). This report covers everything found, including the plain bugs that need no design.

## How it was checked

- **Agents:** Claude Agent (claude-agent-acp 0.117.1), Devin (3000.17.20) and Antigravity
  (agy 1.5.29), the three agents with threads on this Mac.
- **Raw data:** 30 sessions were loaded again over ACP. Each agent was started on its own
  account with agentZ's `initialize`, then sent `session/load`. No prompts were sent. Every
  `tool_call` and `tool_call_update` was recorded as it came.
- **Rendering:** 4,253 tool calls that agentZ stored for 9 threads were put through the app's
  own row code in a headless test on the Linux box. That gave the exact row text, kind and
  exit code agentZ draws for each.
- **References:** Zed at `6bc3a7c3` and t3code at `b9368d147`, both of December 15. A
  subthread read them; I checked its key claims.

Stored tool calls in the 9 threads, by the kind agentZ gave them:

| Agent | Calls | Commands | Reads | Edits | Search / fetch | Other |
|---|---|---|---|---|---|---|
| Claude Agent | 1,491 | 1,329 | 18 | 37 | 0 | 107 (agentZ tools, ToolSearch, TaskStop, questions) |
| Devin | 2,349 | 1,724 | 331 | 31 | 0 | 263 (258 of them "Read shell") |
| Antigravity | 413 | 173 | 157 | 60 | 17 | 6 |

The 30 sessions loaded again had more variety: Devin's grep, find, todo_write, MCP and hook
calls, and Antigravity's call_mcp_tool, update_steps and manage_task.

## What's lost, by agent

### Claude Agent

| Sent | Shown | Fix |
|---|---|---|
| Bash `description` (73% of commands: "Pull main and show the last commits") | Never | Round topic 1 |
| Live output and exit codes, which it sends only if the client asks (`_meta.terminal_output: true`). **Zed's latest still asks** (`agent_servers/src/acp/v1.rs:521`); agentZ doesn't. | Output only at the end. Exit code on 28 of 1,329 commands (read from text). | Round topic 4; ask for it and read `terminal_info` / `terminal_output` / `terminal_exit` on v1 |
| `_meta.claudeCode.toolName` and the top-level `name` | Dropped; tools are guessed from titles | Bug: read the name (t3code does: `name` → `_meta.toolName` → `_meta.claudeCode.toolName`) |
| ToolSearch `query`, TaskStop `task_id` | Rows say bare "ToolSearch", "TaskStop" | Bug: tool-calls-2 #18 and #9 already specify the words |
| Calls it dropped after a sibling failed (no input, "Claude stopped this tool call before it ran.") | 21 failed rows "Ran Terminal" | Round topic 9 |
| Write/Edit of one file in several hunks | "Edited 13 files", "Edited 22 files" | **Bug: counts hunks, not files.** Group diffs by path. |
| AskUserQuestion | Row is the whole question text | Bug: tool-calls-2 #9 says "Asked you" |
| `delegate_tasks` that failed on bad input | "Start 0 subthreads" (13 rows) | Bug: "Couldn't start subthreads" with the error line |
| agentZ tools not in `OwnTool` | "agentz: agentz_workspace_remove", "agentz: agentz_machine_list" | Bug: every agentZ tool gets words |

### Devin

| Sent | Shown | Fix |
|---|---|---|
| Exit code in `_meta.terminal_exit.exit_code`; status is always "completed" | 1,688 of 1,724 commands have no exit code. Exit 1 and 143 look like success. | Bug: read it. Round topic 5 decides the row. |
| Command title made of program names ("Ran git, ls", "Ran python3, scp, ssh") | That's all the row says; the command is only in the card | Round topic 1 |
| `cognition.ai/cwd` (the folder each command ran in) | Dropped | Round topic 3; also the card's folder |
| `get_output` / `kill_shell` / `write` to a shell (shell id only) | "Read shell" ×258, "Kill shell", "Wrote to `ssh -o UserKnow…`"; nothing to open | Round topic 6 |
| Tool-call `resource` content (the command preview, `tool://preview`) | Dropped | Round topic 7 |
| `todo_write` todos (`rawInput.todos`); no ACP plan updates | A row "Updated todo list (5 items)"; the plan bar stays empty | Bug: make them the thread's plan, as Antigravity's update_steps already is (tool-calls-2 #6) |
| Read `offset` / `limit` | Not in the row | Bug: tool-calls-2 #1 says the lines read show after the path |
| grep / find results | None sent, so none shown | Nothing to fix; Devin doesn't send them |
| Hooks ("Ran hook: bash '…agent-state.sh' session (session_start") | A row per hook, cut off mid-word | Round topic 8 |
| `cognition.ai/subagent_started` / `subagent_completed` | Not read (t3code reads them) | Worth a follow-up when Devin's subagents show up in threads |

### Antigravity

| Sent | Shown | Fix |
|---|---|---|
| Reads and edits titled "File <path>" (new in 1.5.x) | Rows "File crates/app/…" instead of "Read …" / "Edited …" | **Bug:** the title rules expect the old "Running view_file". Use the tool name (`read_file`, `edit_file`, `write_file`). |
| `StartLine` / `EndLine` | Not shown | Bug, as Devin's offset |
| `rawOutput {exit_code, output}`, and text starting "Command exited with code 0.\n\nCommand output:\n" with CRLF | Exit code on 1 of 173; the preamble and `\r` stay in the output | Bug: read `exit_code`, strip the preamble, normalize line ends (Zed does, #67368) |
| run_command `toolSummary` | Never | Round topic 1 |
| `call_mcp_tool` `resource_link` content (25) | Dropped | Round topic 7 |
| manage_task, ask_question | "Run manage_task", "Run ask_question" | Bug: words, per tool-calls-2 #9 |
| Paths relative to its own folder ("../agentZ/crates/…", "../../Library/…") | Shown as sent | Bug: resolve against the project and show it relative |
| search_web `"query" on Web` | "Searched for "…" on Web" with the quotes | Bug: tool-calls-2 #7's wording |

## Against Zed and t3code

- **Zed's row** is the agent's title, with an icon by kind and no folding of runs. Its strengths:
  - the terminal card (folder, time, exit code, Stop, truncation note), which agentZ copied;
  - `resource_link` and embedded resources drawn as links;
  - one location opens the file at its line ("Go to File");
  - a Paused state and an interrupted edit with Undo;
  - the tool's name as the icon's tooltip.
- **t3code's row** is a sentence per kind, which agentZ copied, with folded runs. agentZ's copy
  is missing:
  - telling tools apart by their real name;
  - MCP calls shown by their server (its icon, "Used Linear integration");
  - failure decided by the exit code and then the output;
  - "Read N files" counting files rather than calls;
  - a group knowing it holds a failure;
  - live command output;
  - a setting to hide successful tool calls.
- **Neither uses** Claude's Bash `description` or Antigravity's `toolSummary`, as far as the
  subthread read. Showing them would be agentZ's own (round topic 1).
- **A correction to the subthread's report:** it said terminal `_meta` is no gap because both
  use ACP v2. agentZ runs agents on v1 by default (v2 is the experimental switch), and Zed's v1
  client still sends `terminal_output: true`. On v1 the gap is real.

## What needs no design (my order to fix)

1. Read the tool's real name (`name`, `_meta.claudeCode.toolName`, Devin's
   `inferenceToolName`, Antigravity's `name`) and decide the row by it rather than the title.
   That fixes Antigravity's "File X", the bare ToolSearch / TaskStop / manage_task /
   ask_question rows, and leaves less guessing.
2. Read exit codes from all three agents: Devin's `terminal_exit`, Antigravity's
   `rawOutput.exit_code`, and Claude's via `terminal_output`. Then strip Antigravity's preamble
   and CRLF.
3. Count edited files by path, not hunks.
4. Turn Devin's `todo_write` into the thread's plan.
5. Show the line range for Antigravity reads (`StartLine`/`EndLine`) and Devin reads
   (`offset`/`limit`), and resolve Antigravity's `../` paths.
6. Give every agentZ tool words, and word a failed delegation properly.
7. Count "Read N files" by file, and keep the run's "1 failed" (tool-calls-2 #12) working once
   exit codes exist.

## Not verified

- Claude Agent's live output path end to end. Whether 0.117.1 sends output with
  `terminal_output` is confirmed in its binary, but I haven't run a command through it, since
  that would mean prompting a real agent. The mock agent would need to learn it first.
- Devin's replay only covers its most recent calls. Older ones in stored threads were
  compared from agentZ's transcripts.
- Gemini, Codex, OpenCode and Droid weren't checked: they have no threads on this Mac.
- The round's "today" lines are quoted from the rendered rows, not screenshots.
