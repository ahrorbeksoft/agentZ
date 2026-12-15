// Connections, part 3: a machine's routes (adding one, removing one or turning it off), the
// route outside Settings, and the smaller controls the research found missing.

// 7. Adding a route to a machine --------------------------------------------------------------------
TOPICS.push({
  id: 'add', section: 'A machine’s routes', title: 'Adding a route to a machine',
  size: 'wide', rec: 'A',
  ask: 'proton was added by pairing over Tailscale. How do you give it SSH too, or pair devbox1 again at another address?',
  now: 'There is no “add a route”. A machine added over SSH gains network routes by itself: discovery matches servers on this network and the tailnet to it by machine id (<code>machines/found.rs</code>), and its server hands this Mac a token over SSH (<code>IssueDeviceToken</code>). A paired machine gets SSH through Edit…, whose dialog (“Edit Machine”) shows an empty SSH target field (<code>machine_modal.rs</code>). Pairing a saved machine again at another address goes through Add Machine › Pair: <code>save_paired</code> finds the machine with the same id and adds the address to it, saying nothing. The relay is switched on in Sharing on that machine. Found lists only servers that aren’t added. The picture shows Edit… on proton, and Add Machine › Pair.',
  nowImg: 'img/now-add.png',
  issues: [
    'Both ways are there but unnamed: Edit Machine doesn’t say an SSH target adds a route (its subtitle still says “or switch to Pair”, though Edit has no tabs), and Add Machine doesn’t say it joined a machine you already have.',
    'Nothing says what a machine without SSH can’t do: the app can’t install or update its server by upload, forward its logins’ ports, open its folders in an editor over SSH, or set Keep running at boot.',
  ],
  options: [
    {
      key: 'A', name: 'Add route, in the list', from: 't3code: EnvironmentRoutesList.tsx “Add route”, AddEnvironmentDialog.tsx with a routeTarget (“Add a route to …”, “It joins the existing routes instead of adding a second machine.”)',
      desc: 'Under a machine’s routes: Add route. It opens Add Machine’s dialog as “Add a route to proton”, with the same two tabs: SSH (the target, and what SSH adds) and Pair (address and code).',
      good: 't3code’s flow with the dialog agentZ already has; says what it does.', cost: 'One more way into the same dialog.',
      mock: () => (() => { const body = `${cnTabs(['SSH', 'Pair (Tailscale / LAN)'], 0)}${cnLabeled('SSH target', cnField('root@proton', { focus: true, mono: true }), 'Also lets agentZ install and update proton’s server, forward its logins’ ports, and keep it running at boot.')}`; return cnOverWindow(cnDialog('Add a route to proton', body, { sub: 'It joins proton’s routes instead of adding a second machine.', buttons: cnBtn('Cancel', { sm: false }) + cnBtn('Add Route', { primary: true, sm: false }), note: 'Your keys, agent and ~/.ssh/config are used; password prompts aren’t.' }), {}); })(),
    },
    {
      key: 'B', name: 'A row for each kind it lacks', from: 'new',
      desc: 'A machine’s list always shows every kind of route. One it lacks is a muted row saying why and, where there’s a step, the step: “SSH · Not set up” with Add SSH Target…, “Relay · Off on proton” with Turn On…, “This network · proton isn’t on this network”.',
      good: 'Shows what’s possible and what’s missing without asking.', cost: 'Rows with nothing to do are noise on every machine.',
      mock: () => cnPiece(cnPage([cnSection('Machines', [cnMachineRow('proton', cnProtonLine() + ' · ' + cnRoutesButton(1, true), { under: cnRoutes([cnRouteRow('ts', CN_M.proton.ts, { inUse: true, ms: '41 ms' }), cnRouteRow('lan', '', { dimmed: true, noStatus: true, detail: 'proton isn’t on this network' }), cnRouteRow('relay', '', { dimmed: true, noStatus: true, detail: 'Off on proton', end: cnBtn('Turn On…') }), cnRouteRow('ssh', '', { dimmed: true, noStatus: true, detail: 'Not set up: no server updates by upload, port forwards or Keep running', end: cnBtn('Add SSH Target…') })]) })])], { w: 720, right: '' }), {}),
    },
    {
      key: 'C', name: 'In Edit…, by name', from: 'new (today’s dialog, with its parts named)',
      desc: 'Edit Machine gets a Routes part: the SSH target field as today, with what SSH adds said under it; the addresses it’s paired at; and Pair at Another Address….',
      good: 'The least new UI.', cost: 'Stays behind Edit, in a dialog with Save, while everything else about routes is live in the list.',
      mock: () => (() => { const paired = `<div class="row g15" style="height:28px;padding:0 8px;border:1px solid var(--b);border-radius:6px">${ic('network', 'xs mu')}${cnMono('proton.tail4c2e.ts.net:7400')}</div>`; const body = `${cnLabeled('Name', cnField('proton'))}<span class="sm mu">Routes</span>${cnLabeled('SSH target', cnField('', { placeholder: 'user@host, or a Host from ~/.ssh/config' }), 'Adds SSH as a route, and lets agentZ update its server, forward login ports and keep it running at boot.')}${cnLabeled('Paired at', paired)}${cnAddRoute('Pair at another address…')}`; return cnOverWindow(cnDialog('Edit proton', body, { buttons: cnBtn('Cancel') + cnBtn('Save', { primary: true }) }), {}); })(),
    },
    {
      key: 'D', name: 'Learned while connected', from: 't3code: learned LAN and Tailscale routes and “Pair directly” (docs/user/remote-access.md); agentZ’s trust over SSH (design/network-access 3 A)',
      desc: 'Once connected any way, agentZ asks the server where else it listens (this network’s addresses, its tailnet name, its relay host) and for a token, and adds those as routes by itself, marked “learned”. Only SSH still needs typing.',
      good: 'Nothing to do for network routes, with no codes.', cost: 'Routes appear unasked (topic 8 turns them off), some of them not reachable from where this Mac is.',
      mock: () => cnPiece(cnPage([cnSection('Machines', [cnMachineRow('proton', cnProtonLine() + ' · ' + cnRoutesButton(3, true), { under: cnRoutes([cnRouteRow('ts', CN_M.proton.ts, { inUse: true, ms: '41 ms' }), cnRouteRow('lan', '10.0.0.5', { state: 'off', tags: '<span class="xs" style="color:var(--ph)">· learned from proton</span>' }), cnRouteRow('relay', CN_M.proton.relay, { ms: '110 ms', tags: '<span class="xs" style="color:var(--ph)">· learned from proton</span>' })], { foot: cnAddRoute('Add SSH target…') }) })])], { right: '' }), {}),
    },
    {
      key: 'E', name: 'Offered in Found', from: 'new (today’s Found, for saved machines too)',
      desc: 'Found also lists a saved machine seen at an address it doesn’t have: “devbox1 · Tailscale devbox1.tail4c2e.ts.net · a route to devbox1”, with Add to devbox1.',
      good: 'Shown where new things already show; nothing joins silently.', cost: 'A click for what happens by itself today.',
      mock: () => cnPiece(cnPage([cnSection('Machines', [cnMacRow(), cnMachineRow('devbox', cnDevboxLine())]), cnSection(`Found ${cnTag('2')}`, [cnMachineRow('devbox', cnRoute('ts', CN_M.devbox.ts) + ' · a route to devbox1', { buttons: cnBtn('Add to devbox1', { icon: 'plus' }) }), cnMachineRow('studio', cnRoute('lan', '192.168.1.52') + ' · agentZ 0.6.3', { buttons: cnBtn('Add', { icon: 'plus' }) })], { note: 'Servers on this network, and on your tailnet when Tailscale runs on this Mac.' })]), {}),
    },
  ],
});

// 8. Removing a route, or turning it off ---------------------------------------------------------------
TOPICS.push({
  id: 'remove', section: 'A machine’s routes', title: 'Removing a route, or turning it off',
  size: 'wide', rec: 'C',
  ask: 'devbox1 keeps an address it was once paired at, and you don’t want its relay used from this Mac. How do you get a route out of the way?',
  now: 'Nothing removes a route. A paired address stays in the machine’s profile for good (<code>machine_modal/pairing.rs</code> <code>save_paired</code> only adds). A route found on the network comes and goes with discovery. An SSH machine’s target can be changed in Edit… but not emptied (an empty target is taken only for a machine saved without one). The only switches are the whole machine’s: its switch (connect or not) and Remove….',
  nowImg: 'img/now-machines.png',
  issues: [
    'A dead address is tried, and waited for, on every connect.',
    '“Network only from now on” for an SSH machine means removing it and pairing again.',
    'A found route can’t be kept out: it’s found again.',
  ],
  options: [
    {
      key: 'A', name: '× on each route', from: 't3code: EnvironmentRoutesList.tsx (Remove route with a confirm; canRemoveRoute keeps the last one)',
      desc: 'Each route has ×, which asks “Remove Tailscale route? devbox1.tail4c2e.ts.net”. A found route that’s removed is remembered and not added again until you add it yourself. The last route can’t be removed.',
      good: 't3code’s control as it is.', cost: 'For a found route, × really means “ignore”, and there’s no way to pause a route for a while.',
      mock: () => cnOne(CN_DEVBOX_ROUTES.map(([kind, where, base]) => cnRouteRow(kind, where, { ...base, end: cnX() })), { h: 350, over: `<div class="pop" style="position:absolute;right:31px;top:232px;width:300px;padding:12px;z-index:20"><div class="col" style="gap:10px"><span class="sm">Remove Tailscale route?</span>${cnMono('devbox1.tail4c2e.ts.net')}<div class="row g2" style="justify-content:flex-end">${cnBtn('Cancel')}<span class="btn sm" style="border-color:rgba(208,114,119,.6);color:var(--del)">Remove</span></div></div></div>` }),
    },
    {
      key: 'B', name: 'A switch on each route', from: 'new',
      desc: 'Each route has a switch. Off, it stays listed, dimmed, and is never tried. Nothing is removed.',
      good: 'Reversible, and right for routes agentZ would find again.', cost: 'Dead addresses pile up in the list.',
      mock: () => cnOne(CN_DEVBOX_ROUTES.map(([kind, where, base]) => cnRouteRow(kind, where, { ...base, state: kind === 'relay' ? 'disabled' : base.state || 'ok', end: cnSwitch(kind !== 'relay') })), {}),
    },
    {
      key: 'C', name: 'Switch off what’s found, remove what’s saved', from: 't3code’s × (EnvironmentRoutesList.tsx) + new',
      desc: 'Routes agentZ finds by itself (this network, the tailnet) have a switch, since removing them wouldn’t last. Routes you added (the SSH target, a paired address, the relay) have ×, with t3code’s confirm. The last usable route keeps neither.',
      good: 'Each control does what it says.', cost: 'Two controls in one list.',
      mock: () => cnOne([cnRouteRow('lan', CN_M.devbox.lan, { inUse: true, ms: '3 ms', found: true, end: cnSwitch(true) }), cnRouteRow('ts', CN_M.devbox.ts, { ms: '24 ms', found: true, end: cnSwitch(true) }), cnRouteRow('ts', 'devbox1.tail9b1d.ts.net', { state: 'off', detail: 'Paired here on November 2 · didn’t answer within 5 seconds', end: cnX() }), cnRouteRow('relay', CN_M.devbox.relay, { ms: '96 ms', end: cnX() }), cnRouteRow('ssh', CN_M.devbox.ssh, { ms: '31 ms', end: cnX() })], { line: cnDevboxLine() + ' · ' + cnRoutesButton(5, true) }),
    },
    {
      key: 'D', name: 'In a ⋯ menu', from: 'Zed’s context menus; t3code’s row menu (SavedEnvironmentRows.tsx: Rename…, Routes, Remove from this device…)',
      desc: 'Each route has ⋯ (and a right-click): Use Only This, Turn Off, Copy Address, Remove…. A route turned off says Off.',
      good: 'One quiet control per route, with room for more.', cost: 'Every action is two clicks.',
      mock: () => cnOne(CN_DEVBOX_ROUTES.map(([kind, where, base]) => cnRouteRow(kind, where, { ...base, end: cnIbtn('more', { on: kind === 'ts' }) })), { h: 370, over: cnMenu([{ t: 'Use Only This', icon: 'pin' }, { t: 'Turn Off', icon: 'eye' }, { t: 'Copy Address', icon: 'copy' }, '-', { t: 'Remove…', icon: 'trash', danger: true }], 'position:absolute;right:31px;top:232px;z-index:20') }),
    },
    {
      key: 'E', name: 'Forgotten when it stays dead', from: 'new (as the server drops a device unused for 30 days)',
      desc: 'No control. A saved address that hasn’t answered for 30 days is dropped by itself; the list says so a week before.',
      good: 'Nothing to do.', cost: 'Not a control: you can’t take out a route that works, and a rarely used one (the relay, for travel) disappears.',
      mock: () => cnOne([cnRouteRow('lan', CN_M.devbox.lan, { inUse: true, ms: '3 ms' }), cnRouteRow('ts', CN_M.devbox.ts, { ms: '24 ms' }), cnRouteRow('ts', 'devbox1.tail9b1d.ts.net', { state: 'off', detail: 'Hasn’t answered since November 21 · forgotten in 6 days' }), cnRouteRow('relay', CN_M.devbox.relay, { ms: '96 ms' }), cnRouteRow('ssh', CN_M.devbox.ssh, { ms: '31 ms' })], { line: cnDevboxLine() + ' · ' + cnRoutesButton(5, true) }),
    },
  ],
});

// 9. The route, outside Settings ------------------------------------------------------------------------
TOPICS.push({
  id: 'window', section: 'Elsewhere', title: 'The route, outside Settings',
  size: 'wide', rec: 'B',
  ask: 'You’re in a thread on devbox1 and it feels slow. Which route is it on, and can you change it without opening Settings?',
  now: 'A route mark, one icon with no words, beside the machine’s name in New Thread’s machine picker (<code>project_copies.rs</code>) and in the thread’s details (<code>thread_inspector.rs</code>): Wi-Fi for this network, the network mark for Tailscale, a cloud for the relay, a terminal for SSH (<code>server_client/routes.rs</code> <code>route_mark</code>). The title bar shows a machine’s icon only while it can’t be reached (Reconnecting or needing attention); clicking it opens Settings › Machines (<code>shell/title_bar.rs</code>). (No picture: the thread’s details weren’t captured in this round. Option E draws the mark from the code.)',
  issues: [
    'The mark has no round trip and can’t be clicked.',
    'The title bar says nothing while a machine is reachable but on a slower route than usual.',
  ],
  options: [
    {
      key: 'A', name: 'In the thread’s details', from: 'agentZ: thread_inspector.rs, the route mark of design/network-access topic 5 C',
      desc: 'The Machine block in a thread’s details names the route in words with its round trip, “This network · 3 ms”. Clicking it opens that machine’s routes in a popover, with the controls of topics 3 and 8.',
      good: 'Where the mark already is.', cost: 'Only seen with the details open, and repeated in every thread of the machine.',
      mock: () => cnPiece(`<div class="col" style="height:100%;background:var(--panel);padding:14px 12px;gap:8px"><span class="xs" style="color:var(--ph)">Machine</span><div class="row g15">${ic('server', 'sm mu')}devbox1</div><div class="row g15 sm" style="align-self:flex-start;color:var(--mu);background:var(--hov);border-radius:5px;padding:2px 6px">${ic('wifi', 'xs')}This network · 3 ms${ic('chev-down', 'xs')}</div><div class="pop" style="position:relative;width:296px;padding:6px;margin-top:4px">${CN_DEVBOX_ROUTES.map(([kind, , base]) => cnRouteRow(kind, '', { ...base, found: false })).join('')}</div></div>`, { w: 320 }),
    },
    {
      key: 'B', name: 'The title bar icon, on a fallback too', from: 'agentZ: shell/title_bar.rs render_connection_status; herdr: machine_diagnostics.rs (its status badge, which a click retries)',
      desc: 'A machine’s icon shows in the title bar when it can’t be reached (today) and also while it’s on a route below its first. Clicking it opens a popover in place of Settings: the machine’s routes, Check Now, and Machines Settings….',
      good: 'Appears only when there’s something to know, and you act where you are.', cost: 'When all is well there’s nothing to click: choosing a route stays in Settings.',
      mock: () => cnThread({ title: cnTitleIcon('devbox', 'mu', { on: true }), over: `<div class="pop" style="position:absolute;top:4px;right:8px;width:400px;padding:8px;z-index:20"><div class="row g15 sm" style="padding:0 8px 6px">devbox1<span class="mu">on Tailscale, below its first route</span></div>${cnRouteRow('lan', CN_M.devbox.lan, { state: 'off' })}${cnRouteRow('ts', CN_M.devbox.ts, { inUse: true, ms: '24 ms' })}${cnRouteRow('relay', CN_M.devbox.relay, { ms: '96 ms' })}${cnRouteRow('ssh', CN_M.devbox.ssh, { ms: '31 ms' })}<div class="row g2" style="border-top:1px solid var(--bv);padding:6px 8px 0;margin-top:4px">${cnBtn('Check Now', { icon: 'rotate' })}<span class="grow"></span>${cnBtn('Machines Settings…', { ghost: true })}</div></div>` }),
    },
    {
      key: 'C', name: 'A Connections button, always', from: 'herdr: its sidebar lists every machine with a status badge (endpoint_sidebar.rs); the button itself is new',
      desc: 'The title bar always has a Connections button, with a dot when a machine needs a look. Its popover lists every machine with the route in use and its round trip; a machine opens to its routes.',
      good: 'One place for every machine, always there.', cost: 'A permanent title-bar button for something that’s usually fine.',
      mock: () => cnThread({ title: `<span class="ibtn none on" style="width:24px;height:22px">${ic('network', 'sm')}</span>`, over: `<div class="pop" style="position:absolute;top:4px;right:8px;width:400px;padding:8px;z-index:20"><div class="col" style="gap:2px">${[['laptop', 'This Mac', '<span class="mu">Local</span>', ''], ['server', 'devbox1', '<span class="mu">This network · 3 ms</span>', ic('chev-up', 'xs mu')]].map(([icon, name, text, end]) => `<div class="row" style="gap:8px;height:28px;padding:0 8px;font-size:12.5px">${ic(icon, 'sm mu')}${name}<span class="grow"></span>${text}${end}</div>`).join('')}<div class="col" style="margin-left:22px">${CN_DEVBOX_ROUTES.map(([kind, , base]) => cnRouteRow(kind, '', { ...base, found: false })).join('')}</div><div class="row" style="gap:8px;height:28px;padding:0 8px;font-size:12.5px">${ic('server', 'sm mu')}proton<span class="grow"></span><span class="mu">Tailscale · 41 ms</span>${ic('chev-down', 'xs mu')}</div><div class="row" style="gap:8px;height:28px;padding:0 8px;font-size:12.5px">${ic('monitor', 'sm mu')}mini<span class="grow"></span><span style="color:var(--del)">Reconnecting…</span>${cnBtn('Retry')}</div></div></div>` }),
    },
    {
      key: 'D', name: 'In the command palette', from: 'Zed’s command palette; t3code lists forwarded ports in its palette',
      desc: 'Commands for each machine: “devbox1: Use Tailscale Only”, “devbox1: Use Routes in Order”, “Machines: Check Connections”. Each route’s command shows its round trip.',
      good: 'Fast from the keyboard; no new chrome.', cost: 'Not something you see: it answers “change it”, not “which route am I on”.',
      mock: () => cnPiece(`<div class="pop" style="position:relative;margin:16px auto;width:520px"><div class="row" style="height:36px;padding:0 12px;border-bottom:1px solid var(--bv)">devbox1 use<span style="width:1px;height:16px;background:var(--ac);margin-left:2px"></span></div>${[['devbox1: Use Routes in Order', 'now', true], ['devbox1: Use This Network Only', '3 ms'], ['devbox1: Use Tailscale Only', '24 ms'], ['devbox1: Use Relay Only', '96 ms'], ['devbox1: Use SSH Only', '31 ms']].map(([label, ms, hl]) => `<div class="row ${hl ? 'hl' : ''}" style="height:28px;padding:0 12px;font-size:12.5px;${hl ? 'background:var(--hov);' : ''}">${label}<span class="grow"></span><span style="color:var(--ph)">${ms}</span></div>`).join('')}</div>`, { w: 560 }),
    },
    {
      key: 'E', name: 'Only in Settings', from: 'today',
      desc: 'The mark stays as it is. Seeing and choosing routes happens in Settings › Machines only.',
      good: 'Nothing to build; the window stays as quiet as it is.', cost: 'Three clicks to learn why a thread is slow.',
      mock: () => cnPiece(`<div class="col" style="height:100%;background:var(--panel);padding:14px 12px;gap:7px"><span class="xs" style="color:var(--ph)">Machine</span><div class="row g15">${ic('server', 'sm mu')}devbox1${ic('wifi', 'xs mu')}</div><span class="sm mu trunc">~/projects/agentZ</span></div>`, { w: 320 }),
    },
  ],
});

// 10. More control ----------------------------------------------------------------------------------------
TOPICS.push({
  id: 'more', section: 'Elsewhere', title: 'Smaller controls that are missing',
  size: 'medium', type: 'multi', rec: 'AB',
  ask: 'What else the research found missing. Pick any.',
  now: 'Retry Now shows only while a machine is offline (<code>machines_page.rs</code>); connected, its routes are checked every 30 seconds and can’t be checked on demand. A network route this Mac has no token for fails with “this Mac isn’t paired with it”, in the log only. A machine’s error can’t be copied. A change of route is recorded only as a log line (“moving to Tailscale …”).',
  options: [
    {
      key: 'A', name: 'Check Now', from: 'herdr: `herdr machine status` (checks saved machines without prompting) and its click-to-retry badge',
      desc: 'A button on a machine’s routes (and Check All in Machines’ header) that tries every route now and updates the list, connected or not.',
      good: 'You see what’s available now, not as of 30 seconds ago.', cost: 'One more button.',
      mock: () => cnOne([cnRouteRow('lan', CN_M.devbox.lan, { inUse: true, ms: '3 ms' }), cnRouteRow('ts', CN_M.devbox.ts, { ms: '', end: '<span class="xs" style="color:var(--ph)">Checking…</span>' }), cnRouteRow('relay', CN_M.devbox.relay, { ms: '', end: '<span class="xs" style="color:var(--ph)">Checking…</span>' }), cnRouteRow('ssh', CN_M.devbox.ssh, { ms: '31 ms' })], { w: 720, foot: `<div class="row" style="padding:4px 8px">${cnBtn('Check Now', { icon: 'rotate', on: true })}</div>` }),
    },
    {
      key: 'B', name: 'Pair, on a route that isn’t', from: 't3code: “Pair directly” and “Sign-in refused … Pair this address again” (EnvironmentRoutesList.tsx)',
      desc: 'A route this Mac has no token for says Not paired, with Pair. Connected another way, it pairs with no code (the token is asked for over the live connection, as over SSH today); otherwise it asks for the machine’s code.',
      good: 'Turns a silent failure into one click.', cost: 'Only matters for a route in that state.',
      mock: () => cnOne([cnRouteRow('lan', CN_M.devbox.lan, { inUse: true, ms: '3 ms' }), cnRouteRow('relay', CN_M.devbox.relay, { state: 'unpaired', detail: 'This Mac has no token for it.', end: cnBtn('Pair', { icon: 'key' }) }), cnRouteRow('ssh', CN_M.devbox.ssh, { ms: '31 ms' })], { w: 720 }),
    },
    {
      key: 'C', name: 'Copy Details', from: 't3code: “Copy trace ID” in an environment’s menu; herdr’s diagnostic text',
      desc: 'Copies the machine’s routes as text: each one’s state, round trip, last error and when, and the app’s and server’s versions. For a bug report or an agent.',
      good: 'The whole picture in one paste.', cost: 'Rarely used.',
      mock: () => cnPiece(`<div style="padding:16px"><div class="pop" style="position:relative;padding:12px"><div class="row g2" style="margin-bottom:8px">${cnTag('Copied', 'ok', 'rgba(161,193,129,.14)')}${cnBtn('Copy Details', { icon: 'copy' })}</div><div class="mono-font xs" style="line-height:1.6;color:var(--mu);white-space:pre">devbox1 · agentZ 0.6.3 (app 0.6.3)
This network 192.168.1.40:7400       in use      3 ms
Tailscale    devbox1.tail4c2e.ts.net  no answer within 5 s, 12 s ago
Relay        t-3f9a2c41d07b.1lc.uz    not paired
SSH          root@devbox1             31 ms</div></div></div>`, { w: 560 }),
    },
    {
      key: 'D', name: 'A log of route changes', from: 'new',
      desc: 'A machine’s last 20 route changes, opened from its routes: “14:02 moved to Tailscale: This network didn’t answer within 3 seconds”.',
      good: 'Answers “why was it slow an hour ago”.', cost: 'More to keep and show.',
      mock: () => cnPiece(`<div style="padding:16px 20px"><div class="col" style="gap:8px"><span class="sm mu">Route changes · devbox1</span>${[['14:31', 'Moved to This network: it answers again (3 ms)'], ['14:02', 'Moved to Tailscale: This network didn’t answer within 3 seconds'], ['09:15', 'Connected over This network'], ['Yesterday 23:40', 'Disconnected: this Mac slept']].map(([time, text]) => `<div class="row sm"><span class="mono-font xs none" style="width:110px;color:var(--ph);white-space:nowrap">${time}</span><span>${text}</span></div>`).join('')}</div></div>`, { w: 560 }),
    },
    {
      key: 'E', name: 'Reconnect', from: 'herdr: its retry (machine_diagnostics.rs retry_machine), for a live connection too',
      desc: 'Today’s Retry Now, also while connected: closes the connection and connects again from the top of the order.',
      good: 'A manual kick when something feels stuck.', cost: 'Interrupts a working connection for a moment; Check Now covers most reasons to want it.',
      mock: () => cnPiece(cnPage([cnSection('Machines', [cnMachineRow('devbox', cnDevboxLine(), { buttons: cnIbtn('rotate', { on: true }) + cnIbtn('pencil') + cnIbtn('trash') + cnSwitch(true) })])], { w: 720, right: '' }) + cnTip('Reconnect', 'position:absolute;right:139px;top:132px'), { w: 720, h: 190 }),
    },
  ],
});
