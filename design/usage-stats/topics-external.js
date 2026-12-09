// Usage and Stats, part 5: External usage, the history of agents run on their own logins
// outside agentZ, read for numbers only, off until the user turns it on.

// What the agents' own homes add, in the same 30 days (made up).
const US_EXTERNAL = {
  cost: '$509.70', tokens: '742M', sessions: 133,
  agents: [
    { id: 'claude', cost: 412.1, tokens: 598, sessions: 97, home: '~/.claude' },
    { id: 'codex', cost: 88.3, tokens: 131, sessions: 29, home: '~/.codex' },
    { id: 'grok', cost: 6.2, tokens: 9, sessions: 5, home: '~/.grok' },
    { id: 'antigravity', cost: 3.1, tokens: 4, sessions: 2, home: '~/.gemini' },
    { id: 'devin', cost: 0, tokens: 0, sessions: 0, home: '~/.local/share/devin' },
  ],
};
const usExternalOf = (agent) => US_EXTERNAL.agents.find((entry) => entry.id === agent);
// External is drawn hatched in its agent's color, and tagged, so it never reads as an account.
const usHatch = (color) => `repeating-linear-gradient(135deg, ${color} 0 3px, rgba(0,0,0,.35) 3px 6px)`;
const usExternalTag = () => '<span class="xs" style="border:1px dashed var(--ph);border-radius:4px;padding:0 5px;color:var(--mu);white-space:nowrap">External</span>';
const usToggle = (on) => `<span style="width:28px;height:16px;border-radius:8px;background:${on ? 'var(--ac)' : '#3a3f4b'};position:relative;flex:none;display:inline-block"><i style="position:absolute;top:2px;${on ? 'right:2px' : 'left:2px'};width:12px;height:12px;border-radius:50%;background:${on ? '#fff' : '#8a8f9a'}"></i></span>`;

// Bars with each day's External part on top of its agent, hatched.
const usBarsExternal = ({ w = 600, h = 200, agents = ['claude', 'codex', 'devin', 'grok', 'antigravity'] } = {}) => {
  const share = { claude: 0.43, codex: 0.41, devin: 0, grok: 0.22, antigravity: 0.26 };
  const days = US_DAYS.map((day) => Object.fromEntries(agents.map((agent) => [agent, [day[agent], day[agent] * share[agent]]])));
  const totals = days.map((day) => agents.reduce((sum, agent) => sum + day[agent][0] + day[agent][1], 0));
  const peak = Math.max(...totals);
  const plotH = h - 22;
  const gap = 3;
  const barW = (w - 36 - gap * 30) / 30;
  const grid = [0.5, 1].map((f) => `<div style="position:absolute;left:36px;right:0;top:${plotH - plotH * f}px;border-top:1px dashed rgba(255,255,255,.06)"></div><div class="xs" style="position:absolute;left:0;top:${plotH - plotH * f - 7}px;color:var(--ph)">$${Math.round(peak * f)}</div>`).join('');
  const bars = days.map((day, index) => {
    let y = 0;
    const parts = agents.flatMap((agent) => [[day[agent][0], US_AGENTS[agent].color], [day[agent][1], usHatch(US_AGENTS[agent].color)]]).map(([value, fill]) => {
      const height = (value / peak) * plotH;
      const part = `<i style="position:absolute;left:0;right:0;bottom:${y}px;height:${Math.max(0, height - (height > 2 ? 1 : 0))}px;background:${fill}"></i>`;
      y += height;
      return part;
    }).join('');
    return `<div style="position:absolute;left:${36 + index * (barW + gap)}px;width:${barW}px;bottom:22px;height:${plotH}px">${parts}</div>`;
  }).join('');
  const ticks = [0, 14, 29].map((index) => `<div class="xs" style="position:absolute;bottom:2px;left:${36 + index * (barW + gap) - (index === 29 ? 30 : 8)}px;color:var(--ph);white-space:nowrap">${US_DAY_LABELS[index]}</div>`).join('');
  return `<div style="position:relative;width:${w}px;height:${h}px">${grid}${bars}${ticks}</div>`;
};
const usExternalLegend = () => `<span class="row g1 xs" style="color:var(--mu)"><span style="width:12px;height:8px;border-radius:2px;background:${usHatch('#a9afbc')}"></span>External</span>`;

// 15. Where the switch lives.
const usExternalRows = ({ machine = true, on = (agent) => agent === 'claude' || agent === 'codex' } = {}) => US_EXTERNAL.agents.map((agent) => `<div class="row g2" style="height:40px;padding:0 12px;border-top:1px solid var(--bv)">${usGlyph(agent.id)}<div class="grow" style="min-width:0"><div style="font-size:13px">${US_AGENTS[agent.id].name}</div><div class="xs" style="color:var(--ph);white-space:nowrap">${agent.home}${machine ? ' · on every machine' : ''}</div></div>${usToggle(on(agent.id))}</div>`).join('');
TOPICS.push({
  id: 'external-switch', section: 'External usage', title: 'Where External usage is turned on',
  size: 'wide', rec: 'A',
  ask: 'Each agent’s own history (Claude Code in a terminal, other apps) is off until you turn it on. Where?',
  now: 'Nothing yet. agentZ runs every agent on an account it keeps (<code>Server::runs_on</code>); the agents’ own homes (<code>~/.claude</code>, <code>~/.codex</code>, …) hold the threads from before that, kept to read, and whatever the user ran outside agentZ. t3code reads an agent’s history only once allowed: a dialog the first time Usage opens, “Show agent usage? T3 Code reads these from each agent, system-wide. Pick which agents to allow.”, with a switch per agent per environment and what it reads, and the same switch as Settings › Providers › Usage access (<code>UsageAccessDialog.tsx</code>, <code>ProviderInstanceCard.tsx</code>).',
  options: [
    {
      key: 'A', name: 'In Stats’ agent menu', from: 't3code’s provider filter, with its Usage access switch',
      desc: '“All agents ⌄” in the Stats header lists the agents to show, then, under a line, External usage: a switch per agent with the folder it reads (“~/.claude · on every machine”). On, that agent’s External shows; the choice is the app’s, for every machine, and machines read their own homes only when asked for it.',
      good: 'Turned on where it shows, and off again as easily.', cost: 'Not per machine.',
      mock: () => usHeadFrame(usStatsHead() + `<div class="menu" style="left:300px;top:44px;width:330px;padding:4px 0">${US_ORDER.map((agent) => `<div class="it" style="margin:0 4px">${ic('check', 'xs')}${usGlyph(agent, 14)}${US_AGENTS[agent].name}</div>`).join('')}<div class="hr"></div><div class="lbl">External usage · their own logins, read for numbers only</div>${usExternalRows()}</div>`, { h: 560 }),
    },
    {
      key: 'B', name: 'On each agent’s page', from: 't3code’s Usage access row (Settings › Providers)',
      desc: 'Settings › Agents › Claude Agent, under its accounts: a row “External usage”, “Count Claude Code’s own history in Stats: ~/.claude/projects on This Mac. agentZ never runs Claude on that login.”, with a switch. It’s per machine, by the page’s machine picker.',
      good: 'Next to the accounts it’s kept apart from; one machine can stay off.', cost: 'Far from Stats; one switch per agent per machine.',
      mock: () => frame(`<div style="padding:22px 28px"><div class="row g2" style="font-size:13px;color:var(--mu)">${ic('arrow-left', 'xs')}Agents<span class="grow"></span>${usDrop(`${ic('laptop', 'xs mu')} This Mac`)}</div><div class="row g3" style="margin:16px 0">${usGlyph('claude', 40)}<div><div style="font-size:20px;font-weight:600">Claude Agent</div><div class="sm mu">v2.0.0</div></div></div><div class="row g3 sm" style="border-bottom:1px solid var(--b);height:30px;color:var(--mu)"><span style="color:var(--t);border-bottom:2px solid var(--ac);height:30px">Account</span><span>Defaults</span><span>Models</span><span>Environment</span><span>Threads</span></div><div style="font-size:16px;font-weight:600;margin:18px 0 10px">Accounts</div><div style="border:1px solid var(--b);border-radius:8px">${US_ACCOUNTS.slice(0, 2).map((account, index) => `<div class="row g2" style="height:46px;padding:0 14px;${index ? 'border-top:1px solid var(--bv)' : ''}">${usAvatar(account)}<span class="grow" style="font-size:13px">${account.name} ${usMuted(`· ${account.email}`)}</span>${ic('chev-right', 'xs mu')}</div>`).join('')}</div><div style="border:1px solid var(--b);border-radius:8px;margin-top:14px"><div class="row g3" style="padding:12px 16px"><div class="grow"><div style="font-size:14px;font-weight:500">External usage</div><div class="sm" style="color:var(--mu);margin-top:3px;line-height:17px">Count Claude Code’s own history in Stats: ~/.claude/projects on This Mac. agentZ never runs Claude on that login.</div></div>${usToggle(true)}</div></div></div>`, { w: 780, h: 480 }),
    },
    {
      key: 'C', name: 'Asked once, the first time', from: 't3code’s UsageAccessDialog',
      desc: 'The first time Stats finds an agent’s own history on a machine, a dialog asks: “Count External usage? These agents also have history on their own logins, from outside agentZ. agentZ reads it for numbers only.” A switch per agent per machine, all off; Don’t Count or Count. Afterwards, A’s menu changes it.',
      good: 'Nobody misses that it exists.', cost: 'A dialog in the way of the first look.',
      mock: () => frame(`<div style="padding:40px 150px"><div style="border:1px solid var(--b);border-radius:10px;background:var(--panel);box-shadow:0 24px 64px rgba(0,0,0,.55)"><div style="padding:16px 18px 10px"><div style="font-size:17px;font-weight:600">Count External usage?</div><div class="sm" style="color:var(--mu);margin-top:6px;line-height:18px">These agents also have history on their own logins, from outside agentZ. agentZ reads it for numbers only, and never runs them there.</div></div><div class="xs" style="padding:8px 14px 4px;color:var(--mu)">This Mac</div>${usExternalRows({ machine: false, on: () => false })}<div class="xs" style="padding:10px 14px 4px;color:var(--mu);border-top:1px solid var(--bv)">devbox1</div><div class="row g2" style="height:40px;padding:0 12px">${usGlyph('codex')}<div class="grow"><div style="font-size:13px">Codex</div><div class="xs" style="color:var(--ph)">~/.codex</div></div>${usToggle(false)}</div><div class="row g2" style="justify-content:flex-end;padding:10px 14px;border-top:1px solid var(--b)"><span class="btn sm ghost" style="color:var(--t)">Don’t Count</span><span class="btn sm primary">Count</span></div></div></div>`, { w: 780, h: 560 }),
    },
    {
      key: 'D', name: 'One switch for all', from: 'new',
      desc: 'One setting, Settings › General › “Count External usage”: every agent’s own history on every machine, or none.',
      good: 'One thing to know.', cost: 'All or nothing: can’t keep a noisy agent out.',
      mock: () => frame(`<div style="padding:22px 28px"><div style="font-size:18px;font-weight:600">General</div><div style="font-size:16px;font-weight:600;margin:18px 0 10px">Usage and Stats</div><div style="border:1px solid var(--b);border-radius:8px"><div class="row g3" style="padding:12px 16px"><div class="grow"><div style="font-size:14px;font-weight:500">Count External usage</div><div class="sm" style="color:var(--mu);margin-top:3px;line-height:17px">Stats also counts each agent’s own history on every machine (~/.claude, ~/.codex, …), kept apart as External.</div></div>${usToggle(false)}</div></div></div>`, { w: 780, h: 230 }),
    },
  ],
});

// 16. How External shows.
const usAgentListExternal = () => US_STATS.agents.map((agent) => {
  const external = usExternalOf(agent.id);
  return `<div style="margin-bottom:10px"><div class="row g2" style="font-size:13px;white-space:nowrap">${usDot(US_AGENTS[agent.id].color)}${usGlyph(agent.id, 14)}<span class="trunc">${US_AGENTS[agent.id].name}</span><span class="grow"></span><span style="font-weight:500">${usMoney(agent.cost)}</span></div>${external && external.cost ? `<div class="row g2 xs" style="margin:3px 0 0 30px;color:var(--mu)"><span style="width:10px;height:7px;border-radius:2px;background:${usHatch(US_AGENTS[agent.id].color)}"></span>${usExternalTag()}<span style="color:var(--ph)">${external.sessions} sessions</span><span class="grow"></span>+ ${usMoney(external.cost)}</div>` : ''}</div>`;
}).join('');
const usExternalAccountRows = () => Object.assign([
  ...US_STATS.accounts.slice(0, 4).map(([agent, name, cost, tokens]) => ({ name, icon: usGlyph(agent, 14), cost, tokens, hit: 89, color: US_AGENTS[agent].color })),
  { name: 'Claude Agent', tag: '', icon: usGlyph('claude', 14), cost: 412.1, tokens: 598, hit: 87, color: usHatch('#d19a66') },
  { name: 'Codex', icon: usGlyph('codex', 14), cost: 88.3, tokens: 131, hit: 80, color: usHatch('#74ade8') },
].map((row, index) => index >= 4 ? { ...row, name: `${row.name} ${usExternalTag()}` } : row), { head: 'Account' });
TOPICS.push({
  id: 'external-show', section: 'External usage', title: 'How External shows in Stats',
  size: 'wide', rec: 'A',
  ask: 'With Claude Agent’s and Codex’s External on, how does it sit beside agentZ’s accounts?',
  now: 'Nothing yet. t3code counts every allowed history together, with no line between its own threads and the agent’s other use.',
  options: [
    {
      key: 'A', name: 'Beside agentZ’s, never in it', from: 'new, from t3code’s per-provider lines',
      desc: 'The big total stays agentZ’s; under it, “+ $509.70 External”. Each agent’s line has its External under it, tagged; the chart stacks it hatched above its agent; the Account breakdown lists “Claude Agent External” after the accounts; Totals are agentZ’s, with External’s in a muted second line.',
      good: 'agentZ’s numbers never change by turning it on; External is still in view.', cost: 'Two numbers to add up in your head for “everything”.',
      mock: () => usStatsFrame(usBody(`<div class="row" style="gap:28px;align-items:flex-start"><div style="width:260px;flex:none"><div style="font-size:34px;font-weight:600;line-height:1.1">${US_STATS.cost}</div><div class="row g1 xs" style="color:var(--mu);margin:4px 0 2px">412 sessions · API estimate ${ic('info', 'xs')}</div><div class="row g2 xs" style="color:var(--mu);margin-bottom:16px">${usExternalTag()}+ ${US_EXTERNAL.cost} · 133 sessions</div>${usAgentListExternal()}</div><div class="grow">${usH2('Daily cost', usExternalLegend())}${usBarsExternal({ w: 600, h: 210 })}<div style="margin-top:8px">${usLegend()}</div></div></div><div style="margin-top:14px">${usH2('Totals')}${usTotalsRow({ hit: true })}<div class="row g2 xs" style="color:var(--ph);margin-top:6px">${usExternalTag()}742M processed · 641M cached input · 38.2M uncached · 14.1M output · 86% cache hit · $1,402.80 savings</div></div><div style="margin-top:16px">${usBreakdownHead('Account')}${usBreakdownTable(usExternalAccountRows(), { limit: 6 })}</div>`)),
    },
    {
      key: 'B', name: 'agentZ | External | All', from: 'new',
      desc: 'A third switch in the header: agentZ (the default), External, or All. Each shows the page for that alone; All adds them, with External hatched and tagged.',
      good: 'Each view is simple; All answers “everything I spent”.', cost: 'One more switch; comparing needs flipping.',
      mock: () => usStatsFrame(usBody(`<div class="row" style="gap:28px;align-items:flex-start"><div style="width:250px;flex:none"><div class="row g2">${usExternalTag()}</div><div style="font-size:34px;font-weight:600;margin-top:6px">${US_EXTERNAL.cost}</div><div class="xs" style="color:var(--mu);margin:4px 0 18px">133 sessions · API estimate · their own logins</div>${US_EXTERNAL.agents.filter((agent) => agent.cost).map((agent) => `<div class="row g2" style="font-size:13px;height:30px">${usDot(US_AGENTS[agent.id].color)}${usGlyph(agent.id, 14)}${US_AGENTS[agent.id].name}<span class="grow"></span>${usMoney(agent.cost)}</div>`).join('')}</div><div class="grow">${usH2('Daily cost')}${usBars({ w: 600, h: 210, agents: ['claude', 'codex', 'grok', 'antigravity'] }).replace(/background:(#[0-9a-f]{6})/g, (match, color) => `background:${usHatch(color)}`)}</div></div>`), usHead({ left: `${usSwitch('Stats')}<span style="width:6px"></span>${usCrumbs('All machines', 'All agents')}`, right: `${usSeg(['agentZ', 'External', 'All'], 'External')}${usSeg(['24h', '7d', '30d', '90d'], '30d')}${usSeg(['Cost', 'Tokens'], 'Cost')}` })),
    },
    {
      key: 'C', name: 'In the totals, marked', from: 'new',
      desc: 'External adds into the totals and the agents’ figures (“$1,794.07, of which $509.70 External”); the chart stacks it hatched, and the breakdowns tag its rows.',
      good: 'One number for everything.', cost: 'agentZ’s own figure is no longer the headline, and changes with the switch.',
      mock: () => usStatsFrame(usBody(`<div class="row" style="gap:28px;align-items:flex-start"><div style="width:260px;flex:none"><div style="font-size:34px;font-weight:600;line-height:1.1">$1,794.07</div><div class="row g1 xs" style="color:var(--mu);margin:4px 0 18px">545 sessions · of which ${US_EXTERNAL.cost} ${usExternalTag()}</div>${US_STATS.agents.map((agent) => { const external = usExternalOf(agent.id); return `<div class="row g2" style="font-size:13px;height:34px">${usDot(US_AGENTS[agent.id].color)}${usGlyph(agent.id, 14)}${US_AGENTS[agent.id].name}<span class="grow"></span>${usMoney(agent.cost + (external ? external.cost : 0))}</div>`; }).join('')}</div><div class="grow">${usH2('Daily cost', usExternalLegend())}${usBarsExternal({ w: 600, h: 210 })}</div></div>`)),
    },
    {
      key: 'D', name: 'A section of its own', from: 'new',
      desc: 'The page as it is, for agentZ’s accounts; below it, an External section with its own total, a line per agent, its own chart and breakdown.',
      good: 'Fully apart.', cost: 'Below the fold, and a second page’s worth of scrolling.',
      mock: () => usStatsFrame(usBody(`<div class="row" style="gap:28px;align-items:flex-start"><div style="width:230px;flex:none">${usBigTotal()}</div><div class="grow">${usBars({ w: 600, h: 140 })}</div></div><div style="border-top:1px solid var(--b);margin:16px 0 12px"></div><div class="row g2" style="font-size:15px;font-weight:600;margin-bottom:10px">External ${usMuted('<span style="font-size:12px;font-weight:400">their own logins on This Mac and devbox1, read for numbers only</span>')}</div><div class="row" style="gap:28px;align-items:flex-start"><div style="width:230px;flex:none"><div style="font-size:26px;font-weight:600">${US_EXTERNAL.cost}</div><div class="xs" style="color:var(--mu);margin:4px 0 12px">133 sessions · API estimate</div>${US_EXTERNAL.agents.filter((agent) => agent.cost).map((agent) => `<div class="row g2" style="font-size:13px;height:28px">${usDot(US_AGENTS[agent.id].color)}${US_AGENTS[agent.id].name}<span class="grow"></span>${usMoney(agent.cost)}</div>`).join('')}</div><div class="grow">${usBars({ w: 600, h: 150, agents: ['claude', 'codex'] }).replace(/background:(#[0-9a-f]{6})/g, (match, color) => `background:${usHatch(color)}`)}</div></div>`)),
    },
  ],
});

// 17. Threads from before accounts.
TOPICS.push({
  id: 'external-old-threads', section: 'External usage', title: 'agentZ’s threads from before accounts',
  size: 'medium', rec: 'A',
  ask: 'Threads agentZ ran on an agent’s own login, before it kept every login, are in that own home. Whose are they?',
  now: 'A thread with no account ran on the agent’s own login before December 8; it’s kept to read and its agent never starts (<code>Server::kept_to_read</code>). Its history is in the agent’s own home, beside the user’s use outside agentZ.',
  options: [
    {
      key: 'A', name: 'External: the login decides', from: 'new',
      desc: 'They count as External, since they ran on the own login, but under their agentZ project in the Project breakdown. Off with External, like the rest of that home.',
      good: 'One rule: an account’s home is agentZ’s, an own home is External.', cost: 'Last month’s agentZ work is hidden until External is on.',
      mock: () => frame(`<div style="padding:14px 16px">${usBreakdownHead('Project')}${usBreakdownTable(Object.assign([{ name: 'storefront', icon: '<span class="mono g" style="width:14px;height:14px;font-size:7px">ST</span>', cost: 512.3, tokens: 742, hit: 88 }, { name: `storefront ${usExternalTag()}`, icon: '<span class="mono g" style="width:14px;height:14px;font-size:7px">ST</span>', cost: 96.4, tokens: 141, hit: 85, color: usHatch('#74ade8') }, { name: `Not in a project ${usExternalTag()}`, icon: ic('folder', 'xs mu'), cost: 315.7, tokens: 457, hit: 86, color: usHatch('#74ade8') }], { head: 'Project' }), { limit: 3 })}</div>`, { w: 640, h: 200 }),
    },
    {
      key: 'B', name: 'agentZ’s: the thread decides', from: 'new',
      desc: 'Sessions of agentZ’s own threads count as agentZ’s, as “Own login, before accounts”, even with External off; agentZ reads only those sessions in the own home. The rest of that home is External.',
      good: 'All of agentZ’s work counts by default.', cost: 'Reads the own home even with External off, if only those sessions.',
      mock: () => frame(`<div style="padding:14px 16px">${usBreakdownHead('Account')}${usBreakdownTable(Object.assign([...US_STATS.accounts.slice(0, 2).map(([agent, name, cost, tokens]) => ({ name, icon: usGlyph(agent, 14), cost, tokens, hit: 89, color: US_AGENTS[agent].color })), { name: `Own login ${usMuted('· before accounts')}`, icon: usGlyph('claude', 14), cost: 96.4, tokens: 141, hit: 85, color: '#d19a66' }], { head: 'Account' }), { limit: 3 })}</div>`, { w: 640, h: 200 }),
    },
  ],
});

// 18. External in the Usage view.
TOPICS.push({
  id: 'external-usage', section: 'External usage', title: 'External in the Usage view',
  size: 'medium', rec: 'A',
  ask: 'Does the Usage view show anything for the agents’ own logins?',
  now: 'Usage shows the accounts agentZ keeps, each read by its agent’s reader (<code>accounts/readers.rs</code>). Every reader runs the agent’s CLI (<code>auth status</code>, <code>get_usage</code>, the app-server, <code>agy usage</code>) or sends its stored key; doing that with the own login would be agentZ using it, which “Every login is agentZ’s” rules out. The usage round’s External account row, tagged “Outside”, went with the External account.',
  options: [
    {
      key: 'A', name: 'A row that says it isn’t read', from: 'new',
      desc: 'With an agent’s External on, its table ends in a muted row: External, its machines, “Not read: agentZ doesn’t use this login.” and the vendor’s Usage page ↗. No limits, and nothing counted into “All N accounts”.',
      good: 'Says the limits you see aren’t the whole picture.', cost: 'A row with no numbers.',
      mock: () => usDedupeFrame(usTableShell('claude', usRowHead(usWork, `Max 20x${usMachineTags(usWork.machines)}`) + `<div class="row" style="height:46px;padding:0 14px;border-top:1px solid var(--bv);color:var(--mu)"><span style="width:20px;height:20px;border-radius:50%;border:1px dashed var(--ph);display:inline-grid;place-items:center">${ic('external', 'xs')}</span><div class="grow" style="margin-left:10px"><div class="row g2" style="font-size:13px">${usExternalTag()}<span class="xs">Not read: agentZ doesn’t use this login.</span></div><div class="row g2 xs" style="color:var(--ph);margin-top:3px">${usMachineTags(['This Mac', 'devbox1'])}</div></div><span class="sm ac">Usage page ↗</span></div>`)),
    },
    {
      key: 'B', name: 'Nothing', from: 'Today',
      desc: 'Usage stays about agentZ’s accounts; External is a Stats thing only.',
      good: 'Nothing that looks like a limit and isn’t.', cost: 'Usage looks complete when it isn’t.',
      mock: () => usDedupeFrame(usTableShell('claude', usRowHead(usWork, `Max 20x${usMachineTags(usWork.machines)}`) + usRowHead(US_ACCOUNTS[1], `Pro${usMachineTags(['This Mac'])}`))),
    },
    {
      key: 'C', name: 'Its tokens in each window', from: 'new, from the history Stats reads',
      desc: 'A’s row, with what External used from its history in each window’s span: “1.9M tokens in the last 5 hours”, “14.2M this week”. No % left, since its limit isn’t known.',
      good: 'Explains an account running low from use elsewhere, if it’s the same login.', cost: 'Numbers in a table of percentages; windows are guessed from their lengths.',
      mock: () => usDedupeFrame(usTableShell('claude', usRowHead(usWork, `Max 20x${usMachineTags(usWork.machines)}`) + `<div class="row" style="height:46px;padding:0 14px;border-top:1px solid var(--bv);color:var(--mu)"><span style="width:20px;height:20px;border-radius:50%;border:1px dashed var(--ph)"></span><div class="grow" style="margin-left:10px">${usExternalTag()}<div class="row g2 xs" style="color:var(--ph);margin-top:3px">${usMachineTags(['This Mac', 'devbox1'])}</div></div><span style="width:130px;margin-left:18px" class="sm">1.9M tokens</span><span style="width:130px;margin-left:18px" class="sm">14.2M tokens</span></div>`)),
    },
  ],
});
