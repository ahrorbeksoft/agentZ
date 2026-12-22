// Full Screen (what you open takes the thread's place) and Side (it stands after the thread and
// its agent panel). From the user's words of December 22, 2026.
// The agent panel is as it is in the app, docked or as its card (the user's word: it's already
// great, and needs no round).
Object.assign(swDefaults, { unit: ({ head, main, side, w, full, card }) => `<div class="sw-unit" style="--sw-side:var(--panel)"><div class="sw-uh ${full ? 'full' : ''}">${head}</div><div class="sw-ub"><div class="sw-um">${main}</div>${w ? `<div class="sw-us" style="width:${w}px;border-left:1px solid var(--b)">${side}</div>` : ''}</div>${card ? `<div class="sw-card">${side}</div>` : ''}</div>` });
const swSmall = { w: 1440, h: 900 }, swWide = { w: 2560, h: 1300 };
const swTry = 'Try it on the <a href="try.html" target="_blank">live page</a>.';
const swShow = (how, items, size, full) => (ui) => swStage(how, items, { ...size, ui, full });
TOPICS.push({
  id: 'side-small', section: '3. Side', title: 'Side, on a 13-inch MacBook', size: 'wide', rec: 'A',
  ask: `What you open stands after the agent panel. 1,440 px can’t hold everything whole, so something gives. ${swTry}`,
  now: 'The agent panel hides and what you opened gets a 360 px strip.',
  nowImg: '../side-and-full/img/now-subthread-1440.png',
  options: [
    { key: 'A', name: 'The sidebar folds', from: 'macOS Mail, Linear', desc: 'Your threads become a 56 px strip of marks with their states while something is open. The thread, its agent panel and the file all stay.', good: 'Everything about this thread is in view.', cost: 'Other threads’ titles need a hover.', mock: swShow({ small: 'A' }, [swSub, swPay], swSmall) },
    { key: 'B', name: 'The thread slides left', from: 'niri, PaperWM', desc: 'Nothing gets narrower. The thread moves partly under the sidebar and the file comes in after it; two fingers slide back and forth.', good: 'No text reflows, and any number of things fit.', cost: 'You see only the end of the chat’s lines until you slide back.', mock: swShow({ small: 'B' }, [swSub, swPay], swSmall) },
    { key: 'C', name: 'The agent panel goes to card view', from: 'agentZ today, in a narrow window', desc: 'While something is open the agent panel is its card, shown here open: the header’s button brings it over the thread, and a click outside puts it away.', good: 'The sidebar stays whole, and it uses what’s there.', cost: 'Subthreads are a click away while a file is open.', mock: swShow({ small: 'C' }, [swSub, swPay], swSmall) },
  ],
});
TOPICS.push({
  id: 'side-wide', section: '3. Side', title: 'Side, on a wide monitor', size: 'wide', rec: 'B',
  ask: `2,560 px, with a subthread, a file and a terminal open. ${swTry}`,
  now: 'One panel up to about half the window, and empty space on both sides of the thread.',
  options: [
    { key: 'A', name: 'One panel with tabs', from: 'Cursor, Zed', desc: 'The same as on the MacBook, only wider.', good: 'One habit everywhere.', cost: 'One thing at a time on a big screen.', mock: swShow({ wide: 'A' }, [swSub, swPay, swTerm], swWide) },
    { key: 'B', name: 'A column for each', from: 'Are.na, TweetDeck', desc: 'Each thing gets its own column while there’s room; after that they become tabs in the last one.', good: 'The width shows more things, not wider ones.', cost: 'Opening a second thing narrows the first, once.', mock: swShow({ wide: 'B' }, [swSub, swPay, swTerm], swWide) },
    { key: 'C', name: 'One over the other', from: 'VS Code’s editor and terminal', desc: 'One wide column after the thread: what you opened last below, the rest above as tabs.', good: 'Long lines and terminals get the width they want.', cost: 'Each has a little over half the height.', mock: swShow({ wide: 'C' }, [swSub, swPay, swTerm], swWide) },
  ],
});

const swAskFoot = swComposer('Ask about pay.ts…');
const swPeek = `<div style="position:absolute;left:0;right:0;bottom:16px;display:flex;justify-content:center;pointer-events:none"><span class="sw-chip" style="height:34px;border-radius:17px;padding:0 14px;box-shadow:0 8px 24px rgba(0,0,0,.4);border-color:#535968"><span class="sw-av">${glyph('claude', 'sm')}<b class="sw-live" style="background:var(--ac)"></b></span><span class="mu">Running</span><span class="mono-font sm">npm test</span><span style="width:1px;height:14px;background:var(--b)"></span>Ask<kbd>⌘L</kbd></span></div>`;
TOPICS.push({
  id: 'full', section: '1. Full Screen', title: 'A file in the thread’s place', size: 'wide', rec: 'B',
  ask: `The file stands where the thread was, the explorer where the agent panel was, and the header leads back to the thread as you left it. What’s left of the chat while you read? ${swTry}`,
  now: 'Zoom and Full Screen make the panel bigger, with the thread gone and no file list beside it.',
  nowImg: '../side-and-full/img/now-file-side.png',
  options: [
    { key: 'A', name: 'Nothing', from: 'Zed, Xcode', desc: 'Only the file and its explorer. Back’s mark shows whether the agent works or needs you.', good: 'The most room to read.', cost: 'To ask something you go back first.', mock: swShow({ mode: 'full' }, [swPay], swSmall) },
    { key: 'B', name: 'The composer', from: 'Cursor’s ⌘K, Notion’s AI; a full subthread here', desc: 'The thread’s composer stays under the file. Select lines and they go in as a mention; sending it takes you back to the thread to read the answer.', good: 'Read and ask in one place, just as in a subthread.', cost: 'Takes about 100 px of the height.', mock: swShow({ mode: 'full' }, [swPay], swSmall, { foot: swAskFoot }) },
    { key: 'C', name: 'A pill that says what it’s doing', from: 'Dynamic Island, Figma’s toolbar', desc: 'A small pill at the bottom has the agent’s current step. Click it or press ⌘L and it becomes the composer.', good: 'You know what happens and keep the height.', cost: 'Covers a line or two at the bottom.', mock: swShow({ mode: 'full' }, [swPay], swSmall, { foot: swPeek }) },
  ],
});

const swFilesCrop = (side) => (ui) => frame(`<div class="col" style="width:100%;height:100%;background:var(--ed);--sw-side:var(--ed);overflow:hidden">${side(swUi(ui))}</div>`, { w: 290, h: 620 });
const swBackSheet = (ui) => frame(`<div class="row" style="width:100%;height:100%;align-items:stretch;background:#22252b;gap:14px;padding:14px">${['file', 'changes'].map((kind) => `<div class="grow" style="min-width:0;border:1px solid var(--b);border-radius:9px;overflow:hidden">${swCompanion[kind](swUi(ui), 0)}</div>`).join('')}</div>`, { w: 600, h: 430 });
const swThis = `<div class="sw-hd">In this thread</div>${swChangedRow('pay.ts', 'src/lib', 24, 0, true)}${swChangedRow('page.tsx', 'src/app/checkout', 38, 3)}${swChangedRow('PayButton.tsx', 'src/components', 92, 1)}${swChangedRow('package.json', '', 26, 1)}`;
const swOutline = `<div class="sw-hd">In pay.ts</div>${[['PayResult', 'type', 3], ['pay', 'function', 8, true], ['receiptFor', 'function', 24]].map(([n, k, l, on]) => swSideRow(`<span class="mono-font xs" style="width:14px;color:var(--${k === 'type' ? 'ty' : 'tb'})">${k === 'type' ? 'T' : 'ƒ'}</span>`, `<span class="mono-font sm">${n}</span>`, `<span class="ph xs">${l}</span>`, on)).join('')}`;
// From the user's comment on the explorer: "Back button on top??"
TOPICS.push({
  id: 'full-back', section: '1. Full Screen', title: 'Back, in the column at the right', component: true, size: 'narrow', rec: 'A',
  ask: 'You asked for a way back to the thread there too. It’s at the top beside a file, a picture, the changes, a terminal and a subthread alike. The header’s way back stays, and so does Esc.',
  now: 'The explorer has a close button in the agent panel; the way back from a subthread is only in the header.',
  options: [
    { key: 'A', name: 'A line with the thread’s name', from: 'macOS and iPhone sidebars; t3code’s subthread header', desc: 'The first line is ‹, the agent with its state, and the thread’s name. All of it can be clicked. The search and the files start under it.', good: 'Says where it goes, is hard to miss, and shows when the agent needs you.', cost: 'One line, and the name is in the header as well.', ui: { back: swBacks.A }, mock: (ui) => swBackSheet(ui) },
    { key: 'B', name: 'Only ‹, before the search', from: 'Safari’s and Finder’s toolbar', desc: 'A button in the first line that’s there already: before the search field, or before “5 files changed”.', good: 'Takes no height.', cost: 'You have to know what it goes back to; its name shows on hover.', ui: { back: swBacks.B }, mock: (ui) => swBackSheet(ui) },
  ],
});
TOPICS.push({
  id: 'full-files', section: '1. Full Screen', title: 'The explorer beside a file', size: 'narrow', rec: 'B',
  ask: 'What stands in the agent panel’s place while a file is open. Search is at the top of each.',
  now: 'The explorer already takes over the agent panel, but the file then opens elsewhere.',
  options: [
    { key: 'A', name: 'The whole project', from: 'Zed’s project panel', desc: 'The tree as it is today, opened to the file you’re in.', good: 'Familiar.', cost: 'What the agent touched is spread over folders.', mock: swFilesCrop((ui) => swExplorer(ui)) },
    { key: 'B', name: 'This thread’s files, then the project', from: 'GitHub’s file list; Cursor’s changed files', desc: 'The files this thread changed or named come first with what changed, then the whole tree.', good: 'The next file you want is usually one of these.', cost: 'The tree starts lower.', mock: swFilesCrop((ui) => swSideCol(swHeadRow(ui, swSearch) + swThis + `<div class="sw-hd" style="border-top:1px solid ${PN_HAIR};margin-top:6px">All files</div>` + swTree())) },
    { key: 'C', name: 'The project, then what’s in the file', from: 'VS Code’s and Xcode’s outline', desc: 'The tree above, and below it the open file’s functions and types; a click goes to one.', good: 'Quick ways around a long file.', cost: 'Has to read each language, so it’s the most to build.', mock: swFilesCrop((ui) => swSideCol(`${swHeadRow(ui, swSearch)}<div class="col" style="height:400px;flex:none;overflow:hidden">${swTree()}</div><div style="border-top:1px solid ${PN_HAIR}">${swOutline}</div>`)) },
  ],
});

// How Full comes in: the sidebar stays still, only the thread's place changes.
const swMotion = (kind) => (ui) => {
  const w = 1440, h = 900, u = swUi(ui), [side, full] = swLayout({ mode: 'full' }, w, h, [swPay]), [, unit] = swLayout({}, w, h, []);
  const click = { x: 905, y: 430 }, at = `left:${full.x}px;width:${full.w}px;`;
  return swWindow(`<div class="sw-pane" style="${swPaneStyle({ ...side, z: 4 })}">${swPaneHtml(side, u)}</div><div class="sw-pane ${kind === 'push' ? 'sw-a aside' : ''}" style="${at}">${swPaneHtml(unit, u)}</div>
    <div class="sw-pane sw-a ${kind}" style="${at}z-index:3;--gx:${click.x - full.x}px;--gy:${click.y}px;--gs:.08">${swPaneHtml(full, u)}</div><span class="sw-click" style="left:${click.x}px;top:${click.y}px"></span>`, { w, h, extra: swModeBtn('full') });
};
TOPICS.push({
  id: 'motion', section: '1. Full Screen', title: 'How it opens', size: 'medium', rec: 'A',
  ask: 'These play in a loop, slowed; in the app they take about a fifth of a second. In Side it glides in from the right with any pick.',
  now: 'At once: everything jumps on the next frame.',
  options: [
    { key: 'A', name: 'It slides over, and back', from: 'iPhone’s and Finder’s Back', desc: 'The file comes from the right over the thread, which moves aside a little. Back runs it backward.', good: 'You feel that the thread is behind it.', cost: 'The most movement of a large area.', mock: swMotion('push') },
    { key: 'B', name: 'It grows from what you clicked', from: 'Quick Look', desc: 'The file grows out of its name in the message, and shrinks into it on Back.', good: 'You see where it came from.', cost: 'Nothing to grow from when you use the keyboard.', mock: swMotion('grow') },
    { key: 'C', name: 'It fades in', from: 'Things, Stripe’s dashboard', desc: 'The thread fades into the file in place.', good: 'Calm, and nothing moves.', cost: 'Says nothing about the way back.', mock: swMotion('fade') },
  ],
});

const swMentionTalk = (chip, tail = '', over = '') => swCrop(`<div class="col" style="padding:22px 26px;gap:14px"><div class="pn-md"><p style="line-height:23px">The page builds and its tests pass. The request is in ${chip('pay.ts', '8')}, and the page in ${chip('page.tsx')} calls it once.</p><p style="line-height:23px">I left ${chip('cart.ts')} as it was.</p></div>${tail}</div>${over}`, 560, 300);
const swLinkWord = (name, line = '') => `<span class="mono-font sm ac" style="text-decoration:underline;text-underline-offset:3px;text-decoration-color:rgba(116,173,232,.4)">src/lib/${name}${line ? `:${line}` : ''}</span>`;
TOPICS.push({
  id: 'mention', section: 'In every mode', title: 'A file named in a message', size: 'narrow', rec: 'B',
  ask: 'These are now the only files that open. What a tool call touched unfolds under its row.',
  now: 'A link in the text, with the path as the agent wrote it.',
  options: [
    { key: 'A', name: 'A small chip', from: 'Cursor, Notion’s mentions', desc: 'The file’s icon and name, and the line if the agent gave one. The folder shows on hover; a click opens the file there.', good: 'Easy to spot and to hit.', cost: 'Many in one paragraph look busy.', mock: () => swMentionTalk(swChip) },
    { key: 'B', name: 'A chip that shows the lines on hover', from: 'GitHub’s and VS Code’s hover', desc: 'As A, and resting on it shows the few lines meant, without opening anything.', good: 'Most looks end there: no panel at all.', cost: 'Something that comes up as the mouse rests.', mock: (ui) => swMentionTalk((name, line) => swChip(name, line, line ? 'hov' : ''), '', `<div class="sw-mini" style="position:absolute;left:26px;top:66px;width:490px;background:var(--ed)"><div class="h" style="font-weight:400">${swPath(12)}<span class="grow"></span><span class="xs ph">lines 8–13</span></div><div class="sw-code" style="flex:none;padding:2px 0 8px;font-size:11.5px;line-height:18px">${swLines(ui.code, { from: 8, to: 13 })}</div></div>`) },
    { key: 'C', name: 'A link in the text', from: 'agentZ today, Zed', desc: 'As it is: the path, underlined.', good: 'Reads as text.', cost: 'Long paths break lines.', mock: () => swMentionTalk(swLinkWord) },
    { key: 'D', name: 'Plain words, files listed under the reply', from: 'Perplexity’s sources; Codex’s summary', desc: 'Names stay plain in the text. Under the reply is a row of the files it names, with what changed in each.', good: 'One place to open them from.', cost: 'Your eye goes from the word down to the row.', mock: () => swMentionTalk((name) => `<span class="mono-font sm">${name}</span>`, `<div class="row g15" style="flex-wrap:wrap">${[['pay.ts', 24], ['page.tsx', 118], ['cart.ts', 0]].map(([name, n]) => `<span class="sw-chip">${pnFileIcon(name)}${name}${n ? `<span class="okc">+${n}</span>` : ''}</span>`).join('')}</div>`) },
  ],
});
