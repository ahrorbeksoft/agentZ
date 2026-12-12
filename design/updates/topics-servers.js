// Updates, part 2: servers. How a server gets its new version, `agentz-server update` in a
// terminal, a server too old to talk to, and what a failed update shows.

const upMachines = (rows, { h = 120 + rows.length * 62 } = {}) => naPiece(naPage('Machines', [naSection('Machines', rows, { right: naMachinesHeader() })]), { h });
const upMacRow = (rest = 'Connected') => naMachineRow('mac', upMachineLine('mac', rest));

// 7. How a server gets its new version.
TOPICS.push({
  id: 'servers', section: 'Servers', title: 'How a server gets its new version',
  size: 'wide', rec: 'A',
  ask: 'proton is reached only over Tailscale and studio only on this network (no SSH), so the app can’t upload to them as it does today. Where does each server’s 0.5.1 come from?',
  now: 'Update Server (<code>machines_page.rs</code> <code>update_server</code>) uploads the server over SSH to <code>~/.agentz/server/</code> (the app’s copy of <code>agentz-server-&lt;target&gt;.gz</code>, downloaded from its own release and checked against <code>SHA256SUMS</code>), then sends <code>Request::HandOff</code>: the running server starts the binary now at its path, hands it its socket, terminals and agents, and exits. This Mac’s server hands off to the binary in the app’s bundle. A machine with no SSH has no way to get a new binary.',
  nowImg: 'img/now-machines.png',
  options: [
    {
      key: 'A', name: 'The server downloads its own; the app sends it as the fallback', from: 'Zed’s remote server (downloaded on the host, uploaded when it can’t)',
      desc: 'Update asks the server to fetch 0.5.1 itself: it downloads its <code>agentz-server-&lt;target&gt;.gz</code> from GitHub beside its binary, checks <code>SHA256SUMS</code>, renames it over itself and hands off. Only if it can’t reach GitHub does the app send the binary, over SSH as today or over the agentZ connection. The row shows where it is.',
      good: 'Works on every machine; a VPS downloads faster than your home upload.', cost: 'A machine’s outbound access to GitHub decides which way it goes.',
      mock: () => upMachines([upMacRow(`Connected · ${upVer(UP_TO)}`), naMachineRow('devbox', upMachineLine('devbox', 'Downloading agentz-server 0.5.1 · 64%'), { buttons: '<span class="spin"></span>' }), naMachineRow('proton', upMachineLine('proton', 'Handing off · 1 turn carries over'), { buttons: '<span class="spin"></span>' }), naMachineRow('studio', upMachineLine('studio', 'Switched off'), { dim: true })]),
    },
    {
      key: 'B', name: 'Upload over SSH when there’s SSH, download otherwise', from: 'Today, plus the server’s own download',
      desc: 'Machines with SSH update exactly as today. A machine reached only over the network downloads its own release as A does.',
      good: 'Nothing changes for SSH machines.', cost: 'Two ways that depend on how a machine was added.',
      mock: () => upMachines([upMacRow(`Connected · ${upVer(UP_TO)}`), naMachineRow('devbox', upMachineLine('devbox', 'Uploading agentz-server · 38%'), { buttons: '<span class="spin"></span>' }), naMachineRow('proton', upMachineLine('proton', 'Downloading agentz-server 0.5.1 · 64%'), { buttons: '<span class="spin"></span>' })]),
    },
    {
      key: 'C', name: 'Always sent by the app', from: 'new',
      desc: 'The app sends every server its binary, over SSH or over the agentZ connection itself, from its cached copy; no server ever reaches GitHub.',
      good: 'Machines with no internet update too.', cost: 'Every byte goes through your Mac’s upload.',
      mock: () => upMachines([upMacRow(`Connected · ${upVer(UP_TO)}`), naMachineRow('devbox', upMachineLine('devbox', 'Sending agentz-server · 38%'), { buttons: '<span class="spin"></span>' }), naMachineRow('proton', upMachineLine('proton', 'Sending agentz-server · 12%'), { buttons: '<span class="spin"></span>' })]),
    },
    {
      key: 'D', name: 'The server downloads its own, nothing else', from: 'herdr (herdr update downloads beside the binary)',
      desc: 'Every server downloads its release; SSH uploads go away. A machine that can’t reach GitHub fails with “Couldn’t reach GitHub” and the command to run.',
      good: 'One way, and the least code.', cost: 'An offline machine can’t update from the app.',
      mock: () => upMachines([upMacRow(`Connected · ${upVer(UP_TO)}`), naMachineRow('devbox', `<span style="color:var(--del)">${UP_ROUTE.devbox()} · Couldn’t reach github.com</span>`, { buttons: naIbtn('rotate', { tip: 'Retry' }) })]),
    },
  ],
});

// 8. agentz-server update in a terminal.
TOPICS.push({
  id: 'cli', section: 'Servers', title: 'agentz-server update in a terminal',
  size: 'wide', rec: 'A',
  ask: 'On a machine you’re logged into, how do you update its server to the latest release from the shell?',
  now: '<code>agentz-server update</code> hands off to the binary already at the server’s path (after a <code>cargo build</code>, or an upload): “Updated the server: pid 4121 handed its terminals and agents to pid 5530 (0.5.1).”, or the reason it couldn’t with the old server still running. It never downloads.',
  options: [
    {
      key: 'A', name: 'update --latest [version]', from: 'herdr’s herdr update, t3code’s t3 update [version]',
      desc: 'Plain <code>update</code> stays as it is. <code>--latest</code> asks GitHub for the newest release (or the version given), downloads this machine’s server beside the binary, checks <code>SHA256SUMS</code>, renames it into place and hands off, printing each step.',
      good: 'Your build-then-update flow keeps working.', cost: 'A flag to remember.',
      mock: () => upTerm([`${upPrompt('proton')}agentz-server update --latest`, 'Latest release: 0.5.1 (this server runs 0.5.0)', 'Downloading agentz-server-x86_64-unknown-linux-musl.gz · 7.1 MB', `${C('tg', '✓')} Matches SHA256SUMS`, 'Installed 0.5.1 at ~/.agentz/server/agentz-server', `${C('tg', '✓')} Updated the server: pid 4121 handed its terminals and agents to pid 5530 (0.5.1).`, '', `${upPrompt('proton')}agentz-server update --latest`, 'Already on the latest release (0.5.1).', '', `${upPrompt('proton')}agentz-server update --latest 0.5.2`, 'Downloading agentz-server-x86_64-unknown-linux-musl.gz · 7.1 MB', `${C('tr', '✗')} The download didn’t match SHA256SUMS, so nothing was installed.`, '  The server (pid 5530) keeps running 0.5.1.'], { w: 700, h: 300 }),
    },
    {
      key: 'B', name: 'Plain update downloads', from: 'herdr’s herdr update',
      desc: '<code>update</code> downloads the latest release and hands off; <code>update --installed</code> is today’s hand-off to the binary already there.',
      good: 'The obvious command does the obvious thing.', cost: 'The development steps in AGENTS.md change to <code>--installed</code>.',
      mock: () => upTerm([`${upPrompt('proton')}agentz-server update`, 'Latest release: 0.5.1 (this server runs 0.5.0)', 'Downloading agentz-server-x86_64-unknown-linux-musl.gz · 7.1 MB', `${C('tg', '✓')} Matches SHA256SUMS`, `${C('tg', '✓')} Updated the server: pid 4121 handed its terminals and agents to pid 5530 (0.5.1).`], { w: 700, h: 140 }),
    },
    {
      key: 'C', name: 'A separate upgrade', from: 'new',
      desc: '<code>agentz-server upgrade [version]</code> downloads and installs, then runs <code>update</code>.',
      good: 'Two words for two things.', cost: 'Two commands that sound alike.',
      mock: () => upTerm([`${upPrompt('proton')}agentz-server upgrade`, 'Latest release: 0.5.1 (this server runs 0.5.0)', `${C('tg', '✓')} Downloaded and checked agentz-server 0.5.1`, `${C('tg', '✓')} Updated the server: pid 4121 handed its terminals and agents to pid 5530 (0.5.1).`], { w: 700, h: 120 }),
    },
  ],
});

// 9. A server too old to talk to.
const upGatedRow = (machine, line) => naMachineRow(machine, `<span style="color:var(--warn)">${line}</span>`, { buttons: `${naBtn('Update Server', { icon: 'arrow-up-circle' })}${naSwitch(true)}` });
TOPICS.push({
  id: 'gate', section: 'Servers', title: 'A server too old to talk to',
  size: 'wide', rec: 'B',
  ask: 'The app runs 0.5.1 and proton’s server is still 0.5.0, whose messages differ. How does proton show, and how do you update it from there?',
  now: 'The handshake carries <code>PROTOCOL_VERSION</code> (1, never raised); a mismatch makes the server refuse with “the server speaks protocol version 1, the client 2”, shown as Needs attention. A different version with the same protocol connects, and the first message one side doesn’t know is a protocol error that drops the connection, which then reconnects and drops again (<code>connection.rs</code>, Protocol in <code>docs/architecture.md</code>).',
  options: [
    {
      key: 'A', name: 'Gate on the protocol version, update on the bare connection', from: 't3code’s compatibility.ts and outdatedHostUpdate.ts',
      desc: 'The protocol version goes up whenever messages change incompatibly. The handshake and two requests (update to a version, hand off) stay the same forever, so a server with another protocol still takes them: its row says “Needs an update to connect · runs 0.5.0” with Update Server, and its threads dim with “Update proton to open”.',
      good: 'Small differences between versions still connect.', cost: 'Someone must remember to raise the number, or messages break again.',
      mock: () => upMachines([upMacRow(`Connected · ${upVer(UP_TO)}`), naMachineRow('devbox', upMachineLine('devbox', 'Connected')), upGatedRow('proton', `${UP_ROUTE.proton()} · Needs an update · runs 0.5.0`)]),
    },
    {
      key: 'B', name: 'Gate on the release, update on the bare connection', from: 't3code’s gate, keyed on the version; new',
      desc: 'As A, but any server on another release than the app connects only to be updated, so a message can never be unknown and there’s no number to raise. A server newer than the app (updated from another computer) says “runs 0.5.2 · Update agentZ to connect” and points to the app’s update.',
      good: 'Matches “no backwards compatibility”: app and servers always match.', cost: 'After each app update, a machine’s threads wait until its server updates (one click, or topic 3).',
      mock: () => `<div style="display:flex;flex-direction:column;gap:12px">${upApp({ w: 900, h: 330, dimThreads: ['proton'], titleRight: upMark('server', 'warn'), sidebarTop: `<div class="row g15" style="margin:6px 6px 0;padding:6px 10px;border-radius:6px;background:rgba(222,193,132,.10);font-size:12px">${ic('warning', 'xs warnc')}<span class="grow">proton runs 0.5.0</span><span style="color:var(--ac)">Update</span></div>` })}${upMachines([upGatedRow('proton', `${UP_ROUTE.proton()} · runs 0.5.0 · update to connect`)])}</div>`,
    },
    {
      key: 'C', name: 'Keep connecting, as today', from: 'Today',
      desc: 'No gate. An older server connects; the title bar marks it, and a message it doesn’t know drops the connection.',
      good: 'Nothing to build.', cost: 'Threads that drop and reconnect for no reason you can see.',
      mock: () => upMachines([naMachineRow('proton', `<span style="color:var(--del)">${UP_ROUTE.proton()} · Reconnecting: unknown variant \`ThreadSnoozed\`</span>`, { buttons: `${naIbtn('rotate')}${naSwitch(true)}` })]),
    },
  ],
});

// 10. When an update fails.
TOPICS.push({
  id: 'failures', section: 'When it goes wrong', title: 'When an update fails',
  size: 'wide', rec: 'D',
  ask: 'The download fails, a file doesn’t match SHA256SUMS, the app can’t replace itself, or a server can’t hand off. What do you see, and what can you do?',
  now: 'Only a failed hand-off is handled: the old server keeps its terminals and agents, and the app asks at once “Couldn’t hand over to the new server · The server on devbox1 is still v0.5.0, so nothing stopped. Restarting starts v0.5.1 and stops 2 running turns and 5 terminals.” with Keep Running or Restart Server… (<code>ConfirmRequest::restart_after_failed_handoff</code>). <code>agentz-server update</code> prints the same reason and exits with an error.',
  issues: ['Download failed: GitHub didn’t answer, or the release has no file for this machine.', 'Checksum mismatch: the file is deleted and nothing installed.', 'Can’t replace the app: <code>/Applications/agentZ.app</code> isn’t writable by you.', 'A server isn’t back 2 minutes after handing off (t3code: “Not back after 2 minutes”).'],
  options: [
    {
      key: 'A', name: 'On the Update button, with Retry', from: 't3code’s capsule (failed tone, Retry, the reason under the machine)',
      desc: 'The button turns red, “devbox1 failed”, and its list gives each failure’s reason with Retry and Dismiss. A hand-off failure is listed the same way, with Restart Server… beside Retry.',
      good: 'Every failure in one place.', cost: 'The hand-off decision hides in a list.',
      mock: () => naPiece(`${upTitleBar({ right: upButton('devbox1 failed', { icon: 'warning', color: 'del', dismiss: false }) })}${upPop([upListRow('This app', 'ready, restarts last'), upListRow('proton', 'done', { stateColor: 'ok' }), upListRow('devbox1', 'failed', { stateColor: 'del', sub: 'The download didn’t match SHA256SUMS, so nothing was installed.' })], 'top:42px;right:150px', { w: 320, footer: `${naBtn('Dismiss', { ghost: true })}${naBtn('Retry')}` })}`, { w: 760, h: 220 }),
    },
    {
      key: 'B', name: 'Failed to Update, opening the log', from: 'Zed’s UpdateButton::errored',
      desc: 'A “Failed to Update” button with the error in its tooltip; clicking opens the log.',
      good: 'As Zed.', cost: 'No Retry; the log is a long way from a fix.',
      mock: () => naPiece(`${upTitleBar({ right: upButton('Failed to Update', { icon: 'warning', color: 'del' }) })}${naTip('devbox1: couldn’t reach github.com (timed out)', 'top:42px;right:150px')}`, { w: 760, h: 90 }),
    },
    {
      key: 'C', name: 'A dialog for each', from: 'Today’s hand-off dialog, for every failure',
      desc: 'Every failure opens a dialog with the reason and Retry or Cancel, as the failed hand-off does today.',
      good: 'You can’t miss it.', cost: 'Dialogs for things you can only retry.',
      mock: () => upOverApp(naDialog('Couldn’t update the app', '<span class="sm mu">agentZ couldn’t replace /Applications/agentZ.app: permission denied. Move agentZ to /Applications as your user, or run install.sh.</span>', { w: 460, buttons: `${naBtn('Cancel')}${naBtn('Retry', { primary: true })}` }), { w: 900, h: 420 }),
    },
    {
      key: 'D', name: 'A, with today’s dialog for a failed hand-off', from: 't3code’s capsule, herdr’s failed live handoff (today)',
      desc: 'Download, checksum, install and not-back failures show on the button and its list with Retry (A). A failed hand-off still asks at once, as today, because it needs a decision: keep the old server running, or restart into the new one and stop what runs.',
      good: 'Only the failure that needs you interrupts you.', cost: 'Two styles for failures.',
      mock: () => `<div style="display:flex;flex-direction:column;gap:12px">${naPiece(`${upTitleBar({ right: upButton('2 failed', { icon: 'warning', color: 'del', dismiss: false }) })}${upPop([upListRow('proton', 'failed', { stateColor: 'del', sub: 'Couldn’t reach github.com (timed out).' }), upListRow('devbox1', 'failed', { stateColor: 'del', sub: 'Couldn’t hand over to the new server.' })], 'top:42px;right:150px', { w: 320, footer: naBtn('Retry') })}`, { w: 760, h: 200 })}${upOverApp(naDialog('Couldn’t hand over to the new server', '<span class="sm mu">The server on devbox1 is still v0.5.0, so nothing stopped. Restarting starts v0.5.1 and stops 2 running turns and 5 terminals.</span><span class="mono-font" style="font-size:11.5px;color:var(--ph)">the new server didn’t say it was ready within 10 seconds</span>', { w: 480, buttons: `${naBtn('Keep Running')}${naBtn('Restart Server…', { primary: true })}` }), { w: 900, h: 400 })}</div>`,
    },
  ],
});
