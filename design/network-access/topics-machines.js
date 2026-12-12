// Network access, part 1: machines found on this network, machines reached over Tailscale,
// how one is let in, and how the route shows.

const naMachines = (rows, extra = []) => naPage('Machines', [naSection('Machines', rows, { right: naMachinesHeader() }), ...extra]);
const naMac = () => naMachineRow('mac', `${naRoute('local', '', { label: 'Local' })} · Connected`);

// 1. A machine reached several ways.
TOPICS.push({
  id: 'routes', section: 'Machines', title: 'A machine reached several ways',
  size: 'wide', rec: 'A',
  ask: 'devbox1 is on this network, on your tailnet and over SSH. How does its row show that, and which one is used?',
  now: 'One way per machine: This Mac over its socket, others over SSH (<code>machines_page.rs</code> <code>render_machine_row</code>: “SSH devbox1 · Connected”). Every byte to devbox1 goes through ssh and the proxy, even when it sits on the same desk.',
  nowImg: 'img/now-machines.png',
  issues: ['At home, SSH is the slowest way to a machine on the same network.', 'Away from home, a machine reachable only over Tailscale must be set up as SSH by hand.'],
  options: [
    {
      key: 'A', name: 'The route in use in the line, the rest on hover', from: 't3code’s environment routes (remote-access.md, “Reach one machine several ways”)',
      desc: 'The line names the route it’s connected over and its round trip: “This network · 192.168.1.40 · 3 ms · Connected”. agentZ tries This network first, then Tailscale, then SSH, and moves back up by itself when a better one answers (you come home). Hovering the line lists every route with whether it answers.',
      good: 'One line, as today; nothing to set up.', cost: 'The order is fixed.',
      mock: () => naPiece(naMachines([naMac(), naMachineRow('devbox', `${naRoute('lan', '192.168.1.40', { ms: '3 ms' })} · Connected`, { after: naTip(`<div class="col" style="gap:5px">${naRoute('lan', '192.168.1.40', { ms: '3 ms' })}<span style="color:var(--mu)">${naRoute('ts', 'devbox1.tail4c2e.ts.net', { ms: '24 ms' })}</span><span style="color:var(--mu)">${naRoute('ssh', 'devbox1', { ms: '31 ms' })}</span></div>`, 'top:214px;left:108px') }), naMachineRow('proton', `${naRoute('ts', 'proton.tail4c2e.ts.net', { ms: '41 ms' })} · Connected`)]), { h: 330 }),
    },
    {
      key: 'B', name: 'A chip per route', from: 'new',
      desc: 'Under the name, a chip for each route the machine has (This network, Tailscale, SSH), the one in use filled, one that doesn’t answer struck through. Clicking a chip pins that route until you click it again.',
      good: 'Every route visible at once; you can force one.', cost: 'Busier rows.',
      mock: () => {
        const chip = (kind, state) => `<span class="row g1 xs" style="padding:1px 7px;border-radius:9px;${state === 'on' ? 'background:rgba(116,173,232,.18);color:var(--ac)' : state === 'off' ? 'border:1px solid var(--bv);color:var(--ph);text-decoration:line-through' : 'border:1px solid var(--b);color:var(--mu)'}">${ic(NA_ROUTE_ICON[kind], 'xs')}${NA_ROUTE_NAME[kind]}</span>`;
        return naPiece(naMachines([naMac(), naMachineRow('devbox', `<span class="row g1">${chip('lan', 'on')}${chip('ts')}${chip('ssh')}</span><span>3 ms · Connected</span>`), naMachineRow('proton', `<span class="row g1">${chip('lan', 'off')}${chip('ts', 'on')}${chip('ssh')}</span><span>41 ms · Connected</span>`)]), { h: 330 });
      },
    },
    {
      key: 'C', name: 'Routes in the machine’s dialog, in your order', from: 't3code’s Add route and route order (Settings › Environments)',
      desc: 'The row shows the route in use as A does. Edit… opens the machine’s dialog with its routes listed in the order they’re tried, each with a switch and a grip to reorder; agentZ adds the ones it finds, Add Route adds an address by hand.',
      good: 'Full control, e.g. Tailscale before a flaky Wi-Fi.', cost: 'A second place to look; most people never reorder.',
      mock: () => naOverWindow(naDialog('devbox1', `<div class="col" style="gap:6px"><span class="sm mu">Routes, tried in this order</span>${[['lan', '192.168.1.40', '3 ms'], ['ts', 'devbox1.tail4c2e.ts.net', '24 ms'], ['ssh', 'devbox1', '31 ms']].map(([kind, where, ms], index) => `<div class="row g2" style="height:32px;padding:0 8px;border:1px solid var(--b);border-radius:6px;background:var(--ed)">${ic('grip', 'xs mu')}${ic(NA_ROUTE_ICON[kind], 'sm mu')}<span>${NA_ROUTE_NAME[kind]}</span><span class="mono-font grow" style="font-size:11.5px;color:var(--ph)">${where}</span><span class="xs mu">${index === 0 ? 'In use · ' : ''}${ms}</span>${naSwitch(true)}</div>`).join('')}<span class="row g1 sm" style="color:var(--ac);margin-top:4px">${ic('plus', 'xs')}Add Route</span></div>`, { buttons: `${naBtn('Cancel')}${naBtn('Save', { primary: true })}`, w: 500 }), { h: 420 }),
    },
    {
      key: 'D', name: 'One route per machine, as today', from: 'Today’s rows',
      desc: 'Each machine keeps the single way it was added: one found on this network is a “This network” machine, one on the tailnet a Tailscale machine, SSH stays SSH. To move devbox1 from SSH to this network you remove it and add it again.',
      good: 'Simplest to build and to read.', cost: 'Nothing is automatic: a laptop that leaves home loses its machines.',
      mock: () => naPiece(naMachines([naMac(), naMachineRow('devbox', `${naRoute('lan', '192.168.1.40')} · Connected`), naMachineRow('proton', `${naRoute('ts', 'proton.tail4c2e.ts.net')} · Connected`)]), { h: 300 }),
    },
  ],
});

// 2. Machines found on this network or the tailnet.
const naFoundRow = (machine, kind, detail, button = naBtn('Add', { icon: 'plus' })) => naMachineRow(machine, `${naRoute(kind, kind === 'lan' ? NA_MACHINES[machine].lan : NA_MACHINES[machine].ts)} · ${detail}`, { buttons: button });
TOPICS.push({
  id: 'found', section: 'Machines', title: 'Servers found nearby and on the tailnet',
  size: 'wide', rec: 'A',
  ask: 'studio, a Mac mini at home, runs agentZ. It’s found on this network by itself (Bonjour, no Tailscale), and on your tailnet when you’re away. Where does it show before it’s added?',
  now: 'Nothing is found: every other machine is added by hand with its SSH address (Add Machine, <code>machine_modal.rs</code>).',
  nowImg: 'img/now-add-machine.png',
  options: [
    {
      key: 'A', name: 'A Found section under Machines', from: 't3code’s LAN and Tailscale discovery, new layout',
      desc: 'Under the machines, “Found” lists every agentZ server agentZ sees that isn’t added: on this network (Bonjour, <code>_agentz._tcp</code>) and on your tailnet (peers from <code>tailscale status</code> that answer as agentZ). Each says where and its version, with Add, which pairs (topic 3). A machine already added never shows here; its new routes join its row (topic 1).',
      good: 'Seen where machines are managed; no interruptions.', cost: 'Only seen when you open Settings.',
      mock: () => naPiece(naMachines([naMac(), naMachineRow('devbox', `${naRoute('lan', '192.168.1.40', { ms: '3 ms' })} · Connected`)], [naSection(`Found ${naTag('2')}`, [naFoundRow('studio', 'lan', 'agentZ 0.5.0'), naFoundRow('proton', 'ts', 'agentZ 0.5.0')], { note: 'Servers on this network, and on your tailnet when Tailscale runs on this Mac.' })]), { h: 470 }),
    },
    {
      key: 'B', name: 'At the top of Add Machine', from: 'new',
      desc: 'Add Machine opens on what was found, each a row to click, and the SSH address under them for anything else. The Machines page itself shows nothing new.',
      good: 'Adding stays one flow.', cost: 'You have to think of opening Add Machine.',
      mock: () => naOverWindow(naDialog('Add Machine', `<div class="col" style="gap:6px"><span class="sm mu">Found</span>${[['studio', 'lan'], ['proton', 'ts']].map(([machine, kind], index) => `<div class="row g2" style="height:40px;padding:0 10px;border:1px solid ${index === 0 ? 'var(--bf)' : 'var(--b)'};border-radius:6px;background:${index === 0 ? 'var(--hov)' : 'var(--ed)'}">${ic(NA_MACHINES[machine].icon, 'sm mu')}<span>${NA_MACHINES[machine].name}</span><span class="grow sm mu">${naRoute(kind, kind === 'lan' ? NA_MACHINES[machine].lan : NA_MACHINES[machine].ts)}</span><span class="xs mu">0.5.0</span></div>`).join('')}</div><div class="col" style="gap:6px"><span class="sm mu">Or over SSH</span>${naField('', { placeholder: 'user@host or an SSH alias' })}</div>`, { buttons: `${naBtn('Cancel')}${naBtn('Add', { primary: true })}`, w: 480 }), { h: 440 }),
    },
    {
      key: 'C', name: 'A, and a notice when one appears', from: 'new',
      desc: 'A’s section, plus once per machine, the first time it’s seen, a notice in the window’s corner: “studio runs agentZ on this network” with Add and Not Now. Not Now hides it until it’s found again after a restart of the app.',
      good: 'You learn about it without opening Settings.', cost: 'A notice you didn’t ask for.',
      mock: () => naPiece(`${naAppInside({ machines: ['all'], w: 760, h: 380 })}<div class="pop" style="right:16px;bottom:16px;width:300px;padding:12px 14px;display:flex;flex-direction:column;gap:10px"><span class="row g2">${ic('monitor', 'sm mu')}<span class="grow"><b style="font-weight:500">studio</b> runs agentZ on this network</span>${ic('x', 'xs mu')}</span><span class="row g2" style="justify-content:flex-end">${naBtn('Not Now')}${naBtn('Add', { primary: true })}</span></div>`, { w: 760, h: 380 }),
    },
    {
      key: 'D', name: 'Added by itself, switched off', from: 'new',
      desc: 'Every server found joins the list with its switch off and a dot: “New · on this network”. Switching it on pairs and connects. Remove… hides it for good.',
      good: 'Nothing to add; the list is everything you have.', cost: 'Other people’s servers on a shared network show up too.',
      mock: () => naPiece(naMachines([naMac(), naMachineRow('devbox', `${naRoute('lan', '192.168.1.40', { ms: '3 ms' })} · Connected`), naMachineRow('studio', `<span class="row g1" style="color:var(--ac)">${naDot('ac')}New</span> · ${naRoute('lan', '192.168.1.52')}`, { buttons: `${naSwitch(false)}${naIbtn('trash')}`, dim: false })]), { h: 340 }),
    },
  ],
});

// 3. Letting a device in.
TOPICS.push({
  id: 'pairing', section: 'Machines', title: 'Letting an app or browser in',
  size: 'wide', type: 'multi', rec: ['A', 'B', 'C', 'D'],
  ask: 'A server that listens on the network must know who’s allowed. Which ways should there be? (Pick any.)',
  now: 'Only this Mac’s own user reaches the server (its socket is the user’s), and SSH lets in whoever SSH lets in. Nothing else listens.',
  options: [
    {
      key: 'A', name: 'Over SSH, already trusted', from: 'new (Zed and herdr trust SSH)',
      desc: 'A machine you already have over SSH hands this app a key through SSH, so its network and Tailscale routes connect with no code. Nothing to see: devbox1 just starts using the faster route.',
      good: 'Your existing machines need no pairing at all.', cost: 'Only for machines with SSH.',
      mock: () => naPiece(naMachines([naMac(), naMachineRow('devbox', `${naRoute('lan', '192.168.1.40', { ms: '3 ms' })} · Connected <span class="xs" style="color:var(--ph)">(key from SSH)</span>`)]), { h: 240 }),
    },
    {
      key: 'B', name: 'A code to compare', from: 't3code’s “Require approval for new devices”, Bluetooth-style',
      desc: 'Adding studio shows a 6-digit code here, and studio shows “MacBook Pro wants to connect · 482 913 · Allow / Deny” in its app if it’s open, or in every other app already connected to it, as a notice. A server with no app open prints it with <code>agentz-server pair</code>.',
      good: 'Works for any device; nothing to type.', cost: 'Someone must be at an app already connected, or at a shell.',
      mock: () => naPiece(`<div class="row" style="gap:16px;padding:16px;align-items:flex-start">${naDialog('Connect to studio', `<div class="col" style="gap:10px;align-items:center;padding:6px 0"><span class="mono-font" style="font-size:26px;letter-spacing:4px;color:var(--t)">482 913</span><span class="sm mu" style="text-align:center">Allow it on studio, or on an app already connected to studio. Check the code matches.</span><span class="row g15 sm mu"><span class="spin"></span>Waiting…</span></div>`, { buttons: naBtn('Cancel'), w: 330 })}<div class="pop" style="position:relative;width:330px;padding:12px 14px;display:flex;flex-direction:column;gap:10px"><span class="xs mu">On studio, or any app connected to it</span><span class="row g2">${ic('laptop', 'sm mu')}<span class="grow"><b style="font-weight:500">MacBook Pro</b> wants to connect to studio</span></span><span class="mono-font" style="font-size:18px;letter-spacing:3px">482 913</span><span class="row g2" style="justify-content:flex-end">${naBtn('Deny')}${naBtn('Allow', { primary: true })}</span></div></div>`, { w: 720, h: 230 }),
    },
    {
      key: 'C', name: 'Your own tailnet is trusted', from: 'new (Tailscale’s identity, its WhoIs)',
      desc: 'Over Tailscale the server asks Tailscale who’s connecting. If it’s the same Tailscale user as the server’s machine, it’s let in with no code; anyone else shared into your tailnet still pairs. A switch in Sharing (topic 4), on by default.',
      good: 'Your devices anywhere connect with no step at all.', cost: 'Anyone signed in to your Tailscale account gets in.',
      mock: () => naPiece(naPage('', [naSection('Who can connect', [naRow('Trust my Tailscale account', 'Devices signed in to Tailscale as <b style="font-weight:500;color:var(--t)">dana@northwind.dev</b> connect without a code.', naSwitch(true)), naRow('Others', 'Anyone else on this network or shared into the tailnet pairs with a code.', '')])]), { h: 200 }),
    },
    {
      key: 'D', name: 'A link or QR code', from: 't3code’s pairing link (t3 pair)',
      desc: 'Sharing (topic 4) has Pair a Device: a link with a secret good for 10 minutes and once, as a QR code for a phone. Opening it in a browser (it opens agent.1lc.uz) or another agentZ lets that device in. <code>agentz-server pair</code> prints the same in a terminal, with a code to type instead (topic 9).',
      good: 'The way to get a phone or a borrowed laptop in.', cost: 'A link is a password while it lasts.',
      mock: () => naOverWindow(naDialog('Pair a Device', `<div class="row" style="gap:16px;align-items:center">${naQr(120)}<div class="col" style="gap:8px;min-width:0"><span class="sm mu">Scan it, or open the link on the device. It works once, for 10 minutes.</span><span class="mono-font" style="font-size:11.5px;color:var(--t);overflow-wrap:anywhere">https://agent.1lc.uz/pair#devbox1.tail4c2e.ts.net/7Qd2…Xw</span><span class="row g2">${naBtn('Copy Link', { icon: 'copy' })}</span></div></div>`, { buttons: naBtn('Done', { primary: true }), w: 480 }), { h: 400 }),
    },
    {
      key: 'E', name: 'Anyone on this network', from: 'new',
      desc: 'A switch that lets every device on this network in with no code, for a home network you trust.',
      good: 'Zero steps at home.', cost: 'Any guest on your Wi-Fi can run your agents. Not recommended.',
      mock: () => naPiece(naPage('', [naSection('Who can connect', [naRow('Anyone on this network', '<span style="color:var(--warn)">Any device on this Wi-Fi can open threads and run commands here.</span>', naSwitch(false))])]), { h: 140 }),
    },
  ],
});

// 4. A machine's sharing settings.
const naDevices = () => naSection('Devices with access', [
  ['laptop', 'MacBook Pro', 'App · This network · now'],
  ['globe', 'Safari on iPhone', 'Browser · Tailscale · 2h ago'],
  ['globe', 'Chrome on ThinkPad', 'Browser · This network · 3d ago'],
].map(([icon, name, line]) => naRow(`<span class="row g15">${ic(icon, 'sm mu')}${name}</span>`, line, naBtn('Revoke', { ghost: true }), { pad: '9px 16px' })));
const naSharingRows = () => [
  naRow('This network', 'Listen on 192.168.1.40 and announce over Bonjour, so apps here find it.', naSwitch(true)),
  naRow('Tailscale', 'Listen on devbox1.tail4c2e.ts.net. Tailscale runs here as dana@northwind.dev.', naSwitch(true)),
  naRow('Browsers', 'Let browsers at agent.1lc.uz connect on the routes above (topic 8).', naSwitch(true)),
];
TOPICS.push({
  id: 'sharing', section: 'Machines', title: 'Where a machine’s network access is set',
  size: 'wide', rec: 'B',
  ask: 'Each server decides whether it listens on this network, on Tailscale, and for browsers, and keeps the devices it let in. Where do you set that, for This Mac and for devbox1?',
  now: 'There’s nothing to set: the server listens only on its socket.',
  nowImg: 'img/now-machines.png',
  options: [
    {
      key: 'A', name: 'Under each machine’s row', from: 'new',
      desc: 'Each row on Machines opens (a chevron) to its switches and its devices, so This Mac’s and devbox1’s are set in the same place they’re listed.',
      good: 'Everything about a machine in one spot.', cost: 'The Machines page grows long.',
      mock: () => naPiece(naMachines([naMac(), `${naMachineRow('devbox', `${naRoute('lan', '192.168.1.40', { ms: '3 ms' })} · Connected`, { buttons: `${naSwitch(true)}${naIbtn('pencil')}${naIbtn('chev-up')}` })}<div class="col" style="gap:14px;padding:4px 16px 16px 60px">${naSection('Network access', naSharingRows())}${naDevices()}</div>`]), { h: 700 }),
    },
    {
      key: 'B', name: 'A Sharing page, per machine', from: 't3code’s Settings › Sharing & access, with Settings’ machine picker',
      desc: 'A Sharing page in Settings, beside Machines, with the machine picker at its top as Skills and Storage have: the switches, Pair a Device, who can connect (topic 3), and the devices let in with Revoke.',
      good: 'As t3code; Machines stays a list.', cost: 'One more page.',
      mock: () => naPiece(naPage('Sharing', [naSection('Network access', naSharingRows()), naSection('Who can connect', [naRow('Trust my Tailscale account', 'Devices signed in as dana@northwind.dev connect without a code.', naSwitch(true))], { right: naBtn('Pair a Device…', { icon: 'qr', ghost: true }) }), naDevices()], { right: naDd('devbox1', { icon: ic('server', 'sm mu') }) }), { h: 700 }),
    },
    {
      key: 'C', name: 'One choice, “Reachable from”', from: 'new',
      desc: 'One dropdown per machine: Only this machine, This network, or This network and Tailscale, with Browsers as a switch under it, then the devices. Where the switches go: in Sharing (B).',
      good: 'One decision instead of three switches.', cost: 'No Tailscale without this network.',
      mock: () => naPiece(naPage('Sharing', [naSection('Network access', [naRow('Reachable from', 'Who can reach devbox1’s server.', naDd('This network and Tailscale')), naRow('Browsers', 'Serve agentZ to browsers too.', naSwitch(true))]), naDevices()], { right: naDd('devbox1', { icon: ic('server', 'sm mu') }) }), { h: 520 }),
    },
  ],
});

// 5. Where the route shows outside Settings.
TOPICS.push({
  id: 'route-status', section: 'Machines', title: 'Seeing how you’re connected',
  size: 'medium', rec: 'B',
  ask: 'Outside Settings, do you see whether devbox1 is on this network, on Tailscale or over SSH?',
  now: 'Machines show as their icons in the project switcher and New Thread’s machine picker, named in tooltips; an offline one is dimmed. The title bar shows only an outdated server.',
  options: [
    {
      key: 'A', name: 'Only in Settings', from: 'Today',
      desc: 'Routes show only on the Machines page (topic 1).',
      good: 'Nothing new in the window.', cost: 'A slow thread doesn’t tell you it’s on SSH.',
      mock: () => frame(`<div style="padding:16px" class="sm mu">Nothing changes outside Settings.</div>`, { w: 300, h: 90 }),
    },
    {
      key: 'B', name: 'In the machine’s tooltip', from: 'project_switcher’s machine icons',
      desc: 'The tooltip of a machine’s icon, wherever it shows, adds the route: “devbox1 · This network, 3 ms”.',
      good: 'There when you wonder, invisible otherwise.', cost: 'Needs a hover.',
      mock: () => frame(`<div style="padding:18px 16px;position:relative;height:100%"><span class="row g15" style="height:26px;padding:0 8px;border:1px solid var(--b);border-radius:6px;width:max-content">${ic('folder', 'xs mu')}agentZ ${ic('laptop', 'xs mu')}${ic('server', 'xs')}${ic('chev-down', 'xs mu')}</span>${naTip(`devbox1 · ${naRoute('lan', '', { ms: '3 ms' })}`, 'top:50px;left:70px')}</div>`, { w: 300, h: 110 }),
    },
    {
      key: 'C', name: 'A route mark beside the name', from: 'new',
      desc: 'In New Thread’s machine picker and the thread’s header, a small mark after the machine’s name: Wi-Fi for this network, the network mark for Tailscale, a terminal for SSH.',
      good: 'Seen without hovering.', cost: 'More marks in tight places.',
      mock: () => frame(`<div class="col" style="padding:8px"><div class="menu" style="position:relative;min-width:0">${[['laptop', 'This Mac', 'laptop'], ['server', 'devbox1', 'wifi'], ['server', 'proton', 'network']].map(([icon, name, mark], index) => `<div class="it ${index === 1 ? 'hl' : ''}">${ic(icon, 'sm')}<span class="grow">${name}</span>${index ? ic(mark, 'xs mu') : ''}</div>`).join('')}</div></div>`, { w: 260, h: 110 }),
    },
    {
      key: 'D', name: 'A word when it changes', from: 't3code switches routes; new notice',
      desc: 'B, and a short notice when a machine changes route: “devbox1 is now on Tailscale” as you leave home, “devbox1 is back on this network” as you return.',
      good: 'Explains a sudden slowdown.', cost: 'Notices each time you come and go.',
      mock: () => frame(`<div class="toast" style="position:absolute;left:12px;right:12px;bottom:12px;padding:10px 12px;display:flex;gap:8px;align-items:center;background:var(--panel);border:1px solid var(--b);border-radius:8px">${ic('network', 'sm mu')}<span class="grow sm">devbox1 is now on Tailscale</span>${ic('x', 'xs mu')}</div>`, { w: 300, h: 80 }),
    },
  ],
});

// 6. Tailscale.
TOPICS.push({
  id: 'tailscale', section: 'Tailscale', title: 'Using Tailscale',
  size: 'wide', rec: 'A',
  ask: 'Machines that aren’t on this network are reached over Tailscale. How much does agentZ do with it?',
  now: 'agentZ knows nothing of Tailscale; a tailnet machine works only as an SSH address you type.',
  options: [
    {
      key: 'A', name: 'Use the Tailscale already running', from: 't3code’s Tailscale routes and Tailscale HTTPS',
      desc: 'Where Tailscale runs, the server listens on its tailnet address and agentZ finds tailnet peers with <code>tailscale status --json</code>. For browsers it turns on <code>tailscale serve</code> (HTTPS with a real certificate at devbox1.tail4c2e.ts.net, which agent.1lc.uz can connect to) when you switch Browsers on, and off when you switch them off. Where Tailscale isn’t installed or signed in, Sharing says so with a link to install it.',
      good: 'Nothing to configure; browsers get real HTTPS.', cost: 'Needs MagicDNS and HTTPS certificates on in the tailnet’s admin (agentZ says so if they’re off).',
      mock: () => naPiece(naPage('Sharing', [naSection('Network access', [naRow('This network', 'Listen on 192.168.1.40 and announce over Bonjour.', naSwitch(true)), naRow('Tailscale', `<span class="row g15">${naDot('ok')}Signed in as dana@northwind.dev · devbox1.tail4c2e.ts.net</span>`, naSwitch(true)), naRow('Browsers', `<span class="row g15">${ic('lock', 'xs')}https://devbox1.tail4c2e.ts.net, served by <code>tailscale serve</code></span>`, naSwitch(true))])], { right: naDd('devbox1', { icon: ic('server', 'sm mu') }) }), { h: 330 }),
    },
    {
      key: 'B', name: 'Tailnet addresses only, no serve', from: 'new',
      desc: 'As A for apps, but agentZ never runs <code>tailscale serve</code>: browsers use http://100.101.7.12:7400 (Tailscale encrypts it anyway, but the browser calls it Not secure).',
      good: 'agentZ never changes Tailscale’s settings.', cost: 'Browsers show Not secure, and some features need a secure page (topic 9).',
      mock: () => naPiece(naPage('', [naSection('Network access', [naRow('Tailscale', `<span class="row g15">${naDot('ok')}100.101.7.12 · devbox1.tail4c2e.ts.net</span>`, naSwitch(true)), naRow('Browsers', 'http://100.101.7.12:7400', naSwitch(true))])]), { h: 200 }),
    },
    {
      key: 'C', name: 'Not found, asked', from: 'new',
      desc: 'agentZ doesn’t look for tailnet peers; you add a tailnet machine with Add Machine › Tailscale and its name. Sharing’s Tailscale switch still makes the server listen there.',
      good: 'Predictable; nothing runs <code>tailscale</code> in the background.', cost: 'One more manual step per machine.',
      mock: () => naOverWindow(naDialog('Add Machine', `<div class="row g1">${['SSH', 'Tailscale'].map((label, index) => `<span class="btn sm ${index ? '' : 'ghost'}" style="${index ? 'background:var(--sel)' : ''}">${label}</span>`).join('')}</div>${naField('proton', { focus: true })}<span class="sm mu">The machine’s name on your tailnet.</span>`, { buttons: `${naBtn('Cancel')}${naBtn('Add', { primary: true })}`, w: 420 }), { h: 380 }),
    },
  ],
});
