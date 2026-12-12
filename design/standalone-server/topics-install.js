// Server without the app, part 1: installing a server by itself, updating it with no app, and
// starting it at boot alongside the live handoff.

const SS_SCRIPT = 'https://ahrorbeksoft.github.io/agentZ/install.sh';

// 1. Installing a server alone.
TOPICS.push({
  id: 'install', section: 'Install', title: 'Installing a server alone',
  size: 'wide', rec: 'A',
  ask: 'proton is a VPS with no desktop. How does agentz-server get there without the app, and where does it go?',
  now: '<code>site/install.sh</code> installs only the app. On Linux with no desktop session it stops: “this isn’t a desktop session, so there’s no app to install”, and says the app installs its server over SSH. That upload puts it at <code>~/.agentz/server/agentz-server</code> (<code>agentz_client/src/ssh.rs</code>, <code>INSTALL_DIRECTORY</code>), one path for every version because a server hands off to the binary at its own path. It isn’t on <code>PATH</code>.',
  issues: ['A machine you never open from the app has no way to get a server.', 'Where the app put it, typing <code>agentz-server</code> doesn’t find it.'],
  options: [
    {
      key: 'A', name: 'The same script with --server, the app’s path, a link on PATH', from: 't3code’s install.sh (a shim in ~/.local/bin), our SSH upload’s path',
      desc: '<code>curl … | sh -s -- --server</code>, chosen by itself where there’s no desktop session instead of stopping. It downloads <code>agentz-server-&lt;target&gt;.gz</code>, checks it against <code>SHA256SUMS</code>, puts it at <code>~/.agentz/server/agentz-server</code> (where the app uploads it, so script and app share one file) and links <code>~/.local/bin/agentz-server</code> to it, with a line to add that folder to <code>PATH</code> if it’s missing (as t3code and herdr do). It ends with what to run next.',
      good: 'One URL; the app and the script never disagree about where the server is.', cost: 'The script gets a second mode.',
      mock: () => ssTerm('root@proton: ~', [
        ssCmd(`curl -fsSL ${SS_SCRIPT} | sh -s -- --server`),
        'Downloading agentz-server 0.5.2 for x86_64 Linux...',
        ssOk('Checked against SHA256SUMS'),
        ssOk(`Installed ${B('~/.agentz/server/agentz-server')}`),
        ssOk(`Linked ${B('~/.local/bin/agentz-server')}`),
        '',
        'Next:',
        `  agentz-server service install   ${ssDim('# start it at boot and keep it running')}`,
        `  agentz-server status            ${ssDim('# see that it works')}`,
        `  agentz-server pair              ${ssDim('# let a browser or another app in')}`,
        '',
        ssDim('Or add proton under agentZ › Settings › Machines: the app uses this server.'),
        `${ssPrompt()}<span class="cursor"></span>`,
      ], { w: 700, h: 330 }),
    },
    {
      key: 'B', name: 'A second script for the server', from: 'new',
      desc: 'A new <code>install-server.sh</code> beside the app’s script, at its own URL, with the same paths and link as A. <code>install.sh</code> keeps installing only the app and points to the other one on a machine with no desktop.',
      good: 'Each script stays short.', cost: 'Two URLs to remember; the download and checksum code twice.',
      mock: () => ssTerm('root@proton: ~', [
        ssCmd('curl -fsSL https://ahrorbeksoft.github.io/agentZ/install-server.sh | sh'),
        'Downloading agentz-server 0.5.2 for x86_64 Linux...',
        ssOk(`Installed ${B('~/.agentz/server/agentz-server')}`),
        ssOk(`Linked ${B('~/.local/bin/agentz-server')}`),
        '',
        `${ssPrompt()}<span class="cursor"></span>`,
      ], { w: 700, h: 200 }),
    },
    {
      key: 'C', name: 'Straight into ~/.local/bin, as herdr installs', from: 'herdr’s install.sh',
      desc: 'The binary itself goes to <code>~/.local/bin/agentz-server</code> (or <code>AGENTZ_INSTALL_DIR</code>), as herdr puts <code>herdr</code>. The app’s SSH upload moves there too.',
      good: 'One file, already on <code>PATH</code>.', cost: 'Changes where the app uploads; a machine with a server already at <code>~/.agentz/server</code> ends up with two until the old one hands off.',
      mock: () => ssTerm('root@proton: ~', [
        ssCmd(`curl -fsSL ${SS_SCRIPT} | sh -s -- --server`),
        'Downloading agentz-server 0.5.2 for x86_64 Linux...',
        ssOk(`Installed ${B('~/.local/bin/agentz-server')}`),
        '',
        `${ssPrompt()}<span class="cursor"></span>`,
      ], { w: 700, h: 170 }),
    },
    {
      key: 'D', name: 'A folder per version and a shim', from: 't3code’s runtime/versions and its t3 shim',
      desc: 'Each version unpacks into <code>~/.agentz/server/versions/0.5.2/</code>; <code>~/.local/bin/agentz-server</code> is a two-line script, <code>exec …/versions/0.5.2/agentz-server "$@"</code>, rewritten on each install. Older versions stay for going back.',
      good: 'Going back a version is instant.', cost: 'Our handoff starts the binary at the server’s own path, so it would have to be told the new folder; old versions to prune.',
      mock: () => ssSide([ssTerm('root@proton: ~', [
        ssCmd('ls ~/.agentz/server/versions'),
        `${C('tb', '0.5.1')}  ${C('tb', '0.5.2')}`,
        ssCmd('cat ~/.local/bin/agentz-server'),
        '#!/bin/sh',
        "exec '/root/.agentz/server/versions/0.5.2/agentz-server' \"$@\"",
        `${ssPrompt()}<span class="cursor"></span>`,
      ], { w: 560, h: 170 })]),
    },
    {
      key: 'E', name: 'Nothing new: the app installs it', from: 'Today',
      desc: 'A server reaches a machine only when the app connects to it over SSH. On a machine that should run alone, you add it from an app once, then leave it.',
      good: 'Nothing to build.', cost: 'Needs an app somewhere first; still not on <code>PATH</code>.',
      mock: () => ssTerm('root@proton: ~', [
        ssCmd(`curl -fsSL ${SS_SCRIPT} | sh`),
        'A machine you reach from agentZ over SSH needs nothing installed: add it under',
        'Settings > Machines, and the app installs its server there.',
        `${C('tr', 'agentZ:')} this isn't a desktop session, so there's no app to install`,
        `${ssPrompt()}<span class="cursor"></span>`,
      ], { w: 700, h: 160 }),
    },
  ],
});

// 2. Updating a server with no app.
TOPICS.push({
  id: 'update', section: 'Install', title: 'Updating a server with no app',
  size: 'wide', rec: 'A',
  ask: 'agentZ 0.5.3 is out. proton runs 0.5.2 with turns in progress, and no app ever connects to it. How does it get the new version?',
  now: 'Only from an app: over SSH it uploads its own binary when the SHA-256 differs (<code>ssh/connect.rs</code>), then Update Server, or <code>agentz-server update</code> on the machine, has the running server hand its terminals and agents to the binary now at its path (<code>handoff.rs</code>). When a turn can’t be handed over, <code>update</code> refuses and names it.',
  options: [
    {
      key: 'A', name: 'Run the script again', from: 't3code’s and herdr’s install.sh (run again to update)',
      desc: 'The same command as installing. It replaces the binary at the same path, and if a server is running it runs <code>agentz-server update</code>: the live handoff, turns and terminals kept. When something can’t be handed over it leaves the old server running and says how to finish, as <code>update</code> does today.',
      good: 'Nothing new to learn or build beyond topic 1.', cost: 'You need the URL (it’s in <code>agentz-server --help</code>).',
      mock: () => ssTerm('root@proton: ~', [
        ssCmd(`curl -fsSL ${SS_SCRIPT} | sh -s -- --server`),
        'Downloading agentz-server 0.5.3 for x86_64 Linux...',
        ssOk(`Installed ${B('~/.agentz/server/agentz-server')} (was 0.5.2)`),
        'Handing the running server over to 0.5.3...',
        ssOk('Updated the server: pid 4121 handed its terminals and agents to pid 5230 (0.5.3).'),
        `${ssPrompt()}<span class="cursor"></span>`,
      ], { w: 760, h: 180 }),
    },
    {
      key: 'B', name: 'agentz-server upgrade', from: 'herdr’s herdr update',
      desc: 'The server downloads the latest release itself (or <code>--version 0.5.3</code>), checks <code>SHA256SUMS</code>, replaces its own file and hands off. The script is only for the first install.',
      good: 'One short command on a machine that has it.', cost: 'Downloading and checking moves into the server binary as well as the script.',
      mock: () => ssTerm('root@proton: ~', [
        ssCmd('agentz-server upgrade'),
        'agentz-server 0.5.3 is out (this is 0.5.2). Downloading...',
        ssOk('Checked against SHA256SUMS'),
        ssOk('Updated the server: pid 4121 handed its terminals and agents to pid 5230 (0.5.3).'),
        `${ssPrompt()}<span class="cursor"></span>`,
      ], { w: 760, h: 150 }),
    },
    {
      key: 'C', name: 'Installed, applied later', from: 't3code’s restart-pending',
      desc: 'The script replaces the binary and stops there. <code>agentz-server status</code> then says “0.5.3 installed, 0.5.2 running” until you run <code>agentz-server update</code>, the next reboot, or an app’s Update Server.',
      good: 'Nothing running is touched by the install.', cost: 'A second step most people want anyway.',
      mock: () => ssTerm('root@proton: ~', [
        ssCmd(`curl -fsSL ${SS_SCRIPT} | sh -s -- --server`),
        ssOk(`Installed ${B('~/.agentz/server/agentz-server')} 0.5.3`),
        ssWarn('The running server is still 0.5.2. Run `agentz-server update` to switch;'),
        '  its terminals and turns are handed over.',
        `${ssPrompt()}<span class="cursor"></span>`,
      ], { w: 760, h: 150 }),
    },
    {
      key: 'D', name: 'Only from an app', from: 'Today',
      desc: 'Connect to proton from an app over SSH; it uploads its version and offers Update Server.',
      good: 'Nothing to build.', cost: 'A machine no app connects to never updates.',
      mock: () => naPiece(naPage('Machines', [naSection('Machines', [naMachineRow('proton', `SSH root@proton · Connected · <span style="color:var(--warn)">Server 0.5.2, 0.5.3 installed</span>`, { buttons: `${naIbtn('arrow-up-circle', { tip: 'Update Server' })}${naIbtn('pencil')}${naIbtn('trash')}${naSwitch(true)}` })], { right: naMachinesHeader() })]), { h: 200 }),
    },
  ],
});

// 3. Starting at boot, and the live handoff.
const ssUnit = (lines) => ssFile('~/.config/systemd/user/agentz-server.service', lines, { w: 420 });
const ssPlist = (lines) => ssFile('~/Library/LaunchAgents/dev.agentz.server.plist', lines, { w: 420 });
TOPICS.push({
  id: 'boot', section: 'Boot', title: 'Starting at boot, with Update Server’s handoff',
  size: 'wide', rec: 'A',
  ask: 'proton should run its server from boot, with nobody logged in, and Update Server must keep working. What runs it?',
  now: 'Start at login (<code>crates/app/src/login_item.rs</code>): a launch agent on macOS, an XDG autostart entry on Linux, that runs <code>agentz-server start</code> once; nothing restarts it. Elsewhere the server starts on demand (<code>proxy</code>, the app), detached in its own process group. Update Server: the old server starts <code>agentz-server run --handoff</code> itself, as its own child, hands it the socket, terminals and agents, and exits (<code>handoff.rs</code>).',
  issues: ['systemd stops a service when the process it started exits, and kills everything left in it (KillMode=control-group): the new server, its agents and terminals.', 'launchd’s KeepAlive restarts the old server’s job after the handoff, a second copy beside the new one.', 'An XDG autostart entry needs a desktop login, so a VPS never runs it.'],
  options: [
    {
      key: 'A', name: 'A launcher that follows the handoff', from: 't3code’s serviceLauncher.ts and bootService.ts',
      desc: 'The service runs <code>agentz-server service run</code>, a small loop that starts the server and stays. When the server hands off, the launcher follows the new pid instead of restarting it (on Linux it’s the subreaper, so the new server becomes its child once the old one exits; on macOS it watches the pid). If the server dies without handing off, it starts it again after 5 s. Linux: a systemd user unit with linger, so it runs from boot with nobody logged in. macOS: a launch agent with KeepAlive. (t3code’s launcher starts each new version itself; ours follows because our old server starts the new one.)',
      good: 'Restarted after a crash or reboot; Update Server works as now; the same on both.', cost: 'One more small process; the launcher’s own code updates only on <code>service restart</code> or a reboot.',
      mock: () => ssStack([ssSide([
        ssPanel('Before Update Server', ssTree({ name: 'systemd --user', icon: 'settings', children: [{ name: 'agentz-server service run', detail: 'launcher', icon: 'rotate', children: [{ name: 'agentz-server run', detail: 'pid 4121 · 0.5.2', icon: 'server', children: ssWork() }] }] }), { w: 400 }),
        ssPanel('After', ssTree({ name: 'systemd --user', icon: 'settings', children: [{ name: 'agentz-server service run', detail: 'follows pid 5230', icon: 'rotate', children: [{ name: 'agentz-server run', detail: 'pid 4121', icon: 'server', gone: true }, { name: 'agentz-server run', detail: 'pid 5230 · 0.5.3', icon: 'server', fresh: true, children: ssWork() }] }] }), { w: 400 }),
      ]), ssSide([
        ssUnit(['[Service]', 'ExecStart=%h/.agentz/server/agentz-server service run', 'Restart=always', 'RestartSec=5', 'KillMode=mixed', '', '[Install]', 'WantedBy=default.target', C('ph', '# + loginctl enable-linger root')]),
        ssPlist(['ProgramArguments  agentz-server service run', 'RunAtLoad         true', 'KeepAlive         true', 'ThrottleInterval  5', 'StandardOutPath   ~/.agentz/logs/server.log']),
      ], { gap: 16 })], { gap: 16, w: 856 }),
    },
    {
      key: 'B', name: 'Started detached, no service manager', from: 'herdr (launchd_spawn.rs: a one-shot launchd job, then fork and setsid)',
      desc: 'Nothing watches the server. At boot a systemd oneshot unit (with linger) runs <code>agentz-server start</code> and stays “active (exited)”; on a Mac the login item does, and the server leaves that launchd job (a one-shot job, then fork and <code>setsid</code>) so quitting a terminal app or logging out doesn’t take it down, as herdr does. Handoff works as now.',
      good: 'Least to build; nothing to clash with the handoff.', cost: 'A crash stays down until the next boot or an app connects.',
      mock: () => ssSide([
        ssPanel('At boot', ssTree({ name: 'systemd --user', icon: 'settings', children: [{ name: 'agentz-server start', detail: 'exited', icon: 'play', gone: true }, { name: 'agentz-server run', detail: 'pid 4121 · own session', icon: 'server', children: ssWork() }] }), { w: 400 }),
        ssUnit(['[Service]', 'Type=oneshot', 'RemainAfterExit=yes', 'ExecStart=%h/.agentz/server/agentz-server start', '', '[Install]', 'WantedBy=default.target']),
      ], { w: 836 }),
    },
    {
      key: 'C', name: 'Service settings, no launcher', from: 'new (systemd’s MAINPID, launchd’s SuccessfulExit)',
      desc: 'Linux: <code>Type=notify</code> with <code>NotifyAccess=all</code>; the new server tells systemd <code>MAINPID=5230</code> as it takes over, so systemd follows it. macOS: KeepAlive only when the server didn’t exit cleanly (<code>SuccessfulExit=false</code>), and an old server exits 0 after handing off.',
      good: 'No extra process.', cost: 'launchd loses the server after the first update: a crash after that isn’t restarted until the next login. Two platform tricks.',
      mock: () => ssSide([
        ssUnit(['[Service]', 'Type=notify', 'NotifyAccess=all', 'ExecStart=%h/.agentz/server/agentz-server run', 'Restart=on-failure', C('ph', '# the new server sends MAINPID=5230')]),
        ssPlist(['ProgramArguments  agentz-server run', 'RunAtLoad         true', 'KeepAlive', '  SuccessfulExit    false', C('ph', '# exits 0 after a handoff: not restarted')]),
      ], { w: 856 }),
    },
    {
      key: 'D', name: 'Today’s login item and on demand', from: 'Today',
      desc: 'The app’s Start at login runs <code>agentz-server start</code> once at login; other machines start a server when an app connects. No service.',
      good: 'Nothing to build.', cost: 'Doesn’t do what you asked: a VPS never starts it at boot, and nothing restarts it.',
      mock: () => ssPlist(['ProgramArguments    agentz-server start', 'RunAtLoad           true', 'AbandonProcessGroup true', 'ProcessType         Background']),
    },
  ],
});
