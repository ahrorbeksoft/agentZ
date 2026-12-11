// Polish: motion (rows that move by themselves, opening and closing, long errors), code
// blocks' colors, and the thread panel at large text sizes.

// Two sidebars, before and after a change the user didn't make.
const niBeforeAfter = (before, after, label) => frame(`<div class="row" style="height:100%;align-items:stretch;gap:0">${niSidebar(before, { foot: '' })}<div class="col" style="width:120px;align-items:center;justify-content:center;gap:8px;color:var(--mu);font-size:12px;text-align:center;padding:0 8px">${ic('arrow', 'lg')}<span>“Draft the release notes” starts working</span><span style="color:var(--ac)">${label}</span></div>${niSidebar(after, { foot: '' })}</div>`, { w: 700, h: 600 });

// 9. Cards that move by themselves.
TOPICS.push({
  id: 'row-motion', section: 'Motion', title: 'Cards that move by themselves',
  size: 'medium', rec: 'A',
  now: 'Cards slide aside while you drag one (<code>slide_drag.rs</code>), but when a thread starts working and moves up, a new thread appears, or one is archived, the list redraws in place at once. The image is the sidebar; a still can’t show the jump.',
  nowImg: 'img/now-sidebar.png',
  options: [
    {
      key: 'A', name: 'Cards slide to their new place', from: 't3code’s sidebar motion (Sidebar.motion.ts)',
      desc: 'A card that moves slides from where it was to where it lands; a new card fades in from 40 px above; an archived one fades out where it was, and the cards under it close the gap. All 150 ms, ease-out. Under Reduce Motion nothing moves. The drawing: “Draft the release notes” starts working and slides to the top as the others shift down.',
      good: 'You can follow a thread with your eyes as the list changes.', cost: 'A list animation in GPUI, built on what dragging already does.',
      mock: () => niBeforeAfter(niCards({}, { only: ['profile', 'keys', 'runner', 'checkout'] }) + niCard(niThread('notes'), { style: 'box-shadow:0 0 0 1px var(--ac)' }) + niCards({}, { only: ['limiter'] }), niCard({ ...niThread('notes'), state: 'working' }, { style: 'box-shadow:0 0 0 1px var(--ac)' }) + niCards({}, { only: ['profile', 'keys', 'runner', 'checkout', 'limiter'] }), 'slides up · the rest slide down · 150 ms'),
    },
    {
      key: 'B', name: 'Cards land at once, then flash', from: 'Linear’s highlight of updated rows',
      desc: 'Cards still jump to their new place, but one that moved by itself, or is new, flashes a faint accent tint that fades over a second.',
      good: 'Shows what changed without motion.', cost: 'You still have to find where the card went.',
      mock: () => niBeforeAfter(niCards({}, { only: ['profile', 'keys', 'runner', 'checkout', 'notes', 'limiter'] }), niCard({ ...niThread('notes'), state: 'working' }, { style: 'background:rgba(116,173,232,.22)' }) + niCards({}, { only: ['profile', 'keys', 'runner', 'checkout', 'limiter'] }), 'jumps · its tint fades over 1 s'),
    },
  ],
});

// 10. Opening and closing.
const niWorkGroup = ({ open = true, clip = false } = {}) => `<div class="row g1" style="height:28px;color:var(--mu);font-size:13px">Worked for 1m 12s${ic(open ? 'chev-down' : 'chev-right', 'xs')}</div>${open ? `<div style="position:relative;overflow:hidden;${clip ? 'height:66px;' : ''}">${puTool('file', 'Read src/app/cart/page.tsx')}${puTool('pencil', 'Edit src/app/checkout/page.tsx <span class="okc">+3</span> <span class="delc">−1</span>')}${puTool('terminal', 'npm run build')}${puTool('pencil', 'Edit src/lib/orders.ts <span class="okc">+6</span> <span class="delc">−1</span>')}${clip ? '<div style="position:absolute;left:0;right:0;bottom:0;height:18px;background:linear-gradient(transparent,var(--ed))"></div>' : ''}</div>` : ''}<div style="height:1px;background:var(--b);margin:6px 0 10px"></div>`;
const niMotionScene = (inner, label) => frame(`<div style="padding:16px 22px">${niAsk('Add a checkout page with a pay button')}${inner}${puPara('<b>Checkout page</b><br>The page builds. I split the work into a cart summary, the orders route and the pay button.')}</div>${note(label, 'right:24px;top:110px')}`, { w: 560, h: 380 });
TOPICS.push({
  id: 'expand-motion', section: 'Motion', title: 'Opening and closing',
  size: 'medium', rec: 'A',
  now: 'Work groups (“Worked for 1m 12s”), tool calls’ details, the queue, permission cards and folded messages open and close at once: what’s below jumps by the whole height. GPUI has no layout animation of its own.',
  nowImg: 'img/now-code.png',
  options: [
    {
      key: 'A', name: 'Height animates, everywhere', from: 't3code’s AnimatedHeight',
      desc: 'Everything that opens or closes grows or shrinks to its new height in 200 ms, ease-out, clipped while it moves, so the reply under it slides instead of jumping. Under Reduce Motion it snaps as today.',
      good: 'The conversation never jumps under you.', cost: 'The broadest build: a height animation every expanding part uses.',
      mock: () => niMotionScene(niWorkGroup({ open: true, clip: true }), 'opening · 200 ms, ease-out'),
    },
    {
      key: 'B', name: 'Only the big ones', from: 't3code’s AnimatedHeight, for work groups and tool output',
      desc: 'As A for work groups and a tool call’s output, which can be hundreds of pixels; one-line rows (the queue, folded messages) keep snapping.',
      good: 'Most of the effect for less work.', cost: 'Two behaviours to remember.',
      mock: () => niMotionScene(niWorkGroup({ open: true, clip: true }), 'work groups and output animate; one-liners snap'),
    },
    {
      key: 'C', name: 'Fade in after it opens', from: 'macOS’s outline disclosure',
      desc: 'The height still snaps open, then the new content fades in over 150 ms; closing snaps.',
      good: 'Cheap; softens the jump.', cost: 'What’s below still jumps.',
      mock: () => niMotionScene(niWorkGroup({ open: true }).replace('<div style="position:relative;overflow:hidden;">', '<div style="position:relative;overflow:hidden;opacity:.45">'), 'content fades in, 150 ms'),
    },
  ],
});

// 11. Long errors.
const NI_ERROR_FULL = 'API Error: 529 {"type":"error","error":{"type":"overloaded_error","message":"Overloaded"},"request_id":"req_011CX4qJ7v2bNfQ8sTzK1mPa"}<br>&nbsp;&nbsp;at APIClient.makeStatusError (node_modules/@anthropic-ai/sdk/core.js:312:21)<br>&nbsp;&nbsp;at APIClient.makeRequest (node_modules/@anthropic-ai/sdk/core.js:376:24)<br>&nbsp;&nbsp;at process.processTicksAndRejections (node:internal/process/task_queues:95:5)';
const niErrorCallout = (body, { title = 'The agent stopped with an error', after = '' } = {}) => `<div style="border:1px solid rgba(208,114,119,.35);border-radius:8px;background:rgba(208,114,119,.10);padding:10px 12px"><div class="row g2" style="font-size:13.5px"><span style="color:var(--del);display:inline-flex">${ic('x-circle', 'sm')}</span><span class="grow">${title}</span>${ic('copy', 'sm mu')}${ic('x', 'sm mu')}</div><div style="margin:6px 0 0 22px;font-size:13px;line-height:19px;color:var(--t)">${body}</div>${after}</div>`;
const niErrorScene = (callout) => frame(`<div class="col" style="height:100%"><div style="padding:16px 22px" class="grow">${niAsk('Draft the release notes')}${puPara('Let me')}${niFooter('16:06')}</div><div style="padding:0 18px 10px">${callout}</div><div style="padding:0 18px 14px">${niComposer()}</div></div>`, { w: 600, h: 470 });
TOPICS.push({
  id: 'long-errors', section: 'Motion', title: 'Long errors',
  size: 'medium', rec: 'A',
  now: 'An error is shown whole in its callout (<code>agent_view/notices.rs</code>), in a box that scrolls past about six lines, as Zed’s does. Agents’ errors are often a JSON payload and a stack trace, so the callout pushes the conversation up and the message that matters (“Overloaded”) is in the middle of the JSON. The image is the mock agent’s overloaded error.',
  nowImg: 'img/now-error.png',
  options: [
    {
      key: 'A', name: 'Three lines, then Show full error', from: 't3code’s error banner (ExpandableText, ThreadErrorBanner)',
      desc: 'A JSON error is shown by its message (“Overloaded · 529”). Text longer than three lines, or with line breaks, is cut at three with “Show full error” under it, which opens the rest (“Show less” closes it). Copy still copies all of it.',
      good: 'The cause in one line; the trace a click away.', cost: 'Reading the trace takes a click.',
      mock: () => niErrorScene(niErrorCallout('API Error: Overloaded (529)<br><span style="color:var(--mu)">req_011CX4qJ7v2bNfQ8sTzK1mPa</span><br><span style="color:var(--mu)">at APIClient.makeStatusError (node_modules/@anthropic-ai/sdk/core.js…</span>', { after: '<div class="sm" style="margin:6px 0 0 22px;color:var(--mu)">Show full error</div>' })),
    },
    {
      key: 'B', name: 'The scroll box, with the message first', from: 'Zed’s error callout (max height, scrolling)',
      desc: 'As today, a box that scrolls past six lines, but a JSON error’s message comes first, on its own line, and the payload and trace follow in a smaller monospace font.',
      good: 'Everything still in place; the cause on top.', cost: 'The callout stays tall.',
      mock: () => niErrorScene(niErrorCallout(`<b style="font-weight:500">Overloaded (529)</b><div style="margin-top:4px;max-height:96px;overflow:hidden;font:11.5px/17px 'IBM Plex Mono',Menlo,monospace;color:var(--mu)">${NI_ERROR_FULL}</div>`)),
    },
    {
      key: 'C', name: 'One line, details folded', from: 'macOS alerts’ Show Details',
      desc: 'Only the message (“Overloaded (529)”) and a Details ▸ disclosure; opening it shows the whole text in monospace, scrolling as today’s box does.',
      good: 'The shortest callout.', cost: 'A multi-line error that isn’t JSON loses its second line.',
      mock: () => niErrorScene(niErrorCallout(`API Error: Overloaded (529) <span class="row g1 sm" style="display:inline-flex;color:var(--mu);margin-left:6px">Details${ic('chev-right', 'xs')}</span>`)),
    },
  ],
});

// 12. Code blocks' colors.
const NI_SYNTAX = { kw: '#b477cf', fn: '#73ade9', str: '#a1c281', type: '#6eb4bf', tag: '#d07277', attr: '#74ade8', punct: '#b2b9c6', var: '#dce0e5' };
const niTok = (kind, text) => `<span style="color:${NI_SYNTAX[kind]}">${text}</span>`;
const NI_CODE_PLAIN = 'export default function Checkout() {\n  const cart = useCart()\n  return &lt;CheckoutLayout cart={cart} /&gt;\n}';
const NI_CODE_COLORED = `${niTok('kw', 'export default function')} ${niTok('fn', 'Checkout')}${niTok('punct', '() {')}\n  ${niTok('kw', 'const')} cart ${niTok('punct', '=')} ${niTok('fn', 'useCart')}${niTok('punct', '()')}\n  ${niTok('kw', 'return')} ${niTok('punct', '&lt;')}${niTok('type', 'CheckoutLayout')} ${niTok('attr', 'cart')}${niTok('punct', '={')}cart${niTok('punct', '} /&gt;')}\n${niTok('punct', '}')}`;
const niCodeBlock = (code, { head = '', hover = '' } = {}) => `<div style="position:relative;border:1px solid var(--bv);border-radius:6px;background:var(--ed);margin:8px 0 12px">${head}<pre style="margin:0;padding:8px 10px;font:13px/20px 'IBM Plex Mono',Menlo,monospace;color:var(--t);white-space:pre">${code}</pre>${hover}</div>`;
const niReplyScene = (block) => frame(`<div style="padding:16px 22px">${niAsk('Add a checkout page with a pay button')}<div style="font-size:17px;font-weight:600;margin:4px 0 8px">Checkout page</div>${puPara('The page builds. I split the work into a <b>cart summary</b> component, the <code>POST /api/orders</code> route and the pay button.')}${block}${puPara('Next I’ll wire the pay button and add end-to-end tests.')}</div>`, { w: 620, h: 380 });
TOPICS.push({
  id: 'code-colors', section: 'Replies', title: 'Colors in code blocks',
  size: 'medium', rec: 'A',
  now: 'Code in replies is monochrome. The markdown renderer copied from Zed keeps its highlighting paths, but its language registry is a stub (<code>crates/markdown/src/language.rs</code>), so nothing colors the code. Zed highlights with tree-sitter and the theme’s syntax colors; t3code with Shiki. The copy button on code blocks is already Zed’s.',
  nowImg: 'img/now-code.png',
  options: [
    {
      key: 'A', name: 'Colors, as Zed draws code blocks', from: 'Zed’s agent panel code blocks',
      desc: 'The fence’s language (tsx, rust, sh…) picks a highlighter and the theme’s syntax colors paint it; no header. Copy and Wrap appear at the top right on hover, as now. Unknown or missing languages stay plain.',
      good: 'Code reads like in your editor; nothing else changes.', cost: 'A highlighter and grammars to bundle (tree-sitter, as Zed, or syntect); the app grows.',
      mock: () => niReplyScene(niCodeBlock(NI_CODE_COLORED, { hover: `<span class="row g1" style="position:absolute;right:4px;top:4px;background:var(--ed)"><span class="ibtn sm">${ic('wrap', 'xs')}</span><span class="ibtn sm">${ic('copy', 'xs')}</span></span>` })),
    },
    {
      key: 'B', name: 'Colors and a header', from: 't3code’s MarkdownCodeBlock',
      desc: 'As A, with a header row: a file icon and the language (or the fence’s title, such as a path) at the left in small monospace; Wrap and Copy at the right, always shown, and Run in Terminal for shell code.',
      good: 'You see the language or file; shell code runs in a click.', cost: 'Every block is a row taller.',
      mock: () => niReplyScene(niCodeBlock(NI_CODE_COLORED, { head: `<div class="row g2" style="height:26px;padding:0 6px 0 10px;font:11px 'IBM Plex Mono',Menlo,monospace;color:var(--mu)">${ic('file', 'xs')}tsx<span class="grow"></span><span class="ibtn sm">${ic('wrap', 'xs')}</span><span class="ibtn sm">${ic('copy', 'xs')}</span></div>` })),
    },
  ],
});

// 13. The thread panel at large text.
const niBigPanel = ({ w, values, nameEnd = '⌘⇧O', size = 22, rowH = 44, labelW = 88, valueW }) => `<div class="col" style="width:${w}px;height:640px;background:var(--panel);border-left:1px solid var(--b)">${niPanelRow('laptop', 'This Mac', ic('folder', 'sm mu'), { size, h: rowH })}${niPanelRow('external', 'Open in Zed', `<span style="color:var(--ph);font-size:${size - 4}px">${nameEnd}</span>${ic('chev-down', 'xs mu')}`, { size, h: rowH })}<div style="height:1px;background:var(--b);margin:6px 0"></div>${niPanelRow('branch', 'main', ic('chev-down', 'xs mu'), { size, h: rowH })}${niPanelRow('git-merge', 'Commit', ic('chev-down', 'xs mu'), { size, h: rowH })}${niPanelRow('diff', 'Changes vs main', `<span><span class="okc">+14</span> <span class="delc">−2</span></span>`, { size, h: rowH })}<div class="grow"></div><div style="border-top:1px solid var(--b);padding:6px 0">${niMeter('Context', 46, values[0], { color: 'var(--ac)', size, rowH, labelW, valueW })}</div><div style="border-top:1px solid var(--b);padding:6px 0 8px">${niMeter('CPU', 11, values[1], { size, rowH, labelW, valueW })}${niMeter('Memory', 87, values[2], { size, rowH, labelW, valueW })}${niMeter('Disk', 83, values[3], { size, rowH, labelW, valueW })}</div></div>`;
const niBigScene = (panel, label) => frame(`<div class="row" style="height:100%;align-items:stretch"><div class="grow" style="padding:20px 26px;font-size:22px;line-height:32px;color:var(--t)">Done: write src/lib/orders.ts<div style="color:var(--ph);font-size:18px;margin-top:6px">16:07 · Sonnet · Medium</div></div>${panel}</div>${note(label, 'left:20px;bottom:16px')}`, { w: 900, h: 640 });
const NI_FULL_VALUES = ['91k / 200k', '11%', '6.92 GB / 8.00 GB', '191 GB / 228 GB'];
const NI_SHORT_VALUES = ['91k/200k', '11%', '6.9/8 GB', '191/228 GB'];
TOPICS.push({
  id: 'panel-width', section: 'Thread panel', title: 'The thread panel at large text sizes',
  size: 'wide', rec: 'C',
  now: 'The thread panel is 280 px at the default text size, and since its foot’s rows are sized in rems it widens with the text so values like “7.53 GB / 8.00 GB” fit: 17.5 rem, 480 px at text size 24 (<code>thread_inspector.rs</code>). At 24 it then needs a 1,040 px thread view to sit beside the conversation, or it floats over it. The image is the panel at text size 24, beside the thread with the sidebar hidden; at 14 it’s the 280 px panel of the other topics’ images.',
  nowImg: 'img/now-panel-24.png',
  options: [
    {
      key: 'A', name: 'It grows with the text', from: 'today’s',
      desc: 'As now: 17.5 rem, so 280 px at 14 and 480 px at 24, every value in full.',
      good: 'Nothing is cut or shortened.', cost: 'At large sizes it takes a third of the window or floats.',
      mock: () => niBigScene(niBigPanel({ w: 480, values: NI_FULL_VALUES, labelW: 100, valueW: 200 }), 'text size 24 · 480 px'),
    },
    {
      key: 'B', name: '280 px, shorter values', from: 'Zed’s fixed-width panels',
      desc: 'Always 280 px. The foot’s values drop their spaces and repeated units (“6.9/8 GB”, “191/228 GB”, “91k/200k”) at every size, and the bars take what’s left, down to a stub. Long names such as a branch truncate, and Open in Zed drops its key.',
      good: 'The conversation keeps its width at every size.', cost: 'Values read terser at the default size too; at 24 the bars are stubs.',
      mock: () => niBigScene(niBigPanel({ w: 280, values: NI_SHORT_VALUES, nameEnd: '', labelW: 84, valueW: 104 }), 'text size 24 · 280 px'),
    },
    {
      key: 'C', name: 'Grows to 360 px, then shortens', from: 't3code’s rem-sized panel, capped',
      desc: 'It grows with the text up to 360 px (text size 18), and stays there. Past that the values shorten as B’s do and names truncate; up to 18 nothing changes from today.',
      good: 'Today’s look at usual sizes; never more than 360 px.', cost: 'Two rules where there was one.',
      mock: () => niBigScene(niBigPanel({ w: 360, values: NI_SHORT_VALUES, labelW: 88, valueW: 112 }), 'text size 24 · 360 px'),
    },
  ],
});
