// Account sync, part 4: how it behaves underneath, as plain choices with their tradeoffs. Each
// mock is a small diagram of your machines.

const asMac = (sub, opts) => asBox('laptop', 'This Mac', sub, opts);
const asProton = (sub, opts) => asBox('server', 'proton', sub, opts);
const asVendor = (name, sub, opts) => asBox('globe', name, sub, opts);
const asFlow = (...parts) => `<div class="row" style="gap:10px;align-items:center">${parts.join('')}</div>`;
const asFile = (text, color = 'ph') => `<span class="mono-font" style="font-size:10.5px;color:var(--${color})">${text}</span>`;

// 7. Who refreshes Codex's login.
TOPICS.push({
  id: 'codex-refresh', section: 'How it behaves', title: 'Who renews Codex’s login on This Mac',
  size: 'wide', rec: 'A',
  ask: 'Codex’s login (<code>auth.json</code>) holds a short-lived access token and a refresh token that works only once. proton gets a copy with the refresh token blanked (<code>""</code>), so it can never use it; This Mac renews the login and sends the new copy. But a Codex thread running on This Mac renews it by itself too, and doesn’t know about any lock agentZ takes. If both renew at once, one of them burns the refresh token and This Mac’s account is logged out. Who renews it?',
  now: 'agentZ never renews a login. Codex’s usage reader runs Codex’s own app-server and asks <code>account/read</code> without a refresh. Codex 0.173’s app-server also takes <code>account/read</code> with <code>refreshToken: true</code>, “requests a proactive token refresh before returning” (checked in its <code>generate-json-schema</code>; nothing was logged in or out).',
  options: [
    {
      key: 'A', name: 'Codex renews it, asked by agentZ', from: 'Codex 0.173’s app-server (account/read with refreshToken), as agentZ’s usage reader runs it',
      desc: 'When the access token nears its end (read from the token itself), or Codex nears its 8-day renewal, or proton asks, agentZ runs Codex’s app-server in that account’s folder and asks <code>account/read</code> with <code>refreshToken: true</code>. Codex renews and writes <code>auth.json</code> itself. agentZ sees the file change (as it does when a thread renews it) and sends proton the new copy, refresh token blanked.',
      good: 'Only Codex ever spends the refresh token, with its own code: agentZ never sends it anywhere.', cost: 'If Codex doesn’t guard against two of its own processes renewing at once, that race stays, as with two Codex windows today. I couldn’t check whether 0.173 does.',
      mock: () => asDiagram(asFlow(asBox('terminal', 'Codex app-server', 'account/read<br>refreshToken: true', { accent: true, w: 150 }), asArrow('renews, writes'), asMac(`${asFile('accounts/codex-acp/2/auth.json')}<br>refresh token kept here`), asArrow('copy, refresh token ""'), asProton(`${asFile('auth.json')}<br>${asFile('"refresh_token": ""', 'warn')}`)), { caption: 'agentZ asks Codex to renew and only copies the file Codex writes.' }),
    },
    {
      key: 'B', name: 'agentZ renews it, only when no Codex runs there', from: 'the spec’s renewal, limited',
      desc: 'agentZ renews <code>auth.json</code> itself, under its lock, but only while no Codex runs on that account on This Mac (no thread, no usage read), and holds new ones back for the second it takes. While one runs, agentZ waits for it to renew and picks up the file.',
      good: 'No race with a running Codex.', cost: 'agentZ sends OpenAI’s renewal request itself, copying how Codex does it, which can change with Codex; a thread running for days may leave proton waiting.',
      mock: () => asDiagram(asFlow(asBox('bolt', 'agentZ', 'renews when no Codex runs on this account', { w: 150 }), asArrow('lock, renew, write'), asMac(`${asFile('auth.json')}<br>${asFile('Codex threads: none', 'ok')}`), asArrow('copy, refresh token ""'), asProton(`${asFile('auth.json')}`)), { caption: 'agentZ renews only when it can’t collide with Codex on This Mac.' }),
    },
    {
      key: 'C', name: 'agentZ renews it whenever needed (the spec)', from: 'the spec as written',
      desc: 'agentZ takes its own lock on the account and renews the login whenever the token nears its end or proton asks, whatever runs on This Mac.',
      good: 'Simplest; proton never waits.', cost: 'A Codex thread on This Mac doesn’t know the lock. If it renews at the same moment, the refresh token is spent twice and This Mac’s account is logged out until you log in again.',
      mock: () => asDiagram(asFlow(asBox('bolt', 'agentZ', 'renews under its lock', { w: 140 }), asArrow('renews', { color: 'warn' }), asMac(`${asFile('auth.json')}`, { accent: true }), asArrow('renews too', { color: 'del', back: true }), asBox('terminal', 'Codex thread', 'doesn’t know the lock', { w: 150 })), { caption: '<span class="delc">Two renewals at once spend the one-time refresh token: This Mac’s Codex is logged out.</span>' }),
    },
  ],
});

// 8. How a new login reaches proton when the app is closed.
TOPICS.push({
  id: 'transport', section: 'How it behaves', title: 'How logins reach proton, app open or closed',
  size: 'wide', rec: 'A',
  ask: 'This Mac’s login changes (Codex renewed it). proton must get the new copy, even when agentZ’s window is closed on This Mac and only the servers run. How does it travel?',
  now: 'Machines talk only through the app: the app connects to each machine’s server (its socket, this network, Tailscale or SSH). Servers never connect to each other. This Mac’s server can listen on this network and Tailscale (Settings › Sharing).',
  options: [
    {
      key: 'A', name: 'Both: pushed while the app is open, pulled when it’s closed', from: 'the spec',
      desc: 'With the app open, it sends the new login to proton over the connection it already has, right away. With the app closed, proton’s server asks This Mac’s server for the latest over Tailscale or this network before starting a thread, when a Codex token nears its end, and when the vendor refuses the login.',
      good: 'Works for a machine reached only over SSH while the app is open, and for a VPS on your tailnet with the app closed.', cost: 'Two ways to build and test. With the app closed, a machine reached only over SSH (devbox1) waits until it opens.',
      mock: () => asDiagram(`${asFlow(asMac('server'), asArrow('app open: the app pushes', { w: 160 }), asProton('server'))}${asFlow(asMac('listens on Tailscale'), asArrow('app closed: proton asks', { back: true, w: 160 }), asProton('before a thread starts'))}`, { h: 260 }),
    },
    {
      key: 'B', name: 'Always pulled by proton', from: 'the spec’s pull, alone',
      desc: 'proton’s server always asks This Mac’s server over Tailscale or this network, app open or not: before a thread, near a Codex token’s end, and on a refused login.',
      good: 'One way, the same with the app open or closed.', cost: 'Needs This Mac reachable from proton over the network, with its network access on; a machine reached only over SSH can’t sync at all.',
      mock: () => asDiagram(asFlow(asMac('listens on Tailscale'), asArrow('proton asks', { back: true, w: 160 }), asProton('before a thread starts')), { h: 200 }),
    },
    {
      key: 'C', name: 'Pushed by the app only', from: 'the spec’s push, alone',
      desc: 'Only the open app sends logins, over its connections. No new listener on This Mac.',
      good: 'Nothing new listening; simplest.', cost: 'With the app closed, nothing renews on proton. Codex’s copy runs out within days; Claude’s long-lived login lasts a year, and Devin’s and keys don’t change, so it’s mostly Codex that stops.',
      mock: () => asDiagram(asFlow(asMac('app open'), asArrow('the app pushes', { w: 160 }), asProton('server')), { h: 200, caption: 'App closed: proton keeps the last copy until it runs out.' }),
    },
  ],
});

// 9. Which hosts go through the exit.
const asHosts = (list) => `<span class="mono-font" style="font-size:11px;color:var(--mu);line-height:1.6">${list}</span>`;
TOPICS.push({
  id: 'allowlist', section: 'How it behaves', title: 'Which hosts go through the exit',
  size: 'wide', rec: 'A',
  ask: 'The exit on This Mac only lets through each agent’s own hosts (Claude’s <code>*.anthropic.com</code>, <code>claude.ai</code>; Codex’s <code>chatgpt.com</code>, <code>*.openai.com</code>; Devin’s <code>*.codeium.com</code>, <code>*.devin.ai</code>; Antigravity’s <code>*.googleapis.com</code>, <code>accounts.google.com</code>…), so it can’t be used as a general proxy. Everything else (git, cargo, npm, apt) goes direct from proton. Are those lists fixed or yours to change?',
  now: 'There’s no exit today.',
  options: [
    {
      key: 'A', name: 'Fixed per agent', from: 'the spec (the hosts it verified)',
      desc: 'agentZ ships each agent’s list, the ones tested with these CLIs. Sharing shows them on hover over the exit’s line. A vendor’s new host comes with an agentZ update.',
      good: 'Nothing to get wrong; the exit can never reach anything else.', cost: 'A new vendor host goes direct from proton until agentZ is updated.',
      mock: () => asDiagram(`${asFlow(asProton('Claude Agent'), asArrow('api.anthropic.com', { color: 'ac' }), asMac('exit: fixed list'), asArrow('', { w: 60 }), asVendor('Anthropic', ''))}${asFlow(asProton('git, npm'), asArrow('github.com: direct', { w: 360 }), asVendor('GitHub', ''))}`, { h: 250 }),
    },
    {
      key: 'B', name: 'Fixed, plus hosts you add', from: 'new',
      desc: 'A’s lists, and a field on the exit machine for extra hosts per agent (a company gateway, say).',
      good: 'Covers a host the lists miss without waiting for an update.', cost: 'A host added by mistake (<code>github.com</code>) sends that traffic through This Mac too.',
      mock: () => naPiece(naPage('', [asSection('Agent HTTPS exit · Claude Agent', [naRow('Hosts', asHosts('api.anthropic.com · *.anthropic.com · claude.ai · *.claude.ai · platform.claude.com'), ''), naRow('Also', 'One host per line', naField('llm-gateway.northwind.dev', { mono: true }))])]), { h: 260 }),
    },
    {
      key: 'C', name: 'Editable lists', from: 'new',
      desc: 'Each agent’s list on the exit machine is yours to edit, starting from A’s, with Reset.',
      good: 'Full control.', cost: 'Easy to break an agent (a host removed) or open the exit wider than meant.',
      mock: () => naPiece(naPage('', [asSection('Agent HTTPS exit · Claude Agent', [naRow('Hosts', '', naBtn('Reset', { ghost: true })), `<div style="padding:0 16px 12px">${asTerm(['api.anthropic.com', '*.anthropic.com', 'claude.ai', '*.claude.ai', 'platform.claude.com'], { h: 110 })}</div>`])]), { h: 260 }),
    },
  ],
});

// 10. Claude's telemetry host.
TOPICS.push({
  id: 'telemetry', section: 'How it behaves', title: 'Claude’s telemetry host: direct or through the exit',
  size: 'wide', rec: 'A',
  ask: 'Claude Code also sends logs to Datadog (<code>http-intake.logs.us5.datadoghq.com</code>), which isn’t Anthropic’s host. With the exit on, does that go direct from proton or through This Mac?',
  now: 'There’s no exit today.',
  options: [
    {
      key: 'A', name: 'Direct from proton', from: 'the spec’s default',
      desc: 'Only the agents’ own hosts go through the exit. Datadog’s goes direct, like git and npm.',
      good: 'The exit carries only Anthropic, OpenAI, Devin and Google hosts.', cost: 'Datadog sees proton’s address beside the account, while Anthropic sees This Mac’s.',
      mock: () => asDiagram(`${asFlow(asProton('Claude Agent'), asArrow('api.anthropic.com', { color: 'ac' }), asMac('exit'), asArrow('', { w: 60 }), asVendor('Anthropic', ''))}${asFlow(asProton('Claude Agent'), asArrow('datadoghq.com: direct', { w: 360 }), asVendor('Datadog', ''))}`, { h: 250 }),
    },
    {
      key: 'B', name: 'Through the exit', from: 'the spec’s optional host',
      desc: 'That one Datadog host joins Claude’s list, so everything Claude Code sends leaves from This Mac.',
      good: 'One address for everything the account sends.', cost: 'A host that isn’t the vendor’s in the exit’s list (only that exact one).',
      mock: () => asDiagram(asFlow(asProton('Claude Agent'), asArrow('anthropic.com, datadoghq.com', { color: 'ac', w: 150 }), asMac('exit'), asArrow('', { w: 60 }), asVendor('Anthropic, Datadog', ''))),
    },
  ],
});

// 11. When the exit can't be reached.
TOPICS.push({
  id: 'exit-down', section: 'How it behaves', title: 'When This Mac’s exit can’t be reached',
  size: 'wide', rec: 'A',
  ask: 'An account on proton goes through This Mac, and This Mac is asleep or offline. What do its threads do?',
  now: 'There’s no exit today. A thread whose agent can’t reach its vendor fails its turn with the agent’s error.',
  options: [
    {
      key: 'A', name: 'Stop and say so', from: 'agentZ’s failed turns (Try Again)',
      desc: 'Its requests don’t go anywhere else. The turn fails with “This Mac’s exit isn’t reachable”, with Try Again, and the card says the same. To go on without it, set its Network exit to Direct yourself.',
      good: 'Traffic leaves only from where you chose.', cost: 'Work on proton waits while This Mac sleeps.',
      mock: () => asDiagram(asFlow(asProton('Claude Agent'), asArrow('api.anthropic.com', { color: 'del', dashed: true }), asMac('asleep', { extra: asFile('not reachable', 'del') }), asArrow('', { w: 60, dashed: true }), asVendor('Anthropic', '')), { caption: '“This Mac’s exit isn’t reachable.” Try Again · or set Network exit to Direct.' }),
    },
    {
      key: 'B', name: 'Go direct, and say so', from: 'new',
      desc: 'proton connects directly until This Mac answers again, and the tag reads “Direct: This Mac not reachable”. It goes back through This Mac by itself.',
      good: 'Threads keep running.', cost: 'The account is seen from proton’s address without you choosing it, in the middle of a session.',
      mock: () => asDiagram(`${asFlow(asProton('Claude Agent'), asArrow('direct for now', { color: 'warn', w: 360 }), asVendor('Anthropic', ''))}${asFlow(asMac('asleep', { extra: asFile('not reachable', 'del') }))}`, { h: 270 }),
    },
  ],
});
