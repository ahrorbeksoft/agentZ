// Thread panel 2: the user's word of December 8, 2026 on the panel and its header.

const P2_NOW_THREAD = 'A sent thread’s panel: This Mac, Open in Zed, Terminal · main, Commit, Changes vs origin/main · New Subchat (and the lineage) · Claude Agent ⋯ · Context, all in one scrolling list. The header has Terminal, then the panel’s toggle.';
const P2_NOW_NEW = 'A new thread’s panel: Machine, Checkout and Branch as label and value rows, then Open in Zed and Terminal, on a darker background than the sent thread’s.';

// 1. The header's two toggles.
TOPICS.push({
  id: 'toggles', section: 'Header', title: 'The terminal’s toggle',
  size: 'narrow', rec: 'A',
  ask: 'The panel’s toggle comes first; how does the terminal’s look beside it?',
  now: P2_NOW_THREAD, nowImg: 'img/now-thread.png',
  issues: ['Terminal comes before the panel’s toggle, and its icon doesn’t say it opens a drawer at the bottom.'],
  options: [
    {
      key: 'A', name: 'Bottom-panel icon', from: 'Zed’s and VS Code’s layout toggles',
      desc: 'The same drawing as the panel’s toggle with the bar at the bottom, filled while the terminal is open; a dot while a command runs hidden.',
      good: 'The pair reads as “right panel, bottom panel”.', cost: 'Doesn’t say “terminal” until you hover it.',
      mock: () => frame(`<div class="col" style="height:100%;background:var(--ed)">${p2Header(p2Btn('side-open', { on: true }) + p2Btn('bottom-closed', { dot: true }))}<div style="padding:14px 12px" class="xs mu">Closed, cargo test running ↑<br><br>Open:</div>${p2Header(p2Btn('side-open', { on: true }) + p2Btn('bottom-open', { on: true }))}</div>`, { w: 260, h: 170, style: TP_THEME }),
    },
    {
      key: 'B', name: 'Terminal icon, after', from: 'today’s button, moved',
      desc: 'Today’s terminal icon, moved after the panel’s toggle, highlighted while the terminal is open.',
      good: 'Says what it opens.', cost: 'The two buttons look unrelated.',
      mock: () => frame(`<div class="col" style="height:100%;background:var(--ed)">${p2Header(p2Btn('side-open', { on: true }) + p2Btn('terminal', { dot: true }))}<div style="padding:14px 12px" class="xs mu">Closed, cargo test running ↑<br><br>Open:</div>${p2Header(p2Btn('side-open', { on: true }) + p2Btn('terminal', { on: true }))}</div>`, { w: 260, h: 170, style: TP_THEME }),
    },
    {
      key: 'C', name: 'Bottom icon with a count', from: 'new',
      desc: 'The bottom-panel icon, with how many commands run hidden in a small badge instead of a dot.',
      good: 'Says how much runs out of sight.', cost: 'A badge is louder than a dot.',
      mock: () => frame(`<div class="col" style="height:100%;background:var(--ed)">${p2Header(p2Btn('side-open', { on: true }) + p2Btn('bottom-closed', { badge: '<span style="position:absolute;top:0;right:-2px;min-width:12px;height:12px;border-radius:6px;background:var(--ac);color:#fff;font-size:9px;line-height:12px;text-align:center">2</span>' }))}<div style="padding:14px 12px" class="xs mu">Closed, two commands running ↑<br><br>Open:</div>${p2Header(p2Btn('side-open', { on: true }) + p2Btn('bottom-open', { on: true }))}</div>`, { w: 260, h: 170, style: TP_THEME }),
    },
  ],
});

// 2. One look for both panels.
TOPICS.push({
  id: 'rows', section: 'The panel', title: 'One look for both panels',
  size: 'wide', rec: 'A',
  ask: 'How do the new thread’s pickers and the sent thread’s rows look alike?',
  now: P2_NOW_NEW, nowImg: 'img/now-new-thread.png',
  issues: ['The new thread’s rows are label and value; the sent thread’s are icon rows.', 'The two panels have different backgrounds.', 'Both still have a Terminal row.'],
  options: [
    {
      key: 'A', name: 'Icon rows in both', from: 'the sent thread’s panel, t3code’s ThreadDetailsPanel',
      desc: 'The new thread’s pickers become the sent thread’s rows: This Mac ⌄, Local ⌄, Open in Zed, then main ⌄; the same background and rules.',
      good: 'Starting the thread changes the rows’ contents, not their look.', cost: 'Loses the “Machine / Checkout / Branch” labels; the icons carry them.',
      mock: () => p2Pair(p2NewIconRows(), p2Where() + tpHr() + p2Git() + tpHr() + p2Lineage()),
    },
    {
      key: 'B', name: 'Labels in both', from: 'today’s new thread panel',
      desc: 'Every row is a muted label with its value at the right: Machine This Mac, Checkout Local, Branch main; the sent thread’s too (Changes +192 −0).',
      good: 'Says what each row is without icons.', cost: 'Commit and Open in Zed don’t fit the label/value shape and stay icon rows.',
      mock: () => p2Pair(
        tpSection(p2Kv('Machine', 'laptop', 'This Mac') + p2Kv('Checkout', 'folder', 'Local') + p2Kv('Branch', 'branch', 'main')) + tpHr() + tpSection(TP.openIn()),
        tpSection(p2Kv('Machine', 'laptop', 'This Mac', false) + p2Kv('Branch', 'branch', 'main') + p2Kv('Changes', 'file-diff', '<span class="okc">+192</span>&nbsp;<span class="delc">−0</span>', false)) + tpHr() + tpSection(TP.openIn() + TP.commit()) + tpHr() + p2Lineage()),
    },
    {
      key: 'C', name: 'Icon rows under headings', from: 'Zed’s project panel sections',
      desc: 'Icon rows in both, grouped under small headings (Where, Git, Lineage) instead of bare rules.',
      good: 'Groups are named; easier to scan once lineage grows.', cost: 'Three headings take ~80 px.',
      mock: () => p2Pair(
        tpHeading('Where') + tpSection(p2PickRow('laptop', 'This Mac') + p2PickRow('folder', 'Local') + TP.openIn()) + tpHeading('Git') + tpSection(p2PickRow('branch', 'main')),
        tpHeading('Where') + p2Where() + tpHeading('Git') + p2Git() + tpHeading('Lineage') + tpSection(P2_SUBS().replace(/padding:0 12px 0 34px/g, 'padding:0 12px') + TP.subchat())),
    },
  ],
});

// 3. The agent row.
TOPICS.push({
  id: 'agent', section: 'The panel', title: 'The agent row',
  size: 'medium', rec: 'A',
  ask: 'Claude Agent ⋯ (Reauthenticate, Log Out…, Reload Agent): gone, on top, or in the foot?',
  now: 'A row between the lineage and Context: the agent’s icon, its name and ⋯ with Reauthenticate, Log Out… and Reload Agent.', nowImg: 'img/now-thread.png',
  options: [
    {
      key: 'A', name: 'Gone', from: 'the user’s word',
      desc: 'No agent row; its options move into the title’s ⌄ menu (Reauthenticate, Log Out…, Reload Agent). The composer already names the agent.',
      good: 'The panel is only about where and what the thread changed.', cost: 'The options are one menu deeper.',
      mock: () => p2Shot(p2Where() + tpHr() + p2Git() + tpHr() + p2Lineage(), { h: 560 }),
    },
    {
      key: 'B', name: 'On top', from: 'the user’s “maybe keep it on top”',
      desc: 'The agent and its plan as the panel’s first row, ⋯ at its right, then where it works.',
      good: 'Says who works here before where.', cost: 'Repeats the composer’s agent picker.',
      mock: () => p2Shot(tpSection(p2Agent().replace('padding:0 16px', 'padding:0 16px')) + tpHr() + p2Where() + tpHr() + p2Git() + tpHr() + p2Lineage(), { h: 560 }),
    },
    {
      key: 'C', name: 'In the foot, over usage', from: 't3code’s ComposerUsageLimits',
      desc: 'The agent heads the pinned foot, so its account’s usage sits right under its name.',
      good: 'The usage says whose it is.', cost: 'The foot grows by a row.',
      mock: () => p2Shot(p2Where() + tpHr() + p2Git() + tpHr() + p2Lineage(), { h: 560, foot: p2Foot(p2Context() + p2Agent() + p2Usage()) }),
    },
  ],
});

// 4. The foot.
const P2_LONG = () => p2Where() + tpHr() + p2Git() + tpHr() + tpSection(tpRow('', 'Lineage <span style="color:var(--ph)">9</span>', '', { muted: true, iconHtml: tpIcon('split') }) + P2_SUBS() + P2_SUBS().slice(0, P2_SUBS().length / 5 * 4)) + '<div style="height:40px;margin-top:-40px;position:relative;background:linear-gradient(transparent,var(--panel))"></div>';
TOPICS.push({
  id: 'foot', section: 'The panel', title: 'Context and usage at the foot',
  size: 'medium', rec: 'A',
  ask: 'Pinned under rows that scroll (nine threads in its lineage here): how do context and usage look?',
  now: 'Context is the panel’s last row and scrolls away with the rest; usage is a “62%” button beside the agent in the composer.', nowImg: 'img/now-thread.png',
  issues: ['With a long lineage, Context scrolls out of sight.', 'Usage isn’t in the panel at all.'],
  options: [
    {
      key: 'A', name: 'Two bars', from: 't3code’s context bar, twice',
      desc: 'Context 326k / 1M and 5-hour 62% left as two bars under a rule; usage opens the account’s windows on click, and the composer’s gauge goes.',
      good: 'Both read at a glance, the same way.', cost: 'Two bars look alike; the label tells them apart.',
      mock: () => p2Shot(P2_LONG()),
    },
    {
      key: 'B', name: 'One line, two numbers', from: 'Zed’s status bar',
      desc: 'One row: the context bar, then “326k / 1M” and “62% left” as small text; usage’s number opens its windows.',
      good: 'Takes the least room.', cost: 'Usage has no bar.',
      mock: () => p2Shot(P2_LONG(), { foot: p2Foot(`<div class="row" style="height:30px;gap:10px;padding:0 16px;font-size:12px"><span class="grow" style="height:4px;border-radius:2px;background:#3a3c42;position:relative"><i style="position:absolute;left:0;top:0;bottom:0;width:32.6%;border-radius:2px;background:var(--ac)"></i></span><span>326k / 1M</span><span style="color:var(--b)">|</span><span class="okc">62% left</span></div>`) }),
    },
    {
      key: 'C', name: 'Rings side by side', from: 'the composer’s context ring',
      desc: 'Two small rings with their numbers under them: Context 326k / 1M and 5-hour 62% left.',
      good: 'Compact, and they look like the composer’s ring.', cost: 'Rings are harder to compare than bars.',
      mock: () => {
        const ring = (pct, color, label, value) => `<div class="row g15" style="flex:1"><span style="width:22px;height:22px;border-radius:50%;background:conic-gradient(${color} ${pct}%, #3a3c42 0);display:inline-grid;place-items:center"><span style="width:14px;height:14px;border-radius:50%;background:var(--panel)"></span></span><span class="col"><span class="xs" style="color:var(--ph)">${label}</span><span class="sm">${value}</span></span></div>`;
        return p2Shot(P2_LONG(), { foot: p2Foot(`<div class="row" style="padding:4px 16px;gap:12px">${ring(33, 'var(--ac)', 'Context', '326k / 1M')}${ring(38, 'var(--ok)', '5-hour', '62% left')}</div>`) });
      },
    },
  ],
});

// 5. Where a subchat opens.
const P2_SUBCHAT_NOW = 'New Subchat in the panel forks the thread and opens the subchat full screen, in place of the thread, with a breadcrumb back to it. There’s no /btw.';
const P2_TABS = (end = '') => p2Tabs(p2Tab('Details') + p2Tab(P2_Q, { on: true, state: 'done', close: true }), end);
TOPICS.push({
  id: 'subchat', section: 'Subchats', title: 'Where a subchat opens',
  size: 'wide', rec: 'A',
  ask: '/btw … asks beside the thread while it keeps working: where does that conversation show?',
  now: P2_SUBCHAT_NOW, nowImg: 'img/now-thread.png',
  issues: ['Opening a subchat hides the thread it’s about, so you can’t watch both.'],
  options: [
    {
      key: 'A', name: 'A tab in the panel', from: 't3code’s side chat (SideThreadPane)',
      desc: 'The panel gets tabs: Details, then each subchat with its state dot. The subchat’s tab is its conversation with its own composer, “Side chat of …” above its first message; the thread keeps running at the left.',
      good: 'Both at once; Details is one click away.', cost: 'The panel widens to 380 px while a subchat’s tab is shown.',
      mock: () => tpScreen({ header: p2Header(p2Btn('side-open', { on: true }) + p2Btn('bottom-closed', { dot: true })), body: p2MainThread() + p2SideTab(p2SubchatBody(), { tabs: P2_TABS() }) }),
    },
    {
      key: 'B', name: 'In the conversation', from: 'Claude Code’s /btw',
      desc: 'The question and its answer show as a card in the thread’s conversation, marked “Side chat”, with a reply field and ↗ to open it as a tab; the thread’s own turn goes on above it.',
      good: 'Nothing new to look at; the answer is where you asked.', cost: 'Mixes the side talk into the thread’s timeline.',
      mock: () => tpScreen({ header: p2Header(p2Btn('side-open') + p2Btn('bottom-closed', { dot: true })), body: `<div class="col grow" style="min-width:0"><div class="grow" style="overflow:hidden;padding:18px 24px 0;display:flex;justify-content:center"><div style="width:100%;max-width:640px">${tpConversation()}${p2Working()}<div style="border:1px solid var(--b);border-radius:10px;padding:10px 12px;margin-top:8px;background:var(--panel)"><div class="row g15 xs" style="color:var(--ph);margin-bottom:6px">${ic('split', 'xs')}<span class="grow">Side chat</span>${ic('arrow-up-right', 'xs')}${ic('x', 'xs')}</div><div style="color:var(--mu);font-size:13px;margin-bottom:6px">${P2_Q}</div>${tpPara('So the rows above can scroll under it: the rule marks where they end, and Context and usage stay put.')}<div class="xs" style="color:var(--ph);border-top:1px solid var(--b);padding-top:8px;margin-top:4px">Reply in the side chat</div></div></div></div><div style="padding:0 16px 14px;display:flex;justify-content:center"><div style="width:100%;max-width:656px">${tpComposer()}</div></div></div>` }),
    },
    {
      key: 'C', name: 'Split beside the thread', from: 'Zed’s split panes',
      desc: 'The subchat opens as a second pane, half the width, with its own header (“Subchat · title ×”); the panel hides while it’s open.',
      good: 'Room to read long answers.', cost: 'The thread gets half the window; Details is hidden.',
      mock: () => tpScreen({ header: p2Header(p2Btn('side-open') + p2Btn('bottom-closed', { dot: true })), body: p2MainThread({ width: 480 }) + `<div class="col" style="width:520px;flex:none;border-left:1px solid var(--b);background:var(--ed)"><div class="row g15 sm" style="height:34px;flex:none;padding:0 12px;border-bottom:1px solid var(--b)">${ic('split', 'xs')}<span style="color:var(--ph)">Subchat</span><span class="trunc grow">${P2_Q}</span>${ic('x', 'xs')}</div><div class="col grow" style="min-height:0;padding:14px 18px"><div class="grow" style="overflow:hidden">${p2SubchatBody()}</div>${p2MiniComposer()}</div></div>` }),
    },
  ],
});

// 6. Starting one.
TOPICS.push({
  id: 'start', section: 'Subchats', title: 'Starting a subchat',
  size: 'medium', rec: 'A',
  ask: 'Is /btw enough, or does the panel keep a button?',
  now: 'New Subchat at the end of the lineage; Start Subchat in the title’s menu and under each finished reply.', nowImg: 'img/now-thread.png',
  options: [
    {
      key: 'A', name: '/btw only', from: 't3code’s /side and /btw',
      desc: '“/btw why …” in the composer starts one and sends the question; the New Subchat row goes. The title’s menu and the reply’s Start Subchat stay.',
      good: 'No button for something you start while typing anyway.', cost: 'Harder to discover; the slash menu lists it.',
      mock: () => tpFrame(`<div class="col" style="height:100%;justify-content:flex-end;padding:16px"><div style="border:1px solid var(--b);border-radius:8px;background:var(--panel);padding:4px;margin-bottom:6px;width:320px">${tpRow('split', '/btw <span style="color:var(--ph)">Ask a side question while this thread keeps working</span>', '', { style: 'background:var(--sel)' })}${tpRow('', '/compact <span style="color:var(--ph)">Compact the context</span>', '', { iconHtml: tpIcon('layers') })}</div><div style="border:1px solid var(--b);border-radius:12px;background:#2e2d31;padding:10px 12px;font-size:14px">/btw ${P2_Q.slice(0, 26)}…</div></div>`, { w: 520, h: 220 }),
    },
    {
      key: 'B', name: '/btw and a + by the tabs', from: 't3code’s panel launcher',
      desc: '/btw, plus a + at the end of the panel’s tabs that opens an empty subchat tab.',
      good: 'A visible way in, where subchats live.', cost: 'Only works with tabs (topic 5 A).',
      mock: () => tpFrame(`<div style="width:380px;border-left:1px solid var(--b);height:100%;background:var(--panel)">${p2Tabs(p2Tab('Details', { on: true }) + p2Tab(P2_Q, { state: 'working', close: true }), `<span class="ibtn">${ic('plus', 'sm')}</span>`)}${p2Where()}</div>`, { w: 380, h: 220 }),
    },
    {
      key: 'C', name: '/btw and New Subchat', from: 'today’s row',
      desc: '/btw, and New Subchat stays at the end of the lineage, now opening the subchat where topic 5 says.',
      good: 'Nothing removed.', cost: 'Two ways to do one thing.',
      mock: () => tpFrame(`<div style="width:280px;border-left:1px solid var(--b);height:100%;background:var(--panel)">${p2Lineage()}</div>`, { w: 280, h: 260 }),
    },
  ],
});
