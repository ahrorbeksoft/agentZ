// The section's heading, its window rows, and a used-up window.

const u2Pool = (pool, other) => `<span title="${other}" style="font-size:11px;color:var(--ph);white-space:nowrap;border-bottom:1px dotted rgba(135,138,152,.6);line-height:1.2">${pool}</span>`;
const u2Plan = (plan) => `<span style="height:16px;padding:0 6px;border-radius:8px;background:rgba(220,224,229,.06);font-size:10px;font-weight:500;color:var(--ph);display:inline-flex;align-items:center;flex:none">${plan}</span>`;
const u2Stale = (text) => `<span class="row" style="gap:3px;font-size:11px;color:var(--ph);white-space:nowrap">${ic('clock', 'xs')}${text}</span>`;

// Rows in the recommended look (topic 2 D): a visible track, a taller tick, today's tiers.
const u2RowsTidy = (windows, { hover = -1, labels = (w) => w.label } = {}) => u2Grid(windows.map((w) => ({
  label: labels(w),
  bar: u2Bar({ left: w.left, fill: u2Tone(w), track: U2C.track, tick: w.left > 0 ? w.tick : null, tickKind: 'ou' }),
  value: w.left === 0 ? u2Value('Used up', U2C.del) : u2Value(`${w.left}%`, u2Ahead(w) || w.left <= 15 ? u2Tone(w) : U2C.rowText),
})), { hover });

// Heading options are shown on two accounts: Antigravity (one account, a pool, an old read)
// and Devin (several accounts).
const u2HeadingPair = (heading, rows = u2RowsTidy) => u2Panels([
  { cap: 'Antigravity on Claude Opus 4.6, read 40m ago', usage: `${heading(U2D.antigravity, '40m ago')}${rows(U2D.antigravity.windows)}` },
  { cap: 'Devin, one of three accounts', usage: `${heading({ ...U2D.devin, windows: [{ ...U2D.devin.windows[0], left: 61 }] })}${rows([{ ...U2D.devin.windows[0], left: 61, tick: 40 }])}` },
], { h: 300 });

TOPICS.push({
  id: 'heading', section: 'Usage section', title: 'The section’s heading',
  size: 'wide', rec: 'A',
  now: 'A 28 px row inset 20 px (the bars’ labels start at 14 px): the agent’s logo (one account) or the account’s color avatar (several), the account’s name in muted 12 px, “read 40m ago” in 10 px placeholder once the read is over 15 minutes old, and a bordered 20 px chip naming the pool (“Claude & GPT”) whose tooltip has the other pool’s numbers. Mocked from <code>usage.rs</code> (<code>render_heading</code>, <code>render_pool_chip</code>); the old <code>usage-panel</code> images predate it.',
  nowImg: 'img/now-heading.png',
  issues: [
    'It doesn’t line up: the mark sits 6 px right of the row labels under it.',
    'The name is as muted as the labels, so the heading reads as one more row, not a title.',
    'The pool chip has a border like a button but does nothing on click; “read 40m ago” at 10 px is barely legible.',
  ],
  options: [
    { key: 'A', name: 'Aligned title, quiet extras', from: 'OpenUsage DashboardProviderSection (title row) + t3code rows’ text color',
      desc: 'The mark starts where the row labels do (14 px). The name is in the rows’ text color, medium weight, so it reads as the rows’ title. On the right, in 11 px placeholder: an old read as a clock and “40m” (“Read 40m ago” in its tooltip), and the pool as plain text with a dotted underline (the tooltip with the other pool stays). No border, so nothing looks clickable that isn’t. The plan stays in the popover.',
      good: 'Lines up with the rows and reads as their title; the extras are there but quiet.',
      cost: 'A long email still truncates when both extras show (as in the Antigravity case).',
      mock: () => u2HeadingPair((d, stale) => `<div class="row" style="height:28px;padding:0 4px;gap:6px">${u2Mark(d)}<span class="trunc grow" style="font-size:12px;font-weight:500;color:var(--t)">${d.name}</span>${stale ? u2Stale(stale.replace(' ago', '')) : ''}${d.pool ? u2Pool(d.pool, d.otherPool) : ''}</div>`) },
    { key: 'B', name: 'No heading', from: 't3code ThreadDetailsUsage (showHeading={false})',
      desc: 'The rows start right away, as Machine load’s do. The account is named in each row’s tooltip (t3code’s accountLabel) and in the popover; the pool joins the window’s label (“Weekly · Claude & GPT”); an old read dims the values and says how old in the tooltip.',
      good: 'The shortest section; it looks like Machine load.',
      cost: 'With several accounts you can’t see which one the thread is on without hovering. Long labels widen the label column, so the bars shrink.',
      mock: () => u2HeadingPair(() => '', (windows) => u2RowsTidy(windows, { labels: (w) => (windows === U2D.antigravity.windows ? `${w.label} · Claude & GPT` : w.label) })) },
    { key: 'C', name: 'Agent over account, two lines', from: 'OpenUsage DashboardProviderSection (provider, then account)',
      desc: 'Line one: the agent’s logo and name with the plan, and the pool on the right. Line two, smaller: the account (avatar when there are several) and the read’s age. 40 px instead of 28.',
      good: 'Says both the agent and the account, so a thread on a second account is obvious.',
      cost: 'Twelve more pixels; the agent is already in the composer’s chip.',
      mock: () => u2HeadingPair((d, stale) => `<div style="padding:4px 4px 4px"><div class="row" style="gap:6px;height:18px">${csTodayMark(d.agent, 12)}<span style="font-size:12px;font-weight:500;color:var(--t)">${d.agent === 'devin' ? 'Devin' : 'Antigravity'}</span>${u2Plan(d.plan)}<span class="grow"></span>${d.pool ? u2Pool(d.pool, d.otherPool) : ''}</div><div class="row" style="gap:5px;height:16px;font-size:11px;color:var(--ph)">${d.multi ? u2Avatar(d, 11) : ''}<span class="trunc">${d.name}</span>${stale ? `<span>· read ${stale}</span>` : ''}</div></div>`) },
    { key: 'D', name: 'A “Usage” caption with the account at its right', from: 'OpenUsage captions (captionFont) + t3code section titles',
      desc: 'A small caption, “Usage”, at the label column, with the account (mark and name, muted) right-aligned beside it, the pool after a dot. An old read turns the caption into “Usage · 40m ago”.',
      good: 'Names what the section is, like a block title; the account stays visible but quiet.',
      cost: 'One more word on screen; the name is pushed to the right and truncates first.',
      mock: () => u2HeadingPair((d, stale) => `<div class="row" style="height:28px;padding:0 4px;gap:6px"><span style="font-size:11px;font-weight:600;color:var(--ph);white-space:nowrap;flex:none">Usage${stale ? ` · ${stale}` : ''}</span><span class="grow"></span>${u2Mark(d, 12)}<span class="trunc" style="font-size:11px;color:var(--mu);max-width:150px">${d.name}</span>${d.pool ? `<span style="color:var(--ph);font-size:11px">·</span>${u2Pool(d.pool, d.otherPool)}` : ''}</div>`) },
    { key: 'E', name: 'The heading switches accounts', from: 'new (Switch Account, which opens the model picker’s accounts)',
      desc: 'The heading is a ghost button: mark, name, a chevron. A click opens the picker’s accounts, as Switch Account does today, for agents with several accounts; with one account it’s plain text. Age and pool stay on the right.',
      good: 'Switching is always one click away, not only once a window is used up.',
      cost: 'A second way to the same picker; the chevron suggests a menu where one account has none.',
      mock: () => u2HeadingPair((d, stale) => `<div class="row" style="height:28px;padding:0 4px;gap:6px"><span class="row" style="gap:6px;height:22px;padding:0 6px;margin-left:-6px;border-radius:6px;${d.multi ? 'background:rgba(220,224,229,.06)' : ''};min-width:0">${u2Mark(d)}<span class="trunc" style="font-size:12px;font-weight:500;color:var(--t)">${d.name}</span>${d.multi ? `<span style="color:var(--mu);display:flex">${ic('chev-down', 'xs')}</span>` : ''}</span><span class="grow"></span>${stale ? u2Stale(stale) : ''}${d.pool ? u2Pool(d.pool, d.otherPool) : ''}</div>`) },
  ],
});

TOPICS.push({
  id: 'rows', section: 'Usage section', title: 'A window row, and several',
  size: 'wide', rec: 'D',
  now: 'A 28 px row per window: the label (muted 12 px, its column at least 56 px and as wide as the longest label), a 4 px bar of what’s left in <code>element.background</code>, a 1.5 px muted tick 8 px tall where even spending would be, and the value (“63%”) in a column at least 36 px wide. Green, amber at 15% or less or ahead of pace, red at 10% or less. Machine load’s rows under it start their bars at the same place. Mocked from <code>render_meters</code>.',
  nowImg: 'img/now-rows.png',
  issues: [
    'In One Dark the track is #2e343e on a #2f343e panel: invisible, so a bar is a floating stub and the tick floats beside it.',
    '“Weekly · Fable” widens the label column, so every bar, Machine load’s too, starts later and gets shorter.',
    'Amber “ahead of pace” isn’t said anywhere but the tooltip; the value stays in the plain text color.',
  ],
  options: [
    { key: 'A', name: 'Calm bars, colored only when it warns', from: 't3code UsageRow (ThreadDetailsUsage)',
      desc: 'As t3code: a 3 px track in <code>muted-foreground/20</code>, the fill in the text color at 80% while it’s healthy, amber or red (bar and value) only when it warns, and a 1 px tick 9 px tall across the bar. The same as Machine load’s muted bars, so the foot reads as one block.',
      good: 'Quiet until something needs attention; matches the load rows exactly.',
      cost: 'Loses the green the Usage sheet and the picker use for a healthy window.',
      mock: () => u2Panels([{ cap: 'Claude Agent on Fable', usage: `${u2HeadingNow(U2D.claude)}${u2Grid(U2D.claude.windows.map((w) => ({ label: w.label, bar: u2Bar({ left: w.left, h: 3, fill: u2Tone(w) === U2C.ok ? 'rgba(220,224,229,.8)' : u2Tone(w), track: U2C.track, tick: w.tick, tickKind: 't3', minFill: 6 }), value: u2Value(`${w.left}%`, u2Tone(w) === U2C.ok ? U2C.rowText : u2Tone(w)) })))}` }], { h: 330 }) },
    { key: 'B', name: 'A reset lane after each value', from: 'OpenUsage DashboardMetricRow (label · bar · value · reset)',
      desc: 'Each row gets a fourth column, the reset (“2h 58m”, “3d 4h”, 11 px placeholder), so when it frees up is never a hover away. The track shows, the tick is OpenUsage’s 2 × 12 px capsule, the tiers stay.',
      good: 'Reset at a glance for every window.',
      cost: 'The bars lose about 40 px and no longer start or end with Machine load’s.',
      mock: () => u2Panels([{ cap: 'Claude Agent on Fable', usage: `${u2HeadingNow(U2D.claude)}<div style="display:grid;grid-template-columns:max-content 1fr 32px 40px;column-gap:10px;padding:0 4px;font-size:12px;align-items:center">${U2D.claude.windows.map((w) => `<span class="trunc" style="height:28px;display:flex;align-items:center;color:var(--mu)">${w.label}</span>${u2Bar({ left: w.left, fill: u2Tone(w), track: U2C.track, tick: w.tick, tickKind: 'ou' })}<span style="text-align:right;color:${u2Ahead(w) ? U2C.warn : U2C.rowText}">${w.left}%</span><span style="text-align:right;font-size:11px;color:var(--ph);white-space:nowrap">${w.reset}</span>`).join('')}</div>` }], { h: 330 }) },
    { key: 'C', name: 'Two lines per window, as the popover', from: 'agentZ UsagePopover (render_popover_window)',
      desc: 'Each window as the popover draws it, smaller: the label and “63% left” on one line, a full-width 4 px bar under it with its tick, then nothing else (the reset stays on hover). 36 px a window.',
      good: 'Bars as wide as the panel; “left” says what the number means.',
      cost: 'A third taller; the bars no longer line up with Machine load’s.',
      mock: () => u2Panels([{ cap: 'Claude Agent on Fable', usage: `${u2HeadingNow(U2D.claude)}<div style="padding:0 4px">${U2D.claude.windows.map((w) => `<div style="height:36px;display:flex;flex-direction:column;justify-content:center;gap:5px"><div class="row" style="font-size:12px"><span class="grow" style="color:var(--mu)">${w.label}</span><span style="font-weight:600;color:${u2Ahead(w) ? U2C.warn : 'var(--t)'}">${w.left}% left</span></div>${u2Bar({ left: w.left, fill: u2Tone(w), track: U2C.track, tick: w.tick, tickKind: 'ou' })}</div>`).join('')}</div>` }], { h: 350 }) },
    { key: 'D', name: 'Today’s rows, made to read', from: 'agentZ panel rows + OpenUsage LevelIndicator (track, pace capsule)',
      desc: 'The same grid and tiers, with what makes them look broken fixed: the track in <code>muted-foreground/20</code> so the bar shows its whole length; the tick as OpenUsage’s 2 × 12 px capsule in the text color so it reads as a marker; the value in its tier’s color when it warns (amber “28%” ahead of pace); a model’s window labeled by its short name (“Fable”, the full name in the tooltip) so the label column stays 56 px and every bar keeps its length.',
      good: 'Keeps the green the sheet and picker use; the smallest change that fixes the look.',
      cost: '“Fable” alone relies on the context (the model chip) to say it’s a weekly window.',
      mock: () => u2Panels([{ cap: 'Claude Agent on Fable', usage: `${u2HeadingNow(U2D.claude)}${u2RowsTidy(U2D.claude.windows, { labels: (w) => w.label.replace('Weekly · ', '') })}` }], { h: 330 }) },
    { key: 'E', name: 'Pace in words beside the value', from: 'agentZ Limit rows (pace note) + OpenUsage pace',
      desc: 'As D, and an amber or red row says why under its bar, in the row’s own 28 px: a flame and “runs out in 1d 12h” replaces the value while it’s off pace; on pace, “63%” as today.',
      good: 'Amber explains itself without a hover.',
      cost: 'A wide value pushes the bar shorter on that row only; the % moves to the tooltip.',
      mock: () => u2Panels([{ cap: 'Claude Agent on Fable', usage: `${u2HeadingNow(U2D.claude)}${u2Grid(U2D.claude.windows.map((w) => ({ label: w.label.replace('Weekly · ', ''), bar: u2Bar({ left: w.left, fill: u2Tone(w), track: U2C.track, tick: w.tick, tickKind: 'ou' }), value: w.pace ? `<span class="row" style="gap:3px;color:${U2C.warn};font-size:11px">${ic('flame', 'xs')}${w.pace.replace('runs out in ', 'out in ')}</span>` : u2Value(`${w.left}%`) })))}` }], { h: 330 }) },
  ],
});

// The two used-up cases: the user's screenshot (several accounts, no reset) and a Codex
// account with a limit reset to use.
const u2UsedUpPair = (usage) => u2Panels([
  { cap: 'The screenshot: Devin, Weekly used up', usage: usage(U2D.devin) },
  { cap: 'Codex with a limit reset', usage: usage(U2D.codex) },
], { h: 330 });

const u2Ways = (d, { pad = '0 4px 6px', style = 'outlined' } = {}) => `<div class="row" style="gap:4px;padding:${pad}">${d.resets ? u2Btn('Use Reset', { icon: 'rotate', style }) : ''}${d.multi ? u2Btn('Switch Account', { style }) : ''}</div>`;

TOPICS.push({
  id: 'used-up', section: 'Usage section', title: 'A used-up window',
  size: 'wide', rec: 'C',
  now: 'The row keeps its bar: an empty track with only the even-spend tick (at 9% for a weekly window 15 hours from its reset) and “Used up” in red in a value column that widens for it. Under the rows, in 10 px placeholder, “Resets Sun 13:00 · in 15h 48m”, then Outlined small buttons: Use Reset (an account with limit resets) and Switch Account (an agent with other accounts, opening the picker). Mocked from <code>render_used_up</code>, as in your screenshot.',
  nowImg: 'img/now-used-up.png',
  issues: [
    'The empty track with a lone tick reads as broken; in One Dark the track itself is invisible, so it’s only the tick.',
    'The tick means “where even spending would be”, which says nothing once it’s all spent.',
    'The reset is the most useful fact and it’s the smallest, faintest text; the buttons hang under it unaligned.',
  ],
  options: [
    { key: 'A', name: 'Faded row, the reset in red', from: 'OpenUsage DashboardRowModel.isFaded + its reset lane',
      desc: 'As OpenUsage: a used-up window with nothing to draw fades its row to half, drops the tick, and its reset (“15h 48m”) shows in red at the row’s end. The ways on follow in one line under it.',
      good: 'The row says “over until 15h 48m” in one glance; nothing looks broken.',
      cost: 'A faded row can read as disabled rather than urgent.',
      mock: () => u2UsedUpPair((d) => `${u2HeadingNow(d)}${u2Grid(d.windows.map((w) => (w.left === 0
        ? { label: w.label, labelColor: 'rgba(169,175,188,.5)', bar: `<span style="display:block;width:100%;height:4px;border-radius:4px;background:${U2C.track};opacity:.5"></span>`, value: `<span style="color:${U2C.del};font-size:11px">${w.reset}</span>` }
        : { label: w.label, bar: u2Bar({ left: w.left, fill: u2Tone(w), track: U2C.track, tick: w.tick, tickKind: 'ou' }), value: u2Value(`${w.left}%`) })))}${u2Ways(d)}`) },
    { key: 'B', name: 'A full red bar', from: 'OpenUsage “Used” display (a used-up bar full at full strength)',
      desc: 'The bar shows what’s used, so used up is a full red bar with no tick, and “Used up” in red. Under the row, aligned with the bars: “Resets Sun 13:00 · in 15h 48m” in the text color, then the buttons.',
      good: 'Unmistakable; nothing empty to misread.',
      cost: 'Every other bar shows what’s left, so the full bar means the opposite of its neighbours.',
      mock: () => u2UsedUpPair((d) => `${u2HeadingNow(d)}${u2Grid(d.windows.map((w) => ({ label: w.label, bar: u2Bar({ left: w.left, fill: w.left === 0 ? U2C.del : u2Tone(w), track: U2C.track, full: w.left === 0, tick: w.left ? w.tick : null, tickKind: 'ou' }), value: w.left === 0 ? u2Value('Used up', U2C.del) : u2Value(`${w.left}%`) })))}<div style="padding:0 4px 4px 72px;font-size:11px;color:var(--t)">Resets ${d.windows[0].at} · in ${d.windows[0].reset}</div>${u2Ways(d, { pad: '0 4px 6px 72px' })}`) },
    { key: 'C', name: 'The reset in place of the bar', from: 't3code UsageRow (a row with no fill spans the bar column with its text)',
      desc: 'A used-up window has no bar: its row says “Resets in 15h 48m” across the bar column, in the text color, with “Used up” in red at the end (the clock time, Sun 13:00, in its tooltip). The ways on sit under it, as filled Subtle buttons with icons (Use Reset ↻, Switch Account) so they read as part of the row.',
      good: 'Nothing broken-looking; the reset is in the row and readable; the section stays one grid.',
      cost: 'That row no longer looks like a meter (that’s the point, but the column of bars has a gap).',
      mock: () => u2UsedUpPair((d) => `${u2HeadingNow(d)}${u2Grid(d.windows.map((w) => (w.left === 0
        ? { label: w.label, span: `<span class="trunc grow" style="color:var(--t)">Resets in ${w.reset}</span><span style="color:${U2C.del};white-space:nowrap">Used up</span>` }
        : { label: w.label, bar: u2Bar({ left: w.left, fill: u2Tone(w), track: U2C.track, tick: w.tick, tickKind: 'ou' }), value: u2Value(`${w.left}%`) })))}<div class="row" style="gap:2px;padding:0 4px 6px 0">${d.resets ? u2Btn('Use Reset', { icon: 'rotate', style: 'filled' }) : ''}${d.multi ? u2Btn('Switch Account', { icon: 'users', style: 'filled' }) : ''}</div>`) },
    { key: 'D', name: 'A callout in the section', from: 'Zed Callout, as agentZ’s limit notice',
      desc: 'Under the rows, a small error-tinted callout as the limit notice over the composer: “Weekly limit used up”, “Resets Sun 13:00 · in 15h 48m”, and its buttons. The used-up row itself shows only “Used up” over an empty track without the tick.',
      good: 'Says plainly the account can’t work now, in the notice’s words.',
      cost: 'The tallest (about 80 px); repeats the limit notice when a turn just failed.',
      mock: () => u2UsedUpPair((d) => { const w = d.windows.find((x) => x.left === 0); return `${u2HeadingNow(d)}${u2Grid(d.windows.map((x) => ({ label: x.label, bar: u2Bar({ left: x.left, fill: u2Tone(x), track: U2C.track, tick: x.left ? x.tick : null, tickKind: 'ou' }), value: x.left === 0 ? u2Value('Used up', U2C.del) : u2Value(`${x.left}%`) })))}<div style="margin:4px 4px 6px;padding:8px 10px;border-radius:6px;border:1px solid rgba(208,114,119,.35);background:rgba(208,114,119,.08)"><div class="row" style="gap:6px;font-size:12px;color:var(--t)"><span style="color:${U2C.del};display:flex">${ic('alert', 'xs')}</span>${w.label} limit used up</div><div style="font-size:11px;color:var(--mu);margin:2px 0 6px 18px">Resets ${w.at} · in ${w.reset}</div><div class="row" style="gap:4px;margin-left:18px">${d.resets ? u2Btn('Use Reset', { icon: 'rotate' }) : ''}${d.multi ? u2Btn('Switch Account') : ''}</div></div>`; }) },
    { key: 'E', name: 'One line: the reset and links', from: 'new',
      desc: 'As C, but the ways on join the reset in the row’s place as accent links, so a used-up window takes one row: the countdown in red (“15h 48m”, which stands for Used up), then Use Reset and Switch. The reset’s clock time moves to the tooltip.',
      good: 'No extra height at all.',
      cost: 'Cramped at 280 px: “Switch Account” has to shorten, and two links in a row of text are easy to miss.',
      mock: () => u2UsedUpPair((d) => `${u2HeadingNow(d)}${u2Grid(d.windows.map((w) => (w.left === 0
        ? { label: w.label, span: `<span style="color:${U2C.del};white-space:nowrap">${w.reset}</span><span class="grow"></span>${d.resets ? '<span style="color:var(--ac);white-space:nowrap">Use Reset</span>' : ''}${d.multi ? '<span style="color:var(--ac);white-space:nowrap">Switch</span>' : ''}` }
        : { label: w.label, bar: u2Bar({ left: w.left, fill: u2Tone(w), track: U2C.track, tick: w.tick, tickKind: 'ou' }), value: u2Value(`${w.left}%`) })))}`) },
  ],
});
