// The December 26 backlog's items 2 (one layout with a side panel) and 7 (terminals in the agent
// panel). Drawn with mock-layout.js; the yellow ring in a mock is the board's, for where to look.
{
  const { ic, btn, panelBtn, crumbs, header, details, THREAD } = LY;

  // ---------- the window in each state ----------
  // Where the panel's icon is: in the title bar, the thread's header, or the corner under the title
  // bar, which is the header's end while the panel is closed and its tabs' end while it's open.
  const chrome = (where, state, hot) => {
    const open = state !== 'closed';
    const icon = panelBtn(open, hot);
    const size = `${btn('plus')}${btn(state === 'large' ? 'minimize' : 'maximize')}`;
    return {
      title: where === 'title' ? icon : '',
      head: where === 'header' || (where === 'corner' && !open) ? icon : '',
      end: size + (where === 'header' ? btn('close') : where === 'corner' ? icon : ''),
    };
  };
  const back = { title: THREAD, menu: false };
  const OPEN = {
    file: { icon: ic('typescript'), title: 'pay.ts', folder: 'src/lib' },
    dev: { icon: LY.dotted(ic('terminal'), 'ac'), title: 'npm run dev' },
  };
  // The thread, `w` wide, or `inPlace` of it a file or a terminal. The agent panel is beside it
  // where there's room for both, else behind the header's Details button.
  const threadArea = (w, { head = '', inPlace, hotBack, hotFile, other, column, panel, short, floating } = {}) => {
    const title = other ? LY.OTHER : THREAD;
    const parts = inPlace ? [{ ...back, title, hot: hotBack }, OPEN[inPlace]] : [{ title, menu: true }];
    const docked = w >= 800;
    const tools = inPlace === 'file' ? (w <= 400 ? btn('ellipsis') : LY.FILE_TOOLS) : inPlace === 'dev' ? btn('ellipsis') : '';
    const body = inPlace === 'file' ? LY.code() : inPlace === 'dev' ? LY.terminal() : LY.conversation({ hotFile, other, short });
    const beside = docked ? column || LY.agentPanel(panel) : '';
    const card = floating ? `<div class="ly-card-panel" style="height:${floating}px">${LY.agentPanel({ ...panel, tall: false })}</div>` : '';
    return LY.column(`${header(crumbs(parts, { narrow: w <= 400 }), `${tools}${column && docked ? '' : details(docked || !!floating)}${head}`)}<div class="ly-beside"><div class="ly-fill">${body}</div>${beside}</div>${card}`, { w });
  };
  // The app's widths (shell/panel_sizes.rs): on a laptop the thread keeps 560 px beside the panel,
  // on a wide window it keeps its agent panel and 860 px.
  const widths = (w, side) => {
    const room = w - side;
    if (w >= 1640) return 280 + Math.min(860, Math.max(560, Math.round((room - 280) / 2)));
    return Math.max(room - Math.max(360, room - 560), 320);
  };
  const app = (where, { w = 1440, h = 900, side = 290, state = 'closed', tabs = ['file'], on = tabs[0], mode, hot, active = 0, sidebar = {}, tabBody, main, small, ...thread } = {}) => {
    const icons = chrome(where, state, hot);
    const bar = LY.title({ mode, end: icons.title, small, sidebar: side > 0 });
    const list = side ? LY.sidebar({ w: side, active, ...sidebar }) : '';
    const threadWidth = state === 'open' ? widths(w, side) : w - side;
    const area = main || (state === 'large'
      ? LY.group(tabs, on, icons.end, { pinned: 'thread', body: tabBody })
      : threadArea(threadWidth, { head: icons.head, ...thread }) + (state === 'open' ? `<div class="ly-col line" style="flex:1">${LY.group(tabs, on, icons.end, { body: tabBody })}</div>` : ''));
    return LY.win({ w, h, bar, side: list, main: area });
  };
  const SMALL = { w: 940, h: 520, side: 220, small: true, short: true };
  const LAPTOP = 'A MacBook, 1440 px wide';
  const WIDE = 'A wide monitor, 2560 px wide, drawn smaller';
  const wideSize = { w: 2560, h: 1180 };
  const both = (laptop, wide) => LY.sheet([LY.step('', LAPTOP, laptop), LY.step('', WIDE, LY.wide(wide))]);

  // ---------- 2. one layout ----------
  const LAYOUT = 'One layout with a side panel';

  const iconMock = (where) => LY.sheet([
    LY.step(1, 'Closed: the thread and its agent panel', LY.top(214, app(where, { hot: true }))),
    LY.step(2, 'Open: what you opened stands beside the thread', LY.top(214, app(where, { hot: true, state: 'open' }))),
    LY.step(3, 'Full screen: the thread is one of the tabs', LY.top(214, app(where, { hot: true, state: 'large', tabs: ['thread', 'file', 'dev'], on: 'file' }))),
  ]);
  TOPICS.push({
    id: 'layout-icon', section: LAYOUT, title: 'The side panel’s icon', size: 'wide', component: true, rec: 'A',
    ask: 'The three-way switch goes in every option. I’d take A: the icon never moves, and it mirrors the sidebar’s.',
    now: 'The title bar has Full Screen, Side and Workspace, with keys ⌘⌥1 to ⌘⌥3. Only in Side does the thread’s header have the panel’s icon, and the panel’s own × hides it too.',
    nowImg: 'img-layout/now-switch.png',
    issues: ['Three words always on screen for something you rarely change.', 'Two controls hide the panel.'],
    options: [
      { key: 'A', name: 'In the title bar, at its right end', from: 'VS Code and Xcode; agentZ’s sidebar icon', desc: 'The sidebar’s icon is at the left end, the panel’s at the right. It’s always in the same place, whatever is open. ⌘⌥B does the same, as in Zed and t3code. <b>Goes:</b> the switch and its three keys, the icon in the thread’s header, the panel’s ×.', good: 'One icon that never moves.', cost: 'It’s a row above the panel it opens.', ui: { panelIcon: () => 'title' }, mock: () => iconMock('title') },
      { key: 'B', name: 'In the thread’s header, as in Side', from: 'agentZ today, in Side', desc: 'At the end of the header, after Details. <b>Goes:</b> the switch and its three keys.', good: 'Where it was.', cost: 'It moves left as the panel opens, and full screen has no such header, so the panel keeps its ×.', ui: { panelIcon: () => 'header' }, mock: () => iconMock('header') },
      { key: 'C', name: 'In the corner under the title bar', from: 't3code', desc: 'Closed, it ends the thread’s header; open, it ends the panel’s tabs. That’s the same spot. <b>Goes:</b> the switch and its three keys, the panel’s ×.', good: 'On the panel itself, and it doesn’t move.', cost: 'One more button in the row with the tabs.', ui: { panelIcon: () => 'corner' }, mock: () => iconMock('corner') },
    ],
  });

  const openMock = (ui, last) => {
    const where = ui.panelIcon();
    return LY.sheet([
      LY.step(1, 'The panel is closed. You click pay.ts in the reply.', app(where, { ...SMALL, hotFile: true })),
      LY.step(2, 'It takes the thread’s place, and the panel stays closed. The thread’s title goes back, and so does Esc.', app(where, { ...SMALL, inPlace: 'file', hotBack: true })),
      ...last.map(([text, options], i) => LY.step(i + 3, text, app(where, { ...SMALL, ...options }))),
    ], 'two');
  };
  const besideStep = ['You click the icon. pay.ts moves beside the thread, and from now on everything opens there, as tabs.', { state: 'open', tabs: ['file'], hot: true }];
  TOPICS.push({
    id: 'layout-open', section: LAYOUT, title: 'Opening something', size: 'wide', rec: 'A',
    ask: 'Your rule, drawn: closed, it opens in the thread’s place; open, beside the thread. What’s left to pick is what the icon does with what’s already open. I’d take A: neither the thread nor the file gets lost. What opens still fades in, as you picked on December 22; say so if that should go too.',
    now: 'The mode decides. Full Screen puts a file in the thread’s place, Side opens the panel by itself, and Workspace gives it a new tab at the top.',
    nowImg: 'img-layout/now-opening.png',
    options: [
      { key: 'A', name: 'It moves what’s open beside the thread', from: 'agentZ’s switch today, from Full Screen to Side', desc: 'Click the icon over a file and the thread comes back with the file beside it. Click it again and you have the thread alone; the tabs are kept. A subthread, a chat, the changes and a terminal do the same. <b>Goes:</b> Side’s habit of opening the panel by itself.', good: 'You never lose the thread or the file.', mock: (ui) => openMock(ui, [besideStep, ['You click it again: the thread alone. The tabs are there the next time.', { hot: true }]]) },
      { key: 'B', name: 'It only shows and hides the panel', from: 'Zed’s docks', desc: 'The file stays in the thread’s place, and the panel opens with the tabs it had. <b>Goes:</b> Side’s habit of opening the panel by itself.', good: 'The icon does one thing.', cost: 'You can end up with a file, the changes and no thread.', mock: (ui) => openMock(ui, [['You click the icon. pay.ts stays where it is, and the panel opens with the tabs it had.', { inPlace: 'file', state: 'open', tabs: ['changes'], hot: true }], ['You go back to the thread. What you open next is a tab.', { state: 'open', tabs: ['changes', 'sub'], on: 'sub' }]]) },
      { key: 'C', name: 'It moves it both ways', from: 'agentZ’s switch today, both ways', desc: 'As A, and closing the panel puts the tab you were in back in the thread’s place. <b>Goes:</b> Side’s habit of opening the panel by itself.', good: 'Closing the panel gives a file more room.', cost: 'To see only the thread takes two clicks.', mock: (ui) => openMock(ui, [besideStep, ['You click it again: pay.ts is back in the thread’s place.', { inPlace: 'file', hot: true }]]) },
    ],
  });

  const LARGE = ['thread', 'file', 'dev'];
  const stack = (...groups) => `<div class="ly-stack">${groups.join('')}</div>`;
  const threadWithPanel = `<div class="ly-beside"><div class="ly-fill">${LY.conversation()}</div>${LY.agentPanel()}</div>`;
  const largeMock = (ui, kind) => {
    const where = ui.panelIcon();
    const { end } = chrome(where, 'large');
    const own = `${details(true)}`;
    const side = kind === 'B' ? 0 : 290;
    if (kind === 'C') {
      const split = (w, first, rest) => app(where, { w, h: w > 2000 ? 1180 : 900, state: 'large', main: `${LY.group(['thread'], 'thread', details(first > 800), { pinned: 'thread', w: first, body: first > 800 ? threadWithPanel : LY.conversation() })}${rest}` });
      return both(split(1440, 575, LY.group(['file', 'dev'], 'file', end, { focus: true })), split(2560, 1135, LY.group(['file', 'dev'], 'file', end, { focus: true })));
    }
    const laptop = app(where, { side, state: 'large', tabs: LARGE, on: 'thread', main: LY.group(LARGE, 'thread', `${own}${end}`, { pinned: 'thread', body: threadWithPanel }) });
    const wide = app(where, { ...wideSize, side, state: 'large', main: `${LY.group(['thread', 'sub'], 'thread', own, { pinned: 'thread', w: Math.round((2560 - side) / 2), body: threadWithPanel })}${stack(LY.group(['file', 'changes'], 'file', end, { focus: true }), LY.group(['dev', 'shell'], 'dev', ''))}` });
    return LY.sheet([LY.step('', `${LAPTOP}: one line of tabs, the thread first`, laptop), LY.step('', `${WIDE}, split in three`, LY.wide(wide))]);
  };
  TOPICS.push({
    id: 'layout-large', section: LAYOUT, title: 'The panel, full screen', size: 'wide', rec: 'A',
    ask: 'The button at the end of the tabs makes the panel full screen and back, as today, and the thread joins by itself. I’d take A: it’s what you asked for, and you still see which threads need you.',
    now: 'Full Screen on the panel covers the thread: only the panel’s tabs are left. Threads next to each other are Workspace’s.',
    nowImg: 'img-layout/now-large.png',
    options: [
      { key: 'A', name: 'The thread is the first tab', from: 'your words; a browser’s pinned tab', desc: 'It comes first and has no ×, as it’s the thread you’re in. Its header goes, since the tab has its name, and Details moves to the end of the tabs. Splits stay: Split Right, Split Down, or drag a tab to an edge. The tab you were in stays in front, and leaving full screen puts the thread back. <b>Goes:</b> Workspace, whose tabs and splits these are.', good: 'Everything of the thread in one line, and the sidebar still there.', mock: (ui) => largeMock(ui, 'A') },
      { key: 'B', name: 'The same, over the sidebar too', from: 'Zed’s zoomed panel', desc: 'As A, and the sidebar steps aside until you leave full screen, or click its icon. <b>Goes:</b> Workspace.', good: '290 px more on a laptop.', cost: 'You can’t see which other thread needs you.', mock: (ui) => largeMock(ui, 'B') },
      { key: 'C', name: 'The thread in a split of its own', from: 'agentZ’s Workspace, herdr’s panes', desc: 'It joins as the first half, and the other tabs share the second. <b>Goes:</b> Workspace.', good: 'The thread stays in sight.', cost: 'On a laptop that’s hardly more than the panel beside the thread.', mock: (ui) => largeMock(ui, 'C') },
    ],
  });

  const going = (ui, kind) => {
    const where = ui.panelIcon();
    const other = { active: 1, other: true };
    const beforeSide = app(where, { ...SMALL, state: 'open', tabs: ['file', 'dev'], sidebar: { hot: 1 } });
    const beforeLarge = app(where, { ...SMALL, state: 'large', tabs: ['thread', 'file', 'dev'], on: 'file', sidebar: { hot: 1 } });
    const large = (names, on, options = {}) => app(where, { ...SMALL, active: 1, state: 'large', main: LY.group(names, on, `${details(false)}${chrome(where, 'large').end}`, { pinned: on }), ...options });
    const after = {
      A: [['The panel stays open, now with that thread’s own tabs.', app(where, { ...SMALL, ...other, state: 'open', tabs: ['otherChanges'] })], ['It stays full screen, with that thread and its tabs.', large(['other', 'otherChanges'], 'other')]],
      B: [['That thread’s panel was closed, so it closes.', app(where, { ...SMALL, ...other })], ['Full screen ends too.', app(where, { ...SMALL, ...other })]],
      C: [['Only the thread changes. pay.ts and the terminal stay.', app(where, { ...SMALL, ...other, state: 'open', tabs: ['file', 'dev'] })], ['It joins as another tab.', large(['thread', 'other', 'file', 'dev'], 'other')]],
    }[kind];
    return LY.sheet([
      LY.step(1, 'The panel is open. You click Upgrade Next.js to 15.', beforeSide), LY.step('', after[0][0], after[0][1]),
      LY.step(2, 'The same, full screen.', beforeLarge), LY.step('', after[1][0], after[1][1]),
    ], 'two');
  };
  TOPICS.push({
    id: 'layout-threads', section: LAYOUT, title: 'Going to another thread', size: 'wide', rec: 'A',
    ask: 'What the panel does as you click through the sidebar. I’d take A: nothing opens or closes unless you click the icon.',
    now: 'In Side the panel is each thread’s own: it opens and closes by itself as you click through the sidebar. In Workspace a click opens the thread in a new tab, next to the others.',
    nowImg: 'img-layout/now-threads.png',
    options: [
      { key: 'A', name: 'The panel stays as it is, with that thread’s tabs', from: 'Zed’s docks, which are the window’s and not a file’s', desc: 'Closed, open or full screen is one state for the whole app, set only by the icon. The tabs are each thread’s. One with nothing opened yet shows its changes; a chat has none, so it shows alone. To see two threads at once, drag one from the sidebar onto the panel, as today. <b>Goes:</b> the panel’s state for each thread.', good: 'The icon is the only thing that opens or closes it.', mock: (ui) => going(ui, 'A') },
      { key: 'B', name: 'As you left each thread', from: 'agentZ today, in Side; t3code', desc: 'Each thread remembers whether its panel was open. A new thread starts with it closed. <b>Goes:</b> nothing more.', good: 'A thread comes back as it was.', cost: 'The panel comes and goes as you click through threads, and you open it again in each new one.', mock: (ui) => going(ui, 'B') },
      { key: 'C', name: 'The tabs stay, the thread joins them', from: 'agentZ’s Workspace', desc: 'One set of tabs for the app. Full screen, a click on a thread adds a tab. <b>Goes:</b> each thread’s own tabs.', good: 'Several threads and their files together.', cost: 'Files of one thread stay beside another, and tabs pile up.', mock: (ui) => going(ui, 'C') },
    ],
  });

  // ---------- what goes with Workspace ----------
  const pane = (icon, name, detail, body, { focus, w } = {}) => `<div class="ly-group ${focus ? 'focus' : ''}" style="${w ? `width:${w}px;flex:none` : 'flex:1'}"><div class="ly-pane-h">${icon}<b>${name}</b><small>${detail}</small><span class="ly-grow"></span>${focus ? ['ellipsis', 'split', 'split_down', 'maximize', 'close'].map((name) => btn(name)).join('') : ''}</div><div class="ly-fill">${body}</div></div>`;
  const workspaceToday = (marks = false) => {
    const n = (number, style) => (marks ? `<b class="ly-no" style="${style}">${number}</b>` : '');
    const bar = `<div class="ly-tabs"><span class="ly-menu-btn">${ic('layout_workspace')}storefront${ic('chevron_down', 12)}</span>${[['thread', '+2', true], ['other', ''], ['sub', '']].map(([name, more, on]) => `<span class="ly-tab ${on ? 'on' : ''}">${LY.TAB[name].icon()}<span class="t">${LY.TAB[name].title}</span>${more ? `<em>${more}</em>` : ''}${on ? ic('close', 12, 'mu') : ''}</span>`).join('')}<span class="ly-grow"></span><span class="ly-end">${btn('plus')}</span></div>`;
    const panes = `<div class="ly-beside">${pane(LY.dotted(LY.logo(), 'ac'), THREAD, 'Claude Agent', LY.conversation(), { focus: true, w: 600 })}${stack(pane(ic('typescript'), 'pay.ts', 'src/lib', LY.code()), pane(LY.dotted(ic('terminal'), 'ac'), 'npm run dev', 'storefront', LY.terminal({ flush: true })))}</div>`;
    const foot = `<div class="ly-status">${btn('list_tree', { on: true })}${btn('folder')}<i></i><span>${ic('laptop')}This Mac</span><span>${ic('git_branch')}main</span><span>${ic('file_diff')}<span class="ly-added">+266</span><span class="ly-removed">−5</span></span><span class="ly-grow"></span><span>${ic('bot')}2</span><span>${ic('gauge')}48% left</span>${btn('settings')}${btn('threads_sidebar_right_closed')}</div>`;
    const window = LY.win({ bar: LY.title({ mode: 'workspace' }), side: LY.sidebar({ subs: true, marks: [0, 1], foot: false }), main: `<div class="ly-col" style="flex:1">${bar}${panes}</div>`, foot });
    return `<div style="position:relative">${window}${n(1, 'left:1066px;top:7px')}${n(2, 'left:1000px;top:45px')}${n(3, 'left:704px;top:81px')}${n(4, 'left:332px;top:22px')}${n(5, 'left:250px;top:222px')}${n(6, 'left:21px;top:844px')}${n(7, 'left:640px;top:873px')}</div>`;
  };
  const FATE = [
    [1, 'The switch, ⌘⌥1 to ⌘⌥3', 'moves', 'The panel’s icon, ⌘⌥B'],
    [2, 'Tabs at the top', 'moves', 'The panel’s line of tabs'],
    [3, 'Splits', 'stays', 'In the panel, beside the thread or full screen'],
    ['', 'Two threads side by side', 'stays', 'Drag one from the sidebar onto the panel'],
    [4, 'Workspaces and their menu', 'goes', 'Your threads are in the sidebar as before'],
    ['', 'Saved layouts', 'goes', ''],
    ['', 'New, open and delete a worktree there', 'goes', 'New Thread makes worktrees already'],
    ['', 'Shells without a thread', 'moves', 'New Thread’s Terminal. Those open now become terminals in the sidebar'],
    [5, 'Subthreads, chats and terminals under a thread in the sidebar', 'goes', 'The agent panel lists them'],
    [6, 'The sidebar turned to files, ⌘⇧E', 'moves', 'The agent panel’s Files, same key'],
    [7, 'The status line and the agent panel’s card', 'goes', 'The agent panel has the branch, changes and usage'],
    ['', 'An empty pane’s list', 'moves', 'The + after the tabs'],
    ['', 'The count of waiting agents beside the switch', 'goes', 'Each thread’s card says it'],
    ['', 'Settings’ Tabs in panes, a phone’s Workspaces page', 'goes', ''],
  ];
  const fate = (changed = {}) => `<div class="ly-fate"><div class="h"><span></span><span>In Workspace today</span><span></span><span>After</span></div>${FATE.map(([number, what, verdict, where]) => {
    const [newVerdict, newWhere] = changed[what] || [verdict, where];
    return `<div class="${changed[what] ? 'changed' : ''}"><span>${number ? `<b class="ly-no">${number}</b>` : ''}</span><span>${what}</span><span class="${newVerdict}">${{ goes: 'Goes', moves: 'Moves', stays: 'Stays' }[newVerdict]}</span><span>${newWhere}</span></div>`;
  }).join('')}</div>`;
  const workspaceMock = (changed, extra = '') => `<div class="m ly-sheet row"><div>${`<div style="zoom:.6">${workspaceToday(true)}</div>`}${extra}</div>${fate(changed)}</div>`;
  const plusMenu = `<div class="ly-cap" style="margin:20px 2px 9px"><span>The + after the tabs, with your layouts</span></div><div class="ly-menus"><div class="ly-menu"><div>Changes<em>⌘D</em></div><div>New Terminal</div><div>New Subchat</div><hr><div class="on">Open Layout${ic('chevron_right', 14, 'mu')}</div><div>Save Layout…</div></div><div class="ly-menu" style="margin-top:86px"><div>Code and server</div><div>Three shells</div></div></div>`;
  const linesKept = `<div class="ly-cap" style="margin:20px 2px 9px"><span>The sidebar, with the lines kept</span></div><div class="ly-clip" style="width:290px;height:300px">${LY.sidebar({ subs: true, foot: false })}</div>`;
  TOPICS.push({
    id: 'layout-workspace', section: LAYOUT, title: 'What goes with Workspace', size: 'wide', rec: 'A',
    ask: 'It takes back what you picked for Workspace in Small and Wide (topics 2 to 4 and 18 to 23). No thread, chat or running shell is lost. I’d take A: the panel and the agent panel already have what you’d miss.',
    now: 'Workspace is a mode of its own: workspaces with tabs at the top, each split in panes, lines under each thread in the sidebar, and a status line in place of the agent panel.',
    nowImg: 'img-layout/now-workspace.png',
    options: [
      { key: 'A', name: 'All of it', from: 'your words', desc: 'Splits stay, as part of the panel. Everything else goes or is somewhere already: the table names each thing. <b>Goes:</b> workspaces, saved layouts, the lines in the sidebar, the status line, Tabs in panes.', good: 'One layout to learn, and much less to look after.', cost: 'A saved layout with its commands has no replacement.', mock: () => workspaceMock({}) },
      { key: 'B', name: 'All but the saved layouts', from: 'agentZ’s Workspace, iTerm2’s arrangements', desc: 'Save Layout and Open Layout move to the menu of the + after the tabs. A layout opens its shells and commands in the thread’s folder. <b>Goes:</b> the rest, as in A.', good: 'A dev server and tests start together again.', cost: 'Two more entries in that menu.', mock: () => workspaceMock({ 'Saved layouts': ['stays', 'In the menu of the + after the tabs'] }, plusMenu) },
      { key: 'C', name: 'All but the lines in the sidebar', from: 'agentZ’s Workspace, Zed’s project panel', desc: 'The open thread shows its subthreads, chats and terminals under it, a line each, with a chevron that folds them. <b>Goes:</b> the rest, as in A.', good: 'They stay in reach on a laptop, where the open panel hides the agent panel.', cost: 'The same list twice when the agent panel is there. You asked for these only in Workspace.', mock: () => workspaceMock({ 'Subthreads, chats and terminals under a thread in the sidebar': ['stays', 'Under the open thread'] }, linesKept) },
    ],
  });

  // ---------- what's left in Settings ----------
  const select = (value, open) => `<span class="ly-select ${open ? 'open' : ''}">${value}${ic('chevron_down', 12)}</span>`;
  const setting = (name, text, control, cls = '') => `<div class="ly-set ${cls}"><div><b>${name}</b><p>${text}</p></div>${control}</div>`;
  const choices = (list, on) => `<div class="ly-menu ly-choices">${list.map((label) => `<div class="${label === on ? 'on' : ''}">${label}${label === on ? ic('check', 14, 'mu') : ''}</div>`).join('')}</div>`;
  const SETTINGS = {
    style: setting('Thread panel', 'Docked at the thread’s right, or a card over the conversation’s top right.', select('Docked')),
    widths: setting('Panel widths', 'Whose widths the thread panel and the side panel keep when you drag their edges.', select('Each thread its own')),
    tabs: (cls) => setting('Tabs in panes', 'In Workspace mode, each pane has tabs of its own instead of the workspace’s at the top.', '<span class="ly-toggle"><i></i></span>', cls),
    reset: setting('Reset layout', 'Puts the sidebar, the thread panel, the side panel and the terminals back to their default sizes.', '<span class="ly-button">Reset Layout</span>'),
  };
  const settingsPage = (rows) => `<div class="ly-settings"><h4>Panels</h4><div class="ly-set-box">${rows.join('')}</div></div>`;
  const settingsMock = (rows) => `<div class="m ly-sheet">${settingsPage(rows)}</div>`;
  const goesRow = SETTINGS.tabs('goes');
  TOPICS.push({
    id: 'layout-settings', section: LAYOUT, title: 'What’s left for Settings', size: 'wide', rec: 'A',
    ask: 'Settings › Appearance › Panels. The struck-out row goes in every option. I’d take A: the icon remembers, so there’s nothing to set.',
    now: 'Panels has Thread panel, Panel widths, Tabs in panes and Reset layout. The three modes aren’t in Settings; the switch is the only place.',
    nowImg: 'img-layout/now-settings.png',
    options: [
      { key: 'A', name: 'Nothing', from: 'new', desc: 'The icon is the only control, and it stays as you left it. <b>Goes:</b> Tabs in panes.', good: 'Nothing to set, nothing to look for.', mock: () => settingsMock([SETTINGS.style, SETTINGS.widths, goesRow, SETTINGS.reset]) },
      { key: 'B', name: 'Where things open', from: 'new', desc: 'One row for someone who always wants the same: as the panel is (the default), always beside the thread, or always in its place. <b>Goes:</b> Tabs in panes.', good: 'Side’s habit, a click that opens the panel, is still there for who wants it.', cost: 'A second thing that decides what the icon already does.', mock: () => settingsMock([setting('Where things open', 'A file, a subthread, a chat, the changes or a terminal: as the side panel is, or always the same.', select('As the panel is', true) + choices(['As the panel is', 'Always beside the thread', 'Always in the thread’s place'], 'As the panel is'), 'hl'), SETTINGS.style, SETTINGS.widths, goesRow, SETTINGS.reset]) },
      { key: 'C', name: 'Each thread its own panel, or one for all', from: 'agentZ’s Panel widths', desc: 'Panel widths also says whether the panel stays open from thread to thread, so both answers of the last topic but one are there. <b>Goes:</b> Tabs in panes.', good: 'No new row.', cost: 'One setting for two things.', mock: () => settingsMock([SETTINGS.style, setting('Panels', 'Whether the side panel, open or closed, and the panels’ widths are the same for every thread or each thread’s own.', select('The same for every thread', true) + choices(['The same for every thread', 'Each thread its own'], 'The same for every thread'), 'hl'), goesRow, SETTINGS.reset]) },
    ],
  });

  // ---------- 7. terminals in the agent panel ----------
  const TERMINALS = 'Terminals in the agent panel';
  const termMock = (ui, options, text) => {
    const where = ui.panelIcon();
    const base = { inPlace: 'dev', panel: { on: 'dev' }, ...options };
    return LY.sheet([LY.step('', `${LAPTOP}. ${text}`, app(where, base)), LY.step('', WIDE, LY.wide(app(where, { ...wideSize, ...base })))]);
  };
  TOPICS.push({
    id: 'terminal-back', section: TERMINALS, title: 'The way back from a terminal', size: 'wide', rec: 'A',
    ask: 'The side panel is closed here. In every option the agent panel stays whole, the terminal opens in the thread’s place, and its row is lit. I’d take A: it’s how you go back from a chat.',
    now: 'In Full Screen a click on a terminal swaps the whole agent panel for a list of terminals, with a line back to the thread over it. In Side it opens in a drawer under the conversation.',
    nowImg: 'img-layout/now-terminal.png',
    issues: ['The branch, the changes, the subthreads and the usage go away while you read a terminal.'],
    options: [
      { key: 'A', name: 'Above it: the thread’s title', from: 'agentZ’s chats and subthreads; t3code’s breadcrumb', desc: 'The header says project, thread, terminal, as it does for a chat. A click on the thread’s title goes back, and so does ⌘J. Esc stays the terminal’s. <b>Goes:</b> the list of terminals that took the agent panel’s place, with its line back.', good: 'What you know from chats, with nothing new on screen.', cost: 'The title doesn’t look like a button until the pointer is on it.', mock: (ui) => termMock(ui, { hotBack: true }, 'The thread’s title in the header goes back.') },
      { key: 'B', name: 'In the list: a line back at its top', from: 'agentZ today, over files and terminals', desc: 'The line with ‹, the agent and the thread’s name stays, over the whole agent panel now. The title above works too. <b>Goes:</b> the list of terminals that took the agent panel’s place.', good: 'A clear button, the same one as over files.', cost: 'The panel moves down a row each time a terminal opens.', mock: (ui) => termMock(ui, { panel: { on: 'dev', top: LY.backLine(true) } }, 'A line over the agent panel goes back.') },
      { key: 'C', name: 'In the list: the thread, before its terminals', from: 't3code’s parent row in Lineage', desc: 'While a terminal is open, Terminals starts with the thread itself. You go from one to the other in the same list. The title above works too. <b>Goes:</b> the list of terminals that took the agent panel’s place, with its line back.', good: 'Next to the row you just clicked.', cost: 'The terminals move down a row as one opens, and a thread isn’t a terminal.', mock: (ui) => termMock(ui, { panel: { on: 'dev', thread: 'hot' } }, 'The thread is the first row under Terminals.') },
    ],
  });

  const besideMock = (ui, kind) => {
    const where = ui.panelIcon();
    const strip = `<div class="ly-strip"><span class="on">${LY.dotted(ic('terminal'), 'ac')}npm run dev${ic('close', 12, 'mu')}</span><span>${ic('terminal')}Shell</span><i></i>${btn('plus')}</div>${LY.terminal()}`;
    const options = { state: 'open', tabs: kind === 'B' ? ['file', 'dev'] : ['file', 'dev', 'shell'], on: 'dev', panel: { on: 'dev' }, ...(kind === 'B' ? { tabBody: strip } : {}) };
    const laptop = kind === 'C'
      ? app(where, { ...options, side: 0, main: `${LY.column(`${header(crumbs([{ title: THREAD, menu: true }]), `${details(true)}${chrome(where, 'open').head}`)}<div class="ly-beside"><div class="ly-fill">${LY.conversation()}</div>${LY.agentPanel({ on: 'dev' })}</div>`, { w: 840 })}<div class="ly-col line" style="flex:1">${LY.group(options.tabs, 'dev', chrome(where, 'open').end)}</div>` })
      : app(where, { ...options, floating: 684 });
    const text = kind === 'C' ? 'The agent panel stays, and the sidebar steps aside.' : 'The agent panel is behind Details, shown here open.';
    return LY.sheet([LY.step('', `${LAPTOP}. ${text}`, laptop), LY.step('', `${WIDE}. Everything has room.`, LY.wide(app(where, { ...wideSize, ...options })))]);
  };
  TOPICS.push({
    id: 'terminal-beside', section: TERMINALS, title: 'A terminal beside the thread', size: 'wide', rec: 'A',
    ask: 'The terminal opens beside the thread, as a chat or a file does, and ⌘J does the same. The thread is there, so there’s no way back to pick. I’d take A: a terminal is then a tab like any other.',
    now: 'In Side a click on a terminal opens a drawer under the conversation, unless the terminals were moved to the panel’s one Terminal tab, which has a strip of its own for several.',
    nowImg: 'img-layout/now-terminal-side.png',
    options: [
      { key: 'A', name: 'A tab for each terminal', from: 't3code’s right panel, Zed’s terminal tabs', desc: 'Its tab has its name and a dot while it runs. A click on its row goes to its tab. Closing the tab leaves it running; × in the list ends it. On a laptop the agent panel is behind Details while the side panel is open, as for everything else. <b>Goes:</b> the drawer under the conversation, the Terminal tab and its strip.', good: 'Two terminals can be split, or stand beside a file.', mock: (ui) => besideMock(ui, 'A') },
      { key: 'B', name: 'One tab for all of them', from: 'agentZ today, in the panel', desc: 'The Terminal tab says which one shows, with a strip under it once there are several. <b>Goes:</b> the drawer under the conversation.', good: 'Fewer tabs.', cost: 'Two rows of tabs, and only one terminal in sight at a time.', mock: (ui) => besideMock(ui, 'B') },
      { key: 'C', name: 'As A, and the agent panel stays on a laptop', from: 'new', desc: 'While the side panel is open on a laptop, the sidebar steps aside in place of the agent panel, and its icon brings it back. It takes back Small and Wide’s topic 24. <b>Goes:</b> what goes in A.', good: 'The whole list stays, as you asked for the closed panel.', cost: 'Your other threads are out of sight, and the side panel is no wider.', mock: (ui) => besideMock(ui, 'C') },
    ],
  });

  // Today's pictures (img-layout/now-*.png) are screenshots of these.
  const column = LY.terminalColumn();
  const drawer = (w) => `<div class="ly-drawer"><div class="ly-strip"><span class="on">${LY.dotted(ic('terminal'), 'ac')}npm run dev${ic('close', 12, 'mu')}</span><span>${ic('terminal')}Shell</span><i></i>${btn('plus')}${btn('maximize')}</div>${LY.terminal({ flush: true })}</div>`;
  const withDrawer = (w, h) => LY.win({ w, h, bar: LY.title({ mode: 'side' }), side: LY.sidebar(), main: LY.column(`${header(crumbs([{ title: THREAD, menu: true }]), `${details(true)}${panelBtn(false)}`)}<div class="ly-beside"><div class="ly-col" style="flex:1"><div class="ly-fill">${LY.conversation()}</div>${drawer(w)}</div>${LY.agentPanel({ on: 'dev' })}</div>`) });
  const smallWorkspace = LY.win({ w: 940, h: 520, bar: LY.title({ mode: 'workspace', small: true }), side: LY.sidebar({ w: 220, foot: false }), main: `<div class="ly-col" style="flex:1">${LY.tabs(['thread', 'file'], 'file', btn('plus'))}<div class="ly-pane-h">${ic('typescript')}<b>pay.ts</b><small>src/lib</small><span class="ly-grow"></span>${['split', 'split_down', 'maximize', 'close'].map((name) => btn(name)).join('')}</div>${LY.code()}</div>` });
  LY.today = {
    opening: () => LY.sheet([
      LY.step('', 'Full Screen: in the thread’s place', app('', { ...SMALL, mode: 'full', inPlace: 'file' })),
      LY.step('', 'Side: beside the thread', app('header', { ...SMALL, mode: 'side', state: 'open' })),
      LY.step('', 'Workspace: a new tab at the top', smallWorkspace),
    ], 'two'),
    large: () => LY.sheet([LY.step('', 'Side, with the panel full screen: the thread is gone', app('header', { mode: 'side', state: 'large', tabs: ['file', 'dev'] }))]),
    threads: () => LY.sheet([
      LY.step('', 'Side: this thread’s panel is open…', app('header', { ...SMALL, mode: 'side', state: 'open', tabs: ['file', 'dev'], sidebar: { hot: 1 } })),
      LY.step('', '…and closes with the next one, whose panel was closed', app('header', { ...SMALL, mode: 'side', active: 1, other: true })),
    ], 'two'),
    workspace: () => LY.sheet([workspaceToday()]),
    settings: () => settingsMock([SETTINGS.style, SETTINGS.widths, SETTINGS.tabs(''), SETTINGS.reset]),
    terminal: () => both(app('', { mode: 'full', inPlace: 'dev', column }), app('', { ...wideSize, mode: 'full', inPlace: 'dev', column })),
    terminalSide: () => both(withDrawer(1440, 900), withDrawer(2560, 1180)),
  };
}
