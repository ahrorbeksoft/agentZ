// Connections, part 2: choosing the route (how, and for which machines), and what happens
// when the route in use drops (what agentZ does, and what you see meanwhile).

// 3. Choosing the route -------------------------------------------------------------------------
TOPICS.push({
  id: 'choose', section: 'Choosing', title: 'Choosing the route',
  size: 'wide', rec: 'C',
  ask: 'Today agentZ picks for you, in one fixed order. How do you choose which route a machine uses?',
  now: 'The order is a constant (<code>agentz_client/src/routes.rs</code>, <code>RouteKind</code>’s order and <code>ordered</code>): Local, This network, Tailscale, Relay, SSH. Connecting tries them one after another (<code>connect_first</code>), each within its deadline (This network 3 s, Tailscale 5 s, Relay 8 s; SSH and the socket bound their own), and keeps the first that connects. While connected, every 30 seconds, as the Mac wakes and when discovery finds a higher route, it tries the routes above the one in use and moves to the first that connects (<code>move_up</code>). There is no setting: a machine’s profile keeps only its SSH target and the addresses it was paired at.',
  nowImg: 'img/now-machines.png',
  issues: [
    'Nothing can be chosen. Relay is always tried before SSH, so away from your tailnet a machine goes through Cloudflare even when SSH to it is direct.',
    'A flaky route at the top (weak Wi-Fi) is tried first every time, and moved back to every 30 seconds.',
    'No way to hold one route, to test it or to keep off another.',
  ],
  options: [
    {
      key: 'A', name: 'Drag to order', from: 't3code: EnvironmentRoutesList.tsx (grip, “preferred first”), its saved order',
      desc: 'The routes list is the order they’re tried in; drag a route by its grip to move it. Connecting goes top down, and on a lower route agentZ keeps trying the ones above and moves up, as today.',
      good: 't3code’s control as it is; covers “Tailscale before Wi-Fi” and “SSH before Relay”.', cost: 'Can’t hold one route: it still moves by itself.',
      mock: () => cnOne([['lan', CN_M.devbox.lan, { inUse: true, ms: '3 ms', found: true }], ['ts', CN_M.devbox.ts, { ms: '24 ms', found: true }], ['ssh', CN_M.devbox.ssh, { ms: '31 ms' }], ['relay', CN_M.devbox.relay, { ms: '96 ms' }]].map(([kind, where, base], index) => cnRouteRow(kind, where, { ...base, lead: cnGrip() + cnNum(index + 1), hl: kind === 'ssh', h: kind === 'ssh' ? 32 : '', end: kind === 'ssh' ? '<span style="position:absolute"></span>' : '' })).map((row, index) => index === 2 ? row.replace('border-radius:6px;', 'border-radius:6px;box-shadow:0 6px 16px rgba(0,0,0,.4);transform:translateY(-4px);') : row), {}),
    },
    {
      key: 'B', name: 'Automatic, or one route', from: 'new (a VPN client’s server picker)',
      desc: 'A picker on the machine: Automatic (today’s order) or one of its routes. A picked route is the only one used until you pick Automatic again.',
      good: 'The smallest thing that answers “choose the connection used”.', cost: 'No order to change; a held route that drops leaves the machine offline (topic 5).',
      mock: () => cnPiece(cnPage([cnSection('Machines', [cnMacRow(), cnMachineRow('devbox', cnDevboxLine(), { buttons: cnDd('Automatic', { open: true, w: 110 }) + cnIbtn('pencil') + cnIbtn('trash') + cnSwitch(true) }), cnMachineRow('proton', cnProtonLine(), { buttons: cnDd('Tailscale') + cnIbtn('pencil') + cnIbtn('trash') + cnSwitch(true) })])]) + cnMenu([{ t: 'Automatic', check: true, kb: 'This network now' }, '-', { t: 'This network', icon: 'wifi', check: false, kb: '3 ms' }, { t: 'Tailscale', icon: 'network', check: false, kb: '24 ms' }, { t: 'Relay', icon: 'cloud', check: false, kb: '96 ms' }, { t: 'SSH', icon: 'terminal', check: false, kb: '31 ms' }], 'position:absolute;right:139px;top:195px;z-index:20'), { h: 380 }),
    },
    {
      key: 'C', name: 'Order, and Use Only', from: 't3code’s order (EnvironmentRoutesList.tsx) + new',
      desc: 'A’s list, and a pin on each route: Use Only This holds the connection on that route (it says Only; the others dim and aren’t tried) until you unpin it. Unpinned, the order rules.',
      good: 'An order for every day and a pin for testing a route or forcing one.', cost: 'Two ideas in one list.',
      mock: () => cnOne([cnRouteRow('lan', CN_M.devbox.lan, { lead: cnGrip(), ms: '3 ms', dimmed: true, found: true }), cnRouteRow('ts', CN_M.devbox.ts, { lead: cnGrip(), inUse: true, ms: '24 ms', found: true, tags: cnTag('Only', 'ac', 'rgba(116,173,232,.16)'), end: cnIbtn('pin', { on: true, color: 'ac' }) }), cnRouteRow('relay', CN_M.devbox.relay, { lead: cnGrip(), ms: '96 ms', dimmed: true, end: cnIbtn('pin') }), cnRouteRow('ssh', CN_M.devbox.ssh, { lead: cnGrip(), ms: '31 ms', dimmed: true, end: cnIbtn('pin') })], { line: `${cnRoute('ts', CN_M.devbox.ts, { ms: '24 ms' })} · Connected · ${cnRoutesButton(4, true)}` }),
    },
    {
      key: 'D', name: 'The fastest that answers', from: 't3code: connection/driver.ts connectOverRoutes (“responsive”: every route checked at once, direct ones given a 500 ms head start)',
      desc: 'No order. Every route is checked together when connecting and every 30 seconds; the one with the lowest round trip is used, and a faster one is moved to when it stays faster for a minute.',
      good: 'Nothing to set, and never waits 3 + 5 + 8 seconds down a list.', cost: 'Not a choice: you can’t prefer or avoid a route, and two close routes can swap.',
      mock: () => cnOne([cnRouteRow('lan', CN_M.devbox.lan, { inUse: true, ms: '3 ms', found: true, tags: cnTag('Fastest', 'ok', 'rgba(161,193,129,.14)') }), cnRouteRow('ts', CN_M.devbox.ts, { ms: '24 ms', found: true }), cnRouteRow('ssh', CN_M.devbox.ssh, { ms: '31 ms' }), cnRouteRow('relay', CN_M.devbox.relay, { ms: '96 ms' })], { foot: '<span class="xs" style="color:var(--ph);padding:4px 8px">Checked together every 30 seconds; the fastest that answers is used.</span>' }),
    },
    {
      key: 'E', name: 'Switch routes off', from: 'new',
      desc: 'The order stays fixed. Each route has a switch; a route switched off is never tried.',
      good: '“Never the relay for this machine” is one click.', cost: 'No order, and holding one route means switching three off.',
      mock: () => cnOne(CN_DEVBOX_ROUTES.map(([kind, where, base]) => cnRouteRow(kind, where, { ...base, state: kind === 'relay' ? 'disabled' : base.state || 'ok', end: cnSwitch(kind !== 'relay') })), {}),
    },
  ],
});

// 4. For one machine or for all -------------------------------------------------------------------
TOPICS.push({
  id: 'scope', section: 'Choosing', title: 'For one machine, or for all',
  size: 'wide', rec: 'B',
  ask: 'Whatever topic 3 picks: is it set on each machine, or once for every machine?',
  now: 'One order for every machine, in code (<code>RouteKind</code> in <code>agentz_client/src/routes.rs</code>). Nothing is kept per machine but its SSH target and paired addresses (<code>MachineProfile</code> in <code>app_settings.rs</code>).',
  nowImg: 'img/now-machines.png',
  issues: ['Machines differ: devbox1 at home is best on this network, proton (a VPS) is as good over SSH as over Tailscale, and neither can say so.'],
  options: [
    {
      key: 'A', name: 'On each machine', from: 't3code: routes are saved per environment (environmentCatalog.reorderRoutes)',
      desc: 'Each machine keeps its own order (and pin). A new machine starts with today’s order.',
      good: 't3code’s model; nothing global to explain.', cost: '“SSH before Relay” is repeated on every machine, and again on the next one added.',
      mock: () => cnPiece(cnPage([cnSection('Machines', [cnMachineRow('devbox', cnDevboxLine() + ' · ' + cnRoutesButton(4, true), { under: cnRoutes([['lan', CN_M.devbox.lan, { inUse: true, ms: '3 ms' }], ['ts', CN_M.devbox.ts, { ms: '24 ms' }], ['ssh', CN_M.devbox.ssh, { ms: '31 ms' }], ['relay', CN_M.devbox.relay, { ms: '96 ms' }]].map(([kind, where, base], index) => cnRouteRow(kind, where, { ...base, lead: cnGrip() + cnNum(index + 1) }))) }), cnMachineRow('proton', cnProtonLine() + ' · ' + cnRoutesButton(2, true), { under: cnRoutes([cnRouteRow('ts', CN_M.proton.ts, { lead: cnGrip() + cnNum(1), inUse: true, ms: '41 ms' }), cnRouteRow('relay', CN_M.proton.relay, { lead: cnGrip() + cnNum(2), ms: '110 ms' })]) })])]), {}),
    },
    {
      key: 'B', name: 'A default, and a machine’s own', from: 'new (today’s one order, made a setting; t3code’s per-machine order on top)',
      desc: 'Machines gets one Route order row for every machine: the kinds in the order they’re tried, dragged to change. A machine follows it until its own list is reordered or pinned; then it says Own order, with Reset.',
      good: 'One change covers every machine, now and later; a machine can still differ.', cost: 'Two levels: a route’s place can come from either.',
      mock: () => cnPiece(cnPage([cnSection('For every machine', [cnSettingRow('Route order', 'Tried top first. A machine’s own order wins.', cnChipOrder(['lan', 'ts', 'ssh', 'relay']))]), cnSection('Machines', [cnMacRow(), cnMachineRow('devbox', cnDevboxLine() + ' · ' + cnRoutesButton(4, true), { under: cnRoutes([['lan', CN_M.devbox.lan, { inUse: true, ms: '3 ms' }], ['ts', CN_M.devbox.ts, { ms: '24 ms' }], ['ssh', CN_M.devbox.ssh, { ms: '31 ms' }], ['relay', CN_M.devbox.relay, { ms: '96 ms' }]].map(([kind, where, base], index) => cnRouteRow(kind, where, { ...base, lead: cnGrip() + cnNum(index + 1) })), { head: `<div class="row xs" style="padding:2px 8px 6px">${cnTag('Own order', 'ac', 'rgba(116,173,232,.16)')}<span class="grow"></span><span style="color:var(--mu)">Reset</span></div>` }) }), cnMachineRow('proton', cnProtonLine())])]), {}),
    },
    {
      key: 'C', name: 'One order for all', from: 'new (today’s constant, made a setting)',
      desc: 'Only the Route order row: one order of kinds for every machine. Machines have no order of their own.',
      good: 'One thing to set and to explain.', cost: 'devbox1 and proton can’t differ; pinning a route on one machine needs topic 3’s pin anyway.',
      mock: () => cnPiece(cnPage([cnSection('For every machine', [cnSettingRow('Route order', 'Tried top first, for every machine.', cnChipOrder(['lan', 'ts', 'ssh', 'relay']))]), cnSection('Machines', [cnMacRow(), cnMachineRow('devbox', cnDevboxLine()), cnMachineRow('proton', cnProtonLine()), cnMiniRow()])]), {}),
    },
    {
      key: 'D', name: 'By where this Mac is', from: 'new',
      desc: 'Two orders for every machine: one for when this Mac is on a network you name as home (by its Wi-Fi), one for elsewhere.',
      good: 'Names the real reason an order differs: where you are.', cost: 'The most to build and explain; moving up by itself already covers most of it.',
      mock: () => cnPiece(cnPage([cnSection('For every machine', [cnSettingRow('At home', 'On Wi-Fi ahror-5G', cnChipOrder(['lan', 'ts', 'ssh', 'relay'])), cnSettingRow('Elsewhere', 'Any other network', cnChipOrder(['ts', 'ssh', 'relay']))]), cnSection('Machines', [cnMacRow(), cnMachineRow('devbox', cnDevboxLine()), cnMachineRow('proton', cnProtonLine()), cnMiniRow()])]), {}),
    },
  ],
});

// 5. When the route in use drops ------------------------------------------------------------------
TOPICS.push({
  id: 'drop', section: 'When it drops', title: 'When the route in use drops',
  size: 'wide', rec: 'A',
  ask: 'You walk out with the laptop: devbox1’s This network route stops answering, Tailscale still works. What does agentZ do? (A route held with Use Only, topic 3, is never left: the machine waits for it.)',
  now: 'When the connection closes (<code>server_client/connection.rs</code> <code>maintain_connection</code>) the machine becomes Reconnecting, waits its backoff (0.5 s, doubling up to 2 minutes while it keeps failing; back to 0.5 s once a connection has lasted a minute), then tries every route again from the top, each within its deadline. A route that stalls without closing isn’t left: the 30-second check only notes that its ping wasn’t answered within 10 seconds. The connection is closed when the Mac wakes and a ping fails (<code>system_woke</code>), or when the transport gives up (ssh’s keepalives, 4 × 15 s). The picture shows a machine waiting to reconnect (mini).',
  nowImg: 'img/now-machines.png',
  issues: [
    'The next route isn’t tried at once, and what the last check knew (Tailscale answered in 24 ms) isn’t used: every dead route above is waited out first, up to 3 + 5 + 8 seconds before SSH.',
    'A stalled route can hold the machine for a minute or more, looking connected.',
  ],
  options: [
    {
      key: 'A', name: 'The next route that answered, at once', from: 't3code: its routes fall back and its supervisor probes before replacing (connection/supervisor.ts); herdr: endpoint/health.rs (a ping every 5 s, 10 s to answer)',
      desc: 'A ping every 5 seconds notices a stalled route within 10. On a drop there’s no backoff: agentZ connects over the routes that answered the last check, in order, then the rest. It moves back up when the better route answers, as today.',
      good: 'Back in about a second on a route known to work; uses what’s already measured.', cost: 'One small request per machine every 5 seconds instead of 30.',
      mock: () => cnTimeline([['0 s', 'del', 'This network stops answering', '192.168.1.40 · no close, the route just stalls'], ['≤ 10 s', 'warn', 'Its ping isn’t answered: the route is left'], ['+ 0.3 s', 'ok', 'Connected over Tailscale', 'It answered the last check in 24 ms, so it’s tried first'], ['', 'mu', 'Threads and terminals subscribe again; the turn kept running on devbox1'], ['every 30 s', 'ac', 'Tries This network again, and moves back when it answers']]),
    },
    {
      key: 'B', name: 'A standby connection', from: 'new',
      desc: 'While connected, agentZ keeps a second, idle connection open over the next route that answers. When the first drops, the standby takes over with nothing to connect.',
      good: 'No gap at all.', cost: 'Two connections per machine all the time (an idle ssh or socket, a second device session on the server); the most to build.',
      mock: () => cnTimeline([['before', 'ok', 'This network in use · Tailscale open, idle'], ['0 s', 'del', 'This network stops answering'], ['≤ 10 s', 'ok', 'Tailscale takes over', 'Already connected: only subscriptions are made again'], ['+ 1 s', 'mu', 'A new standby opens over SSH'], ['every 30 s', 'ac', 'Tries This network again, and moves back when it answers']]),
    },
    {
      key: 'C', name: 'Try every route at once', from: 't3code: connection/driver.ts connectOverRoutes (“responsive”: checks run together, preferred direct routes share a 500 ms head start)',
      desc: 'On a drop every route is tried together. The first to connect is used; routes higher in the order get a 500 ms head start so a slower, lower route doesn’t win by a hair.',
      good: 'Never waits out a dead route, and needs no memory of past checks.', cost: 'Up to four connection attempts at once per machine, three of them thrown away; SSH that needs 600 ms loses to the relay.',
      mock: () => cnTimeline([['0 s', 'del', 'This network stops answering'], ['≤ 10 s', 'warn', 'Its ping isn’t answered: the route is left'], ['+ 0 s', 'ac', 'This network, Tailscale, Relay and SSH are all tried together'], ['+ 0.3 s', 'ok', 'Tailscale connects first and is used', 'The other attempts are dropped'], ['every 30 s', 'ac', 'Tries This network again, and moves back when it answers']]),
    },
    {
      key: 'D', name: 'Faster checks only', from: 'herdr: endpoint/health.rs (heartbeat every 5 s, 10 s timeout)',
      desc: 'Reconnecting stays as today (backoff, then from the top in order). Only the check changes: a ping every 5 seconds, so a stalled route is left within 10.',
      good: 'The smallest change.', cost: 'Dead routes are still waited out one by one: up to 16 seconds before SSH.',
      mock: () => cnTimeline([['0 s', 'del', 'This network stops answering'], ['≤ 10 s', 'warn', 'Its ping isn’t answered: the route is left'], ['+ 0.5 s', 'mu', 'Backoff'], ['+ 3 s', 'del', 'This network tried again: no answer within 3 seconds'], ['+ 0.3 s', 'ok', 'Connected over Tailscale']]),
    },
    {
      key: 'E', name: 'Stay, and offer the others', from: 'new',
      desc: 'agentZ never changes route by itself after a drop. The machine says Reconnecting and lists the routes that answer as buttons: Use Tailscale, Use SSH.',
      good: 'Nothing moves behind your back, which matters when a route costs something (the relay) or is being tested.', cost: 'Walking out of the house takes a click per machine, and threads wait meanwhile.',
      mock: () => cnPiece(cnPage([cnSection('Machines', [cnMachineRow('devbox', `${cnRoute('lan', CN_M.devbox.lan)} <span style="color:var(--del)">· Reconnecting: didn’t answer within 3 seconds</span>`, { under: `<div class="row g2" style="margin:8px 0 2px 40px;flex-wrap:wrap">${cnBtn('Use Tailscale · 24 ms', { icon: 'network' })}${cnBtn('Use SSH · 31 ms', { icon: 'terminal' })}${cnBtn('Use Relay · 96 ms', { icon: 'cloud' })}${cnBtn('Keep Waiting', { ghost: true })}</div>` })])], { right: '' }), {}),
    },
  ],
});

// 6. What you see while it switches ----------------------------------------------------------------
TOPICS.push({
  id: 'switching', section: 'When it drops', title: 'What you see while it switches',
  size: 'wide', rec: 'A',
  ask: 'devbox1 moves from This network to Tailscale in the middle of a turn. The turn runs on devbox1 and isn’t at risk. What does the open thread show?',
  now: 'Any drop makes the machine Reconnecting at once: the composer is replaced by a callout, “devbox1 is offline”, “… New messages can be sent once it reconnects.” (<code>agent_view/notices.rs</code> <code>render_offline_notice</code>; the draft stays in the editor), the title bar shows the machine’s icon with a dot and “devbox1 · Reconnecting…” (<code>shell/title_bar.rs</code>), and Settings › Machines’ line turns red. When it’s back, every open thread and terminal subscribes again (<code>ServerClient::connected</code>). Moving up to a better route is silent: the new connection is made first, then the old one closed. Nothing ever says which route a machine moved to. (No picture: a headless render of a whole thread with its composer wasn’t captured in this round. Option E draws the callout from the code.)',
  issues: [
    'A one-second switch looks like an outage: the composer is swapped for “is offline”, the title bar gains an icon, then both vanish.',
    'Nothing says a machine is now on a slower route: the thread just feels slow.',
  ],
  options: [
    {
      key: 'A', name: 'Quiet for five seconds', from: 't3code: docs/internals/09_connection-runtime.md (an involuntary disconnect keeps what’s cached; transport health and what’s shown are separate)',
      desc: 'While agentZ is switching routes, the thread stays as it is for up to 5 seconds: the composer open, the draft kept, Send waiting. Only after that does today’s offline callout show. A change of route shows nothing in the thread.',
      good: 'A switch isn’t an event; nothing flickers.', cost: 'A real outage shows 5 seconds late, and nothing says the route changed (topic 9 does).',
      mock: () => cnThread({ foot: cnComposer({ text: 'and run the settings_page tests too', status: '<span class="xs" style="color:var(--ph)">Sends when devbox1 answers…</span>' }), over: note('0–5 s after the drop: nothing changes', 'position:absolute;right:24px;bottom:118px') }),
    },
    {
      key: 'B', name: 'A line over the composer', from: 'new',
      desc: 'One muted line over the composer while it switches, “Switching devbox1 to Tailscale…”, then “devbox1 is on Tailscale · 24 ms” for 5 seconds. The composer stays open.',
      good: 'Says what’s happening without blocking anything.', cost: 'A line that comes and goes on every move, also the harmless move back up.',
      mock: () => cnThread({ foot: `<div class="row g15 xs" style="color:var(--mu);padding:0 4px">${ic('network', 'xs')}devbox1 is on Tailscale · 24 ms<span style="color:var(--ph)">This network stopped answering</span></div>${cnComposer()}` }),
    },
    {
      key: 'C', name: 'A toast', from: 't3code: its toasts (toastManager; “Route added”)',
      desc: 'A toast at the bottom right when a machine’s route changes: “devbox1 is on Tailscale now”, “This network stopped answering”, with Routes. The thread stays as in A.',
      good: 'Seen from any view, not only that machine’s threads.', cost: 'Three machines leaving home are three toasts; agentZ has few toasts today.',
      mock: () => cnThread({ over: `<div class="pop" style="position:absolute;bottom:100px;right:16px;width:300px;padding:10px 12px;z-index:20"><div class="row" style="gap:10px;align-items:flex-start"><span style="color:var(--mu);display:inline-flex;margin-top:1px">${ic('network', 'sm')}</span><div class="col grow" style="gap:2px"><span class="sm">devbox1 is on Tailscale now</span><span class="xs" style="color:var(--mu)">This network stopped answering</span></div>${cnBtn('Routes', { ghost: true })}${ic('x', 'sm mu')}</div></div>` }),
    },
    {
      key: 'D', name: 'The title bar’s machine icon', from: 'agentZ: shell/title_bar.rs render_connection_status, with the route mark of design/network-access topic 5 C',
      desc: 'The thread stays as in A. The machine’s icon shows in the title bar while it switches (as Reconnecting does today), and stays there with a dim dot while the machine is on a route below its first: “devbox1 · on Tailscale, 24 ms. This network isn’t answering.”',
      good: 'Uses what’s there, and keeps saying you’re on a fallback for as long as you are.', cost: 'Easy to miss.',
      mock: () => cnThread({ title: cnTitleIcon('devbox', 'mu'), over: cnTip(`devbox1 · on Tailscale, 24 ms<br><span style="color:var(--mu)">This network isn’t answering</span>`, 'position:absolute;top:30px;right:8px') }),
    },
    {
      key: 'E', name: 'As today', from: 'today',
      desc: 'Every drop replaces the composer with “devbox1 is offline” at once and shows the machine in the title bar until it’s back.',
      good: 'Nothing to build; honest about every gap.', cost: 'A switch that takes a second reads as an outage.',
      mock: () => cnThread({ title: cnTitleIcon('devbox', 'mu'), foot: cnOffline('devbox1 is offline', 'the connection to agentz-server closed. New messages can be sent once it reconnects.') }),
    },
  ],
});
