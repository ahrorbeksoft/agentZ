// Thread panel: the details card becomes a sidebar, and the header's buttons move into it.

const TP_TODAY = 'The details card floats at the top right of a sent thread, 272 px wide: This Mac with Reveal in Finder, the branch, Commit, Changes vs origin/main, New Subchat and the context bar. The header above it has Open (the last editor) ⌄, the card’s toggle, the changes (+192 −0), Terminal and ⋯ (the agent’s options).';
const TP_ISSUES = ['The card floats over empty space and looks like a popover, not part of the window.', 'The header repeats what the card is about (the changes, the folder to open) in a second place.', 'The new thread screen has no card at all.'];

// 1. The panel's shape.
TOPICS.push({
  id: 'shape', section: 'The panel', title: 'What the panel is',
  size: 'wide', rec: 'A',
  now: TP_TODAY, nowImg: 'img/now-details.png', issues: TP_ISSUES,
  options: [
    {
      key: 'A', name: 'Docked column', from: 'Zed’s right dock',
      desc: 'A full-height column at the right of the thread, under the header, with a border at its left; the conversation centers in what’s left.',
      good: 'Reads as part of the window; never covers the conversation.', cost: 'Takes 280 px for good while it’s open.',
      mock: () => tpScreen({ header: tpHeader(tpToggle()), body: tpThread() + tpDock(tpAllRows()) }),
    },
    {
      key: 'B', name: 'Full-height card', from: 't3code’s ThreadDetailsCard, inline',
      desc: 'Today’s rounded card, now running the thread’s full height with a 12 px gap around it; the context bar sits at its foot.',
      good: 'Keeps today’s look; the conversation never runs under it.', cost: 'The gap and shadow cost width and look busier than a dock.',
      mock: () => tpScreen({ header: tpHeader(tpToggle()), body: tpThread() + `<div style="padding:12px;display:flex">${tpCard(`<div class="grow">${tpSection(TP.machine() + TP.openIn() + TP.terminal()) + tpHr() + tpSection(TP.branch() + TP.commit() + TP.changes()) + tpHr() + tpSection(TP.subchat()) + tpHr() + tpSection(TP.agent())}</div>${tpHr()}${TP.context()}`, { style: 'height:100%' })}</div>` }),
    },
    {
      key: 'C', name: 'Column up to the top', from: 'Xcode’s inspector, Linear’s issue sidebar',
      desc: 'The panel takes the window’s full height: the header stops at it, and the panel’s own top row holds its toggle.',
      good: 'The cleanest split: the thread on the left, everything about it on the right.', cost: 'The header gets shorter, so long titles truncate sooner.',
      mock: () => tpFrame(`<div class="row" style="height:100%;align-items:stretch"><div class="col grow" style="min-width:0">${tpHeader('')}${tpThread()}</div>${tpDock(`<div class="row" style="height:36px;flex:none;padding:0 8px 0 16px;border-bottom:1px solid var(--b);background:var(--title)"><span class="sm b5 grow">Details</span>${tpToggle()}</div>${tpAllRows()}`)}</div>`),
    },
    {
      key: 'D', name: 'Icon rail and panel', from: 'VS Code’s secondary side bar',
      desc: 'A 40 px rail at the window’s right edge with Details, Changes, Terminal and Open; Details opens the panel beside the rail.',
      good: 'The controls stay one click away even with the panel closed.', cost: 'A second strip of icons to learn; more chrome.',
      mock: () => tpScreen({ header: tpHeader(''), body: tpThread() + tpDock(tpAllRows(), { w: 268 }) + `<div class="col none" style="width:40px;align-items:center;gap:6px;padding-top:8px;background:var(--title);border-left:1px solid var(--b)">${tpToggle()}<span class="ibtn">${ic('diff', 'sm')}</span>${tpTermBtn()}<span class="ibtn">${tpZed()}</span></div>` }),
    },
  ],
});

// 2. What stays in the header.
const tpHeaderStrip = (right) => tpScreen({ header: tpHeader(right), body: `<div class="grow"></div>` + tpDock(tpSection(TP.machine() + TP.openIn()), { style: 'height:auto' }), h: 130 });
TOPICS.push({
  id: 'header', section: 'The panel', title: 'What stays in the header',
  size: 'wide', rec: 'A',
  now: 'Open ⌄, the details toggle, the changes (+192 −0), Terminal with its running dot, and ⋯ with the agent’s options (Reauthenticate, Log Out…, Reload Agent).', nowImg: 'img/now-details.png',
  options: [
    {
      key: 'A', name: 'Title and toggle', from: 't3code’s ChatHeader',
      desc: 'Only “project / title ⌄” and the panel’s toggle; Open, the changes, Terminal and the agent’s options are rows in the panel.',
      good: 'One place for everything about the thread.', cost: 'Terminal and the diff take a toggle and a row when the panel is closed (⌃` and ⌘⇧O still work).',
      mock: () => tpHeaderStrip(tpToggle()),
    },
    {
      key: 'B', name: 'Keep Terminal', from: 'new',
      desc: 'Terminal stays in the header (it opens the drawer under the conversation, not something in the panel); the rest moves.',
      good: 'The drawer’s button sits right above the drawer’s side of the window.', cost: 'Terminal shows in both places, or the panel leaves it out.',
      mock: () => tpHeaderStrip(tpTermBtn() + tpToggle()),
    },
    {
      key: 'C', name: 'Keep ⋯', from: 'Zed’s agent panel menu',
      desc: '⋯ stays with the agent’s options and the thread’s menu items; Open, the changes and Terminal move into the panel.',
      good: 'Rarely used commands stay in a menu, not as rows.', cost: 'Two places to look for a thread’s actions.',
      mock: () => tpHeaderStrip(ibtn('more') + tpToggle()),
    },
    {
      key: 'D', name: 'Keep Open and Terminal', from: 'new',
      desc: 'The two buttons used most stay; the changes move to the panel’s Changes row, and the agent’s options to an agent row.',
      good: 'The most used actions don’t need the panel.', cost: 'Splits the controls between header and panel.',
      mock: () => tpHeaderStrip(tpOpen() + tpTermBtn() + tpToggle()),
    },
  ],
});

// 3. What the panel holds, and in what order.
const tpPanel = (inner, h = 640) => tpFrame(tpDock(inner, { style: 'border-left:0' }), { w: 280, h });
TOPICS.push({
  id: 'contents', section: 'The panel', title: 'What the panel holds',
  size: 'medium', rec: 'A',
  ask: 'The moved controls join today’s rows. How are they laid out?',
  now: 'Today’s card: This Mac with Reveal in Finder · main ⌄ · Commit ⌄ · Changes vs origin/main +192 −0 · New Subchat (and the lineage) · Context 28k / 1M.', nowImg: 'img/now-details.png',
  options: [
    {
      key: 'A', name: 'One list, rules between', from: 't3code’s ThreadDetailsPanel order',
      desc: 'Where it works (This Mac, Open in Zed, Terminal) · Git (branch, Commit, Changes) · Lineage and New Subchat · the agent with its options · Context.',
      good: 'Today’s card, extended in the same style.', cost: 'No labels; the groups show only by their rules.',
      mock: () => tpPanel(tpAllRows()),
    },
    {
      key: 'B', name: 'Titled sections', from: 'Xcode’s inspector',
      desc: 'The same rows under small headings: Workspace, Git, Subchats, Agent.',
      good: 'Easier to scan once the panel is long.', cost: 'Headings take height in a panel that’s already full.',
      mock: () => tpPanel(`<div style="padding-top:6px">${tpHeading('Workspace')}${TP.machine()}${TP.openIn()}${TP.terminal()}${tpHeading('Git')}${TP.branch()}${TP.commit()}${TP.changes()}${tpHeading('Subchats')}${TP.subchat()}${tpHeading('Agent')}${TP.agent()}</div><div class="grow"></div>${tpHr()}${TP.context()}`),
    },
    {
      key: 'C', name: 'Header buttons on top', from: 'Zed’s panel toolbars',
      desc: 'The header’s buttons as an icon row at the panel’s top (Open ⌄, changes, Terminal, ⋯), today’s rows below.',
      good: 'Everyone’s muscle memory of the header carries over.', cost: 'Icons again, not labels; Changes shows twice.',
      mock: () => tpPanel(`<div class="row g15" style="height:40px;padding:0 10px;border-bottom:1px solid var(--b)">${tpOpen()}<span class="grow"></span>${tpDiffBtn()}${tpTermBtn()}${ibtn('more')}</div>${tpTodayRows()}`),
    },
    {
      key: 'D', name: 'Agent and context at the foot', from: 'Zed’s agent panel footer',
      desc: 'The rows about the folder at the top; the agent (with its options) and the context bar pinned at the panel’s bottom.',
      good: 'The context bar sits near the composer, where the turn is.', cost: 'Empty space in the middle on a short thread.',
      mock: () => tpPanel(`${tpSection(TP.machine() + TP.openIn() + TP.terminal()) + tpHr() + tpSection(TP.branch() + TP.commit() + TP.changes()) + tpHr() + tpSection(TP.subchat())}<div class="grow"></div>${tpHr()}${tpSection(TP.agent())}${TP.context()}`),
    },
  ],
});

// 4. The new thread screen.
const tpPicker = (icon, label, value, { iconHtml } = {}) => tpRow(icon, label, `<span class="row g1 sm" style="color:var(--t)">${value}${tpChev()}</span>`, { muted: true, iconHtml });
TOPICS.push({
  id: 'new-thread', section: 'New thread', title: 'The panel on a new thread',
  size: 'wide', rec: 'A',
  ask: 'Before the first message there’s no branch of its own, no changes and no context. What does the panel show?',
  now: 'No card. The headline “What should we build in agentZ?”, the composer, and a strip under it: Local ⌄ and This Mac ⌄ at the left, main ⌄ at the right. The header has the project and “New Thread”.',
  options: [
    {
      key: 'A', name: 'Pickers move into the panel', from: 't3code’s BranchToolbar in the panel',
      desc: 'Machine, Checkout (Local, New Worktree, New Pasture), Branch, Open in Zed and Terminal as rows; the strip under the composer goes away.',
      good: 'One place for where a thread works, before and after it starts.', cost: 'Closed panel: the pickers are one toggle away.',
      mock: () => tpScreen({ header: tpHeader(tpToggle(), { title: 'New Thread' }), body: tpNewThread({ strip: false }) + tpDock(tpSection(tpPicker('laptop', 'Machine', 'This Mac') + tpPicker('folder', 'Checkout', 'Local') + tpPicker('branch', 'Branch', 'main')) + tpHr() + tpSection(TP.openIn() + TP.terminal(false))) }),
    },
    {
      key: 'B', name: 'The project as it is', from: 'new',
      desc: 'The panel shows the checkout now: This Mac, main, Commit, its uncommitted changes, Open in Zed, Terminal. The strip keeps the pickers.',
      good: 'You see what you’re about to start from (uncommitted work included).', cost: 'Machine and branch show in both the strip and the panel.',
      mock: () => tpScreen({ header: tpHeader(tpToggle(), { title: 'New Thread' }), body: tpNewThread() + tpDock(tpSection(TP.machine() + TP.openIn() + TP.terminal(false)) + tpHr() + tpSection(TP.branch() + TP.commit() + tpRow('file-diff', 'Uncommitted changes', '<span class="okc sm">+12</span> <span class="delc sm">−3</span>'))) }),
    },
    {
      key: 'C', name: 'Same rows, not started yet', from: 'new',
      desc: 'Every row of a sent thread, with those that need a turn dimmed: Changes “None yet”, Context “Starts when you send”. Pickers stay in the strip.',
      good: 'The panel doesn’t change shape when you send.', cost: 'Dimmed rows that do nothing.',
      mock: () => tpScreen({ header: tpHeader(tpToggle(), { title: 'New Thread' }), body: tpNewThread() + tpDock(tpSection(TP.machine() + TP.openIn() + TP.terminal(false)) + tpHr() + tpSection(TP.branch() + TP.commit() + tpRow('file-diff', 'Changes', '<span class="sm" style="color:var(--ph)">None yet</span>', { style: 'opacity:.55' })) + tpHr() + tpSection(TP.agent()) + tpHr() + `<div class="row" style="height:40px;gap:12px;padding:0 16px;font-size:13px;opacity:.55"><span style="color:var(--mu)">Context</span><span class="grow"></span><span class="sm" style="color:var(--ph)">Starts when you send</span></div>`) }),
    },
    {
      key: 'D', name: 'Closed until the first message', from: 'new',
      desc: 'The new thread screen stays as it is, with the panel’s toggle in the header; it opens with A’s rows. The panel opens by itself once you send.',
      good: 'The empty screen stays calm and centered.', cost: 'It shows on a new thread only once you open it.',
      mock: () => tpScreen({ header: tpHeader(tpToggle(false), { title: 'New Thread' }), body: tpNewThread({ width: 680 }) }),
    },
  ],
});

// 5. Small windows.
const tpSmall = (header, body) => tpScreen({ header, body, w: 720, h: 560 });
TOPICS.push({
  id: 'narrow', section: 'Small windows', title: 'When the window is narrow',
  size: 'medium', rec: 'A',
  ask: 'Where the panel would leave the conversation under 560 px, what happens?',
  now: 'The card hides where it would leave the conversation under 560 px, and the header’s toggle floats it over the conversation. Under 480 px the header folds its buttons into ⋯.', nowImg: 'img/now-details.png',
  options: [
    {
      key: 'A', name: 'Hides, toggle floats it', from: 'today’s card, t3code’s popover mode',
      desc: 'The panel hides; its toggle opens it as a card over the conversation, closing on a click outside.',
      good: 'The same rule as today.', cost: 'With the header’s buttons gone, Open and Terminal take two clicks there.',
      mock: () => tpSmall(tpHeader(tpToggle()), tpThread({ width: 560, extra: `<div style="position:absolute;top:8px;right:12px">${tpCard(tpAllRows())}</div>` })),
    },
    {
      key: 'B', name: 'Folds to an icon rail', from: 'VS Code, Zed’s collapsed docks',
      desc: 'The panel becomes a 40 px rail of icons (Open, Changes, Terminal, ⋯, Details); Details floats the full panel.',
      good: 'The controls stay one click away at any width.', cost: 'A second look for the same controls.',
      mock: () => tpSmall(tpHeader(''), tpThread({ width: 560 }) + `<div class="col none" style="width:40px;align-items:center;gap:6px;padding-top:8px;background:var(--panel);border-left:1px solid var(--b)">${tpToggle(false)}<span class="ibtn">${tpZed()}</span><span class="ibtn">${ic('diff', 'sm')}</span>${tpTermBtn()}${ibtn('more')}</div>`),
    },
    {
      key: 'C', name: 'Buttons come back to the header', from: 'today’s narrow header',
      desc: 'While the panel’s hidden, the header shows today’s buttons again (folded into ⋯ under 480 px).',
      good: 'Nothing is ever more than one click away.', cost: 'The header changes with the window’s width.',
      mock: () => tpSmall(tpHeader(tpOpen() + tpToggle(false) + tpDiffBtn() + tpTermBtn() + ibtn('more')), tpThread({ width: 560 })),
    },
  ],
});
