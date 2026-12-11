// Sidebar foot topics: a larger foot, and Usage and Stats as one sheet.

const upFootBtn = (icon, label, { on = false, w } = {}) => `<span class="row" style="height:32px;padding:0 10px;gap:8px;border-radius:7px;font-size:13px;color:${on ? 'var(--t)' : 'var(--mu)'};${on ? 'background:var(--hov)' : ''};${w ? `flex:${w}` : ''}">${ic(icon, 'sm')}<span>${label}</span></span>`;
const upFoot = (html, h = 44) => `<div style="height:${h}px;flex:none;border-top:1px solid var(--b);display:flex;align-items:center;gap:4px;padding:0 6px">${html}</div>`;

// A compact live summary of the current thread's agent: its tightest windows as mini bars.
const upMiniUsage = ({ agent = 'claude', windows = upClaudeOpus(), label = true } = {}) => `<span class="row" style="flex:1;min-width:0;height:32px;padding:0 10px;gap:8px;border-radius:7px;font-size:12px;color:var(--mu)">${upLogo(agent, 13)}${windows.map((w) => `<span class="row" style="gap:5px;flex:1;min-width:0">${label ? `<span class="ph" style="font-size:11px">${w.label === 'Weekly' ? 'Wk' : '5h'}</span>` : ''}${upBar(w.left, { h: 4 })}<span style="color:var(--t);font-size:11px">${w.left}%</span></span>`).join('')}</span>`;

TOPICS.push({
  id: 'foot-size', section: 'Sidebar foot', title: 'A larger sidebar foot',
  size: 'medium', rec: 'B',
  now: 'A 36 px row at the bottom of the sidebar with three 28 px icon buttons at its left: Settings (gear), Usage (gauge) and Stats (bars), each named only by its tooltip (design/usage-stats topic 1 A, from t3code’s SidebarUtilityItem). The rest of the row is empty.',
  nowImg: 'img/now-sidebar-foot.jpg',
  issues: ['Small targets with no labels; two separate buttons for what is now one sheet with tabs.'],
  options: [
    { key: 'A', name: 'Labeled buttons: Settings and Usage', from: 't3code SidebarUtilityItem, with labels',
      desc: 'A 44 px foot with two 32 px buttons, each with its icon and name: “Settings” and “Usage” (Stats folds into Usage, topic 9).',
      good: 'Plain and readable; bigger targets.',
      cost: 'No live information.',
      mock: () => upSidebar(upFoot(`${upFootBtn('settings', 'Settings')}${upFootBtn('gauge', 'Usage')}`), { h: 300 }) },
    { key: 'B', name: 'Settings gear + a live usage button', from: 'new (OpenUsage menu-bar summary)',
      desc: 'A 44 px foot: the Settings gear as a 32 px button, then one wide Usage button filling the rest, showing the current thread’s agent icon and its pool’s 5-hour and Weekly as mini bars with % (the panel’s numbers, topic 3). A click opens the Usage sheet; it turns amber or red with the tiers.',
      good: 'One glance at the bottom says how much room the agent you’re using has; big target.',
      cost: 'Follows the selected thread, so it changes as you switch threads.',
      mock: () => upSidebar(upFoot(`<span class="ibtn" style="width:32px;height:32px">${ic('settings', 'sm')}</span>${upMiniUsage()}`), { h: 300 }) },
    { key: 'C', name: 'Every agent’s tightest % as chips', from: 'herdr status bar',
      desc: 'The foot shows the gear, then one chip per agent with usage: its icon and tightest % (“✻ 28%  ▲ 34%  D 4%”); a click opens Usage at that agent.',
      good: 'All agents at once.',
      cost: 'Doesn’t follow the model’s pool; crowded with many accounts.',
      mock: () => upSidebar(upFoot(`<span class="ibtn" style="width:32px;height:32px">${ic('settings', 'sm')}</span>${[['claude', 28], ['antigravity', 34], ['devin', 4]].map(([a, l]) => `<span class="row g1" style="height:26px;padding:0 8px;border-radius:13px;border:1px solid var(--b);font-size:12px">${upLogo(a, 12)}${upPct(l)}</span>`).join('')}`), { h: 300 }) },
    { key: 'D', name: 'Two rows: live meters over labeled buttons', from: 'new',
      desc: 'A 76 px foot: the current agent’s two windows as full-width panel meters, under them “Settings” and “Usage” labeled buttons.',
      good: 'Most information; clear actions.',
      cost: 'Takes two thread rows of height from the list.',
      mock: () => upSidebar(`<div style="flex:none;border-top:1px solid var(--b);padding:4px 0 6px">${upClaudeOpus().map((w) => upMeter(w.label, w.left, { labelW: 52 })).join('')}<div class="row" style="gap:4px;padding:2px 6px 0">${upFootBtn('settings', 'Settings', { w: 1 })}${upFootBtn('gauge', 'Usage', { w: 1 })}</div></div>`, { h: 320 }) },
    { key: 'E', name: 'Bigger icons only', from: 'today, scaled',
      desc: 'Keep three icon buttons, at 36 px in a 48 px foot, with Usage and Stats merged into one gauge.',
      good: 'Least change.',
      cost: 'Still no labels or numbers.',
      mock: () => upSidebar(upFoot(`<span class="ibtn" style="width:36px;height:36px">${ic('settings')}</span><span class="ibtn" style="width:36px;height:36px">${ic('gauge')}</span>`, 48), { h: 300 }) },
  ],
});

TOPICS.push({
  id: 'merge-sheet', section: 'Sidebar foot', title: 'Usage and Stats as one sheet',
  size: 'wide', rec: 'A',
  now: 'Two sheets, opened by two foot buttons, joined by a “Limits | Activity & Cost” switch in each header: Usage (titled “Usage › All machines”, agent cards with pooled % and account rows) and Stats (titled “Stats › All machines › All agents”, range, Cost | Tokens, tiles, chart, cost by type, breakdown). Each keeps its own machine filter. (Stats is empty in the render: the test client has no server.)',
  nowImg: 'img/now-usage-sheet.jpg',
  issues: ['Two names (Usage, Stats) and two headers for one place; filters don’t carry over.'],
  options: [
    { key: 'A', name: 'One scrolling “Usage” page: Limits, then Activity', from: 't3code UsagePage (limits section above charts and table)',
      desc: 'One sheet called Usage with one header (machines, agents, range, Cost | Tokens, refresh). It scrolls: Limits (the agent cards) first, then Activity (tiles, chart, cost by type, breakdown). A small section nav “Limits · Activity” in the header jumps between them. The agents filter applies to both.',
      good: 'One place, one set of filters; limits first as they’re checked most.',
      cost: 'Activity is below the fold.',
      mock: () => upSheet(`<b style="font-size:16px">Usage</b><span class="row" style="gap:12px;font-size:13px"><span style="color:var(--t);border-bottom:2px solid var(--ac);padding-bottom:2px">Limits</span><span class="mu">Activity</span></span>${upChip('All agents')}${upChip('24h')}${upChip('Cost | Tokens')}`, `<div style="max-width:960px;margin:0 auto;padding:16px 20px;display:flex;flex-direction:column;gap:12px"><div class="ph" style="font-size:12px;font-weight:600;letter-spacing:.04em">LIMITS</div>${upLimitsCards()}<div class="ph" style="font-size:12px;font-weight:600;letter-spacing:.04em;margin-top:6px">ACTIVITY · 24H</div>${upStatTiles()}${upChart(110)}</div>`, { h: 760 }) },
    { key: 'B', name: 'One sheet, three tabs: Overview · Limits · Activity', from: 'Zed settings window tabs',
      desc: 'One Usage sheet with tabs in its header; Overview pairs each agent’s tightest limit with its 24h cost in one compact table, Limits and Activity are today’s two pages.',
      good: 'A summary page that ties limits and spend.',
      cost: 'Still two full pages behind tabs, plus a third.',
      mock: () => upSheet(`<b style="font-size:16px">Usage</b><span class="row" style="border:1px solid var(--b);border-radius:6px;overflow:hidden;font-size:12px"><span style="padding:3px 10px;background:var(--bsel);color:var(--ac)">Overview</span><span style="padding:3px 10px">Limits</span><span style="padding:3px 10px">Activity</span></span>`, `<div style="max-width:960px;margin:0 auto;padding:16px 20px;display:flex;flex-direction:column;gap:12px">${upStatTiles()}${upCard(`${[['claude', 'Weekly 28%', 28, '$112.80'], ['antigravity', 'Weekly · Gemini 34%', 34, '$18.50'], ['devin', 'Weekly 4% (best of 3)', 4, '$164.20']].map(([a, t, l, c]) => `<div class="row" style="height:48px;padding:0 14px;gap:12px;border-bottom:1px solid rgba(255,255,255,.06);font-size:13px">${upLogo(a, 16)}<span style="width:170px">${UP[a].name}</span><span style="width:200px">${upBar(l, { h: 6 })}</span><span class="mu grow">${t}</span><b>${c}</b><span class="ph">24h</span></div>`).join('')}`)}</div>`, { h: 560 }) },
    { key: 'C', name: 'Two columns: limits beside activity', from: 'new',
      desc: 'One sheet, no tabs: a 380 px column of compact limit cards on the left, the stats on the right.',
      good: 'Everything at once on a wide window.',
      cost: 'Both halves cramped at the sheet’s 1020 px.',
      mock: () => upSheet('<b style="font-size:16px">Usage</b>', `<div style="display:grid;grid-template-columns:380px 1fr;gap:14px;padding:16px">${`<div style="display:flex;flex-direction:column;gap:10px">${[['claude', upClaudeOpus()], ['antigravity', upAgyPool(0).windows], ['devin', [{ label: 'Weekly', left: 4, reset: '1d 13h' }]]].map(([a, ws]) => upCard(`<div class="row g1" style="font-size:13px;font-weight:600;margin-bottom:4px">${upLogo(a, 14)} ${UP[a].name}</div>${ws.map((w) => upMeter(w.label, w.left).replace('padding:0 12px', 'padding:0')).join('')}`, 'padding:10px 12px')).join('')}</div>`}<div style="display:flex;flex-direction:column;gap:10px">${upStatTiles()}${upChart(120)}${upBreakdown(2)}</div></div>`, { h: 600 }) },
    { key: 'D', name: 'Agent list on the left, one agent’s limits and spend on the right', from: 'Zed settings window (nav + page)',
      desc: 'A left list (All agents, Claude Agent, Google Antigravity, Devin, each with its tightest %); the right shows the chosen agent’s limits on top and its activity under them. “All agents” is A’s page.',
      good: 'Per agent, limits and cost sit together.',
      cost: 'Comparing agents takes clicks.',
      mock: () => upSheet('<b style="font-size:16px">Usage</b>', `<div style="display:flex;height:100%"><div style="width:220px;border-right:1px solid var(--b);padding:10px 6px">${[['All agents', null, ''], ['Claude Agent', 'claude', 28], ['Google Antigravity', 'antigravity', 34], ['Devin', 'devin', 4]].map(([n, a, l], i) => `<div class="row" style="height:32px;padding:0 10px;gap:8px;border-radius:6px;font-size:13px;${i === 1 ? 'background:var(--sel)' : ''}">${a ? upLogo(a, 13) : ic('layers', 'sm')}<span class="grow trunc">${n}</span>${l !== '' ? upPct(l) : ''}</div>`).join('')}</div><div style="flex:1;padding:16px;display:flex;flex-direction:column;gap:12px">${upLimitsCard('claude', { cells: UP.claude.windows.map((w) => [w.label, w.left, `Resets in ${w.reset}`]) })}${upChart(110)}${upBreakdown(2)}</div></div>`, { h: 600 }) },
  ],
});
