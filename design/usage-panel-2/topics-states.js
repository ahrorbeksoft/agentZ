// The section with no windows to show, and its first read.

const U2_STATES = [
  { cap: 'Logged out', d: { ...U2D.codex, windows: [] }, now: 'Logged out' },
  { cap: 'An API-key login', d: { agent: 'claude', name: 'Anthropic API key', multi: false }, now: 'API key · no limits' },
  { cap: 'An agent that doesn’t report usage', d: { agent: 'opencode', name: 'dev@northwind.dev', multi: false }, now: 'Not reported' },
  { cap: 'A read that failed (today it says “Not reported” too)', d: { ...U2D.antigravity, pool: null }, now: 'Not reported' },
  { cap: 'The first read on its way', d: U2D.devin, now: 'Reading…', reading: true },
];

const u2Refresh = (shown = true) => `<span style="display:flex;color:var(--mu);opacity:${shown ? 1 : 0}">${ic('rotate', 'xs')}</span>`;

// Each state's slice of the section, as `row(state)` draws it under the heading.
const u2StateSlices = (row, { heading = (s) => u2HeadingNow(s.d, { pool: null }), h = 64 } = {}) => u2Slices(U2_STATES.map((s, i) => ({ cap: s.cap, h: typeof h === 'function' ? h(s, i) : h, usage: `${heading(s)}${row(s, i)}` })));

// A Subtle button sized for a row, as Refresh or Log In.
const u2RowBtn = (text, icon, color = 'var(--t)') => `<span class="row" style="height:20px;padding:0 6px;gap:4px;border-radius:5px;background:rgba(220,224,229,.06);font-size:11px;color:${color};white-space:nowrap;flex:none">${icon ? ic(icon, 'xs') : ''}${text}</span>`;

TOPICS.push({
  id: 'no-windows', section: 'Usage section', title: 'No windows, and the first read',
  size: 'medium', rec: 'B',
  now: 'Under the heading, one row: “Usage” in the label column, then the reason in placeholder text (“Logged out”, “API key · no limits”, “Not reported”) and Refresh, an icon that shows only on hover (lit on the first one here). A read that failed says “Not reported” as well. While the first read is on its way, the row says “Reading…”, dimmed to half. Mocked from <code>render_unknown_row</code> and <code>render_reading_row</code>.',
  nowImg: 'img/now-no-windows.png',
  issues: [
    'A read that failed looks the same as an agent that never reports usage, and Refresh is hidden until you hover.',
    'Logged out is the one state you can fix, and the row doesn’t say how.',
    '“Reading…” in a dimmed row looks like an error state rather than a loading one.',
  ],
  options: [
    { key: 'A', name: 'The reason where the value goes', from: 't3code UsageRow (“Limits · Unavailable”, the reason in its tooltip)',
      desc: 'As t3code’s text-only rows: “Usage” at the left, the reason right-aligned where the values go, muted, with the longer reason and the read’s error in the tooltip. A failed read says “Couldn’t read” in amber. Refresh stays on hover. Reading shows “Reading…” right-aligned, not dimmed.',
      good: 'Lines up with the window rows’ values; a failure stands out from “not reported”.',
      cost: 'Still no way to log in from here; Refresh still hidden.',
      mock: () => u2StateSlices((s, i) => u2Grid([{ label: 'Usage', spanAlign: 'flex-end', span: `${u2Refresh(i === 0)}<span style="color:${i === 3 ? U2C.warn : 'var(--mu)'};white-space:nowrap">${i === 3 ? 'Couldn’t read' : s.now}</span>` }])) },
    { key: 'B', name: 'Each state with its way on', from: 'OpenUsage Skeleton (loading rows) + new (Log In, Retry)',
      desc: 'Every state says what it is and, where there’s one, what to do: Logged out with Log In (the account’s login, as Settings › Agents starts it); “API key · no limits” and “Not reported” as quiet text with no button; a failed read as “Couldn’t read usage” in amber with Retry always shown and the error in its tooltip. The first read draws placeholder rows (grey bars, no values) where the windows will be, as OpenUsage’s skeleton, without its shimmer.',
      good: 'You can tell the states apart and act on the two that need it; loading looks like loading.',
      cost: 'Log In is a new way in to the login (the same flow); skeleton rows guess at how many windows will come (two).',
      mock: () => u2StateSlices((s, i) => {
        if (s.reading) return u2Grid([0, 1].map(() => ({ label: '<span style="display:block;width:44px;height:8px;border-radius:4px;background:rgba(169,175,188,.16)"></span>', bar: '<span style="display:block;width:100%;height:4px;border-radius:4px;background:rgba(169,175,188,.16)"></span>', value: '<span style="display:block;width:26px;height:8px;border-radius:4px;background:rgba(169,175,188,.16)"></span>' })));
        const [text, color, btn] = [
          ['Logged out', 'var(--mu)', u2RowBtn('Log In', 'log-in')],
          ['API key · no limits', 'var(--ph)', ''],
          ['Not reported by this agent', 'var(--ph)', ''],
          ['Couldn’t read usage', U2C.warn, u2RowBtn('Retry', 'rotate')],
        ][i];
        return u2Grid([{ label: 'Usage', span: `<span class="trunc grow" style="color:${color}">${text}</span>${btn}` }]);
      }, { h: (s) => (s.reading ? 92 : 64) }) },
    { key: 'C', name: 'Only what you can act on', from: 't3code ThreadDetailsUsage (no limits, no section)',
      desc: 'As t3code, a section with nothing to show isn’t drawn: an API-key login and an agent that doesn’t report have no Usage section at all (the foot starts with Machine load). Logged out and a failed read keep one row with their button; the first read draws nothing until it’s in.',
      good: 'No dead rows; the foot is shorter for agents without limits.',
      cost: 'Nothing tells you the panel didn’t forget usage; the foot jumps when the first read lands.',
      mock: () => u2StateSlices((s, i) => {
        if (i === 1 || i === 2 || s.reading) return `<div style="height:28px;display:flex;align-items:center;padding:0 4px;font-size:11px;color:#7f8794;font-style:italic">(no section: the foot starts with Machine load)</div>`;
        return u2Grid([{ label: 'Usage', span: `<span class="trunc grow" style="color:${i === 3 ? U2C.warn : 'var(--mu)'}">${i === 3 ? 'Couldn’t read usage' : 'Logged out'}</span>${i === 3 ? u2RowBtn('Retry', 'rotate') : u2RowBtn('Log In', 'log-in')}` }]);
      }, { heading: (s) => ([1, 2, 4].includes(U2_STATES.indexOf(s)) ? '' : u2HeadingNow(s.d, { pool: null })), h: (s, i) => ([1, 2, 4].includes(i) ? 36 : 64) }) },
    { key: 'D', name: 'The state in the heading', from: 'new',
      desc: 'No row under the heading: the state is a word at the heading’s right (“Logged out”, “No limits”, “Not reported”, “Couldn’t read” in amber) with Refresh beside it, and the first read shows a small spinner there.',
      good: 'The most compact: one 28 px line.',
      cost: 'The words compete with the account’s name in 280 px, and truncate it.',
      mock: () => u2StateSlices((s, i) => '', { h: 36, heading: (s) => { const i = U2_STATES.indexOf(s); const word = ['Logged out', 'No limits', 'Not reported', 'Couldn’t read', ''][i]; return `<div class="row" style="height:28px;padding:0 4px;gap:6px">${u2Mark(s.d)}<span class="trunc grow" style="font-size:12px;color:var(--mu)">${s.d.name}</span>${s.reading ? `<span style="width:10px;height:10px;border-radius:50%;border:1.5px solid rgba(169,175,188,.3);border-top-color:var(--mu);flex:none"></span>` : `<span style="font-size:11px;white-space:nowrap;color:${i === 3 ? U2C.warn : 'var(--ph)'}">${word}</span>${u2Refresh()}`}</div>`; } }) },
  ],
});
