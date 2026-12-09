// Usage and Stats, part 4: what both views need: filters, the prices note, states, extras.

const usHeadFrame = (inner, { h = 200 } = {}) => frame(`<div class="col" style="height:100%">${inner}</div>`, { w: 980, h });
const usMenu = (items, style) => `<div class="menu" style="${style}">${items.map((item) => item === '—' ? '<div class="hr"></div>' : `<div class="it ${item.hl ? 'hl' : ''}">${item.check ? ic('check', 'xs') : '<span style="width:12px"></span>'}${item.icon ? ic(item.icon, 'xs') : ''}${item.label}${item.kb ? `<span class="kb">${item.kb}</span>` : ''}</div>`).join('')}</div>`;

// 11. Machine and agent filters.
TOPICS.push({
  id: 'filters', section: 'Both views', title: 'Machine and agent filters',
  size: 'wide', rec: 'A',
  ask: 'How do you narrow to one machine, or leave out an agent?',
  now: 'Settings › Usage has the Agents page’s machine picker in its header: one machine at a time. t3code’s Usage header is a breadcrumb: Usage › its environment menu (All environments, or a pick of them, each with its status: Scanning…, Unavailable, Update required; and Model prices) › its provider menu (All providers, ticking providers off).',
  options: [
    {
      key: 'A', name: 'Breadcrumb menus', from: 't3code’s UsageEnvironmentFilter and UsageProviderFilter',
      desc: 'After the view’s name, “All machines ⌄” and (on Stats) “All agents ⌄”, each a menu of ticks: All, then every machine with its icon and state (Scanning…, Can’t be reached, Update required), or every agent. Picks are kept.',
      good: 't3code’s, and short in the header.', cost: 'What’s left out shows only as the menu’s label (“2 machines”).',
      mock: () => usHeadFrame(usStatsHead() + usMenu([{ label: 'All machines', check: true }, '—', { label: 'This Mac', icon: 'laptop', check: true }, { label: 'devbox1', icon: 'server', check: true, hl: true }, { label: 'proton · Scanning…', icon: 'server', check: true }], 'left:150px;top:44px'), { h: 210 }),
    },
    {
      key: 'B', name: 'Toggle chips', from: 'new',
      desc: 'A row of chips under the header, one per machine and one per agent, each on or off; a click turns one off, a double click keeps only it.',
      good: 'What’s in and out is always in view.', cost: 'A row of its own; many chips with five agents and three machines.',
      mock: () => usHeadFrame(usStatsHead() + `<div class="row g2" style="padding:10px 18px;border-bottom:1px solid var(--b)">${US_MACHINES.map((machine, index) => `<span class="chip" style="${index < 2 ? 'color:var(--t);border-color:var(--b);background:var(--sel)' : ''}">${ic(machine === 'This Mac' ? 'laptop' : 'server', 'xs')}${machine}</span>`).join('')}<span style="width:12px"></span>${US_ORDER.map((agent, index) => `<span class="chip" style="${index !== 3 ? 'color:var(--t);background:var(--sel)' : ''}">${usDot(US_AGENTS[agent].color, 7)}${US_AGENTS[agent].name}</span>`).join('')}</div>`, { h: 120 }),
    },
    {
      key: 'C', name: 'One machine at a time', from: 'Today’s machine picker (Settings)',
      desc: 'As Settings: a machine picker at the header’s right, one machine shown at a time, This Mac first; All machines first in it.',
      good: 'Like the rest of Settings.', cost: 'Comparing machines is switching back and forth.',
      mock: () => usHeadFrame(usHead({ left: `${usSwitch('Stats')}`, right: `${usSeg(['24h', '7d', '30d', '90d'], '30d')}${usDrop(`${ic('server', 'xs mu')} All machines`)}` }) + usMenu([{ label: 'All machines', check: true }, '—', { label: 'This Mac', icon: 'laptop' }, { label: 'devbox1', icon: 'server' }, { label: 'proton', icon: 'server' }], 'right:44px;top:44px'), { h: 210 }),
    },
    {
      key: 'D', name: 'Filters in the breakdown', from: 'new',
      desc: 'No filters in the header: the Machine and Agent breakdowns have a tick per row, and unticking one takes it out of everything above.',
      good: 'No extra controls.', cost: 'The filter lives far down the page.',
      mock: () => frame(`<div style="padding:14px 16px">${usBreakdownHead('Machine')}${usBreakdownTable(usMachineRows(), { limit: 3 }).replace(/<span style="width:22px" class="xs">(\d)<\/span>/g, (match, number) => `<span style="width:22px"><span style="width:14px;height:14px;border-radius:4px;display:inline-grid;place-items:center;${number === '3' ? 'border:1px solid var(--b)' : 'background:var(--ac);color:#1b1f26'}">${number === '3' ? '' : ic('check', 'xs')}</span></span>`)}</div>`, { w: 640, h: 200 }),
    },
  ],
});

// 12. The prices note.
const usNoteFrame = (inner, { h = 170 } = {}) => frame(`<div style="padding:16px 18px;position:relative;height:100%">${inner}</div>`, { w: 640, h });
TOPICS.push({
  id: 'cost-note', section: 'Both views', title: 'Saying the cost isn’t a bill',
  size: 'medium', rec: 'A',
  ask: 'Subscriptions don’t bill by token. How does the page say what its dollars are?',
  now: 'Nothing yet. t3code writes “API estimate” after the total’s sessions, with ⓘ for the share it couldn’t price, and its docs say estimates reflect API-equivalent rates, not your subscription bill.',
  options: [
    {
      key: 'A', name: '“API estimate” with ⓘ', from: 't3code’s UsagePage',
      desc: '“412 sessions · API estimate ⓘ” under the total; ⓘ says: “What these tokens would cost at the vendors’ API prices, not what your plans bill. 52M tokens of swe-2 have no price.”',
      good: 'Says it once, where the number is.', cost: 'Easy to read past.',
      mock: () => usNoteFrame(`${usBigTotal()}<div class="pop" style="left:120px;top:96px;width:360px;padding:8px 10px;font-size:12px;line-height:17px">What these tokens would cost at the vendors’ API prices, not what your plans bill. 52M tokens of swe-2 have no price.</div>`),
    },
    {
      key: 'B', name: 'In the label', from: 'new',
      desc: 'The figure’s own label says it: “API-equivalent cost” over the total, and the Cost column is “API cost”.',
      good: 'Can’t be missed.', cost: 'Longer labels everywhere.',
      mock: () => usNoteFrame(usFigure('API-equivalent cost', US_STATS.cost, { size: 34, sub: '412 sessions · not what your plans bill' })),
    },
    {
      key: 'C', name: 'A note at the foot', from: 'new',
      desc: 'A muted line at the bottom of the page: “Costs are API-equivalent estimates from published prices, not your bill. Prices from LiteLLM, updated Dec 10.”',
      good: 'Room to say where prices come from.', cost: 'Below the fold.',
      mock: () => usNoteFrame(`${usBigTotal({ note: false })}<div class="xs" style="position:absolute;left:18px;bottom:14px;color:var(--ph)">Costs are API-equivalent estimates from published prices, not your bill. Prices from LiteLLM, updated Dec 10.</div>`),
    },
  ],
});

// 13. Loading, partial and empty.
TOPICS.push({
  id: 'states', section: 'Both views', title: 'Loading, partial and empty',
  size: 'wide', rec: 'A',
  ask: 'The first scan of a machine’s history takes a while, and a machine may be offline. What shows meanwhile?',
  now: 'Nothing yet. t3code dims the figures that are still coming, says “Totals are partial while selected environments scan.”, marks each environment in its menu (Scanning…, Refreshing…, Unavailable, Update required), counts a transcript folder two environments share once (“Counted once across environments sharing a transcript directory”), and says “No activity in this window.” in an empty table.',
  options: [
    {
      key: 'A', name: 'Dimmed figures and a line', from: 't3code’s usageLoadingState',
      desc: 'Figures still coming are dimmed; a line under the header says “Totals are partial while proton scans.” or “devbox1 can’t be reached; its usage isn’t counted.” An empty range says “No usage in the past 24 hours.” in the table.',
      good: 'Shows what’s there at once, and says what’s missing.', cost: 'Numbers move as scans finish.',
      mock: () => usSheetFrame(usStatsHead() + `<div class="row g2 xs" style="padding:8px 18px;color:var(--mu);border-bottom:1px solid var(--bv)"><span class="spin"></span>Totals are partial while proton scans. · <span style="color:var(--warn)">devbox1 can’t be reached; its usage isn’t counted.</span></div>` + usBody(`<div class="row" style="gap:28px;align-items:flex-start"><div style="width:250px;opacity:.55">${usBigTotal()}${usAgentList()}</div><div class="grow" style="opacity:.7">${usH2('Daily cost')}${usBars({ w: 600, h: 210 })}</div></div>`), { h: 420 }),
    },
    {
      key: 'B', name: 'Placeholders until done', from: 'new, skeleton screens',
      desc: 'Grey bars stand in for every figure, the chart and the table until every machine has answered (or failed), then the page appears whole.',
      good: 'Numbers never move under you.', cost: 'A slow machine holds up the rest.',
      mock: () => usSheetFrame(usStatsHead() + usBody(`<div class="row" style="gap:28px;align-items:flex-start"><div style="width:250px">${['70%', '40%', '90%', '85%', '80%', '75%'].map((width, index) => `<div style="height:${index ? 14 : 34}px;width:${width};border-radius:5px;background:rgba(255,255,255,.07);margin-bottom:${index ? 14 : 18}px"></div>`).join('')}</div><div class="grow"><div style="height:14px;width:120px;border-radius:5px;background:rgba(255,255,255,.07);margin-bottom:10px"></div><div style="height:210px;border-radius:8px;background:rgba(255,255,255,.05)"></div></div></div>`), { h: 420 }),
    },
    {
      key: 'C', name: 'A status per machine', from: 'herdr’s machine states',
      desc: 'A strip under the header with each machine and its state: ✓ This Mac · read just now, ⟳ proton · scanning 1,240 files, ⚠ devbox1 · can’t be reached (2h ago). Figures show as they arrive.',
      good: 'Exactly which machine is behind.', cost: 'A strip that’s noise once all are done.',
      mock: () => usSheetFrame(usStatsHead() + `<div class="row g3 xs" style="padding:8px 18px;border-bottom:1px solid var(--bv);color:var(--mu)"><span class="row g1 okc">${ic('check', 'xs')}This Mac · read just now</span><span class="row g1"><span class="spin"></span>proton · scanning 1,240 files</span><span class="row g1 warnc">${ic('warn', 'xs')}devbox1 · can’t be reached (last read 2h ago)</span></div>` + usBody(`<div class="row" style="gap:28px;align-items:flex-start"><div style="width:250px">${usBigTotal()}${usAgentList()}</div><div class="grow">${usH2('Daily cost')}${usBars({ w: 600, h: 210 })}</div></div>`), { h: 420 }),
    },
  ],
});

// 14. Extras t3code has.
TOPICS.push({
  id: 'extras', section: 'Both views', title: 'What else t3code’s page has',
  size: 'medium', type: 'multi', rec: 'ABD',
  ask: 'Which of these, from t3code’s Usage page, should agentZ’s views have?',
  now: 'Nothing yet. t3code’s Usage page has keys (<code>usageShortcuts.ts</code>), a Refresh button, Model prices to set a price or map a model to another (<code>UsagePriceOverrides.tsx</code>), and remembers its range and tab (<code>usagePagePreferences.ts</code>).',
  options: [
    {
      key: 'A', name: 'Keys', from: 't3code’s usageShortcuts.ts',
      desc: 'C and T switch Cost and Tokens, Cmd-Shift-1 to 4 pick 24h, 7d, 30d, 90d, U and S switch Usage and Stats (t3code’s L is Limits), Esc closes; listed in the shortcuts sheet (Cmd-/).',
      mock: () => frame(`<div style="padding:14px 16px;font-size:13px">${[['Cost · Tokens', 'C · T'], ['Past 24h · 7 · 30 · 90 days', '⌘⇧1 – ⌘⇧4'], ['Usage · Stats', 'U · S'], ['Close', 'Esc']].map(([label, keys]) => `<div class="row" style="height:28px"><span class="grow">${label}</span>${keys.split(' ').map((key) => key === '·' || key === '–' ? `<span style="color:var(--ph);margin:0 4px">${key}</span>` : keycap(key)).join('')}</div>`).join('')}</div>`, { w: 360, h: 140 }),
    },
    {
      key: 'B', name: 'Refresh', from: 't3code’s RefreshIcon button',
      desc: 'A ↻ in the header: Usage reads every account again (Refresh Usage), Stats asks every machine to rescan now instead of using its last scan; it spins while they work.',
      mock: () => frame(`<div class="row g2" style="padding:12px 14px">${usSeg(['24h', '7d', '30d', '90d'], '30d')}${usSeg(['Cost', 'Tokens'], 'Cost')}<span class="ibtn on">${ic('refresh', 'sm')}</span></div>`, { w: 360, h: 60 }),
    },
    {
      key: 'C', name: 'Set a model’s price', from: 't3code’s UsagePriceOverrides',
      desc: 'For a model with no published price (Devin’s swe-2): Set price in its dialog, per million input, output, cache read and cache write tokens, or Map to another model’s prices; kept on that machine’s server.',
      mock: () => frame(`<div style="padding:14px 16px;font-size:13px"><div class="row g2" style="margin-bottom:10px">${usGlyph('devin')}swe-2 <span class="xs" style="color:var(--warn)">Unpriced</span></div>${[['Input', '$1.25'], ['Output', '$10.00'], ['Cache read', '$0.13']].map(([label, value]) => `<div class="row" style="height:32px"><span class="grow mu">${label} per 1M</span><span class="field" style="height:26px;width:100px">${value}</span></div>`).join('')}<div class="row" style="height:32px"><span class="grow mu">or Map to</span>${usDrop('claude-sonnet-5-5')}</div></div>`, { w: 360, h: 190 }),
    },
    {
      key: 'D', name: 'Remember range and tab', from: 't3code’s usagePagePreferences.ts',
      desc: 'The range, Cost or Tokens, the breakdown and the filters are kept in the app’s settings, so the views open as they were left.',
      mock: () => frame(`<div class="row g2" style="padding:14px 16px;font-size:13px;color:var(--mu)">${ic('save', 'sm')}Opens on 30d · Cost · Breakdown by Agent</div>`, { w: 360, h: 60 }),
    },
  ],
});
