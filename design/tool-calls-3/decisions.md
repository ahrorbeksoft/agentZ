# What tool calls lose: design decisions

Picked on the design board (`design/tool-calls-3/`, see `design/README.md`). Each section is the spec for that part: build the picked option as described, with the comments applied. Generated from `choices.json`; don't edit by hand.

## 1. What a command’s row says: Not decided yet

*Commands*

**Today:** Every command row is “Ran” and the command as typed. Claude Agent sends a one-line description with 3 of 4 of its commands (“Pull main and show the last commits”), and Antigravity a summary with every one (its toolSummary); agentZ shows neither. Devin titles a command by the programs in it, “Ran git, ls”, “Ran python3, scp, ssh”: that is all its row says, the command is only in the card. Of 4,253 calls, 3,226 were commands.

## 2. Commands of many lines: Not decided yet

*Commands*

**Today:** A command of several lines (a script fed to python3 with <<EOF, a loop) is put on one line in the row: “Ran python3 - <<'EOF' p='crates/app/src/settings.rs' s=open(p).read() s=s.replace(…”. Opened, the card shows it the same way, then its output. 397 of the commands were scripts like this, most of them edits the agent made by script.

## 3. Where a command ran: Not decided yet

*Commands*

**Today:** Agents say where a command runs in the command itself: “cd "/Users/ana/Library/Application Support/agentZ/pastures/agentZ/agentz-3e59b2" && cargo test”, or “ssh -o UserKnownHostsFile=/tmp/devin-linux2-known -o StrictHostKeyChecking=accept-new ubuntu@devin-linux … ’cargo build’”. The row shows all of it, so the folder or the ssh options fill the row and the command is cut off. Devin also sends the folder each command ran in (cognition.ai/cwd), which agentZ drops. 742 rows start with a cd (510) or an ssh (232).

## 4. Claude Agent’s output while a command runs: Not decided yet

*Commands*

**Today:** Claude Agent runs commands itself and sends their output only at the end, as text. It can send it as it comes, with the exit code, to a client that asks for it, and Zed asks; agentZ doesn’t. So a 2-minute build is a spinner and nothing else until it ends, and a Claude Agent command never shows an exit code (28 of 1,329 had one, read out of its text).

## 5. A command that exits with an error: Not decided yet

*Commands*

**Today:** Devin and Antigravity say a command “completed” whatever its exit code, and give the code apart (Devin in its terminal_exit, Antigravity in its output and “Command exited with code 1.”). agentZ reads neither, so of 1,897 of their commands only 37 have an exit code, and a build that failed with exit 101 looks like it passed. (Once read, the card shows it, as tool-calls-2 picked.) The question here is the row.

## 6. Reading and stopping a command left running: Not decided yet

*Commands left running*

**Today:** An agent can leave a command running and come back to it. Devin then makes a row each time it reads it, “Read shell” (258 rows, the most common after reads), stops it, “Kill shell”, or types into it, “Wrote to `ssh -o UserKnow…`”; none says which command, and none opens to anything. Claude Agent’s are “TaskStop” with nothing more. The output they got is lost: Devin sends it with the command’s first row.

## 7. Files and links a tool gives back: Not decided yet

*What else is lost*

**Today:** A tool can answer with a link to a file or page as well as text. Antigravity’s MCP calls did 25 times (a thread, an artifact, a file), and Devin sends a preview of each command that way. agentZ drops them: the row opens to the text only, or to nothing.

## 8. An agent’s hooks: Not decided yet

*What else is lost*

**Today:** Devin reports the hooks it runs (scripts a user set to run on its events) as tool calls: “Ran hook: bash '/Users/ana/.config/herdr/hooks/agent-state.sh' session (session_start”. They come at a session’s start and on each prompt, before anything the agent did.

## 9. Calls the agent dropped before they ran: Not decided yet

*What else is lost*

**Today:** When one of several commands Claude Agent starts at once fails, it drops the rest before they run. Each is a failed row, “Ran Terminal” with “Failed”, that opens to “Claude stopped this tool call before it ran.” It sends no command for them (21 such rows), and they’re missing from its own record of the session.

## 10. Going to the file a read or search touched: Not decided yet

*What else is lost*

**Today:** Reads are rows only (tool-calls-2’s pick), and every agent sends the file and line each read, edit and search touched (its locations). Clicking a read’s row does nothing; only an edit’s header has Open, into the diff panel.
