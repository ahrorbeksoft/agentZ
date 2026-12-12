// Windows, part 2: installing, where things live, the server's connection, starting at login,
// and updating without a live handoff.

// 4. Installing.
TOPICS.push({
  id: 'install', section: 'Installing and the server', title: 'Installing on Windows',
  size: 'wide', rec: 'A',
  ask: 'How does someone get agentZ onto a Windows PC?',
  now: 'Releases have a DMG per Mac chip and a Linux <code>.tar.xz</code> (<code>.github/workflows/release.yml</code>); <code>site/install.sh</code> installs the app on a Mac or Linux. Nothing is built for Windows. agentZ has no code-signing certificate Windows trusts: an unsigned <code>.exe</code> downloaded in a browser gets SmartScreen’s “Windows protected your PC” (herdr lists the same: “Signed binary / SmartScreen avoidance: unsupported”).',
  issues: ['A file PowerShell downloads (<code>irm</code>, <code>Invoke-WebRequest</code>) isn’t marked as from the internet, so SmartScreen doesn’t stop it, as curl skips macOS’s quarantine for install.sh. Not checked on a Windows machine yet.'],
  options: [
    {
      key: 'A', name: 'A per-user setup .exe, and install.ps1', from: 'Zed (script/bundle-windows.ps1, resources/windows/zed.iss), herdr’s install.ps1',
      desc: 'Each release adds <code>agentZ-windows-x86_64-setup.exe</code>, an Inno Setup wizard like Zed’s: no admin (<code>PrivilegesRequired=lowest</code>), into <code>%LOCALAPPDATA%\\Programs\\agentZ</code>, a Start menu entry, an uninstaller in Settings › Apps, and the option of a desktop icon. <code>install.ps1</code> (<code>irm …/install.ps1 | iex</code>) downloads it, checks <code>SHA256SUMS</code> and runs it silently, as install.sh does on a Mac. arm64 later.',
      good: 'What Windows users expect; Zed’s script and .iss to copy; install.ps1 avoids SmartScreen.', cost: 'A browser download still meets SmartScreen until a certificate is bought.',
      mock: () => wnWizard('Ready to Install', `<span>Setup is now ready to begin installing agentZ on your computer.</span><div style="border:1px solid #c8c8c8;background:#fff;padding:8px 10px;font-size:12px;line-height:1.6">Destination location:<br>&nbsp;&nbsp;&nbsp;${WN_HOME}\\AppData\\Local\\Programs\\agentZ<br><br>Start Menu folder:<br>&nbsp;&nbsp;&nbsp;agentZ<br><br>Additional tasks:<br>&nbsp;&nbsp;&nbsp;Create a desktop shortcut</div><span style="color:#5a5a5a">For you only: no administrator rights needed.</span>`),
    },
    {
      key: 'B', name: 'A, and winget', from: 'Zed (published to winget), new for agentZ',
      desc: 'A’s installer, also listed in winget’s community repository, so <code>winget install agentZ.agentZ</code> installs it and <code>winget upgrade</code> updates it. Each release opens a pull request there with its URL and hash.',
      good: 'One command on any Windows 11; winget installs aren’t stopped by SmartScreen.', cost: 'Each release waits for winget’s review (hours to days); one more thing to publish.',
      mock: () => wnTerminalApp([`${wnPs()}winget install agentZ.agentZ`, 'Found agentZ [agentZ.agentZ] Version 0.6.0', 'This application is licensed to you by its owner.', 'Downloading https://github.com/…/agentZ-windows-x86_64-setup.exe', `  ${C('tb', '██████████████████████████████')}  41.2 MB / 41.2 MB`, 'Successfully verified installer hash', 'Starting package install...', `${C('tg', 'Successfully installed')}`, '', `${wnPs()}<span class="cursor"></span>`], { w: 760, h: 330 }),
    },
    {
      key: 'C', name: 'A zip and install.ps1 only', from: 'herdr (install.ps1, standalone releases)',
      desc: 'Each release adds <code>agentZ-windows-x86_64.zip</code>. <code>install.ps1</code> unpacks it into <code>%LOCALAPPDATA%\\agentZ</code>, adds a Start menu shortcut and puts <code>agentz-server</code> on PATH; nothing in Settings › Apps (uninstall by deleting the folder, or <code>install.ps1 -Uninstall</code>).',
      good: 'Least to build; the same zip runs anywhere.', cost: 'No installer for people who don’t use PowerShell; no entry in Settings › Apps.',
      mock: () => wnTerminalApp([`${wnPs()}powershell -ExecutionPolicy Bypass -c "irm https://ahrorbeksoft.github.io/agentZ/install.ps1 | iex"`, 'Downloading agentZ 0.6.0 for Windows x86_64…', 'Checking SHA256SUMS… ok', `Installed to ${WN_HOME}\\AppData\\Local\\agentZ`, 'Added agentZ to the Start menu', 'Added agentz-server to PATH (open a new terminal)', '', `${wnPs()}<span class="cursor"></span>`], { w: 760, h: 300 }),
    },
    {
      key: 'D', name: 'An MSIX package', from: 'new',
      desc: 'A Microsoft Store style package (MSIX): installs and updates cleanly with one click, from the Store or a downloaded <code>.msix</code>.',
      good: 'The cleanest install and uninstall Windows has.', cost: 'Must be signed; the app’s folder is read-only and its AppData is redirected, and a server it starts is tied to the package, which fights a server that outlives the app and agents that write their own homes.',
      mock: () => wnPanel('App Installer', `<div class="row" style="gap:16px;padding:10px 4px">${wnAppIcon(56)}<div class="col" style="gap:4px"><span style="font-size:20px;font-weight:600">Install agentZ?</span><span style="color:#c5c5c5;font-size:12px">Publisher: agentZ · Version: 0.6.0.0</span></div></div><span style="font-size:12px;color:#c5c5c5">Capabilities: Uses all system resources</span><div class="row" style="justify-content:flex-end;gap:8px;margin-top:auto"><span style="padding:6px 22px;border-radius:4px;background:#4cc2ff;color:#000">Install</span></div>`, { w: 520, h: 250 }),
    },
  ],
});

// 5. Where things live.
TOPICS.push({
  id: 'data', section: 'Installing and the server', title: 'Where data lives',
  size: 'medium', rec: 'B',
  ask: 'The data folder (threads, accounts, agents, worktrees, pastures) is <code>~/Library/Application Support/agentZ</code> on a Mac and <code>~/.agentz</code> on Linux. Where on Windows?',
  now: '<code>paths::data_dir</code> (<code>crates/paths/src/paths.rs</code>) picks macOS’s folder on a Mac and <code>~/.agentz</code> everywhere else, so a Windows build would use <code>C:\\Users\\sam\\.agentz</code>. Over SSH the app uploads the server to <code>~/.agentz/server/</code>.',
  options: [
    {
      key: 'A', name: '%LOCALAPPDATA%\\agentZ', from: 'Zed (%LOCALAPPDATA%\\Zed)',
      desc: 'Everything in <code>C:\\Users\\sam\\AppData\\Local\\agentZ</code>, where Windows apps keep data that stays on this PC (it doesn’t roam with a domain profile).',
      good: 'The Windows convention; hidden from the home folder.', cost: 'Differs from Linux and from where an SSH install puts the server.',
      mock: () => waPiece(waPage('', [waSection('Data folder', [waRow('Threads, accounts and agents', `<span class="mono-font">${WN_HOME}\\AppData\\Local\\agentZ</span>`), waRow('Worktrees and pastures', `<span class="mono-font">…\\AppData\\Local\\agentZ\\worktrees</span>, <span class="mono-font">\\pastures</span>`), waRow('The server over SSH', '<span class="mono-font">%LOCALAPPDATA%\\agentZ\\server\\agentz-server.exe</span>')])], { w: 560 }), { w: 560 }),
    },
    {
      key: 'B', name: '~\\.agentz, as on Linux', from: 'herdr (%USERPROFILE%\\.herdr)',
      desc: 'Everything in <code>C:\\Users\\sam\\.agentz</code>, the folder <code>paths::data_dir</code> already gives, and the same <code>~/.agentz/server/</code> an SSH install uses on every kind of machine. The app itself installs where the installer puts it (topic 4).',
      good: 'No change to paths; one layout for Linux, Windows and SSH; short paths for worktrees (Windows’ 260-character limit bites deep <code>node_modules</code>).', cost: 'A dot folder in the home, which Windows doesn’t hide.',
      mock: () => waPiece(waPage('', [waSection('Data folder', [waRow('Threads, accounts and agents', `<span class="mono-font">${WN_HOME}\\.agentz</span>`), waRow('Worktrees and pastures', `<span class="mono-font">${WN_HOME}\\.agentz\\worktrees</span>, <span class="mono-font">\\pastures</span>`), waRow('The server over SSH', '<span class="mono-font">~\\.agentz\\server\\agentz-server.exe</span>')])], { w: 560 }), { w: 560 }),
    },
    {
      key: 'C', name: 'Data in %LOCALAPPDATA%, workspaces in ~\\.agentz', from: 'new',
      desc: 'A’s folder for the app’s and server’s files, but worktrees and pastures in <code>C:\\Users\\sam\\.agentz</code>, where paths stay short.',
      good: 'Convention for data, short paths for code.', cost: 'Two folders to explain and to clean.',
      mock: () => waPiece(waPage('', [waSection('Data folder', [waRow('Threads, accounts and agents', `<span class="mono-font">${WN_HOME}\\AppData\\Local\\agentZ</span>`), waRow('Worktrees and pastures', `<span class="mono-font">${WN_HOME}\\.agentz\\worktrees</span>, <span class="mono-font">\\pastures</span>`)])], { w: 560 }), { w: 560 }),
    },
  ],
});

// 6. The server's connection.
TOPICS.push({
  id: 'pipe', section: 'Installing and the server', title: 'How the app and the CLI reach the server',
  size: 'wide', rec: 'A',
  ask: 'On a Mac and Linux the app, <code>agentz-server call</code> and <code>mcp-bridge</code> reach the server over <code>server.sock</code>. What on Windows?',
  now: 'The server listens on a Unix socket, <code>server.sock</code> in the data folder (<code>agentz_server/src/main.rs</code>, <code>handoff.rs</code>; <code>agentz_client.rs</code> connects with <code>tokio::net::UnixStream</code>), and only its owner can open it (0600). Over SSH, <code>agentz-server proxy</code> joins ssh’s stdio to it. The pages server is HTTP on 127.0.0.1 with a token (<code>pages.rs</code>), which works on Windows as it is.',
  options: [
    {
      key: 'A', name: 'A named pipe for this user', from: 'herdr (src/platform/windows.rs: interprocess, SDDL)',
      desc: 'The server listens on <code>\\\\.\\pipe\\agentz-&lt;user’s SID hash&gt;</code>, with a security descriptor that lets only this user (and not other users or an unelevated process reaching an elevated server) connect, as herdr’s does. The app, <code>call</code>, <code>mcp-bridge</code> and <code>proxy</code> open it as they open the socket today; the protocol is the same bytes.',
      good: 'Windows’ own local channel; same permissions as the 0600 socket; herdr ships it.', cost: 'A second listener type behind one interface (tokio has named pipes).',
      mock: () => wnFlow([[wnBox('agentZ', 'the app'), wnArrow('named pipe'), wnBox('agentz-server.exe', '\\\\.\\pipe\\agentz-5f1c…<br>owner: sam only', { accent: true })], [wnBox('agentz-server call', 'scripts, agents’ shells'), wnArrow('named pipe'), wnBox('same pipe', 'each connection its own pipe instance')], [wnBox('mcp-bridge', 'agents without MCP-over-ACP'), wnArrow('named pipe'), wnBox('same pipe', '')], [wnBox('ssh … agentz-server proxy', 'another machine’s app'), wnArrow('stdio ⇄ pipe'), wnBox('same pipe', '')]], { w: 760 }),
    },
    {
      key: 'B', name: 'server.sock, as an AF_UNIX socket', from: 'new',
      desc: 'Windows 10 (1803) and later have Unix sockets too: keep <code>server.sock</code> in the data folder, protected by the folder’s permissions.',
      good: 'The same path and code shape on every platform.', cost: 'tokio doesn’t support them on Windows (another crate); no peer credentials; file permissions alone guard it.',
      mock: () => wnFlow([[wnBox('agentZ', 'the app'), wnArrow('AF_UNIX'), wnBox('agentz-server.exe', `${WN_HOME}\\.agentz\\server.sock`, { accent: true })], [wnBox('agentz-server call'), wnArrow('AF_UNIX'), wnBox('same socket', 'guarded by the folder’s ACL')]], { w: 760 }),
    },
    {
      key: 'C', name: 'TCP on 127.0.0.1 with a token', from: 't3code (main connection over TCP)',
      desc: 'The server listens on a port on 127.0.0.1 and writes the port and a token to the data folder; every client reads them and sends the token first.',
      good: 'Works anywhere; the same as the network access round’s listener.', cost: 'Any local process of any user can connect and must be refused by the token; firewall prompts if it ever binds wider.',
      mock: () => wnFlow([[wnBox('agentZ', 'reads server.port and the token'), wnArrow('127.0.0.1:52847'), wnBox('agentz-server.exe', 'checks the token first', { accent: true })], [wnBox('agentz-server call'), wnArrow('127.0.0.1:52847'), wnBox('same port', '')]], { w: 760 }),
    },
  ],
});

// 7. Starting at login and staying up.
const wnServerSection = (desc, on = true, extra = []) => waPiece(waPage('General', [waSection('Server', [waRow('Start at login', desc, waSwitch(on)), ...extra])], { w: 720 }), { w: 720 });
TOPICS.push({
  id: 'login', section: 'Installing and the server', title: 'Starting the server at login',
  size: 'wide', rec: 'B',
  ask: 'Settings › General › Start at login starts the server before agentZ opens. What does it do on Windows? (The standalone-server round decides the service in general; this is only how Windows does it.)',
  now: 'The app starts the server on demand, detached (<code>agentz-server start</code>: a new process group, <code>agentz_server/src/main.rs</code>). Start at login (<code>app/src/login_item.rs</code>) is a launch agent on macOS and an XDG autostart entry on Linux, each running <code>agentz-server start</code> once.',
  nowImg: 'img/now-settings-general.png',
  issues: ['A console program started from a GUI opens a console window unless it’s started with <code>CREATE_NO_WINDOW</code> or built for the Windows subsystem; every option needs that.', 'A process started inside a job (sshd’s session, some terminals) dies with the job unless it breaks away (herdr: <code>CREATE_BREAKAWAY_FROM_JOB</code>, or WMI under sshd).'],
  options: [
    {
      key: 'A', name: 'A scheduled task at logon that restarts it', from: 't3code (cloud/bootService.ts: schtasks, conhost --headless)',
      desc: 'Switching it on registers a Task Scheduler task for this user: at logon, and every minute after, it runs <code>conhost.exe --headless agentz-server.exe start</code>, which does nothing while a server runs, so one that crashed is back within a minute. No admin needed.',
      good: 'Comes back after a crash; no console flashes.', cost: 'A task in Task Scheduler that people may not recognize; a minute’s gap after a crash.',
      mock: () => `<div class="col" style="gap:14px">${wnServerSection('Starts the server when you log in, before agentZ opens, and again within a minute if it stops.')}${wnPanel('Task Scheduler', wnPanelRow(ic('clock'), 'agentZ Server', 'At log on of PC\\sam · then every 1 minute · Ready', '<span style="font-size:12px;color:#c5c5c5">Running</span>'), { w: 720 })}</div>`,
    },
    {
      key: 'B', name: 'A Run entry that starts it once', from: 'new (Windows’ counterpart of today’s launch agent and XDG autostart)',
      desc: 'Switching it on adds <code>agentz-server.exe start</code> under <code>HKCU\\…\\CurrentVersion\\Run</code>, so it runs once as you log in, like today’s launch agent and autostart entry. It shows in Task Manager’s and Settings’ Startup apps as “agentZ Server”, where it can also be turned off.',
      good: 'Same behavior as on Mac and Linux; where Windows users look for startup apps.', cost: 'A server that crashes stays down until the app or a script starts it.',
      mock: () => `<div class="col" style="gap:14px">${wnServerSection('Starts the server when you log in, before agentZ opens, so scripts using agentz-server call can reach it.')}${wnPanel('Settings › Apps › Startup', wnPanelRow(wnAppIcon(24), 'agentZ Server', 'agentZ', `<span class="row g2" style="font-size:12px">On ${wnToggle(true)}</span>`), { w: 720 })}</div>`,
    },
    {
      key: 'C', name: 'Only on demand', from: 'herdr (DETACHED_PROCESS, started by the client)',
      desc: 'No Start at login on Windows: the app (and <code>call</code>) starts the server when it isn’t running, detached and outside any job, so it outlives the app. The row is hidden on Windows.',
      good: 'Nothing registered with Windows.', cost: 'Scripts using <code>agentz-server call</code> before the app opens find no server; differs from Mac and Linux.',
      mock: () => waPiece(waPage('General', [waSection('Server', [waRow('Continue threads after restarts', 'When a server restarts (an update, a crash, a reboot), the turns it cut short go on by themselves.', waSwitch(true))], { note: 'The server starts when agentZ opens and keeps running after it quits.' })], { w: 720 }), { w: 720 }),
    },
    {
      key: 'D', name: 'A Windows service', from: 'new',
      desc: 'The installer registers <code>agentZ Server</code> as a service that starts with Windows, before anyone logs in, running as you.',
      good: 'Up even before login; Windows restarts it.', cost: 'Needs admin and your password stored for the service; a service has no desktop, so logins that open a browser and terminals’ GUI tools misbehave.',
      mock: () => wnPanel('Services', wnPanelRow(ic('settings'), 'agentZ Server', 'Automatic · Log on as .\\sam', '<span style="font-size:12px;color:#c5c5c5">Running</span>'), { w: 720 }),
    },
  ],
});

// 8. Updating the server.
const wnConfirm = (title, body, buttons) => waOverWindow(waDialog(title, `<span class="sm mu" style="line-height:1.5">${body}</span>`, { buttons, w: 470 }), { w: 760, h: 380 });
TOPICS.push({
  id: 'update', section: 'Installing and the server', title: 'Updating the server without a live handoff',
  size: 'wide', rec: 'A',
  ask: 'On a Mac and Linux, Update Server hands every terminal and running turn to the new binary. Windows has no way to pass a PTY to another process. What does Update Server do there?',
  now: 'The live handoff (<code>handoff.rs</code>, <code>server/hand_off.rs</code>, <code>terminals/pty.rs</code>) passes the listening socket, the PTYs and agents’ pipes over a Unix socket with <code>SCM_RIGHTS</code>; nothing like it exists on Windows, and herdr says so (“Live server handoff: unsupported”). What exists already: Continuing after restarts (<code>server/restarts.rs</code>, t3code’s) continues cut-short turns, and agent CLIs in terminals resume (<code>agent_resume.rs</code>). A running <code>.exe</code> can’t be overwritten on Windows, only renamed.',
  nowImg: 'img/now-machines.png',
  options: [
    {
      key: 'A', name: 'Restart, and continue the turns', from: 't3code (07_server-updates.md, RestartContinuation.ts)',
      desc: 'Update Server asks first, naming what stops (“2 running turns and 5 terminals”), then stops the server and starts the new one at the same path (the old <code>.exe</code> renamed aside, deleted at the next start). Cut-short turns go on with “Continue where you left off”, agent CLIs in terminals come back with their sessions, plain shells start fresh in their folders. Update All does it machine by machine.',
      good: 'Built from what agentZ already has; nothing new to prove.', cost: 'Terminals lose their running programs and scrollback; a long build in a terminal is cut.',
      mock: () => wnConfirm('Update Server on This Computer?', 'Windows can’t hand terminals to the new server, so updating restarts it: 2 running turns continue where they left off, 5 terminals restart (Claude Code and Codex resume their sessions), and the dev server in storefront stops.', `${waBtn('Cancel')}${waBtn('Restart and Update', { primary: true })}`),
    },
    {
      key: 'B', name: 'A, but agents handed over, terminals restarted', from: 'new (DuplicateHandle on agents’ pipes; documented, not tried here)',
      desc: 'Agents run on plain pipes, which Windows can pass to another process (<code>DuplicateHandle</code>), so the agent handoff (<code>AgentThread::hand_off</code>) can work as today: running turns go on untouched. Only terminals restart and resume, as in A. Needs the server’s children kept out of a kill-on-close job.',
      good: 'Turns in flight never stop, the part that matters most.', cost: 'More to build and test on Windows; terminals still restart.',
      mock: () => wnConfirm('Update Server on This Computer?', 'Running turns move to the new server and keep going. Windows can’t hand terminals over, so 5 terminals restart: Claude Code and Codex resume their sessions, and the dev server in storefront stops.', `${waBtn('Cancel')}${waBtn('Update', { primary: true })}`),
    },
    {
      key: 'C', name: 'Everything handed over, ConPTY too', from: 'new, unproven',
      desc: 'B, and each terminal’s pseudoconsole duplicated into the new server too (its pipes and the console host’s handles), so terminals keep running as on a Mac. Microsoft documents nothing for moving a pseudoconsole between processes; herdr didn’t manage it. Would need a prototype before it’s promised.',
      good: 'The same update as on Mac and Linux.', cost: 'May not be possible; resizing a moved pseudoconsole needs its handle, which is internal to the process that made it.',
      mock: () => wnConfirm('Update Server on This Computer?', 'Terminals and running turns move to the new server and keep going.', `${waBtn('Cancel')}${waBtn('Update', { primary: true })}`),
    },
    {
      key: 'D', name: 'A, but only when idle', from: 'new',
      desc: 'Update Server installs the new binary and waits: the server restarts on its own once no turn runs and no terminal has a program in front of its shell. The row says “Updates when idle” meanwhile; Restart Now forces A.',
      good: 'Nothing is ever cut short by an update.', cost: 'A busy machine may never update; you can’t tell when it will.',
      mock: () => waPiece(waPage('Machines', [waSection('Machines', [waMachineRow('pc', `${waRoute('local', '', { label: 'Local' })} · Connected · <span style="color:var(--warn)">v0.6.0 updates when idle</span> · 2 turns running`, { buttons: `${waBtn('Restart Now')}` }), waMachineRow('devbox', `${waRoute('ssh', 'devbox1')} · Connected`)], { right: waMachinesHeader() })]), { h: 260 }),
    },
  ],
});
