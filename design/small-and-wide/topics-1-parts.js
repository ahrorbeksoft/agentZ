// Topics 1 to 4: what the panel is made of. Every window after these is drawn with the picks.
const swSheet = (rows, w, h) => frame(`<div class="col" style="width:100%;height:100%;gap:16px;background:#22252b;padding:16px;overflow:hidden">${rows.map(([label, html, style = '']) => `<div class="none"><div class="xs mu" style="padding:0 2px 6px">${label}</div><div style="border:1px solid var(--b);border-radius:8px;overflow:hidden;background:var(--ed);${style}">${html}</div></div>`).join('')}</div>`, { w, h });
const swEnd = `<div class="sw-end">${swBtn('plus')}${swBtn('expand2')}${swBtn('x')}</div>`;
// A long title gives way before a short one is cut.
const swTabFlex = (item) => `style="flex-shrink:${item.title.length > 16 ? 1 : .05}"`;
const swTab = (item, on) => `<div class="sw-tab ${on ? 'on' : ''}" ${swTabFlex(item)}>${swIcon(item)}<span class="t">${item.title}</span>${on ? `<span class="x">${ic('x', 'xs')}</span>` : ''}</div>`;
const swBars = {
  A: (items, active) => `<div class="sw-bar sw-pills">${items.map((item, i) => swTab(item, i === active)).join('')}${swEnd}</div>`,
  B: (items, active) => `<div class="sw-bar sw-lined">${items.map((item, i) => swTab(item, i === active)).join('')}<div style="display:flex;align-items:center;margin-left:auto;padding-right:8px">${swEnd}</div></div>`,
  C: (items, active) => `<div class="sw-bar sw-pills sw-icons">${items.map((item, i) => i === active ? swTab(item, true) : `<div class="sw-tab">${swIcon(item)}</div>`).join('')}${swEnd}</div>`,
  D: (items, at) => { const active = items[at] ? at : 0; return `<div class="sw-bar sw-pills" style="padding-left:14px"><div class="sw-tab" style="color:var(--t);max-width:none">${swIcon(items[active])}<span class="t b5">${items[active].title}</span>${items.length > 1 ? `<span class="row g1 ph sm none">+${items.length - 1}${ic('chev-down', 'xs')}</span>` : ''}</div>${swEnd}</div>`; },
};
const swBarSheet = (ui) => swSheet([
  ['One thing open', ui.bar([swSub], 0)],
  ['Three, at a laptop’s width', ui.bar([swSub, swPay, swTerm], 1), 'width:500px'],
  ['Six', ui.bar([swSub2, swSub, swPay, swTerm, swChanges, { kind: 'file', title: 'page.tsx' }], 2)],
], 640, 270);
TOPICS.push({
  id: 'bar', section: 'What’s in the panel', title: 'Tabs', component: true, size: 'medium', rec: 'A',
  ask: 'Every window after this is drawn with your pick.',
  now: 'Boxed tabs with lines between them and six buttons at the right (+, Split Right, Split Down, Zoom, Full Screen, Hide).',
  nowImg: '../side-and-full/img/now-file-side.png',
  issues: ['With two tabs on a laptop the ×  slides under the +, and the first icon is cut off.', 'A subthread’s or terminal’s tab doesn’t say if it’s working, waiting or done.', 'Six buttons take more room than the tabs.'],
  options: [
    { key: 'A', name: 'Soft tabs', from: 'Cursor 3, Arc, Safari', desc: 'No boxes and no lines: the open tab is a soft shape, the rest are plain words. Each mark carries its state. At the right only +, Expand and Close.', good: 'The quietest that still names everything.', cost: 'Splitting moves to dragging a tab and its right-click menu.', ui: { bar: swBars.A }, mock: swBarSheet },
    { key: 'B', name: 'Tabs on a line', from: 'Zed; agentZ today, tidied', desc: 'Today’s tabs with states, titles that shrink properly and three buttons.', good: 'What Zed users know.', cost: 'Lines and boxes: the heaviest look. Splitting moves to dragging and the right-click menu.', ui: { bar: swBars.B }, mock: swBarSheet },
    { key: 'C', name: 'Marks, the open one named', from: 'pinned tabs in Chrome and Arc', desc: 'Everything else shrinks to its mark with its state; hover names it, the open one shows its title.', good: 'Ten things fit on a laptop and nothing is ever cut off.', cost: 'Two files of one type look the same until you hover.', ui: { bar: swBars.C }, mock: swBarSheet },
    { key: 'D', name: 'A title, no tabs', from: 'Things, iOS; t3code’s title menu', desc: 'Only what’s open is named. +2 opens a list of the rest with their states.', good: 'The cleanest: no tab bar at all.', cost: 'What else is open is a click away.', ui: { bar: swBars.D }, mock: swBarSheet },
  ],
});

const swCodeSheet = (ui) => swCrop(`<div class="sw-code">${swLines(ui.code, { to: 21 })}</div>`, 560, 466);
TOPICS.push({
  id: 'code', section: 'What’s in the panel', title: 'Color in an opened file', component: true, size: 'narrow', rec: 'B',
  now: 'One color for everything. On December 15 you chose plain code in messages; this is only about a file you open to read.',
  nowImg: '../side-and-full/img/now-file-full.png',
  options: [
    { key: 'A', name: 'Plain', from: 'agentZ today', desc: 'One color, as in messages.', good: 'Nothing to load, one look everywhere.', cost: 'A long file is a gray wall.', ui: { code: swTone('plain') }, mock: swCodeSheet },
    { key: 'B', name: 'Quiet', from: 'Alabaster, Zenbones', desc: 'Only three tones: comments and keywords step back, strings lean green. The names you’re reading stay bright.', good: 'You see the shape of a file without a rainbow.', cost: 'Needs a highlighter back in the app, for files only.', ui: { code: swTone('quiet') }, mock: swCodeSheet },
    { key: 'C', name: 'Your theme’s colors', from: 'Zed', desc: 'As the same file looks in Zed with the theme you picked.', good: 'What an editor looks like.', cost: 'The loudest thing on the screen, beside a chat that’s plain. Same highlighter.', ui: { code: swTone('theme') }, mock: swCodeSheet },
  ],
});

const swPath = (size = 13) => `${pnFileIcon('pay.ts')}<span style="font-size:${size}px" class="b5">pay.ts</span><span class="ph">src/lib</span>`;
const swMarks = '<span class="okc">+24</span>';
const swTools = `<span class="grow"></span>${swBtn('search')}${pnZed()}${swBtn('more')}`;
const swFold = (n, words) => `<div class="sw-fold">${ic('chev-down', 'xs')}${n} lines${words ? `<span class="faint">${words}</span>` : ''}</div>`;
const swFiles = {
  A: (ui) => `<div class="sw-line">${swPath()}${swMarks}${swTools}</div><div class="sw-code">${swLines(ui.code)}</div>`,
  B: (ui) => `<div class="sw-line">${swPath()}${swMarks}<span class="grow"></span>${pnSeg(['Changed', 'Whole File'], 0)}${pnZed()}${swBtn('more')}</div><div class="sw-code" style="padding-top:0">${swFold(7, 'import type { Cart } …')}${swLines(ui.code, { from: 8, to: 13, cls: 'add' })}<div class="sw-ln"><b>14</b><span> </span></div><div class="sw-ln del"><b></b><span>  if (response.status !== 200) return null</span></div>${swLines(ui.code, { from: 15, to: 17, cls: 'add' })}${swLines(ui.code, { from: 18, to: 21, marks: false })}${swFold(5, 'export function receiptFor …')}</div>`,
  C: (ui, { w = 700 } = {}) => `<div class="sw-fill" style="background:#22252b;align-items:center"><div class="col" style="width:min(820px,calc(100% - ${w > 800 ? 80 : 24}px));height:100%;padding-top:${w > 800 ? 28 : 12}px"><div class="col grow" style="min-height:0;background:var(--ed);border:1px solid var(--b);border-bottom:0;border-radius:10px 10px 0 0;overflow:hidden"><div class="row g2" style="padding:14px 18px 6px;font-size:12px">${swPath(16)}${swMarks}${swTools}</div><div class="sw-code">${swLines(ui.code)}</div></div></div></div>`,
  D: (ui, { w = 700 } = {}) => {
    const files = [['page.tsx', 118], ['pay.ts', 24, 1], ['cart.ts', 6], ['checkout.test.tsx', 98], ['route.ts', 20]];
    const list = files.map(([name, added, on]) => `<div class="row g2" style="height:28px;margin:0 6px;padding:0 8px;border-radius:6px;font-size:12px;${on ? 'background:var(--sel)' : 'color:var(--mu)'}">${pnFileIcon(name)}<span class="grow trunc">${name}</span><span class="okc xs">+${added}</span></div>`).join('');
    return `<div class="row grow" style="min-height:0;align-items:stretch">${w > 600 ? `<div class="col none" style="width:190px;border-right:1px solid var(--bv);background:var(--panel);padding:4px 0">${`<div class="sw-hd" style="padding:6px 14px">Changed here</div>`}${list}</div>` : ''}<div class="col grow" style="min-width:0"><div class="sw-line">${w > 600 ? '' : swBtn('list')}${swPath()}${swMarks}${swTools}</div><div class="sw-code">${swLines(ui.code)}</div></div></div>`;
  },
};
const swFileSheet = (ui) => swCrop(`<div style="--w:0"></div>${ui.bar([swSub, swPay], 1)}${ui.file(ui, { w: 700 })}`, 700, 560);
TOPICS.push({
  id: 'file', section: 'What’s in the panel', title: 'An opened file', component: true, size: 'medium', rec: 'A',
  now: 'A toolbar that starts with the path from the disk’s root, cut off at its left, “Read-only”, then lines at full length that run out of the panel.',
  nowImg: '../side-and-full/img/now-file-side.png',
  issues: ['Long lines are cut at the panel’s edge.', 'The path takes the room and says little.', 'Nothing shows what this thread changed.'],
  options: [
    { key: 'A', name: 'A clean page', from: 'Zed and Xcode, pared down; GitHub’s change bars', desc: 'The name first, its folder dim after it. Lines wrap to the panel, numbers stay dim, and a thin bar marks what this thread added or changed.', good: 'Reads at any width.', cost: 'A wrapped line takes two rows.', ui: { file: swFiles.A }, mock: swFileSheet },
    { key: 'B', name: 'What changed first', from: 'GitHub’s and Cursor’s review', desc: 'If this thread touched the file it opens on those lines and folds the rest; Whole File is one click. An untouched file opens whole.', good: 'After an agent worked, the change is what you came for.', cost: 'A file opens one of two ways.', ui: { file: swFiles.B }, mock: swFileSheet },
    { key: 'C', name: 'A sheet of paper', from: 'Quick Look, Notion', desc: 'The file is a page with margins that never gets wider than about 90 letters, however wide the panel is.', good: 'The best on a big monitor, and for Markdown.', cost: 'Margins cost a laptop 24 px.', ui: { file: swFiles.C }, mock: swFileSheet },
    { key: 'D', name: 'With this thread’s files beside it', from: 'GitHub’s file list; Zed’s project panel', desc: 'A narrow list of the files the thread changed, to go through them one after another. Below 600 px it’s a button.', good: 'Review everything without going back to the chat.', cost: 'Takes 190 px from the code.', ui: { file: swFiles.D }, mock: swFileSheet },
  ],
});

const swTermLine = `<div class="sw-line"><span class="dot working sw-live"></span><span class="b5" style="font-size:13px">npm run dev</span><span class="ph">running 12m</span><span class="row g1 ac">localhost:5173 ${ic('link', 'xs')}</span><span class="grow"></span><span class="btn sm">${ic('retry', 'xs')} Restart</span><span class="btn sm">${ic('square', 'xs')} Stop</span></div>`;
const swTerms = {
  A: () => `<div class="sw-term" style="background:var(--ed)">${SW_DEV}</div>`,
  B: () => `${swTermLine}<div class="sw-term" style="background:var(--ed)">${SW_DEV}</div>`,
  C: () => `<div class="sw-fill" style="justify-content:flex-end">
    <div class="sw-block"><span class="cmd">git switch -c checkout-page</span><span class="meta">0.1s</span>\n<span class="mu">Switched to a new branch 'checkout-page'</span></div>
    <div class="sw-block"><span class="cmd">npm test</span><span class="meta"><span class="delc">exit 1</span> · 14s</span>\n <span class="okc">✓</span> cart keeps its items\n <span class="delc">✗</span> pay button is off while a payment runs\n<span class="mu">Tests  1 failed, 8 passed</span></div>
    <div class="sw-block" style="background:rgba(116,173,232,.05)"><span class="cmd">npm run dev</span><span class="meta"><span class="ac">running</span> · 12m</span>\n  <span class="okc">VITE v7.1.2</span>  ready in 412 ms\n  <span class="okc">➜</span>  Local:   <span style="color:var(--tb)">http://localhost:5173/</span>\n<span class="ph">10:43:02</span> POST /api/orders <span class="okc">200</span> in 38ms</div>
    <div class="sw-block row g2" style="height:42px;padding:0 16px"><span class="okc">❯</span><span class="sw-cursor"></span><span class="grow"></span><span class="xs ph" style="font-family:'IBM Plex Sans',sans-serif">~/storefront · main</span></div></div>`,
  D: (ui) => `<div class="sw-fill"><div class="sw-fill" style="flex:1.25">${ui.file ? ui.file(ui, { w: 560 }) : ''}</div><div class="row" style="height:32px;flex:none;border-top:1px solid var(--b);background:var(--panel);--sw-under:var(--panel);padding:0 8px 0 14px;gap:14px;font-size:12px"><span class="row g15" style="color:var(--t)">${swIcon(swTerm)}npm run dev</span><span class="row g15 mu">${ic('terminal', 'sm')}zsh</span><span class="grow"></span>${swBtn('plus')}${swBtn('x')}</div><div class="sw-term" style="background:var(--ed);flex:1">${SW_DEV}</div></div>`,
};
const swTermSheet = (ui) => swCrop(`${ui.bar([swSub, swPay, swTerm], 2)}${ui.term(ui, {})}`, 700, 500);
TOPICS.push({
  id: 'term', section: 'What’s in the panel', title: 'A terminal', component: true, size: 'medium', rec: 'B',
  now: 'The bare grid against the panel’s edge, in the terminal’s own background, titled “zsh” or the folder. A terminal can also open in the drawer under the chat.',
  options: [
    { key: 'A', name: 'Only the terminal', from: 'Ghostty', desc: 'The panel’s own background and even margins. Its tab says what runs and whether it’s alive.', good: 'Nothing between you and the shell.', cost: 'Stopping a server means knowing ⌃C.', ui: { term: swTerms.A }, mock: swTermSheet },
    { key: 'B', name: 'A line about what runs', from: 'VS Code’s tasks; Claude Desktop’s background tasks', desc: 'While something runs, one line over the grid: the command, how long, the address it serves, Restart and Stop. At a bare prompt the line isn’t there.', good: 'Open the page or stop the server with one click.', cost: '34 px while something runs.', ui: { term: swTerms.B }, mock: swTermSheet },
    { key: 'C', name: 'Each command a block', from: 'Warp', desc: 'Every command with its output is its own block with its time and exit code. Click one to copy it or hand it to the agent.', good: 'Find where a command’s output starts. The one people love in Warp.', cost: 'The most work: needs a shell hook, and full-screen programs fall back to the plain grid.', ui: { term: swTerms.C }, mock: swTermSheet },
    { key: 'D', name: 'Under what you’re reading', from: 'VS Code, Zed', desc: 'Terminals aren’t tabs: they’re a drawer at the foot of the panel, under the file or subthread.', good: 'Code and its server in one look.', cost: 'Half the height each on a laptop.', ui: { term: swTerms.D }, mock: (ui) => swCrop(`${ui.bar([swSub, swPay], 1)}${swTerms.D(ui)}`, 700, 500) },
  ],
});
swDefaults = { bar: swBars.A, code: swTone('quiet'), file: swFiles.A, term: swTerms.B };
