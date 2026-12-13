// MCP sign-in, part 4: your other machines. Who holds the sign-in, how proton's agents use it,
// what each machine's rows say, and how it fits Shared and the accounts menu.

const maMac = (sub, o) => asBox('laptop', 'This Mac', sub, { w: 200, ...o });
const maProton = (sub, o) => asBox('server', 'proton', sub, { w: 200, ...o });

// 9. Other machines.
TOPICS.push({
  id: 'machines', section: 'Your other machines', title: 'How proton and devbox1 use linear’s sign-in',
  size: 'wide', rec: 'B',
  ask: 'You authenticated linear on This Mac. proton (a VPS) and devbox1 have linear too, through Shared or their own list. How do their agents get a signed-in linear? Why not just put the token in Shared: Shared is pushed to each machine as it’s written, so every machine would hold the refresh token and renew it by itself. OAuth 2.1 servers rotate refresh tokens: the first machine to renew gets a new one and the old one stops working, so every other machine is signed out at its next renewal, and many servers that see an old refresh token reused revoke the whole grant, signing This Mac out too. The same reason account sync sends Codex’s <code>auth.json</code> with <code>"refresh_token": ""</code>.',
  now: 'Account sync (December 13): a login’s source machine alone renews it; other machines get copies without the refresh token, pushed by the app while it’s open, or pulled over the source’s network listener (TLS, its key pinned) when it’s closed, and ask the source for a renewal before the copy ends. The Agent HTTPS exit is a CONNECT tunnel through another machine, so traffic leaves from its address, TLS end to end.',
  options: [
    {
      key: 'A', name: 'Each machine signs in on its own', from: 'Zed and t3code (each install signs in by itself)',
      desc: 'Authenticate on each machine’s page. Each keeps its own sign-in and renews it; its proxy uses its own.',
      good: 'No copying, no waiting on another machine; each works with This Mac asleep.', cost: 'A browser step per machine per server (devbox1, proton, studio…); you said once.',
      mock: () => maDiagram(maFlow(maMac('signed in, renews', { accent: true }), asArrow('', { w: 40 }), maMcp('', { w: 150 }), asArrow('', { back: true, w: 40 }), maProton('signed in again, renews', { accent: true }), asBox('server', 'devbox1', 'signed in again', { w: 170, accent: true })), { h: 180, caption: 'Three sign-ins for one server.' }),
    },
    {
      key: 'B', name: 'This Mac owns it; others get access tokens', from: 'account sync (Codex’s auth.json without its refresh token; pushes and pulls)',
      desc: 'The machine you authenticated on owns the sign-in and alone renews it. Every other machine gets the access token only (never the refresh token), pushed while the app is open and pulled over This Mac’s network listener when it isn’t, as synced logins are; before it ends, or on a 401, a machine asks This Mac for a fresh one. Each machine’s own proxy (topic 9) adds it, so proton’s agents talk to linear straight from proton.',
      good: 'One sign-in; nothing but short-lived tokens leaves This Mac; MCP traffic goes direct at each machine’s speed; proton keeps working while This Mac naps, until the token it holds ends (often an hour).', cost: 'With This Mac off for longer, proton’s linear stops until it’s back (the row says so); the pull needs This Mac’s network access on, or the app open.',
      mock: () => maDiagram(`${maFlow(maMac(`owns the sign-in<br>${maKey('refresh token stays here', 'ok')}`, { accent: true }), asArrow('access token only, renewed on ask', { w: 220 }), maProton(`${maKey('access token')}<br>its own proxy`), asArrow('direct', { w: 80 }), maMcp('', { w: 140 }))}`, { h: 190, caption: 'Account sync’s shape: the source renews, the others get what they need for an hour.' }),
    },
    {
      key: 'C', name: 'proton’s agents go through This Mac', from: 'the Agent HTTPS exit’s shape (a machine’s traffic through another), at the MCP level',
      desc: 'proton’s proxy sends linear’s requests to This Mac’s server over the paired link (TLS, pinned key), and This Mac adds the token and calls linear. The token never leaves This Mac.',
      good: 'Nothing secret ever leaves This Mac; linear sees one address.', cost: 'Every MCP call from proton crosses to your Mac and back; with This Mac asleep or offline, proton’s linear stops at once; This Mac carries proton’s MCP traffic.',
      mock: () => maDiagram(maFlow(maProton('proxy forwards everything'), asArrow('every call, over the paired link', { w: 200 }), maMac(`adds the token<br>${maKey('nothing leaves', 'ok')}`, { accent: true }), asArrow('', { w: 60 }), maMcp('', { w: 150 })), { h: 180, caption: '<span class="warnc">This Mac asleep: proton’s linear stops on the next call.</span>' }),
    },
    {
      key: 'D', name: 'B, with an optional route through This Mac', from: 'B with the Agent HTTPS exit (a CONNECT tunnel, as you suggested: “use that http proxy again”)',
      desc: 'As B, and a server’s row on proton offers “Route through This Mac”: proton’s proxy then reaches linear through This Mac’s Agent HTTPS exit (the CONNECT tunnel it already has, TLS end to end from proton’s proxy to linear), for servers that only allow your home address. The token is still B’s access token; the exit only carries bytes.',
      good: 'B’s resilience, plus your home address where a server insists on it, with no new kind of tunnel.', cost: 'The exit’s host list must take the MCP server’s host, which it limits to agents’ vendors today; one more switch.',
      mock: () => maDiagram(maFlow(maProton(`${maKey('access token')}<br>its own proxy`), asArrow('CONNECT mcp.linear.app:443', { w: 190 }), maMac('Agent HTTPS exit<br>only tunnels bytes', { accent: true }), asArrow('TLS from proton', { w: 120 }), maMcp('', { w: 140 })), { h: 180, caption: 'Optional per server: the token is B’s; the exit is the one accounts already use.' }),
    },
  ],
});

// 10. What each machine's rows say.
const maOwnerDd = (label, open = false) => naDd(label, { icon: ic('laptop', 'xs mu'), open });
TOPICS.push({
  id: 'machine-rows', section: 'Your other machines', title: 'What linear’s row says on proton',
  size: 'wide', rec: 'C',
  ask: 'On proton’s MCP Servers page (the machine picker set to proton), linear is signed in through This Mac. What does its row say, and how do you sign in on proton itself instead, or pick which machine’s sign-in it uses?',
  now: 'Each machine’s page lists its servers; one Shared gave it is tagged Shared, with no Configure, Uninstall or switch. Nothing about sign-ins.',
  options: [
    {
      key: 'A', name: 'A line, and “Use This Mac’s sign-in”', from: 'Zed’s status line (topic 1 A)',
      desc: 'proton’s row says “Signed in through This Mac · token renewed 12 minutes ago”. A server proton has no sign-in for says “Authenticate to connect this server” with Authenticate and, when another machine has one, <b>Use This Mac’s</b>.',
      good: 'You choose each time, in words.', cost: 'A click per machine per server.',
      mock: () => maPage(maSection([MA.agentz(), MA.linear({ tags: maTag('Shared'), state: 'ok', editable: false, under: maUnder('check-circle', 'Signed in through This Mac · token renewed 12 minutes ago', '', { iconCls: 'okc' }) }), MA.notion({ state: 'auth', under: maUnder('info', 'Authenticate to connect this server', `${maOutlined('Use This Mac’s')} ${maOutlined('Authenticate')}`) })]), { machine: 'proton', h: 450 }),
    },
    {
      key: 'B', name: 'A “Signed in on” dropdown', from: 'the account card’s Network exit row (a machine dropdown)',
      desc: 'Each remote server that signs in has a dropdown: <b>This machine</b> or another machine that holds a sign-in. Picking This machine runs Authenticate here; picking This Mac uses its sign-in (topic 10).',
      good: 'One control says and sets where it comes from.', cost: 'A control on every row that signs in, even with one machine.',
      mock: () => maPage(maSection([MA.agentz(), MA.linear({ tags: maTag('Shared'), state: 'ok', editable: false, extra: `<span class="sm mu" style="margin-right:4px">Signed in on</span>${maOwnerDd('This Mac', true)}` }), MA.notion({ state: 'auth', extra: `<span class="sm mu" style="margin-right:4px">Signed in on</span>${naDd('Not signed in')}` })]), { machine: 'proton', h: 450, over: asMenu([{ lbl: 'Sign-in from' }, ['This machine (Authenticate…)', { check: false }], ['This Mac', { check: true }], ['devbox1 · not signed in', { check: false, dis: true }]], 'top:160px;right:150px', 240) }),
    },
    {
      key: 'C', name: 'Automatic: one sign-in reaches every machine', from: 'new, with account sync’s tags',
      desc: 'Once you authenticate linear on any machine, every machine whose linear has the same URL uses that sign-in by itself. proton’s row says “Signed in through This Mac” with a “via This Mac” tag; its ⋯ (or the line’s button) has <b>Authenticate Here Instead</b>, and This Mac’s row says “Signed in here · used by proton and devbox1”. Log Out on This Mac signs out every machine using it (it asks first).',
      good: 'What you asked for: sign in once, everywhere; still overridable per machine.', cost: 'A sign-in reaches machines you didn’t touch; Log Out reaches them too.',
      mock: () => `<div style="display:flex;flex-direction:column;gap:14px">${maPage(maSection([MA.agentz(), MA.linear({ tags: `${maTag('Shared')}${maTag('via This Mac')}`, state: 'ok', editable: false, under: maUnder('check-circle', 'Signed in through This Mac', naBtn('Authenticate Here Instead', { ghost: true }), { iconCls: 'okc' }) })]), { machine: 'proton', h: 300 })}${maPage(maSection([MA.agentz(), MA.linear({ tags: maTag('Shared'), state: 'ok', editable: false, under: maUnder('check-circle', 'Signed in here Dec 14 · used by proton and devbox1', maOutlined('Log Out'), { iconCls: 'okc' }) })]), { machine: 'This Mac', h: 300 })}</div>`,
    },
  ],
});

// 11. Shared, and the accounts menu.
TOPICS.push({
  id: 'shared', section: 'Your other machines', title: 'Shared servers, and the accounts menu',
  size: 'wide', rec: 'A',
  ask: 'linear is a Shared server, so every machine that uses shared settings has it. On the Shared page, what does its row say about sign-ins, and where do you authenticate? And what does the accounts menu (“Every account”, “2 of 5”) mean for a signed-in server?',
  now: 'Shared’s page lists Shared’s servers with no accounts menu (accounts are each machine’s); a machine’s page tags them Shared. Shared is kept in the app’s settings and pushed to machines as requests, headers as written. The accounts menu keeps a server out of some accounts’ sessions.',
  options: [
    {
      key: 'A', name: 'Shared carries the server; the sign-in is a machine’s', from: 'Shared today, with topic 10 B and topic 11’s row',
      desc: 'Shared never holds a token. Its row shows where it’s signed in, Zed’s “Set on” style: “Signed in on This Mac · proton and devbox1 use it”, the list on hover; Authenticate on the Shared page signs in on the machine you’re on (This Mac), and topic 10’s pick takes it to the others. The accounts menu is unchanged: an account it’s kept off gets no linear, signed in or not; one sign-in serves every account that gets it.',
      good: 'Secrets stay out of the app’s settings file; Shared stays a list of servers.', cost: 'The Shared page shows machines’ state, so it needs them connected to be current.',
      mock: () => maPage(maSection([MA.linear({ tags: '', state: 'ok', accounts: '', under: maUnder('check-circle', 'Signed in on This Mac · proton and devbox1 use it', '', { iconCls: 'okc' }) }), MA.notion({ accounts: '', state: 'auth', under: maUnder('info', 'Not signed in on any machine', maOutlined('Authenticate on This Mac')) })], 'Every machine that uses shared settings gives these to every agent and account.'), { machine: 'Shared', h: 420, over: naTip('<div class="col" style="gap:3px"><span>This Mac · signed in Dec 14</span><span class="mu">proton · through This Mac</span><span class="mu">devbox1 · through This Mac</span><span class="mu">studio · switched off</span></div>', 'top:150px;left:300px') }),
    },
    {
      key: 'B', name: 'Shared carries the server only; each machine signs in', from: 'Shared today, with topic 10 A',
      desc: 'Shared’s row says nothing about sign-ins; each machine’s page shows its own Authenticate.',
      good: 'Simplest.', cost: 'Goes with topic 10 A only: a sign-in per machine.',
      mock: () => maPage(maSection([MA.linear({ accounts: '' }), MA.notion({ accounts: '' })], 'Every machine that uses shared settings gives these to every agent and account.'), { machine: 'Shared', h: 330 }),
    },
    {
      key: 'C', name: 'A, and a sign-in per account', from: 'new, with the accounts menu',
      desc: 'As A, and the accounts menu can give some accounts their own sign-in (a work Linear for your work Claude account): the menu lists each account with “agentZ’s sign-in” or “Its own sign-in…”.',
      good: 'Two Linear workspaces on one machine.', cost: 'The same is done today by adding the server twice (<code>linear</code>, <code>linear-work</code>) and keeping each off the other’s accounts; a lot of UI for that.',
      mock: () => maPage(maSection([MA.agentz(), MA.linear({ state: 'ok', accounts: '2 of 5' })]), { h: 430, over: asMenu([{ lbl: 'Claude Agent' }, ['dana@northwind.dev · agentZ’s sign-in', { check: true }], ['dana@work.dev · its own sign-in', { check: true }], { lbl: 'Codex' }, ['dana.k@gmail.com', { check: false }], 'hr', ['Its own sign-in…', { icon: 'key' }]], 'top:120px;right:90px', 300) }),
    },
  ],
});
