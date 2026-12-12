// Server without the app, part 3: the app with a server that's already there, on this Mac and
// on SSH machines, and setting a machine to run at boot from the app.

const ssMachines = (rows, extra = []) => naPage('Machines', [naSection('Machines', rows, { right: naMachinesHeader() }), ...extra]);
const ssDevbox = (line = 'SSH devbox1 · Connected') => naMachineRow('devbox', line);
const ssMacRow = (line, buttons) => naMachineRow('mac', line, buttons === undefined ? {} : { buttons });
const ssWarnText = (text) => `<span style="color:var(--warn)">${text}</span>`;
const ssUpdateBtn = () => naIbtn('arrow-up-circle', { tip: 'Update Server' });

// 6. A server already there on this Mac.
TOPICS.push({
  id: 'mac-server', section: 'This Mac', title: 'A server already running on this Mac',
  size: 'wide', rec: 'B',
  ask: 'This Mac has the app, and also a server started by the boot service or from a shell. Which binary is the server, and how does the app treat one it didn’t start?',
  now: 'The app connects to whatever listens on <code>server.sock</code> and starts the <code>agentz-server</code> beside itself only when nothing does (<code>server_client/connection.rs</code>, <code>connect_local</code>). It calls the server outdated when the binary beside the app changed since the server started (<code>local_server_is_outdated</code>, by modification time).',
  issues: ['A server started from another path (say <code>~/.agentz/server</code>) always looks outdated, and Update Server hands it to the binary at <em>its</em> path, not the app’s, so it never catches up.', 'macOS records Screen Recording and Accessibility for the app’s bundle (<code>mac_permissions.rs</code>); a server run from outside the bundle is asked again under its own name.'],
  options: [
    {
      key: 'A', name: 'One path on every machine', from: 'herdr’s one install path, our SSH upload',
      desc: 'The app copies its server to <code>~/.agentz/server/agentz-server</code> when the SHA-256 differs, as it does over SSH, and starts, updates and sets up boot from there. <code>~/.local/bin/agentz-server</code> links to it. Outdated means a different SHA-256, whoever started it.',
      good: 'One rule for this Mac and every SSH machine.', cost: 'A copy at each app update; permissions are asked again for the copied binary, not the app.',
      mock: () => naPiece(ssMachines([ssMacRow('Local · <span class="mono-font" style="font-size:11.5px;color:var(--ph)">~/.agentz/server/agentz-server</span> · Connected'), ssDevbox()]), { h: 250 }),
    },
    {
      key: 'B', name: 'On a Mac with the app, the app’s server', from: 'new (keeps the bundle’s identity for macOS permissions)',
      desc: 'Where the app is installed, the boot service, Start at login and <code>~/.local/bin/agentz-server</code> all run the binary in the bundle, <code>/Applications/agentZ.app/Contents/MacOS/agentz-server</code>, and the script’s <code>--server</code> links to it instead of downloading. Updating the app updates the server’s file; the title bar offers Update Server as now. A Mac without the app (a mini in a closet) uses <code>~/.agentz/server</code>, as Linux does. A server running from elsewhere shows its path on This Mac’s row, and Update Server hands it to the app’s binary.',
      good: 'Permissions stay the app’s; one binary on this Mac.', cost: 'Two layouts: with the app and without.',
      mock: () => naPiece(ssMachines([ssMacRow(`Local · Connected · ${ssWarnText('Runs ~/.agentz/server/agentz-server 0.5.1')}`, `${ssUpdateBtn()}${naIbtn('rotate', { tip: 'Restart Server…' })}`), ssDevbox()], [`<span class="sm mu" style="margin-top:-12px">Update Server hands it over to /Applications/agentZ.app/Contents/MacOS/agentz-server 0.5.2.</span>`]), { h: 280 }),
    },
    {
      key: 'C', name: 'Use any server, compare versions', from: 'herdr’s adopting a compatible server',
      desc: 'Whatever runs is used. It’s outdated when its build differs from the app’s own server; Update Server copies the app’s binary over the running server’s file, wherever it is, then hands off.',
      good: 'Works with a server from anywhere.', cost: 'The app writes over files it didn’t install (a package manager’s, say).',
      mock: () => naPiece(ssMachines([ssMacRow(`Local · Connected · ${ssWarnText('Server 0.5.1, app 0.5.2')}`, `${ssUpdateBtn()}${naIbtn('rotate', { tip: 'Restart Server…' })}`), ssDevbox()]), { h: 250 }),
    },
    {
      key: 'D', name: 'Refuse one it didn’t start', from: 't3code’s desktop (“This T3 home is unavailable”)',
      desc: 'When the server on <code>server.sock</code> isn’t the app’s (a service or a shell started it), the app says so and offers to stop it or quit, as t3code’s desktop does.',
      good: 'Never two ideas of which server is in charge.', cost: 'Exactly what you asked not to have: the app must work with a server that’s there.',
      mock: () => naOverWindow(naDialog('Another server runs agentZ here', '<span class="sm mu">The agentZ service is using ~/.agentz (pid 4121, version 0.5.1). Stop it with <code>agentz-server service uninstall</code>, or quit.</span>', { buttons: `${naBtn('Quit')}${naBtn('Stop the Service', { primary: true })}`, w: 440 }), { h: 360 }),
    },
    {
      key: 'E', name: 'As today', from: 'Today',
      desc: 'Connect to whatever listens; outdated by the modification time of the binary beside the app.',
      good: 'Nothing to build.', cost: 'The two issues above.',
      mock: () => naPiece(ssMachines([ssMacRow(`Local · Connected · ${ssWarnText('Server outdated')}`, `${ssUpdateBtn()}${naIbtn('rotate', { tip: 'Restart Server…' })}`), ssDevbox()]), { h: 250 }),
    },
  ],
});

// 7. Settings for a server run as a service.
const ssGeneral = (rows) => naPiece(naPage('General', [naSection('Server', rows)]), { h: 90 + rows.length * 82 });
const ssContinueRow = () => naRow('Continue after restarts', 'Turns a restart cut short continue once the server is back.', naSwitch(true));
TOPICS.push({
  id: 'mac-settings', section: 'This Mac', title: 'Settings for a server run as a service',
  size: 'wide', rec: 'A',
  ask: 'How does Settings show, and turn on, this Mac’s server running as a service?',
  now: 'Settings › General › Server: Start at login (“Starts the server when you log in, before agentZ opens, so scripts using agentz-server call can reach it.”), a launch agent running <code>agentz-server start</code> once, and Continue after restarts (<code>settings_page/general.rs</code>). Machines’ This Mac row has Restart Server… and, when outdated, Update Server (<code>machines_page.rs</code>).',
  nowImg: 'img/now-settings-general.png',
  options: [
    {
      key: 'A', name: 'The switch installs the service', from: 't3code’s t3 service install',
      desc: 'The same row, “Keep running”: on runs <code>agentz-server service install</code> (topic 3: started at login and restarted if it stops), off runs <code>service uninstall</code>. It reads the service’s state, so one set up from a shell shows on, and its line says how it runs.',
      good: 'One switch, as today, now with restarts.', cost: 'On a Mac it starts at login, not boot (a launch agent); the row says so.',
      mock: () => ssGeneral([naRow('Keep running', 'Starts the server when you log in and starts it again if it stops, so scripts and other devices reach it with agentZ closed. <span style="color:var(--ok)">Running as a service · up 3 days</span>', naSwitch(true)), ssContinueRow()]),
    },
    {
      key: 'B', name: 'A, and a word on This Mac’s row', from: 'new',
      desc: 'A’s switch, and Machines’ This Mac row says “Local · Service · Connected”, as SSH machines’ rows do in topic 8.',
      good: 'Every machine’s row tells how its server runs.', cost: 'One more word on the row.',
      mock: () => ssStack([ssGeneral([naRow('Keep running', 'Starts the server when you log in and starts it again if it stops.', naSwitch(true))]), naPiece(ssMachines([ssMacRow('Local · Service · Connected'), ssDevbox('SSH devbox1 · Connected')]), { h: 250 })], { gap: 12, w: 720 }),
    },
    {
      key: 'C', name: 'This Mac’s server, as status shows it', from: 'new (agentz-server status in the app)',
      desc: 'Clicking This Mac’s row opens what <code>agentz-server status</code> prints (topic 4): version, up since, binary, service, log with Open Log, and its problems with a button for each fix. The switch moves there.',
      good: 'Troubleshooting without a shell.', cost: 'A new dialog; most of it already shows elsewhere.',
      mock: () => naOverWindow(naDialog('This Mac’s server', `<div class="col" style="gap:7px;font-size:13px">${[['Running', 'for 3 days · pid 4121'], ['Version', '0.5.2'], ['Binary', '/Applications/agentZ.app/…/agentz-server'], ['Running in it', '2 turns · 5 terminals · 3 agents'], ['Log', '~/.agentz/logs/server.log']].map(([k, v]) => `<div class="row g2"><span class="mu" style="width:110px;flex:none">${k}</span><span>${v}</span></div>`).join('')}<div class="row g2" style="margin-top:6px"><span class="grow">Keep running</span>${naSwitch(true)}</div></div>`, { buttons: `${naBtn('Open Log')}${naBtn('Done', { primary: true })}`, w: 460 }), { h: 440 }),
    },
    {
      key: 'D', name: 'Today’s Start at login', from: 'Today',
      desc: 'Runs <code>agentz-server start</code> once at login; a service set up from a shell isn’t shown.',
      good: 'Nothing to build.', cost: 'Nothing restarts it; Settings and the shell can disagree.',
      mock: () => ssGeneral([naRow('Start at login', 'Starts the server when you log in, before agentZ opens, so scripts using agentz-server call can reach it.', naSwitch(false)), ssContinueRow()]),
    },
  ],
});

// 8. SSH machines that already run a server.
TOPICS.push({
  id: 'ssh-adopt', section: 'SSH machines', title: 'An SSH machine that already runs a server',
  size: 'wide', rec: 'A',
  ask: 'You add proton, whose server the script installed and the boot service runs. What does the app do with it?',
  now: 'On every connect the app uploads its own server to <code>~/.agentz/server/agentz-server</code> when the SHA-256 differs (whatever was there, even newer), then runs <code>proxy</code>, which uses the server that listens (<code>ssh/connect.rs</code>). A running server of another build shows Update Server; one whose protocol doesn’t match refuses the app.',
  nowImg: 'img/now-machines.png',
  options: [
    {
      key: 'A', name: 'Use it; update it as now; say it’s a service', from: 't3code’s adopted servers, today’s upload',
      desc: 'The app uses the server that runs, through <code>proxy</code>. With topic 1’s shared path, its upload is the same file the script installs, so Update Server works as now. The row says how it runs: “SSH root@proton · Service · Connected”.',
      good: 'No new rules; you update the app and servers together anyway.', cost: 'An app older than the server puts its older binary there (the running server keeps running).',
      mock: () => naPiece(ssMachines([naMachineRow('mac', 'Local · Connected'), ssDevbox(), naMachineRow('proton', 'SSH root@proton · Service · Connected')]), { h: 320 }),
    },
    {
      key: 'B', name: 'Use it; upload only when asked', from: 't3code’s SSH tunnel (an external server is never replaced)',
      desc: 'A server that runs is used as is; the app uploads its binary only where none runs, or when you press Update Server. A protocol mismatch shows Attention with Update Server.',
      good: 'Never touches a machine’s files by itself.', cost: 'An upload waits until you ask; a machine can sit on an older version unnoticed.',
      mock: () => naPiece(ssMachines([naMachineRow('mac', 'Local · Connected'), ssDevbox(), naMachineRow('proton', `SSH root@proton · Connected · ${ssWarnText('Server 0.5.1, app 0.5.2')}`, { buttons: `${ssUpdateBtn()}${naIbtn('pencil')}${naIbtn('trash')}${naSwitch(true)}` })]), { h: 320 }),
    },
    {
      key: 'C', name: 'A, but never older over newer', from: 't3code’s keep-server rule',
      desc: 'As A, but an app never replaces a newer server: the row says “proton runs 0.5.3, newer than this app: update agentZ”.',
      good: 'An old laptop can’t downgrade a machine.', cost: 'A rule for a case you don’t have: you update the app and servers together.',
      mock: () => naPiece(ssMachines([naMachineRow('mac', 'Local · Connected'), ssDevbox(), naMachineRow('proton', `SSH root@proton · Service · Connected · ${ssWarnText('Server 0.5.3 is newer than this app')}`)]), { h: 320 }),
    },
    {
      key: 'D', name: 'Ask the first time', from: 'herdr’s “Install … and stop the remote server now? [y/N]”',
      desc: 'Adding a machine whose server the app didn’t install asks once: use it as it is, or replace it with the app’s version (handed off live).',
      good: 'You decide, once.', cost: 'A question with an obvious answer.',
      mock: () => naOverWindow(naDialog('proton already runs agentZ', '<span class="sm mu">Its server, 0.5.1, runs as a service. This app has 0.5.2.</span>', { buttons: `${naBtn('Use 0.5.1')}${naBtn('Update to 0.5.2', { primary: true })}`, w: 420 }), { h: 340 }),
    },
  ],
});

// 9. Keeping an SSH machine's server running at boot, from the app.
TOPICS.push({
  id: 'ssh-boot', section: 'SSH machines', title: 'Keep an SSH machine’s server running, from the app',
  size: 'wide', rec: 'A',
  ask: 'devbox1’s server came from the app. Can you set it to start at boot from here?',
  now: 'No: an SSH machine’s server starts when the app connects and runs until it stops or the machine restarts. Servers aren’t stopped from the app.',
  options: [
    {
      key: 'A', name: 'A switch in the machine’s dialog', from: 'new (runs topic 5’s service install over SSH)',
      desc: 'Edit… on devbox1 gets “Keep running at boot”, which runs <code>agentz-server service install</code> there (or <code>uninstall</code>). A problem it reports shows under it with the command to run there, such as linger, which may need <code>sudo</code>.',
      good: 'Set where the machine is set; no new place.', cost: 'Out of sight until you open the dialog.',
      mock: () => naOverWindow(naDialog('devbox1', `<div class="col" style="gap:6px"><span class="sm mu">SSH address</span>${naField('root@devbox1')}</div><div class="row g2" style="align-items:flex-start"><div class="col grow" style="gap:2px"><span>Keep running at boot</span><span class="sm mu">Starts devbox1’s server at boot and again if it stops, with or without agentZ.</span><span class="sm" style="color:var(--warn)">Linger is off, so it stops when you log out. Run <code>sudo loginctl enable-linger root</code> on devbox1.</span></div>${naSwitch(true)}</div>`, { buttons: `${naBtn('Cancel')}${naBtn('Save', { primary: true })}`, w: 500 }), { h: 420 }),
    },
    {
      key: 'B', name: 'General’s Server rows for each machine', from: 'settings-2’s machine picker (Thread titles, Skills)',
      desc: 'General › Server gets a machine picker, as Thread titles and Skills have; picking devbox1 shows its Keep running switch.',
      good: 'One place for every machine’s server.', cost: 'General becomes per machine for one row.',
      mock: () => naPiece(naPage('General', [naSection('Server', [naRow('Keep running', 'Starts devbox1’s server at boot and again if it stops.', naSwitch(true))], { right: naDd(`${ic('server', 'xs mu')}devbox1`) })]), { h: 190 }),
    },
    {
      key: 'C', name: 'On the machine’s row', from: 'new',
      desc: 'Each machine’s row says “Service” when it has one; its ··· menu has Keep Running at Boot.',
      good: 'Seen at a glance.', cost: 'Another button on busy rows.',
      mock: () => naPiece(ssMachines([naMachineRow('mac', 'Local · Service · Connected'), naMachineRow('devbox', 'SSH devbox1 · Connected', { buttons: `${naIbtn('more')}${naSwitch(true)}`, after: `<div class="pop" style="position:absolute;right:40px;top:226px;width:210px;padding:4px;z-index:20">${['Keep Running at Boot', 'Edit…', 'Remove…'].map((label, index) => `<div class="row g2" style="height:28px;padding:0 8px;border-radius:5px;${index === 0 ? 'background:var(--hov)' : ''}">${index === 0 ? ic('check', 'xs') : '<span style="width:12px"></span>'}${label}</div>`).join('')}</div>` }), naMachineRow('proton', 'SSH root@proton · Service · Connected')]), { h: 330 }),
    },
    {
      key: 'D', name: 'Only on the machine', from: 'herdr (servers aren’t set up from a client)',
      desc: 'Run <code>agentz-server service install</code> in devbox1’s shell; the app only shows it (topic 8).',
      good: 'Nothing new in the app.', cost: 'A shell trip for each machine.',
      mock: () => ssTerm('root@devbox1: ~', [
        ssCmd('agentz-server service install', 'devbox'),
        ssOk('Service installed · agentz-server 0.5.2'),
        '  Unit: ~/.config/systemd/user/agentz-server.service',
        '  Log: ~/.agentz/logs/server.log',
        `${ssPrompt('devbox')}<span class="cursor"></span>`,
      ], { w: 600, h: 150 }),
    },
  ],
});
