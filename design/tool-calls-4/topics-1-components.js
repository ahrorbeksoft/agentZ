// Components: the parts every tool call is drawn with. Pick these first: every topic after them
// (and every real run) is drawn with the picks. Each option's own mock is a sheet of real calls
// from all three agents.

const SECTION = 'Components';
// The calls a sheet shows, by category, for each agent (first one found).
function pickViews(agent, categories, limit = 7) {
  const out = [];
  for (const category of categories) {
    for (const call of samples(agent, category)) {
      const v = view(call);
      if (!v.hidden) { out.push(v); break; }
    }
    if (out.length >= limit) break;
  }
  return out;
}
const ROW_CATS = ['command: with a description', 'read: a file', 'read: lines by sed', 'command: plain', 'command: starts with cd', 'command: failed', 'edit: one change', 'edit: a new file', 'search: with results', 'search: no results sent', 'mcp: agentZ tool', 'mcp: with links', 'skill', 'tools: ToolSearch', 'command: over ssh', 'command: a script', 'search: web', 'command: no output'];
// A sheet: three columns, one per agent, with the calls drawn by `ui`; `open` picks which open.
function sheet(ui, categories, { open = () => false, limit = 7, w = 540 } = {}) {
  return frame(`<div class="cols">${AGENT_IDS.map((agent) => thread(agentHead(agent) + pickViews(agent, categories, limit).map((v, i) => drawCall(ui, v, { open: open(v, i) })).join(''), w)).join('')}</div>`, { w: w * 3 + 56, h: 10, style: 'height:auto' });
}

// ---------- Row ----------
const chevron = (open) => `<span data-chev class="chev">${ic('chev-down', 'xs').replace('class="i', 'class="i chev-down')}${ic('chev-up', 'xs').replace('class="i', 'class="i chev-up')}</span>`;
const statHtml = (v) => (v.stat && v.stat[0] + v.stat[1] ? `<span class="stat"><b class="ok">+${v.stat[0]}</b> <b class="del">−${v.stat[1]}</b></span>` : '');
const subjectHtml = (v) => (v.subject ? `<span class="${v.mono ? 'mono-t ' : ''}trunc subj">${esc(v.subject)}</span>` : '');
function rowShell(v, { openable, inner, marks = '', cls = '' }) {
  return `<div class="r ${cls} ${openable ? 'can' : ''}"><span class="ri">${ic(v.icon, 'sm')}</span>${inner}${statHtml(v)}${marks}${openable ? chevron() : ''}</div>`;
}
const ROW_CSS = `.m .r{display:flex;align-items:center;gap:6px;min-height:24px;padding:0 4px 0 2px;border-radius:6px;color:var(--row);font-size:13px;min-width:0}
.m .tc .r.can{cursor:pointer} .m .tc .r.can:hover{background:var(--hov)}
.m .r .ri{width:24px;display:inline-flex;justify-content:center;flex:none;color:var(--row)}
.m .r .lab{display:flex;align-items:center;gap:5px;min-width:0;flex:1}
.m .r .verb,.m .r .after{flex:none} .m .r .det{font-size:12px;color:var(--ph);flex:none;max-width:45%;overflow:hidden;text-overflow:ellipsis;white-space:nowrap}
.m .r .chev{display:inline-flex;color:var(--ph);flex:none}`;

TOPICS.push({
  id: 'row', section: SECTION, title: 'A row', component: true, size: 'wide', rec: 'A',
  ask: 'How does one line say what the agent did?',
  now: 'A sentence in one gray: “Read src/…”, “Ran <command>”, with the place, line range and counts dimmer after it. Picked in tool-calls-2; tool-calls-3 put a command’s description in place of the command.',
  options: [
    { key: 'A', name: 'A sentence', from: 't3code, today', desc: 'The verb and what it acted on in the rows’ gray, code in the code font, details dimmer after.',
      ui: { row: (v, o) => rowShell(v, { ...o, inner: `<span class="lab">${v.verb ? `<span class="verb">${esc(v.verb)}</span>` : ''}${subjectHtml(v)}${v.after ? `<span class="after">${esc(v.after)}</span>` : ''}${v.detail ? `<span class="det">${esc(v.detail)}</span>` : ''}</span>` }) },
      css: ROW_CSS,
      mock: (ui) => sheet(ui, ROW_CATS) },
    { key: 'B', name: 'What it touched, first', from: 'new', desc: 'The file, command or description brighter and first; the verb and details after it, dim.',
      ui: { row: (v, o) => rowShell(v, { ...o, inner: `<span class="lab">${v.subject ? `<span class="${v.mono ? 'mono-t ' : ''}trunc" style="color:var(--bright)">${esc(v.subject)}</span>` : `<span class="verb" style="color:var(--bright)">${esc(v.verb)}</span>`}<span class="det">${esc([v.subject ? v.verb.toLowerCase() : '', v.after, v.detail].filter(Boolean).join(' · '))}</span></span>` }) },
      css: ROW_CSS,
      mock: (ui) => sheet(ui, ROW_CATS) },
    { key: 'C', name: 'Verbs in a column', from: 'new', desc: 'The verb in a fixed column, so a run’s files and commands line up.',
      ui: { row: (v, o) => rowShell(v, { ...o, inner: `<span class="lab"><span class="verb" style="width:66px;overflow:hidden;text-overflow:ellipsis;white-space:nowrap;color:var(--ph);font-size:12px">${esc((v.verb || (v.kind === 'command' ? 'Ran' : '')).split(' ')[0])}</span>${v.subject ? subjectHtml(v) : `<span class="trunc">${esc(v.verb.split(' ').slice(1).join(' '))}</span>`}${v.after ? `<span class="after">${esc(v.after)}</span>` : ''}${v.detail ? `<span class="det">${esc(v.detail)}</span>` : ''}</span>` }) },
      css: ROW_CSS,
      mock: (ui) => sheet(ui, ROW_CATS) },
    { key: 'D', name: 'One plain line', from: 'Zed', desc: 'Everything in one tone and font, as Zed shows a tool’s title.',
      ui: { row: (v, o) => rowShell(v, { ...o, inner: `<span class="lab"><span class="trunc" style="color:var(--mu)">${esc([v.verb, v.subject, v.after].filter(Boolean).join(' '))}${v.detail ? ` <span class="dim">(${esc(v.detail)})</span>` : ''}</span></span>` }) },
      css: ROW_CSS,
      mock: (ui) => sheet(ui, ROW_CATS) },
  ],
});

// ---------- Marks ----------
const MARK_CATS = ['command: failed', 'command: no output', 'search: with results', 'edit: no diff', 'command: plain'];
TOPICS.push({
  id: 'marks', section: SECTION, title: 'How a row says it failed', component: true, size: 'wide', rec: 'A',
  ask: 'An exit code, a failure, a stop, no output: how does the row’s end say it?',
  now: 'A red ✕ for a failed call; nothing for a command that exited with an error, since agentZ doesn’t read Devin’s or Antigravity’s exit codes. tool-calls-3 picked the exit code at the row’s end, red for errors and dim for grep’s “nothing found”.',
  options: [
    { key: 'A', name: 'Words', from: 'tool-calls-3’s pick', desc: '“Exit 101” in red, “Exit 1” dim for grep, “Stopped” and “no output” dim.',
      ui: { marks: (marks) => marks.map((m) => `<span style="font-size:12px;flex:none;color:${m.type === 'exit-bad' || m.type === 'failed' ? '#d07277' : 'var(--ph)'}">${esc(m.text)}</span>`).join('') },
      mock: (ui) => sheet(ui, MARK_CATS, { limit: 4 }) },
    { key: 'B', name: 'Icons', from: 't3code', desc: 'A red ✕ for errors, dim signs for the rest; the words on hover.',
      ui: { marks: (marks) => marks.map((m) => `<span title="${esc(m.text)}" style="display:inline-flex;flex:none;color:${m.type === 'exit-bad' || m.type === 'failed' ? '#d07277' : 'var(--ph)'}">${ic(m.type === 'stopped' ? 'stop' : m.type === 'none-output' ? 'slash' : m.type === 'exit-soft' ? 'alert' : 'x', 'xs')}</span>`).join('') },
      mock: (ui) => sheet(ui, MARK_CATS, { limit: 4 }) },
    { key: 'C', name: 'Pills', from: 'new', desc: 'Small tinted pills: red for errors, gray for the rest.',
      ui: { marks: (marks) => marks.map((m) => { const bad = m.type === 'exit-bad' || m.type === 'failed'; return `<span style="font-size:11px;flex:none;padding:0 6px;height:17px;line-height:17px;border-radius:9px;color:${bad ? '#e8a0a6' : 'var(--mu)'};background:${bad ? 'rgba(208,114,119,.18)' : 'rgba(169,175,188,.12)'}">${esc(m.text.toLowerCase())}</span>`; }).join('') },
      mock: (ui) => sheet(ui, MARK_CATS, { limit: 4 }) },
  ],
});

// ---------- Card ----------
const CARD_CATS = ['command: failed', 'read: a file', 'edit: one change'];
TOPICS.push({
  id: 'card', section: SECTION, title: 'What holds an opened call', component: true, size: 'wide', rec: 'A',
  ask: 'Opened, how does a call’s output sit under its row?',
  now: 'The row becomes a card’s header and the output its body (tool-calls-2’s pick, Zed’s card); a failed command’s border is dashed red.',
  options: [
    { key: 'A', name: 'Row and output, one card', from: 'Zed, today', desc: 'Opened, the row is the card’s header; a failed command gets a dashed red border.',
      ui: { card: (row, body, o) => (body ? `<div class="cd ${o.failed && o.kind === 'command' ? 'bad' : ''}"><div class="cd-h">${row}</div><div class="tc-body">${body}</div></div>` : row) },
      css: '.m .tc.open .cd{border:1px solid var(--b);border-radius:7px;overflow:hidden;margin:2px -1px 6px;background:var(--ed)} .m .tc.open .cd.bad{border:1px dashed rgba(208,114,119,.6)} .m .tc.open .cd-h{background:#30343c}',
      mock: (ui) => sheet(ui, CARD_CATS, { open: () => true, limit: 3 }) },
    { key: 'B', name: 'Under a line', from: 'agentZ’s thoughts', desc: 'The output sits indented under the row, after a thin line on its left, with no box.',
      ui: { card: (row, body, o) => `${row}${body ? `<div class="tc-body" style="margin:2px 0 6px 13px;padding-left:16px;border-left:1px solid ${o.failed ? 'rgba(208,114,119,.5)' : 'var(--b)'}">${body}</div>` : ''}` },
      mock: (ui) => sheet(ui, CARD_CATS, { open: () => true, limit: 3 }) },
    { key: 'C', name: 'A block under the row', from: 't3code', desc: 'The row stays a row; the output is its own rounded block under it.',
      ui: { card: (row, body, o) => `${row}${body ? `<div class="tc-body" style="margin:3px 0 8px 30px;border:1px solid ${o.failed ? 'rgba(208,114,119,.45)' : 'var(--bv)'};border-radius:8px;overflow:hidden;background:var(--ed)">${body}</div>` : ''}` },
      mock: (ui) => sheet(ui, CARD_CATS, { open: () => true, limit: 3 }) },
  ],
});

// ---------- File view ----------
const FILE_CATS = ['read: a file', 'read: lines by sed', 'read: a partial read'];
const fileHead = (f, extra = '') => `<div class="fv-h">${ic('file', 'xs')}<span class="mono-t trunc" style="color:var(--t)">${esc(f.path.split('/').pop())}</span><span class="dim">${esc(`lines ${f.start}–${f.start + f.lines.length - 1}${f.total ? ` of ${f.total}` : ''}${f.note ? ` · ${f.note}` : ''}`)}</span><span class="grow"></span>${extra}${ic('copy', 'xs')}</div>`;
const FV_CSS = '.m .fv{background:var(--ed);font:12px/17px Lilex,"IBM Plex Mono",Menlo,monospace;color:var(--t)} .m .fv-h{display:flex;align-items:center;gap:6px;height:28px;padding:0 10px;background:var(--head);color:var(--mu);font:12px "IBM Plex Sans",sans-serif} .m .fv-b{padding:6px 0;max-height:384px;overflow:hidden} .m .fl{display:flex;white-space:pre;padding:0 10px} .m .fl .n{color:#5d636f;text-align:right;flex:none;margin-right:14px}';
const fileLines = (f, numbers) => { const width = String(f.start + f.lines.length).length * 7.3 + 4; return f.lines.slice(0, 22).map((line, i) => `<div class="fl">${numbers ? `<span class="n" style="width:${width}px">${f.start + i}</span>` : ''}<span>${code(line, f.lang) || ' '}</span></div>`).join('') + (f.lines.length > 22 ? `<div class="fl dim">… ${f.lines.length - 22} more lines</div>` : ''); };
TOPICS.push({
  id: 'file-view', section: SECTION, title: 'A file’s lines', component: true, size: 'wide', rec: 'A',
  ask: 'A read, a sed of a file, a script: how do its lines show?',
  now: 'As the agent printed them, in a code block: Claude Agent’s “95⇥…” and Antigravity’s “Showing lines 1-43 of 43 / 1: …” with their numbers in the text. In October these had numbers in a gutter; that went on December 8 with the ACP SDK move.',
  options: [
    { key: 'A', name: 'Header and numbers', from: 'Zed’s editor', desc: 'A header with the file, the lines it got and Copy; the numbers in a gutter; colors.',
      ui: { fileView: (f) => `<div class="fv">${fileHead(f)}<div class="fv-b">${fileLines(f, true)}</div></div>` },
      css: FV_CSS,
      mock: (ui) => sheet(ui, FILE_CATS, { open: () => true, limit: 2 }) },
    { key: 'B', name: 'Numbers, no header', from: 'new', desc: 'Just the lines with their numbers; the row already says which file and lines.',
      ui: { fileView: (f) => `<div class="fv"><div class="fv-b">${fileLines(f, true)}</div></div>` },
      css: FV_CSS,
      mock: (ui) => sheet(ui, FILE_CATS, { open: () => true, limit: 2 }) },
    { key: 'C', name: 'Header, no numbers', from: 't3code', desc: 'A header with the file and range; the lines without numbers, so they copy clean.',
      ui: { fileView: (f) => `<div class="fv">${fileHead(f)}<div class="fv-b">${fileLines(f, false)}</div></div>` },
      css: FV_CSS,
      mock: (ui) => sheet(ui, FILE_CATS, { open: () => true, limit: 2 }) },
  ],
});

// ---------- Command output ----------
const TERM_CATS = ['command: failed', 'command: a script', 'command: starts with cd'];
const TERM_CSS = '.m .tm{background:#282c34;font:12px/17px Lilex,"IBM Plex Mono",Menlo,monospace;color:#c8ccd4} .m .tm-o{padding:6px 10px;white-space:pre;overflow:hidden;max-height:300px} .m .tm-h{display:flex;align-items:center;gap:6px;height:28px;padding:0 10px;background:var(--head);color:var(--mu);font:12px "IBM Plex Sans",sans-serif;min-width:0}';
const outLines = (t) => (t.lines.length ? t.lines.slice(0, 16).map(esc).join('\n') + (t.lines.length > 16 ? `\n<span class="dim">… ${t.lines.length - 16} more lines</span>` : '') : '<span class="dim">No output</span>');
const scriptLines = (t) => (t.script ? `<div style="padding:6px 0;border-bottom:1px solid var(--bv);background:var(--ed)">${t.script.slice(0, 14).map((line, i) => `<div class="fl"><span class="n" style="width:18px;color:#5d636f;margin-right:12px;text-align:right;display:inline-block">${i + 1}</span><span>${hl(line)}</span></div>`).join('')}${t.script.length > 14 ? `<div class="fl dim">… ${t.script.length - 14} more lines</div>` : ''}</div>` : '');
const exitText = (t) => (t.exit ? `<span style="color:#d07277;flex:none;white-space:nowrap">Exit code ${t.exit}</span>` : '');
TOPICS.push({
  id: 'command-output', section: SECTION, title: 'A command’s output', component: true, size: 'wide', rec: 'A',
  ask: 'Opened, how does a command show what it ran and printed?',
  now: 'Zed’s terminal card: a header with the command, its folder, time, exit code if it failed and Copy, over the output. A script shows on one line in that header.',
  options: [
    { key: 'A', name: 'Zed’s card header', from: 'Zed, today', desc: 'The command, where and its exit code in a header over the output; a script’s lines numbered under it.',
      ui: { terminal: (t) => `<div class="tm"><div class="tm-h">${ic('terminal', 'xs')}<span class="mono-t trunc" style="color:var(--t)">${esc(t.command.split('\n')[0])}</span>${t.place ? `<span class="dim" style="flex:none">${esc(t.place)}</span>` : ''}<span class="grow"></span>${exitText(t)}${ic('copy', 'xs')}</div>${scriptLines(t)}<div class="tm-o">${outLines(t)}</div></div>` },
      css: TERM_CSS,
      mock: (ui) => sheet(ui, TERM_CATS, { open: () => true, limit: 2 }) },
    { key: 'B', name: 'The command, then its output', from: 't3code', desc: 'The command as a block with a $, colored; the output under it; the exit code at its foot.',
      ui: { terminal: (t) => `<div class="tm"><div style="padding:6px 10px;background:var(--ed);border-bottom:1px solid var(--bv);white-space:pre-wrap"><span class="dim">$ </span>${(t.script || [t.command]).slice(0, 14).map(hl).join('\n')}</div><div class="tm-o">${outLines(t)}</div>${t.exit ? `<div style="padding:2px 10px 6px;font-size:11px">${exitText(t)}</div>` : ''}</div>` },
      css: TERM_CSS,
      mock: (ui) => sheet(ui, TERM_CATS, { open: () => true, limit: 2 }) },
    { key: 'C', name: 'Output first, facts at the foot', from: 'new', desc: 'Just the output; a dim line under it says the command, where, the exit code, Copy.',
      ui: { terminal: (t) => `<div class="tm"><div class="tm-o">${outLines(t)}</div><div class="tm-h" style="background:transparent;border-top:1px solid var(--bv);height:24px;font-size:11px"><span class="mono-t trunc">$ ${esc(t.command.split('\n')[0])}</span>${t.place ? `<span class="dim" style="flex:none">${esc(t.place)}</span>` : ''}<span class="grow"></span>${exitText(t)}${ic('copy', 'xs')}</div></div>` },
      css: TERM_CSS,
      mock: (ui) => sheet(ui, TERM_CATS, { open: () => true, limit: 2 }) },
  ],
});
