// Usage and Stats, part 1: the sidebar's bottom, and how the two views open.

const usFootFrame = (foot, { h = 300, extra = '' } = {}) => frame(`<div class="col" style="height:100%;background:var(--panel)"><div class="grow" style="overflow:hidden;padding-top:6px">${US_THREADS.slice(2).map((thread, index) => usCard(thread, index === 1)).join('')}</div>${foot}</div>${extra}`, { w: 290, h });
const usTooltip = (text, left) => `<span style="position:absolute;bottom:40px;left:${left}px;background:#1e2127;color:var(--t);border:1px solid var(--b);border-radius:5px;padding:2px 7px;font-size:12px;white-space:nowrap">${text}</span>`;

// 1. The sidebar's bottom.
TOPICS.push({
  id: 'sidebar-foot', section: 'Sidebar', title: 'Settings, Usage and Stats at the sidebar’s bottom',
  size: 'narrow', rec: 'A',
  ask: 'How do the three sit at the bottom of the sidebar?',
  now: 'The sidebar ends in one row, ⚙ Settings, across its width (<code>sidebar/parts.rs</code> <code>render_footer_item</code>); while Settings is open, its own sidebar ends in a Back row of the same layout, so the two land under the pointer. The snoozed-threads notice (“Snoozed 2 threads, Undo”) sits over that row. Usage is a page inside Settings (Agents › Usage); there are no stats.',
  nowImg: 'img/now-sidebar-foot.png',
  issues: ['Usage takes two clicks and a scroll through Settings’ list.', 'A second and third full-width row would take 64 px from the threads.'],
  options: [
    {
      key: 'A', name: 'Icons in a row', from: 't3code’s SidebarUtilityItem (SidebarChrome.tsx)',
      desc: 'Today’s row becomes three 28 px icon buttons at its left, as t3code’s sidebar foot: ⚙ Settings, the gauge Usage (Settings’ Usage icon) and a bar chart Stats (t3code’s Usage icon), each named by its tooltip. The row keeps its height; the snooze notice stays over it.',
      good: 'No height taken; room for more later at its right (t3code adds Pull requests and Issues there).', cost: 'The icons need their tooltip the first time.',
      mock: () => usFootFrame(usFoot(`<div class="row" style="gap:2px;position:relative">${usIconButton('settings')}${usIconButton('gauge', { on: true })}${usIconButton('chart')}${usTooltip('Usage', 22)}</div>`)),
    },
    {
      key: 'B', name: 'Icons with labels, side by side', from: 'new',
      desc: 'The row split in three equal buttons, each an icon and its name: ⚙ Settings · ◔ Usage · ▥ Stats.',
      good: 'Named without hovering.', cost: 'Tight at 290 px; a fourth item wouldn’t fit.',
      mock: () => usFootFrame(usFoot(`<div class="row" style="gap:2px">${[['settings', 'Settings'], ['gauge', 'Usage'], ['chart', 'Stats']].map(([icon, label], index) => `<span class="row g15" style="flex:1;height:28px;justify-content:center;border-radius:6px;color:var(--mu);font-size:13px;${index === 1 ? 'background:var(--hov);color:var(--t)' : ''}">${ic(icon, 'sm')}${label}</span>`).join('')}</div>`)),
    },
    {
      key: 'C', name: 'Three rows', from: 'Today’s footer row, three times',
      desc: 'Today’s row, then Usage and Stats under it in the same layout, a column of three.',
      good: 'Reads like today; each a big target.', cost: 'Takes 64 px more from the threads.',
      mock: () => usFootFrame(usFoot(`${usFootRow('settings', 'Settings')}${usFootRow('gauge', 'Usage', { on: true })}${usFootRow('chart', 'Stats')}`)),
    },
    {
      key: 'D', name: 'Settings row, icons at its end', from: 'new',
      desc: 'Today’s ⚙ Settings row as it is, with Usage and Stats as two icon buttons at its right end.',
      good: 'Settings stays where hands know it.', cost: 'Two kinds of button in one row.',
      mock: () => usFootFrame(usFoot(`<div class="row"><span class="grow">${usFootRow('settings', 'Settings')}</span><span class="row" style="gap:2px;position:relative">${usIconButton('gauge', { on: true })}${usIconButton('chart')}${usTooltip('Usage', -8)}</span></div>`)),
    },
    {
      key: 'E', name: 'Icons, and Back while one is open', from: 't3code’s utility pages (SidebarUtilityMenu)',
      desc: 'A’s icons; while Usage or Stats is open in the main area (topic 2 C), the row becomes ← Back across its width, as t3code’s does on Pull requests and Issues, and as agentZ’s Settings sidebar ends today. Only for topic 2 C: over a sheet, × and Esc close it.',
      good: 'One way back to the thread, where the pointer already is.', cost: 'Only makes sense if the views take the main area.',
      mock: () => frame(`<div class="col" style="height:100%;background:var(--panel)"><div class="xs" style="padding:10px 12px;color:var(--ph)">On a thread</div>${usFoot(`<div class="row" style="gap:2px">${usIconButton('settings')}${usIconButton('gauge')}${usIconButton('chart')}</div>`)}<div class="xs" style="padding:18px 12px 10px;color:var(--ph);border-top:1px solid var(--b)">While Stats is open in the main area</div><div class="grow"></div>${usFoot(usFootRow('arrow-left', 'Back'))}</div>`, { w: 290, h: 300 }),
    },
  ],
});

// 2. How Usage and Stats open.
const usUsageMini = () => usBody(`${usTable('claude', { compact: true })}${usTable('codex', { compact: true })}`, 'padding:16px 22px');
const usStatsMini = (chart = 600) => usBody(`<div class="row" style="gap:28px;align-items:flex-start"><div style="width:240px;flex:none">${usBigTotal()}${usAgentList()}</div><div class="grow">${usH2('Daily cost')}${usBars({ w: chart, h: 200 })}<div style="margin-top:8px">${usLegend()}</div></div></div><div style="margin-top:14px">${usTotalsRow()}</div>`, 'padding:18px 22px');
TOPICS.push({
  id: 'how-open', section: 'Sidebar', title: 'How Usage and Stats open',
  size: 'wide', rec: 'A',
  ask: 'Where do the two views show, and are they one place or two?',
  now: 'Usage is a page of Settings, which takes the main area in place of the open thread (<code>shell/navigation.rs</code>); you picked Settings to become a large centered sheet over the window (<code>design/planned-ui</code> topic 1 A), not built yet. t3code opens Settings and Usage the same way, as large modals over the last view (<code>AppRouteModal</code>, <code>isAppModalPage</code>), Usage being one page with Cost, Tokens and Limits tabs; only its Pull requests and Issues take the main area, with Back in the sidebar.',
  nowImg: 'img/now-settings-usage.png',
  options: [
    {
      key: 'A', name: 'One sheet, Usage | Stats at its top', from: 't3code’s Usage modal (AppRouteModal), with Settings’ sheet',
      desc: 'A sheet the size of the Settings sheet (980 × 620) over the dimmed window. Its header starts with a Usage | Stats switch; the sidebar’s two buttons open it on their side, and the switch goes between them without closing. × or Esc closes it, as a click on the dimmed app does.',
      good: 'One place for both, as t3code’s one Usage page; matches Settings.', cost: 'The thread can’t be watched while it’s open.',
      mock: () => usWin(usApp(usFootIcons()), { extra: usDim() + usSheet(usStatsHead() + usStatsMini()) }),
    },
    {
      key: 'B', name: 'A sheet each', from: 'Settings’ sheet (planned-ui 1 A)',
      desc: 'Usage and Stats each open their own sheet of that size, with their own name in its header and no switch; going from one to the other is closing it and clicking the other button.',
      good: 'Each is simpler, with nothing to switch.', cost: 'Two clicks between them.',
      mock: () => usWin(usApp(usFootIcons()), { extra: usDim() + usSheet(usUsageHead({ switch: false }) + usUsageMini()) }),
    },
    {
      key: 'C', name: 'In the main area, with Back', from: 't3code’s utility pages (Pull requests, Issues)',
      desc: 'The view takes the thread’s place, as Settings does today; the sidebar stays, its foot turning into ← Back (topic 1 E). The Usage | Stats switch sits in the view’s header.',
      good: 'The sidebar’s threads stay in view and one click away.', cost: 'Unlike the Settings sheet; the view is as wide as the thread was.',
      mock: () => usWin(usSidebar(usFoot(usFootRow('arrow-left', 'Back'))) + `<div class="col grow" style="min-width:0;background:var(--ed)">${usStatsHead({ close: false })}${usStatsMini(540)}</div>`),
    },
    {
      key: 'D', name: 'Sections of the Settings sheet', from: 'Today’s Settings › Usage',
      desc: 'Usage and Stats stay pages of Settings, under Agents, in its sheet; the sidebar’s buttons open the Settings sheet at them.',
      good: 'Nothing new to learn; one sheet for everything.', cost: 'Stats’ wide chart and tables are squeezed beside Settings’ list.',
      mock: () => usWin(usApp(usFootIcons()), { extra: usDim() + usSheet(`<div class="row grow" style="min-height:0;align-items:stretch"><div class="col none" style="width:200px;background:var(--panel);border-right:1px solid var(--b);padding:12px 0">${['General', 'Appearance', 'Notifications', '—Threads', 'Threads', 'Subthreads', '—Agents', 'Agents', 'Usage', 'Stats', 'Skills', 'MCP Servers', '—Machines', 'Machines', 'Storage'].map((item) => item.startsWith('—') ? `<div class="xs" style="padding:10px 14px 4px;color:var(--mu)">${item.slice(1)}</div>` : `<div style="height:26px;margin:0 4px;padding:3px 10px;border-radius:6px;font-size:13px;${item === 'Stats' ? 'background:var(--sel)' : 'color:var(--mu)'}">${item}</div>`).join('')}</div><div class="col grow" style="min-width:0">${usHead({ left: usCrumbs('Stats', 'All machines', 'All agents'), right: usSeg(['24h', '7d', '30d', '90d'], '30d') })}${usBody(`<div class="row" style="gap:24px;align-items:flex-start"><div style="width:200px;flex:none">${usBigTotal()}</div><div class="grow">${usH2('Daily cost')}${usBars({ w: 480, h: 170 })}</div></div><div style="margin-top:14px">${usLegend()}</div>`)}</div></div>`) }),
    },
    {
      key: 'E', name: 'A window of its own', from: 'Zed’s settings window',
      desc: 'Usage | Stats in a window of its own, about 1000 × 700, that stays open beside agentZ’s (Cmd-W closes it); the buttons bring it to the front.',
      good: 'Watch limits while threads work.', cost: 'A second window to manage; on Linux, one more for the window manager.',
      mock: () => `<div style="position:relative;width:1160px;height:740px">${usWin(usApp(usFootIcons()))}<div style="position:absolute;left:300px;top:90px">${frame(`<div class="col" style="height:100%"><div class="row" style="height:34px;flex:none;background:var(--title);border-bottom:1px solid var(--b);padding:0 12px;gap:10px">${lights()}<span class="grow" style="text-align:center;font-size:13px;color:var(--mu)">Stats</span></div>${usStatsHead({ close: false })}${usStatsMini(480)}</div>`, { w: 840, h: 620, style: 'border:1px solid #1e2127;border-radius:10px;box-shadow:0 24px 64px rgba(0,0,0,.55)' })}</div></div>`,
    },
  ],
});
