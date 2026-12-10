// Part 3: agent icons, the sheets' size, Usage and Stats, permissions, the subagents setting
// and the font size.

// 11. Agent icons.
const csIconRow = (marks, label) => `<div style="margin-bottom:14px"><div class="xs" style="color:var(--mu);margin-bottom:6px">${label}</div>
  <div class="row g3" style="padding:8px 10px;border:1px solid var(--b);border-radius:8px;background:#2c313a">${ic('plus', 'sm mu')}<span class="row g1 sm">${marks('claude')}Claude Agent</span><span class="row g1 sm">${marks('devin')}Devin</span><span class="row g1 sm">${marks('antigravity')}Google Antigravity</span><span class="row g1 sm">${marks('codex')}Codex</span></div></div>`;
const csIconCard = (marks) => csFrame(`${csIconRow(marks, 'Agent picker')}<div class="xs" style="color:var(--mu);margin-bottom:6px">Lineage</div>${CS_SUBS.slice(0, 3).map((sub) => `<div class="row g2" style="height:30px;font-size:13px">${csAvatar(sub, { marks: (agent) => marks(agent, 12) })}<span class="grow trunc">${sub.title}</span>${csMuted(sub.time)}</div>`).join('')}`, { w: 560, h: 260 });
TOPICS.push({
  id: 'icons', section: 'Agent icons', title: 'Agents’ icons and colors',
  size: 'medium', rec: 'A',
  now: 'Each agent shows the icon the ACP Registry ships, drawn in the text color (Claude’s ✻, Antigravity’s Λ), except Devin’s green tile (<code>agent_icons.rs</code>). t3code bundles its own logos: Claude’s in #d97757, Antigravity’s in #5b87bf, OpenAI’s and Devin’s in the text color (<code>Icons.tsx</code>, <code>ProviderInstanceIcon.tsx</code>).',
  nowImg: 'img/now-usage.png',
  options: [
    {
      key: 'A', name: 't3code’s logos in their colors', from: 't3code’s Icons.tsx and ProviderInstanceIcon',
      desc: 'agentZ bundles t3code’s logos (MIT) for the agents it knows: Claude in #d97757, Antigravity in #5b87bf, Codex and Devin in the text color; any other agent keeps its registry icon.',
      good: 'Recognizable at a glance; t3code’s exact marks.', cost: 'Only known agents get color.',
      mock: () => csIconCard((agent, size = 14) => csLogo(agent, { size })),
    },
    {
      key: 'B', name: 'A, on tiles in each agent’s color', from: 'new',
      desc: 'A’s logos in white on a small rounded tile of the brand color (Devin’s green, Codex’s black).',
      good: 'Every agent gets a color, Devin and Codex too.', cost: 'Heavier; tiles compete with account avatars.',
      mock: () => csIconCard((agent, size = 14) => `<span style="width:${size + 4}px;height:${size + 4}px;border-radius:4px;background:${{ claude: '#d97757', devin: '#2f9e72', antigravity: '#5b87bf', codex: '#111' }[agent]};display:inline-grid;place-items:center;flex:none">${csLogo(agent, { size: size - 2, color: '#fff' })}</span>`),
    },
    {
      key: 'C', name: 'A’s logos, all in the text color', from: 'Zed’s agent icons',
      desc: 't3code’s logos, but drawn in the text color like Zed’s, no brand colors.',
      good: 'Calm; matches the rest of the icons.', cost: 'Agents are told apart by shape only.',
      mock: () => csIconCard((agent, size = 14) => csLogo(agent, { size, mono: true })),
    },
  ],
});

// 12. The sheets' size.
const csSheetWin = (sheet, { dim = true } = {}) => frame(`<div style="transform:scale(.62);transform-origin:0 0;width:1440px;height:900px">${usWin(usApp(), { w: 1440, h: 900, extra: `${dim ? usDim() : ''}${sheet}` })}</div>`, { w: 893, h: 558 });
const csUsageInner = () => `${usUsageHead({ switch: false })}${usBody(usTable('claude', { compact: true }) + usTable('antigravity', { compact: true }))}`;
TOPICS.push({
  id: 'sheet-size', section: 'Settings, Usage and Stats', title: 'How big they open',
  size: 'wide', rec: 'B',
  now: 'Settings, Usage and Stats open as sheets of a fixed 980 × 620 over the dimmed app (<code>shell/sheets.rs</code>), whatever the window’s size: on a 1440 × 900 window a third of it is unused, and Usage’s cards scroll.',
  nowImg: 'img/now-stats.png',
  options: [
    {
      key: 'A', name: 'Bigger, still a sheet', from: 'agentZ today, larger',
      desc: 'The sheet grows with the window: 85% of it, at most 1280 × 860, at least today’s size.',
      good: 'Same feel, more room.', cost: 'Still a box over the app on big screens.',
      mock: () => csSheetWin(usSheet(csUsageInner(), 'left:108px;top:85px;width:1224px;height:765px')),
    },
    {
      key: 'B', name: 'Almost the whole window', from: 't3code’s Settings and Usage pages',
      desc: 'The sheet covers the window but the title bar, 24 px in from its edges; Escape or × closes it as now.',
      good: 'As much room as the window has; reads like a page, as t3code’s are.', cost: 'Hides the thread completely while it’s open.',
      mock: () => csSheetWin(usSheet(csUsageInner(), 'left:24px;top:64px;width:1392px;height:812px')),
    },
    {
      key: 'C', name: 'In place of the conversation', from: 't3code’s settings route',
      desc: 'They open in the main area like a thread, with the sidebar still beside them; the sidebar’s foot buttons stay lit while one is open.',
      good: 'Feels like part of the app; the sidebar stays usable.', cost: 'Narrower than B by the sidebar.',
      mock: () => csSheetWin(`<div style="position:absolute;left:290px;top:0;right:0;bottom:0;background:var(--ed);display:flex;flex-direction:column">${csUsageInner()}</div>`, { dim: false }),
    },
    {
      key: 'D', name: 'Their own window', from: 'macOS Settings windows',
      desc: 'Each opens in its own window, sized and placed as you leave it, and can stay open beside the app.',
      good: 'Side by side with a thread; remembers its size.', cost: 'More windows to manage; ⌘W closes it, not the app.',
      mock: () => csSheetWin(`<div style="position:absolute;left:700px;top:120px;width:700px;height:620px;border:1px solid #1e2127;border-radius:10px;overflow:hidden;box-shadow:0 30px 80px rgba(0,0,0,.6);display:flex;flex-direction:column;background:var(--ed)"><div class="row" style="height:32px;background:var(--title);padding:0 10px">${lights()}<span class="grow" style="text-align:center;font-size:13px;color:var(--mu)">Usage</span></div>${csUsageInner()}</div>`, { dim: false }),
    },
  ],
});

// 13. Usage.
const csUsageSheet = (inner) => frame(`<div class="col" style="height:100%">${usUsageHead({ switch: false })}${usBody(inner)}</div>`, { w: 1100, h: 640 });
const csAccountLine = (account) => `<div class="row g3" style="height:48px;padding:0 14px;border-top:1px solid var(--b)">${usAvatar(account)}<div style="width:220px;min-width:0"><div class="trunc" style="font-size:13px">${account.email}</div><div class="row g2 xs" style="color:var(--ph)">${account.plan}${usMachineTags(account.machines.slice(0, 1))}</div></div>${account.windows.map((window) => `<div class="grow" style="max-width:280px"><div class="row xs" style="margin-bottom:4px"><span style="color:var(--mu);width:56px">${window.label}</span><span style="${window.pace === 'over' ? 'color:var(--del)' : ''}">${window.left}% left</span><span class="grow"></span><span style="color:var(--ph)">${window.note || `resets in ${window.reset}`}</span></div>${usBar(window.left, US_PACE[window.pace], { h: 5, even: window.even })}</div>`).join('')}</div>`;
const csAgentGroup = (agent) => `<div style="border:1px solid var(--b);border-radius:8px;margin-bottom:12px;overflow:hidden"><div class="row g2" style="height:34px;padding:0 14px;font-size:14px">${csLogo(agent === 'grok' ? 'codex' : agent)}${US_AGENTS[agent].name}${csMuted(`${usAccountsOf(agent).length} account${usAccountsOf(agent).length > 1 ? 's' : ''}`)}</div>${usAccountsOf(agent).map(csAccountLine).join('')}</div>`;
TOPICS.push({
  id: 'usage', section: 'Settings, Usage and Stats', title: 'Usage, redesigned',
  size: 'wide', rec: 'A',
  now: 'A card per account in two columns, grouped by agent: avatar, email, plan and machine, “read just now”, then a row per limit window (Session, Weekly, Weekly · Fable) with % left, a bar with the even-pace tick, when it resets and a red “runs out in …”; usage credits under it. Three Devin accounts fill a screen; the sheet scrolls.',
  nowImg: 'img/now-usage.png',
  issues: ['Cards waste space: one account’s two lines take a card as tall as another’s four.', 'Comparing accounts of one agent (which has most left?) means reading across cards.'],
  options: [
    {
      key: 'A', name: 'A group per agent, an account per row', from: 't3code’s usage table, laid out across',
      desc: 'Each agent is one bordered group (its logo, name, how many accounts); each account is one row: avatar, email, plan and machine, then each window side by side (label, % left, a bar with the pace tick, “resets in” or the red “runs out in”). Credits and resets go in the row’s hover card.',
      good: 'All accounts on one screen; accounts of an agent line up to compare.', cost: 'Credits move to a hover card.',
      mock: () => csUsageSheet(['claude', 'antigravity', 'codex'].map(csAgentGroup).join('')),
    },
    {
      key: 'B', name: 'A table with windows as columns', from: 't3code’s Usage page (the usage round’s 2 A)',
      desc: 'Per agent a table: Account · 5-hour · Weekly columns, each cell % left, its bar and ↻ when it resets, and a pooled “All 3 accounts” row on top.',
      good: 'Densest; columns line up across accounts.', cost: 'Agents with different windows get different columns.',
      mock: () => csUsageSheet(usTable('claude') + usTable('antigravity')),
    },
    {
      key: 'C', name: 'Who has room, then the details', from: 'new',
      desc: 'A strip on top with one tile per agent: the account with most left, its % and when it resets (“Claude · Work · 59% weekly”). Under it, A’s groups.',
      good: 'Answers “where do I send work?” first.', cost: 'Repeats an account in the strip and its group.',
      mock: () => csUsageSheet(`<div class="row g3" style="margin-bottom:14px">${['claude', 'codex', 'antigravity'].map((agent) => { const best = usAccountsOf(agent).reduce((a, b) => (a.windows[0].left > b.windows[0].left ? a : b)); return `<div class="grow" style="border:1px solid var(--b);border-radius:8px;padding:10px 12px"><div class="row g2 sm">${csLogo(agent === 'grok' ? 'codex' : agent)}${US_AGENTS[agent].name}</div><div style="font-size:22px;font-weight:600;margin:4px 0 2px">${best.windows[0].left}%</div><div class="xs" style="color:var(--ph)">${best.name} · ${best.windows[0].label} · resets in ${best.windows[0].reset}</div></div>`; }).join('')}</div>${['claude', 'antigravity'].map(csAgentGroup).join('')}`),
    },
  ],
});

// 14. Stats.
const csStatsSheet = (inner) => frame(`<div class="col" style="height:100%">${usStatsHead({ switch: false })}${usBody(inner)}</div>`, { w: 1100, h: 700 });
const csTile = (label, value, sub = '') => `<div class="grow" style="align-self:stretch;border:1px solid var(--b);border-radius:8px;padding:10px 12px">${usFigure(label, value, { size: 20, sub })}</div>`;
TOPICS.push({
  id: 'stats', section: 'Settings, Usage and Stats', title: 'Stats, redesigned',
  size: 'wide', rec: 'A',
  now: 'A big total ($493.56) with an “External” tag and the agents under it at the left, the daily cost chart at the right, then Totals (six figures and an External line), Cost by type and the Breakdown table (t3code’s layout, <code>stats_view</code>). On 90 days the chart is mostly empty, External figures repeat everything in a second line, and the totals run together.',
  nowImg: 'img/now-stats.png',
  issues: ['The External (outside agentZ) numbers double every figure and crowd the page.', 'The chart is squeezed beside the agent list.'],
  options: [
    {
      key: 'A', name: 'Tiles, a full-width chart, then the breakdown', from: 'dashboard pattern (t3code’s figures as tiles)',
      desc: 'A row of tiles (Cost, Tokens, Sessions, Cache hit, Cache savings), the chart across the whole width with the agents as its legend, then Cost by type and the Breakdown. External work is one switch in the header (“Include work outside agentZ”), not a second line everywhere.',
      good: 'Reads top to bottom; the chart gets the width.', cost: 'The per-agent list moves into the legend and the Agent breakdown.',
      mock: () => csStatsSheet(`<div class="row g3" style="margin-bottom:16px">${csTile('Cost', US_STATS.cost, 'API estimate')}${csTile('Tokens', US_STATS.tokens)}${csTile('Sessions', US_STATS.sessions)}${csTile('Cache hit', US_STATS.hit)}${csTile('Cache savings', US_STATS.savings)}</div>${usH2('Daily cost', usLegend())}${usBars({ w: 1040, h: 170 })}<div style="height:16px"></div>${usShare('Cost by type', US_COST_TYPES)}<div style="height:16px"></div>${usH2('Breakdown')}${usBreakdownTable(usAgentRows(), { limit: 3 })}`),
    },
    {
      key: 'B', name: 'Chart and breakdown left, a side rail right', from: 't3code’s layout, turned around',
      desc: 'The chart and the Breakdown table fill the left; a 260 px rail at the right holds the total, the agents and Cost by type.',
      good: 'Chart and table get room; the summary stays in sight.', cost: 'Two columns to scan.',
      mock: () => csStatsSheet(`<div class="row g3" style="align-items:flex-start"><div class="grow">${usH2('Daily cost')}${usBars({ w: 740, h: 170 })}<div style="height:14px"></div>${usBreakdownTable(usModelRows(), { limit: 4 })}</div><div style="width:260px;flex:none;border-left:1px solid var(--b);padding-left:16px">${usBigTotal()}${usAgentList()}</div></div>`),
    },
    {
      key: 'C', name: 'Today’s, tidied', from: 'agentZ today (t3code’s layout)',
      desc: 'Today’s layout with External as the header switch (as A), the totals as one row of figures with room between them, and the range picking only days that have data.',
      good: 'Smallest change.', cost: 'Keeps the squeezed chart.',
      mock: () => csStatsSheet(`<div class="row g3" style="align-items:flex-start"><div style="width:300px">${usBigTotal()}${usAgentList()}</div><div class="grow">${usH2('Daily cost', usLegend())}${usBars({ w: 680, h: 170 })}</div></div><div style="height:10px"></div>${usTotalsRow({ hit: true })}`),
    },
  ],
});

// 15. Permissions.
const csPermRow = (icon, title, desc, granted, first = false) => puSetRow(`<span class="row g2"><span style="width:28px;height:28px;border-radius:7px;background:${icon === 'screen' ? '#5b6cf0' : '#2f7bf5'};display:inline-grid;place-items:center;color:#fff">${ic(icon, 'sm')}</span>${title}</span>`, desc, granted ? `<span class="row g1 sm" style="color:var(--ok)">${ic('check-circle', 'sm')}Granted</span>` : puButton('Open System Settings'), { first });
const CS_SCREEN = 'Lets agents take screenshots of windows and the screen (screencapture), for UI work and checks.';
const CS_ACCESS = 'Lets agents click and type in other apps, for UI tests.';
TOPICS.push({
  id: 'permissions', section: 'Permissions', title: 'Screen Recording and Accessibility',
  size: 'wide', rec: 'A',
  now: 'agentZ never asks for macOS permissions; an agent’s <code>screencapture</code> fails with “could not create image from rect” until the user adds the app by hand in System Settings (as happened this morning). Since the app is now signed with a stable certificate, a grant survives updates. t3code asks in a setup dialog (<code>SnapShotSetupDialog</code>) with macOS’s icons for Screen Recording and Accessibility.',
  options: [
    {
      key: 'A', name: 'A Permissions page in Settings', from: 't3code’s SnapShotSetupDialog rows',
      desc: 'Settings › Permissions lists Screen Recording and Accessibility with macOS’s icons, what each lets agents do, and Granted or Open System Settings (which opens the right pane and adds agentZ to its list). It checks again when the app comes back to the front.',
      good: 'One place to see and fix both.', cost: 'You have to know to look there.',
      mock: () => csSettingsPage('Permissions', puGroup('macOS permissions', csPermRow('screen', 'Screen Recording', CS_SCREEN, true, true) + csPermRow('hand', 'Accessibility', CS_ACCESS, false)), { h: 340 }),
    },
    {
      key: 'B', name: 'Ask when an agent first needs it', from: 't3code’s setup dialog',
      desc: 'When a command in a thread fails for lack of Screen Recording, a card under it says “screencapture needs Screen Recording for agentZ” with Open System Settings, and Retry once granted.',
      good: 'Asks exactly when it matters.', cost: 'Only for failures agentZ recognizes.',
      mock: () => csFrame(`${csStep('terminal', 'Ran <span style="font-family:IBM Plex Mono,monospace">screencapture -x shot.png</span> <span style="color:var(--del)">· failed</span>')}${puCallout({ tone: 'warn', icon: 'screen', title: 'screencapture needs Screen Recording for agentZ', desc: CS_SCREEN, actions: `${puButton('Open System Settings')}${puGhost('Retry')}` })}`, { w: 640, h: 200 }),
    },
    {
      key: 'C', name: 'Both', from: 'A + B',
      desc: 'A’s page, and B’s card in the thread pointing to it.',
      good: 'Discoverable and timely.', cost: 'Two places to build.',
      mock: () => csSettingsPage('Permissions', puGroup('macOS permissions', csPermRow('screen', 'Screen Recording', CS_SCREEN, false, true) + csPermRow('hand', 'Accessibility', CS_ACCESS, false)), { h: 340 }),
    },
  ],
});

// 16. The subagents setting.
const CS_NATIVE = 'On, an agent may use its own subagents (Claude’s Agent, Codex’s spawn_agent) for work it splits off by itself. Asking for a subthread, or for background work, always makes an agentZ subthread.';
TOPICS.push({
  id: 'native-subagents', section: 'Permissions', title: 'The “Agents use their own subagents” setting',
  size: 'medium', rec: 'A',
  now: 'Decided: agents get t3code’s instructions (a subthread you ask for is always agentZ’s; background work too), and a setting, on by default, allows their own subagents for work they split off unasked (t3code’s nativeSubagents). Its place and words are this topic.',
  options: [
    {
      key: 'A', name: 'A switch in Settings › Subthreads', from: 't3code’s orchestration settings',
      desc: '“Agents use their own subagents”, a switch, with the description below it.',
      good: 'Next to the other subthread settings.', cost: '—',
      mock: () => csSettingsPage('Subthreads', puGroup('Subthreads', puSetRow('Agents use their own subagents', CS_NATIVE, puSwitch(true), { first: true }) + puSetRow('Subthreads at once', 'How many subthreads a thread runs at once; more wait their turn.', puStepper('4'))), { h: 360 }),
    },
    {
      key: 'B', name: 'A choice of who runs child work', from: 'new',
      desc: '“Child work runs as”: “The agent’s choice” (on) or “Always agentZ subthreads” (off).',
      good: 'Says the outcome, not the mechanism.', cost: 'A dropdown for a yes/no.',
      mock: () => csSettingsPage('Subthreads', puGroup('Subthreads', puSetRow('Child work runs as', 'Asking for a subthread, or for background work, always makes an agentZ subthread.', puDrop('The agent’s choice'), { first: true })), { h: 300 }),
    },
    {
      key: 'C', name: 'Per agent', from: 'new',
      desc: 'In each agent’s Settings › Agents page, so Claude can keep its subagents while Codex can’t.',
      good: 'Fine-grained.', cost: 'Several places to set one idea.',
      mock: () => csSettingsPage('Agents', puGroup(`${csLogo('claude')} Claude Agent`, puSetRow('Uses its own subagents', CS_NATIVE, puSwitch(true), { first: true })), { h: 300 }),
    },
  ],
});

// 17. Font size.
const csZoomToast = (text) => `<span class="row g2 sm" style="position:absolute;left:50%;top:14px;transform:translateX(-50%);padding:5px 12px;border-radius:14px;background:var(--panel);border:1px solid var(--b);box-shadow:0 6px 16px rgba(0,0,0,.4)">${text}</span>`;
TOPICS.push({
  id: 'font-size', section: 'Font size', title: '⌘+ and ⌘− for the font size',
  size: 'wide', rec: 'A',
  now: 'The text is a fixed 14 px (code 13.5 px, <code>AppThemeSettings</code> in <code>main.rs</code>); only terminals have a font size setting. Zed binds ⌘= / ⌘+, ⌘− and ⌘0 (Ctrl on Linux) to Increase, Decrease and Reset Font Size, 1 px a press; in its agent panel they size the agent’s text, in an editor the code, elsewhere the UI.',
  options: [
    {
      key: 'A', name: 'The whole app, remembered', from: 'Zed’s UI font size actions',
      desc: '⌘+ / ⌘− change every text in the app by 1 px (10 to 24), code and terminals in step; ⌘0 resets. A pill shows the size for a moment (“Text size 15 px”). The size is kept in the app’s settings, and Settings › Appearance gets a Text size stepper with Reset.',
      good: 'One key for everything; stays as you left it.', cost: 'Can’t make just the conversation bigger.',
      mock: () => csThreadColumn({ composer: csComposer({ working: true }) + csZoomToast('Text size 15 px'), h: 420 }).replace('font-size:14px', 'font-size:15px'),
    },
    {
      key: 'B', name: 'Where the focus is, as Zed does', from: 'Zed’s agent panel and terminal font size',
      desc: 'In a thread, ⌘+ / ⌘− size its conversation and composer; in a terminal, the terminal’s font; anywhere else, the UI. Each is remembered on its own.',
      good: 'Bigger conversation without a bigger sidebar.', cost: 'Three sizes to keep track of.',
      mock: () => csThreadColumn({ composer: csComposer({ working: true }) + csZoomToast('Thread text 16 px'), h: 420 }),
    },
    {
      key: 'C', name: 'A, for this session only', from: 'Zed’s default (persist: false)',
      desc: 'A, but the size goes back to the setting when the app restarts; Settings › Appearance’s Text size is the lasting one.',
      good: 'A quick zoom doesn’t stick by accident.', cost: 'Has to be redone after each restart.',
      mock: () => csThreadColumn({ composer: csComposer({ working: true }) + csZoomToast('Text size 15 px · until restart'), h: 420 }),
    },
  ],
});
