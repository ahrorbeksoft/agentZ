// Hovering a window row, the popover a click opens, and the rows past a reset or while a
// Refresh is on its way.

// The panel on the right of a conversation, its Weekly row hovered. At h 420 the usage rows
// sit at 239 (Session), 267 (Weekly) and 295 (Fable); the panel starts at x 360.
const u2HoverPanel = (rows) => u2Panel(`${u2HeadingNow(U2D.claude)}${rows}`, { h: 420 });
const u2Cursor = (x, y) => `<svg style="position:absolute;left:${x}px;top:${y}px;z-index:40" width="14" height="20" viewBox="0 0 14 20"><path d="M1 1v15l4-4 3 7 2-1-3-7h6z" fill="#fff" stroke="#000" stroke-width="1"/></svg>`;
const u2Weekly = U2D.claude.windows[1];
const u2HoverLines = ['Weekly: 28% left', 'Runs out in 1d 12h · ~31% over the limit at reset', 'Resets Mon 10:00 · in 3d 4h'];

TOPICS.push({
  id: 'hover', section: 'Usage section', title: 'Hovering a row',
  size: 'wide', rec: 'A',
  now: 'The row lights (a Subtle button’s hover) and GPUI’s tooltip follows the pointer, so it covers the rows under it: “Weekly: 28% left”, then muted the pace when it’s off course with OpenUsage’s projection (“Runs out in 1d 12h · ~31% over the limit at reset”), and “Resets Mon 10:00 · in 3d 4h”. Mocked from <code>window_tooltip</code>.',
  nowImg: 'img/now-hover.png',
  issues: [
    'The tooltip sits on the rows below and the Machine load, hiding what you might compare it with.',
    'Nothing says what the tick is, nor that a click opens every window.',
  ],
  options: [
    { key: 'A', name: 'A tooltip beside the panel', from: 't3code UsageRow (TooltipPopup side="left", sideOffset 16)',
      desc: 'Anchored to the row at the panel’s left edge, vertically centered on it (as the sidebar’s details card is anchored, since GPUI’s tooltips follow the pointer). Its lines as t3code’s: “Weekly: 28% left”; “Ahead of pace · 45% of the window left” (which says what the tick is); the runs-out line in amber; the reset; and “Click for every window” muted.',
      good: 'Covers only the conversation; the rows and Machine load stay readable; it explains the tick.',
      cost: 'A custom anchored element instead of GPUI’s tooltip.',
      mock: () => u2Beside(u2HoverPanel(u2RowsTidy(U2D.claude.windows, { hover: 1, labels: (w) => w.label.replace('Weekly · ', '') })), `${u2Cursor(500, 276)}${u2Tooltip(['Weekly: 28% left', 'Ahead of pace · 45% of the window left', `<span style="color:${U2C.warn}">Runs out in 1d 12h · ~31% over the limit at reset</span>`, 'Resets in 3d 4h · Mon 10:00', '<span style="color:var(--ph)">Click for every window</span>'], 'right:296px;top:236px')}`) },
    { key: 'B', name: 'A details card', from: 'agentZ sidebar details popover (t3code’s thread details card)',
      desc: 'Half a second’s hover shows a small card beside the panel, as the sidebar’s details card: the window’s name, “28% left” large in its tier’s color, the bar again at 6 px with the tick labeled “even pace”, then the runs-out line and the reset.',
      good: 'The richest view of one window without a click.',
      cost: 'Close to what the click’s popover shows; two surfaces for one thing.',
      mock: () => u2Beside(u2HoverPanel(u2RowsTidy(U2D.claude.windows, { hover: 1, labels: (w) => w.label.replace('Weekly · ', '') })), `${u2Cursor(500, 276)}<div style="position:absolute;z-index:30;right:296px;top:200px;width:240px;background:var(--panel);border:1px solid var(--b);border-radius:10px;box-shadow:0 10px 28px rgba(0,0,0,.45);padding:10px 12px"><div style="font-size:12px;color:var(--mu)">Weekly · Claude Agent</div><div style="font-size:20px;font-weight:600;color:${U2C.warn};margin:2px 0 8px">28% left</div>${u2Bar({ left: 28, h: 6, fill: U2C.warn, track: U2C.track, tick: 45, tickKind: 'ou' })}<div style="position:relative;height:14px;font-size:10px;color:var(--ph)"><span style="position:absolute;left:calc(45% - 22px);top:2px">even pace</span></div><div style="font-size:11px;color:${U2C.warn};margin-top:4px">Runs out in 1d 12h · ~31% over at reset</div><div style="font-size:11px;color:var(--mu)">Resets in 3d 4h · Mon 10:00</div></div>`) },
    { key: 'C', name: 'The value turns into the reset', from: 'OpenUsage reset lane (its countdown shown in place)',
      desc: 'Hovering a row swaps its value for when it resets (“↻ 3d 4h”, muted) and, when it’s off pace, its label for the runs-out time in amber (“out 1d 12h”). No tooltip; the full lines are in the popover.',
      good: 'Nothing covers anything; the answer is where you’re looking.',
      cost: 'Short forms only; the value column widens on hover, and the bars move.',
      mock: () => u2Beside(u2HoverPanel(u2Grid(U2D.claude.windows.map((w, i) => ({ label: i === 1 ? `<span style="color:${U2C.warn}">out 1d 12h</span>` : w.label.replace('Weekly · ', ''), bar: u2Bar({ left: w.left, fill: u2Tone(w), track: U2C.track, tick: w.tick, tickKind: 'ou' }), value: i === 1 ? `<span style="color:var(--mu)">↻ ${w.reset}</span>` : u2Value(`${w.left}%`) })), { hover: 1 })), u2Cursor(500, 276)) },
    { key: 'D', name: 'The projection drawn on the bar', from: 'OpenUsage projection (pace_projection), drawn',
      desc: 'While hovered, the bar shows where spending at this rate lands at the reset: a hatched span over what will be spent (here all of it, in red, since it runs out), and the short tooltip beside the panel with the reset.',
      good: 'Shows the pace instead of describing it.',
      cost: 'A new drawing to learn; it says the same as “runs out in 1d 12h”.',
      mock: () => u2Beside(u2HoverPanel(u2Grid(U2D.claude.windows.map((w, i) => ({ label: w.label.replace('Weekly · ', ''), bar: i === 1 ? `<span style="position:relative;display:block;width:100%;height:4px;border-radius:4px;background:${U2C.track}"><i style="position:absolute;left:0;top:0;bottom:0;width:28%;border-radius:4px;background:repeating-linear-gradient(135deg,${U2C.del} 0 3px,${U2C.warn} 3px 6px)"></i><i style="position:absolute;left:calc(45% - 1px);top:-4px;height:12px;width:2px;border-radius:1px;background:rgba(220,224,229,.7)"></i></span>` : u2Bar({ left: w.left, fill: u2Tone(w), track: U2C.track, tick: w.tick, tickKind: 'ou' }), value: u2Value(`${w.left}%`, i === 1 ? U2C.warn : U2C.rowText) })), { hover: 1 })), `${u2Cursor(500, 276)}${u2Tooltip(['Runs out in 1d 12h', 'Resets in 3d 4h · Mon 10:00'], 'right:296px;top:256px')}`) },
    { key: 'E', name: 'A line opens under the row', from: 'new',
      desc: 'The hovered row grows a second line under its bar: “Runs out in 1d 12h · resets in 3d 4h” in 11 px, amber when off pace. No tooltip.',
      good: 'Stays inside the panel.',
      cost: 'Everything under it shifts down by a line on every hover.',
      mock: () => u2Beside(u2HoverPanel(u2Grid(U2D.claude.windows.map((w, i) => ({ label: w.label.replace('Weekly · ', ''), bar: u2Bar({ left: w.left, fill: u2Tone(w), track: U2C.track, tick: w.tick, tickKind: 'ou' }), value: u2Value(`${w.left}%`, i === 1 ? U2C.warn : U2C.rowText), after: i === 1 ? `<div style="padding:0 0 6px;margin-top:-6px;font-size:11px;white-space:nowrap;color:${U2C.warn}">Runs out in 1d 12h · resets in 3d 4h</div>` : '' })), { hover: 1 })), u2Cursor(500, 276)) },
  ],
});

// The popover's parts (`usage_limits/popover.rs`), today's and tidied.
const u2PopWindow = (w, { tidy = false }) => `<div style="display:flex;flex-direction:column;gap:4px">
  <div class="row" style="font-size:12px"><span class="grow" style="color:var(--mu)">${w.label}</span><span style="font-weight:600;color:${w.left === 0 ? U2C.del : tidy && u2Ahead(w) ? U2C.warn : 'var(--t)'}">${w.left === 0 ? 'Used up' : `${w.left}% left`}</span></div>
  <div style="position:relative;height:12px;display:flex;align-items:center">${tidy ? u2Bar({ left: w.left, h: 6, fill: u2Tone(w), track: U2C.track, tick: w.left ? w.tick : null, tickKind: 'ou' }) : `${u2Bar({ left: w.left, h: 6, fill: u2Tone(w) })}<i style="position:absolute;left:${w.tick}%;top:0;bottom:0;width:1px;background:rgba(220,224,229,.55)"></i>`}</div>
  <div class="row" style="font-size:${tidy ? 11 : 10}px"><span style="color:${tidy ? 'var(--mu)' : 'var(--ph)'}">${tidy ? `Resets in ${w.reset} · ${w.at}` : `Resets in ${w.reset}`}</span><span class="grow"></span>${w.pace ? `<span class="row" style="gap:2px;color:${U2C.del}">${ic('flame', 'xs')}${w.pace}</span>` : ''}</div>
</div>`;
const u2Popover = ({ tidy = false, style = '' } = {}) => { const d = U2D.claude; return `<div style="position:absolute;z-index:30;width:348px;background:var(--panel);border:1px solid var(--b);border-radius:${tidy ? 10 : 14}px;box-shadow:0 14px 36px rgba(0,0,0,.5);overflow:hidden;${style}">
  <div class="row" style="padding:13px 16px 11px;gap:9px;border-bottom:1px solid var(--b)">${u2Avatar(d, 20)}<span class="trunc" style="font-size:14px;font-weight:600">${d.name}</span>${u2Plan(d.plan)}<span class="grow"></span><span class="row" style="gap:3px;font-size:12px;color:var(--mu)">Usage${ic('arrow-up-right', 'xs')}</span></div>
  <div style="padding:12px 16px 14px;display:flex;flex-direction:column;gap:12px">${d.windows.map((w) => u2PopWindow(w, { tidy })).join('')}</div>
  <div class="row" style="padding:10px 16px;gap:8px;border-top:1px solid var(--b);font-size:12px"><span style="color:var(--mu);display:flex">${ic('coins', 'sm')}</span><span style="color:var(--mu)">Extra usage</span><span class="grow trunc">$12.40 of $50.00 used</span><span class="row" style="gap:3px;color:var(--ac)">Manage${ic('arrow-up-right', 'xs')}</span></div>
  <div class="row" style="height:38px;padding:0 12px 0 16px;border-top:1px solid var(--b)"><span style="font-size:10px;color:var(--ph)">Read 2m ago</span><span class="grow"></span>${tidy ? u2Btn('Refresh', { icon: 'rotate', style: 'subtle', color: 'var(--mu)' }) : `<span class="row" style="height:26px;padding:0 9px;gap:5px;border-radius:7px;background:rgba(220,224,229,.05);font-size:10px;font-weight:500;color:var(--mu)">${ic('rotate', 'xs')}Refresh</span>`}</div>
</div>`; };
// The panel at h 560: Session at 379, Weekly at 407; the panel starts at x 400.
const u2PopFrame = (over, rows = u2RowsTidy(U2D.claude.windows, { hover: 1, labels: (w) => w.label.replace('Weekly · ', '') })) => u2Beside(u2Panel(`${u2HeadingNow(U2D.claude)}${rows}`, { h: 560 }), over, { w: 680, h: 560 });

TOPICS.push({
  id: 'popover', section: 'Usage section', title: 'The popover a click opens',
  size: 'wide', rec: 'B',
  now: '<code>UsagePopover</code>, 348 px, rounded 14 px, opened above the clicked row and right-aligned with it, so it covers the panel’s blocks and spills onto the conversation: the account’s avatar, name and plan pill with Usage ↗; pool tabs when there are several; each window on two lines (label and “63% left”, a 6 px bar with a hairline, “Resets in 2h 58m” and the pace note in red with a flame); limit resets and extra usage; a footer with “Read 2m ago” and a Refresh pill. Mocked from <code>popover.rs</code>.',
  nowImg: 'img/now-popover.png',
  issues: [
    'It covers the rows you clicked from, and the blocks above.',
    'Its bars are drawn differently from the panel’s rows (a hairline, not a tick), and its look (14 px corners, a pill button) isn’t the app’s.',
    'An amber “ahead of pace” window says “28% left” in plain text over a red note: two colors for one fact.',
  ],
  options: [
    { key: 'A', name: 'Tidied, where it opens today', from: 'agentZ UsagePopover, tidied (Zed’s popover radius and Subtle button)',
      desc: 'Same place and parts, made consistent: the same track and capsule tick as the panel’s rows, the value in its tier’s color, the reset as “Resets in 3d 4h · Mon 10:00” in 11 px, Zed’s 10 px corners and a Subtle Refresh button.',
      good: 'Nothing moves; it just matches the rows.',
      cost: 'Still covers the panel.',
      mock: () => u2PopFrame(u2Popover({ tidy: true, style: 'right:14px;bottom:157px' })) },
    { key: 'B', name: 'Tidied, beside the panel', from: 't3code UsageRow (opens to the side) + agentZ sidebar details popover',
      desc: 'A’s content, opened to the panel’s left with its bottom at the panel’s foot, so the rows and blocks stay visible and the popover covers only the conversation.',
      good: 'You see the row you clicked and the popover’s detail together.',
      cost: 'A custom anchor (the panel’s edge), not the row’s.',
      mock: () => u2PopFrame(u2Popover({ tidy: true, style: 'right:288px;bottom:8px' })) },
    { key: 'C', name: 'One line a window', from: 'OpenUsage DashboardProviderSection + DashboardMetricRow + PopoverFooter',
      desc: 'As OpenUsage’s card: the header, then one 24 px row a window (label, bar, value, reset lane “3d 4h”), the pace note only under a row that’s off pace, extras, and a footer “Updated 2m ago” with Refresh. About half as tall; opens beside the panel as B.',
      good: 'Compact; the same shape as the panel’s rows, with the reset added.',
      cost: 'Narrower bars; less room for long pool and window names.',
      mock: () => u2PopFrame(`<div style="position:absolute;z-index:30;right:288px;bottom:8px;width:320px;background:var(--panel);border:1px solid var(--b);border-radius:10px;box-shadow:0 14px 36px rgba(0,0,0,.5);overflow:hidden">
        <div class="row" style="padding:10px 12px 8px;gap:8px">${u2Avatar(U2D.claude, 18)}<span class="trunc" style="font-size:13px;font-weight:600">${U2D.claude.name}</span>${u2Plan('Max')}<span class="grow"></span><span style="color:var(--mu);display:flex">${ic('arrow-up-right', 'xs')}</span></div>
        <div style="display:grid;grid-template-columns:max-content 1fr 34px 44px;column-gap:8px;padding:0 12px 6px;align-items:center;font-size:12px">${U2D.claude.windows.map((w) => `<span style="height:24px;display:flex;align-items:center;color:var(--mu)">${w.label}</span>${u2Bar({ left: w.left, fill: u2Tone(w), track: U2C.track, tick: w.tick, tickKind: 'ou' })}<span style="text-align:right;color:${u2Ahead(w) ? U2C.warn : U2C.rowText}">${w.left}%</span><span style="text-align:right;font-size:11px;color:var(--ph)">${w.reset}</span>${w.pace ? `<span></span><span class="row" style="grid-column:span 3;gap:3px;font-size:11px;color:${U2C.warn};margin:-4px 0 4px">${ic('flame', 'xs')}${w.pace}</span>` : ''}`).join('')}</div>
        <div class="row" style="padding:8px 12px;gap:8px;border-top:1px solid var(--b);font-size:12px"><span style="color:var(--mu)">Extra usage</span><span class="grow trunc">$12.40 of $50.00</span><span style="color:var(--ac)">Manage</span></div>
        <div class="row" style="height:32px;padding:0 8px 0 12px;border-top:1px solid var(--b);font-size:11px;color:var(--ph)">Updated 2m ago<span class="grow"></span>${u2Btn('Refresh', { icon: 'rotate', style: 'subtle', color: 'var(--mu)' })}</div></div>`) },
    { key: 'D', name: 'No popover: open the Usage sheet', from: 't3code UsageRow (opensUsage links to /usage)',
      desc: 'As t3code, a click on a row opens the Usage sheet at this agent and account, which already has every window, pool, reset and extra; the row’s tooltip ends with “Open Usage”. Refresh moves to the heading’s hover. The composer’s gauge keeps its popover.',
      good: 'One place for the details; nothing more to keep in step.',
      cost: 'A click takes over the window instead of a glance; Use Reset is a step further.',
      mock: () => u2PopFrame(`${u2Cursor(540, 414)}${u2Tooltip(['Weekly: 28% left', 'Resets in 3d 4h · Mon 10:00', '<span style="color:var(--ac)">Open Usage ›</span>'], 'right:296px;top:392px')}`, u2RowsTidy(U2D.claude.windows, { hover: 1, labels: (w) => w.label.replace('Weekly · ', '') })) },
  ],
});

// Topic 7's two cases: a window past its reset, and a Refresh on its way.
const u2Resetting = { ...U2D.devin, windows: [{ label: 'Weekly', left: 4, tick: 0, reset: 'now', at: 'Sun 13:00' }] };
const u2LaterPair = (resetting, refreshing) => u2Panels([
  { cap: 'Weekly reached its reset; the next read is on its way', usage: resetting },
  { cap: 'Refresh clicked: a read is on its way', usage: refreshing },
], { h: 330 });

TOPICS.push({
  id: 'reset-refresh', section: 'Usage section', title: 'Past the reset, and while it reads again',
  size: 'wide', rec: 'A',
  now: 'Two more views the code has. Past a window’s reset, until the next read, the bar is empty with no tick but the value still shows the last read’s “4%” (its tooltip says “resetting”). While a Refresh is on its way, every row dims to half and each value says “Reading…”, which widens the value column so all the bars shrink. Mocked from <code>render_meters</code> (<code>is_resetting</code>, <code>reading</code>).',
  nowImg: 'img/now-reset-refresh.png',
  issues: [
    'Resetting shows an empty bar beside “4%”: the two disagree.',
    '“Reading…” three times over, and the bars jump shorter for a second.',
  ],
  options: [
    { key: 'A', name: '“Resetting”, and a spinner in the heading', from: 'agentZ Limit rows (“resetting”) + OpenUsage PopoverFooter (“Updating…”)',
      desc: 'Past its reset a row says “Resetting” across its bar column in muted text (as the popover and Limit rows already do), with no stale %. A Refresh keeps the rows as they are and shows a small spinner at the heading’s right until the read is in.',
      good: 'Nothing contradicts itself; nothing jumps.',
      cost: 'A refresh is easy to miss (that’s mostly fine; the numbers update in place).',
      mock: () => u2LaterPair(`${u2HeadingNow(u2Resetting)}${u2Grid([{ label: 'Weekly', span: '<span style="color:var(--mu)">Resetting…</span>' }])}`,
        `<div class="row" style="height:28px;padding:0 10px;gap:6px">${u2Mark(U2D.claude)}<span class="trunc grow" style="font-size:12px;color:var(--mu)">${U2D.claude.name}</span><span style="width:10px;height:10px;border-radius:50%;border:1.5px solid rgba(169,175,188,.3);border-top-color:var(--mu);flex:none"></span></div>${u2RowsTidy(U2D.claude.windows, { labels: (w) => w.label.replace('Weekly · ', '') })}`) },
    { key: 'B', name: 'Dim, keep the values', from: 'OpenUsage (faded rows) ',
      desc: 'Past its reset the row is faded with its value “soon”, as OpenUsage says for a reset within minutes. A Refresh fades the rows to 60% with their values kept, no text added, until the read is in.',
      good: 'Quiet and stable; no column widths change.',
      cost: '“soon” is vaguer than “Resetting”; faded rows don’t say why they’re faded.',
      mock: () => u2LaterPair(`${u2HeadingNow(u2Resetting)}${u2Grid([{ label: '<span style="opacity:.5">Weekly</span>', bar: `<span style="display:block;width:100%;height:4px;border-radius:4px;background:${U2C.track};opacity:.5"></span>`, value: u2Value('soon', U2C.mu) }])}`,
        `${u2HeadingNow(U2D.claude)}<div style="opacity:.6">${u2RowsTidy(U2D.claude.windows, { labels: (w) => w.label.replace('Weekly · ', '') })}</div>`) },
    { key: 'C', name: 'Placeholder bars while it reads', from: 'OpenUsage Skeleton',
      desc: 'Both cases draw the rows as placeholders (grey bars, no values) until the read is in, the same as the first read in topic 4 B.',
      good: 'One loading look everywhere.',
      cost: 'A Refresh blanks numbers you were reading; a reset blanks the only row.',
      mock: () => { const sk = (n) => u2Grid(Array.from({ length: n }, (_, i) => ({ label: ['Session', 'Weekly', 'Fable'][i], bar: '<span style="display:block;width:100%;height:4px;border-radius:4px;background:rgba(169,175,188,.16)"></span>', value: '<span style="display:block;width:26px;height:8px;border-radius:4px;background:rgba(169,175,188,.16)"></span>' }))); return u2LaterPair(`${u2HeadingNow(u2Resetting)}${sk(1).replace('Session', 'Weekly')}`, `${u2HeadingNow(U2D.claude)}${sk(3)}`); } },
    { key: 'D', name: 'Assume it reset', from: 'new',
      desc: 'Past its reset a window shows a full bar and “100%” in muted text until the read confirms it; a Refresh shows nothing until the numbers change.',
      good: 'Says what almost always happened, at once.',
      cost: 'Wrong when the vendor’s reset is late or the read finds usage already; the muted 100% is a guess dressed as a fact.',
      mock: () => u2LaterPair(`${u2HeadingNow(u2Resetting)}${u2Grid([{ label: 'Weekly', bar: u2Bar({ left: 100, fill: 'rgba(161,193,129,.45)', track: U2C.track }), value: u2Value('100%', U2C.mu) }])}`,
        `${u2HeadingNow(U2D.claude)}${u2RowsTidy(U2D.claude.windows, { labels: (w) => w.label.replace('Weekly · ', '') })}`) },
  ],
});
