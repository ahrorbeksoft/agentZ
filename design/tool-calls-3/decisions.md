# What tool calls lose: design decisions

Picked on the design board (`design/tool-calls-3/`, served by `design-board`). Each section is the spec for that part: build the picked option as described, with the comments applied. Generated from `choices.json`; don't edit by hand.

**Status: open.** 10 of 13 topics settled; still open: A read opens the same way for every agent, Rows that open to nothing, or only to JSON, Seeing exactly what an agent sent.

## 1. What a command’s row says: C. Only the description; the command in the card

*Commands*

**Today:** Every command row is “Ran” and the command as typed. Claude Agent sends a one-line description with 3 of 4 of its commands (“Pull main and show the last commits”), and Antigravity a summary with every one (its toolSummary); agentZ shows neither. Devin titles a command by the programs in it, “Ran git, ls”, “Ran python3, scp, ssh”: that is all its row says, the command is only in the card. Of 4,253 calls, 3,226 were commands.

**C. Only the description; the command in the card** (from new): With a description, the row is only that: “Pull main and show the last commits”. The command shows when the row opens, in the card’s header. Rows without one stay as today.

**Comment on C:** some acps do this some dont, so if provides this if not the old way

## 2. Commands of many lines: A. Its first line and how many more; the script in the card

*Commands*

**Today:** A command of several lines (a script fed to python3 with <<EOF, a loop) is put on one line in the row: “Ran python3 - <<'EOF' p='crates/app/src/settings.rs' s=open(p).read() s=s.replace(…”. Opened, the card shows it the same way, then its output. 397 of the commands were scripts like this, most of them edits the agent made by script.

**A. Its first line and how many more; the script in the card** (from new): The row shows the command’s first line and “+4 lines”, dimmer (or the description, by the last topic). Opened, the card shows the script as a file: its lines, numbered, in its language’s colors, then the output under a line.

## 3. Where a command ran: A. Take the place out of the command, say it dimmer

*Commands*

**Today:** Agents say where a command runs in the command itself: “cd "/Users/ana/Library/Application Support/agentZ/pastures/agentZ/agentz-3e59b2" && cargo test”, or “ssh -o UserKnownHostsFile=/tmp/devin-linux2-known -o StrictHostKeyChecking=accept-new ubuntu@devin-linux … ’cargo build’”. The row shows all of it, so the folder or the ssh options fill the row and the command is cut off. Devin also sends the folder each command ran in (cognition.ai/cwd), which agentZ drops. 742 rows start with a cd (510) or an ssh (232).

**A. Take the place out of the command, say it dimmer** (from new): A leading “cd &&” and an ssh wrapper’s options come out of the row; what’s left is the command. Where it ran follows dimmer: a pasture or worktree by its name (“in agentz-3e59b2”), another folder by its last part, an ssh by its host (“on devin-linux”). Nothing is added in the project’s own folder. The card shows the command whole.

## 4. Claude Agent’s output while a command runs: A. Live in the card, as Zed

*Commands*

**Today:** Claude Agent runs commands itself and sends their output only at the end, as text. It can send it as it comes, with the exit code, to a client that asks for it, and Zed asks; agentZ doesn’t. So a 2-minute build is a spinner and nothing else until it ends, and a Claude Agent command never shows an exit code (28 of 1,329 had one, read out of its text).

**A. Live in the card, as Zed** (from Zed (it asks Claude Agent for terminal output)): agentZ asks Claude Agent for its commands’ output as Zed does. Opened while it runs, the card shows the output as it comes, with the time ticking and Stop; at the end, its exit code. Closed, the row is as today.

## 5. A command that exits with an error: B. The exit code at the row’s end

*Commands*

**Today:** Devin and Antigravity say a command “completed” whatever its exit code, and give the code apart (Devin in its terminal_exit, Antigravity in its output and “Command exited with code 1.”). agentZ reads neither, so of 1,897 of their commands only 37 have an exit code, and a build that failed with exit 101 looks like it passed. (Once read, the card shows it, as tool-calls-2 picked.) The question here is the row.

**B. The exit code at the row’s end** (from new): The row keeps its state from the agent and ends in its exit code when it isn’t 0: “Exit 101” in red, “Exit 1” dim for grep, diff and test (which use 1 for “nothing found” or “different”). The card has it as picked; a run counts only red ones as failed.

## 6. Reading and stopping a command left running: A. They join the command’s row

*Commands left running*

**Today:** An agent can leave a command running and come back to it. Devin then makes a row each time it reads it, “Read shell” (258 rows, the most common after reads), stops it, “Kill shell”, or types into it, “Wrote to `ssh -o UserKnow…`”; none says which command, and none opens to anything. Claude Agent’s are “TaskStop” with nothing more. The output they got is lost: Devin sends it with the command’s first row.

**A. They join the command’s row** (from new): Reading a command left running makes no row of its own: the command’s row stays live (spinner, time), its card has the output as read, and ends “Stopped” when the agent stops it. Typing into it shows in the card, as a line “⏎ yes”. A run counts the command once.

## 7. Files and links a tool gives back: A. Links under the output, as Zed

*What else is lost*

**Today:** A tool can answer with a link to a file or page as well as text. Antigravity’s MCP calls did 25 times (a thread, an artifact, a file), and Devin sends a preview of each command that way. agentZ drops them: the row opens to the text only, or to nothing.

**A. Links under the output, as Zed** (from Zed (render_resource_link)): Each link is a line under what the tool gave back, after a thin rule on its left, as Zed draws them: a file by its path in the project (with its line), anything else by its address. A file opens in agentZ’s file viewer, a page in the browser.

## 8. An agent’s hooks: A. Hidden unless it failed

*What else is lost*

**Today:** Devin reports the hooks it runs (scripts a user set to run on its events) as tool calls: “Ran hook: bash '/Users/ana/.config/herdr/hooks/agent-state.sh' session (session_start”. They come at a session’s start and on each prompt, before anything the agent did.

**A. Hidden unless it failed** (from new): Hooks that ran fine make no row. A failed one is a row, “Hook session_start failed” in red, opening to what it printed.

## 9. Calls the agent dropped before they ran: A. Hidden

*What else is lost*

**Today:** When one of several commands Claude Agent starts at once fails, it drops the rest before they run. Each is a failed row, “Ran Terminal” with “Failed”, that opens to “Claude stopped this tool call before it ran.” It sends no command for them (21 such rows), and they’re missing from its own record of the session.

**A. Hidden** (from new): A call that never ran and has nothing to show makes no row, and the run doesn’t count it.

## 10. Going to the file a read or search touched: A. Click the path to open it at its line

*What else is lost*

**Today:** Reads are rows only (tool-calls-2’s pick), and every agent sends the file and line each read, edit and search touched (its locations). Clicking a read’s row does nothing; only an edit’s header has Open, into the diff panel.

**A. Click the path to open it at its line** (from Zed (Go to File on a call with one location)): A read’s or search’s path is a link on hover: clicking it opens the file in agentZ’s file viewer tab at the line the agent started at.

## 11. A read opens the same way for every agent: Not decided yet

*Opening a row*

**Today:** A read opens to whatever the agent sent, as printed, so it looks different for each agent. Claude Agent sends the lines with its numbers in the text (“95⇥self.project_copies…”). Antigravity sends “Showing lines 1-43 of 43” and then “1: …” before each line, or for a long file “Partial read (lines 1-800 of 3652). Showing bytes 0-46080…”. Devin’s read sends only “280 lines” (1,558 of its 1,942 text reads) or an image’s size, “1280x800”, never the lines; and when Devin reads with sed, its row is “Read lines 20-45 in …” and opens to the bare lines in a command’s card. Older Antigravity reads (“Running view_file”) open to nothing but their JSON. In October each of these opened to one file view with the numbers in a gutter; that was removed on December 8 with the move to the new ACP SDK (commit 4c8f5efb), with most of tool-calls-2’s per-agent handling.

## 12. Rows that open to nothing, or only to JSON: Not decided yet

*Opening a row*

**Today:** A row has a chevron whenever the call has text, a diff, a terminal, an image or its input, but a command never shows its input. So a command that printed nothing (808 of Claude Agent’s, 289 of Devin’s, about 100 of Antigravity’s) and an Antigravity edit with no diff (“Running edit_file”, 61) have a chevron and open to nothing. Tools that send back nothing open to their input as a JSON block only: Devin’s “Read shell” (2,230, {"shell_id": "7941f6", "timeout": 1000}), its grep and find (it never sends their results), skills (“Invoked skill design-board”), Antigravity’s web searches, manage_task and update_steps.

## 13. Seeing exactly what an agent sent: Not decided yet

*Opening a row*

**Today:** agentZ keeps what it made of a tool call, not what the agent sent. Its kind, raw output, metadata (the tool’s real name, Devin’s folder and exit code, Claude Agent’s description), links and each update are gone once drawn; only the input shows, as “Input”. To find any of this out, the agent’s session had to be loaded again by hand, outside the app.
