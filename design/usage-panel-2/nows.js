// Today's views, mocked from the code (`thread_panel/usage.rs`, `usage_limits/popover.rs`), for
// the topics' "Today" images: `render-now.html?<topic id>` draws one, and img/now-<id>.png is
// its screenshot. The old usage-panel images predate the section, so they aren't used.

const U2_NOW = {
  heading: () => u2Panels([
    { cap: 'Antigravity on Claude Opus 4.6, read 40m ago', usage: `${u2HeadingNow(U2D.antigravity, { stale: 'read 40m ago' })}${u2RowsNow(U2D.antigravity.windows)}` },
    { cap: 'Devin, one of three accounts', usage: `${u2HeadingNow(U2D.devin)}${u2RowsNow([{ ...U2D.devin.windows[0], left: 61, tick: 40 }])}` },
  ], { h: 300 }),
  rows: () => u2Panels([{ cap: 'Claude Agent on Fable', usage: u2UsageNow(U2D.claude) }], { h: 330 }),
  'used-up': () => u2Panels([
    { cap: 'The screenshot: Devin, Weekly used up', usage: u2UsageNow(U2D.devin) },
    { cap: 'Codex with a limit reset', usage: u2UsageNow(U2D.codex) },
  ], { h: 330 }),
  'no-windows': () => u2StateSlices((s, i) => u2Grid([{ label: 'Usage', span: `<span class="trunc grow" style="color:${s.reading ? 'var(--mu)' : 'var(--ph)'}">${s.now}</span>${s.reading ? '' : u2Refresh(i === 0)}` }], { dim: s.reading, hover: i === 0 ? 0 : -1 })),
  hover: () => u2Beside(u2HoverPanel(u2RowsNow(U2D.claude.windows, { hover: 1 })), `${u2Cursor(500, 276)}${u2Tooltip(u2HoverLines, 'left:330px;top:298px')}`),
  popover: () => u2PopFrame(u2Popover({ style: 'right:14px;bottom:157px' }), u2RowsNow(U2D.claude.windows, { hover: 1 })),
  'reset-refresh': () => u2Panels([
    { cap: 'Weekly reached its reset; the next read is on its way', usage: `${u2HeadingNow(u2Resetting)}${u2Grid([{ label: 'Weekly', bar: u2Bar({ left: 0, fill: U2C.del }), value: u2Value('4%') }])}` },
    { cap: 'Refresh clicked: a read is on its way', usage: u2UsageNow(U2D.claude, { reading: true }) },
  ], { h: 330 }),
};
