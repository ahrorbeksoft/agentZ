// Account sync, part 3: This Mac's Settings › Sharing, where it becomes an exit for your other
// machines' agents, and what happens when you route through a machine whose exit is off.

const asSharingTop = (extra = []) => asSection('Network access', [
  naRow('This network', 'Listening on 192.168.1.20, port 7400, and announced over Bonjour.', asSwitch(true)),
  naRow('Tailscale', `<span class="row g15">${naDot('ok')}Signed in as dana@northwind.dev · this-mac.tail4c2e.ts.net</span>`, asSwitch(true)),
  naRow('Browsers', 'Let browsers at agent.1lc.uz connect on the routes above.', asSwitch(false)),
  ...extra,
]);
const asExitAddresses = '<span class="row g15" style="flex-wrap:wrap">On <span class="mono-font" style="font-size:11.5px">100.88.0.4:7401</span> (Tailscale) and <span class="mono-font" style="font-size:11.5px">192.168.1.20:7401</span> (this network)</span>';
const asUser = (machine, accounts, last) => naRow(`<span class="row g15">${ic('server', 'sm mu')}${machine}</span>`, `${accounts} · ${last}`, naBtn('Revoke', { ghost: true }), { pad: '9px 16px' });
const asSharingPage = (sections, { h = 700 } = {}) => naPiece(naPage('', sections), { h });

// 5. The exit in Sharing.
TOPICS.push({
  id: 'sharing-exit', section: 'Sharing', title: 'Agent HTTPS Exit in Settings › Sharing',
  size: 'wide', rec: 'A',
  ask: 'This Mac lets your other machines’ agents reach their vendors through its internet connection. Where’s the switch, what does it say about where it listens, and where do you see and revoke the machines that use it?',
  now: 'Settings › Sharing, per machine (picker at the top): This network, Tailscale and Browsers switches with where each listens; Pair a Device; “Who can connect” (Trust my Tailscale account); and the devices let in, each with Revoke.',
  nowImg: 'img/now-sharing.png',
  options: [
    {
      key: 'A', name: 'A switch under Network access, and the machines using it', from: 'Sharing’s switches and its devices list with Revoke (t3code’s Sharing & access)',
      desc: 'A fourth switch under Network access, “Agent HTTPS exit”, off by default. On, it says where it listens: the same addresses as This network and Tailscale (never every address), on its own port. With both of those off, it’s greyed (“Turn on This network or Tailscale first”). After Devices with access, “Your machines using this Mac”: each machine with the accounts synced to it or going through this exit, and when it last did, with Revoke, which stops syncing those accounts there, deletes their login on that machine, and closes the exit to it.',
      good: 'One list of everything that reaches through this Mac, next to the devices list you already know.', cost: 'Revoke is per machine; to stop one account, use that account’s card.',
      mock: () => asSharingPage([asSharingTop([naRow('Agent HTTPS exit', `Let my other machines’ agents reach Claude, Codex, Devin and Antigravity through this Mac. ${asExitAddresses}`, asSwitch(true))]), asSection('Your machines using this Mac', [asUser('proton', 'Claude Agent dana@northwind.dev (synced, exits here) · Antigravity Personal (exits here)', 'used 2m ago'), asUser('devbox1', 'Codex dana.k@gmail.com (synced)', 'synced 1h ago')])], { h: 720 }),
    },
    {
      key: 'B', name: 'Its own section, choosing where it listens', from: 'Sharing’s sections, with a listen choice of its own',
      desc: 'A section “Agent HTTPS exit” with the switch, a “Listen on” dropdown (Tailscale, This network, or both; only those switched on above), and the port. Under it, each account that uses it, with the machines it goes to and a Revoke for each.',
      good: 'You can keep the exit to Tailscale while apps also connect on this network.', cost: 'A second place deciding where this Mac listens; the list is longer (an account per machine).',
      mock: () => asSharingPage([asSharingTop(), asSection('Agent HTTPS exit', [naRow('Let my other machines’ agents exit here', 'Claude, Codex, Devin and Antigravity requests only.', asSwitch(true)), naRow('Listen on', '<span class="mono-font" style="font-size:11.5px">100.88.0.4:7401</span>', naDd('Tailscale')), naRow(`<span class="row g15">${asAvatar('d', 28, 18)}Claude Agent · dana@northwind.dev</span>`, 'Synced to proton, exits here · used 2m ago', naBtn('Revoke', { ghost: true }), { pad: '9px 16px' }), naRow(`<span class="row g15">${asAvatar('P', 260, 18)}Antigravity · Personal on proton</span>`, 'Exits here · used 5m ago', naBtn('Revoke', { ghost: true }), { pad: '9px 16px' }), naRow(`<span class="row g15">${asAvatar('d', 200, 18)}Codex · dana.k@gmail.com</span>`, 'Synced to devbox1 · 1h ago', naBtn('Revoke', { ghost: true }), { pad: '9px 16px' })])], { h: 760 }),
    },
    {
      key: 'C', name: 'Only the switch here; the rest on the machines’ rows', from: 'Settings › Machines rows (machines_page.rs)',
      desc: 'Sharing has just the switch and where it listens. Who uses it shows on Settings › Machines: proton’s row says “Uses This Mac’s exit · 2 accounts synced”, and its ⋯ has Stop Using This Mac.',
      good: 'Sharing stays short.', cost: 'Seeing what reaches through this Mac means reading every machine’s row.',
      mock: () => asSharingPage([asSharingTop(), asSection('Agent HTTPS exit', [naRow('Let my other machines’ agents exit here', `Claude, Codex, Devin and Antigravity requests only. ${asExitAddresses}`, asSwitch(true))], { note: 'Machines using it are listed in Settings › Machines.' })], { h: 520 }),
    },
  ],
});

// 6. Routing through a machine whose exit is off.
const asCardWithSwitch = (note, { on = false, dim = false } = {}) => asCardDialog(asCard('claude', { tags: asTag('Default', 'ac'), limits: false, rows: [`<div style="padding:4px 0">${asTargetRows({ route: on ? ['proton'] : [], note })}</div>`] }));
TOPICS.push({
  id: 'exit-off', section: 'Sharing', title: 'Routing through a machine whose exit is off',
  size: 'wide', rec: 'B',
  ask: 'You turn on “Route AI traffic through This Mac” for proton (topic 1), or pick This Mac as an account’s Network exit (topic 4), but This Mac’s Agent HTTPS exit (topic 5) is still off. What happens?',
  now: 'Nothing like it today. Confirmations agentZ asks for (Remove Account…, Use Reset) are small dialogs over the page.',
  options: [
    {
      key: 'A', name: 'It turns the exit on', from: 'new',
      desc: 'Turning the route on also turns This Mac’s exit on, and says so under the switch: “Turned on Agent HTTPS exit in This Mac’s Sharing.” Turning the exit off later in Sharing names the accounts that lose it.',
      good: 'One click does what you asked.', cost: 'A listener on your network turns on as a side effect.',
      mock: () => asDim(asAgentPage('claude', ''), asCardWithSwitch(`<div class="row g15 xs" style="color:var(--ac)">${ic('check', 'xs')}Turned on Agent HTTPS exit in This Mac’s Sharing.</div>`, { on: true }), { h: 420 }),
    },
    {
      key: 'B', name: 'It asks first', from: 'agentZ’s confirmations (Remove Account…, Use Reset)',
      desc: 'A small dialog: “Turn on Agent HTTPS exit on This Mac? Your machines’ agents can then reach Claude, Codex, Devin and Antigravity through this Mac, over Tailscale and this network. Only machines you pick can use it.” Cancel leaves the route off; Turn On does both.',
      good: 'You see that a listener turns on, and can say no.', cost: 'One more click the first time.',
      mock: () => asDim(asAgentPage('claude', ''), naDialog('Turn on Agent HTTPS exit on This Mac?', '<span class="sm mu" style="line-height:1.5">Your machines’ agents can then reach Claude, Codex, Devin and Antigravity through this Mac’s internet connection, over Tailscale and this network. Only machines you pick can use it, and only for those vendors.</span>', { buttons: `${naBtn('Cancel')}${naBtn('Turn On', { primary: true })}`, w: 440 }), { h: 420 }),
    },
    {
      key: 'C', name: 'Not offered until it’s on', from: 'Sharing’s greyed rows (“Turn on This network or Tailscale first”)',
      desc: 'The switch is greyed with “Turn on Agent HTTPS exit in This Mac’s Sharing first”, a link that opens it. In topic 4’s dropdown, This Mac is greyed with “Exit off”.',
      good: 'Nothing turns on behind your back.', cost: 'A detour to Sharing and back.',
      mock: () => asDim(asAgentPage('claude', ''), asCardWithSwitch(`<div class="row g15 xs" style="color:var(--ph)">${ic('lock', 'xs')}Turn on Agent HTTPS exit in <span style="color:var(--ac)">This Mac’s Sharing</span> first.</div>`), { h: 420 }),
    },
  ],
});
