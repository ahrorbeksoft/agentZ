// Usage and Stats, part 2: the Usage view (limits), across machines.

const usSheetFrame = (inner, { w = 980, h = 620 } = {}) => frame(`<div class="col" style="height:100%">${inner}</div>`, { w, h, style: 'border:1px solid var(--b);border-radius:12px' });

// The limit timeline, as usage_timeline.rs draws it, for some lanes.
const usTimeline = (lanes, { w = 920 } = {}) => {
  const days = ['Thu 10', 'Fri 11', 'Sat 12', 'Sun 13', 'Mon 14', 'Tue 15', 'Wed 16', 'Thu 17', 'Fri 18', 'Sat 19', 'Sun 20', 'Mon 21', 'Tue 22', 'Wed 23'];
  const labelW = 190;
  const cell = (w - labelW) / 14;
  const head = `<div class="row xs" style="height:30px;border-bottom:1px solid var(--b);color:var(--mu)"><span style="width:${labelW}px;padding-left:10px">Account</span>${days.map((day, index) => `<span style="width:${cell}px;text-align:center;${index === 0 ? 'color:var(--ac)' : ''}">${day}</span>`).join('')}</div>`;
  const rows = lanes.map(([account, window, startDay]) => {
    const left = (startDay / 14) * (w - labelW);
    const resetDay = startDay + 7;
    const width = ((Math.min(resetDay, 14) - Math.max(startDay, 0)) / 14) * (w - labelW);
    const used = ((100 - window.left) / 100) * width;
    return `<div class="row" style="height:36px;border-bottom:1px solid var(--bv)"><span class="row g2" style="width:${labelW}px;padding-left:10px;font-size:12px">${usAvatar(account, 16)}<span class="trunc">${account.name}</span></span><span style="position:relative;width:${w - labelW}px;height:100%"><span style="position:absolute;left:${Math.max(0, left)}px;top:14px;width:${width}px;height:12px;border:1px solid ${US_PACE[window.pace]};border-radius:4px;opacity:.9"></span><span style="position:absolute;left:${Math.max(0, left)}px;top:14px;width:${used}px;height:12px;border-radius:4px;background:${US_PACE[window.pace]};opacity:.55"></span><span class="xs" style="position:absolute;left:${Math.max(0, left) + 2}px;top:0;white-space:nowrap">${window.left}% left · resets in ${window.reset}</span><span style="position:absolute;left:${Math.max(0, left) + width + 4}px;top:14px;right:0;height:12px;border:1px dashed rgba(116,173,232,.5);border-radius:4px"></span></span></div>`;
  }).join('');
  return `<div style="border:1px solid var(--b);border-radius:8px;overflow:hidden"><div class="row" style="padding:10px 12px"><div class="col"><span style="font-size:14px">Limit windows</span><span class="xs" style="color:var(--ph)">Dec 10 – Dec 23 · from today · two weeks</span></div><span class="grow"></span>${usSeg(['Weekly', '5-hour'], 'Weekly')}</div>${head}${rows}</div>`;
};
const usWeekly = (account) => account.windows.find((window) => window.label === 'Weekly') || account.windows[account.windows.length - 1];

// 3. The Usage view.
TOPICS.push({
  id: 'usage-view', section: 'Usage', title: 'The Usage view',
  size: 'wide', rec: 'A',
  ask: 'How does a screen of every agent’s limits, on every machine, read?',
  now: 'Settings › Usage (<code>settings_page/usage.rs</code>, usage round topic 2 A): a card per agent with a table, a column per window and a row per account (avatar, name, plan and email, a cell per window: % left and ↻ reset over a bar colored by pace, with a hairline for even spending), “All N accounts” first with the mean. Under the tables, the limit timeline (<code>usage_timeline.rs</code>): a lane per account, two weeks from today. It shows one machine at a time, by the machine picker in its header.',
  nowImg: 'img/now-settings-usage-full.png',
  issues: ['One machine at a time: an account logged in on devbox1 only is on devbox1’s page only.', 'The page is long: four agents push the timeline below the fold.'],
  options: [
    {
      key: 'A', name: 'Today’s tables, every machine', from: 'agentZ’s Usage tables (usage round 2 A), t3code’s pooled limits across environments',
      desc: 'The tables and timeline as today, in the sheet, with every machine’s accounts in them: an account is one row (topic 4), its machines named under its name. The header’s menu narrows to one machine; nothing else changes.',
      good: 'What you picked in the usage round, now whole.', cost: 'Still long with many agents; the timeline is a scroll away.',
      mock: () => usSheetFrame(usUsageHead() + usBody(`${usTable('claude')}${usTable('codex')}${usTable('antigravity')}`)),
    },
    {
      key: 'B', name: 'Pooled bars per window', from: 't3code’s UsageLimitsPooled',
      desc: 'Per agent, each window as a big “57% left across 3 accounts” with one bar split into a segment per account in its color; a click on a segment opens that account’s popover (its windows, pace, resets, Use Reset).',
      good: 'The pool at a glance, as t3code shows it.', cost: 'Was today’s page before the usage round; with many accounts the segments get thin.',
      mock: () => usSheetFrame(usUsageHead() + usBody(['claude', 'codex', 'antigravity'].map((agent) => {
        const accounts = usAccountsOf(agent);
        return `<div style="margin-bottom:18px"><div class="row g2" style="font-size:14px;margin-bottom:8px">${usGlyph(agent)}${US_AGENTS[agent].name}${usMuted(`${accounts.length} account${accounts.length > 1 ? 's' : ''}`)}</div><div class="row" style="gap:18px">${accounts[0].windows.map((window, column) => {
          const left = Math.round(accounts.reduce((sum, account) => sum + account.windows[column].left, 0) / accounts.length);
          return `<div style="flex:1;border:1px solid var(--b);border-radius:8px;padding:10px 12px"><div class="row xs" style="color:var(--mu)">${window.label}<span class="grow"></span>${accounts.length > 1 ? `across ${accounts.length} accounts` : `↻ ${window.reset}`}</div><div style="font-size:22px;font-weight:600;margin:4px 0 8px">${left}% left</div><div class="row" style="gap:3px;height:10px">${accounts.map((account) => `<span style="flex:1;height:10px;border-radius:3px;background:rgba(255,255,255,.08);position:relative;overflow:hidden"><i style="position:absolute;left:0;top:0;bottom:0;width:${account.windows[column].left}%;background:${account.color}"></i></span>`).join('')}</div><div class="row g3 xs" style="margin-top:6px;color:var(--ph)">${accounts.map((account) => `<span class="row g1">${usDot(account.color, 6)}${account.windows[column].left}% · ↻ ${account.windows[column].reset}</span>`).join('')}</div></div>`;
        }).join('')}</div></div>`;
      }).join(''))),
    },
    {
      key: 'C', name: 'The timeline first', from: 'agentZ’s limit timeline (CLIProxyAPI’s quota chart)',
      desc: 'The view is the limit timeline: a lane per account under its agent, its current window filled by what’s used and colored by pace, the next ones dashed; Weekly | 5-hour picks the windows drawn. The tables are behind a Table | Timeline switch.',
      good: 'When each account comes back, which a table can’t show.', cost: 'Exact numbers are in the lane labels only.',
      mock: () => usSheetFrame(usUsageHead({ right: usSeg(['Table', 'Timeline'], 'Timeline') }) + usBody(usTimeline([[US_ACCOUNTS[0], usWeekly(US_ACCOUNTS[0]), -3.9], [US_ACCOUNTS[1], usWeekly(US_ACCOUNTS[1]), -5.8], [US_ACCOUNTS[2], usWeekly(US_ACCOUNTS[2]), -1.2], [US_ACCOUNTS[3], usWeekly(US_ACCOUNTS[3]), -2.9], [US_ACCOUNTS[4], usWeekly(US_ACCOUNTS[4]), -4.5], [US_ACCOUNTS[6], usWeekly(US_ACCOUNTS[6]), -2.4], [US_ACCOUNTS[7], usWeekly(US_ACCOUNTS[7]), -4.9]]))),
    },
    {
      key: 'D', name: 'A card per account', from: 'agentZ’s Account tab card (usage round 4 A)',
      desc: 'Every account as the Account tab’s card, two to a row, grouped by agent: the avatar, name, plan, its machines, a row per window (“59% left”, bar, “resets in 3d 3h”, pace), then its limit resets and usage credits.',
      good: 'Everything about an account in one place.', cost: 'Half as many accounts per screen as a table.',
      mock: () => usSheetFrame(usUsageHead() + usBody(`<div class="row g2" style="font-size:14px;margin-bottom:8px">${usGlyph('claude')}Claude Agent</div><div style="display:grid;grid-template-columns:1fr 1fr;gap:12px">${US_ACCOUNTS.slice(0, 4).map((account) => `<div style="border:1px solid var(--b);border-radius:8px;padding:10px 12px;background:var(--panel)"><div class="row g2">${usAvatar(account, 22)}<div class="grow"><div style="font-size:13px">${account.agent === 'codex' ? `${usGlyph('codex', 12)} ` : ''}${account.name}</div><div class="row g2 xs" style="color:var(--ph)">${account.plan}${usMachineTags(account.machines)}</div></div><span class="xs" style="color:var(--ph)">read 2m ago</span></div><div style="margin-top:6px">${account.windows.map((window) => usLimitRow(window, { barW: 140 })).join('')}</div>${account.resets ? `<div class="row g2 xs" style="color:var(--mu);margin-top:4px">${ic('ticket', 'xs')}${account.resets}<span class="grow"></span><span class="btn sm">Use Reset</span></div>` : ''}${account.extra ? `<div class="row g2 xs" style="color:var(--mu);margin-top:4px">${account.extra}<span class="grow"></span><span class="ac">Manage ↗</span></div>` : ''}</div>`).join('')}</div>`)),
    },
    {
      key: 'E', name: 'What runs out next', from: 'new, from OpenUsage’s pace',
      desc: 'One list of every window of every account, most urgent first: those that run out before their reset (red, “runs out in 34m”), then those cutting it close (yellow), then the rest by what’s left. Each row names the agent, account, window and machines.',
      good: 'Answers “which account do I move to” first.', cost: 'Splits an account’s windows across the list.',
      mock: () => usSheetFrame(usUsageHead({ right: usSeg(['By urgency', 'By agent'], 'By urgency') }) + usBody(`<div style="border:1px solid var(--b);border-radius:8px">${US_ACCOUNTS.flatMap((account) => account.windows.map((window) => ({ account, window }))).sort((a, b) => ({ over: 0, warn: 1, ok: 2 }[a.window.pace] - { over: 0, warn: 1, ok: 2 }[b.window.pace]) || a.window.left - b.window.left).slice(0, 10).map(({ account, window }, index) => `<div class="row g3" style="height:46px;padding:0 14px;${index ? 'border-top:1px solid var(--bv)' : ''}">${usGlyph(account.agent)}${usAvatar(account)}<div style="width:250px"><div style="font-size:13px">${account.name} ${usMuted('· ' + window.label)}</div><div class="row g2" style="margin-top:2px">${usMachineTags(account.machines)}</div></div><span style="width:260px">${usBar(window.left, US_PACE[window.pace], { h: 6, even: window.even })}</span><span style="width:70px;font-size:13px;text-align:right">${window.left}% left</span><span class="grow"></span><span class="col" style="align-items:flex-end"><span class="sm mu">resets in ${window.reset}</span>${window.note ? `<span class="xs" style="color:${US_PACE[window.pace]}">${window.note}</span>` : ''}</span></div>`).join('')}</div>`)),
    },
  ],
});

// 4. One account on several machines.
const usDedupeFrame = (rows) => frame(`<div style="padding:14px 16px">${rows}</div>`, { w: 640, h: 250 });
const usWork = US_ACCOUNTS[0];
const usCodex = US_ACCOUNTS[3];
const usRowHead = (account, sub) => `<div class="row" style="height:52px;padding:0 14px;border-top:1px solid var(--bv)">${usAvatar(account)}<div class="grow" style="margin-left:10px;min-width:0"><div style="font-size:13px">${account.name}</div><div class="row g2 xs" style="color:var(--ph);margin-top:3px;white-space:nowrap">${sub}</div></div>${account.windows.map((window) => `<span style="margin-left:18px">${usCell({ ...window, note: '' }, { w: 130 })}</span>`).join('')}</div>`;
const usTableShell = (agent, inner) => `<div class="row g2" style="font-size:14px;margin-bottom:8px">${usGlyph(agent)}${US_AGENTS[agent].name}</div><div style="border:1px solid var(--b);border-radius:8px;overflow:hidden"><div class="row xs" style="height:24px;padding:0 14px;color:var(--mu)"><span class="grow">Account</span><span style="width:130px;margin-left:18px">5-hour</span><span style="width:130px;margin-left:18px">Weekly</span></div>${inner}</div>`;
TOPICS.push({
  id: 'usage-machines', section: 'Usage', title: 'One account on several machines',
  size: 'medium', rec: 'A',
  ask: 'Codex’s dana@northwind.dev is logged in on This Mac, devbox1 and proton. How does it show?',
  now: 'Each machine’s server keeps its own accounts and reads them (<code>server/usage_reads.rs</code>), so one login on three machines is three accounts, read three times, each on its machine’s page. t3code pools limits per provider across environments and counts the same login once, by its agent and email (else a fingerprint of the credential), and by its workspace where it has one (<code>usageLimits.ts</code> <code>accountKey</code>).',
  options: [
    {
      key: 'A', name: 'One row, its machines named', from: 't3code’s accountKey (agent + email)',
      desc: 'One row per agent and email (and plan, as Add Account tells logins apart), its machines named under it; the newest read of them is shown, and its tooltip says which machine read it and when. Its own name is the first machine’s Rename.',
      good: 'Counts the pool right: “All N accounts” isn’t skewed by copies.', cost: 'Different names given on different machines show as one.',
      mock: () => usDedupeFrame(usTableShell('codex', usRowHead(usCodex, `Plus${usMachineTags(usCodex.machines)}`) + usRowHead(US_ACCOUNTS[4] && { ...US_ACCOUNTS[4], agent: 'codex', name: 'ops@northwind.dev', plan: 'Team', initial: 'O', color: '#d6a35f', windows: [{ label: '5-hour', left: 91, reset: '4h 2m', pace: 'ok', even: 80 }, { label: 'Weekly', left: 77, reset: '6d 1h', pace: 'ok', even: 86 }] }, `Team${usMachineTags(['devbox1'])}`))),
    },
    {
      key: 'B', name: 'One row that opens per machine', from: 'new',
      desc: 'A’s row with a chevron; opened, a line per machine under it with that machine’s read (“read 2m ago”, “read 14m ago”) and its cells, for when they disagree.',
      good: 'Shows a stale or failed read on one machine.', cost: 'One more level in the table.',
      mock: () => usDedupeFrame(usTableShell('codex', usRowHead(usCodex, `Plus · 3 machines ${ic('chev-down', 'xs')}`) + ['This Mac · read 2m ago', 'devbox1 · read 14m ago', 'proton · read failed 1h ago'].map((line, index) => `<div class="row xs" style="height:26px;padding:0 14px 0 44px;border-top:1px solid var(--bv);color:${index === 2 ? 'var(--warn)' : 'var(--ph)'}"><span class="grow">${line}</span><span style="width:130px;margin-left:18px">${index === 2 ? '—' : index ? '67% · ↻ 2h 58m' : '65% · ↻ 2h 59m'}</span><span style="width:130px;margin-left:18px">${index === 2 ? '—' : index ? '48%' : '48%'}</span></div>`).join(''))),
    },
    {
      key: 'C', name: 'A row per machine, bracketed', from: 'new',
      desc: 'No merging: each machine’s account is its own row, tagged with its machine, and rows of one login sit together with a bracket and “same account”. The pool counts it once.',
      good: 'Exactly what each server has.', cost: 'Three rows saying the same thing.',
      mock: () => usDedupeFrame(usTableShell('codex', usCodex.machines.map((machine) => usRowHead(usCodex, `Plus${usMachineTags([machine])}${machine === 'This Mac' ? '<span style="color:var(--ac)">· same account on 3 machines</span>' : ''}`)).join('').replace(/height:52px/g, 'height:44px'))),
    },
    {
      key: 'D', name: 'Per machine, by the menu only', from: 'Today’s machine picker',
      desc: 'As today: the header’s machine menu picks one machine and the page shows its accounts; All machines isn’t offered.',
      good: 'Nothing to merge or explain.', cost: 'No view of every account at once, which this view is for.',
      mock: () => usDedupeFrame(`<div class="row" style="margin-bottom:10px">${usDrop(`${ic('server', 'xs mu')} devbox1`)}</div>` + usTableShell('codex', usRowHead(usCodex, 'Plus'))),
    },
  ],
});

// 5. Resets, credits and the limit setting in the view.
const usDetailFrame = (inner) => frame(`<div style="padding:14px 16px;position:relative;height:100%">${inner}</div>`, { w: 640, h: 300 });
TOPICS.push({
  id: 'usage-extras', section: 'Usage', title: 'Limit resets and usage credits in the view',
  size: 'medium', rec: 'A',
  ask: 'Codex’s banked limit reset and Claude’s usage credits: where do they show here?',
  now: 'Only on the agent’s Account tab and in the gauge’s popover: “1 limit reset available · expires in 26d 23h” with Use Reset (<code>usage_limits::render_limit_resets</code>), and “Usage credits · $228.60 of $500.00 left this month” with Manage ↗ (<code>render_extra_usage</code>). The Usage page’s rows open the Account tab. t3code’s Limits page shows reset credits in each account’s segment popover, with Use reset.',
  nowImg: 'img/now-account-card.png',
  options: [
    {
      key: 'A', name: 'A line under the row', from: 'agentZ’s Account card lines',
      desc: 'Under the account’s row in the table, a muted line with the ticket icon: “1 limit reset available · expires in 26d 23h” and Use Reset (which asks first), or the credits with Manage ↗. A click elsewhere on the row opens the account on its agent’s page, as today.',
      good: 'Seen without opening anything.', cost: 'Rows with them are taller.',
      mock: () => usDetailFrame(usTableShell('codex', usRowHead(usCodex, `Plus${usMachineTags(usCodex.machines)}`) + `<div class="row g2 xs" style="height:30px;padding:0 14px 0 44px;color:var(--mu)">${ic('ticket', 'xs')}${usCodex.resets}<span class="grow"></span><span class="btn sm">Use Reset</span></div>`)),
    },
    {
      key: 'B', name: 'In the row’s popover', from: 't3code’s segment popover (UsageLimitsPooled)',
      desc: 'A ticket mark on the row; hovering or clicking the row opens the gauge’s popover for that account (its windows, pace, resets with Use Reset, credits, Refresh), with Open Account ↗ for its page.',
      good: 'The table stays even.', cost: 'A reset waiting to be used is easy to miss.',
      mock: () => usDetailFrame(usTableShell('codex', usRowHead(usCodex, `Plus${usMachineTags(usCodex.machines)}<span style="color:var(--warn)">${ic('ticket', 'xs')}</span>`)) + `<div class="pop" style="left:120px;top:110px;width:470px;padding:10px 12px"><div class="row g2">${usAvatar(usCodex)}<div class="grow"><div style="font-size:13px">${usCodex.email}</div><div class="xs" style="color:var(--ph)">Plus</div></div><span class="xs ac">Open Account ↗</span></div>${usCodex.windows.map((window) => usLimitRow(window, { barW: 120 })).join('')}<div class="row g2 xs" style="color:var(--mu);margin-top:4px">${ic('ticket', 'xs')}${usCodex.resets}<span class="grow"></span><span class="btn sm">Use Reset</span></div></div>`),
    },
    {
      key: 'C', name: 'A column of their own', from: 'new',
      desc: 'A last column, Extra, after the windows: “1 reset” with Use, or “$228.60 left” with ↗; empty for accounts with neither.',
      good: 'Lined up for every account.', cost: 'A column mostly empty.',
      mock: () => usDetailFrame(`<div style="border:1px solid var(--b);border-radius:8px;overflow:hidden"><div class="row xs" style="height:24px;padding:0 14px;color:var(--mu)"><span class="grow">Account</span><span style="width:110px">5-hour</span><span style="width:110px;margin-left:14px">Weekly</span><span style="width:110px;margin-left:14px">Extra</span></div>${[usCodex, usWork, US_ACCOUNTS[1]].map((account) => `<div class="row" style="height:48px;padding:0 14px;border-top:1px solid var(--bv)">${usGlyph(account.agent)}<span style="width:8px"></span>${usAvatar(account)}<span class="grow" style="margin-left:8px;font-size:13px">${account.name}</span>${account.windows.map((window, index) => `<span style="${index ? 'margin-left:14px' : ''}">${usCell({ ...window, note: '' }, { w: 110 })}</span>`).join('')}<span style="width:110px;margin-left:14px" class="xs">${account.resets ? `1 reset · <span class="ac">Use</span>` : account.extra ? `$228.60 left <span class="ac">↗</span>` : ''}</span></div>`).join('')}</div>`),
    },
    {
      key: 'D', name: 'Only on the Account tab', from: 'Today',
      desc: 'As today: the view shows limits only, and the account’s row opens its Account tab, where its resets and credits are.',
      good: 'The view stays about limits.', cost: 'A reset that would get you going again is two clicks away.',
      mock: () => usDetailFrame(usTableShell('codex', usRowHead(usCodex, `Plus${usMachineTags(usCodex.machines)}`))),
    },
  ],
});
