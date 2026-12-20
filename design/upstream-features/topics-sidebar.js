// Notifications, and switching and finding threads in the sidebar.
const NOW = {};
// The last option of every topic; its mock is today's look.
const DONT = (what, mock) => ({ key: 'X', name: 'Don’t build', from: 'today', desc: `Keep today’s behavior: ${what}`, mock });

// Settings › Notifications as settings_page/notifications.rs draws it.
const ufVolume = () => d2Row('Volume', 'How loud agentZ’s sounds play. Letting go plays the finished sound.', `<span class="row g2">${ic('volume', 'sm mu')}<span style="position:relative;width:150px;height:4px;border-radius:2px;background:#3d424d;display:inline-block"><i style="position:absolute;inset:0 30% 0 0;border-radius:2px;background:#5a7099"></i><i style="position:absolute;top:-6px;left:calc(70% - 8px);width:16px;height:16px;border-radius:50%;background:#e6e9ee"></i></span></span>`);
const ufFinishedRow = ({ value = 'When in another thread', dim = false, desc = 'When to play a sound as an agent finishes its turn, and a soft click as it waits on background work.' } = {}) => d2Row('Sound when finished', desc, d2Select(value, { dis: dim }), { dim });
const ufInputRow = () => d2Row('Sound when input is needed', 'When to play a sound as an agent asks for a permission or an answer.', d2Select('Always'));
const ufNotifyRow = (desc = 'Shows a system notification when an agent finishes or needs input while another app is in front.') => d2Row('Notify when agentZ isn’t focused', desc, d2Switch(true));
const ufNotifications = (sounds, system, { h = 560 } = {}) => d2Settings('Notifications', d2Section('Sounds', sounds.join('')) + d2Section('System notifications', system.join('')), { w: 1000, h });
ICONS.volume = '<path d="M11 4.702a.705.705 0 0 0-1.203-.498L6.413 7.587A1.4 1.4 0 0 1 5.416 8H3a1 1 0 0 0-1 1v6a1 1 0 0 0 1 1h2.416a1.4 1.4 0 0 1 .997.413l3.383 3.384A.705.705 0 0 0 11 19.298z"/><path d="M16 9a5 5 0 0 1 0 6"/>';

NOW['notify-needed'] = () => ufNotifications([ufVolume(), ufFinishedRow(), ufInputRow()], [ufNotifyRow()]);
TOPICS.push({
  id: 'notify-needed', section: 'Notifications', title: 'Only when a thread needs you', size: 'wide', rec: 'B',
  ask: 'Can finished turns stay quiet while approvals and questions still reach you?',
  now: 'Settings › Notifications has Volume, Sound when finished (default When in another thread), Sound when input is needed (default Always), and one switch, Notify when agentZ isn’t focused, for every kind of system notification (`Shell::notify_attention`). Each sound can already be set to Never on its own; system notifications can’t be split by kind. A failed turn notifies as Finished: agentZ has no failure kind (`ThreadStatus` has Completed, Waiting, Working, AwaitingInput and PendingApproval).',
  nowImg: 'img/now-notify-needed.png',
  issues: ['With many threads running, every finished turn raises a notification, which buries the ones that wait on you.'],
  options: [
    { key: 'A', name: 't3code’s switch, sounds too', from: 't3code 13df8580d (“Only when a thread needs you”)',
      desc: 'A switch under System notifications: on, finished turns raise no system notification and play no finished sound; approvals and questions still do. Off by default. The Finished sound row dims while it’s on.',
      good: 'One switch does what you described, as t3code words it.', cost: 'It overrides the Finished sound dropdown, so two settings decide one sound. t3code also keeps failures; agentZ would first have to tell a failed turn from a finished one.',
      mock: () => ufNotifications([ufVolume(), ufFinishedRow({ value: 'When in another thread', dim: true, desc: 'Off while Only when a thread needs you is on.' }), ufInputRow()], [ufNotifyRow(), d2Row('Only when a thread needs you', 'Approvals and questions. Finished turns stay quiet.', d2Switch(true))]) },
    { key: 'B', name: 'The switch for notifications only', from: 't3code 13df8580d, sounds left to their own rows',
      desc: 'The same switch and words, but it only quiets finished turns’ system notifications. Sounds keep their own dropdowns, where Finished can already be Never.',
      good: 'Nothing overrides another setting: each sound row still says what it plays.', cost: 'Silencing both takes two settings (this switch and Finished: Never).',
      mock: () => ufNotifications([ufVolume(), ufFinishedRow(), ufInputRow()], [ufNotifyRow(), d2Row('Only when a thread needs you', 'Approvals and questions. Finished turns don’t raise a notification.', d2Switch(true))]) },
    { key: 'C', name: 'A switch per kind', from: 'new, after agentZ’s sound rows',
      desc: 'System notifications get two switches mirroring the sounds: Notify when finished, Notify when input is needed.',
      good: 'Matches the Sounds section row for row.', cost: 'Two switches where one decision is wanted, and the words don’t say “only when it needs you”.',
      mock: () => ufNotifications([ufVolume(), ufFinishedRow(), ufInputRow()], [d2Row('Notify when finished', 'While another app is in front.', d2Switch(false)), d2Row('Notify when input is needed', 'While another app is in front.', d2Switch(true))]) },
    DONT('one switch for every system notification; the Finished sound can be set to Never on its own.', () => NOW['notify-needed']()),
  ],
});

// ⌃Tab --------------------------------------------------------------------------------------
const ufCycleSidebar = (notes) => ufSidebar(ufCards(2, { 0: { hint: '⌘1' }, 1: { hint: '⌘2' }, 2: { hint: '⌘3' }, 3: { hint: '⌘4' }, 4: { hint: '⌘5' }, 5: { hint: '⌘6' } }), { h: 520, over: notes });
NOW['ctrl-tab'] = () => ufCycleSidebar(ufNote('⌘⇧[ ↑ · ⌘⇧] ↓, stopping at the first and last card', 'left:12px;right:12px;bottom:44px'));
TOPICS.push({
  id: 'ctrl-tab', section: 'Threads', title: '⌃Tab and ⌃⇧Tab switch threads', size: 'medium', rec: 'A',
  ask: 'What do ⌃Tab and ⌃⇧Tab do?',
  now: '⌘⇧[ and ⌘⇧] open the card above or below the open one in the sidebar’s order (Previous Thread, Next Thread in `sidebar/switching.rs`), stopping at the first and last card; ⌘1–⌘9 open the first nine, and holding ⌘ shows their keys. ⌃Tab isn’t bound in the shell. agentZ keeps a list of recently opened threads (`Shell::recent_threads`) but only to keep their views loaded.',
  nowImg: 'img/now-ctrl-tab.png',
  options: [
    { key: 'A', name: 'Sidebar order, wrapping', from: 't3code 14ff392f7',
      desc: '⌃Tab opens the next card and ⌃⇧Tab the previous one, in the order ⌘1–⌘9 count; past the last card it goes back to the first. ⌘⇧[ and ⌘⇧] wrap the same way, as t3code’s now do. In a focused terminal ⌃Tab stays the terminal’s.',
      good: 'Same order as every other thread key, and no dead end at the bottom.', cost: '⌘⇧[ ] change too (they stop at the ends today).',
      mock: () => ufCycleSidebar(ufNote('⌃Tab ↓ · ⌃⇧Tab ↑ · past the last card: back to the first', 'left:12px;right:12px;bottom:44px')) },
    { key: 'B', name: 'Sidebar order, stopping at the ends', from: 't3code’s keys, agentZ’s ends',
      desc: '⌃Tab and ⌃⇧Tab do exactly what ⌘⇧] and ⌘⇧[ do today: the next or previous card, nothing past the last or first.',
      good: 'Only adds keys; nothing that exists changes.', cost: 'Holding ⌃Tab stops at the bottom, where most tab switchers wrap.',
      mock: () => ufCycleSidebar(ufNote('⌃Tab ↓ · ⌃⇧Tab ↑ · stops at the first and last card', 'left:12px;right:12px;bottom:44px')) },
    { key: 'C', name: 'Recently opened, with a list', from: 't3code’s RecentThreadSwitcher (its default before 14ff392f7, opt-in since)',
      desc: 'A quick ⌃Tab goes back to the thread opened before; holding ⌃ shows the recently opened threads, Tab moves down the list and letting go opens it. Escape cancels.',
      good: 'Flipping between two threads is one key, however far apart they are in the sidebar.', cost: 'A new overlay, and an order that isn’t the sidebar’s; t3code moved away from it as the default.',
      mock: () => ufWindow(ufSideColumn(ufCards(2)), `${ufHead()}<div class="grow"></div>`, { w: 1000, h: 520, over: `<div class="uf-pop" style="left:340px;top:120px;width:380px;padding:6px 0"><div class="uf-pop-label">Recent threads · release ⌃ to open</div>${[UF_THREADS[2], UF_THREADS[0], UF_THREADS[4], UF_THREADS[1]].map((thread, index) => `<div class="uf-pop-row ${index === 1 ? 'hl' : ''}" style="height:34px"><span class="mono ${UF_PROJECTS[thread.p][1]}">${UF_PROJECTS[thread.p][0]}</span><span class="grow trunc">${thread.title}</span><span class="xs" style="color:var(--ph)">${UF_PROJECTS[thread.p][2]}</span></div>`).join('')}</div>` }) },
    DONT('⌘⇧[ and ⌘⇧] only, stopping at the ends; ⌃Tab unbound.', () => NOW['ctrl-tab']()),
  ],
});

// Machine filter ------------------------------------------------------------------------------
const ufPickerPop = (extra, { w = 300 } = {}) => `<div class="uf-pop" style="left:290px;top:30px;width:${w}px;padding:6px 0">
  <div style="margin:0 8px 6px" class="uf-input">${ic('search', 'xs mu')}<span class="ph">Search projects…</span></div>
  <div class="uf-pop-row hl">${ic('list', 'sm mu')}<span class="grow">All projects</span>${ic('check', 'xs')}</div>
  <div class="uf-pop-row">${ic('chat', 'sm mu')}<span class="grow">Chats</span></div>
  <div class="uf-pop-label">This Mac</div><div class="uf-pop-row"><span class="mono g">ST</span><span class="grow">storefront</span></div>
  <div class="uf-pop-label">devbox1</div><div class="uf-pop-row"><span class="mono t">AP</span><span class="grow">api</span></div>
  <div class="uf-pop-label">proton</div><div class="uf-pop-row"><span class="mono p">DX</span><span class="grow">docs</span></div>
  ${extra}<div class="hr" style="height:1px;background:var(--bv);margin:4px 0"></div><div class="uf-pop-row">${ic('plus', 'sm mu')}<span class="grow">Add Project…</span></div></div>`;
const ufFilterWindow = (sideBody, { picker = 'All projects', open = false, pop = '', head } = {}) => frame(`<div class="uf-window">${ufTitlebar(picker, open)}<div class="uf-window-body">${ufSideColumn(sideBody, head)}<div class="uf-main">${ufHead()}<div class="grow"></div></div></div>${pop}</div>`, { w: 1000, h: 560, style: 'border:1px solid #1e2127;border-radius:10px' });
const ufMachineChecks = (checked, { heading = true } = {}) => `${heading ? `<div class="hr" style="height:1px;background:var(--bv);margin:4px 0"></div><div class="uf-pop-row">${ic('server', 'sm mu')}<span class="grow">Machines</span>${ic('chev-up', 'xs mu')}</div>` : ''}
  <div class="uf-pop-row"><span class="uf-check mixed"></span><span class="grow">All machines</span></div>
  ${[['This Mac', 'laptop', 'This machine'], ['devbox1', 'server', ''], ['proton', 'server', ''], ['devbox2', 'server', '']].map(([name, icon, tag]) => `<div class="uf-pop-row"><span class="uf-check ${checked.includes(name) ? 'on' : ''}">${checked.includes(name) ? ic('check', 'xs') : ''}</span>${ic(icon, 'xs mu')}<span class="grow">${name}</span>${tag ? `<span class="xs" style="color:var(--ph)">${tag}</span>` : ''}</div>`).join('')}`;
const ufOnly = (names) => UF_THREADS.map((thread, index) => (names.includes(thread.machine) ? ufCard(thread, { on: index === 2 }) : '')).join('');
const ufNoneOnMachines = (label = 'Show all machines') => `<div class="uf-empty">No threads on the selected machines<span class="uf-btn" style="border:1px solid var(--b)">${label}</span></div>`;
NOW['machine-filter'] = () => ufFilterWindow(ufCards(2), { open: true, pop: ufPickerPop('') });
TOPICS.push({
  id: 'machine-filter', section: 'Threads', title: 'Show only some machines’ threads', size: 'wide', rec: 'A',
  ask: 'Where do you narrow the thread list to some machines?',
  now: 'The title bar’s project picker (`project_switcher.rs`) lists All projects, Chats, then each machine’s projects under its name; picking one shows that project only. There’s no way to show every project of some machines. The Usage and Stats sheets have an “All machines ⌄” filter in their header (`sheet_header::machine_filter`).',
  nowImg: 'img/now-machine-filter.png',
  options: [
    { key: 'A', name: 'Machines in the project picker', from: 't3code 16397d2fb, 31a06fa58',
      desc: 'A Machines group at the bottom of the project picker, open while some are hidden: All machines and a check for each, This Mac marked This machine. The button says “All projects · 2 machines”. When the filter hides every thread, the list says so with Show all machines.',
      good: 'One place for what the list shows, as t3code has it; the picker already groups by machine.', cost: 'The picker grows; the filter is one click deeper than a header menu.',
      mock: () => ufFilterWindow(ufOnly(['This Mac', 'devbox1']), { picker: 'All projects · 2 machines', open: true, pop: ufPickerPop(ufMachineChecks(['This Mac', 'devbox1'])) }) },
    { key: 'B', name: 'A machines menu in the sidebar', from: 'agentZ’s Usage sheet header (sheet_header::machine_filter)',
      desc: 'A machines button in the sidebar’s search row opens the same checks as the Usage sheet’s and names the pick (“devbox2”). When the filter hides every thread, the list says so with Show all machines, as in A (shown here with devbox2 only, which has no threads).',
      good: 'Always visible beside the list it filters, and it works like the Usage filter you know.', cost: 'Another control in the 36 px row that already holds search and +.',
      mock: () => ufFilterWindow(ufNoneOnMachines(), { head: ufSearchHead({ extra: `<span class="uf-picker open" style="font-size:12px;color:var(--t)">${ic('server', 'xs mu')}devbox2${ic('chev-down', 'xs mu')}</span>` }), pop: `<div class="uf-pop" style="left:250px;top:70px;width:220px;padding:6px 0">${ufMachineChecks(['devbox2'], { heading: false })}</div>` }) },
    DONT('the project picker picks one project or all; no machine filter in the sidebar.', () => NOW['machine-filter']()),
  ],
});

// Recent searches -----------------------------------------------------------------------------
const UF_RECENT = ['promo', 'login test', 'redis', 'release notes'];
NOW['recent-searches'] = () => ufSidebar(ufCards(2), { head: ufSearchHead({ focus: true }) });
TOPICS.push({
  id: 'recent-searches', section: 'Threads', title: 'Recent searches in the sidebar search', size: 'narrow', rec: 'A',
  ask: 'Does the sidebar search remember what you searched?',
  now: 'The sidebar’s search (`sidebar/search.rs`) replaces the thread list with results while there’s a query; focused and empty, it shows the thread list. Nothing is remembered between searches.',
  nowImg: 'img/now-recent-searches.png',
  options: [
    { key: 'A', name: 'Listed inline while empty', from: 't3code 07d005265',
      desc: 'Focusing the empty search shows Recent searches in the list’s place, newest first, each with ↖; ↑ ↓ and Enter pick one, a click fills it in. Clear search history under them. Typing shows results as today.',
      good: 'No extra button; the history is right where you look.', cost: 'Focusing search hides the thread list until you type or leave.',
      mock: () => ufSidebar(`<div class="uf-side-label">Recent searches</div>${UF_RECENT.map((query, index) => `<div class="uf-recent ${index === 0 ? 'hl' : ''}"><span class="grow trunc">${query}</span>${ic('arrow-up-left', 'xs')}</div>`).join('')}<div style="padding:8px 14px"><span class="xs mu">Clear search history</span></div>`, { head: ufSearchHead({ focus: true }) }) },
    { key: 'B', name: 'A history button', from: 't3code before 07d005265',
      desc: 'A clock button in the search row opens a menu of recent searches with Clear search history at the bottom; the list stays while the search is focused.',
      good: 'The thread list never moves.', cost: 'One more button in the row, and a menu to open each time; t3code replaced it with A.',
      mock: () => ufSidebar(ufCards(2), { head: ufSearchHead({ focus: true, extra: `<span class="ibtn on">${ic('history', 'sm')}</span>` }), over: `<div class="uf-pop" style="right:34px;top:34px;width:210px;padding:4px 0">${UF_RECENT.map((query, index) => `<div class="uf-pop-row ${index === 0 ? 'hl' : ''}">${ic('history', 'xs mu')}<span class="grow trunc">${query}</span></div>`).join('')}<div class="hr" style="height:1px;background:var(--bv);margin:4px 0"></div><div class="uf-pop-row"><span class="mu">Clear search history</span></div></div>` }) },
    DONT('no search history.', () => NOW['recent-searches']()),
  ],
});
