// Finding and moving between threads: content search, keyboard switching, the triage walk,
// and selecting several threads at once.

const niMark = (text) => `<b style="color:var(--t);font-weight:600">${text}</b>`;
const niYou = () => '<span style="color:var(--ac)">You:</span>';
const niAgent = () => '<span style="color:var(--ok)">Agent:</span>';

// Go To (go_to_picker.rs) over the thread, where the app opens it.
const niGoTo = (rows, { query = 'pay button', foot = '' } = {}) => `<div style="position:absolute;left:310px;top:56px;width:560px;background:var(--panel);border:1px solid var(--b);border-radius:10px;box-shadow:0 18px 48px rgba(0,0,0,.5);overflow:hidden;z-index:5"><div class="row g2" style="height:40px;padding:0 12px;border-bottom:1px solid var(--b);font-size:14px">${ic('search', 'sm mu')}<span>${query}</span><span style="width:1px;height:16px;background:var(--t)"></span></div><div style="padding:4px">${rows}</div>${foot}</div>`;
const niGoToLabel = (text, end = '') => `<div class="row xs" style="padding:8px 8px 4px;color:var(--ph)">${text}<span class="grow"></span>${end}</div>`;
const niGoToTitle = (thread, { hl = false } = {}) => `<div class="row g2" style="height:30px;padding:0 8px;border-radius:6px;font-size:13.5px;${hl ? 'background:var(--hov)' : ''}">${ic('terminal', 'xs mu')}<span>Checkout page with ${niMark('pay button')}</span><span class="sm mu">${thread}</span></div>`;
const niGoToMessage = ({ title, where, who, text, time, hl = false }) => `<div style="padding:5px 8px;border-radius:6px;${hl ? 'background:var(--hov)' : ''}"><div class="row g2" style="font-size:13.5px">${ic('terminal', 'xs mu')}<span class="trunc">${title}</span><span class="grow"></span><span class="xs trunc" style="color:var(--ph);max-width:45%">${where}</span></div><div class="row g2 sm" style="color:var(--mu);margin:2px 0 0 22px"><span class="trunc grow">${who} ${text}</span><span class="xs" style="color:var(--ph)">${time}</span></div></div>`;
const NI_MESSAGE_ROWS = [
  { title: 'Checkout page with pay button', where: 'storefront · This Mac', who: niYou(), text: `Wire the ${niMark('pay button')} to the orders API`, time: '16:07' },
  { title: 'Checkout page with pay button', where: 'storefront · This Mac', who: niAgent(), text: `Next I’ll wire the ${niMark('pay button')} and add end-to-end tests.`, time: '16:06' },
  { title: 'Fix the flaky checkout test', where: 'storefront · Devbox 1', who: niAgent(), text: `The test clicks the ${niMark('pay button')} before the cart has loaded, so…`, time: 'Mon' },
  { title: 'Dark mode for the order emails', where: 'storefront · Devbox 1', who: niYou(), text: `Keep the ${niMark('pay button')} green in both themes`, time: 'Dec 2' },
];

// 1. Content search.
TOPICS.push({
  id: 'content-search', section: 'Finding and moving', title: 'Searching what threads said',
  size: 'wide', rec: 'A',
  now: 'Go To (⌘P, <code>go_to_picker.rs</code>) and the sidebar’s search (<code>sidebar/search.rs</code>) match thread <b>titles</b> only, so “which thread did we decide X in?” means opening threads one by one. Inside a thread, Find (⌘F) already searches the conversation, with case, word and regex options. Each machine’s server keeps every thread’s transcript (<code>transcripts/&lt;id&gt;.json</code>), so a search can run on all machines at once. The image is today’s Go To for “pay button”: two title matches, nothing from inside the threads.',
  nowImg: 'img/now-goto.png',
  options: [
    {
      key: 'A', name: 'Messages in Go To', from: 't3code’s command palette (CommandPaletteThreadItems)',
      desc: 'Typing in Go To also searches every thread’s messages, on every machine. Title matches stay first; under them, <b>Messages</b>: each row is the thread’s title with its project · machine at the right, and in place of the second line a snippet that starts “You:” or “Agent:”, the match in bold, and when that message was written. A title match isn’t repeated below. While machines answer, the foot says “Searching messages…”. Choosing a message opens its thread with Find already on the query, scrolled to that message.',
      good: 'One place to look, the key you already use; lands on the match.', cost: 'Go To’s list gets longer for common words; a server-side search request per machine.',
      mock: () => niWin({ extra: niGoTo(`${niGoToLabel('Threads')}${niGoToTitle('storefront')}${niGoToTitle('api')}${niGoToLabel('Messages', '2 machines')}${NI_MESSAGE_ROWS.map((row, index) => niGoToMessage({ ...row, hl: index === 0 })).join('')}`, { foot: '<div class="row xs" style="height:26px;padding:0 12px;border-top:1px solid var(--b);color:var(--ph)">↵ Open at the message<span class="grow"></span>Searching messages…</div>' }) }),
    },
    {
      key: 'B', name: 'A Search Threads sheet', from: 't3code’s Search project contents (ProjectContentSearchDialog)',
      desc: '⌘⇧F opens a sheet of its own: a search field with Match case, Whole word and Regular expression, and All machines ⌄ · All projects ⌄ beside it. Results are grouped by thread (title, project, machine, “3 matches”), each match a line with its time under it; “12 results in 4 threads”. Choosing one opens the thread with Find on it, as A.',
      good: 'Room for every match and for filters; Go To stays short.', cost: 'Another key and sheet to learn.',
      mock: () => niWin({ extra: `${puDim(0.45)}${puSheet(`<div class="col grow"><div class="row g2" style="height:44px;padding:0 48px 0 14px;border-bottom:1px solid var(--b)">${ic('search', 'sm mu')}<span class="grow" style="font-size:14px">pay button</span><span class="seg"><span>Aa</span><span>ab</span><span>.*</span></span>${puDrop('All machines')}${puDrop('All projects')}</div><div class="sm" style="padding:8px 16px;color:var(--mu)">4 results in 3 threads</div>${[['Checkout page with pay button', 'storefront · This Mac', NI_MESSAGE_ROWS.slice(0, 2)], ['Fix the flaky checkout test', 'storefront · Devbox 1', NI_MESSAGE_ROWS.slice(2, 3)], ['Dark mode for the order emails', 'storefront · Devbox 1', NI_MESSAGE_ROWS.slice(3)]].map(([title, where, rows], group) => `<div style="padding:4px 10px"><div class="row g2" style="height:28px;padding:0 6px;font-size:13.5px">${ic('chev-down', 'xs mu')}${ic('terminal', 'xs mu')}<span>${title}</span><span class="sm mu">${where}</span><span class="grow"></span><span class="xs" style="color:var(--ph)">${rows.length} ${rows.length > 1 ? 'matches' : 'match'}</span></div>${rows.map((row, index) => `<div class="row g2 sm" style="height:26px;padding:0 8px 0 42px;border-radius:6px;color:var(--mu);${group === 0 && index === 0 ? 'background:var(--hov)' : ''}"><span class="trunc grow">${row.who} ${row.text}</span><span class="xs" style="color:var(--ph)">${row.time}</span></div>`).join('')}</div>`).join('')}</div>${puClose()}`, 'left:150px;top:70px;width:860px;height:430px')}` }),
    },
    {
      key: 'C', name: 'The sidebar’s search finds messages too', from: 'Zed’s sidebar filter (Search threads…)',
      desc: 'The sidebar’s search keeps filtering cards, now by what threads said as well as their titles. A card that matched inside shows the best snippet under its title (“You: Wire the <b>pay button</b>…”); opening it opens Find on the query, as A.',
      good: 'Nothing new to open; results stay in the list you scan anyway.', cost: 'One snippet per thread; cards get taller while searching.',
      mock: () => niSidebarFrame(['checkout', 'notes'].map((id, index) => niCard(niThread(id), { active: index === 0 }).replace('</div>\n    <div class="row g15 sm"', `</div><div class="sm trunc" style="color:var(--mu);margin:-2px 0 6px">${index === 0 ? `${niYou()} Wire the ${niMark('pay button')} to the orders API` : `${niAgent()} The ${niMark('pay button')} change is in the notes under Checkout.`}</div>\n    <div class="row g15 sm"`)).join('') + '<div class="xs" style="padding:10px 14px;color:var(--ph)">2 threads · searched 2 machines</div>', { head: niSearchHead('pay button', { focus: true, end: ic('x', 'sm mu') }), h: 420 }),
    },
  ],
});

// 2. Keyboard switching.
const NI_HINTS = ['⌘1', '⌘2', '⌘3', '⌘4', '⌘5', '⌘6'];
TOPICS.push({
  id: 'switching', section: 'Finding and moving', title: 'Switching threads from the keyboard',
  size: 'medium', rec: 'A',
  now: 'There’s no next or previous thread, and ⌘1–⌘9 go to workspace tabs, in Workspaces only (<code>spaces_view.rs</code>, as do ⌘⇧[ and ⌘⇧] for the tabs either side). In Agents the only keyboard way to another thread is Go To and typing its name.',
  nowImg: 'img/now-sidebar.png',
  options: [
    {
      key: 'A', name: 'Number keys, with hints while ⌘ is held', from: 't3code’s thread.jump and thread.previous/next',
      desc: 'In Agents, ⌘1–⌘9 open the first nine cards in sidebar order, and ⌘⇧[ / ⌘⇧] the card above or below (in Workspaces they stay the tabs’). Holding ⌘ for 200 ms shows each card’s key at its bottom right, in place of its pin and terminal icons; a quick shortcut never flashes them, and letting go hides them.',
      good: 'One key per thread; the hints teach the keys.', cost: 'Numbers move as cards reorder.',
      mock: () => niSidebarFrame(niCards(Object.fromEntries(NI_THREADS.map((thread, index) => [thread.id, { hint: NI_HINTS[index] }]))) + note('⌘ held · ⌘⇧[ ⌘⇧] step up and down', 'left:50%;transform:translateX(-50%);bottom:46px')),
    },
    {
      key: 'B', name: 'A recent-threads switcher', from: 'Zed’s thread switcher (ToggleThreadSwitcher, ⌃Tab)',
      desc: '⌃Tab opens a list of threads, most recently opened first, with the one before this one selected; Tab moves on while ⌃ is held, ⇧Tab back, and letting go of ⌃ opens it. Like ⌘Tab between apps.',
      good: 'Flipping between two threads is one keystroke.', cost: 'Reaching a thread you haven’t opened lately means several Tabs.',
      mock: () => niWin({ extra: `<div style="position:absolute;left:390px;top:160px;width:380px;background:var(--panel);border:1px solid var(--b);border-radius:10px;box-shadow:0 18px 48px rgba(0,0,0,.5);padding:4px">${['notes', 'keys', 'runner', 'limiter', 'profile'].map((id, index) => { const thread = niThread(id); return `<div class="row g2" style="height:34px;padding:0 10px;border-radius:6px;${index === 0 ? 'background:var(--sel)' : ''}">${niMono(thread.project)}<span class="grow trunc" style="font-size:13.5px">${thread.title}</span>${niPill(thread)}</div>`; }).join('')}</div>${note('⌃ held · Tab next · ⇧Tab back · let go to open', 'left:440px;top:360px')}` }),
    },
    {
      key: 'C', name: 'A Threads menu in the menu bar', from: 'macOS’s Window menu (Terminal, Safari)',
      desc: 'A Threads menu between View and Window: Previous Thread ⌘⇧[, Next Thread ⌘⇧], then the first nine threads with ⌘1–⌘9 and a check by the open one. The keys are A’s, without hints on the cards.',
      good: 'Where Mac apps keep such keys; easy to find.', cost: 'You look at the menu bar, not the cards, to learn a number.',
      mock: () => frame(`<div class="row" style="height:26px;background:#1e2127;padding:0 14px;gap:18px;font-size:13px"><b></b><b>agentZ</b><span>File</span><span>Edit</span><span>View</span><span style="background:var(--ac);color:#1b1f26;padding:2px 8px;border-radius:4px">Threads</span><span>Window</span><span>Help</span></div>${niMenu([['', 'Previous Thread', '⌘⇧['], ['', 'Next Thread', '⌘⇧]'], '-', ...NI_THREADS.map((thread, index) => [thread.id === 'checkout' ? 'check' : '', thread.title, NI_HINTS[index], { hl: index === 3 }])], 'left:226px;top:28px;min-width:300px')}`, { w: 620, h: 300 }),
    },
  ],
});

// 3. The triage walk.
const niPermissionCard = () => `<div style="border:1px solid var(--b);border-radius:8px;overflow:hidden;margin:4px 0 10px"><div class="row g2" style="height:34px;padding:0 12px;background:rgba(222,193,132,.08);font-size:13px">${ic('pencil', 'sm mu')}Edit .env<span class="grow"></span><span class="sm" style="color:var(--warn)">Waiting for you · 12m</span></div><div class="row g2" style="padding:8px 12px">${puButton('Allow Once <kbd>⌘Y</kbd>')}${puButton('Allow Always')}${puButton('Deny <kbd>⌘⌥Z</kbd>')}</div></div>`;
const niWaitingChip = () => `<span class="row g1 sm" style="height:24px;padding:0 8px;border-radius:12px;background:rgba(222,193,132,.12);color:var(--warn);margin-right:6px">Waiting 1 of 3<span style="color:var(--ph)">· ⌘⇧A next</span></span>`;
TOPICS.push({
  id: 'triage', section: 'Finding and moving', title: 'Going through what waits for you',
  size: 'wide', rec: 'A',
  now: 'agentZ knows what waits for you: approvals (Pending Approval), questions (Awaiting Input) and finished turns you haven’t seen (<code>project_store/attention.rs</code>), and the sidebar shows them on the cards. There’s no key that goes to the next one, and nothing says how long each has waited, though the server has the time each started (<code>busy_since</code>). herdr ranks blocked over unseen over working and has a key for the notification’s agent (prefix o); t3code puts the time beside the state (“Waiting 3m”).',
  nowImg: 'img/now-sidebar.png',
  options: [
    {
      key: 'A', name: 'One key, longest wait first', from: 'herdr’s priority order and open-notification key, with t3code’s times',
      desc: '⌘⇧A opens the thread that has waited longest for you, across projects and machines: approvals and questions first, then finished turns you haven’t seen. Again goes to the next, and it wraps. The header says “Waiting 1 of 3 · ⌘⇧A next”, and each waiting card’s state gets how long it has waited (“Pending Approval · 12m”). It’s in the command palette too.',
      good: 'Clear the queue without touching the sidebar; the oldest first.', cost: 'A key to learn.',
      mock: () => niWin({ sidebar: niSidebar(niCards({ all: { waited: true } }, { active: 'keys' })), thread: niThreadColumn({ thread: niThread('keys'), header: niHeader(niThread('keys'), { end: niWaitingChip() }), conversation: `${niAsk('Rotate the staging API keys')}${puPara('I’ll write the new keys to <code>.env</code> and update the deploy secrets.')}${niPermissionCard()}` }) }),
    },
    {
      key: 'B', name: 'A Waiting list', from: 'herdr’s agent panel sorted by Priority',
      desc: 'A Waiting button in the title bar with a count opens a list of everything that waits for you, oldest first: the state and how long, the title, project and machine. ↑↓ and ↵ open one, and the list stays open until you close it, so you go down it.',
      good: 'You see the whole queue and how old it is before choosing.', cost: 'One more thing in the title bar; the list covers the conversation.',
      mock: () => niWin({ extra: `<span class="row g1 sm" style="position:absolute;right:206px;top:-31px;height:22px;padding:0 8px;border-radius:11px;background:rgba(222,193,132,.14);color:var(--warn)">${ic('bell', 'xs')}3</span><div style="position:absolute;right:150px;top:2px;width:380px;background:var(--panel);border:1px solid var(--b);border-radius:10px;box-shadow:0 18px 48px rgba(0,0,0,.5);padding:4px"><div class="row xs" style="padding:6px 8px;color:var(--ph)">Waiting for you · oldest first<span class="grow"></span>↑↓ ↵</div>${['limiter', 'keys', 'runner'].map((id, index) => { const thread = niThread(id); const [color, label] = id === 'limiter' ? ['var(--ok)', 'Finished, unseen'] : NI_STATE[thread.state]; return `<div style="padding:6px 8px;border-radius:6px;${index === 0 ? 'background:var(--hov)' : ''}"><div class="row g2 sm"><span style="color:${color};font-weight:500">${label}</span><span style="color:var(--ph)">· ${thread.waited}</span></div><div class="row g2" style="font-size:13.5px;margin-top:2px">${niMono(thread.project)}<span class="grow trunc">${thread.title}</span><span class="xs" style="color:var(--ph)">${niMachine(thread)}</span></div></div>`; }).join('')}</div>` }),
    },
    {
      key: 'C', name: 'A Needs you group atop the sidebar', from: 'herdr’s Priority sort, as Zed groups its sidebar',
      desc: 'Threads waiting for you move into a “Needs you” group at the top of the sidebar, oldest first, each with how long it has waited; the rest follow under “Recent” as today. No key of its own (A’s could go with it).',
      good: 'Always in view; no new key or list.', cost: 'Cards jump between groups as their state changes.',
      mock: () => niSidebarFrame(`<div class="row xs" style="padding:4px 14px 6px;color:var(--warn)">Needs you · 3</div>${niCard(niThread('keys'), { waited: true })}${niCard(niThread('runner'), { waited: true })}${niCard(niThread('limiter'), { waited: true })}<div class="row xs" style="padding:10px 14px 6px;color:var(--ph)">Recent</div>${niCard(niThread('profile'))}${niCard(niThread('checkout'), { active: true })}`, { h: 700 }),
    },
  ],
});

// 4. Several threads at once.
const niSelected = { keys: { selected: true }, notes: { selected: true }, limiter: { selected: true } };
TOPICS.push({
  id: 'multi-select', section: 'Finding and moving', title: 'Several threads at once, and Mark Unread',
  size: 'medium', rec: 'A',
  now: 'A card’s menu (right-click) acts on that one thread: Pin, Rename, Archive, Snooze ▸, the checkout’s entries and Delete…. Read state is tracked by itself (<code>viewed.json</code>): a finished turn stays unseen until you open the thread, and there’s no way to put one back.',
  nowImg: 'img/now-sidebar.png',
  options: [
    {
      key: 'A', name: '⌘-click to select, counts in the menu', from: 't3code’s sidebar selection',
      desc: '⌘-click adds or removes a card, ⇧-click selects the cards between. Selected cards are tinted; right-clicking one opens the menu for all of them: Pin (3), Snooze (3) ▸, Archive (3), Mark Unread (2), Delete (3)…. Esc, opening a thread or finishing an action clears the selection. Mark Unread, for a thread whose turn finished, is in the one-thread menu too.',
      good: 'Tidying a dozen threads is one action.', cost: 'Nothing shows the selection’s keys until you try them.',
      mock: () => niSidebarFrame(niCards(niSelected), { h: 620, over: niMenu([['pin', 'Pin (3)'], ['clock', 'Snooze (3)', '', { sub: true }], ['archive', 'Archive (3)', '', { hl: true }], ['mail-dot', 'Mark Unread (2)'], '-', ['trash', 'Delete (3)…', '', { danger: true }]], 'left:110px;top:300px;min-width:170px') }),
    },
    {
      key: 'B', name: 'A, with a bar for the selection', from: 'Linear’s bulk-action bar',
      desc: 'As A, and while two or more cards are selected the sidebar’s foot becomes a bar: “3 selected”, Archive, Snooze ▾, Mark Unread, and × to clear.',
      good: 'The actions are visible without a right-click.', cost: 'The foot’s Settings, Usage and Stats hide meanwhile.',
      mock: () => niSidebarFrame(niCards(niSelected), { h: 620, foot: `<div class="row g2" style="height:40px;flex:none;border-top:1px solid var(--b);padding:0 8px 0 12px;background:#2a3546;font-size:13px"><span>3 selected</span><span class="grow"></span><span class="ibtn">${ic('archive', 'sm')}</span><span class="ibtn">${ic('clock', 'sm')}</span><span class="ibtn">${ic('mail-dot', 'sm')}</span><span class="ibtn">${ic('x', 'sm')}</span></div>` }),
    },
    {
      key: 'C', name: 'Mark Unread only', from: 'macOS Mail’s Mark as Unread',
      desc: 'No selection: the one-thread menu gets Mark Unread (⌘⇧U) for a finished thread, which puts its unseen dot back and counts it as waiting again.',
      good: 'The smallest change; the escape hatch you’d use daily.', cost: 'Archiving or snoozing ten threads is still ten right-clicks.',
      mock: () => niSidebarFrame(niCards({ notes: { unread: true } }), { h: 620, over: niMenu([['pin', 'Pin'], ['pencil', 'Rename'], ['archive', 'Archive'], ['clock', 'Snooze', '', { sub: true }], ['mail-dot', 'Mark Unread', '⌘⇧U', { hl: true }], '-', ['trash', 'Delete…', '', { danger: true }]], 'left:120px;top:430px;min-width:170px') }),
    },
  ],
});
