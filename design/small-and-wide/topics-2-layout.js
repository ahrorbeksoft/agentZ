// Side and Full: the thread with its agent panel is one unit; what you open stands after it (Side)
// or takes its place (Full), on every screen. From the user's words of December 22, 2026.
const swUnits = {
  A: ({ head, main, side, w, full }) => `<div class="sw-unit" style="--sw-side:var(--ed)"><div class="sw-uh ${full ? 'full' : ''}">${head}</div><div class="sw-ub"><div class="sw-um">${main}</div>${w ? `<div class="sw-us" style="width:${w}px">${side}</div>` : ''}</div></div>`,
  B: ({ head, main, side, w, full }) => `<div class="sw-unit" style="--sw-side:var(--ed)"><div class="sw-uh ${full ? 'full' : ''}" style="border-bottom:1px solid var(--b)">${head}</div><div class="sw-ub"><div class="sw-um">${main}</div>${w ? `<div class="sw-us" style="width:${w}px;border-left:1px solid var(--b)">${side}</div>` : ''}</div></div>`,
  C: ({ head, main, side, w, full }) => `<div class="sw-unit"><div class="sw-uh ${full ? 'full' : ''}">${head}</div><div class="sw-ub"><div class="sw-um">${main}</div>${w ? `<div class="sw-us" style="width:${w - 10}px;margin:2px 10px 14px 0;border:1px solid var(--b);border-radius:10px">${side}</div>` : ''}</div></div>`,
  D: ({ head, main, side, w, full, strip }) => full || strip ? swUnits.A({ head, main, side, w, full }) : `<div class="sw-unit"><div class="sw-uh">${head}</div><div class="row none" style="height:32px;padding:0 14px;gap:14px;font-size:12px;color:var(--mu);border-bottom:1px solid var(--bv);overflow:hidden;white-space:nowrap">${[`${ic('branch', 'xs')}main`, `${ic('file-diff', 'xs')}<span class="okc">+266</span><span class="delc">−5</span>`, `${ic('folder', 'xs')}Files`, `${swIcon(swSub2)}<span class="warnc">1 needs you</span>`, `${swIcon(swSub)}1 working`].map((x) => `<span class="row g15 none">${x}</span>`).join('')}<span class="grow"></span>${ic('chev-down', 'xs')}</div><div class="sw-um" style="min-height:0">${main}</div></div>`,
};
Object.assign(swDefaults, { unit: swUnits.A });
const swSmall = { w: 1440, h: 900 }, swWide = { w: 2560, h: 1300 };
const swTry = 'Try it on the <a href="try.html" target="_blank">live page</a>.';
const swShow = (how, items, size, full) => (ui) => swStage(how, items, { ...size, ui, full });
TOPICS.push({
  id: 'unit', section: 'Side and Full', title: 'The agent panel, part of the thread', component: true, size: 'wide', rec: 'A',
  ask: 'Machine, branch, changes, files, subthreads and usage. It always stays with the thread; nothing opens between the two. Every window after this is drawn with your pick.',
  now: 'A column in another color with a line before it. What you open goes between the thread and it, or hides it.',
  nowImg: '../side-and-full/img/now-subthread-1600.png',
  options: [
    { key: 'A', name: 'One surface', from: 'Linear’s issue page, Notion’s', desc: 'One header over both, the same background and no line between them. The agent panel reads as the thread’s right margin.', good: 'It’s plainly one thing, and the quietest.', cost: 'Only space separates the two.', ui: { unit: swUnits.A }, mock: swShow({}, [], swSmall) },
    { key: 'B', name: 'One header, a thin line', from: 'GitHub’s pull request sidebar', desc: 'As A, with a line under the header and one before the agent panel.', good: 'A clear edge to drag.', cost: 'More lines, closer to today.', ui: { unit: swUnits.B }, mock: swShow({}, [], swSmall) },
    { key: 'C', name: 'A card inside the thread', from: 'Arc, macOS’ inset sidebars', desc: 'The agent panel is a rounded card lying in the thread’s own area.', good: 'Belongs to the thread, still easy to find.', cost: 'A frame, and 10 px of margin around it.', ui: { unit: swUnits.C }, mock: swShow({}, [], swSmall) },
    { key: 'D', name: 'A line under the header', from: 'Conductor’s and GitHub Desktop’s top bar', desc: 'No column: branch, changes, files and subthreads are one line under the title. The arrow opens the full list below it.', good: 'The thread gets all the width, on any screen.', cost: 'Usage and the names of subthreads are a click away.', ui: { unit: swUnits.D }, mock: swShow({}, [], swSmall) },
  ],
});

TOPICS.push({
  id: 'side-small', section: 'Side and Full', title: 'Side, on a 13-inch MacBook', size: 'wide', rec: 'A',
  ask: `What you open stands after the agent panel. 1,440 px can’t hold everything whole, so something gives. ${swTry}`,
  now: 'The agent panel hides and what you opened gets a 360 px strip.',
  nowImg: '../side-and-full/img/now-subthread-1440.png',
  options: [
    { key: 'A', name: 'The sidebar folds', from: 'macOS Mail, Linear', desc: 'Your threads become a 56 px strip of marks with their states while something is open. The thread, its agent panel and the file all stay.', good: 'Everything about this thread is in view.', cost: 'Other threads’ titles need a hover.', mock: swShow({ small: 'A' }, [swSub, swPay], swSmall) },
    { key: 'B', name: 'The thread slides left', from: 'niri, PaperWM', desc: 'Nothing gets narrower. The thread moves partly under the sidebar and the file comes in after it; two fingers slide back and forth.', good: 'No text reflows, and any number of things fit.', cost: 'You see only the end of the chat’s lines until you slide back.', mock: swShow({ small: 'B' }, [swSub, swPay], swSmall) },
    { key: 'C', name: 'The agent panel folds to marks', from: 'VS Code’s activity bar', desc: 'The agent panel becomes a 44 px strip: branch, changes, files, each subthread with its state. A click opens it over the file.', good: 'The sidebar stays whole.', cost: 'Subthreads lose their names.', mock: swShow({ small: 'C' }, [swSub, swPay], swSmall) },
    { key: 'D', name: 'It covers the agent panel', from: 'Slack’s thread view', desc: 'What you open comes over the agent panel’s place. Close it and the agent panel is there again.', good: 'The simplest, with the most room for both.', cost: 'You can’t see subthreads while a file is open.', mock: swShow({ small: 'D' }, [swSub, swPay], swSmall) },
  ],
});
TOPICS.push({
  id: 'side-wide', section: 'Side and Full', title: 'Side, on a wide monitor', size: 'wide', rec: 'B',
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
  id: 'full', section: 'Side and Full', title: 'Full: a file in the thread’s place', size: 'wide', rec: 'B',
  ask: `The file stands where the thread was, the explorer where the agent panel was, and Back returns to the thread as you left it. What’s left of the chat while you read? ${swTry}`,
  now: 'Zoom and Full Screen make the panel bigger, with the thread gone and no file list beside it.',
  nowImg: '../side-and-full/img/now-file-side.png',
  options: [
    { key: 'A', name: 'Nothing', from: 'Zed, Xcode', desc: 'Only the file and its explorer. Back’s mark shows whether the agent works or needs you.', good: 'The most room to read.', cost: 'To ask something you go back first.', mock: swShow({ mode: 'full' }, [swSub, swPay], swSmall) },
    { key: 'B', name: 'The composer', from: 'Cursor’s ⌘K, Notion’s AI; a full subthread here', desc: 'The thread’s composer stays under the file. Select lines and they go in as a mention; sending it takes you back to the thread to read the answer.', good: 'Read and ask in one place, just as in a subthread.', cost: 'Takes about 100 px of the height.', mock: swShow({ mode: 'full' }, [swSub, swPay], swSmall, { foot: swAskFoot }) },
    { key: 'C', name: 'A pill that says what it’s doing', from: 'Dynamic Island, Figma’s toolbar', desc: 'A small pill at the bottom has the agent’s current step. Click it or press ⌘L and it becomes the composer.', good: 'You know what happens and keep the height.', cost: 'Covers a line or two at the bottom.', mock: swShow({ mode: 'full' }, [swSub, swPay], swSmall, { foot: swPeek }) },
  ],
});
const swReadable = (ui) => `<div class="sw-fill" style="width:min(900px,100%);margin:0 auto">${swBody(swPay, ui, { w: 900 })}</div>`;
const swPair = (ui) => `<div class="row" style="flex:1;min-height:0;align-items:stretch"><div class="sw-fill" style="flex:1.2">${swBody(swPay, ui, {})}</div><div class="sw-fill" style="flex:1;border-left:1px solid var(--b)">${swMain(swTalk(), swComposer())}</div></div>`;
TOPICS.push({
  id: 'full-wide', section: 'Side and Full', title: 'Full, on a wide monitor', size: 'wide', rec: 'B',
  ask: 'The same mode at 2,560 px. A file’s lines are rarely over 100 letters, so most of the width would be empty.',
  options: [
    { key: 'A', name: 'The file takes it all', from: 'Zed', desc: 'From the sidebar to the explorer, lines at the left.', good: 'Long lines never wrap.', cost: 'A lot of empty space at the right.', mock: (ui) => swStage({ mode: 'full' }, [swSub, swPay], { ...swWide, ui }) },
    { key: 'B', name: 'A page in the middle', from: 'iA Writer, the thread itself', desc: 'The file keeps to a comfortable width in the middle, as the conversation does.', good: 'Your eyes stay where the chat was.', cost: 'Very long lines wrap.', mock: (ui) => swStage({ mode: 'full' }, [swSub, swPay], { ...swWide, ui, full: { main: swReadable(swUi(ui)) } }) },
    { key: 'C', name: 'The thread moves beside it', from: 'Cursor’s editor window', desc: 'With this much room, the thread isn’t replaced: it moves to the right of the file, and the explorer stays at the edge.', good: 'Nothing is hidden on a big screen.', cost: 'Full looks close to Side there.', mock: (ui) => swStage({ mode: 'full' }, [swSub, swPay], { ...swWide, ui, full: { main: swPair(swUi(ui)) } }) },
  ],
});

const swFullCrop = (full, item = swPay, h = 430, w = 1170) => (ui) => {
  const u = swUi(ui), items = item === swPay ? [swSub, swPay] : [item];
  return frame(`<div class="col" style="width:100%;height:100%;overflow:hidden;background:var(--ed)">${swFullHtml({ items, active: items.length - 1, agent: 270, w }, u, typeof full === 'function' ? full(u) : full)}</div>`, { w, h });
};
TOPICS.push({
  id: 'full-head', section: 'Side and Full', title: 'Full: the top line and the way back', size: 'wide', rec: 'A',
  ask: 'Esc goes back in every option, and the mark on Back shows what the agent is doing.',
  options: [
    { key: 'A', name: 'Back, then your tabs', from: 'Safari’s toolbar', desc: 'Back with the thread’s name, then the same tabs as in Side. The two-way arrow at the right moves everything to Side and back.', good: 'Side and Full are the same tabs in another place.', cost: 'Both a title and tabs in one line.', mock: swFullCrop({}) },
    { key: 'B', name: 'Back, then where you are', from: 'subthreads here; Finder’s path', desc: 'The breadcrumb a subthread has: thread, folder, file. No tabs; what else is open is in the agent panel.', good: 'One way of going in and out for subthreads and files.', cost: 'Going between two files takes the explorer or ⌃Tab.', mock: swFullCrop({ head: `<span class="sw-back" style="padding-right:4px;max-width:none">${ic('chev-left', 'sm')}<span class="sw-av">${glyph('claude', 'sm')}<b class="sw-live" style="background:var(--ac)"></b></span>Checkout page with pay button</span><span class="ph">/</span><span class="mu">src</span><span class="ph">/</span><span class="mu">lib</span><span class="ph">/</span>${pnFileIcon('pay.ts')}<span class="b5">pay.ts</span><span class="grow"></span>${swBtn('columns')}<span style="width:8px"></span>` }) },
    { key: 'C', name: 'The thread is the first tab', from: 'Cursor’s narrow window, browsers', desc: 'No Back at all: the thread is the first tab, always there, and a file is the next one.', good: 'Nothing new to learn.', cost: 'Going back is less obvious, and it reads as the file’s equal.', mock: swFullCrop((ui) => ({ head: `<div class="grow" style="min-width:0">${ui.bar([{ id: 'chat', kind: 'sub', title: 'Checkout page with pay button', state: 'working' }, swSub, swPay], 2)}</div>` })) },
    { key: 'D', name: 'Back, and Side | Full', from: 'Xcode’s and Finder’s view switches', desc: 'As A, with both modes named in a switch at the right.', good: 'You always see which mode you’re in.', cost: 'A wider control that you rarely press.', mock: swFullCrop((ui) => ({ head: `${swBack()}<div class="grow sw-noexpand" style="min-width:0">${ui.bar([swSub, swPay], 1)}</div>${swTwo(1)}<span style="width:8px"></span>` })) },
  ],
});

const swFilesCrop = (side) => (ui) => frame(`<div class="col" style="width:100%;height:100%;background:var(--ed);--sw-side:var(--ed);overflow:hidden">${side(swUi(ui))}</div>`, { w: 290, h: 620 });
const swThis = `<div class="sw-hd">In this thread</div>${swChangedRow('pay.ts', 'src/lib', 24, 0, true)}${swChangedRow('page.tsx', 'src/app/checkout', 38, 3)}${swChangedRow('PayButton.tsx', 'src/components', 92, 1)}${swChangedRow('package.json', '', 26, 1)}`;
const swOutline = `<div class="sw-hd">In pay.ts</div>${[['PayResult', 'type', 3], ['pay', 'function', 8, true], ['receiptFor', 'function', 24]].map(([n, k, l, on]) => swSideRow(`<span class="mono-font xs" style="width:14px;color:var(--${k === 'type' ? 'ty' : 'tb'})">${k === 'type' ? 'T' : 'ƒ'}</span>`, `<span class="mono-font sm">${n}</span>`, `<span class="ph xs">${l}</span>`, on)).join('')}`;
TOPICS.push({
  id: 'full-files', section: 'Side and Full', title: 'Full: the explorer', size: 'narrow', rec: 'B',
  ask: 'What stands in the agent panel’s place while a file is open. Search is at the top of each.',
  now: 'The explorer already takes over the agent panel, but the file then opens elsewhere.',
  options: [
    { key: 'A', name: 'The whole project', from: 'Zed’s project panel', desc: 'The tree as it is today, opened to the file you’re in.', good: 'Familiar.', cost: 'What the agent touched is spread over folders.', mock: swFilesCrop(swExplorer) },
    { key: 'B', name: 'This thread’s files, then the project', from: 'GitHub’s file list; Cursor’s changed files', desc: 'The files this thread changed or named come first with what changed, then the whole tree.', good: 'The next file you want is usually one of these.', cost: 'The tree starts lower.', mock: swFilesCrop(() => swSideCol(swSearch + swThis + `<div class="sw-hd" style="border-top:1px solid ${PN_HAIR};margin-top:6px">All files</div>` + swTree())) },
    { key: 'C', name: 'The project, then what’s in the file', from: 'VS Code’s and Xcode’s outline', desc: 'The tree above, and below it the open file’s functions and types; a click goes to one.', good: 'Quick ways around a long file.', cost: 'Has to read each language, so it’s the most to build.', mock: swFilesCrop(() => swSideCol(`${swSearch}<div class="col" style="height:400px;flex:none;overflow:hidden">${swTree()}</div><div style="border-top:1px solid ${PN_HAIR}">${swOutline}</div>`)) },
  ],
});

const swThree = (sideOf) => (ui) => {
  const u = swUi(ui);
  const one = (label, item) => `<div class="none"><div class="xs mu" style="padding:0 2px 6px">${label}</div><div class="col" style="height:330px;border:1px solid var(--b);border-radius:9px;overflow:hidden;background:var(--ed)">${swFullHtml({ items: [item], active: 0, agent: 270, w: 1100 }, u, { side: sideOf(item) })}</div></div>`;
  return frame(`<div class="col" style="width:100%;height:100%;gap:16px;background:#22252b;padding:16px;overflow:hidden">${one('A subthread', swSub)}${one('Changes', swChanges)}${one('A terminal', swTerm)}</div>`, { w: 1140, h: 1130 });
};
TOPICS.push({
  id: 'full-others', section: 'Side and Full', title: 'Full, for everything else', size: 'wide', rec: 'A',
  ask: 'The same mode for a subthread, the changes and a terminal. What stands in the agent panel’s place?',
  now: 'Each full view has its own look, and the agent panel hides.',
  options: [
    { key: 'A', name: 'Each brings its own list', from: 'macOS Mail and Notes', desc: 'A subthread has its own agent panel with its siblings, Changes the changed files, a terminal the other terminals.', good: 'One rule: the thing in the middle, its neighbours at the right.', cost: 'The right side changes with what you open.', mock: swThree(() => null) },
    { key: 'B', name: 'The thread’s agent panel stays', from: 'agentZ today, in Side', desc: 'Only a file swaps it for the explorer. For the rest the thread’s own agent panel stays as it is.', good: 'Branch, subthreads and usage never move.', cost: 'Files are the exception, and Changes has no list to jump by.', mock: swThree(() => swDetails()) },
  ],
});

const swFlow = (steps, note) => () => frame(`<div class="col" style="width:100%;height:100%;background:#22252b;padding:20px 22px;gap:14px"><div class="col g15">${steps.map(([what, where, key]) => `<div class="card row g2" style="padding:9px 12px;font-size:13px"><span class="grow">${what}</span>${key ? `<kbd>${key}</kbd>` : ''}<span class="row g1" style="width:96px;height:26px;align-items:stretch">${(where === 'Full' ? [['var(--sel)', 1], ['rgba(116,173,232,.55)', 4], ['#59606e', 1]] : [['var(--sel)', 1], ['#59606e', 2.4], ['#59606e', .8], ['rgba(116,173,232,.55)', 2]]).map(([c, f]) => `<i style="flex:${f};border-radius:3px;background:${c}"></i>`).join('')}</span><span class="b5" style="width:30px">${where}</span></div>`).join('')}</div><div class="sm mu" style="line-height:19px">${note}</div></div>`, { w: 560, h: 270 });
TOPICS.push({
  id: 'opens', section: 'Side and Full', title: 'Which mode a click uses', size: 'medium', rec: 'A',
  ask: 'Both modes work on every screen; ⌘-click always uses the other one, and a button or ⌘⇧↩ moves what’s open between them.',
  now: 'Files always open in the panel. Subthreads follow a setting (Tab or Main view).',
  options: [
    { key: 'A', name: 'The one you used last', from: 'Notion’s “open pages in”', desc: 'Starts at Full. Move something to Side and the next one opens there too. Kept apart for small and wide windows.', good: 'Learns your way with no setting.', cost: 'A click can do something else than yesterday.', mock: swFlow([['Click <span class="mono-font sm">pay.ts</span>', 'Full', ''], ['You move it to Side', 'Side', '⌘⇧↩'], ['Click <span class="mono-font sm">page.tsx</span>', 'Side', '']], 'On your monitor it may be Side while the MacBook stays at Full.') },
    { key: 'B', name: 'Always Full', from: 'Zed, iPhone', desc: 'A click opens Full on every screen. Side is only ever something you ask for.', good: 'The same thing every time.', cost: 'On a big monitor you’ll ask for Side a lot.', mock: swFlow([['Click <span class="mono-font sm">pay.ts</span>', 'Full', ''], ['Click “Port the icon picker”', 'Full', ''], ['⌘-click either', 'Side', '']], 'One rule for every kind of thing and every window.') },
    { key: 'C', name: 'By what it is', from: 'macOS’ apps and inspectors', desc: 'Files and Changes open Full, to be read. Subthreads and terminals open in Side, to be watched.', good: 'Each opens the way it’s mostly used.', cost: 'Two rules to know.', mock: swFlow([['Click <span class="mono-font sm">pay.ts</span> or Changes', 'Full', ''], ['Click “Port the icon picker”', 'Side', ''], ['Open a terminal', 'Side', '⌘J']], 'The same on the MacBook and the monitor.') },
    { key: 'D', name: 'By the window’s width', from: 'iPadOS, t3code below 980 px', desc: 'Full in a small window, Side in a wide one.', good: 'Fits the screen without a thought.', cost: 'The same click differs between your two screens.', mock: swFlow([['Click <span class="mono-font sm">pay.ts</span> on the MacBook', 'Full', ''], ['The same click on the monitor', 'Side', '']], 'Change it for one thing with ⌘-click or the button.') },
  ],
});

const swOpenBlock = `<div class="sw-hd" style="border-top:1px solid ${PN_HAIR};margin-top:4px">Open</div>${swSideRow(pnFileIcon('pay.ts'), 'pay.ts <span class="ph sm">src/lib</span>')}${swSideRow(swIcon(swTerm), 'npm run dev', '<span class="ph xs">:5173</span>')}`;
const swKept = (side, end, over = '') => (ui) => { const u = swUi(ui); return frame(`<div class="col" style="width:100%;height:100%;position:relative;overflow:hidden;background:var(--ed)">${u.unit({ head: `${swThreadHead}<span class="grow"></span>${end}`, main: swMain(swTalk(), swComposer()), side, w: 280 })}${over}</div>`, { w: 1170, h: 640 }); };
const swWithOpen = () => swDetails().replace('<span class="grow"></span><div class="pn-meter"', `${swOpenBlock}<span class="grow"></span><div class="pn-meter"`);
const swMiniCard = (item, lines, right, bottom) => `<div class="sw-mini" style="position:absolute;right:${right}px;bottom:${bottom}px;width:252px;--sw-under:var(--panel);z-index:5"><div class="h">${swIcon(item)}<span class="grow trunc">${item.title}</span>${swBtn('expand2')}${swBtn('x')}</div><div class="b">${lines}</div></div>`;
const swEnds = `${swBtn('panel-right')}${swBtn('panel-bottom')}`;
TOPICS.push({
  id: 'kept', section: 'Side and Full', title: 'What’s open once you’re back', size: 'wide', rec: 'A',
  ask: 'You went back to the thread. The file is still open and a server still runs.',
  now: 'Nothing shows it. You open the panel again to see what’s in it.',
  options: [
    { key: 'A', name: 'In the agent panel', from: 'Zed’s open files; new here', desc: 'A block named Open lists the files and terminals you have, under the subthreads. A click returns to one.', good: 'The agent panel becomes the one list of all that belongs to the thread.', cost: 'One more block there, only while something is open.', mock: swKept(swWithOpen(), swEnds) },
    { key: 'B', name: 'A number on the button', from: 'browsers’ tab count', desc: 'The header’s button counts what’s open and opens it as you left it.', good: 'Nothing new to look at.', cost: 'A number and no names.', mock: swKept(swDetails(), `<span class="sw-chip" style="height:24px;padding:0 8px">${ic('panel-right', 'sm mu')}2</span>${swBtn('panel-bottom')}`) },
    { key: 'C', name: 'A small live card', from: 'Claude Desktop’s Minimize; picture in picture', desc: 'What still runs becomes a small card in the corner with its last lines, live.', good: 'Watch a server while you chat.', cost: 'Covers a corner of the agent panel.', mock: swKept(swDetails(), swEnds, swMiniCard(swTerm, '10:42:19 hmr /src/lib/pay.ts\n10:43:02 POST /api/orders <span class="okc">200</span>', 16, 70)) },
  ],
});

// How Full comes in: the sidebar stays still, only the thread's place changes.
const swMotion = (kind) => (ui) => {
  const w = 1440, h = 900, u = swUi(ui), [side, full] = swLayout({ mode: 'full' }, w, h, [swPay]), [, unit] = swLayout({}, w, h, []);
  const click = { x: 905, y: 430 }, at = `left:${full.x}px;width:${full.w}px;`;
  return swWindow(`<div class="sw-pane" style="${swPaneStyle({ ...side, z: 4 })}">${swPaneHtml(side, u)}</div><div class="sw-pane ${kind === 'push' ? 'sw-a aside' : ''}" style="${at}">${swPaneHtml(unit, u)}</div>
    <div class="sw-pane sw-a ${kind}" style="${at}z-index:3;--gx:${click.x - full.x}px;--gy:${click.y}px;--gs:.08">${swPaneHtml(full, u)}</div><span class="sw-click" style="left:${click.x}px;top:${click.y}px"></span>`, { w, h });
};
TOPICS.push({
  id: 'motion', section: 'Side and Full', title: 'How it opens', size: 'medium', rec: 'A',
  ask: 'These play in a loop, slowed; in the app they take about a fifth of a second. In Side the panel glides in from the right with any pick.',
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
  id: 'mention', section: 'Side and Full', title: 'A file named in a message', size: 'narrow', rec: 'B',
  ask: 'These are now the only files that open. What a tool call touched unfolds under its row.',
  now: 'A link in the text, with the path as the agent wrote it.',
  options: [
    { key: 'A', name: 'A small chip', from: 'Cursor, Notion’s mentions', desc: 'The file’s icon and name, and the line if the agent gave one. The folder shows on hover; a click opens the file there.', good: 'Easy to spot and to hit.', cost: 'Many in one paragraph look busy.', mock: () => swMentionTalk(swChip) },
    { key: 'B', name: 'A chip that shows the lines on hover', from: 'GitHub’s and VS Code’s hover', desc: 'As A, and resting on it shows the few lines meant, without opening anything.', good: 'Most looks end there: no panel at all.', cost: 'Something that comes up as the mouse rests.', mock: (ui) => swMentionTalk((name, line) => swChip(name, line, line ? 'hov' : ''), '', `<div class="sw-mini" style="position:absolute;left:26px;top:66px;width:490px;background:var(--ed)"><div class="h" style="font-weight:400">${swPath(12)}<span class="grow"></span><span class="xs ph">lines 8–13</span></div><div class="sw-code" style="flex:none;padding:2px 0 8px;font-size:11.5px;line-height:18px">${swLines(ui.code, { from: 8, to: 13 })}</div></div>`) },
    { key: 'C', name: 'A link in the text', from: 'agentZ today, Zed', desc: 'As it is: the path, underlined.', good: 'Reads as text.', cost: 'Long paths break lines.', mock: () => swMentionTalk(swLinkWord) },
    { key: 'D', name: 'Plain words, files listed under the reply', from: 'Perplexity’s sources; Codex’s summary', desc: 'Names stay plain in the text. Under the reply is a row of the files it names, with what changed in each.', good: 'One place to open them from.', cost: 'Your eye goes from the word down to the row.', mock: () => swMentionTalk((name) => `<span class="mono-font sm">${name}</span>`, `<div class="row g15" style="flex-wrap:wrap">${[['pay.ts', 24], ['page.tsx', 118], ['cart.ts', 0]].map(([name, n]) => `<span class="sw-chip">${pnFileIcon(name)}${name}${n ? `<span class="okc">+${n}</span>` : ''}</span>`).join('')}</div>`) },
  ],
});
