// Topics 9 to 12: a file at the side, a file in full, opening one, and what the viewer shows.

const sfFileSide = (ui, body, over = '', h = 620) => frame(`<div class="col" style="width:100%;height:100%;position:relative">${ui.bar([sfPort, sfPay], 1, {})}${body}${over}</div>`, { w: 460, h });
TOPICS.push({
  id: 'file-side', section: 'Files', title: 'A file at the side', size: 'medium', rec: 'A',
  ask: 'About 45 characters wide on a laptop.',
  now: 'Plain black text, not wrapped, so most lines are cut off at the right. The toolbar has the path from the disk’s root, cut at its start, “Read-only” and Find. What the thread changed in the file isn’t shown.',
  nowImg: 'img/now-file-side.png',
  issues: ['No syntax colors, though the Panels round had them; I’ll add those whatever you pick.', 'Lines cut off at this width.'],
  options: [
    { key: 'A', name: 'Wrapped, with the changes marked', from: 'Zed’s editor with soft wrap and its git gutter',
      desc: 'Lines wrap at the side (not in Full), a bar in the gutter marks what this thread added or changed, and the path starts at the project. Select lines to add them to the prompt, as today.',
      good: 'Readable at 460 px, and you see what the agent did.', cost: 'Wrapped code takes more lines.',
      mock: (ui) => sfFileSide(ui, sfBody(sfPay)) },
    { key: 'B', name: 'File or Diff', from: 't3code’s file surface; GitHub’s file view',
      desc: 'As A, with a File | Diff switch: Diff shows the old lines in place. A file the thread changed opens in Diff at the first change.',
      good: 'Review one file without going to Changes.', cost: 'Does part of what Changes does.',
      mock: (ui) => sfFileSide(ui, `<div class="row" style="height:32px;flex:none;padding:0 10px;font-size:12px">${pnSeg(['File', 'Diff'], 1)}<span class="grow"></span><span class="ph">Change 1 of 3</span>${ibtn('chev-up')}${ibtn('chev-down')}</div>${sfBody(sfPay, { diff: true, to: 24 })}`) },
    { key: 'C', name: 'Not wrapped, but wider', from: 'Zed’s default',
      desc: 'Lines stay whole and scroll sideways. Opening a file widens the panel to 640 px while it’s selected.',
      good: 'Code looks as in an editor.', cost: 'The thread narrows each time you open a file.',
      mock: (ui) => frame(`<div class="col" style="width:100%;height:100%">${ui.bar([sfPort, sfPay], 1, {})}${sfBody(sfPay, { wrap: false })}</div>`, { w: 640, h: 620 }) },
  ],
});

const sfTreeCol = (extra = '') => `<div class="sf-list" style="width:250px">${extra}${pnTree({ search: 'field' })}</div>`;
const sfChanged = [['pay.ts', 'src/lib', 24, 0], ['page.tsx', 'src/app/checkout', 38, 3], ['PayButton.tsx', 'src/components', 92, 1], ['CartSummary.tsx', 'src/components', 86, 0], ['package.json', '', 26, 1]];
const sfChangedList = `<div class="sf-list" style="width:260px">${pnHeading('Changed here · 5')}${sfChanged.map(([n, d, p, m], i) => `<div class="sf-row ${i === 0 ? 'on' : ''}" style="align-items:center;height:28px;padding:0 8px;gap:6px">${pnFileIcon(n)}<span class="none" style="font-size:13px">${n}</span><span class="xs ph trunc grow">${d}</span><span class="xs okc">+${p}</span></div>`).join('')}<div style="border-top:1px solid var(--bv);margin-top:6px"></div>${pnTree({ search: 'field' })}</div>`;
const sfMain = (extra = '') => `<div class="col grow" style="min-width:0;position:relative">${sfBody(sfPay)}${extra}</div>`;
TOPICS.push({
  id: 'file-full', section: 'Files', title: 'Files in full', size: 'wide', rec: 'B',
  now: 'The same viewer, wider. The tree isn’t there: to open another file you leave full screen, open the details, then Files.',
  nowImg: 'img/now-file-full.png',
  options: [
    { key: 'A', name: 'The tree beside it', from: 'Zed; VS Code',
      desc: 'The project’s tree at the left with its search, the file at the right.', good: 'What everyone knows.', cost: 'No link to the work the thread is doing.',
      mock: (ui) => sfWin(sfSide() + sfFull(`${ui.bar([sfPay], 0, { full: true })}<div class="row grow" style="align-items:stretch;min-height:0">${sfTreeCol()}${sfMain()}</div>`)) },
    { key: 'B', name: 'What changed, then the tree', from: 'GitHub’s files changed; Zed’s git panel',
      desc: 'As A, with the files this thread changed listed above the tree, with their lines.', good: 'What you want to read is usually what the agent just wrote.', cost: 'The tree starts lower.',
      mock: (ui) => sfWin(sfSide() + sfFull(`${ui.bar([sfPay], 0, { full: true })}<div class="row grow" style="align-items:stretch;min-height:0">${sfChangedList}${sfMain()}</div>`)) },
    { key: 'C', name: 'With the thread’s composer', from: 'Cursor’s inline prompt; agentZ’s Add to Prompt',
      desc: 'As A, and the thread’s composer floats at the bottom. Select lines, type “make this a hook”, send, and watch the file change.', good: 'Ask about code without leaving it.', cost: 'Covers the last lines; the reply is back in the thread.',
      mock: (ui) => sfWin(sfSide() + sfFull(`${ui.bar([sfPay], 0, { full: true })}<div class="row grow" style="align-items:stretch;min-height:0">${sfTreeCol()}<div class="col grow" style="min-width:0;position:relative">${sfBody(sfPay, { sel: [15, 17] })}<div style="position:absolute;left:60px;right:60px;bottom:16px;box-shadow:0 12px 32px rgba(0,0,0,.5);border-radius:14px">${pnComposer(`<span class="chip" style="color:var(--ac)">${pnFileIcon('pay.ts')} pay.ts:15–17</span> <span style="color:var(--t)">retry this once before it throws</span>`)}</div></div></div>`)) },
    { key: 'D', name: 'Only the file', from: 'agentZ today', desc: 'No tree. Other files open with ⌘P.', good: 'All the room for code.', cost: 'Looking around is slow.',
      mock: (ui) => sfWin(sfSide() + sfFull(`${ui.bar([sfPay], 0, { full: true })}${sfMain()}`)) },
  ],
});

const sfPalette = (rows) => `<div class="sf-scrim" style="background:rgba(0,0,0,.35)"></div><div class="pop" style="left:50%;top:40px;transform:translateX(-50%);width:480px;z-index:22;padding:0;overflow:hidden"><div class="row g2" style="height:40px;padding:0 12px;border-bottom:1px solid var(--b);font-size:13px">${ic('search', 'sm mu')}pay</div>${rows}</div>`;
const sfPalRow = (icon, a, b, on = false) => `<div class="row g2" style="height:32px;padding:0 12px;font-size:13px;${on ? 'background:var(--sel)' : ''}">${icon}<span class="none">${a}</span><span class="ph sm trunc">${b}</span></div>`;
TOPICS.push({
  id: 'open', section: 'Files', title: 'Opening a file', size: 'medium', type: 'multi', rec: 'ABC',
  ask: 'Pick any.',
  now: 'Details, then Files at the bottom of its rows, then the tree or its search. Or a link in the conversation, or View File in Changes. ⌘P finds threads and workspaces but no files, and the panel’s + has no Files.',
  nowImg: 'img/now-details-card.png',
  options: [
    { key: 'A', name: '⌘P finds files too', from: 'Zed’s and VS Code’s file finder; agentZ’s Go To',
      desc: 'Go To lists the project’s files with the threads, ranked as @ ranks them. Enter opens at the usual size, ⌘Enter in the other.', good: 'Three keys to any file.', cost: 'Go To gets a third kind of result.',
      mock: () => sfCrop(sfPalette(`${pnHeading('Files')}${sfPalRow(pnFileIcon('pay.ts'), 'pay.ts', 'src/lib', true)}${sfPalRow(pnFileIcon('a.tsx'), 'PayButton.tsx', 'src/components')}${pnHeading('Threads')}${sfPalRow(glyph('claude', 'sm'), 'Checkout page with pay button', 'storefront')}`), 560, 260) },
    { key: 'B', name: 'Files in the panel’s +', from: 't3code’s add-surface menu',
      desc: 'The + lists Files first, with the ones the thread changed under it.', good: 'It’s where you look for “open something here”.', cost: 'A longer menu.',
      mock: (ui) => sfCrop(`${ui.bar([sfPort], 0, {})}${sfConversation({ item: sfPort, composer: false })}${pnMenu([{ label: 'Files…', kb: '⌘P', hl: true, icon: 'folder' }, { label: 'Changes', kb: '⌘D', icon: 'file-diff' }, { label: 'Terminal', kb: '⌘J', icon: 'terminal' }, { label: 'New Side Chat', icon: 'chat' }, '-', { lbl: 'Changed here' }, { label: 'pay.ts' }, { label: 'page.tsx' }], { left: 170, top: 34, w: 220 })}`, 480, 300) },
    { key: 'C', name: 'A link shows its lines on hover', from: 'Zed’s hover popover; GitHub’s code links',
      desc: 'Half a second over a file link in the conversation shows the lines around it, colored. A click opens the file there.', good: 'Most of the time that’s all you wanted.', cost: 'Reads the file on hover.',
      mock: () => sfCrop(`<div class="pn-md" style="padding:14px 16px"><p>It throws when the bank answers with an error, in <span style="color:var(--ac);text-decoration:underline">src/lib/pay.ts:15</span>.</p></div><div class="pop" style="left:60px;top:44px;width:470px;padding:0;overflow:hidden"><div class="row g2" style="height:28px;padding:0 10px;border-bottom:1px solid var(--bv);font-size:12px">${pnFileIcon('pay.ts')}<span class="ph">src/lib/</span>pay.ts<span class="grow"></span><span class="xs ph">Click to open</span></div>${sfCode({ from: 12, to: 19, sel: [15, 15] })}</div>`, 560, 260) },
    { key: 'D', name: 'Files as its own button in the header', from: 'VS Code’s explorer icon',
      desc: 'A folder button beside the panel’s and terminal’s in the thread’s header opens the tree in the panel.', good: 'Always in sight.', cost: 'A fourth button there.',
      mock: () => sfCrop(`<div class="pn-header">${mono('ST', 'g')}<span class="mu">storefront</span><span class="mu">/</span>Checkout page with pay button<span class="grow"></span><span class="ibtn on" style="color:var(--ac)">${ic('folder', 'sm')}</span>${ibtn('list')}${ibtn('panel-right')}${ibtn('panel-bottom')}</div><div class="row grow" style="align-items:stretch"><div class="grow"></div><div class="sf-list" style="border-left:1px solid var(--b)">${pnTree({ search: 'field' })}</div></div>`, 560, 260) },
  ],
});

const sfImage = `<div class="grow" style="display:grid;place-items:center;background:repeating-conic-gradient(#2b3038 0 25%, #30353e 0 50%) 0 0/18px 18px"><div style="width:190px;height:120px;border-radius:14px;background:linear-gradient(135deg,#74ade8,#b477cf);display:grid;place-items:center;font-size:26px;font-weight:600;color:#fff">Store</div></div>`;
const sfPng = { kind: 'file', title: 'logo.png', path: 'public/logo.png' }, sfCsv = { kind: 'file', title: 'orders.csv', path: 'data/orders.csv' };
TOPICS.push({
  id: 'shows', section: 'Files', title: 'What the viewer can show', size: 'medium', type: 'multi', rec: 'ABD',
  ask: 'Pick any. Code with its colors and Markdown’s preview are in every case.',
  now: 'Text and Markdown. Anything else says “This file isn’t text”, with Open in Default App. A file on another machine can’t even do that well.',
  options: [
    { key: 'A', name: 'Images', from: 'Zed’s image viewer; t3code’s attachment preview', desc: 'PNG, JPEG, GIF, WebP and SVG, fit to the panel, with their size. A click zooms to 100%; SVG also has its source.', good: 'Agents make and change images all the time.', cost: 'Small.',
      mock: (ui) => sfCrop(`${ui.bar([sfPng], 0, {})}${sfImage}<div class="row" style="height:26px;padding:0 10px;font-size:11px;color:var(--ph)">512 × 320 · 18 KB<span class="grow"></span>Fit</div>`, 460, 320) },
    { key: 'B', name: 'A wrap switch', from: 'Zed’s Toggle Soft Wrap', desc: 'A button, and Alt-Z, turns wrapping on or off for that kind of file, and it’s remembered.', good: 'Logs want one thing, code another.', cost: 'One more button.',
      mock: (ui) => sfCrop(`${ui.bar([sfPay], 0, {})}${sfBody(sfPay, { from: 8, to: 14 })}<span class="overlay-note" style="right:90px;top:78px">Wrap Lines  ⌥Z</span>`, 460, 260) },
    { key: 'C', name: 'CSV as a table', from: 't3code’s DelimitedTablePreview', desc: 'CSV and TSV open as a table with a fixed header; the eye shows the text.', good: 'Readable data.', cost: 'A table to build.',
      mock: (ui) => sfCrop(`${ui.bar([sfCsv], 0, {})}<div class="col" style="font-size:12px">${[['id', 'customer', 'total', 'status'], ['1042', 'Ada', '48.00', 'paid'], ['1043', 'Lin', '12.50', 'paid'], ['1044', 'Sam', '96.10', 'failed']].map((r, i) => `<div class="row" style="height:28px;border-bottom:1px solid var(--bv);${i ? '' : 'background:var(--panel);font-weight:500'}">${r.map((c) => `<span style="width:25%;padding:0 10px">${c}</span>`).join('')}</div>`).join('')}</div>`, 460, 220) },
    { key: 'D', name: 'It follows the agent’s edits', from: 'Zed’s Follow the Agent', desc: 'While the thread’s agent edits the open file, it reloads as each edit lands, scrolls there and flashes the new lines. Scrolling yourself stops it.', good: 'Watch it work.', cost: 'More reads while a turn runs; today it reloads when the turn ends.',
      mock: (ui) => sfCrop(`${ui.bar([sfPay], 0, {})}${sfBody(sfPay, { from: 6, to: 16, sel: [9, 13] })}<span class="overlay-note" style="right:14px;top:130px">Claude just wrote these</span>`, 460, 320) },
  ],
});
