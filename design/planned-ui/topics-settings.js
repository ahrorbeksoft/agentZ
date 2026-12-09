// Planned UI, part 1: Settings as an overlay, its search and Reset to Default, and the
// subthread settings and views (lineage, the Started card, No limit, Stop).

// The app behind an overlay: the working parent, as today's screenshot has it.
const puApp = () => puSidebar() + puThread({ conversation: puParentConversation(puBatch(PU_SUBS.slice(2, 8).map((sub) => puCardRow(sub)).join(''))), composer: puComposer({ working: true }) }) + puPanel(puLineageToday());
// Settings' inside: its nav at the left, then the page.
const puSettingsInside = ({ navWidth = 220, page = puGeneral(), active = 'General', search = true, title = true, padding = '28px 40px' } = {}) => `<div class="col none" style="width:${navWidth}px;background:var(--panel);border-right:1px solid var(--b)">${title ? '<div style="padding:14px 14px 0;font-size:15px;font-weight:600">Settings</div>' : ''}${search ? puSearch() : ''}<div style="overflow:hidden">${puNav(active, { dense: true })}</div></div><div class="grow" style="overflow:hidden;padding:${padding};position:relative">${page}</div>`;

// 1. Settings over the window.
TOPICS.push({
  id: 'settings-overlay', section: 'Settings', title: 'Settings over the window',
  size: 'wide', rec: 'A',
  now: 'Settings takes the main area in place of the open thread: its sections list replaces the sidebar, and Back or × returns to the thread (<code>shell/navigation.rs</code>, <code>settings_page.rs</code>). Zed opens Settings in a window of its own; the user wants it on top of the current window, inside the app.',
  nowImg: 'img/now-settings-general.png',
  issues: ['The thread and the sidebar disappear while Settings is open, so a change can’t be checked against them.', 'Settings looks like a place to go to rather than something on top of where you are.'],
  options: [
    {
      key: 'A', name: 'Large centered sheet', from: 'Zed’s settings window layout, as a sheet (new)',
      desc: 'A sheet of about 980 × 620 over the dimmed window, its sections list at its left (226 px, as Zed’s) with the search at its top, the page at its right; × or Esc closes it, and so does a click on the dimmed app.',
      good: 'The app stays in view around it, so it reads as on top; the page keeps today’s width.', cost: 'On a small window it leaves little of the app showing.',
      mock: () => puWin(puApp(), { extra: puDim() + puSheet(puSettingsInside() + puClose(), 'left:90px;top:40px;width:980px;height:640px') }),
    },
    {
      key: 'B', name: 'Near-full-window panel', from: 'new',
      desc: 'The same layout, inset 20 px from the window’s edges under the title bar, so only a dimmed frame of the app shows around it.',
      good: 'Room for the widest pages (Agents, Usage, Storage).', cost: 'Hardly differs from today’s page; the app behind is a thin frame.',
      mock: () => puWin(puApp(), { extra: puDim(0.55) + puSheet(puSettingsInside() + puClose(), 'left:20px;top:20px;right:20px;bottom:20px') }),
    },
    {
      key: 'C', name: 'Narrower sheet', from: 'new',
      desc: 'A sheet of about 760 × 600: a 180 px sections list and a page of about 580 px, whose rows wrap their descriptions sooner.',
      good: 'Most of the app stays visible; reads as a dialog.', cost: 'Long descriptions wrap; Agents’ and Storage’s wide rows get tight.',
      mock: () => puWin(puApp(), { extra: puDim() + puSheet(puSettingsInside({ navWidth: 180, padding: '22px 24px' }) + puClose(), 'left:200px;top:50px;width:760px;height:600px') }),
    },
    {
      key: 'D', name: 'Side sheet at the right', from: 'new',
      desc: 'A 600 px sheet the full height of the window’s body, over its right side; the section is picked from a menu at its top beside the search, since a sections list doesn’t fit beside the page.',
      good: 'The sidebar and most of the thread stay visible and usable.', cost: 'Sections hide behind a menu; the page is narrow.',
      mock: () => puWin(puApp(), { extra: puDim(0.3) + puSheet(`<div class="col grow"><div class="row g2" style="padding:12px 14px;border-bottom:1px solid var(--b)"><span style="font-size:15px;font-weight:600">Settings</span>${puDrop('General')}<span class="grow"></span><span class="row g2" style="width:200px;height:26px;padding:0 8px;border:1px solid var(--b);border-radius:6px;color:var(--ph);font-size:13px">${ic('search', 'sm')}Search settings…</span>${ic('x', 'sm mu')}</div><div style="padding:20px 24px;overflow:hidden">${puGeneral()}</div></div>`, 'right:0;top:0;bottom:0;width:600px;border-radius:0;border-width:0 0 0 1px') }),
    },
    {
      key: 'E', name: 'Sheet dropping from the title bar', from: 'macOS window sheets (new)',
      desc: 'A sheet attached under the title bar, centered, about 900 × 600, with square top corners as macOS’s sheets have, sliding down as it opens; the same sections list and page inside.',
      good: 'Feels native on macOS; clearly belongs to this window.', cost: 'The slide is one more animation; looks less native on Linux.',
      mock: () => puWin(puApp(), { extra: puDim(0.4) + puSheet(puSettingsInside() + puClose(), 'left:130px;top:0;width:900px;height:600px;border-radius:0 0 12px 12px;border-top:0') }),
    },
  ],
});

// 2. Search and Reset to Default.
const puSearchFrame = (nav, page, { w = 780, h = 470 } = {}) => frame(`<div class="row" style="height:100%;align-items:stretch">${nav}<div class="grow" style="padding:22px 28px;overflow:hidden;position:relative">${page}</div></div>`, { w, h });
const puNavCol = (inner) => `<div class="col none" style="width:220px;background:var(--panel);border-right:1px solid var(--b)">${inner}</div>`;
const puSoundRows = () => puGroup('Sounds', puSetRow('Sound when finished', 'When to play a sound as an agent finishes its turn, and a soft click as it waits on background work.', puDrop('When in another app'), { first: true }) + puSetRow('Sound when input is needed', 'When to play a sound as an agent asks for a permission or an answer.', puDrop('Always')));
const puUndo = () => `<span title="Reset to Default" style="color:var(--ph);display:inline-flex">${ic('undo', 'xs')}</span>`;
TOPICS.push({
  id: 'settings-search', section: 'Settings', title: 'Search and Reset to Default',
  size: 'medium', type: 'multi', rec: 'AB',
  now: 'Settings has no search, and nothing marks a setting changed from its default or puts one back.',
  nowImg: 'img/now-settings-general.png',
  options: [
    {
      key: 'A', name: 'Search every setting', from: 'Zed’s settings search',
      desc: 'A “Search settings…” field at the top of the sections list. Typing matches every setting’s title and description (and its page’s and group’s names) and narrows both the list and the page to what matches; with nothing, the page says “No Results” and “No settings match "proxy"” (Zed’s words).',
      good: 'Finds a setting without knowing its page.', cost: 'Every row needs its words indexed, including the Agents and Projects pages built from data.',
      mock: () => puSearchFrame(puNavCol(puSearch('sound', { focus: true }) + puNav('Notifications', { dense: true, filter: ['Notifications'] })), `<div style="font-size:18px;font-weight:600">Notifications</div>${puSoundRows()}`),
    },
    {
      key: 'B', name: 'Reset to Default', from: 'Zed’s settings (render_settings_item_layout)',
      desc: 'A small ↶ after the title of a setting that differs from its default, tooltip “Reset to Default”; a click puts the default back. Nothing shows on settings at their default.',
      good: 'Shows at a glance what was changed, and undoes it in one click.', cost: 'Pages built from data (agents’ accounts, projects) have no default to go back to and show none.',
      mock: () => puSearchFrame(puNavCol(puSearch() + puNav('Subthreads', { dense: true })), puSubthreadsPage(puStepper('8')).replace('Subthreads at once</div>', `Subthreads at once${puUndo()}</div>`) + `<div class="row g1 xs" style="position:absolute;left:180px;top:118px;padding:4px 8px;background:var(--panel);border:1px solid var(--b);border-radius:6px;box-shadow:0 6px 16px rgba(0,0,0,.4)">Reset to Default</div>`),
    },
    {
      key: 'C', name: 'Results as one list', from: 'new',
      desc: 'While searching, the page shows every match from every page in one list, under its page’s name (“Notifications › Sound when finished”), instead of narrowing the pages; the sections list stays as it is.',
      good: 'Matches from several pages show together.', cost: 'Leaves Zed’s behavior; a match’s neighbors on its page don’t show.',
      mock: () => puSearchFrame(puNavCol(puSearch('limit', { focus: true }) + puNav('', { dense: true })), `<div class="sm" style="color:var(--mu)">2 settings match “limit”</div>` + puGroup('<span class="sm" style="color:var(--mu);font-weight:500">Subthreads ›</span>&nbsp;Subthreads', puSetRow('Subthreads at once', 'How many subthreads a thread runs at once; more wait their turn.', puStepper('4'), { first: true })) + puGroup('<span class="sm" style="color:var(--mu);font-weight:500">Threads ›</span>&nbsp;Threads', puSetRow('Usage shown in the composer', 'The window of an account’s limits the composer’s gauge shows.', puDrop('5-hour'), { first: true }))),
    },
    {
      key: 'D', name: 'Changed sections marked in the list', from: 'new',
      desc: 'A small dot beside each section in the list that has a setting changed from its default, so Reset to Default is easy to find.',
      good: 'Shows where changes are without opening every page.', cost: 'One more mark in the list; most users change many settings.',
      mock: () => puSearchFrame(puNavCol(puSearch() + puNav('Subthreads', { dense: true }).replace('Subthreads</div>', 'Subthreads<span class="grow"></span><span class="dot working"></span></div>').replace('Notifications</div>', 'Notifications<span class="grow"></span><span class="dot working"></span></div>')), puSubthreadsPage(puStepper('8')).replace('Subthreads at once</div>', `Subthreads at once${puUndo()}</div>`)),
    },
    {
      key: 'E', name: 'Reset Page', from: 'new',
      desc: 'A “Reset Page…” button at the top right of a page with changed settings, which asks first and puts every setting on the page back to its default.',
      good: 'Undoes a page of experiments at once.', cost: 'Easy to lose several choices; asks first.',
      mock: () => puSearchFrame(puNavCol(puSearch() + puNav('Notifications', { dense: true })), `<span class="btn sm" style="position:absolute;right:28px;top:22px">Reset Page…</span><div style="font-size:18px;font-weight:600">Notifications</div>${puSoundRows()}`),
    },
  ],
});

// 3. Lineage in the thread panel.
const puLineageFrame = (rows) => frame(`<div class="row" style="height:100%;align-items:stretch">${puPanel(rows, { w: 300 })}</div>`, { w: 300, h: 470 });
const puPlace = (index) => `<span class="xs" style="color:var(--ph)">${index === 0 ? 'Next' : `#${index + 1}`}</span>`;
const puPrevious = () => puSubRow({ title: 'Previous agents', state: 'done' }, `<span class="xs" style="color:var(--del)">1 failed</span><span class="xs mu">2</span>${ic('chev-right', 'xs mu')}`);
const puQueuedIcon = () => `<span style="display:inline-flex;color:var(--mu)">${ic('clock', 'sm')}</span>`;
TOPICS.push({
  id: 'lineage', section: 'Subthreads', title: 'Running and queued subthreads in Lineage',
  size: 'narrow', rec: 'A',
  now: 'The thread panel’s Lineage (<code>thread_inspector/lineage.rs</code>) lists the subthreads still working newest first, with the queued ones mixed in among them (both just “working”), then folds the finished ones under “Previous agents”. Each row is the bot icon with a dot while it runs, the title, and how long ago it started.',
  nowImg: 'img/now-working-parent.png',
  issues: ['Newest first: every new subthread pushes the others down, and a queued one sits on top though it hasn’t started.', 'Nothing tells running from queued, or in which order the queued ones will start.', '“4 running” counts running only, yet six rows are listed under it.'],
  options: [
    {
      key: 'A', name: 'Running, then Queued', from: 't3code’s start order, with agentZ’s groups (new)',
      desc: 'Two groups under Lineage: Running, in the order they started (oldest first, so rows don’t jump), with how long each has run; then Queued, in the order they’ll start, with their place (Next, #2, …). Finished ones stay folded under Previous agents.',
      good: 'Says what runs, what waits and what starts next; rows only move when one starts or ends.', cost: 'Two more headings in a narrow panel.',
      mock: () => puLineageFrame(puLineageHead('Lineage · 4 running · 2 queued') + puLineageHead('Running') + puSubs('running').map((sub) => puSubRow(sub, puTime(sub.time))).join('') + puLineageHead('Queued') + puSubs('queued').map((sub, index) => puSubRow(sub, puPlace(index), { icon: puQueuedIcon() })).join('') + puPrevious()),
    },
    {
      key: 'B', name: 'One list in start order', from: 't3code’s composer pill (threadSubagents.ts)',
      desc: 'Every subthread in one list in the order it was started, never re-sorted; the state sits at the right and changes in place (12m, Queued, Done, Failed), and finished rows dim instead of moving away. Nothing is folded.',
      good: 'Nothing ever moves.', cost: 'Finished rows stay among the running ones; long lineages get long.',
      mock: () => puLineageFrame(puLineageHead('Lineage · 4 running · 2 queued · 2 ended') + PU_SUBS.map((sub) => puSubRow(sub, sub.state === 'running' ? puTime(sub.time) : sub.state === 'queued' ? '<span class="xs mu">Queued</span>' : sub.state === 'failed' ? '<span class="xs" style="color:var(--del)">Failed</span>' : '<span class="xs mu">Done</span>', { dim: sub.state === 'done' || sub.state === 'failed', icon: sub.state === 'queued' ? puQueuedIcon() : undefined })).join('')),
    },
    {
      key: 'C', name: 'Active first, children nested', from: 't3code’s subagents panel (ThreadSubagentsPanel.tsx)',
      desc: 'Active rows first (running or queued, queued counting as working), then the rest by latest activity; a subthread’s own subthreads nest under it with an L-shaped line; a footer sums them up: “6 working · 1 done · 1 failed · 8 subagents”.',
      good: 'Shows subthreads of subthreads where they belong.', cost: 'Sorting by activity moves rows as they work; queued and running aren’t told apart.',
      mock: () => puLineageFrame(puLineageHead('Lineage') + [...puSubs('running'), ...puSubs('queued')].map((sub, index) => puSubRow(sub, sub.state === 'queued' ? '<span class="xs mu">Queued</span>' : puTime(sub.time), { icon: sub.state === 'queued' ? puQueuedIcon() : undefined }) + (index === 0 ? `<div class="row g2" style="height:28px;padding:0 14px 0 26px;font-size:13px;color:var(--mu)"><span style="width:10px;height:12px;border-left:1px solid var(--b);border-bottom:1px solid var(--b);margin-top:-10px"></span>${puBotIcon('running')}<span class="grow trunc">Measure the image sizes</span>${puTime('3m')}</div>` : '')).join('') + puSubs('done').concat(puSubs('failed')).map((sub) => puSubRow(sub, sub.state === 'failed' ? '<span class="xs" style="color:var(--del)">Failed</span>' : puTime(sub.time))).join('') + `<div class="xs" style="padding:10px 14px;color:var(--ph);border-top:1px solid var(--b);margin-top:6px">6 working · 1 done · 1 failed · 9 subagents</div>`),
    },
    {
      key: 'D', name: 'One Working group, queued last', from: 'today’s lineage, reordered',
      desc: 'Today’s rows in start order: the running ones, then the queued ones with “Queued · Next” and “Queued · #2”, under “Lineage · 6 working” (queued counting as working, as t3code counts them); finished ones folded under Previous agents as today.',
      good: 'The smallest change from today.', cost: 'Running and queued share a group; only the label tells them apart.',
      mock: () => puLineageFrame(puLineageHead('Lineage · 6 working') + puSubs('running').map((sub) => puSubRow(sub, puTime(sub.time))).join('') + puSubs('queued').map((sub, index) => puSubRow(sub, `<span class="xs mu">Queued · ${index === 0 ? 'Next' : `#${index + 1}`}</span>`, { icon: puQueuedIcon() })).join('') + puPrevious()),
    },
    {
      key: 'E', name: 'Three open groups', from: 'new',
      desc: 'Running, Queued and Finished each under a heading with its count, all open: queued in start order with their place, finished in the order they ended with Done or Failed.',
      good: 'Everything is one glance; nothing to unfold.', cost: 'Long; finished subthreads take room from the running ones.',
      mock: () => puLineageFrame(puLineageHead('Running · 4') + puSubs('running').map((sub) => puSubRow(sub, puTime(sub.time))).join('') + puLineageHead('Queued · 2') + puSubs('queued').map((sub, index) => puSubRow(sub, puPlace(index), { icon: puQueuedIcon() })).join('') + puLineageHead('Finished · 2') + puSubs('done').concat(puSubs('failed')).map((sub) => puSubRow(sub, sub.state === 'failed' ? '<span class="xs" style="color:var(--del)">Failed</span>' : '<span class="xs mu">Done</span>', { dim: true })).join('')),
    },
  ],
});

// 4. The "Started N subthreads" card.
const puCardFrame = (card) => frame(`<div style="padding:14px">${card}</div>`, { w: 600, h: 360 });
const puMore = (count) => `<div class="row g2 sm" style="height:30px;padding:0 12px;border-top:1px solid var(--b);color:var(--mu)">${ic('plus', 'xs')}Show ${count} more</div>`;
const puSubhead = (text) => `<div class="xs" style="padding:6px 12px 4px;border-top:1px solid var(--b);color:var(--ph)">${text}</div>`;
TOPICS.push({
  id: 'started-card', section: 'Subthreads', title: 'The “Started 8 subthreads” card',
  size: 'medium', rec: 'A',
  now: 'Where the parent delegated, the conversation shows one card for the subthreads it started together (<code>agent_view/subthreads.rs</code>): “Started 8 subthreads · 4 running”, then a row each with Stop while it runs, Queued, or how long it ran, and Open; six rows, then Show 2 more. Rows are ordered by state: running first, then queued, then the ended ones.',
  nowImg: 'img/now-working-parent.png',
  issues: ['As a subthread ends its row jumps to the bottom, under “Show 2 more”, while you’re about to click it.', 'The rows’ order isn’t the order the agent started them in.'],
  options: [
    {
      key: 'A', name: 'Start order, rows stay', from: 't3code’s subagent rows (start order)',
      desc: 'Rows in the order the agent started them, for good; each row’s state changes in place: a spinner and Stop while it runs, a clock and Queued, a check and “Done · 4m 20s”, a cross and “Failed · 1m 35s”. The header counts “4 running · 2 queued”.',
      good: 'Nothing jumps; matches the order in the agent’s own message.', cost: 'Running rows can end up under “Show 2 more” when there are many.',
      mock: () => puCardFrame(puBatch(PU_SUBS.slice(0, 6).map((sub) => puCardRow(sub)).join('') + puMore(2))),
    },
    {
      key: 'B', name: 'Start order, ended rows dimmed', from: 't3code’s timeline card',
      desc: 'As A, and ended rows dim to 55%, as t3code dims settled subagents, so the running ones stand out; the header sums up t3code’s way: “4 running · 2 queued · 1 done · 1 failed”.',
      good: 'Nothing jumps, and what still runs stands out.', cost: 'Dim rows are harder to read when you want a result.',
      mock: () => puCardFrame(puBatch(PU_SUBS.slice(0, 6).map((sub) => (sub.state === 'done' || sub.state === 'failed' ? puCardRow(sub).replace('style="height:30px', 'style="opacity:.55;height:30px') : puCardRow(sub))).join('') + puMore(2), `Started 8 subthreads ${puMuted('· 4 running · 2 queued · 1 done · 1 failed')}`)),
    },
    {
      key: 'C', name: 'Grouped like Lineage', from: 'topic 3 A',
      desc: 'Running, Queued (with their place) and Ended as small subheads inside the card, each in start order. A row moves only when its group changes.',
      good: 'The card and the panel read the same way.', cost: 'Taller; rows still move once when they start and end.',
      mock: () => puCardFrame(puBatch(puSubhead('Running') + puSubs('running').map((sub) => puCardRow(sub)).join('') + puSubhead('Queued') + puSubs('queued').map((sub, index) => puCardRow(sub, `<span class="sm mu">${index === 0 ? 'Next' : '#2'}</span>`)).join('') + puMore(2))),
    },
    {
      key: 'D', name: 'Ended rows move to the end once', from: 'new',
      desc: 'Running and queued in start order at the top; a row moves only once, when it ends, to the end of the list, after those that ended before it.',
      good: 'Live rows stay together on top.', cost: 'Rows still move, once each.',
      mock: () => puCardFrame(puBatch([...puSubs('running'), ...puSubs('queued'), ...puSubs('done'), ...puSubs('failed')].slice(0, 6).map((sub) => puCardRow(sub)).join('') + puMore(2))),
    },
    {
      key: 'E', name: 'Start order, live first fold', from: 'new',
      desc: 'Start order as A, but “Show more” never hides a running or queued row: the card shows every live row and folds only ended ones (“2 ended”).',
      good: 'Nothing jumps and nothing live hides.', cost: 'The card can grow past six rows while many run.',
      mock: () => puCardFrame(puBatch([`<div class="row g2 sm" style="height:30px;padding:0 12px;border-top:1px solid var(--b);color:var(--mu)">${ic('chev-right', 'xs')}2 ended ${puMuted('· 1 done · 1 failed')}</div>`, ...PU_SUBS.slice(2, 8).map((sub) => puCardRow(sub))].join(''))),
    },
  ],
});

// 5. No limit.
const puLimitFrame = (control, desc) => frame(`<div style="padding:18px 22px">${puSubthreadsPage(control, desc)}</div>`, { w: 620, h: 220 });
TOPICS.push({
  id: 'no-limit', section: 'Subthreads', title: 'Subthreads at once: No limit',
  size: 'medium', rec: 'B',
  now: 'Settings › Subthreads › Subthreads at once is a stepper from 1 to 16, 4 by default (<code>settings_page/general.rs</code>); more wait their turn.',
  nowImg: 'img/now-settings-subthreads.png',
  issues: ['There’s no way to let a thread start everything it delegates at once.'],
  options: [
    {
      key: 'A', name: 'Step past 16', from: 'new',
      desc: 'The stepper goes 1 … 16, then “No limit”; − from No limit goes back to 16.',
      good: 'No new control.', cost: 'No limit is hidden fifteen clicks away.',
      mock: () => puLimitFrame(puStepper('No limit')),
    },
    {
      key: 'B', name: 'Switch with the stepper', from: 'Settings › Storage’s inactive-threads rule',
      desc: 'A switch, “Limit subthreads at once”; on, the stepper (4) sits before it; off, it reads “No limit”, as Storage’s inactive-threads rule reads “Off”.',
      good: 'One click either way; the same shape as an existing row.', cost: 'Two controls in one row.',
      mock: () => frame(`<div style="padding:18px 22px">${puSubthreadsPage(`<span class="row g2">${puStepper('4')}${puSwitch(true)}</span>`)}<div class="xs" style="color:var(--ph);margin:16px 0 6px">Switched off:</div><div style="border:1px solid var(--b);border-radius:8px;background:rgba(255,255,255,.02)">${puSetRow('Subthreads at once', 'How many subthreads a thread runs at once; more wait their turn.', `<span class="row g2"><span class="sm mu">No limit</span>${puSwitch(false)}</span>`, { first: true })}</div></div>`, { w: 620, h: 380 }),
    },
    {
      key: 'C', name: 'A menu of values', from: 'Settings’ dropdowns',
      desc: 'A dropdown: 1, 2, 3, 4, 6, 8, 12, 16, No limit.',
      good: 'No limit is one pick away and named.', cost: 'Loses the in-between values (5, 7, …).',
      mock: () => frame(`<div style="padding:18px 22px">${puSubthreadsPage(puDrop('4'))}<div class="menu" style="right:36px;top:112px;min-width:120px">${['1', '2', '3', '4', '6', '8', '12', '16'].map((value) => `<div class="it ${value === '4' ? 'hl' : ''}">${value}</div>`).join('')}<div class="hr"></div><div class="it">No limit</div></div></div>`, { w: 620, h: 420 }),
    },
    {
      key: 'D', name: 'Stepper and a No limit box', from: 'new',
      desc: 'Today’s stepper, with a “No limit” checkbox beside it that disables the stepper while ticked.',
      good: 'Keeps the stepper as it is.', cost: 'A checkbox where Settings uses switches.',
      mock: () => puLimitFrame(`<span class="row g3">${puStepper('4').replace('style="height:24px', 'style="opacity:.45;height:24px')}<span class="row g15" style="font-size:13px"><span style="width:16px;height:16px;border-radius:4px;background:var(--ac);color:#1b1f26;display:inline-grid;place-items:center">${ic('check', 'xs')}</span>No limit</span></span>`),
    },
    {
      key: 'E', name: 'Limited or No limit', from: 'new',
      desc: 'A two-part switch, “Limited | No limit”, with the stepper beside Limited.',
      good: 'Both choices are named.', cost: 'A segmented control appears nowhere else in Settings.',
      mock: () => puLimitFrame(`<span class="row g2">${puStepper('4')}<span class="seg"><span class="on">Limited</span><span>No limit</span></span></span>`),
    },
  ],
});

// 6. Stop with subthreads running.
const puStopFrame = (overlay) => frame(`<div class="row" style="height:100%;align-items:stretch">${puThread({ conversation: puParentConversation(puBatch(PU_SUBS.slice(2, 8).map((sub) => puCardRow(sub)).join(''))), composer: puComposer({ working: true }) })}</div>${overlay}`, { w: 760, h: 640 });
const PU_STOP_TITLE = `Stop “${PU_PARENT}”?`;
TOPICS.push({
  id: 'stop-parent', section: 'Subthreads', title: 'Stop on a thread with subthreads running',
  size: 'medium', rec: 'A',
  now: 'Stop in the composer ends the parent’s turn only; its subthreads keep running and the queued ones still start, each stopped one by one from its row. The app’s confirm dialog (<code>confirm_dialog.rs</code>, here logging out) has an icon, a title, a message, an optional box and two buttons.',
  nowImg: 'img/now-confirm-dialog.png',
  issues: ['Stopping a parent leaves six subthreads working for a turn that’s gone, spending usage.'],
  options: [
    {
      key: 'A', name: 'Ask, with the box ticked', from: 'agentZ’s confirm dialog',
      desc: 'With subthreads running or queued, Stop asks: “Stop “Speed up the checkout page”?”, “Its turn stops now.”, and a box, ticked, “Also stop its 6 subthreads (4 running, 2 queued)”; Cancel or Stop. Unticked, they go on. Without subthreads, Stop doesn’t ask.',
      good: 'One click more, only when it matters; the safe choice is the default.', cost: 'Stop no longer stops at once while subthreads run.',
      mock: () => puStopFrame(puDim(0.4) + puConfirm({ title: PU_STOP_TITLE, message: 'Its turn stops now.', extra: puCheck(true, 'Also stop its 6 subthreads <span style="color:var(--mu)">(4 running, 2 queued)</span>'), buttons: puGhost('Cancel') + puDanger('Stop'), style: 'left:190px;top:200px' })),
    },
    {
      key: 'B', name: 'Ask, listing them', from: 'agentZ’s confirm dialog',
      desc: 'As A, with the subthreads listed under the box (state and title, scrolling past six), so you see what stops.',
      good: 'Says exactly what stops.', cost: 'A taller dialog for a quick action.',
      mock: () => puStopFrame(puDim(0.4) + puConfirm({ title: PU_STOP_TITLE, message: 'Its turn stops now.', extra: puCheck(true, 'Also stop its 6 subthreads') + `<div style="margin:8px 0 0 24px;border:1px solid var(--b);border-radius:6px;padding:4px 0">${PU_SUBS.slice(2).map((sub) => `<div class="row g2 sm" style="height:24px;padding:0 8px">${puStateIcon(sub.state)}<span class="grow trunc">${sub.title}</span><span style="color:var(--ph)">${sub.state === 'queued' ? 'Queued' : sub.time}</span></div>`).join('')}</div>`, buttons: puGhost('Cancel') + puDanger('Stop'), style: 'left:190px;top:140px' })),
    },
    {
      key: 'C', name: 'A menu on Stop', from: 'new',
      desc: 'Stop opens a small menu above it instead of a dialog: “Stop This Turn” and “Stop With Its 6 Subthreads”.',
      good: 'No dialog; both choices are explicit.', cost: 'Stop takes two clicks every time subthreads run, and nothing is preselected.',
      mock: () => puStopFrame(`<div class="menu" style="right:16px;bottom:62px;min-width:250px"><div class="it">${ic('stop', 'sm')}Stop This Turn</div><div class="it hl danger">${ic('stop', 'sm')}Stop With Its 6 Subthreads</div></div>`),
    },
    {
      key: 'D', name: 'Three buttons', from: 'herdr’s update prompt (stop or keep)',
      desc: 'The dialog without a box: Cancel, “Stop Only This Thread”, and “Stop All 7”.',
      good: 'Each choice is one click.', cost: 'Three buttons to read; long labels.',
      mock: () => puStopFrame(puDim(0.4) + puConfirm({ w: 440, title: PU_STOP_TITLE, message: 'Its 6 subthreads are still working (4 running, 2 queued).', buttons: puGhost('Cancel') + puGhost('Stop Only This Thread') + puDanger('Stop All 7'), style: 'left:160px;top:210px' })),
    },
    {
      key: 'E', name: 'Ask, remembering the box', from: 'new',
      desc: 'As A, but the box starts as you left it last time: untick it once and it stays unticked.',
      good: 'Fits users who want subthreads to finish.', cost: 'A remembered choice can surprise later.',
      mock: () => puStopFrame(puDim(0.4) + puConfirm({ title: PU_STOP_TITLE, message: 'Its turn stops now.', extra: puCheck(false, 'Also stop its 6 subthreads <span style="color:var(--mu)">(4 running, 2 queued)</span>') + '<div class="xs" style="color:var(--ph);margin:6px 0 0 24px">Unticked last time.</div>', buttons: puGhost('Cancel') + puDanger('Stop'), style: 'left:190px;top:200px' })),
    },
  ],
});
