// Usage and Stats, part 3: the Stats view (tokens, cost, cache over time).

const usStatsFrame = (body, head = usStatsHead()) => usSheetFrame(head + body, { h: 760 });
const usBreakdownHead = (on) => usH2('Breakdown', usSeg(['Model', 'Agent', 'Account', 'Machine', 'Project', 'Day'], on));

// 6. The Stats view.
TOPICS.push({
  id: 'stats-view', section: 'Stats', title: 'The Stats view',
  size: 'wide', rec: 'A',
  ask: 'Tokens, cost and cache for the past 24 hours to 90 days, across every machine: how is the page laid out?',
  now: 'Nothing yet. agentZ shows a thread’s context fill and, from ACP, a turn’s cost while it runs, but keeps no history of tokens or cost. t3code’s Usage page (<code>UsagePage.tsx</code>): the range (Past 24h, 7 days, 30 days, 90 days) and Cost | Tokens | Limits in its header; a big total with its sessions and “API estimate”, a line per provider with its share, and the daily (hourly for 24h) chart beside them; Totals (Processed tokens, Cached input, Uncached input, Output, Cache savings); Tokens or Cost by type; a Breakdown table by Model or Day. <code>npx ccusage</code> prints a table of days with Input, Output, Cache Create, Cache Read, Total Tokens and Cost.',
  options: [
    {
      key: 'A', name: 't3code’s page, more breakdowns', from: 't3code’s UsagePage',
      desc: 't3code’s layout: the total, “412 sessions · API estimate ⓘ” and a line per agent at the left, the daily chart at the right; then Totals, cost by type, and the Breakdown table, whose switch adds agentZ’s Agent, Account, Machine and Project to t3code’s Model and Day, with a Cache hit column.',
      good: 'The model the round follows, with the breakdowns you asked for.', cost: 'Long: the breakdown starts below the fold at 620 px.',
      mock: () => usStatsFrame(usBody(`<div class="row" style="gap:28px;align-items:flex-start"><div style="width:250px">${usBigTotal()}${usAgentList()}</div><div class="grow">${usH2('Daily cost')}${usBars({ w: 600, h: 210 })}<div style="margin-top:8px">${usLegend()}</div></div></div><div style="margin-top:12px">${usH2('Totals')}${usTotalsRow({ hit: true })}</div><div style="margin-top:16px">${usShare('Cost by type', US_COST_TYPES, { w: '620px' })}</div><div style="margin-top:16px">${usBreakdownHead('Model')}${usBreakdownTable(usModelRows(), { limit: 4 })}</div>`)),
    },
    {
      key: 'B', name: 'ccusage’s table', from: 'ccusage (npx ccusage daily)',
      desc: 'A table of days, newest first: Date, Models, Input, Output, Cache create, Cache read, Total tokens, Cost; a Total row at the foot. A Daily | Weekly | Monthly | Sessions switch regroups it, as ccusage’s commands do.',
      good: 'Every number at once, as the CLI people know.', cost: 'No picture of the trend; agents and machines only through the filters.',
      mock: () => usStatsFrame(usBody(`<div class="row" style="margin-bottom:10px">${usSeg(['Daily', 'Weekly', 'Monthly', 'Sessions'], 'Daily')}</div><div style="font-size:12px;font-variant-numeric:tabular-nums;border:1px solid var(--b);border-radius:8px;overflow:hidden"><div class="row" style="height:28px;padding:0 12px;color:var(--mu);border-bottom:1px solid var(--b)"><span style="width:80px">Date</span><span class="grow">Models</span>${['Input', 'Output', 'Cache create', 'Cache read', 'Total', 'Cost'].map((head) => `<span style="width:88px;text-align:right">${head}</span>`).join('')}</div>${US_DAYS.slice().reverse().slice(0, 13).map((day, index) => {
        const cost = US_ORDER.reduce((sum, agent) => sum + day[agent], 0);
        const tokens = cost * 1.45;
        return `<div class="row" style="height:32px;padding:0 12px;border-bottom:1px solid var(--bv)"><span style="width:80px">${US_DAY_LABELS[29 - index]}</span><span class="grow row g1" style="color:var(--mu)">${['claude', 'codex', 'devin'].filter((agent) => day[agent] > 0.5).map((agent) => usGlyph(agent, 13)).join('')}<span class="trunc" style="margin-left:4px">opus-5-5, gpt-5.5-codex${day.devin > 0.5 ? ', sonnet-5-5' : ''}</span></span>${[tokens * 0.053, tokens * 0.017, tokens * 0.06, tokens * 0.87, tokens].map((value) => `<span style="width:88px;text-align:right">${value.toFixed(1)}M</span>`).join('')}<span style="width:88px;text-align:right">$${cost.toFixed(2)}</span></div>`;
      }).join('')}<div class="row" style="height:32px;padding:0 12px;font-weight:600"><span style="width:80px">Total</span><span class="grow"></span>${['98.4M', '31.6M', '112M', '1.62B', '1.86B', '$1,284.37'].map((value) => `<span style="width:88px;text-align:right">${value}</span>`).join('')}</div></div>`)),
    },
    {
      key: 'C', name: 'Tiles, chart, breakdowns', from: 'new, dashboard tiles',
      desc: 'Four tiles across the top: Cost (API estimate), Tokens, Cache hit rate and Sessions, each with its change from the period before; the daily chart under them; then the Breakdown table and its switch.',
      good: 'The four numbers that matter first, equal weight.', cost: 'Tiles are a dashboard look t3code doesn’t have; “change from before” needs twice the history.',
      mock: () => usStatsFrame(usBody(`<div class="row" style="gap:12px">${[['Cost · API estimate', US_STATS.cost, '+18% vs Oct 12 – Nov 10'], ['Tokens', US_STATS.tokens, '+22%'], ['Cache hit rate', US_STATS.hit, '+2 points'], ['Sessions', '412', '+31']].map(([label, value, sub]) => `<div style="flex:1;border:1px solid var(--b);border-radius:8px;padding:10px 12px;background:var(--panel)">${usFigure(label, value, { size: 22, sub })}</div>`).join('')}</div><div style="margin-top:16px">${usH2('Daily cost', usLegend())}${usBars({ w: 930, h: 200 })}</div><div style="margin-top:14px">${usBreakdownHead('Agent')}${usBreakdownTable(usAgentRows(), { limit: 5 })}</div>`)),
    },
    {
      key: 'D', name: 'One table, grouped by', from: 'new',
      desc: 'The chart across the top, then one table with “Group by Agent ⌄” (Agent, Model, Account, Machine, Project, Day); each row has a share bar, its own little chart of the days, cost, tokens and cache hit. Totals are the table’s foot.',
      good: 'One thing to read; each row shows its trend.', cost: 'Totals by type and cache savings fall away.',
      mock: () => usStatsFrame(usBody(`${usBars({ w: 930, h: 190 })}<div class="row" style="margin:14px 0 8px;font-size:13px">Group by&nbsp;${usDrop('Agent')}<span class="grow"></span>${usLegend()}</div><div style="font-size:13px">${US_STATS.agents.map((agent) => `<div class="row g3" style="height:44px;border-bottom:1px solid var(--bv)">${usGlyph(agent.id)}<span style="width:160px">${US_AGENTS[agent.id].name}</span><span style="width:160px">${usBar((agent.cost / 968.2) * 100, US_AGENTS[agent.id].color, { h: 6 })}</span><span style="width:180px">${usSpark(agent.id)}</span><span class="grow"></span><span style="width:90px;text-align:right">${usMoney(agent.cost)}</span><span style="width:70px;text-align:right;color:var(--mu)">${usTokens(agent.tokens)}</span><span style="width:60px;text-align:right;color:var(--mu)">${agent.hit}%</span></div>`).join('')}<div class="row" style="height:36px;font-weight:600"><span class="grow">All agents</span><span style="width:90px;text-align:right">${US_STATS.cost}</span><span style="width:70px;text-align:right">${US_STATS.tokens}</span><span style="width:60px;text-align:right">${US_STATS.hit}</span></div></div>`)),
    },
    {
      key: 'E', name: 'Calendar first', from: 'GitHub’s contribution graph',
      desc: 'A 90-day calendar of squares shaded by the day’s cost (hover for the day), the totals beside it, then the top models and agents. The range picks the squares outlined.',
      good: 'Habits show at a glance: weekends, busy weeks.', cost: 'A day’s number needs a hover; 24h has no calendar.',
      mock: () => usStatsFrame(usBody(`<div class="row" style="gap:28px;align-items:flex-start"><div><div class="row xs" style="gap:40px;color:var(--ph);margin:0 0 4px 22px"><span>Sep</span><span>Oct</span><span>Nov</span><span>Dec</span></div><div class="row" style="gap:3px;align-items:flex-start"><div class="col xs" style="gap:3px;color:var(--ph);width:18px"><span style="height:13px">M</span><span style="height:13px"></span><span style="height:13px">W</span><span style="height:13px"></span><span style="height:13px">F</span></div>${Array.from({ length: 13 }, (_, week) => `<div class="col" style="gap:3px">${Array.from({ length: 7 }, (_, day) => {
        const value = day >= 5 ? 0.15 + ((week * 7 + day) % 3) * 0.08 : 0.3 + (((week * 13 + day * 7) % 10) / 10) * 0.7;
        const inRange = week >= 9;
        return `<span style="width:13px;height:13px;border-radius:3px;background:rgba(116,173,232,${(value * 0.9).toFixed(2)});${inRange ? 'outline:1px solid rgba(255,255,255,.25)' : ''}"></span>`;
      }).join('')}</div>`).join('')}</div></div><div class="col" style="gap:14px">${usBigTotal()}${usTotalsRow({ hit: true }).replace('gap:28px', 'gap:18px;flex-wrap:wrap;width:520px')}</div></div><div class="row" style="gap:28px;margin-top:18px;align-items:flex-start"><div class="grow">${usH2('Top models')}${usBreakdownTable(usModelRows(), { limit: 5, hit: false })}</div><div style="width:300px">${usH2('Agents')}${usAgentList()}</div></div>`)),
    },
  ],
});

// 7. The chart over time.
const usChartFrame = (inner) => frame(`<div style="padding:14px 16px">${inner}</div>`, { w: 640, h: 300 });
TOPICS.push({
  id: 'stats-chart', section: 'Stats', title: 'The chart over time',
  size: 'medium', rec: 'B',
  ask: 'What does the chart beside the total draw?',
  now: 'Nothing yet. t3code’s <code>UsageProviderChart</code> draws a curved line per provider (the first filled under it), by day, or by hour for Past 24h, with a hover readout and a table for screen readers.',
  options: [
    {
      key: 'A', name: 'A line per agent', from: 't3code’s UsageProviderChart',
      desc: 'A line per agent in its color, by day (by hour for 24h); hovering a day shows each agent’s figure and the total.',
      good: 'Agents compared over time, as t3code.', cost: 'The total of a day isn’t drawn.',
      mock: () => usChartFrame(`${usH2('Daily cost', usLegend())}${usLines({ w: 600, h: 230 })}`),
    },
    {
      key: 'B', name: 'Stacked bars per agent', from: 'ccusage’s and most billing pages’ daily bars',
      desc: 'A bar a day, its height the day’s cost (or tokens), stacked by agent in their colors; hovering one lists the day’s agents with their figures.',
      good: 'The day’s total and its split in one bar.', cost: 'Small agents are thin slivers at the top.',
      mock: () => usChartFrame(`${usH2('Daily cost', usLegend())}${usBars({ w: 600, h: 230 })}<div class="pop" style="left:440px;top:70px;padding:8px 10px;font-size:12px;width:170px"><div style="margin-bottom:4px">Dec 3 · $61.20</div>${[['claude', '$47.10'], ['codex', '$11.40'], ['devin', '$2.70']].map(([agent, value]) => `<div class="row g1">${usDot(US_AGENTS[agent].color, 7)}${US_AGENTS[agent].name}<span class="grow"></span>${value}</div>`).join('')}</div>`),
    },
    {
      key: 'C', name: 'Stacked by token type', from: 't3code’s token types (usageBreakdown.ts)',
      desc: 'Bars stacked by kind of token: cache read, cache write, input, output, in t3code’s shades of the text color; the agents are the filter’s business.',
      good: 'Shows where the tokens go: mostly cache reads.', cost: 'Cache reads dwarf the rest; no agents in the picture.',
      mock: () => usChartFrame(`${usH2('Daily tokens', `<span class="row g3 xs" style="color:var(--mu)">${US_TOKEN_TYPES.map(([name, , color]) => `<span class="row g1">${usDot(color, 7)}${name}</span>`).join('')}</span>`)}${usBars({ w: 600, h: 230 }).replace(/#d19a66/g, 'rgba(220,224,229,.30)').replace(/#74ade8/g, 'rgba(220,224,229,.72)').replace(/#56b6c2/g, 'rgba(220,224,229,.55)').replace(/#a1c181/g, 'rgba(220,224,229,.95)').replace(/#b477cf/g, 'rgba(220,224,229,.95)')}`),
    },
    {
      key: 'D', name: 'Bars with the cache hit rate', from: 'new',
      desc: 'A plain bar a day for the total, with the day’s cache hit rate as a line on its own 0–100% scale at the right.',
      good: 'Shows when caching dropped and cost went up.', cost: 'Two scales on one chart.',
      mock: () => usChartFrame(`${usH2('Daily cost and cache hit rate')}<div style="position:relative">${usBars({ w: 600, h: 230, agents: ['claude'] }).replace(/#d19a66/g, 'rgba(116,173,232,.55)')}<svg width="600" height="208" style="position:absolute;left:0;top:0"><polyline fill="none" stroke="#dec184" stroke-width="1.8" points="${US_DAYS.map((day, index) => `${(36 + index * 18.8 + 6).toFixed(1)},${(((1 - (0.88 + 0.04 * Math.sin(index / 3) - (index > 13 && index < 17 ? 0.09 : 0))) / 0.3) * 208).toFixed(1)}`).join(' ')}"/><text x="560" y="18" fill="#dec184" font-size="11">89%</text></svg></div>`),
    },
    {
      key: 'E', name: 'Running total', from: 'new, a budget burn-up',
      desc: 'An area that climbs through the period to its total, an agent per band, with a dashed line for the same pace carried to the period’s end.',
      good: 'Answers “how much this month so far”.', cost: 'Day-to-day swings flatten out.',
      mock: () => usChartFrame(`${usH2('Cost so far', usLegend())}<svg width="600" height="230">${(() => {
        let running = US_ORDER.map(() => 0);
        const points = US_ORDER.map(() => []);
        US_DAYS.forEach((day, index) => {
          let base = 0;
          US_ORDER.forEach((agent, a) => { running[a] += day[agent]; base += running[a]; points[a].push([36 + index * 19, base]); });
        });
        const peak = points[points.length - 1][29][1];
        return US_ORDER.map((agent, a) => `<polygon fill="${US_AGENTS[agent].color}" opacity=".75" points="${points[a].map(([x, y]) => `${x},${210 - (y / peak) * 190}`).join(' ')} ${a ? points[a - 1].slice().reverse().map(([x, y]) => `${x},${210 - (y / peak) * 190}`).join(' ') : `${36 + 29 * 19},210 36,210`}"/>`).reverse().join('') + `<text x="0" y="24" fill="#878a98" font-size="11">$1,284</text><text x="36" y="226" fill="#878a98" font-size="11">Nov 11</text><text x="520" y="226" fill="#878a98" font-size="11">Dec 10</text>`;
      })()}</svg>`),
    },
  ],
});

// 8. Cost and tokens.
TOPICS.push({
  id: 'stats-metric', section: 'Stats', title: 'Cost and tokens',
  size: 'medium', rec: 'A',
  ask: 'Does the page show cost or tokens, or both?',
  now: 'Nothing yet. t3code’s header has Cost | Tokens (and Limits): the total, the agents’ lines, the chart and the breakdown’s bars follow it, the other figure shown small beside each (“75% of cost · 1.41B tokens”). Keys C and T switch.',
  options: [
    {
      key: 'A', name: 'Cost | Tokens switch', from: 't3code’s metric tabs (usageShortcuts.ts)',
      desc: 'Cost | Tokens in the header, Cost first; the total, the agents’ lines, the chart and the bars follow it, the other figure small under each. Remembered between visits.',
      good: 'One clear number; t3code’s behavior.', cost: 'One click to see the other.',
      mock: () => usChartFrame(`<div class="row" style="margin-bottom:12px"><span class="grow"></span>${usSeg(['Cost', 'Tokens'], 'Tokens')}</div><div class="row" style="gap:24px;align-items:flex-start"><div style="width:250px">${usBigTotal({ metric: 'tokens' })}${usAgentList({ metric: 'tokens' }).split('<div style="margin-bottom:12px">').slice(0, 3).join('<div style="margin-bottom:12px">')}</div><div class="grow">${usBars({ w: 320, h: 170 }).replace(/\$(\d+)/g, '$1M')}</div></div>`),
    },
    {
      key: 'B', name: 'Both, side by side', from: 'ccusage (tokens and cost columns)',
      desc: 'No switch: two totals at the top (cost, tokens), and every list and table shows both columns; the chart draws cost.',
      good: 'Nothing hidden.', cost: 'Twice the numbers in every row.',
      mock: () => usChartFrame(`<div class="row" style="gap:40px;margin-bottom:14px">${usFigure('Cost · API estimate', US_STATS.cost, { size: 28 })}${usFigure('Tokens', US_STATS.tokens, { size: 28 })}</div>${usBreakdownTable(usAgentRows(), { limit: 3, hit: false })}`),
    },
    {
      key: 'C', name: 'Tokens, cost in small', from: 'new',
      desc: 'Tokens lead everywhere, since they’re what the agents report; the API estimate shows small beside each figure.',
      good: 'Avoids reading the estimate as a bill.', cost: 'Cost is what most people ask about.',
      mock: () => usChartFrame(`${usFigure('Tokens', US_STATS.tokens, { size: 34, sub: '≈ $1,284.37 at API prices' })}<div style="margin-top:14px">${US_STATS.agents.slice(0, 3).map((agent) => `<div class="row g2" style="height:30px;font-size:13px">${usGlyph(agent.id, 14)}${US_AGENTS[agent.id].name}<span class="grow"></span>${usTokens(agent.tokens)}<span class="xs" style="color:var(--ph);width:80px;text-align:right">≈ ${usMoney(agent.cost)}</span></div>`).join('')}</div>`),
    },
  ],
});

// 9. Cache.
const usCacheFrame = (inner) => frame(`<div style="padding:14px 16px">${inner}</div>`, { w: 640, h: 240 });
TOPICS.push({
  id: 'stats-cache', section: 'Stats', title: 'Cache',
  size: 'medium', rec: 'B',
  ask: 'How do cache reads, writes and the hit rate show?',
  now: 'Nothing yet. t3code’s Totals have Cached input, Uncached input and Cache savings (what the cache reads would have cost as plain input), a Tokens by type bar, and a model’s cache hit rate in its dialog (<code>cacheHitRate</code>: cache reads over all input, cache writes counting as misses). ccusage shows Cache Create and Cache Read columns.',
  options: [
    {
      key: 'A', name: 't3code’s totals and type bar', from: 't3code’s Totals and UsageShareBar',
      desc: 'Totals: Processed tokens, Cached input, Uncached input, Output, Cache savings; then Tokens by type (cache read, cache write, input, output). The hit rate only in a model’s dialog.',
      good: 't3code as it is.', cost: 'No hit rate to compare agents or models.',
      mock: () => usCacheFrame(`${usH2('Totals')}${usTotalsRow()}<div style="margin-top:18px">${usShare('Tokens by type', US_TOKEN_TYPES)}</div>`),
    },
    {
      key: 'B', name: 'A’s, with the hit rate', from: 't3code’s totals, its cacheHitRate as a figure and column',
      desc: 'A’s totals with Cache hit rate among them (89%), and a Cache hit column in every breakdown, by agent, model, account, machine or project, so a low one stands out.',
      good: 'Says where caching works and where it doesn’t.', cost: 'One more column.',
      mock: () => usCacheFrame(`${usH2('Totals')}${usTotalsRow({ hit: true })}<div style="margin-top:16px">${usBreakdownTable(usAgentRows(), { limit: 3 })}</div>`),
    },
    {
      key: 'C', name: 'A cache line', from: 'new',
      desc: 'One sentence under the total: “89% of input came from the cache, which saved $3,912.40 at API prices”, with the reads and writes in its tooltip.',
      good: 'Plain words; takes one line.', cost: 'No per-agent view.',
      mock: () => usCacheFrame(`${usBigTotal()}<div class="row g2" style="font-size:13px;color:var(--mu)">${ic('zap', 'sm')}<span><b style="color:var(--t)">89%</b> of input came from the cache, which saved <b style="color:var(--t)">$3,912.40</b> at API prices.</span></div><div class="pop" style="left:200px;top:150px;padding:8px 10px;font-size:12px">Cache read 1.62B · Cache write 112M · Uncached input 98.4M</div>`),
    },
  ],
});

// 10. A model's details.
TOPICS.push({
  id: 'stats-model', section: 'Stats', title: 'A model’s details',
  size: 'medium', rec: 'A',
  ask: 'What does clicking a row of the breakdown do?',
  now: 'Nothing yet. t3code’s model rows open <code>UsageModelDialog</code>: the model, its provider and share of cost, figures (Cost, Tokens, Per 1M tokens, Cache hit), Cost by type and Tokens by type, and Set price for one it can’t price.',
  options: [
    {
      key: 'A', name: 'A dialog', from: 't3code’s UsageModelDialog',
      desc: 'A dialog over the sheet: the model with its agent and “62% of cost”, then Cost, Tokens, Per 1M tokens and Cache hit; Cost by type and Tokens by type. A row of another breakdown (an agent, a machine) opens the same for it.',
      good: 'Everything about a row without leaving the page.', cost: 'One more layer over a sheet.',
      mock: () => frame(`<div style="padding:30px 60px">${`<div style="border:1px solid var(--b);border-radius:10px;background:var(--panel);box-shadow:0 24px 64px rgba(0,0,0,.55);padding:16px 18px"><div class="row g2" style="font-size:15px">${usGlyph('claude')}claude-opus-5-5<span class="grow"></span>${ic('x', 'sm mu')}</div><div class="xs" style="color:var(--ph);margin:3px 0 14px 26px">Claude Agent · 62% of cost</div><div class="row" style="gap:30px">${usFigure('Cost', '$802.40')}${usFigure('Tokens', '1.02B')}${usFigure('Per 1M tokens', '$0.79')}${usFigure('Cache hit', '92%')}</div><div style="margin-top:16px">${usShare('Cost by type', [['Cache read', 302, 'rgba(220,224,229,.30)', '$302.10'], ['Cache write', 188, 'rgba(220,224,229,.72)', '$188.40'], ['Input', 104, 'rgba(220,224,229,.55)', '$104.30'], ['Output', 208, 'rgba(220,224,229,.95)', '$207.60']])}</div></div>`}</div>`, { w: 640, h: 300 }),
    },
    {
      key: 'B', name: 'The row opens in place', from: 'new',
      desc: 'A chevron on each row; opened, the row shows its figures and type bar under it, pushing the rows below down.',
      good: 'Several rows open to compare.', cost: 'The table jumps.',
      mock: () => frame(`<div style="padding:14px 16px">${usBreakdownTable(usModelRows(), { limit: 3, after: { 0: `<div style="padding:10px 22px;border-bottom:1px solid var(--bv)"><div class="row" style="gap:30px">${usFigure('Per 1M tokens', '$0.79', { size: 14 })}${usFigure('Cache hit', '92%', { size: 14 })}${usFigure('Sessions', '214', { size: 14 })}</div><div style="margin-top:10px">${usShare('Cost by type', [['Cache read', 302, 'rgba(220,224,229,.30)', '$302.10'], ['Cache write', 188, 'rgba(220,224,229,.72)', '$188.40'], ['Input', 104, 'rgba(220,224,229,.55)', '$104.30'], ['Output', 208, 'rgba(220,224,229,.95)', '$207.60']])}</div></div>` } })}</div>`, { w: 640, h: 300 }),
    },
    {
      key: 'C', name: 'It filters the page', from: 'new',
      desc: 'A click narrows the whole page to that row (“claude-opus-5-5 ×” joins the header’s filters): the total, chart and totals then are that model’s.',
      good: 'Every view of the page for one model.', cost: 'Easy to forget a filter is on.',
      mock: () => frame(`<div class="row g2" style="height:44px;padding:0 14px;border-bottom:1px solid var(--b)">${usCrumbs('Stats', 'All machines', 'Claude Agent')}<span class="chip" style="color:var(--t)">claude-opus-5-5 ${ic('x', 'xs')}</span></div><div style="padding:14px 16px"><div class="row" style="gap:24px;align-items:flex-start"><div style="width:180px">${usFigure('Cost · API estimate', '$802.40', { size: 26, sub: '214 sessions' })}</div>${usBars({ w: 400, h: 190, agents: ['claude'] })}</div></div>`, { w: 640, h: 300 }),
    },
  ],
});
