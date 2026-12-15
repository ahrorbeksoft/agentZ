// What each real tool call is, read from what its agent sent over ACP (data.js, made by
// make_data.py from the user's sessions), with the picks of tool-calls-3 applied: a command's
// description as its row, the place taken out of it, exit codes, scripts by their first line,
// commands left running joined to their command, links kept, hooks and calls dropped before they
// ran hidden. Topics draw a view with the component picks (`ui`): see render().

const PROJECT = '~/projects/agentZ';
const AGENT_NAMES = { claude: 'Claude Agent', devin: 'Devin', antigravity: 'Antigravity' };
const AGENT_IDS = ['claude', 'devin', 'antigravity'];
const esc = (text) => String(text ?? '').replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/>/g, '&gt;').replace(/"/g, '&quot;');

// A path as the row says it: inside the project or a pasture of it, from there.
function shortPath(path) {
  let p = String(path || '').replace(/^file:\/\//, '').replace(/%20/g, ' ');
  const pasture = p.match(/^~\/Library\/Application Support\/agentZ\/pastures\/[^/]+\/([^/]+)\/(.*)$/);
  if (pasture) return pasture[2];
  if (p.startsWith(PROJECT + '/')) return p.slice(PROJECT.length + 1);
  return p.replace(/^\.\//, '');
}
const placeOf = (path) => {
  const pasture = String(path || '').match(/pastures\/[^/]+\/([^/"]+)/);
  if (pasture) return pasture[1];
  if (!path || path === PROJECT || path === '$PWD' || path === '.') return '';
  return String(path).split('/').filter(Boolean).pop();
};
const words = (name) => {
  const text = String(name).replace(/^mcp__[^_]+__/, '').replace(/^agentz_/, '').replace(/_/g, ' ');
  return text.charAt(0).toUpperCase() + text.slice(1);
};
const textOf = (call) => call.content.filter((part) => part.t === 'text').map((part) => part.text).join('\n');

// A command as typed, without where it ran: `cd <dir> &&`, an ssh's options, the build boxes'
// remote script. Returns the command and the place.
function splitPlace(command, cwd) {
  let rest = String(command || '').trim();
  let place = placeOf(cwd);
  const cd = rest.match(/^cd\s+(?:"([^"]+)"|'([^']+)'|(\S+))\s*(?:&&|;)\s*/);
  if (cd) {
    place = placeOf(cd[1] || cd[2] || cd[3]);
    rest = rest.slice(cd[0].length);
  }
  const ssh = rest.match(/^ssh\s+((?:-\w\s+\S+\s+)*)(?:[\w.-]+@)?([\w.-]+)\s+(['"])([\s\S]*)\3\s*$/);
  if (ssh) {
    place = 'on ' + ssh[2].split('.')[0];
    rest = ssh[4];
  }
  const box = rest.match(/^(?:AZ_BOX=(\w+)\s+)?~\/Library\/Caches\/agentz-task-target\/remote\s+/);
  if (box) {
    place = `on the ${box[1] || 'linux'} box`;
    rest = rest.slice(box[0].length);
  }
  return { command: rest, place: place && !place.startsWith('on ') ? 'in ' + place : place };
}

// Output as printed, without the wrapping each agent adds: Claude Agent's fences and its
// "Exit code 1" line, Antigravity's "Command exited with code 0. Command output:" and CRLFs.
function cleanOutput(text) {
  let out = String(text || '').replace(/\r/g, '');
  let exit = null;
  out = out.replace(/^```\w*\n/, '').replace(/\n?```\s*$/, '');
  const claude = out.match(/^Exit code (\d+)\n?/);
  if (claude) { exit = Number(claude[1]); out = out.slice(claude[0].length); }
  const agy = out.match(/^Command exited with code (\d+)\.\n\n(?:Command output:\n)?/);
  if (agy) { exit = Number(agy[1]); out = out.slice(agy[0].length); }
  return { lines: out.replace(/\n+$/, '') ? out.replace(/\n+$/, '').split('\n') : [], exit };
}

// A read's lines with each agent's numbering taken out: Claude Agent's "12⇥", Antigravity's
// "12: " under its "Showing lines 1-43 of 43" or "Partial read (…)" header.
function readLines(text, fallbackStart) {
  let body = String(text || '').replace(/\r/g, '').replace(/^```\w*\n/, '').replace(/\n?```\s*$/, '');
  let total = null, note = '', start = fallbackStart;
  const showing = body.match(/^Showing lines (\d+)-(\d+) of (\d+)\n/);
  if (showing) { start = Number(showing[1]); total = Number(showing[3]); body = body.slice(showing[0].length); }
  const partial = body.match(/^Partial read \(lines (\d+)-(\d+) of (\d+)\)\.([^\n]*)\n/);
  if (partial) {
    start = Number(partial[1]); total = Number(partial[3]);
    const cut = partial[4].match(/truncated at the (\d+)-byte limit/);
    note = cut ? `cut at ${Math.round(cut[1] / 1024)} KB` : 'partial';
    body = body.slice(partial[0].length);
  }
  const raw = body.split('\n');
  const lines = [];
  let first = null;
  for (const line of raw) {
    const numbered = line.match(/^\s*(\d+)(?:\t|→|: )(.*)$/);
    if (numbered) { if (first === null) first = Number(numbered[1]); lines.push(numbered[2]); } else lines.push(line);
  }
  return { start: first ?? start ?? 1, lines, total, note };
}

const SOFT_EXIT = /^(grep|rg|diff|cmp|test|\[|git diff)\b/;
const langOf = (path) => (/\.(rs)$/.test(path) ? 'rs' : /\.(ts|js|tsx|jsx)$/.test(path) ? 'ts' : /\.(py)$/.test(path) ? 'py' : /\.(json)$/.test(path) ? 'json' : /\.(md)$/.test(path) ? 'md' : 'txt');

function view(call) {
  const v = { call, id: call.id, agent: call.agent, icon: 'hammer', verb: '', subject: '', mono: false, detail: '', marks: [], body: null, links: [], hidden: false, kind: 'other' };
  const input = call.input && typeof call.input === 'object' ? call.input : {};
  const name = call.name || '';
  const text = textOf(call);
  const failed = call.status === 'failed';
  v.links = call.content.filter((part) => part.t === 'link');

  // Calls that aren't shown: hooks that ran fine, calls dropped before they ran, to-dos (the
  // plan bar has them), reads of a command left running (its row has them).
  if (/^Ran hook/.test(call.title)) { v.kind = 'hook'; v.hidden = !failed; v.icon = 'hammer'; v.verb = 'Hook'; v.subject = (call.title.match(/\((\w+)\)?$/) || [])[1] || 'hook'; v.mono = true; if (failed) v.marks.push({ type: 'failed', text: 'Failed' }); return v; }
  if (call.title === 'Terminal' && !Object.keys(input).length && call.kind === 'execute') { v.kind = 'dropped'; v.hidden = true; return v; }
  if (['todo_write', 'TodoWrite', 'update_steps'].includes(name)) { v.kind = 'plan'; v.hidden = true; v.icon = 'list'; v.verb = 'Updated the plan'; return v; }
  if (name === 'get_output' || call.title === 'Read shell') { v.kind = 'shell-read'; v.hidden = true; v.icon = 'terminal'; v.verb = 'Read output of'; v.subject = `shell ${input.shell_id || ''}`; return v; }
  if (name === 'kill_shell' || call.title === 'Kill shell') { v.kind = 'shell-stop'; v.hidden = true; v.icon = 'stop'; v.verb = 'Stopped'; v.subject = `shell ${input.shell_id || ''}`; return v; }

  if (name.startsWith('mcp__') || ['mcp_call_tool', 'call_mcp_tool', 'mcp_list_tools'].includes(name) || /^(agentz:|Calling |Called |MCP Tool)/.test(call.title)) {
    v.kind = 'mcp'; v.icon = 'plug';
    const tool = input.ToolName || (name.startsWith('mcp__') ? name : '') || (call.title.match(/(?:Calling|Called) (\w+)/) || [])[1] || call.title.replace(/^(agentz:|MCP Tool)\s*/, '');
    v.verb = name === 'mcp_list_tools' ? 'Listed the tools of' : ''; v.subject = name === 'mcp_list_tools' ? (input.server_name || 'agentz') : words(tool);
    v.detail = input.ServerName || (name.match(/^mcp__([^_]+)/) || [])[1] || 'agentz';
    if (text) v.body = { type: 'text', lines: text.split('\n') };
    if (failed) v.marks.push({ type: 'failed', text: 'Failed' });
    return v;
  }
  if (/^Read lines/.test(call.title) || (call.kind === 'read' || ['Read', 'read', 'read_file'].includes(name))) {
    v.kind = 'read'; v.icon = 'file';
    const sed = call.title.match(/^Read lines (\d+)-(\d+) in (\S+?)(?:,|$)/);
    const path = sed ? sed[3] : input.file_path || input.Path || call.locations[0]?.path || '';
    v.path = shortPath(path); v.lang = langOf(path);
    v.verb = 'Read'; v.subject = v.path;
    const image = call.content.find((part) => part.t === 'image') || (call.stored?.images && /\.(png|jpe?g)$/i.test(path) && { size: null });
    if (image) { v.icon = 'image'; v.image = image; v.detail = image.size ? `${image.size[0]} × ${image.size[1]}` : 'image'; v.body = { type: 'image', size: image.size, path: v.path }; return v; }
    const start = Number(input.offset || input.StartLine || (sed && sed[1]) || 1);
    const source = sed ? cleanOutput(text).lines.join('\n') : text;
    if (failed && source) {
      v.body = { type: 'text', lines: source.split('\n') };
    } else if (source && !/^\d+ lines?/.test(source) && !/^Showing binary/.test(source)) {
      const read = readLines(source, start);
      v.read = read;
      const end = read.start + read.lines.length - 1;
      v.detail = `lines ${read.start}–${end}` + (read.total ? ` of ${read.total}` : '');
      v.body = { type: 'file', path: v.path, start: read.start, lines: read.lines, total: read.total, note: read.note, lang: v.lang };
    } else {
      const count = (call.stored?.text || '').match(/^(\d+) lines/);
      v.detail = count ? `${count[1]} lines` : input.limit ? `lines ${start}–${start + Number(input.limit) - 1}` : '';
      v.nothingSent = true;
      v.now = call.now_lines;
    }
    if (failed) v.marks.push({ type: 'failed', text: 'Failed' });
    return v;
  }

  if (call.kind === 'edit' || ['Write', 'Edit', 'edit', 'write', 'edit_file', 'write_file'].includes(name)) {
    v.kind = 'edit'; v.icon = 'pen';
    const diffs = call.content.filter((part) => part.t === 'diff');
    const files = new Map();
    for (const diff of diffs) {
      const file = files.get(diff.path) || { path: shortPath(diff.path), lang: langOf(diff.path), isNew: diff.new, hunks: [], added: 0, removed: 0 };
      file.hunks.push(...diff.hunks); file.added += diff.added; file.removed += diff.removed;
      files.set(diff.path, file);
    }
    const list = [...files.values()];
    const path = list[0]?.path || shortPath(input.file_path || input.Path || call.locations[0]?.path || call.title.replace(/^(File|Running edit_file|Edit file|Wrote)\s*/, ''));
    v.verb = list.length && list.every((f) => f.isNew) ? 'Created' : 'Edited';
    v.subject = list.length > 1 ? `${list.length} files` : path; v.mono = list.length <= 1;
    v.stat = list.reduce((s, f) => [s[0] + f.added, s[1] + f.removed], [0, 0]);
    if (list.length) v.body = { type: 'diff', files: list };
    if (failed) v.marks.push({ type: 'failed', text: 'Failed' });
    return v;
  }

  if (call.kind === 'execute' || ['Bash', 'exec', 'run_command'].includes(name)) {
    v.kind = 'command'; v.icon = 'terminal';
    const typed = input.command || input.CommandLine || call.title;
    const { command, place } = splitPlace(typed, call.cwd);
    const lines = command.split('\n');
    const out = cleanOutput(text || (typeof call.output === 'string' ? call.output : call.output?.output) || '');
    const exit = call.exit ?? out.exit ?? (failed ? 1 : null);
    const description = input.description || input.toolSummary;
    if (description) { v.subject = description; } else { v.verb = 'Ran'; v.subject = lines[0]; v.mono = true; }
    if (lines.length > 1) v.more = `+${lines.length - 1} lines`;
    v.place = place;
    v.command = command;
    if (exit && exit !== 0) v.marks.push({ type: lines[0].match(SOFT_EXIT) && exit === 1 ? 'exit-soft' : 'exit-bad', text: `Exit ${exit}` });
    else if (failed) v.marks.push({ type: 'failed', text: 'Failed' });
    v.exit = exit;
    v.noOutput = !out.lines.length;
    v.body = { type: 'terminal', command, script: lines.length > 1 ? lines : null, place, exit, lines: out.lines, lang: /^python/.test(lines[0]) ? 'py' : 'sh' };
    return v;
  }

  if (['grep', 'find_file_by_name', 'Grep', 'Glob', 'search_web', 'WebSearch'].includes(name) || call.kind === 'search') {
    v.kind = 'search'; v.icon = 'search';
    const web = name === 'search_web' || name === 'WebSearch' || / on Web$/.test(call.title);
    const query = input.query || input.pattern || call.title;
    v.verb = web ? 'Searched the web for' : name === 'find_file_by_name' ? 'Found files' : 'Searched for';
    v.subject = query; v.mono = !web;
    if (input.path) v.detail = 'in ' + shortPath(input.path);
    if (text) v.body = { type: 'text', lines: text.split('\n') }; else v.nothingSent = true;
    if (failed) v.marks.push({ type: 'failed', text: 'Failed' });
    return v;
  }

  if (name === 'Skill' || /^(Invoked skill|Load skill)/.test(call.title)) {
    v.kind = 'skill'; v.icon = 'book'; v.verb = 'Used the'; v.subject = input.skill || call.title.replace(/^(Invoked skill|Load skill:)\s*/, ''); v.after = 'skill';
    return v;
  }
  if (name === 'ToolSearch') {
    v.kind = 'tools'; v.icon = 'search';
    const found = [...text.matchAll(/mcp__\w+?__(\w+)/g)].map((m) => words(m[1]));
    v.verb = 'Loaded'; v.subject = found.length ? found.join(', ') : `tools for “${input.query}”`;
    return v;
  }
  if (['AskUserQuestion', 'ask_question'].includes(name)) { v.kind = 'ask'; v.icon = 'chat'; v.verb = 'Asked you'; v.subject = ''; return v; }
  if (['TaskStop', 'manage_task'].includes(name)) { v.kind = 'task'; v.icon = 'stop'; v.verb = 'Stopped a background task'; return v; }
  v.verb = ''; v.subject = call.title || name;
  if (text) v.body = { type: 'text', lines: text.split('\n') };
  if (failed) v.marks.push({ type: 'failed', text: 'Failed' });
  return v;
}

// A run as the thread shows it: hidden calls out, a command's later reads and stop joined to it.
function runViews(calls) {
  const views = calls.map(view);
  let lastCommand = null;
  for (const v of views) {
    if (v.kind === 'command') lastCommand = v;
    if (v.kind === 'shell-read' && lastCommand) lastCommand.reads = (lastCommand.reads || 0) + 1;
    if (v.kind === 'shell-stop' && lastCommand) lastCommand.marks.push({ type: 'stopped', text: 'Stopped' });
  }
  return views.filter((v) => !v.hidden);
}

const sample = (agent, category, index = 0) => DATA.samples[agent]?.[category]?.[index];
const samples = (agent, category) => DATA.samples[agent]?.[category] || [];
