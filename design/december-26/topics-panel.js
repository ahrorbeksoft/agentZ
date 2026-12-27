// Part one of the round: the machine's rows and the usage bars in the agent panel (item 1), the
// file list (item 8), what moves on subthreads (item 4) and the dictation button (item 11).
// DP_NOW draws today's look of the topics no screenshot of the user's shows.

const DP_NOW = {};

// ---- 1. How the machine reads -------------------------------------------------------------------
const DP_QUIET = { cpu: 36, memory: 72, used: '5.8', swap: 0.4, disk: 54, diskUsed: 124 };
const DP_BUSY = { cpu: 97, memory: 94, used: '7.5', swap: 3.1, disk: 93, diskUsed: 212, tones: { cpu: 'del', memory: 'warn', swap: 'warn', disk: 'warn' } };
const dpSwapFill = (gigabytes) => Math.round((gigabytes / 8) * 100);
const dpUsageLeft = [dpContext, dpAccount, dpMeters([{ label: 'Session', fill: 100, value: '100%', calm: 'var(--row)' }, { label: 'Weekly', fill: 63, tick: 52, value: '63%', calm: 'var(--row)' }], 44)].join('');
const dpLoadRows = (load, value, width) => {
  const tones = load.tones || {};
  return dpMeters([
    { label: 'CPU', fill: load.cpu, tone: tones.cpu, value: value.cpu(load) },
    { label: 'Memory', fill: load.memory, tone: tones.memory, value: value.memory(load) },
    { label: 'Swap', fill: dpSwapFill(load.swap), tone: tones.swap, value: value.swap(load) },
    { label: 'Disk', fill: load.disk, tone: tones.disk, value: value.disk(load) },
  ], width);
};
const DP_PERCENTS = { cpu: (l) => `${l.cpu}%`, memory: (l) => `${l.memory}%`, swap: (l) => `${l.swap} GB`, disk: (l) => `${l.disk}%` };
const dpPercentRows = (load) => dpLoadRows(load, DP_PERCENTS, 44);
const dpBehind = (percent, amount, tone) => `${percent}<span style="color:${tone ? 'inherit' : 'var(--ph)'}"> · ${amount}</span>`;
const DP_BOTH = {
  cpu: (l) => `${l.cpu}%`,
  memory: (l) => dpBehind(`${l.memory}%`, `${l.used} of 8 GB`, l.tones),
  swap: (l) => `${l.swap} GB`,
  disk: (l) => dpBehind(`${l.disk}%`, `${l.diskUsed} of 228 GB`, l.tones),
};
const dpOneBarRows = (load) => {
  const tones = load.tones || {};
  return dpMeters([
    { label: 'CPU', fill: load.cpu, tone: tones.cpu, value: `${load.cpu}%` },
    { label: 'Memory', fill: Math.round(load.memory * 0.7), swap: Math.round(dpSwapFill(load.swap) * 0.7), tone: tones.memory, value: `${load.memory}% + ${load.swap} GB` },
    { label: 'Disk', fill: load.disk, tone: tones.disk, value: `${load.disk}%` },
  ], 44);
};
const dpNumberRows = (load) => {
  const tones = load.tones || {};
  const cell = (label, value, tone) => `<span class="row grow" style="justify-content:space-between"><span class="mu">${label}</span><span style="color:${dpTone(tone, 'var(--row)')}">${value}</span></span>`;
  const line = (a, b) => `<div class="dp-meter" style="gap:28px">${a}${b}</div>`;
  return line(cell('CPU', `${load.cpu}%`, tones.cpu), cell('Memory', `${load.memory}%`, tones.memory))
    + line(cell('Swap', `${load.swap} GB`, tones.swap), cell('Disk', `${load.disk}%`, tones.disk));
};
const dpLoadPair = (rows) => dpFrame(dpPair([['Quiet', dpFoot(rows(DP_QUIET), dpUsageLeft)], ['Busy', dpFoot(rows(DP_BUSY), dpUsageLeft)]]), { w: 584 });

TOPICS.push({
  id: 'load', section: 'Agent panel', title: 'CPU, memory, swap and disk', size: 'medium', rec: 'A',
  ask: 'What should the machine’s rows say?',
  now: 'CPU is a percentage; Memory and Disk are “used / total”. There’s no swap. On your 8 GB Mac, Memory always reads 8.00 GB / 8.00 GB, because the memory macOS compresses is counted twice. That number is being fixed on its own: it will be “Memory Used”, as in Activity Monitor.',
  nowImg: 'img/now-load.png',
  issues: ['“8.00 GB / 8.00 GB” says nothing.', 'The long amounts leave the bars about 70 px.'],
  options: [
    { key: 'A', name: 'Percentages, and swap in GB', from: 'Activity Monitor’s numbers, on t3code’s rows',
      desc: 'CPU, Memory and Disk are percentages, so all bars are longer and end in one place. Swap is an amount: macOS makes more swap when it needs it, so there’s no total to be a percentage of. Its bar is measured against the machine’s memory. A machine without swap has no such row. Pointing at a row shows the amounts (“5.8 of 8 GB used, 2.2 GB free”). <b>Removes</b> the amounts from the rows.',
      good: 'One look tells how full each one is.', cost: 'How many gigabytes are free takes a hover.',
      mock: () => dpLoadPair(dpPercentRows) },
    { key: 'B', name: 'The percentage, then the amount', from: 'new',
      desc: 'As A, with the amount behind the percentage. <b>Removes</b> nothing.',
      good: 'Everything is there without pointing.', cost: 'More to read, and the bars get shorter than today’s.',
      mock: () => dpLoadPair((load) => dpLoadRows(load, DP_BOTH, 44)) },
    { key: 'C', name: 'Swap on Memory’s bar', from: 'new',
      desc: 'Memory’s bar goes on into swap, in a dimmer tone: “94% + 3.1 GB”. No row of its own. <b>Removes</b> the amounts from the rows.',
      good: 'One row less, and swap reads as what it is: memory that didn’t fit.', cost: 'The bar is memory and swap together, so 94% doesn’t look nearly full, and you have to know what its second part is.',
      mock: () => dpLoadPair(dpOneBarRows) },
    { key: 'D', name: 'Numbers only', from: 'new',
      desc: 'Two lines, no bars. A number turns amber or red when it’s high. <b>Removes</b> the bars and the amounts.',
      good: 'The smallest: half the height.', cost: 'Without bars it no longer looks like the usage under it.',
      mock: () => dpLoadPair(dpNumberRows) },
  ],
});

// ---- 2. When they turn amber or red -------------------------------------------------------------
const DP_MOMENTS = [
  ['cargo is building', { cpu: 97, memory: 84, swap: 0.9, disk: 54 }],
  ['An ordinary day on 8 GB', { cpu: 22, memory: 88, swap: 1.2, disk: 54 }],
  ['Memory runs out, disk nearly full', { cpu: 45, memory: 97, swap: 6.3, disk: 93 }],
];
const dpTonesTable = (rows) => `<div class="dp-box dp-tones" style="background:var(--panel)"><div></div><div class="warnc">Amber</div><div class="delc">Red</div>${rows.map((row) => row.map((cell) => `<div>${cell}</div>`).join('')).join('')}</div>`;
const dpTonesMock = (table, tones) => dpFrame(`<div class="col" style="gap:18px">${dpTonesTable(table)}${dpPair(DP_MOMENTS.map(([cap, load], i) => [cap, dpFoot(dpPercentRows({ ...load, tones: tones[i] }))]), { gap: 18 })}</div>`, { w: 876 });
const dpTodayRows = (load, isShort = false) => dpMeters([
  { label: 'CPU', fill: load.cpu, value: `${load.cpu}%` },
  { label: 'Memory', fill: 100, tone: isShort ? 'del' : '', value: '8.00 GB / 8.00 GB' },
  { label: 'Disk', fill: load.disk, tone: isShort ? 'warn' : '', value: isShort ? '212 GB / 228 GB' : '124 GB / 228 GB' },
], 100);
DP_NOW['load-colors'] = () => dpFrame(dpPair(DP_MOMENTS.map(([cap, load], i) => [cap, dpFoot(dpTodayRows(load, i === 2))]), { gap: 18 }), { w: 876 });
TOPICS.push({
  id: 'load-colors', section: 'Agent panel', title: 'When a row turns amber or red', size: 'wide', rec: 'A',
  ask: 'The bar and its number take the color. What should set it off?',
  now: 'The rows take a color only when work on the machine has to wait, never for being full. On a Mac that leaves CPU plain even at 100%: nothing there tells agentZ that work waits for it. Memory follows macOS’s own warning, and Disk turns amber under 20 GB or 15% left, whichever is less, and red under 5 GB or 5%.',
  nowImg: 'img/now-load-colors.png',
  issues: ['CPU at 100% on a Mac has no color, as you expected.'],
  options: [
    { key: 'A', name: 'Each by what matters for it', from: 'agentZ’s Context bar for CPU, Activity Monitor for memory',
      desc: 'CPU by how busy it was for the last 15 seconds, at the same marks as the Context bar in this panel. Memory and Swap together, when the system itself says memory is short: the yellow and the red in Activity Monitor. Disk as today. <b>Removes</b> the rule that a busy CPU stays plain while work gets through.',
      good: 'CPU at 100% shows, and memory only warns when you’d feel it.', cost: 'Memory can read 88% and stay plain. That’s normal on 8 GB.',
      mock: () => dpTonesMock([['CPU', 'from 80%', 'from 90%'], ['Memory, Swap', 'the system is short of memory', 'it’s critically short'], ['Disk', 'under 20 GB or 15% left', 'under 5 GB or 5% left']],
        [{ cpu: 'del' }, {}, { memory: 'del', swap: 'del', disk: 'warn' }]) },
    { key: 'B', name: 'One rule for all: how full it is', from: 'new',
      desc: 'Amber from 75%, red from 90%, for every row. Swap counts against the machine’s memory. <b>Removes</b> the system’s own memory warning and the rule for a disk with little room.',
      good: 'Nothing to explain: a long bar has a color.', cost: 'An 8 GB Mac is over 75% nearly all day, so Memory would always be amber.',
      mock: () => dpTonesMock([['All four', 'from 75%', 'from 90%']],
        [{ cpu: 'del', memory: 'warn' }, { memory: 'warn' }, { memory: 'del', swap: 'warn', disk: 'del' }]) },
    { key: 'C', name: 'Only when work waits, on a Mac too', from: 't3code',
      desc: 'Today’s rule, with the piece a Mac is missing: CPU turns amber or red when it’s busy and much more work is queued than it can do. <b>Removes</b> nothing.',
      good: 'A color always means that agents are slower.', cost: 'CPU at 97% stays plain while the machine keeps up, which is what you noticed.',
      mock: () => dpTonesMock([['CPU', 'busy, with 1.5 times the work it can do', 'busy, with 3 times'], ['Memory, Swap', 'the system is short of memory', 'it’s critically short'], ['Disk', 'under 20 GB or 15% left', 'under 5 GB or 5% left']],
        [{}, {}, { memory: 'del', swap: 'del', disk: 'warn' }]) },
  ],
});

// ---- 3. The usage bars --------------------------------------------------------------------------
const DP_WINDOWS = { fresh: [['Session', 100, null], ['Weekly', 63, 52]], low: [['Session', 8, 35], ['Weekly', 41, 38]] };
const dpUsagePanel = (state, meter, rows) => dpFoot(rows, dpContext + dpAccount + DP_WINDOWS[state].map(([label, left, tick]) => meter(label, left, tick)).join(''));
const dpUsagePair = (meter, rows = dpPercentRows(DP_QUIET)) => dpFrame(dpPair([['The session just started', dpUsagePanel('fresh', meter, rows)], ['The session is nearly used up', dpUsagePanel('low', meter, rows)]]), { w: 584 });
const dpLeftMeter = (label, left, tick) => dpMeter({ label, fill: left, tick, tone: dpLeftTone(left), value: `${left}%`, calm: 'var(--row)' }, 36);
DP_NOW['usage-left'] = () => dpUsagePair(dpLeftMeter, dpTodayRows(DP_QUIET));
TOPICS.push({
  id: 'usage-left', section: 'Agent panel', title: 'The usage bars: left or used?', size: 'medium', rec: 'B',
  ask: 'Session at 100% is plain because all of it is still left. How should that read?',
  now: 'The usage bars show what’s left, and the machine’s bars over them show what’s used. So a full bar is good news in one block and bad news in the other. Usage already has colors: amber at 15% left or when you spend too fast for the reset, red at 10% left.',
  nowImg: 'img/now-usage-left.png',
  issues: ['“100%” reads as used up.'],
  options: [
    { key: 'A', name: 'Say “left”', from: 'agentZ’s Usage page',
      desc: 'The same bars, with the word: 100% left. <b>Removes</b> nothing.',
      good: 'The smallest change, and it can’t be misread.', cost: 'The two blocks still go opposite ways, and the bars get a little shorter.',
      mock: () => dpUsagePair((label, left, tick) => dpMeter({ label, fill: left, tick, tone: dpLeftTone(left), value: `${left}% left`, calm: 'var(--row)' }, 58)) },
    { key: 'B', name: 'Show what’s used, as the rows over them', from: 't3code’s “show used” setting; Claude Code’s /usage',
      desc: 'A bar fills as you spend, and turns amber, then red, near the end. The line where even spending would be stays. The usage card, the Usage page, the model picker and the phone change with it, so they agree. <b>Removes</b> “left” everywhere.',
      good: 'One rule for the whole block: a long bar is a full one, and color means it’s nearly gone.', cost: 'You’re used to seeing what’s left on the Usage page.',
      mock: () => dpUsagePair((label, left, tick) => dpMeter({ label, fill: 100 - left, tick: tick === null ? null : 100 - tick, tone: dpLeftTone(left), value: `${100 - left}%`, calm: 'var(--row)' }, 44)) },
    { key: 'C', name: 'Green while there’s plenty', from: 'agentZ until December 12',
      desc: 'Still what’s left, but the bar and its number are green until they turn amber or red. <b>Removes</b> the plain look you picked for them.',
      good: 'A full green bar is plainly good news.', cost: 'Color all the time, so a warning stands out less.',
      mock: () => dpUsagePair((label, left, tick) => dpMeter({ label, fill: left, tick, tone: dpLeftTone(left) || 'ok', value: `${left}%` }, 44)) },
  ],
});

// ---- 4. The file list ---------------------------------------------------------------------------
const DP_LIST_HEIGHT = 709;
const dpSearchLine = `<div class="dp-top"><span class="dp-iconbtn">${dpIc('left', 16)}</span>${dpIc('search', 14, 'color:var(--mu)')}<span class="grow">Find a file…</span></div>`;
const dpBackRow = `<div class="dp-row" style="flex:none">${dpIc('left', 16)}<span>Details</span></div>`;
const dpGroup = (label, end = '') => `<div class="row none" style="height:26px;padding:4px 10px 0;font-size:10px;color:var(--mu)"><span class="grow">${label}</span>${end}</div>`;
const dpList = (html) => `<div class="col grow" style="min-height:0;padding:4px 0 8px;overflow:hidden">${html}</div>`;
const dpChanged = (name, folder, added, removed, color = 'warn') => dpFile(name, { color, end: `<span class="grow trunc ph">${folder}</span>${dpStat(added, removed)}` });
TOPICS.push({
  id: 'files', section: 'Agent panel', title: 'The file list', size: 'narrow', rec: 'A',
  ask: 'How should the way back, the search, the folders and the files be set apart?',
  now: 'Files gives the whole panel to the list, as in your picture: “‹ Details” right on top of the search field, then folders and files as one run of equal rows. The five folders whose names start with a dot come first.',
  nowImg: 'img/now-files.png',
  issues: ['Details touches the search field.', 'Nothing separates folders from files.', 'The folders you never open lead the list.'],
  options: [
    { key: 'A', name: 'One line on top, a line between', from: 't3code’s Files panel; the file list in agentZ’s own Workspace',
      desc: 'The way back and the search share the top line, with a rule under it. Then the folders, a thin line, and the files. The dot folders come last among the folders, dimmed. <b>Removes</b> the Details row and the box around the search.',
      good: 'Two clear parts, and nothing new to click.', cost: 'The way back is only the ‹, without its word.',
      mock: () => dpFrame(dpPanelColumn(dpSearchLine + dpList(DP_FOLDERS.map((name) => dpFolder(name)).join('') + DP_HIDDEN.map((name) => dpFolder(name, { dim: true })).join('') + '<div class="dp-split"></div>' + DP_FILES.map((name) => dpFile(name)).join('')), DP_LIST_HEIGHT), { w: 280 }) },
    { key: 'B', name: 'Folders, Files and Hidden', from: 'the panel’s own headings; Zed can hide dot files too',
      desc: 'Details keeps its row, with a rule under it and air around the search. The list has three headings. What starts with a dot is in Hidden, which stays closed until you click it. <b>Removes</b> the dot files from view.',
      good: 'The parts have names, as Running and Chats do in this panel.', cost: 'Three more labels, and .github is a click away.',
      mock: () => dpFrame(dpPanelColumn(`<div class="none" style="border-bottom:1px solid var(--line)">${dpBackRow}</div><div class="dp-search" style="margin:8px 10px 2px">${dpIc('search', 14, 'color:var(--mu)')}<span>Find a file…</span></div>${dpList(dpGroup('Folders') + DP_FOLDERS.map((name) => dpFolder(name)).join('') + dpGroup('Files') + DP_FILES.slice(1).map((name) => dpFile(name)).join('') + dpGroup('Hidden · 6', dpIc('right', 12)))}`, DP_LIST_HEIGHT), { w: 280 }) },
    { key: 'C', name: 'What changed, first', from: 'new',
      desc: 'As A, with the files this thread changed at the top, each with its folder and its lines. <b>Removes</b> the Details row and the box around the search.',
      good: 'The files you open most are the first ones.', cost: 'It repeats what Changes shows, and pushes the folders down.',
      mock: () => dpFrame(dpPanelColumn(dpSearchLine + dpList(dpGroup('Changed') + dpChanged('render.rs', 'crates/app/src/file_ex…', 61, 18) + dpChanged('files.rs', 'crates/app/src/agent_…', 12, 9) + dpChanged('backlog.md', 'docs', 4, 11) + dpGroup('All files') + DP_FOLDERS.map((name) => dpFolder(name)).join('') + DP_HIDDEN.map((name) => dpFolder(name, { dim: true })).join('') + '<div class="dp-split"></div>' + DP_FILES.map((name) => dpFile(name)).join('')), DP_LIST_HEIGHT), { w: 280 }) },
    { key: 'D', name: 'Opened in place', from: 'new, as you asked for terminals',
      desc: 'Files opens under its own row and the rest of the panel stays. The list has room for ten rows and scrolls; the search is on its first line. <b>Removes</b> the Details row: there’s nothing to go back from.',
      good: 'You never lose sight of the panel.', cost: 'Ten rows are few for a project’s tree, and the subthreads get less room.',
      mock: () => dpFrame(dpPanelColumn(dpSection(dpRow('laptop', 'This Mac') + dpRow('editor', 'Open in Zed', dpChevron())) + dpSection(dpRow('branch', 'main', dpChevron()) + dpRow('commit', 'Commit', dpChevron()) + dpRow('changes', 'Changes', dpStat(77, 38)))
        + `<div class="dp-section" style="padding-bottom:6px">${dpRow('folder', 'Files', dpChevron())}<div class="row" style="height:26px;padding:0 10px;gap:6px;font-size:12px;color:var(--ph)">${dpIc('search', 14, 'color:var(--mu)')}Find a file…</div><div class="col" style="height:240px;overflow:hidden;position:relative">${DP_FOLDERS.map((name) => dpFolder(name)).join('')}${DP_HIDDEN.map((name) => dpFolder(name, { dim: true })).join('')}<span style="position:absolute;right:0;top:2px;width:4px;height:108px;border-radius:2px;background:rgba(220,224,229,.18)"></span></div></div>`
        + `<div class="dp-section" style="flex:1;overflow:hidden;--under:var(--panel)"><div class="dp-heading"><span class="grow">Running</span><span class="warnc">1 needs you</span><span class="ph">&nbsp;· 1 working</span></div>${DP_SUBS.slice(0, 2).map((sub) => dpTreeRow(sub, dpDotMark)).join('')}</div>` + dpSection(dpPercentRows(DP_QUIET)), DP_LIST_HEIGHT), { w: 280 }) },
  ],
});

// ---- 5. What moves on subthreads ----------------------------------------------------------------
const dpAgentsMenu = (mark) => `<div class="dp-box" style="width:300px;padding:4px;background:var(--panel);--under:var(--panel)"><div style="font-size:12px;color:var(--mu);height:22px;padding:2px 6px">Subthreads</div>${DP_SUBS.slice(0, 2).map((sub) => `<div class="row" style="height:28px;gap:8px;padding:0 6px;font-size:14px">${mark(sub)}<span class="grow trunc">${sub.title}</span>${sub.state === 'needs' ? dpWord(sub) : '<span class="dp-word">Working</span>'}</div>`).join('')}</div>`;
const dpMarkSheet = (mark, { word, header = '', status = '', headerCap = 'Its header, once it’s open: no mark, as you asked' } = {}) => dpFrame(`<div class="row" style="gap:24px;align-items:flex-start">
  <div class="col none" style="gap:7px">${dpCap('In the main thread')}${dpStartedCard(mark, word)}<span style="height:8px"></span>${dpCap('Its tabs')}${dpTabLine(mark)}<span style="height:8px"></span>${dpCap(headerCap)}${dpHeader(header, status)}<span style="height:8px"></span>${dpCap('Its pane, in Workspace')}${dpPaneHeader(mark)}<span style="height:8px"></span>${dpCap('Workspace’s status line, its list of agents')}${dpAgentsMenu(mark)}</div>
  <div class="col none" style="gap:7px">${dpCap('The agent panel’s list')}${dpRunning(mark, word)}<span style="height:8px"></span>${dpCap('The sidebar, in Workspace')}${dpSideLines(mark, word)}</div></div>`, { w: 864 });
const DP_ARC = 'stroke-dasharray="20 60"';
const dpTurningMark = (sub) => dpMarkOf(sub, sub.state === 'done' ? 15 : 12, sub.state === 'working' ? dpRing('ac', 'opacity=".25"') + dpRing('ac', DP_ARC) : sub.state === 'done' ? '' : dpRing(DP_COLORS[sub.state]));
const dpDotMark = (sub) => dpMarkOf(sub, 16, sub.state === 'working' ? '<span class="dp-sign is-dot" style="background:var(--ac)"></span>' : '');
const dpStillMark = (sub) => dpMarkOf(sub, sub.state === 'done' ? 15 : 12, sub.state === 'done' ? '' : dpRing(DP_COLORS[sub.state]));
const dpBareMark = (sub) => dpMarkOf(sub, 16, '');
const dpBareWord = (sub) => (sub.state === 'working' ? `<span class="dp-word"><b class="ac">Working</b> ${sub.time}</span>` : dpWord(sub));
const dpHalfMark = (sub) => dpMarkOf(sub, 16, sub.state === 'working' ? '<span class="dp-sign" style="background:var(--under,var(--panel))"><svg viewBox="0 0 24 24" style="width:11px;height:11px;color:var(--ac)"><circle cx="12" cy="12" r="9.5" stroke-width="4"/><path d="M12 2.5a9.5 9.5 0 0 0 0 19z" fill="currentColor" stroke="none"/></svg></span>' : '');
DP_NOW['sub-mark'] = () => dpMarkSheet(dpTurningMark, { header: dpTurningMark(DP_SUBS[0]), headerCap: 'Its header, once it’s open', status: `<span class="dp-word"><b class="ac">Working</b> 8m</span><span class="btn sm" style="border-color:var(--line);background:none;margin-left:8px">${dpIc('stop', 12, 'color:var(--mu)')}Stop</span>` });
TOPICS.push({
  id: 'sub-mark', section: 'Subthreads', title: 'What replaces the turning ring', size: 'wide', rec: 'A',
  ask: 'One mark for every place a subthread shows. Nothing turns in any of these.',
  now: 'A blue ring turns round the agent’s icon while a subthread works. It’s one mark, in seven places: the card in the main thread, the agent panel’s list (the lineage), a subthread’s header, its tab, its pane’s header in Workspace, the lines under a thread in Workspace’s sidebar, and the list of agents in Workspace’s status line. Needing you and failing have a still ring in amber or red with a small sign; done has a green check and no ring. The card you get by pointing at a row in the panel has a spinner that stands still; it takes the new mark too.',
  nowImg: 'img/now-sub-mark.png',
  issues: ['With several at work, something turns in every corner of the window.', 'The icon shrinks to 12 px to fit inside the ring.'],
  options: [
    { key: 'A', name: 'The icon, with a still dot', from: 't3code’s subagents; the dot agentZ’s threads already have',
      desc: 'No rings at all. A blue dot at the icon’s corner while it works, and today’s small signs for the rest: ! when it needs you, ✓ done, × failed. <b>Removes</b> the turning ring and the amber and red ones.',
      good: 'The quietest one that still says it works, and the same mark as a thread’s own tab. The icon is back to full size.', cost: 'The dot is small: 7 px.',
      mock: () => dpMarkSheet(dpDotMark) },
    { key: 'B', name: 'The same ring, standing still', from: 'agentZ today',
      desc: 'A full blue ring in place of the turning one; everything else stays. <b>Removes</b> only the movement.',
      good: 'The least change, and the easiest to see.', cost: 'Blue, amber and red rings side by side: more color than A, and the icon stays small.',
      mock: () => dpMarkSheet(dpStillMark) },
    { key: 'C', name: 'Nothing while it works', from: 'new',
      desc: 'Only the icon. The row says “Working 8m” in blue at its end; a sign shows when it needs you or has ended. <b>Removes</b> every ring, and any mark for working.',
      good: 'Nothing to look at until there’s something to do.', cost: 'A tab and a pane’s header have no room for the word, so they don’t say that it works.',
      mock: () => dpMarkSheet(dpBareMark, { word: dpBareWord }) },
    { key: 'D', name: 'A half circle for working', from: 'herdr’s symbols (◐ working, ✓ done)',
      desc: 'As A, with a half-filled circle in place of the dot, as big as the other signs. <b>Removes</b> every ring.',
      good: 'Every state has a shape of its own, so none rests on color.', cost: 'One more sign to learn, and it looks like a progress mark, which it isn’t.',
      mock: () => dpMarkSheet(dpHalfMark) },
  ],
});

// ---- 6. Working, on the sidebar's cards ---------------------------------------------------------
const dpCards = (working) => dpFrame(`<div class="dp-box dp-side">${[
  { p: ['ST', 'g'], project: 'storefront', title: 'Checkout page with pay button', state: working, on: true },
  { p: ['AP', 't'], project: 'api', title: 'Rate limit the coupon endpoint', agent: 'codex', state: dpState('pur', 'Awaiting Input') },
  { p: ['DX', 'p'], project: 'docs', title: 'Write the release notes', state: working },
  { p: ['ST', 'g'], project: 'storefront', title: 'Fix the flaky login test', agent: 'devin', state: dpState('ok', 'Completed') },
  { p: ['AP', 't'], project: 'api', title: 'Move sessions to Redis', time: '3h' },
].map(dpThread).join('')}</div>`, { w: 290 });
DP_NOW['sidebar-working'] = () => dpCards(dpState('ac', 'Working', dpIc('load', 14)));
TOPICS.push({
  id: 'sidebar-working', section: 'Sidebar', title: 'Working, on the sidebar’s cards', size: 'narrow', rec: 'A',
  ask: 'You left this one open: should the spinner beside Working go too? To keep it, pick “None of these”.',
  now: 'A card at work has a small spinner beside Working. Every other state has a still dot. The phone’s list has the same spinner, without the word; it follows what you pick.',
  nowImg: 'img/now-sidebar-working.png',
  options: [
    { key: 'A', name: 'A still dot', from: 'herdr; the other states on agentZ’s cards',
      desc: 'Working gets the dot that Awaiting Input and Completed have. <b>Removes</b> the spinner.',
      good: 'One look for every state, and the same dot as option A for subthreads.', cost: 'Only the color and the word tell it from the others.',
      mock: () => dpCards(dpState('ac', 'Working')) },
    { key: 'B', name: 'A dashed circle that doesn’t turn', from: 't3code’s sidebar',
      desc: 'A 14 px dashed circle in the spinner’s place. <b>Removes</b> the spinner.',
      good: 'A shape of its own, so work in progress stands out from the dots.', cost: 'One more icon.',
      mock: () => dpCards(dpState('ac', 'Working', '<svg viewBox="0 0 24 24" width="14" height="14" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round"><circle cx="12" cy="12" r="10" stroke-dasharray="3.9 3.95"/></svg>')) },
    { key: 'C', name: 'Only the word', from: 'new',
      desc: '“Working” in blue, with nothing before it. <b>Removes</b> the spinner.',
      good: 'The least on the card.', cost: 'The other states keep their dots, so it looks a little different from them.',
      mock: () => dpCards(dpState('ac', 'Working', '')) },
  ],
});

// ---- 7. The dictation button --------------------------------------------------------------------
const DP_SAID = 'Add a promo code field to the checkout page and';
const dpMicStates = ({ idle, listening, waiting }) => dpFrame(`<div class="col" style="gap:7px">${[
  ['Ready', '<span class="ph">Message the agent…</span>', idle, false],
  ['Listening: Send, or Enter, stops it and sends', `${DP_SAID} <span class="ph">keep it after a reload</span><span class="dp-caret"></span>`, listening, true],
  ['Writing the last words down', `${DP_SAID} <span class="ph">keep it after a reload</span>`, waiting, true],
].map(([cap, text, mic, send], i) => `${i ? '<span style="height:8px"></span>' : ''}${dpCap(cap)}${dpComposer({ text, mic, send })}`).join('')}</div>`, { w: 520 });
const DP_STOP = '<span style="width:9px;height:9px;border-radius:2px;background:currentColor"></span>';
const dpMic = (style, { faded = false, inner = dpIc('mic', 14) } = {}) => `<span class="dp-round" style="${style}">${faded ? `<span style="opacity:.4">${inner}</span>` : inner}</span>`;
const DP_OUTLINE = 'border-color:rgba(220,224,229,.2)';
const DP_RED_RING = 'border-color:rgba(208,114,119,.6);background:rgba(208,114,119,.14);color:var(--del)';
const dpLevels = `<span class="dp-round" style="width:auto;padding:0 10px;gap:8px;border-radius:15px;border-color:rgba(208,114,119,.35);background:rgba(208,114,119,.18);color:var(--del)"><span class="dp-levels">${[8, 13, 10, 14, 8].map((height) => `<i style="height:${height}px"></i>`).join('')}</span><span style="width:7px;height:7px;border-radius:1.5px;background:currentColor"></span></span>`;
TOPICS.push({
  id: 'mic', section: 'Composer', title: 'The dictation button', size: 'medium', rec: 'A',
  ask: 'It should read as a button beside Send, in each of its three states.',
  now: 'A microphone on a fill so faint that it reads as a bare icon. While you talk it becomes a wider red pill, with five bars that jump to your voice and a stop square. While the last words are written down it’s a spinner. The context ring before it goes, as you asked, so it isn’t drawn here.',
  nowImg: 'img/now-mic.png',
  issues: ['The button grows as it starts, so what’s beside it moves.', 'Two things move: the bars, then the spinner.'],
  options: [
    { key: 'A', name: 'A plain outline, and nothing moves', from: 'your idea; t3code’s button, which also never changes its size',
      desc: 'A thin ring round the microphone, always 30 px, as Send. Listening, the ring turns red round a stop square. Writing the last words down, the microphone fades until they’re in. Your words appear in the message as you talk, so you still see that it hears you. <b>Removes</b> the jumping bars and the spinner.',
      good: 'Reads as a button, and stays in one place.', cost: 'In a quiet room nothing shows that the microphone picks you up until the first word.',
      mock: () => dpMicStates({ idle: dpMic(DP_OUTLINE), listening: dpMic(DP_RED_RING, { inner: DP_STOP }), waiting: dpMic(DP_OUTLINE, { faded: true }) }) },
    { key: 'B', name: 'An outline, and today’s bars', from: 'agentZ today',
      desc: 'The same outline, and today’s red pill while you talk, with its bars. The microphone fades while the last words are written down. <b>Removes</b> the spinner.',
      good: 'The bars show at once that it hears you.', cost: 'They move, and the button still grows.',
      mock: () => dpMicStates({ idle: dpMic(DP_OUTLINE), listening: dpLevels, waiting: dpMic(DP_OUTLINE, { faded: true }) }) },
    { key: 'C', name: 'A solid circle, as Send', from: 'agentZ’s Send button',
      desc: 'A grey circle beside Send’s, solid red with a stop square while you talk. <b>Removes</b> the jumping bars and the spinner.',
      good: 'The easiest to see.', cost: 'With an empty message, two grey circles look alike, and one of them can’t be pressed.',
      mock: () => dpMicStates({ idle: dpMic('background:rgba(220,224,229,.12);color:var(--t)'), listening: dpMic('background:var(--del);color:#282c33', { inner: DP_STOP }), waiting: dpMic('background:rgba(220,224,229,.12);color:var(--t)', { faded: true }) }) },
  ],
});
