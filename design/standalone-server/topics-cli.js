// Server without the app, part 2: `agentz-server status`, and the command line's shape.

// 4. agentz-server status.
TOPICS.push({
  id: 'status', section: 'Command line', title: 'agentz-server status',
  size: 'wide', rec: 'B',
  ask: 'On proton, over SSH, you want to know whether the server works. What does agentz-server status print?',
  now: 'There’s no <code>status</code>. <code>agentz-server --version</code> prints the binary’s version; <code>stop</code> and <code>update</code> print the server’s pid. The server already tells any client, as it connects, its version, pid, protocol, capabilities, the build hash it was installed with and when its binary changed (<code>ServerWelcome</code> in <code>agentz_protocol/src/messages.rs</code>), and logs to <code>~/.agentz/logs/server.log</code>.',
  options: [
    {
      key: 'A', name: 'Short key: value lines', from: 'herdr’s herdr status',
      desc: 'Whether it runs, its version, pid and socket, whether its protocol matches this binary’s, and whether it needs an update (the binary on disk is newer). <code>--json</code> for scripts. Exit code 0 when it ran, as herdr’s.',
      good: 'Quick to read and to parse.', cost: 'Says nothing about the boot service or what’s running in it.',
      mock: () => ssTerm('root@proton: ~', [
        ssCmd('agentz-server status'),
        'server:',
        `  status: ${C('tg', 'running')}`,
        '  version: 0.5.2',
        '  pid: 4121',
        '  socket: /root/.agentz/server.sock',
        '  protocol_compatible: yes',
        `  update_installed: ${C('ty', 'yes (0.5.3)')}`,
        `${ssPrompt()}<span class="cursor"></span>`,
      ], { w: 560, h: 210 }),
    },
    {
      key: 'B', name: 'Server, work and service, with named problems', from: 'herdr’s herdr status and t3code’s t3 service status',
      desc: 'One screen: whether it runs, since when, its version and binary (and an update waiting), what’s running in it (turns, terminals, agents, connected apps, asked of the server over its socket), the boot service (topic 3), and the log. Under it, each problem by name with the command that fixes it, as t3code’s are (<code>linger-disabled</code>, <code>service-stopped</code>, <code>update-installed</code>, <code>protocol-mismatch</code>). <code>--json</code> has the same. Exit code 0 running with no problems, 1 not running, 2 running with problems.',
      good: 'Answers “does it work, and if not, why” in one command.', cost: 'A status request for the counts; the most to build here.',
      mock: () => ssSide([
        ssTerm('root@proton: ~', [
          ssCmd('agentz-server status'),
          `agentZ server on ${B('proton')}: ${C('tg', 'running')} for 3 days`,
          '',
          '  Version   0.5.2 · pid 4121',
          `  Binary    ~/.agentz/server/agentz-server · ${C('ty', '0.5.3 installed')}`,
          '  Running   2 turns · 5 terminals · 3 agents',
          '  Apps      agentZ on MacBook Pro, over SSH',
          '  Service   systemd user unit agentz-server.service · enabled · running',
          '  Log       ~/.agentz/logs/server.log',
          '',
          `  ${C('ty', '[update-installed]')} 0.5.3 is installed, 0.5.2 runs. Run`,
          '  `agentz-server update`; its terminals and turns are handed over.',
          `  ${C('ty', '[linger-disabled]')} It stops when you log out and won't start at`,
          '  boot. Run `sudo loginctl enable-linger root`.',
          `${ssPrompt()}<span class="cursor"></span>`,
        ], { w: 600, h: 340 }),
        ssTerm('dana@MacBook-Pro: ~', [
          ssCmd('agentz-server status', 'mac'),
          `agentZ server on ${B('This Mac')}: ${C('tr', 'not running')}`,
          '',
          '  Binary    /Applications/agentZ.app/…/agentz-server · 0.5.2',
          '  Service   launch agent dev.agentz.server · not installed',
          '  Log       ~/.agentz/logs/server.log',
          '',
          '  `agentz-server start` starts it.',
          `${ssPrompt('mac')}echo $?`,
          '1',
          `${ssPrompt('mac')}<span class="cursor"></span>`,
        ], { w: 520, h: 250 }),
      ], { w: 1136 }),
    },
    {
      key: 'C', name: 'Two commands: status and service status', from: 't3code’s t3 status and t3 service status',
      desc: '<code>agentz-server status</code> shows the server (A’s or B’s first part); <code>agentz-server service status</code> shows the boot service, its unit file, log and problems.',
      good: 'Each command short.', cost: 'You need both to know why it isn’t running.',
      mock: () => ssTerm('root@proton: ~', [
        ssCmd('agentz-server service status'),
        'agentZ service',
        '  Status: installed · agentz-server 0.5.2',
        '  Unit: ~/.config/systemd/user/agentz-server.service',
        '  Logs: ~/.agentz/logs/server.log',
        `  ${C('ty', '[linger-disabled]')} Lingering is disabled. agentZ stops when your last login`,
        '  session ends and won\'t start at boot. Run `sudo loginctl enable-linger root`.',
        `${ssPrompt()}<span class="cursor"></span>`,
      ], { w: 640, h: 190 }),
    },
    {
      key: 'D', name: 'One line, more with --verbose', from: 'new',
      desc: '<code>running · 0.5.2 · pid 4121 · up 3 days · service</code>, or <code>not running</code>, and the problems’ names after it. <code>-v</code> prints B’s screen. Exit codes as B.',
      good: 'Fits a prompt or a script’s log.', cost: 'The why is one flag away.',
      mock: () => ssTerm('root@proton: ~', [
        ssCmd('agentz-server status'),
        `${C('tg', 'running')} · 0.5.2 · pid 4121 · up 3 days · service · ${C('ty', 'update-installed, linger-disabled')}`,
        `${ssPrompt()}<span class="cursor"></span>`,
      ], { w: 760, h: 100 }),
    },
  ],
});

// 5. The command line's shape.
const ssHelp = (commands) => ssTerm('root@proton: ~', [
  ssCmd('agentz-server --help'),
  'Runs agents for agentZ in the background',
  '',
  `${B('Usage:')} agentz-server [COMMAND]`,
  '',
  B('Commands:'),
  ...commands.map(([name, text]) => (name ? `  ${C(text.startsWith('(') ? 'ph' : 'tc', name.padEnd(13))}${text}` : '')),
  '',
  ssDim(`Install or update: curl -fsSL ${SS_SCRIPT} | sh -s -- --server`),
], { w: 720, h: 64 + (9 + commands.length) * 17 });
const SS_KEPT = [['proxy', 'Connects stdin and stdout to the server (for SSH)'], ['mcp-bridge', 'Serves the agent-control tools over MCP'], ['tools', 'Prints the agent-control tools'], ['call', 'Calls an agent-control tool']];
TOPICS.push({
  id: 'cli', section: 'Command line', title: 'The commands',
  size: 'wide', rec: 'A',
  ask: 'Which commands set up boot, show status and remove it all, and how does --help read?',
  now: '<code>crates/agentz_server/src/main.rs</code>: <code>run</code> (the default), <code>start</code>, <code>proxy</code>, <code>stop</code>, <code>update</code>, <code>mcp-bridge</code>, <code>tools</code>, <code>call</code>, and hidden <code>open-url</code>. Pairing (<code>agentz-server pair</code>, <code>devices</code>) is the network access round’s.',
  options: [
    {
      key: 'A', name: 'A service group, status and uninstall', from: 't3code’s t3 service install|status|restart|uninstall',
      desc: '<code>service install</code> (topic 3’s unit or launch agent, linger on Linux, started now), <code>service uninstall</code>, <code>service restart</code> (picks up a new launcher too) and <code>service status</code>; <code>status</code> (topic 4); <code>uninstall</code> removes the service, the binary and its link, and keeps <code>~/.agentz</code> (it says where). <code>start</code> and <code>stop</code> go through the service when there is one, so <code>stop</code> isn’t undone by it.',
      good: 'Every boot command in one place; reads like t3code’s.', cost: 'Two words to type for the service.',
      mock: () => ssHelp([['run', 'Serves in the foreground (the default)'], ['start', 'Starts the server in the background unless it\'s running'], ['stop', 'Stops the server, its terminals and turns'], ['update', 'Hands the server over to the binary installed now'], ['status', 'Shows whether the server works, and why not'], ['service', 'install | uninstall | restart | status: run at boot'], ['uninstall', 'Removes the service, the binary and its link'], ['pair', '(network access round)'], ['devices', '(network access round)'], ...SS_KEPT]),
    },
    {
      key: 'B', name: 'Flat verbs', from: 'new (systemctl’s enable and disable)',
      desc: '<code>enable</code> starts it at boot, <code>disable</code> stops that, <code>restart</code>, <code>status</code>, <code>uninstall</code>.',
      good: 'Shortest to type.', cost: '<code>enable</code> beside <code>start</code> is easy to mix up; nothing says “boot”.',
      mock: () => ssHelp([['run', 'Serves in the foreground (the default)'], ['start', 'Starts the server in the background unless it\'s running'], ['stop', 'Stops the server, its terminals and turns'], ['restart', 'Stops and starts it'], ['update', 'Hands the server over to the binary installed now'], ['enable', 'Starts it at boot and keeps it running'], ['disable', 'Stops starting it at boot'], ['status', 'Shows whether the server works, and why not'], ['uninstall', 'Removes the service, the binary and its link'], ...SS_KEPT]),
    },
    {
      key: 'C', name: 'Flags on start and stop', from: 'new',
      desc: '<code>start --at-boot</code> installs the service and starts it; <code>stop --at-boot</code> removes it. <code>status</code> as topic 4. No uninstall: delete the folder.',
      good: 'No new command words.', cost: 'Hard to find in <code>--help</code>.',
      mock: () => ssHelp([['run', 'Serves in the foreground (the default)'], ['start', 'Starts the server; --at-boot also at every boot'], ['stop', 'Stops the server; --at-boot also not at boot'], ['update', 'Hands the server over to the binary installed now'], ['status', 'Shows whether the server works, and why not'], ...SS_KEPT]),
    },
    {
      key: 'D', name: 'Only status; boot from the script', from: 'new',
      desc: 'The script takes <code>--service</code> to set up boot; the server gets only <code>status</code>. Turning boot off means running the script with <code>--no-service</code>.',
      good: 'Smallest change to the server.', cost: 'Setting boot up later means the URL again; the app can’t do it over SSH with a command (topic 9).',
      mock: () => ssHelp([['run', 'Serves in the foreground (the default)'], ['start', 'Starts the server in the background unless it\'s running'], ['stop', 'Stops the server, its terminals and turns'], ['update', 'Hands the server over to the binary installed now'], ['status', 'Shows whether the server works, and why not'], ...SS_KEPT]),
    },
  ],
});
