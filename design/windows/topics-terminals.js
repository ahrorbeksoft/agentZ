// Windows, part 3: terminals' shell and ConPTY, agents, and how paths show.

// A terminal thread in agentZ: its header and the screen.
const wnTermWindow = (title, lines, { w = 720, h = 330, menu = '', tabs = '' } = {}) => waPiece(`<div class="col" style="height:${h}px">${tabs}${pane({ title, detail: '~\\projects\\storefront', body: lines, buttons: false, focus: true })}${menu}</div>`, { w, h });

// 9. The shell.
const WN_SHELLS = [['pwsh', 'PowerShell 7.4', 'C:\\Program Files\\PowerShell\\7\\pwsh.exe'], ['powershell', 'Windows PowerShell 5.1', 'C:\\Windows\\System32\\WindowsPowerShell\\v1.0\\powershell.exe'], ['cmd', 'Command Prompt', 'C:\\Windows\\System32\\cmd.exe'], ['bash', 'Git Bash', 'C:\\Program Files\\Git\\bin\\bash.exe']];
TOPICS.push({
  id: 'shell', section: 'Terminals and agents', title: 'The default shell',
  size: 'wide', rec: 'A',
  ask: 'A new terminal opens your login shell on a Mac and Linux. Windows has several shells. Which one opens?',
  now: 'Terminals run the login shell from <code>$SHELL</code> through <code>/usr/bin/env</code> (<code>terminals.rs</code>), and the server reads the login shell’s environment at start (<code>util::load_login_shell_environment</code>, <code>main.rs</code>). Windows has no <code>$SHELL</code> and no login shell.',
  options: [
    {
      key: 'A', name: 'PowerShell 7 if installed, else Windows PowerShell', from: 't3code (terminal/Manager.ts: pwsh.exe, powershell.exe, %ComSpec%, cmd.exe)',
      desc: 'agentZ looks for <code>pwsh.exe</code>, then <code>powershell.exe</code> (always there), then <code>%ComSpec%</code>, and opens the first. Agents’ commands run with the same rule.',
      good: 'A modern shell for most people with no setting; t3code’s order.', cost: 'Git Bash users get PowerShell until topic 10’s setting exists.',
      mock: () => wnTermWindow('pwsh', wnPsLines()),
    },
    {
      key: 'B', name: 'Command Prompt (%ComSpec%)', from: 'herdr (default shell %COMSPEC%, cmd)',
      desc: 'New terminals run <code>%ComSpec%</code>, normally <code>cmd.exe</code>, as herdr does. Anyone wanting PowerShell types <code>pwsh</code>.',
      good: 'Always there; starts instantly.', cost: 'cmd is the least capable shell; agents’ commands written for PowerShell or sh fail.',
      mock: () => wnTermWindow('cmd', wnCmdLines()),
    },
    {
      key: 'C', name: 'Git Bash when Git for Windows is there, else A', from: 'new',
      desc: 'If Git for Windows is installed (most coding machines), terminals open its <code>bash.exe</code>, so the shell is sh as on a Mac; otherwise A.',
      good: 'Agents’ and people’s sh habits work.', cost: 'Paths look like <code>/c/Users/…</code> there; programs that expect Windows paths stumble.',
      mock: () => wnTermWindow('bash', wnBashLines()),
    },
  ],
});

// 10. A shell picker.
TOPICS.push({
  id: 'shell-picker', section: 'Terminals and agents', title: 'Choosing another shell',
  size: 'wide', rec: 'A',
  ask: 'Where can someone pick a shell other than the default?',
  now: 'There is no shell setting on any platform: Mac and Linux follow the login shell.',
  options: [
    {
      key: 'A', name: 'A Shell row in Settings', from: 'Zed (terminal.shell setting), t3code',
      desc: 'Settings › General gets a Shell row on Windows: a dropdown of the shells found on this machine (PowerShell 7, Windows PowerShell, Command Prompt, Git Bash) with their paths, and Default. New terminals use it; running ones keep theirs.',
      good: 'One place, one choice; only on Windows, where there’s no login shell.', cost: 'Per machine: a Windows machine over SSH is set from its own row.',
      mock: () => waPiece(`${waPage('General', [waSection('Terminals', [waRow('Shell', 'What new terminals run on This Computer.', waDd('PowerShell 7.4', { open: true }))])], { w: 720 })}<div class="menu" style="right:32px;top:150px;min-width:330px">${['Default (PowerShell 7.4)', ...WN_SHELLS.map((s) => s[1])].map((name, index) => `<div class="it ${index === 1 ? 'hl' : ''}"><span class="grow">${name}</span>${index > 0 ? `<span class="kb mono-font" style="font-size:10.5px">${WN_SHELLS[index - 1][2].replace('C:\\Program Files', '…').replace('C:\\Windows\\System32', '…')}</span>` : ''}</div>`).join('')}</div>`, { w: 720, h: 330 }),
    },
    {
      key: 'B', name: 'A menu on New Terminal', from: 'new (Windows Terminal’s new-tab menu)',
      desc: 'The terminal drawer’s and Workspaces’ + opens the default shell; its arrow lists every shell found, to open one of them this once.',
      good: 'Pick per terminal without Settings.', cost: 'No way to change the default; a menu on every +.',
      mock: () => waPiece(`<div class="col" style="height:330px">${tabBar([['pwsh'], ['pwsh']], { active: 1, end: `${ibtn('plus')}${ibtn('chev-down', 'on')}` })}${pane({ title: 'pwsh', detail: '~\\projects\\storefront', body: wnPsLines(), buttons: false, focus: true })}</div><div class="menu" style="right:6px;top:36px">${WN_SHELLS.map((s, index) => `<div class="it ${index === 3 ? 'hl' : ''}">${ic('terminal', 'xs')}${s[1]}</div>`).join('')}</div>`, { w: 720, h: 330 }),
    },
    {
      key: 'C', name: 'A and B', from: 'new',
      desc: 'A’s row sets the default; B’s arrow opens another shell this once.',
      good: 'Both needs covered.', cost: 'Two places.',
      mock: () => waPiece(`<div class="col" style="height:300px">${tabBar([['pwsh'], ['Git Bash']], { active: 1, end: `${ibtn('plus')}${ibtn('chev-down')}` })}${pane({ title: 'bash', detail: '~/projects/storefront', body: wnBashLines(), buttons: false, focus: true })}</div>`, { w: 720, h: 300 }),
    },
  ],
});

// Claude Code's prompt box, padded so its right edge lines up.
const wnClaudeBox = (lines, width = 36) => [C('faint', `╭${'─'.repeat(width)}╮`), ...lines.map((line) => C('faint', '│') + line.padEnd(width) + C('faint', '│')), C('faint', `╰${'─'.repeat(width)}╯`)];

// 11. ConPTY.
TOPICS.push({
  id: 'conpty', section: 'Terminals and agents', title: 'Windows’ terminal layer (ConPTY)',
  size: 'medium', rec: 'B',
  ask: 'Terminals on Windows run through ConPTY. Windows’ own, or a newer copy shipped with agentZ?',
  now: 'Terminals use <code>alacritty_terminal</code> (Zed’s fork) with agentZ’s own PTY wrapper (<code>terminals/pty.rs</code>, Unix only today). Its Windows side already uses ConPTY and loads <code>conpty.dll</code> and <code>OpenConsole.exe</code> from beside the executable when they’re there, else the system’s (<code>tty/windows/conpty.rs</code>).',
  options: [
    {
      key: 'A', name: 'Windows’ own ConPTY', from: 'Zed (system ConPTY)',
      desc: 'Nothing shipped: every terminal uses the ConPTY in Windows.',
      good: 'Nothing to bundle or update.', cost: 'Older Windows 10 builds drop newer key sequences (Shift-Enter, the kitty keyboard protocol some agents use) and repaint less cleanly.',
      mock: () => wnTermWindow('pwsh', [`${C('tg', 'PS')} ~\\projects\\storefront&gt; claude`, '', `${C('ty', '✻')} Welcome to ${B('Claude Code')}`, '', ...wnClaudeBox([' > fix the flaky test^[[13;2u']), '', C('faint', 'Shift-Enter arrives as text on an older ConPTY')], { w: 560, h: 280 }),
    },
    {
      key: 'B', name: 'Ship Microsoft’s ConPTY with agentZ', from: 'herdr (packaging/windows/conpty.json, vendor/portable-pty)',
      desc: 'The installer puts Microsoft’s current <code>conpty.dll</code> and <code>OpenConsole.exe</code> (from the Windows Terminal release, MIT) beside <code>agentz-server.exe</code>; alacritty picks them up by itself. <code>AGENTZ_WINDOWS_CONPTY=system</code> uses Windows’ own, for diagnosing.',
      good: 'The same behavior on every Windows 10 and 11; herdr ships it for this reason.', cost: 'About 2 MB more; a pinned version to bump now and then.',
      mock: () => wnTermWindow('pwsh', [`${C('tg', 'PS')} ~\\projects\\storefront&gt; claude`, '', `${C('ty', '✻')} Welcome to ${B('Claude Code')}`, '', ...wnClaudeBox([' > fix the flaky test', '   and explain why it was flaky'])], { w: 560, h: 280 }),
    },
  ],
});

// 12. Agents on Windows.
const wnAgentRow = (name, glyphKind, line, right = '', dim = false) => `<div class="row" style="padding:10px 16px;gap:12px;${dim ? 'opacity:.5;' : ''}">${glyph(glyphKind)}<div class="col grow" style="gap:2px;min-width:0"><span>${name}</span><span class="sm mu">${line}</span></div>${right}</div>`;
TOPICS.push({
  id: 'agents', section: 'Terminals and agents', title: 'Agents on Windows',
  size: 'wide', rec: 'A',
  ask: 'Registry agents come as binaries per platform or as npm packages. How are they run on Windows, and what shows for one with no Windows build?',
  now: 'Binary agents are downloaded for the machine’s platform (<code>registry/src/install.rs</code>), npm ones installed with npm and run through Node (<code>runs_with_node</code> reads the bin’s first bytes; Node 22+ or a downloaded v24, <code>node_runtime.rs</code>). On Windows npm makes <code>.cmd</code> and <code>.ps1</code> shims for each bin, which can’t be started as a program directly. Agents run in their own process group, killed whole (<code>agent_thread.rs</code>: <code>killpg</code>).',
  options: [
    {
      key: 'A', name: 'Run the package’s script with node.exe; mark missing builds', from: 'agentZ today, Zed (node_runtime), herdr (job objects)',
      desc: 'An npm agent runs as <code>node.exe &lt;package&gt;\\cli.js</code>, read from its <code>package.json</code> as today, never through the <code>.cmd</code> shim. Binary agents run their <code>.exe</code>. Each agent and what it starts run in a job object that’s ended whole, as the process group is today. An agent with no Windows build in the registry shows “No Windows build” and can’t be installed.',
      good: 'No cmd.exe in between (no “Terminate batch job (Y/N)?”, no quoting traps); the same code as Mac.', cost: 'An npm package whose bin is a native file needs the existing native check to learn PE (<code>MZ</code>).',
      mock: () => waPiece(waPage('Agents', [waSection('Installed', [wnAgentRow('Claude Agent', 'claude', 'npm · runs with Node.js 24.4 · 0.9.2'), wnAgentRow('Codex', 'codex', 'Binary · codex-acp.exe · 0.46.0'), wnAgentRow('OpenCode', 'opencode', 'Binary · opencode.exe · 0.15.2')]), waSection('Registry', [wnAgentRow('Gemini CLI', 'gemini', 'npm · Google', waBtn('Install', { icon: 'plus' })), wnAgentRow('Some Agent', 'thread', 'No Windows build', waTag('Linux, macOS'), true)])], { w: 720 }), { w: 720 }),
    },
    {
      key: 'B', name: 'Run npm’s .cmd shims through cmd.exe', from: 'new',
      desc: 'Run each npm agent as <code>cmd.exe /c &lt;bin&gt;.cmd</code>, as typing its name in a terminal does.',
      good: 'Runs exactly what npm set up.', cost: 'An extra cmd.exe per agent, Windows’ quoting rules for every argument, and Ctrl-C asks “Terminate batch job?”; stopping must reach past cmd.',
      mock: () => wnFlow([[wnBox('agentz-server.exe', '', { w: 170 }), wnArrow('starts'), wnBox('cmd.exe /c', 'claude-agent-acp.cmd', { w: 170 }), wnArrow('starts'), wnBox('node.exe', '…\\dist\\index.js', { accent: true, w: 170 })]], { w: 760 }),
    },
    {
      key: 'C', name: 'Only agents with a native Windows build', from: 'new',
      desc: 'On Windows only registry agents with a Windows binary are offered; npm agents are hidden there.',
      good: 'Least to support.', cost: 'Leaves out Claude Agent and every other npm agent: most of what people use.',
      mock: () => waPiece(waPage('Agents', [waSection('Registry', [wnAgentRow('Codex', 'codex', 'Binary · codex-acp.exe', waBtn('Install', { icon: 'plus' })), wnAgentRow('Claude Agent', 'claude', 'Not available on Windows', '', true)])], { w: 720 }), { w: 720 }),
    },
  ],
});

// 13. Paths.
const wnPathRows = (fmt) => waPiece(`<div class="col" style="padding:16px 20px;gap:14px"><div class="col" style="gap:4px"><span class="sm mu">Thread header</span><span class="row g15">${ic('folder', 'sm mu')}<span>${fmt.header}</span></span></div><div class="col" style="gap:4px"><span class="sm mu">Settings › Projects</span>${waSection('storefront', [waRow('Folder', `<span class="mono-font">${fmt.folder}</span>`), waRow('Worktree', `<span class="mono-font">${fmt.worktree}</span>`)])}</div><div class="col" style="gap:4px"><span class="sm mu">Tool call</span><span class="row g15 sm">${ic('file', 'xs mu')}Edited <span class="mono-font">${fmt.file}</span></span></div></div>`, { w: 620 });
TOPICS.push({
  id: 'paths', section: 'Terminals and agents', title: 'How paths show',
  size: 'medium', rec: 'A',
  ask: 'Folders show as <code>~/projects/storefront</code> on a Mac. How on Windows?',
  now: 'The app shortens the home to <code>~</code> (<code>project_switcher::compact_path</code>) and shows paths as the server sends them, with <code>/</code>. Paths are compared as strings in places (canonicalized, <code>/private/tmp</code>), which Windows’ drive letters, <code>\\</code> and case-insensitive names don’t match.',
  options: [
    {
      key: 'A', name: '~ with backslashes', from: 'new (Windows’ separators, agentZ’s ~)',
      desc: 'The home becomes <code>~</code> as on a Mac, the rest in Windows’ form: <code>~\\projects\\storefront</code>. Full paths (<code>C:\\Users\\sam\\…</code>) in tooltips and copies. Paths from another machine keep that machine’s form.',
      good: 'Short like today, and still a Windows path.', cost: '<code>~\\</code> isn’t something Windows itself shows.',
      mock: () => wnPathRows({ header: '~\\projects\\storefront', folder: '~\\projects\\storefront', worktree: '~\\.agentz\\worktrees\\storefront\\agentz-3f2a', file: 'src\\app\\checkout\\page.tsx' }),
    },
    {
      key: 'B', name: 'Full Windows paths', from: 'Zed (util::paths::compact shortens only on macOS and Linux)',
      desc: 'Paths show as Windows writes them: <code>C:\\Users\\sam\\projects\\storefront</code>, as Zed does on Windows.',
      good: 'What Explorer and every tool show; no surprises.', cost: 'Long: they truncate sooner in headers and rows.',
      mock: () => wnPathRows({ header: 'C:\\Users\\sam\\projects\\storefront', folder: 'C:\\Users\\sam\\projects\\storefront', worktree: 'C:\\Users\\sam\\.agentz\\worktrees\\storefront\\agentz-3f2a', file: 'src\\app\\checkout\\page.tsx' }),
    },
    {
      key: 'C', name: '~ with forward slashes, as on a Mac', from: 'agentZ today',
      desc: 'Every path shows with <code>/</code> on every machine: <code>~/projects/storefront</code>. Windows accepts <code>/</code> in most places.',
      good: 'One look everywhere.', cost: 'Copied into cmd or some tools, <code>/</code> paths fail.',
      mock: () => wnPathRows({ header: '~/projects/storefront', folder: '~/projects/storefront', worktree: '~/.agentz/worktrees/storefront/agentz-3f2a', file: 'src/app/checkout/page.tsx' }),
    },
  ],
});
