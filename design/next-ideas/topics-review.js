// Reviewing and keeping what agents did: undoing a revert, the diff panel's review flow and
// its loading state, and a thread as Markdown.

const niDiffWin = ({ panel = niDiffPanel({ body: niDiffBody() }), extra = '' } = {}) => niWin({ thread: niThreadColumn({ header: niHeader(niThread('checkout')).replace('<span class="sm mu">storefront</span><span class="sm mu">/</span>', '<span class="sm mu">/</span>') }), panel, extra });
const niUndoToast = (label = 'Reverted the latest turn · 1 file') => niToast(`${ic('undo', 'sm mu')}<span>${label}</span><span class="btn sm ghost" style="color:var(--t)">Undo <kbd>⌘Z</kbd></span><span class="ibtn sm">${ic('x', 'xs')}</span>`, 'left:auto;right:150px;transform:none');
const niRevertedPanel = () => niDiffPanel({ head: niDiffHead({ count: '' }), body: '<div style="padding:40px 20px;text-align:center;color:var(--mu);font-size:13px">The latest turn changed no files.</div>' });

// 5. Undo a revert.
TOPICS.push({
  id: 'revert-undo', section: 'Reviewing', title: 'Taking back a revert',
  size: 'wide', rec: 'B',
  now: 'The diff panel’s Revert (<code>diff_panel/actions.rs</code>) asks “Revert the latest turn?” (or “Revert all changes?”) and then puts the files back through the server’s checkpoints (<code>RestoreCheckpoint</code>). If it was the wrong turn there’s no way back: the prompt is the only safety net. The sidebar already has t3code’s undo notice (“Archived 2 threads, Undo”, ⌘Z) for archive, snooze and unpin.',
  nowImg: 'img/now-revert.png',
  options: [
    {
      key: 'A', name: 'Ask, then offer Undo', from: 'Zed’s Agent Changes Rejected toast (undo_reject_toast.rs)',
      desc: 'The prompt stays. After a revert, the server keeps a checkpoint of the files as they were, and a toast at the bottom says “Reverted the latest turn · 1 file” with Undo and ×. It stays 10 seconds, longer while the pointer is on it; ⌘Z undoes while it shows.',
      good: 'Two safety nets.', cost: 'Asking and offering Undo is one more click than either alone.',
      mock: () => niDiffWin({ panel: niRevertedPanel(), extra: niUndoToast() }),
    },
    {
      key: 'B', name: 'Revert at once, then offer Undo', from: 'Zed’s Reject All, which doesn’t ask',
      desc: 'Revert acts at once, without the prompt, and the same toast as A offers Undo (⌘Z) for 10 seconds. Revert All too. The server keeps the pre-revert checkpoint until the thread’s next turn, and until then the panel’s Revert button turns into Undo Revert, so it works after the toast is gone too.',
      good: 'One click to revert, one to take it back: Zed’s way.', cost: 'A slip of the mouse reverts, though it’s undone as easily.',
      mock: () => niDiffWin({ panel: niRevertedPanel(), extra: niUndoToast() + '<span class="row g1 sm" style="position:absolute;right:62px;top:42px;padding:3px 8px;background:var(--panel);border:1px solid var(--b);border-radius:6px;box-shadow:0 6px 18px rgba(0,0,0,.4)">Undo Revert <kbd>⌘Z</kbd></span>' }),
    },
    {
      key: 'C', name: 'Undo in the Edit menu', from: 'macOS’s Edit › Undo',
      desc: 'The prompt stays; no toast. After a revert, Edit › Undo reads “Undo Revert Turn” (⌘Z) until the thread’s next turn starts.',
      good: 'Quiet; where Mac users look for undo.', cost: 'Easy to not know it’s there.',
      mock: () => frame(`<div class="row" style="height:26px;background:#1e2127;padding:0 14px;gap:18px;font-size:13px"><b></b><b>agentZ</b><span>File</span><span style="background:var(--ac);color:#1b1f26;padding:2px 8px;border-radius:4px">Edit</span><span>View</span><span>Window</span><span>Help</span></div>${niMenu([['', 'Undo Revert Turn', '⌘Z', { hl: true }], ['', 'Redo', '⇧⌘Z', { dis: true }], '-', ['', 'Cut', '⌘X'], ['', 'Copy', '⌘C'], ['', 'Paste', '⌘V'], ['', 'Select All', '⌘A']], 'left:124px;top:28px;min-width:240px')}`, { w: 560, h: 260 }),
    },
  ],
});

// 6. The review flow.
TOPICS.push({
  id: 'review-keys', section: 'Reviewing', title: 'Reviewing a diff from the keyboard',
  size: 'wide', rec: 'A',
  now: 'The diff panel has a Viewed box on each file and counts them in its header (“0/3 viewed”, <code>diff_panel/header.rs</code>), but marking one is a click, nothing collapses a viewed file, and no key moves between files. Zed’s review steps hunk by hunk (Keep ⌘Y, Reject ⌘⌥Z, next and previous hunk); t3code’s diff has no viewed state or file keys.',
  nowImg: 'img/now-diff.png',
  options: [
    {
      key: 'A', name: 'Viewed and next', from: 'Zed’s git panel Stage and Next (⌘Y), on agentZ’s Viewed boxes',
      desc: 'With the panel focused, ⌥↓ marks the file at the top Viewed, collapses it and brings the next unviewed one to the top; ⌥↑ goes back a file, ⇧⌥↓ moves on without marking. The current file’s header is highlighted, and the header’s count says what’s left with the key beside it.',
      good: 'Go through a turn’s files without the mouse; what’s done folds away.', cost: 'A key to learn; Viewed still means “I looked”, nothing more.',
      mock: () => niDiffWin({ panel: niDiffPanel({ head: niDiffHead({ count: '1/3 viewed', end: '<span class="xs" style="color:var(--ph)">⌥↓ next</span>' }), body: niDiffBody([{ viewed: true, collapsed: true }, { current: true }, {}]) }) }),
    },
    {
      key: 'B', name: 'Viewed as you scroll past', from: 'new',
      desc: 'A file counts as Viewed once all of it has been on screen and you scrolled past it; it stays open, its box ticked, the count goes up. Unticking puts it back. ⌥↓ / ⌥↑ jump between files as in A.',
      good: 'No extra key for the common case: reading top to bottom.', cost: 'Scrolling fast through a file marks it too.',
      mock: () => niDiffWin({ panel: niDiffPanel({ head: niDiffHead({ count: '2/3 viewed' }), body: niDiffBody([{ viewed: true }, { viewed: true }, { current: true }]) }) }),
    },
    {
      key: 'C', name: 'Keep or reject each hunk', from: 'Zed’s agent diff review (agent_diff.rs)',
      desc: 'Each hunk gets Reject and Keep, and ↑ ↓ to the previous and next hunk; the header has Reject All and Keep All. Rejecting a hunk puts that part of the file back; once every hunk is kept or rejected the file counts as viewed. Keys as Zed’s: Keep ⌘Y, Reject ⌘⌥Z, next hunk ⌘F8.',
      good: 'Partly reverting a turn becomes possible.', cost: 'The biggest build: per-hunk restore on the server.',
      mock: () => niDiffWin({ panel: niDiffPanel({ head: niDiffHead({ count: '1/3 viewed', end: `${puButton('Reject All')}${puButton('Keep All')}` }), body: niDiffBody([{ viewed: true, collapsed: true }, { current: true }, { collapsed: true }]).replace(/(<span style="white-space:pre;overflow:hidden">  return &lt;CheckoutLayout[^<]*<\/span><\/div>)/, `$1<div class="row g1" style="justify-content:flex-end;padding:4px 10px;font:12px 'IBM Plex Sans',sans-serif">${ic('arrow-up', 'xs mu')}${ic('arrow-down', 'xs mu')}<span class="btn sm">Reject <kbd>⌘⌥Z</kbd></span><span class="btn sm">Keep <kbd>⌘Y</kbd></span></div>`) }) }),
    },
  ],
});

// 7. Loading.
const niSkeletonPill = (width, height = 12) => `<span style="display:inline-block;width:${width};height:${height}px;border-radius:${height / 2}px;background:rgba(169,175,188,.15)"></span>`;
const niSkeletonHead = (width) => `<div class="row g2" style="height:32px;padding:0 10px 0 8px;border-top:1px solid rgba(70,75,87,.4)"><span style="width:20px;display:inline-grid;place-items:center">${niSkeletonPill('10px', 10)}</span>${niSkeletonPill('20px', 20).replace('border-radius:10px', 'border-radius:5px')}${niSkeletonPill(width)}<span class="grow"></span>${niSkeletonPill('20px')}${niSkeletonPill('20px')}</div>`;
const niSkeletonCode = () => `<div style="padding:8px 14px"><div class="row" style="justify-content:center;gap:8px;margin:4px 0 10px"><span style="flex:1;height:1px;background:rgba(70,75,87,.5)"></span>${niSkeletonPill('96px', 10)}<span style="flex:1;height:1px;background:rgba(70,75,87,.5)"></span></div>${['72%', '58%', '84%', '40%', '66%', '30%'].map((width) => `<div class="row g3" style="margin:8px 0">${niSkeletonPill('18px', 10)}${niSkeletonPill(width, 10)}</div>`).join('')}</div>`;
const niLoadingPanel = (body) => niDiffPanel({ head: niDiffHead({ count: '' }), body }).replace(/<div class="row" style="height:28px;padding:0 10px;font-size:12px">.*?4 turns<\/span><\/div>/, '<div style="height:28px"></div>');
TOPICS.push({
  id: 'diff-loading', section: 'Reviewing', title: 'While the diff loads',
  size: 'medium', rec: 'A',
  now: 'Before its first load the diff panel says “Loading…” in plain text (<code>diff_panel.rs</code>). Loads are short on this Mac, longer on an SSH machine or after a big turn. While an agent starts, agentZ already pulses its “Loading…” label (Zed’s pulsating label). The image is the panel once loaded.',
  nowImg: 'img/now-diff.png',
  options: [
    {
      key: 'A', name: 'File header skeletons', from: 't3code’s DiffFileLoadingBoundary',
      desc: 'Up to four placeholder file headers where the files will be: a dot, an icon square, a name bar of varying width and two count pills, each 32 px with a faint rule, pulsing slowly (2.4 s, in steps).',
      good: 'The panel looks like itself at once; nothing jumps when files arrive.', cost: 'A small new component.',
      mock: () => frame(niLoadingPanel(['46%', '60%', '38%', '52%'].map(niSkeletonHead).join('')), { w: 520, h: 300, style: 'display:flex' }),
    },
    {
      key: 'B', name: 'A pulsing Loading…', from: 'Zed’s pulsating label, as agentZ’s agent loading',
      desc: 'The same “Loading…”, centred and pulsing between 30% and 70% opacity every 2 s, as an agent’s start already does.',
      good: 'One line of code; matches what agentZ does elsewhere.', cost: 'Still a blank panel until files arrive.',
      mock: () => frame(niLoadingPanel('<div style="padding:90px 0;text-align:center;color:var(--mu);opacity:.55">Loading…</div>'), { w: 520, h: 300, style: 'display:flex' }),
    },
    {
      key: 'C', name: 'A whole file’s skeleton', from: 't3code’s DiffPanelShell',
      desc: 'A, with the first file open: a hunk separator and code-line bars under its header, then the other headers.',
      good: 'Reads most like the diff to come.', cost: 'The skeleton’s lines rarely match the real file’s.',
      mock: () => frame(niLoadingPanel(niSkeletonHead('46%') + niSkeletonCode() + niSkeletonHead('60%') + niSkeletonHead('38%')), { w: 520, h: 380, style: 'display:flex' }),
    },
  ],
});

// 8. A thread as Markdown.
const NI_MARKDOWN = `# Checkout page with pay button

## User

Add a checkout page with a pay button

## Assistant

&lt;thinking&gt;
The user wants a checkout page. I'll look at the cart first.
&lt;/thinking&gt;

**Tool Call: Read src/app/cart/page.tsx**
Status: Completed

**Tool Call: Edit src/app/checkout/page.tsx**
Status: Completed

## Checkout page

The page builds. I split the work into:
- a **cart summary** component
…`;
const niEditor = (text, { w = 430, h = 470, title = 'Checkout page with pay button.md' } = {}) => `<div class="col" style="width:${w}px;height:${h}px;background:#282c33;border:1px solid var(--b);border-radius:10px;box-shadow:0 18px 48px rgba(0,0,0,.45);overflow:hidden"><div class="row g2" style="height:30px;flex:none;background:var(--title);padding:0 10px;font-size:12px;border-bottom:1px solid var(--b)">${lights()}<span class="grow" style="text-align:center;color:var(--mu)">${title}</span></div><pre style="margin:0;padding:10px 14px;font:12px/18px 'IBM Plex Mono',Menlo,monospace;color:var(--t);white-space:pre-wrap">${text.replace(/^(#+ .*)$/gm, '<span style="color:#74ade8">$1</span>').replace(/(\*\*Tool Call:.*\*\*)/g, '<span style="color:#dfc184">$1</span>')}</pre></div>`;
const niTitleMenu = (rows) => niMenu(rows, 'left:450px;top:36px;min-width:220px');
TOPICS.push({
  id: 'markdown', section: 'Reviewing', title: 'A thread as Markdown',
  size: 'wide', rec: 'A',
  now: 'A thread can’t leave agentZ as text: each message and reply has a Copy button, but there’s no copy or export of the whole thread, and the conversation is a virtualized list, so selecting all of it doesn’t work either. The thread’s title menu has Pin, Rename, Archive and Delete…; the server keeps every transcript (<code>transcripts/&lt;id&gt;.json</code>).',
  nowImg: 'img/now-thread.png',
  options: [
    {
      key: 'A', name: 'Copy as Markdown, Open as Markdown', from: 'Zed’s Open Thread as Markdown',
      desc: 'The title menu (and a card’s) gets Copy as Markdown and Open as Markdown. Both write Zed’s format: “## User” and “## Assistant” sections, thinking in &lt;thinking&gt;, each tool call as “**Tool Call: …**” with its status, a command’s output in a code block. Open writes it to a file named after the thread and opens it in your editor (the panel’s Open in Zed choice).',
      good: 'Share or file what an agent did, or hand it to another agent, in two clicks.', cost: 'Long threads make long files; tool output is included in full.',
      mock: () => niWin({ extra: niTitleMenu([['pin', 'Pin'], ['pencil', 'Rename'], ['archive', 'Archive'], '-', ['copy', 'Copy as Markdown', '', { hl: true }], ['file-text', 'Open as Markdown'], '-', ['trash', 'Delete…', '', { danger: true }]]) + `<div style="position:absolute;right:24px;top:120px">${niEditor(NI_MARKDOWN, { h: 440, w: 400 })}</div>` }),
    },
    {
      key: 'B', name: 'Export with choices', from: 'macOS’s Export panel (Pages, Notes)',
      desc: 'One entry, Export as Markdown…, opens a small sheet: include thinking, tool calls (as one line each, or with their output), and the time of each message; then Copy or Save….',
      good: 'Short exports when you only want the conversation.', cost: 'A sheet for what is usually one click.',
      mock: () => niWin({ extra: `${puDim(0.45)}<div style="position:absolute;left:360px;top:180px;width:420px;background:var(--panel);border:1px solid var(--b);border-radius:10px;box-shadow:0 24px 64px rgba(0,0,0,.55)"><div style="padding:16px 18px"><div style="font-size:15px">Export “Checkout page with pay button”</div><div class="sm" style="color:var(--mu);margin-top:4px">As Markdown, 4 turns.</div>${puCheck(true, 'The conversation')}${puCheck(false, 'Thinking')}${puCheck(true, 'Tool calls')}<div class="row g2" style="margin:6px 0 0 24px">${puDrop('One line each')}</div>${puCheck(false, 'When each message was sent')}</div><div class="row g2" style="justify-content:flex-end;padding:10px 14px;border-top:1px solid var(--b)">${puGhost('Cancel')}${puButton('Copy')}<span class="btn sm primary">Save…</span></div></div>` }),
    },
    {
      key: 'C', name: 'Publish as a document', from: 'agentZ’s documents (agentz_document_publish)',
      desc: 'Publish as Document makes the thread an agentZ document: it opens in the browser, rendered, with a link that works on your other machines and a Download (.md) button.',
      good: 'Readable at once; a link to send instead of a file.', cost: 'A page in the browser for what is often a paste.',
      mock: () => frame(`<div class="row g2" style="height:34px;background:#1e2127;padding:0 12px;font-size:12px">${lights()}<span class="grow" style="margin:0 60px;height:22px;border-radius:6px;background:#2c313a;color:var(--mu);display:flex;align-items:center;padding:0 10px">127.0.0.1:7357 › artifacts › Checkout page with pay button</span></div><div style="padding:22px 40px;background:#fafafa;color:#222;height:100%;font:14px/1.55 'IBM Plex Sans',sans-serif"><div class="row" style="color:#777;font-size:12px">Document · v1 · from storefront<span class="grow"></span><span style="border:1px solid #ccc;border-radius:6px;padding:2px 8px">Download .md</span></div><h2 style="margin:10px 0 6px">Checkout page with pay button</h2><div style="color:#777;font-size:12px;margin-bottom:6px">User</div><p style="margin:0 0 10px">Add a checkout page with a pay button</p><div style="color:#777;font-size:12px;margin-bottom:6px">Assistant</div><p style="margin:0 0 6px"><code>Read src/app/cart/page.tsx</code> · <code>Edit src/app/checkout/page.tsx</code></p><p style="margin:0">The page builds. I split the work into a <b>cart summary</b> component, the <code>POST /api/orders</code> route and the pay button.</p></div>`, { w: 700, h: 400 }),
    },
  ],
});
