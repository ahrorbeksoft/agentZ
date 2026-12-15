// Connections, part 1: seeing a machine's routes (where they show, what each says).

// 1. Where a machine's routes show ------------------------------------------------------------
TOPICS.push({
  id: 'where', section: 'Seeing', title: 'Where a machine’s routes show',
  size: 'wide', rec: 'A',
  ask: 'devbox1 can be reached four ways: this network, Tailscale, the relay and SSH. Where do you see them, which answer, and which one is in use?',
  now: 'Settings › Machines, one line per machine (<code>settings_page/machine_routes.rs</code> <code>render_route_part</code>): the route in use with its icon, kind, address and round trip, then the status: “This network 192.168.1.40 · 3 ms · Connected”. Hovering that line (only when the machine has two or more routes) shows a tooltip listing every route in the order they’re tried: its round trip when it answered, “Not reachable” when it didn’t, nothing when it wasn’t tried. Offline, the line names SSH’s route, else the first. Nothing can be clicked.',
  nowImg: 'img/now-routes-hover.png',
  issues: [
    'The routes are a tooltip: it closes as the pointer leaves, can’t be selected or copied, and can hold no controls.',
    'A machine with one route shows no list at all, so there’s nowhere to see that it has only one.',
    'Nothing marks which route is in use inside the tooltip except its text color.',
  ],
  options: [
    {
      key: 'A', name: 'A routes list under the row', from: 't3code: SavedEnvironmentRows.tsx (“3 routes ›” in the line), EnvironmentRoutesList.tsx',
      desc: 'The machine’s line ends with “4 routes ›”. A click opens the routes under the row, in the order they’re tried: one line each with In use, the address, its round trip or why not, and “found automatically”. It stays open until closed. Every control in the topics below lives in this list.',
      good: 'Where machines already are; every route and its state at a glance; room for controls.', cost: 'Open rows make the page longer.',
      mock: () => cnPiece(cnPage([cnSection('Machines', [cnMacRow(), cnMachineRow('devbox', cnDevboxLine() + ' · ' + cnRoutesButton(4, true), { under: cnDevboxRoutes() }), cnMachineRow('proton', cnProtonLine() + ' · ' + cnRoutesButton(2)), cnMiniRow()])]), {}),
    },
    {
      key: 'B', name: 'Always open', from: 'new (t3code’s list, never folded)',
      desc: 'Every machine with more than one route shows its list under its row all the time. No button.',
      good: 'Nothing to click; a change of route is seen as it happens.', cost: 'Three machines with four routes each fill the page; most of it never changes.',
      mock: () => cnPiece(cnPage([cnSection('Machines', [cnMacRow(), cnMachineRow('devbox', cnDevboxLine(), { under: cnDevboxRoutes() }), cnMachineRow('proton', cnProtonLine(), { under: cnRoutes([cnRouteRow('ts', CN_M.proton.ts, { inUse: true, ms: '41 ms' }), cnRouteRow('relay', CN_M.proton.relay, { ms: '110 ms' })]) }), cnMiniRow()])]), {}),
    },
    {
      key: 'C', name: 'A popover from the line', from: 'new (today’s hover, made a click; Zed’s popover menus)',
      desc: 'Clicking a machine’s line opens a popover with the same list, which stays until you click away. Hovering still shows it, as today.',
      good: 'The page stays one line per machine.', cost: 'Covers the rows below; one machine at a time; controls in a popover are cramped.',
      mock: () => cnPiece(cnPage([cnSection('Machines', [cnMacRow(), cnMachineRow('devbox', cnDevboxLine()), cnMachineRow('proton', cnProtonLine()), cnMiniRow()])]) + `<div class="pop" style="position:absolute;left:76px;top:209px;width:470px;padding:8px;z-index:20"><div class="xs" style="color:var(--ph);padding:0 8px 4px">Routes to devbox1</div>${CN_DEVBOX_ROUTES.map(([kind, where, base]) => cnRouteRow(kind, where, base)).join('')}</div>`, { h: 400 }),
    },
    {
      key: 'D', name: 'A page per machine', from: 'new (agentZ’s own Settings › Agents › agent pages)',
      desc: 'Clicking a machine opens its own page: Connection (its routes), Server (version, service, Update Server), and Remove. The Machines page keeps one line per machine.',
      good: 'Room for everything about a machine.', cost: 'One more level to go into; the most to build; the overview shows no more than today.',
      mock: () => cnPiece(cnPage([cnSection('Connection', CN_DEVBOX_ROUTES.map(([kind, where, base]) => `<div style="padding:3px 8px">${cnRouteRow(kind, where, base)}</div>`)), cnSection('Server', [cnSettingRow('agentZ 0.6.3 · Service', 'Runs under the boot service’s launcher.', cnTag('Up to date'))])], { heading: `<span class="row g15"><span class="mu">Machines</span>${ic('chev-right', 'xs mu')}devbox1</span>`, right: cnBtn('Check Now', { ghost: true, icon: 'rotate' }) }), {}),
    },
    {
      key: 'E', name: 'In the Edit dialog', from: 't3code’s route order, as design/network-access topic 1 C drew it (not picked then)',
      desc: 'Edit… opens the machine’s dialog with its name and its routes listed. The row stays as today, hover included.',
      good: 'The page doesn’t change.', cost: 'The state sits behind Edit; a dialog with Save and Cancel isn’t a place to watch a connection.',
      mock: () => (() => { const body = `${cnLabeled('Name', cnField('devbox1'))}<span class="sm">Routes</span><div class="col" style="border:1px solid var(--b);border-radius:6px;padding:4px;gap:1px">${CN_DEVBOX_ROUTES.map(([kind, where, base]) => cnRouteRow(kind, where, base)).join('')}</div>${cnAddRoute()}`; return cnOverWindow(cnDialog('Edit devbox1', body, { buttons: cnBtn('Cancel') + cnBtn('Save', { primary: true }), w: 512 }), {}); })(),
    },
  ],
});

// 2. What each route says -----------------------------------------------------------------------
TOPICS.push({
  id: 'line', section: 'Seeing', title: 'What each route says',
  size: 'wide', rec: 'A',
  ask: 'devbox1’s Tailscale route doesn’t answer and its relay route has no token on this Mac. What does each route’s line say?',
  now: 'A route has two facts (<code>server_client/routes.rs</code> <code>RouteStatus</code>): whether it answered when last tried, and its round trip. The tooltip shows “· 24 ms”, “· Not reachable”, or nothing for a route never tried. Why a route failed is written only to the log (<code>connection/native.rs</code>: <code>log::info!("{label} over {kind}: {error}")</code>). Routes above the one in use are tried by really connecting every 30 seconds; network routes below it are asked who they are (<code>network::probe</code>); SSH below it is never checked. The round trip of the route in use is a <code>Ping</code> every 30 seconds.',
  nowImg: 'img/now-routes-hover.png',
  issues: [
    '“Not reachable” hides why: no answer within 3 seconds, a refused token, an unknown certificate and “this Mac isn’t paired with it” all read the same.',
    'SSH under a network route in use is never checked, so it shows no state.',
    'Nothing says when a route was last tried.',
  ],
  options: [
    {
      key: 'A', name: 'State, round trip, and the reason', from: 't3code: EnvironmentRoutesList.tsx (“In use”, “Sign-in refused” with what to do under it); herdr: machine_diagnostics.rs (the error itself)',
      desc: 'Each route says In use, or its round trip when it answers, or one word (Not reachable, Not paired, Not tried) with the reason under it as the log has it (“Didn’t answer within 5 seconds”, “This Mac has no token for it”), when it was tried, and what fixes it.',
      good: 'Says what is wrong where you look; t3code’s shape with agentZ’s round trips.', cost: 'A failing route takes two lines.',
      mock: () => cnOne([cnRouteRow('lan', CN_M.devbox.lan, { inUse: true, ms: '3 ms', found: true }), cnRouteRow('ts', CN_M.devbox.ts, { state: 'off', found: true, detail: 'Didn’t answer within 5 seconds · tried 12 s ago' }), cnRouteRow('relay', CN_M.devbox.relay, { state: 'unpaired', detail: 'This Mac has no token for it. Pair to use it.', end: cnBtn('Pair') }), cnRouteRow('ssh', CN_M.devbox.ssh, { ms: '31 ms' })], {}),
    },
    {
      key: 'B', name: 'A dot and a number', from: 'new',
      desc: 'A dot per route (green answers, red doesn’t, hollow not tried) and its round trip. The reason and when it was tried show on hover.',
      good: 'One line per route, always.', cost: 'The reason is a hover away again.',
      mock: () => cnPiece(cnPage([cnSection('Machines', [cnMachineRow('devbox', cnDevboxLine() + ' · ' + cnRoutesButton(4, true), { under: cnRoutes([cnRouteRow('lan', CN_M.devbox.lan, { lead: cnDot('ok'), inUse: true, ms: '3 ms' }), cnRouteRow('ts', CN_M.devbox.ts, { lead: cnDot('del'), ms: '—' }), cnRouteRow('relay', CN_M.devbox.relay, { lead: cnDot('warn'), ms: '—' }), cnRouteRow('ssh', CN_M.devbox.ssh, { lead: cnDot('ok'), ms: '31 ms' })]) })])], { right: '' }) + cnTip('Didn’t answer within 5 seconds · tried 12 s ago', 'position:absolute;left:372px;top:214px'), { h: 320 }),
    },
    {
      key: 'C', name: 't3code’s badges, no numbers', from: 't3code: EnvironmentRoutesList.tsx, as it is',
      desc: 'Exactly t3code’s rows: the route’s name with an In use or Sign-in refused badge, and under it the address and “found automatically”. No round trips and no reachability.',
      good: 'Calm; nothing changes every 30 seconds.', cost: 'Doesn’t tell whether a route would work now, or how fast it is, which is what you asked to see.',
      mock: () => cnOne([['lan', 'This network', CN_M.devbox.lan, cnInUse(), ' · found automatically'], ['ts', 'Tailscale', CN_M.devbox.ts, '', ' · found automatically'], ['relay', 'Relay', CN_M.devbox.relay, cnTag('Sign-in refused', 'del', 'rgba(208,114,119,.12)'), ''], ['ssh', 'SSH', CN_M.devbox.ssh, '', '']].map(([kind, name, where, badge, found]) => `<div class="row" style="gap:8px;padding:6px 8px;min-height:40px"><span class="none" style="display:inline-flex;color:var(--mu)">${ic(CN_KIND[kind].icon, 'sm')}</span><div class="col grow" style="gap:2px;min-width:0"><span class="row g15 sm">${name}${badge}</span><span class="xs trunc" style="color:var(--ph)">${where}${found}</span></div></div>`), {}),
    },
    {
      key: 'D', name: 'With a strip of past checks', from: 'new',
      desc: 'As A, and beside each round trip a strip of the last 20 checks (ten minutes): a bar per check, taller for slower, a gap where it didn’t answer.',
      good: 'Shows a flaky route, not only this instant.', cost: 'More to keep and draw for something rarely looked at.',
      mock: () => cnOne([cnRouteRow('lan', CN_M.devbox.lan, { inUse: true, ms: '', found: true, end: cnStrip([.3,.35,.28,.4,.32,.38,.3,.34,.3,.36,.32,.3,.34,.31,.35,.3,.33,.29,.36,.31]) + '<span class="sm mu" style="margin-left:8px">3 ms</span>' }), cnRouteRow('ts', CN_M.devbox.ts, { state: 'off', found: true, end: cnStrip([.5,.45,.6,.42,.5,.48,.44,.52,.46,.5,.55,.43,.5,.47,0,0,0,0,0,0]) }), cnRouteRow('relay', CN_M.devbox.relay, { ms: '', end: cnStrip([.9,.92,.88,.95,.9,.91,.93,.89,.94,.9,.92,.88,.9,.94,.91,.89,.93,.9,.92,.91]) + '<span class="sm mu" style="margin-left:8px">96 ms</span>' }), cnRouteRow('ssh', CN_M.devbox.ssh, { ms: '', end: cnStrip([.55,.58,.52,.6,.56,.54,.59,.55,.57,.53,.58,.56,.54,.6,.57,.55,.58,.56,.54,.57]) + '<span class="sm mu" style="margin-left:8px">31 ms</span>' })], {}),
    },
    {
      key: 'E', name: 'A diagnosis when nothing connects', from: 't3code: ConnectionDiagnosisPanel, connection/diagnosis.ts (hops, steps, facts)',
      desc: 'Routes say their state and round trip only. When no route connects, the machine’s row opens a diagnosis: a headline naming the part that failed, the hops (This Mac, the network, the machine, its server) each marked ok, failed or unchecked, and the steps to try.',
      good: 'Explains the case that matters most, in words.', cost: 'No reasons while another route still works; the most to build.',
      mock: () => cnPiece(cnPage([cnSection('Machines', [cnMiniRow({ under: `<div class="col" style="margin:8px 0 2px 40px;padding-top:10px;border-top:1px solid var(--bv);gap:8px"><span class="sm" style="color:var(--t)">mini isn’t answering over SSH</span><div class="row none" style="gap:6px;align-items:center">${['This Mac', 'Network', 'mini.local:22', 'Server'].map((hop, i) => `${i ? '<i style="width:22px;height:1px;background:var(--b)"></i>' : ''}<span class="row g15 xs" style="color:var(--mu)">${hop}<span style="color:var(--${i < 2 ? 'ok' : i === 2 ? 'del' : 'ph'})">${i < 2 ? '✓' : i === 2 ? '✕' : '?'}</span></span>`).join('')}</div><span class="xs" style="color:var(--mu)">1. Check that mini is awake and on this network.</span><span class="xs" style="color:var(--mu)">2. Try ssh ahror@mini.local in a terminal.</span><div class="row g2">${cnBtn('Retry Now')}${cnBtn('Copy Details', { ghost: true })}</div></div>` })])], { w: 720, right: '' }), {}),
    },
  ],
});
