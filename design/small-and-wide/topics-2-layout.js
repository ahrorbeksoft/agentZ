// Topics 5 to 9: where everything goes, small and wide, and how it moves.
const SW_IDEAS = {
  A: { name: 'Everything makes room', from: 'macOS split view; Linear; Cursor' },
  B: { name: 'A strip that slides', from: 'niri and PaperWM; Are.na; new for agents' },
  C: { name: 'The chat steps aside', from: 'Claude’s side chat and Minimize, turned around; Figma’s and Notion’s AI' },
  D: { name: 'One place with tabs', from: 'Cursor’s narrow window; browsers; Conductor' },
  E: { name: 'A sheet over the thread', from: 'Linear’s and Notion’s peek; t3code below 980 px' },
};
const swIdea = (key, items, size) => (ui) => swStage(key, items, { ...size, ui });
const swSmall = { w: 1440, h: 900 }, swWide = { w: 2560, h: 1300 };
const swTry = 'Drag the width yourself on the <a href="try.html" target="_blank">live page</a>.';
TOPICS.push({
  id: 'small', section: 'Small and wide', title: 'On a 13-inch MacBook', size: 'wide', rec: 'A',
  ask: `A subthread was open, then a file. The same letter in the next topic is the same idea on a wide monitor. ${swTry}`,
  now: 'Sidebar, thread, details and panel don’t fit at 1,440 px. Opening one thing hides the details, and the panel gets a 360 px strip.',
  nowImg: '../side-and-full/img/now-subthread-1440.png',
  issues: ['The file has 40 letters a line.', 'What you had in view jumps.', 'Two different “full” modes, neither good for reading and chatting at once.'],
  options: [
    { key: 'A', ...SW_IDEAS.A, desc: 'As you open something, the sidebar folds to a slim strip of your threads with their states, and the thread and the panel take half each. Close it and the sidebar comes back. Expand gives the panel everything.', good: 'Both sides are wide enough to read, and nothing is covered.', cost: 'The thread reflows once, and titles in the sidebar need a hover.', mock: swIdea('A', [swSub, swPay], swSmall) },
    { key: 'B', ...SW_IDEAS.B, desc: 'Each thing you open is a column to the right of the last. Nothing ever shrinks: the row slides, by trackpad or ⌘⌥←→, and the edge of the next column shows there’s more.', good: 'Text never reflows, and no tabs to manage. The smoothest with a trackpad.', cost: 'New to learn, and with two things open the chat is off the screen until you slide back.', mock: swIdea('B', [swSub, swPay], swSmall) },
    { key: 'C', ...SW_IDEAS.C, desc: 'What you open gets the whole window; the chat becomes a small card in the corner that you can still type in, drag to another corner or fold to a line.', good: 'The most room for a file, and the chat is never gone.', cost: 'The card covers a corner of what you read.', mock: swIdea('C', [swSub, swPay], swSmall) },
    { key: 'D', ...SW_IDEAS.D, desc: 'The thread is the first tab, and what you open are tabs beside it, each with the full width. ⌃Tab goes back and forth.', good: 'The simplest: one thing at a time, always comfortable.', cost: 'You can’t see the chat and the file together.', mock: swIdea('D', [swSub, swPay], swSmall) },
    { key: 'E', ...SW_IDEAS.E, desc: 'What you open slides over the thread as a wide sheet. A click beside it or Esc puts it away, and the thread hasn’t moved.', good: 'Quick looks in and out; nothing reflows.', cost: 'The chat is dimmed while you read: answering means closing it.', mock: swIdea('E', [swSub, swPay], swSmall) },
  ],
});
TOPICS.push({
  id: 'wide', section: 'Small and wide', title: 'On a wide monitor', size: 'wide', rec: 'A',
  ask: `2,560 px wide, with a subthread, a file and a terminal open. ${swTry}`,
  now: 'The same panel, up to about half the window; the thread keeps its 736 px in the middle of what’s left, with empty space on both sides.',
  nowImg: '../side-and-full/img/now-subthread-1600.png',
  issues: ['A wide monitor shows no more than a laptop unless you split the panel by hand.'],
  options: [
    { key: 'A', ...SW_IDEAS.A, desc: 'What you open gets a column of its own while there’s room for one, then tabs in the last. The details stay at the far right. The sidebar stays whole.', good: 'The width shows more things, not wider ones.', cost: 'Opening a second thing narrows the first, once.', mock: swIdea('A', [swSub, swPay, swTerm], swWide) },
    { key: 'B', ...SW_IDEAS.B, desc: 'The same strip, with three columns in sight in place of one and a half. The details stay at the right.', good: 'Exactly the laptop’s way, just more of it.', cost: 'The fourth thing is off the edge until you slide.', mock: swIdea('B', [swSub, swPay, swTerm], swWide) },
    { key: 'C', ...SW_IDEAS.C, desc: 'What you opened is the main thing, side by side when there are two; the chat docks at the right, full height.', good: 'An editor’s layout: work in the middle, the agent beside it.', cost: 'The chat is 440 px, even while it’s what you’re reading. The details go to a button.', mock: swIdea('C', [swSub, swPay, swTerm], swWide) },
    { key: 'D', ...SW_IDEAS.D, desc: 'Two halves: the thread at the left, everything open as tabs at the right.', good: 'Simple and even.', cost: 'Never more than one thing beside the chat.', mock: swIdea('D', [swSub, swPay, swTerm], swWide) },
    { key: 'E', ...SW_IDEAS.E, desc: 'The sheet docks beside the thread as a panel you can drag, with tabs. That’s today’s layout, tidied.', good: 'The least change.', cost: 'A wide monitor still shows one thing at a time.', mock: swIdea('E', [swSub, swPay, swTerm], swWide) },
  ],
});

const swModeSeg = (labels, on) => `<span class="seg" style="margin-left:auto">${labels.map((l, i) => `<span class="${i === on ? 'on' : ''}">${l}</span>`).join('')}</span>`;
const swMode = (note, extra, tail = '') => () => frame(`<div class="col" style="width:100%;height:100%;background:#22252b;padding:22px;gap:14px">
  <div style="border:1px solid var(--b);border-radius:9px;overflow:hidden" class="none"><div class="titlebar" style="border:0">${lights()}<span class="sm" style="color:var(--t)">All projects</span>${ic('chev-down', 'xs mu')}<span class="grow"></span>${extra}</div></div>${tail}
  <div class="sm mu" style="line-height:19px">${note}</div></div>`, { w: 620, h: 250 });
const swSizes = (names, on) => `<div class="row g3">${names.map((n, i) => `<div class="card" style="flex:1;padding:8px 10px;font-size:12px;${i === on ? 'border-color:var(--ac)' : ''}"><div class="row g1" style="height:34px;align-items:stretch;margin-bottom:7px">${n[1].map((f, k) => `<i style="flex:${f};border-radius:3px;background:${k === 0 ? 'var(--sel)' : k === 1 ? '#59606e' : 'rgba(116,173,232,.5)'}"></i>`).join('')}</div><div class="row"><span class="b5 grow">${n[0]}</span><kbd>${n[2]}</kbd></div></div>`).join('')}</div>`;
TOPICS.push({
  id: 'switch', section: 'Small and wide', title: 'What decides between them', size: 'medium', rec: 'B',
  now: 'You do, by dragging edges and picking Zoom or Full Screen. One width is kept for every window size.',
  options: [
    { key: 'A', name: 'The window’s width, always', from: 'iPadOS, responsive web apps', desc: 'agentZ picks what fits as the window grows or shrinks. No setting and no button.', good: 'Nothing to think about.', cost: 'You can’t ask for the other look on a middling window.', mock: swMode('Drag the window from the MacBook to the big monitor and it rearranges by itself. Edges can still be dragged.', ibtn('users', 'sm'), swSizes([['Up to 1,700 px', [1, 5, 5], ''], ['Up to 2,200', [2, 5, 5], ''], ['Wider', [2, 4, 4, 4, 2], '']], 0)) },
    { key: 'B', name: 'The width, and what you dragged last', from: 'new; macOS remembers a window per display', desc: 'As A, but widths you drag are kept apart for small and for wide windows. Plug the MacBook into the monitor and each has its own arrangement back.', good: 'Automatic, and it learns yours.', cost: 'The same drag can mean different things on two screens.', mock: swMode('Your widths on the MacBook and on the monitor are kept apart. A double click on an edge goes back to agentZ’s own.', ibtn('users', 'sm'), swSizes([['MacBook', [1, 5, 5], ''], ['Monitor', [2, 5, 4, 4], '']], 0)) },
    { key: 'C', name: 'A switch you hold', from: 'Arc’s and Zen’s compact mode; Xcode’s editor modes', desc: 'Chat, Side and Columns in the title bar. agentZ picks the first one for the window’s size; after that it’s yours until you change it.', good: 'You always know which look you’re in.', cost: 'One more control, always in sight.', mock: swMode('The three looks have keys, and the one you pick stays for that window.', pnSeg(['Chat', 'Side', 'Columns'], 1), swSizes([['Chat', [2, 9], '⌘⌥1'], ['Side', [1, 5, 5], '⌘⌥2'], ['Columns', [2, 4, 3, 3], '⌘⌥3']], 1)) },
  ],
});

const swShelfChips = `<div class="row g15" style="width:min(736px,100%);margin:0 auto;padding:0 14px 8px;--sw-under:var(--panel)">${[[swSub2, '<span class="warnc">needs you</span>'], [swSub, '<span class="ph">6m</span>'], [swTerm, '<span class="ph">:5173</span>'], [swPay, '']].map(([item, end]) => `<span class="sw-chip">${swIcon(item)}<span class="trunc">${item.title}</span>${end}</span>`).join('')}</div>`;
const swMiniCard = (item, lines, right, bottom) => `<div class="sw-mini" style="position:absolute;right:${right}px;bottom:${bottom}px;width:252px;--sw-under:var(--panel);z-index:5"><div class="h">${swIcon(item)}<span class="grow trunc">${item.title}</span>${swBtn('expand2')}${swBtn('x')}</div><div class="b">${lines}</div></div>`;
const swKept = ({ shelf = '', over = '', strip = '', end = `${swBtn('panel-right')}${swBtn('panel-bottom')}` }) => frame(`<div class="row" style="width:100%;height:100%;align-items:stretch"><div class="col grow" style="position:relative;min-width:0">${swThread({ shelf, end })}${over}</div>${strip}</div>`, { w: 1170, h: 720 });
TOPICS.push({
  id: 'kept', section: 'Small and wide', title: 'What’s open but out of sight', size: 'wide', rec: 'B',
  ask: 'The panel is closed, but a subthread works, another waits for you, and a server runs.',
  now: 'Nothing. A hidden panel leaves no trace: you open it again to see what’s in it.',
  options: [
    { key: 'A', name: 'Small live cards', from: 'Claude Desktop’s Minimize; t3code’s mini player', desc: 'What still runs becomes a small card in the thread’s corner with its last lines, live. Drag it to another corner; Expand brings it back.', good: 'Watch a subthread or a server while you chat.', cost: 'Two cards cover the end of the conversation on a narrow window.', mock: () => swKept({ over: `${swMiniCard(swSub, 'Edited IconPicker.tsx <span class="okc">+118</span>\nRunning cargo test -p icons\n<span class="okc">test grid_moves ... ok</span>', 16, 234)}${swMiniCard(swTerm, '10:42:19 hmr /src/lib/pay.ts\n10:43:02 POST /api/orders <span class="okc">200</span>', 16, 136)}` }) },
    { key: 'B', name: 'A shelf over the composer', from: 'new; the macOS Dock, Codex’s agent count', desc: 'A row of small chips right where you type: what’s open, what each does, and which needs you. A click brings it back; × lets it go.', good: 'Always at your eyes, covers nothing, works at every width.', cost: 'One 36 px row while something is open.', mock: () => swKept({ shelf: swShelfChips }) },
    { key: 'C', name: 'A strip at the edge', from: 'VS Code’s activity bar; Slack’s and Teams’ edge strips', desc: 'The closed panel leaves 44 px at the right with a mark for each thing and its state. Hover names it.', good: 'The panel’s place never disappears.', cost: 'Marks alone don’t say much, and it’s there for good.', mock: () => swKept({ strip: `<div class="sw-rail" style="width:44px;flex:none;border-left:1px solid var(--b);--sw-under:var(--panel)">${[swSub2, swSub, swPay, swTerm].map((item) => `<span class="it" style="width:32px;height:32px">${swIcon(item)}</span>`).join('')}<span class="grow"></span>${ibtn('panel-right')}</div>`, end: swBtn('panel-bottom') }) },
    { key: 'D', name: 'Only the button knows', from: 'Codex’s indicator; browsers’ tab count', desc: 'The panel’s button in the header counts what’s inside and takes the color of what needs you.', good: 'No new row anywhere.', cost: 'A number to notice, and no names.', mock: () => swKept({ end: `<span class="sw-chip" style="height:24px;padding:0 8px;border-color:rgba(222,193,132,.5)">${ic('panel-right', 'sm warnc')}4<span class="warnc">1 needs you</span></span>${swBtn('panel-bottom')}` }) },
  ],
});

const swDetailsIn = { w: 1170, h: 640 };
const swBranchLine = `<span class="sw-chip" style="height:24px;background:none">${ic('branch', 'xs mu')}main<span class="okc">+266</span><span class="delc">−5</span></span>`;
TOPICS.push({
  id: 'details', section: 'Small and wide', title: 'The thread’s details on a small window', size: 'wide', rec: 'B',
  ask: 'The machine, branch, Commit, Changes, Files, the subthreads and your usage. On a wide monitor they have a column.',
  now: 'A column that goes away as the panel opens, or a floating card from the header’s button.',
  nowImg: '../side-and-full/img/now-details-card.png',
  options: [
    { key: 'A', name: 'The panel’s first tab', from: 'Xcode’s inspector; t3code’s right panel', desc: 'Details is a tab like the others: always first, only its mark, never closes.', good: 'One place at the right for everything.', cost: 'You see the details or the file, not both.', mock: (ui) => frame(`<div class="row" style="width:100%;height:100%;align-items:stretch"><div class="col grow" style="min-width:0">${swThread()}</div><div class="col none" style="width:480px;border-left:1px solid var(--b)"><div class="row" style="align-items:stretch;background:var(--ed)"><span class="ibtn on" style="align-self:center;margin-left:8px;width:30px;height:28px;border-radius:7px">${ic('list', 'sm')}</span><div class="grow">${ui.bar([swSub, swPay], 9)}</div></div><div class="grow" style="min-height:0">${swDetails()}</div></div></div>`, swDetailsIn) },
    { key: 'B', name: 'In the header, open from there', from: 'Conductor’s and GitHub Desktop’s branch button', desc: 'The header always says the branch and what changed. A click opens the details as a card under it; Esc or a click away closes it.', good: 'The two facts you check most are always there, and it costs no width.', cost: 'The subthreads are a click away, unless the shelf shows them.', mock: () => frame(`<div class="col" style="width:100%;height:100%;position:relative">${swThread({ end: `${swBranchLine.replace('background:none', 'background:var(--sel)')}${swBtn('panel-right')}${swBtn('panel-bottom')}` })}<div class="sw-mini" style="position:absolute;right:66px;top:42px;width:290px;height:420px">${swDetails()}</div></div>`, swDetailsIn) },
    { key: 'C', name: 'In the sidebar, under the thread', from: 'VS Code’s and Zed’s side panels; new here', desc: 'The open thread’s card in the sidebar unfolds: branch, changes, files and its subthreads, right under its title.', good: 'No right column at all, at any width.', cost: 'Pushes your other threads down, and hides with the sidebar.', mock: () => frame(`<div class="row" style="width:100%;height:100%;align-items:stretch"><div class="col none" style="width:270px;border-right:1px solid var(--b);background:var(--panel);--sw-under:var(--sel)"><div class="sb-head">${ic('search', 'sm')}<span class="grow sm">Search…</span>${ibtn('plus')}</div><div style="background:var(--sel);border-radius:8px;margin:4px;padding-bottom:6px">${pnThreadCard(PN_THREADS[0]).replace('margin:', 'x:')}<div style="border-top:1px solid ${PN_HAIR};margin:0 8px 4px"></div>${[['branch', 'main', ''], ['file-diff', 'Changes', '<span class="okc xs">+266</span>&nbsp;<span class="delc xs">−5</span>'], ['folder', 'Files', '']].map(([i, l, e]) => `<div class="sw-drow" style="height:26px;font-size:12px">${ic(i, 'sm mu')}<span class="grow">${l}</span>${e}</div>`).join('')}${[swSub2, swSub].map((item) => `<div class="sw-drow" style="height:26px;font-size:12px">${swIcon(item)}<span class="grow trunc">${item.title}</span><span class="xs" style="color:var(--${item.state === 'pending' ? 'warn' : 'ph'})">${item.state === 'pending' ? 'Needs you' : item.time}</span></div>`).join('')}</div>${pnThreadCard(PN_THREADS[1])}${pnThreadCard(PN_THREADS[2])}</div><div class="col grow" style="min-width:0">${swThread()}</div></div>`, swDetailsIn) },
  ],
});

// How something opens. The two states are the layout's own, so the motion is the real one.
function swMotion(kind) {
  return (ui) => {
    const w = 1440, h = 900, u = swUi(ui), before = swLayout('A', w, h, []), after = swLayout('A', w, h, [swPay]);
    const at = (list, id) => list.find((pane) => pane.id === id);
    const move = kind === 'glide' ? 'glide' : 'jump';
    const vars = (a, b) => `--x0:${a.x}px;--w0:${a.w}px;--x1:${b.x}px;--w1:${b.w}px;`;
    const side = [at(before, 'sidebar'), at(after, 'sidebar')], thread = [at(before, 'thread'), at(after, 'thread')], file = at(after, 'file');
    const click = { x: 905, y: 420 };
    const fileStyle = kind === 'glide' ? `${vars({ x: w, w: file.w }, file)}` : `left:${file.x}px;width:${file.w}px;--gx:${click.x - file.x}px;--gy:${click.y}px;--gs:.08;`;
    const body = `<div class="sw-pane sw-a ${move}" style="${vars(...side)}">${`<div style="width:270px;height:100%">${swSidebar()}</div>`}<div class="sw-a fade" style="position:absolute;inset:0;width:56px">${swRail()}</div></div>
      <div class="sw-pane sw-a ${move}" style="${vars(...thread)}">${swThread({ end: swBtn('panel-right') })}</div>
      <div class="sw-pane line sw-a ${kind === 'glide' ? 'glide' : kind}" style="${fileStyle}z-index:3">${swPaneHtml(file, u)}</div><span class="sw-click" style="left:${click.x}px;top:${click.y}px"></span>`;
    return swWindow(body, { w, h });
  };
}
TOPICS.push({
  id: 'motion', section: 'Small and wide', title: 'How something opens', size: 'medium', rec: 'A',
  ask: 'These play in a loop. All take about a fifth of a second in the app; here they’re slowed.',
  now: 'At once: the panel is there on the next frame and the thread jumps to its new width.',
  options: [
    { key: 'A', name: 'It glides in and the thread moves over', from: 'macOS, Linear, Arc', desc: 'The panel comes from the right as the thread slides and narrows with it, one movement. Closing runs it backward.', good: 'Your eye keeps its place in the text.', cost: 'The thread’s text reflows as it moves; on a slow machine that has to be done once, at the end.', mock: swMotion('glide') },
    { key: 'B', name: 'It grows out of what you clicked', from: 'Quick Look, iOS’ app opening', desc: 'The file grows from its name in the message into its place, and shrinks back there when you close it.', good: 'You see where it came from. The most delightful.', cost: 'The thread still has to jump, and from a far click it’s a lot of movement.', mock: swMotion('grow') },
    { key: 'C', name: 'It fades in, in place', from: 'Things, Stripe’s dashboard', desc: 'The room is made at once and the panel fades into it.', good: 'Calm, and nothing reflows on the way.', cost: 'The thread jumps.', mock: swMotion('fade') },
  ],
});

const swMentionTalk = (chip, tail = '', over = '') => swCrop(`<div class="col" style="padding:22px 26px;gap:14px"><div class="pn-md"><p style="line-height:23px">The page builds and its tests pass. The request is in ${chip('pay.ts', '8')}, and the page in ${chip('page.tsx')} calls it once.</p><p style="line-height:23px">I left ${chip('cart.ts')} as it was.</p></div>${tail}</div>${over}`, 560, 300);
const swLinkWord = (name, line = '') => `<span class="mono-font sm ac" style="text-decoration:underline;text-underline-offset:3px;text-decoration-color:rgba(116,173,232,.4)">src/lib/${name}${line ? `:${line}` : ''}</span>`;
TOPICS.push({
  id: 'mention', section: 'Small and wide', title: 'A file named in a message', size: 'narrow', rec: 'B',
  ask: 'These are now the only files that open in the panel. What a tool call touched unfolds under its row.',
  now: 'A link in the text, with the path as the agent wrote it.',
  options: [
    { key: 'A', name: 'A small chip', from: 'Cursor, Notion’s mentions', desc: 'The file’s icon and name, and the line if the agent gave one. The folder shows on hover; a click opens the file there.', good: 'Easy to spot and to hit.', cost: 'Many in one paragraph look busy.', mock: () => swMentionTalk(swChip) },
    { key: 'B', name: 'A chip that shows the lines on hover', from: 'GitHub’s and VS Code’s hover', desc: 'As A, and resting on it shows the few lines meant, without opening anything.', good: 'Most looks end there: no panel at all.', cost: 'Something that comes up as the mouse rests.', mock: (ui) => swMentionTalk((name, line) => swChip(name, line, line ? 'hov' : ''), '', `<div class="sw-mini" style="position:absolute;left:26px;top:66px;width:490px;background:var(--ed)"><div class="h" style="font-weight:400">${swPath(12)}<span class="grow"></span><span class="xs ph">lines 8–13</span></div><div class="sw-code" style="flex:none;padding:2px 0 8px;font-size:11.5px;line-height:18px">${swLines(ui.code, { from: 8, to: 13 })}</div></div>`) },
    { key: 'C', name: 'A link in the text', from: 'agentZ today, Zed', desc: 'As it is: the path, underlined.', good: 'Reads as text.', cost: 'Long paths break lines.', mock: () => swMentionTalk(swLinkWord) },
    { key: 'D', name: 'Plain words, files listed under the reply', from: 'Perplexity’s sources; Codex’s summary', desc: 'Names stay plain in the text. Under the reply is a row of the files it names, with what changed in each.', good: 'One place to open them from.', cost: 'Your eye goes from the word down to the row.', mock: () => swMentionTalk((name) => `<span class="mono-font sm">${name}</span>`, `<div class="row g15" style="flex-wrap:wrap">${[['pay.ts', 24], ['page.tsx', 118], ['cart.ts', 0]].map(([name, n]) => `<span class="sw-chip">${pnFileIcon(name)}${name}${n ? `<span class="okc">+${n}</span>` : ''}</span>`).join('')}</div>`) },
  ],
});
