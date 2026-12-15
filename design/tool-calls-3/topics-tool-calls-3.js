// What agents send about their tool calls that agentZ drops or shows badly, from 4,253 real tool
// calls of Claude Agent, Devin and Antigravity on this Mac (their sessions loaded again over ACP
// and compared with what agentZ stored and drew). Built on mock-tool-calls-3.js (tool-calls-2’s helpers).

const SECTION_COMMANDS = 'Commands';
const SECTION_SHELLS = 'Commands left running';
const SECTION_OTHER = 'What else is lost';
const TERM = I('z-terminal');
const RS = I('z-file');

// Zed's terminal card (picked in tool-calls-2), with what each topic puts in its header.
const card = (command, lines, { folder = '~/agentZ', time = '0.4s', exit = '', failed = false, running = false, note = '' } = {}) => `<div style="border:1px ${failed ? 'dashed' : 'solid'} ${failed ? 'rgba(208,114,119,.6)' : 'var(--b)'};border-radius:6px;overflow:hidden;flex:none">
  <div class="row" style="height:30px;gap:6px;padding:0 6px 0 8px;background:${COLORS.head};border-bottom:1px solid var(--bv);font-size:12px;color:var(--mu)">
    <span style="display:inline-flex;color:${DIM}">${ic('z-terminal', 'xs')}</span><span class="trunc" style="font:12px ${MONO};color:var(--t)">${command}</span>${folder ? `<span class="none" style="color:var(--ph)">${folder}</span>` : ''}<span class="grow"></span>
    ${note}<span class="none" style="color:var(--ph)">${time}</span>${exit ? `<span class="none" style="color:${failed ? COLORS.error : 'var(--ph)'}">${exit}</span>` : ''}${running ? `<span class="none row" style="gap:3px;color:var(--mu);margin-left:4px">${ic('z-stop', 'xs')}Stop</span>` : ''}${miniButton('z-copy')}</div>
  <div style="background:var(--ed);padding:6px 10px;font:12px/17px ${MONO};color:var(--t);white-space:pre;overflow:hidden">${lines.map(escHtml).join('\n')}</div></div>`;
const caption = (text) => `<div style="font-size:11px;color:var(--ph);margin:4px 0 0 32px">${text}</div>`;
const red = (text) => `<span class="none" style="font-size:12px;color:${COLORS.error};margin-right:2px">${text}</span>`;
const exitDim = (text) => `<span class="none" style="font-size:12px;color:var(--ph);margin-right:2px">${text}</span>`;

const CARGO = ['   Compiling app v0.6.7 (/Users/ana/agentZ/crates/app)', '    Finished `dev` profile [unoptimized + debuginfo] target(s) in 41.20s'];
const HEREDOC = ["python3 - <<'EOF'", "p='crates/app/src/settings.rs'", 's=open(p).read()', "s=s.replace('dictation: false', 'dictation: true')", 'open(p,"w").write(s)', 'EOF'];

// 1. What a command's row says -------------------------------------------------------------
TOPICS.push({
  id: 'command-row', section: SECTION_COMMANDS, title: 'What a command’s row says', rec: 'A',
  now: 'Every command row is “Ran” and the command as typed. Claude Agent sends a one-line description with 3 of 4 of its commands (“Pull main and show the last commits”), and Antigravity a summary with every one (its toolSummary); agentZ shows neither. Devin titles a command by the programs in it, “Ran git, ls”, “Ran python3, scp, ssh”: that is all its row says, the command is only in the card. Of 4,253 calls, 3,226 were commands.',
  issues: ['A row of shell is hard to scan: “Ran git pull --ff-only origin main 2>&1 | tail -20 && git log --oneline -10”.', 'Claude Agent’s and Antigravity’s own words for what the command is for are thrown away.', 'Devin’s rows don’t say what ran: 229 rows read “Ran ssh…”, 32 “Ran grep, ls”.'],
  options: [
    { key: 'A', name: 'What it’s for, then the command dimmer', from: 'new (from Claude Agent’s and Antigravity’s own fields)',
      desc: 'When the agent says what a command is for, the row says that in the rows’ gray and the command after it, dimmer, in the code font, cut off with “…”. Without a description the row stays “Ran” and the command. Devin’s rows show the command instead of the programs’ names. The card shows the whole command.',
      good: 'A run reads as steps: what the agent did, then how. Still says exactly what ran.', cost: 'Two texts on one line: a long description leaves little room for the command.',
      mock: () => tframe(stack(
        row(TERM, subj('Pull main and show the last commits') + dimTrunc('git pull --ff-only origin main 2>&1 | tail -20 && git…', `font-family:${MONO}`)),
        row(TERM, subj('Find where the font family is set') + dimTrunc('grep -rn "ui_font_family\\|SystemUIFont" crates/', `font-family:${MONO}`)),
        row(TERM, verb('Ran') + code('git status --short')),
        row(TERM, verb('Ran') + code('ls design/ && cat design/README.md | head -60')),
        caption('Claude Agent, Antigravity, then two commands with no description (the second from Devin, which said “Ran ls, cat”).')), 150) },
    { key: 'B', name: 'The command, the description dimmer', from: 'new',
      desc: 'The row keeps “Ran” and the command; the description follows it, dimmer, where there is room. Devin’s rows show the command.',
      good: 'The command stays first, as today, for those who read commands.', cost: 'Long commands push the description out; it’s mostly seen on short ones.',
      mock: () => tframe(stack(
        row(TERM, verb('Ran') + code('git pull --ff-only origin main 2>&1 | tail -20') + dim('Pull main and show the last commits')),
        row(TERM, verb('Ran') + code('grep -rn "ui_font_family" crates/') + dim('Find where the font family is set')),
        row(TERM, verb('Ran') + code('git status --short'))), 104) },
    { key: 'C', name: 'Only the description; the command in the card', from: 'new',
      desc: 'With a description, the row is only that: “Pull main and show the last commits”. The command shows when the row opens, in the card’s header. Rows without one stay as today.',
      good: 'The calmest run: plain sentences.', cost: 'To see what really ran you open the row; a misleading description hides the command.',
      mock: () => tframe(stack(
        row(TERM, subj('Pull main and show the last commits'), { hover: true, open: true }),
        out(card('git pull --ff-only origin main 2>&1 | tail -20 && git log --oneline -10', ['Already up to date.', '12af6f35 Ship the Mac app’s dictation helper in releases'], { time: '1.2s' })),
        row(TERM, subj('Find where the font family is set'))), 170) },
    { key: 'D', name: 'Today’s rows, Devin’s fixed', from: 'agentZ',
      desc: 'Rows stay “Ran” and the command. Devin’s say the command too, not the programs. Descriptions aren’t shown.',
      good: 'Smallest change.', cost: 'The agents’ own words stay lost.',
      mock: () => tframe(stack(row(TERM, verb('Ran') + code('git pull --ff-only origin main 2>&1 | tail -20 && git log --oneline -10')), row(TERM, verb('Ran') + code('ssh devbox1 \'cd projects/agentZ && git pull\''))), 80) },
  ],
});

// 2. Commands of many lines ---------------------------------------------------------------
TOPICS.push({
  id: 'scripts', section: SECTION_COMMANDS, title: 'Commands of many lines', rec: 'A',
  now: 'A command of several lines (a script fed to python3 with <<EOF, a loop) is put on one line in the row: “Ran python3 - <<\'EOF\' p=\'crates/app/src/settings.rs\' s=open(p).read() s=s.replace(…”. Opened, the card shows it the same way, then its output. 397 of the commands were scripts like this, most of them edits the agent made by script.',
  issues: ['The row is the script’s first few statements run together, which says nothing.', 'The script isn’t readable in the card either: no lines, no colors.'],
  options: [
    { key: 'A', name: 'Its first line and how many more; the script in the card', from: 'new',
      desc: 'The row shows the command’s first line and “+4 lines”, dimmer (or the description, by the last topic). Opened, the card shows the script as a file: its lines, numbered, in its language’s colors, then the output under a line.',
      good: 'The row stays one short line; the script reads as code when you want it.', cost: 'Telling the script’s language from python3, node or bash in its first line.',
      mock: () => tframe(stack(
        row(TERM, verb('Ran') + codeNone("python3 - <<'EOF'") + dim('+5 lines'), { hover: true, open: true }),
        out(fileView(highlighted(HEREDOC.slice(1, 5)), { icon: 'z-terminal', title: "python3 - <<'EOF'", meta: '4 lines', numbers: 1, buttons: true }) + printed('(no output)'))), 230) },
    { key: 'B', name: 'Say what kind of script it is', from: 'new',
      desc: 'The row names it: “Ran a Python script”, “Ran a shell loop”, with the file it opens first when it opens one (“on crates/app/src/settings.rs”), dimmer. Opened, as A.',
      good: 'Reads as a sentence even without the agent’s description.', cost: 'Guessing what a script touches from its text is often wrong.',
      mock: () => tframe(stack(row(TERM, verb('Ran a Python script') + dimTrunc('on crates/app/src/settings.rs')), row(TERM, verb('Ran a shell loop') + dimTrunc('for d in */; do …'))), 80) },
    { key: 'C', name: 'Today', from: 'agentZ', desc: 'As today: the script on one line.', good: 'Nothing to build.', cost: 'Unreadable rows and cards.',
      mock: () => tframe(stack(row(TERM, verb('Ran') + code("python3 - <<'EOF' p='crates/app/src/settings.rs' s=open(p).read() s=s.replace('dictation: false', …"))), 54) },
  ],
});

// 3. Where a command ran ---------------------------------------------------------------------
TOPICS.push({
  id: 'where', section: SECTION_COMMANDS, title: 'Where a command ran', rec: 'A',
  now: 'Agents say where a command runs in the command itself: “cd \"/Users/ana/Library/Application Support/agentZ/pastures/agentZ/agentz-3e59b2\" && cargo test”, or “ssh -o UserKnownHostsFile=/tmp/devin-linux2-known -o StrictHostKeyChecking=accept-new ubuntu@devin-linux … ’cargo build’”. The row shows all of it, so the folder or the ssh options fill the row and the command is cut off. Devin also sends the folder each command ran in (cognition.ai/cwd), which agentZ drops. 742 rows start with a cd (510) or an ssh (232).',
  issues: ['The part that matters, the command, is what gets cut off.', 'Devin’s own record of the folder is thrown away, so the card’s folder is guessed.'],
  options: [
    { key: 'A', name: 'Take the place out of the command, say it dimmer', from: 'new',
      desc: 'A leading “cd <folder> &&” and an ssh wrapper’s options come out of the row; what’s left is the command. Where it ran follows dimmer: a pasture or worktree by its name (“in agentz-3e59b2”), another folder by its last part, an ssh by its host (“on devin-linux”). Nothing is added in the project’s own folder. The card shows the command whole.',
      good: 'Rows show the command; the place is still there, short.', cost: 'Parsing shells is never perfect: anything unusual stays as typed.',
      mock: () => tframe(stack(
        row(TERM, verb('Ran') + code('cargo test -p app dictation') + dim('in agentz-3e59b2')),
        row(TERM, verb('Ran') + code('cargo build -p app') + dim('on devin-linux')),
        row(TERM, verb('Ran') + code('git status --short'))), 104) },
    { key: 'B', name: 'Only take it out; the card says where', from: 'Zed (its terminal card)',
      desc: 'The row shows just the command; the folder or host is in the card’s header when opened, as Zed’s card has the folder.',
      good: 'The shortest rows.', cost: 'A run in three pastures looks like three runs in one place.',
      mock: () => tframe(stack(row(TERM, verb('Ran') + code('cargo test -p app dictation'), { hover: true, open: true }), out(card('cargo test -p app dictation', ['test result: ok. 29 passed; 0 failed'], { folder: 'pastures/agentz-3e59b2', time: '18s' }))), 120) },
    { key: 'C', name: 'Today', from: 'agentZ', desc: 'The command as typed.', good: 'Exact.', cost: 'The command is cut off.',
      mock: () => tframe(stack(row(TERM, verb('Ran') + code('cd "/Users/ana/Library/Application Support/agentZ/pastures/agentZ/agentz-3e59b2" && cargo test -p app dictation'))), 54) },
  ],
});

// 4. Claude Agent's output while a command runs ---------------------------------------------
TOPICS.push({
  id: 'live', section: SECTION_COMMANDS, title: 'Claude Agent’s output while a command runs', rec: 'A',
  now: 'Claude Agent runs commands itself and sends their output only at the end, as text. It can send it as it comes, with the exit code, to a client that asks for it, and Zed asks; agentZ doesn’t. So a 2-minute build is a spinner and nothing else until it ends, and a Claude Agent command never shows an exit code (28 of 1,329 had one, read out of its text).',
  issues: ['No sign of progress on long commands.', 'No exit code, so the card’s “Exit code 1” and the run’s “1 failed” never show for Claude Agent.'],
  options: [
    { key: 'A', name: 'Live in the card, as Zed', from: 'Zed (it asks Claude Agent for terminal output)',
      desc: 'agentZ asks Claude Agent for its commands’ output as Zed does. Opened while it runs, the card shows the output as it comes, with the time ticking and Stop; at the end, its exit code. Closed, the row is as today.',
      good: 'Claude Agent’s commands work like every other terminal in agentZ.', cost: 'More messages from the agent while it runs.',
      mock: () => tframe(stack(row(TERM, shine('Running') + code('cargo build -p app'), { trailing: spinner(), hover: true, open: true }), out(card('cargo build -p app', [...CARGO.slice(0, 1), '   Compiling agent_thread v0.6.7', '   Compiling agentz_server v0.6.7'], { time: '38s', running: true }))), 150) },
    { key: 'B', name: 'A, and the last line under the row', from: 'new',
      desc: 'As A, and while a command runs closed, its newest line of output shows under the row, dim, in the code font, so you see it moving without opening it.',
      good: 'Progress at a glance.', cost: 'The line under the row flickers on fast output.',
      mock: () => tframe(stack(row(TERM, shine('Running') + code('cargo build -p app'), { trailing: spinner() }), `<div style="margin:-2px 0 2px 32px;font:12px/17px ${MONO};color:var(--ph)">   Compiling agentz_server v0.6.7</div>`), 72) },
    { key: 'C', name: 'Today', from: 'agentZ', desc: 'Output at the end, no exit code.', good: 'Nothing to build.', cost: 'Long commands are opaque.',
      mock: () => tframe(stack(row(TERM, shine('Running') + code('cargo build -p app'), { trailing: spinner() })), 54) },
  ],
});

// 5. Exit codes -----------------------------------------------------------------------------
TOPICS.push({
  id: 'exit', section: SECTION_COMMANDS, title: 'A command that exits with an error', rec: 'B',
  now: 'Devin and Antigravity say a command “completed” whatever its exit code, and give the code apart (Devin in its terminal_exit, Antigravity in its output and “Command exited with code 1.”). agentZ reads neither, so of 1,897 of their commands only 37 have an exit code, and a build that failed with exit 101 looks like it passed. (Once read, the card shows it, as tool-calls-2 picked.) The question here is the row.',
  issues: ['A failed build or test run looks done.', 'But exit 1 isn’t always a failure: grep finding nothing exits 1, and so does a diff with changes.'],
  options: [
    { key: 'A', name: 'Any exit but 0 fails the row', from: 'Zed (its terminal card)',
      desc: 'A command that exited with anything but 0 is failed, as Zed draws it: “Failed” in red at the row’s end, the card’s border dashed red, and the run counts it in “1 failed”.',
      good: 'Simple and the same for every agent.', cost: 'A grep that found nothing shows as failed.',
      mock: () => tframe(stack(row(TERM, verb('Ran') + code('cargo test -p app'), { trailing: red('Failed') }), row(TERM, verb('Ran') + code('grep -rn "legacy_font" crates/'), { trailing: red('Failed') })), 80) },
    { key: 'B', name: 'The exit code at the row’s end', from: 'new',
      desc: 'The row keeps its state from the agent and ends in its exit code when it isn’t 0: “Exit 101” in red, “Exit 1” dim for grep, diff and test (which use 1 for “nothing found” or “different”). The card has it as picked; a run counts only red ones as failed.',
      good: 'Says what happened without calling a grep a failure.', cost: 'A small rule for the commands whose 1 means no.',
      mock: () => tframe(stack(row(TERM, verb('Ran') + code('cargo test -p app'), { trailing: red('Exit 101') }), row(TERM, verb('Ran') + code('grep -rn "legacy_font" crates/'), { trailing: exitDim('Exit 1') }), row(TERM, verb('Ran') + code('git status --short'))), 104) },
    { key: 'C', name: 'Only in the card', from: 'agentZ (tool-calls-2’s pick)',
      desc: 'The row is as today; the exit code is in the card’s header when opened, and its border dashed red.',
      good: 'No change to rows.', cost: 'A failed build is found only by opening it.',
      mock: () => tframe(stack(row(TERM, verb('Ran') + code('cargo test -p app'), { hover: true, open: true }), out(card('cargo test -p app', ['test result: FAILED. 972 passed; 1 failed'], { exit: 'Exit code 101', failed: true, time: '1m 4s' }))), 120) },
  ],
});

// 6. Commands left running ------------------------------------------------------------------
TOPICS.push({
  id: 'shells', section: SECTION_SHELLS, title: 'Reading and stopping a command left running', rec: 'A',
  now: 'An agent can leave a command running and come back to it. Devin then makes a row each time it reads it, “Read shell” (258 rows, the most common after reads), stops it, “Kill shell”, or types into it, “Wrote to `ssh -o UserKnow…`”; none says which command, and none opens to anything. Claude Agent’s are “TaskStop” with nothing more. The output they got is lost: Devin sends it with the command’s first row.',
  issues: ['A run of “Read shell, Read shell, Read shell” says nothing.', 'You can’t tell which command was read, stopped or typed into.'],
  options: [
    { key: 'A', name: 'They join the command’s row', from: 'new',
      desc: 'Reading a command left running makes no row of its own: the command’s row stays live (spinner, time), its card has the output as read, and ends “Stopped” when the agent stops it. Typing into it shows in the card, as a line “⏎ yes”. A run counts the command once.',
      good: 'One command, one row, whatever the agent does with it.', cost: 'The run doesn’t show that the agent waited on it, or when.',
      mock: () => tframe(stack(row(TERM, verb('Running') + code('npm run dev') + dim('in background'), { trailing: spinner(), hover: true, open: true }), out(card('npm run dev', ['  VITE v6.1.0  ready in 412 ms', '  ➜  Local:   http://localhost:5173/', '  page reload src/cart/total.ts'], { time: '4m 12s', running: true }))), 150) },
    { key: 'B', name: 'Rows that name the command', from: 'new',
      desc: 'Each still a row, saying which command: “Read output of `npm run dev`” with “3 new lines” dimmer, “Stopped `npm run dev`”, “Typed `yes ⏎` into `ssh devbox1`”. Opened, the output it read.',
      good: 'Shows each thing the agent did, in order.', cost: 'Still many rows for one command.',
      mock: () => tframe(stack(row(TERM, verb('Read output of') + code('npm run dev') + dim('3 new lines')), row(TERM, verb('Read output of') + code('npm run dev') + dim('no new lines')), row(I('z-stop'), verb('Stopped') + code('npm run dev'))), 104) },
    { key: 'C', name: 'Hidden; the run counts them', from: 'new',
      desc: 'No rows. The run’s line says “checked a command 3 times” after the rest.',
      good: 'Quiet.', cost: 'What the agent read is gone.',
      mock: () => tframe(stack(runRow('Read 2 files, ran 1 command and checked it 3 times')), 54) },
  ],
});

// 7. Links in tool output -------------------------------------------------------------------
TOPICS.push({
  id: 'links', section: SECTION_OTHER, title: 'Files and links a tool gives back', rec: 'A',
  now: 'A tool can answer with a link to a file or page as well as text. Antigravity’s MCP calls did 25 times (a thread, an artifact, a file), and Devin sends a preview of each command that way. agentZ drops them: the row opens to the text only, or to nothing.',
  issues: ['What the tool pointed to can’t be opened.'],
  options: [
    { key: 'A', name: 'Links under the output, as Zed', from: 'Zed (render_resource_link)',
      desc: 'Each link is a line under what the tool gave back, after a thin rule on its left, as Zed draws them: a file by its path in the project (with its line), anything else by its address. A file opens in agentZ’s file viewer, a page in the browser.',
      good: 'Nothing a tool gave back is lost.', cost: 'One more line per link.',
      mock: () => tframe(stack(row(I('agentz'), verb('Published') + subj('Tool calls report'), { hover: true, open: true }), out(printed('{"artifactId":"a-91","version":1}') + `<div style="border-left:1px solid var(--b);padding-left:10px;display:flex;flex-direction:column;gap:2px">${['agentz://artifact/a-91', 'crates/app/src/tool_calls.rs#L120'].map((t) => `<span class="row" style="gap:4px;font-size:12px;color:var(--mu)">${ic('z-arrow-up-right', 'xs')}${t}</span>`).join('')}</div>`)), 150) },
    { key: 'B', name: 'Links as Open buttons in the row', from: 'new',
      desc: 'The row ends in “Open” (or “Open 2”), which opens the link, or lists them when there are several.',
      good: 'Reachable without opening the row.', cost: 'Doesn’t say what it opens until clicked.',
      mock: () => tframe(stack(row(I('agentz'), verb('Published') + subj('Tool calls report'), { trailing: openButton() })), 54) },
  ],
});

// 8. Hooks -----------------------------------------------------------------------------------
TOPICS.push({
  id: 'hooks', section: SECTION_OTHER, title: 'An agent’s hooks', rec: 'A',
  now: 'Devin reports the hooks it runs (scripts a user set to run on its events) as tool calls: “Ran hook: bash \'/Users/ana/.config/herdr/hooks/agent-state.sh\' session (session_start”. They come at a session’s start and on each prompt, before anything the agent did.',
  issues: ['A thread starts with a row about a script you set up once, cut off mid-word.'],
  options: [
    { key: 'A', name: 'Hidden unless it failed', from: 'new',
      desc: 'Hooks that ran fine make no row. A failed one is a row, “Hook session_start failed” in red, opening to what it printed.',
      good: 'Only what needs you shows.', cost: 'You can’t see that a hook ran.',
      mock: () => tframe(stack(row(I('z-hammer'), verb('Hook') + code('session_start') + verb('failed'), { trailing: red('Exit 1') })), 54) },
    { key: 'B', name: 'One dim line', from: 'new',
      desc: 'Each hook is a short dim line, “Hook session_start ran”, like the mode-switch line.',
      good: 'Visible but out of the way.', cost: 'Still a line per prompt.',
      mock: () => tframe(stack(`<div class="row" style="gap:8px;height:22px;font-size:12px;color:var(--ph);margin-left:6px">${ic('z-hammer', 'xs')}Hook session_start ran · agent-state.sh</div>`), 50) },
  ],
});

// 9. Calls stopped before they ran -----------------------------------------------------------
TOPICS.push({
  id: 'skipped', section: SECTION_OTHER, title: 'Calls the agent dropped before they ran', rec: 'A',
  now: 'When one of several commands Claude Agent starts at once fails, it drops the rest before they run. Each is a failed row, “Ran Terminal” with “Failed”, that opens to “Claude stopped this tool call before it ran.” It sends no command for them (21 such rows), and they’re missing from its own record of the session.',
  issues: ['Rows say “Terminal” and failed, though nothing ran.', 'The run says “3 failed” for one failure.'],
  options: [
    { key: 'A', name: 'Hidden', from: 'new',
      desc: 'A call that never ran and has nothing to show makes no row, and the run doesn’t count it.',
      good: 'The run shows what happened.', cost: 'You don’t see that the agent meant to run more.',
      mock: () => tframe(stack(row(TERM, verb('Ran') + code('cargo test -p app'), { trailing: red('Exit 101') })), 54) },
    { key: 'B', name: '“Skipped”, dim', from: 'new',
      desc: 'One dim row, “Skipped 2 commands after the one that failed”, under the failed one.',
      good: 'Honest about what was planned.', cost: 'Says nothing about which commands (the agent doesn’t send them).',
      mock: () => tframe(stack(row(TERM, verb('Ran') + code('cargo test -p app'), { trailing: red('Exit 101') }), row(TERM, `<span class="none" style="color:var(--ph)">Skipped 2 commands after the one that failed</span>`, { iconColor: 'var(--ph)' })), 80) },
  ],
});

// 10. Opening the file a call touched --------------------------------------------------------
TOPICS.push({
  id: 'go-to-file', section: SECTION_OTHER, title: 'Going to the file a read or search touched', rec: 'A',
  now: 'Reads are rows only (tool-calls-2’s pick), and every agent sends the file and line each read, edit and search touched (its locations). Clicking a read’s row does nothing; only an edit’s header has Open, into the diff panel.',
  issues: ['To look at what the agent read, you find the file yourself.'],
  options: [
    { key: 'A', name: 'Click the path to open it at its line', from: 'Zed (Go to File on a call with one location)',
      desc: 'A read’s or search’s path is a link on hover: clicking it opens the file in agentZ’s file viewer tab at the line the agent started at.',
      good: 'One click from the thread to the code.', cost: 'Only for files on the thread’s machine.',
      mock: () => tframe(stack(row(I('z-ts'), verb('Read') + `<span class="none" style="color:var(--ac);text-decoration:underline">crates/app/src/tool_calls.rs</span>` + dim('lines 120–260'), { hover: true })), 54) },
    { key: 'B', name: 'An Open button on hover', from: 'agentZ (the edit header’s Open)',
      desc: 'The row shows “Open” at its end on hover, as an edit’s header does.',
      good: 'Same as edits.', cost: 'One more thing on hover.',
      mock: () => tframe(stack(row(I('z-ts'), verb('Read') + subj('crates/app/src/tool_calls.rs') + dim('lines 120–260'), { hover: true, trailing: openButton() })), 54) },
  ],
});
