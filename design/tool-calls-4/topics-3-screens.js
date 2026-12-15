// The real thing: your sessions drawn with every pick above. Open a mock full size and click
// rows to open them.

const SCREEN_SECTION = 'From your sessions';
// Every tool each agent ever called in your threads, and every way it came (its variants),
// with how often: from agentZ's copy of every thread, and a replay's exact ACP messages where
// one recorded that way.
const plural = (n, word) => `${n.toLocaleString('en-US')} ${word}${n === 1 ? '' : 's'}`;
function everyTool(agent) {
  const tools = Object.entries(DATA.every?.[agent] || {}).map(([name, variants]) => ({
    name, variants: Object.entries(variants).sort((a, b) => b[1].count - a[1].count),
    count: Object.values(variants).reduce((sum, v) => sum + v.count, 0),
  }));
  return tools.sort((a, b) => b.count - a.count);
}
const HIDDEN_WHY = {
  hook: 'A hook that worked: no row (one that fails shows)',
  plan: 'No row: it updates the plan above the composer',
  'shell-read': 'No row: its command row says “read 3×”',
  'shell-stop': 'No row: its command row says “Stopped”',
  dropped: 'No row: the agent dropped it before it ran',
};
function gallery(ui, open) {
  return frame(`<div class="cols">${AGENT_IDS.map((agent) => {
    const tools = everyTool(agent);
    const total = tools.reduce((sum, t) => sum + t.count, 0);
    return thread(agentHead(agent, `<span class="dim" style="font-weight:400;margin-left:auto">${plural(tools.length, 'tool')}, ${plural(total, 'call')}</span>`) + tools.map((tool) =>
      `<div class="cat" title="${esc(tool.name)}"><span style="text-transform:none;letter-spacing:0" class="mono-t">${esc(tool.name)}</span> · ${plural(tool.count, 'call')}</div>` +
      tool.variants.map(([variant, entry]) => {
        const v = view(entry.sample);
        const note = `<div class="vnote">${esc(variant)} · ${plural(entry.count, 'time')}${entry.sample.from_copy ? ' · from agentZ’s copy' : ''}${entry.not_kept ? ' · seen only in a replayed session' : ''}${v.hidden ? '' : ''}</div>`;
        return note + (v.hidden ? `<div class="none-cell">${esc(HIDDEN_WHY[v.kind] || 'No row')}</div>` : drawCall(ui, v, { open: open(v) }));
      }).join('')).join(''), 560);
  }).join('')}</div>`, { w: 1764, h: 10, style: 'height:auto' });
}
const isBad = (v) => v.marks.some((m) => m.type === 'exit-bad' || m.type === 'failed');

TOPICS.push({
  id: 'gallery', section: SCREEN_SECTION, title: 'Every tool ever called, from each agent', size: 'wide', rec: 'B',
  ask: 'Every tool each agent ever called in your threads, and each way it came, drawn with your picks. Which open by themselves?',
  now: 'Today, approximately, from what agentZ stored of the same calls.', nowUrl: 'today.html#gallery', nowSize: [1764, 1400],
  options: [
    { key: 'A', name: 'All closed', from: 'today', desc: 'Every call starts closed; click to open.', mock: (ui) => gallery(ui, () => false) },
    { key: 'B', name: 'Failures open', from: 'new', desc: 'A call that failed or exited with an error opens by itself, so you see why.', mock: (ui) => gallery(ui, (v) => isBad(v)) },
    { key: 'C', name: 'Edits and failures open', from: 'Zed (its edit cards show their diff)', desc: 'Edits show their diff and failures their output; the rest start closed.', mock: (ui) => gallery(ui, (v) => isBad(v) || v.kind === 'edit') },
  ],
});

// A turn of each agent.
function summary(views) {
  const count = (kind) => views.filter((v) => v.kind === kind).length;
  const parts = [];
  if (count('read')) parts.push(`read ${count('read')} file${count('read') > 1 ? 's' : ''}`);
  if (count('edit')) parts.push(`changed ${count('edit')} file${count('edit') > 1 ? 's' : ''}`);
  if (count('command')) parts.push(`ran ${count('command')} command${count('command') > 1 ? 's' : ''}`);
  if (count('search')) parts.push(`searched ${count('search')} time${count('search') > 1 ? 's' : ''}`);
  const other = views.length - count('read') - count('edit') - count('command') - count('search');
  if (other) parts.push(`${other} other action${other > 1 ? 's' : ''}`);
  const text = parts.join(', ');
  return text.charAt(0).toUpperCase() + text.slice(1);
}
const runHead = (views, open) => { const stat = views.reduce((s, v) => [s[0] + (v.stat?.[0] || 0), s[1] + (v.stat?.[1] || 0)], [0, 0]); const bad = views.filter(isBad).length; return `<div class="r can" onclick="this.parentElement.classList.toggle('open')"><span class="ri">${ic(open ? 'chev-down' : 'chev-right', 'xs')}</span><span class="lab"><span class="trunc">${summary(views)}</span></span>${stat[0] + stat[1] ? `<span class="stat"><b class="ok">+${stat[0]}</b> <b class="del">−${stat[1]}</b></span>` : ''}${bad ? `<span style="font-size:12px;color:#d07277;flex:none">${bad} failed</span>` : ''}</div>`; };
function runs(ui, mode) {
  return frame(`<div class="cols">${AGENT_IDS.map((agent) => {
    const views = runViews(DATA.runs[agent] || []);
    let body;
    if (mode === 'rows') body = views.map((v) => drawCall(ui, v)).join('');
    else if (mode === 'fold') body = `<div class="grp open">${runHead(views, true)}<div class="grp-body">${views.map((v) => drawCall(ui, v)).join('')}</div></div>`;
    else {
      const groups = [['read', 'Read'], ['edit', 'Changed'], ['command', 'Ran'], ['search', 'Searched'], ['other', 'Other']];
      body = groups.map(([kind, verb]) => {
        const members = views.filter((v) => (kind === 'other' ? !['read', 'edit', 'command', 'search'].includes(v.kind) : v.kind === kind));
        if (!members.length) return '';
        const bad = members.filter(isBad).length;
        return `<div class="grp ${kind === 'command' ? 'open' : ''}"><div class="r can" onclick="this.parentElement.classList.toggle('open')"><span class="ri">${ic('chev-right', 'xs')}</span><span class="lab"><span class="verb">${verb}</span><span class="trunc dim">${members.length} ${kind === 'read' || kind === 'edit' ? 'files' : kind === 'command' ? 'commands' : kind === 'search' ? 'times' : 'actions'}</span></span>${bad ? `<span style="font-size:12px;color:#d07277;flex:none">${bad} failed</span>` : ''}</div><div class="grp-body" style="margin-left:14px">${members.map((v) => drawCall(ui, v)).join('')}</div></div>`;
      }).join('');
    }
    return thread(agentHead(agent, `<span class="dim" style="font-weight:400;margin-left:auto">${(DATA.runs[agent] || []).length} calls sent, ${views.length} shown</span>`) + body, 560);
  }).join('')}</div>`, { w: 1764, h: 10, style: 'height:auto' });
}
TOPICS.push({
  id: 'runs', section: SCREEN_SECTION, title: 'A real turn from each agent', size: 'wide', rec: 'B',
  ask: 'Sixteen calls in a row from one real turn of each agent. How does a run read?',
  now: 'Today, approximately: each call’s row as agentZ stored it.', nowUrl: 'today.html#runs', nowSize: [1764, 1000],
  options: [
    { key: 'A', name: 'Every call a row', from: 'Zed', desc: 'The calls one under another, nothing folded.', mock: (ui) => runs(ui, 'rows') },
    { key: 'B', name: 'Folded to a sentence', from: 't3code, today', desc: 'Once the agent writes after it, the run is a sentence with what changed and what failed; it opens to the rows.', mock: (ui) => runs(ui, 'fold') },
    { key: 'C', name: 'Grouped by kind', from: 'new', desc: 'Reads, changes, commands and the rest each fold to a line; commands open.', mock: (ui) => runs(ui, 'group') },
  ],
});

// Seeing what the agent sent.
const jsonHtml = (value) => esc(JSON.stringify(value, null, 2)).replace(/&quot;([^&]*?)&quot;:/g, '<span class="k">"$1"</span>:').replace(/: &quot;(.*?)&quot;(,?)$/gm, ': <span class="s">"$1"</span>$2').replace(/: (-?\d+(?:\.\d+)?)(,?)$/gm, ': <span class="n">$1</span>$2');
const rawCall = () => (DATA.runs.devin || []).find((call) => call.name === 'exec' && call.exit !== null) || DATA.runs.claude[0];
TOPICS.push({
  id: 'raw', section: SCREEN_SECTION, title: 'Seeing exactly what an agent sent', size: 'wide', rec: 'B',
  ask: 'When a row looks wrong, how do you see what the agent really sent?',
  now: 'Nowhere in the app: only the input, as “Input”. Everything in this round was found by loading the sessions again by hand.',
  options: [
    { key: 'A', name: '“What the agent sent” on a row', from: 'Zed’s View Raw Input, new', desc: 'A row’s menu opens a panel tab with that call’s messages, first to last, as JSON.',
      mock: (ui) => { const call = rawCall(); const v = view(call); return frame(`<div class="cols">${thread(drawCall(ui, v) + `<div style="margin:2px 0 0 40px;width:250px;border:1px solid var(--b);border-radius:6px;background:var(--ed);padding:4px;font-size:12px"><div style="padding:4px 8px">Copy command</div><div style="padding:4px 8px;background:var(--hov);border-radius:4px">What the agent sent</div></div>`, 560)}<div style="width:620px;background:var(--ed);border:1px solid var(--b);border-radius:8px;overflow:hidden"><div class="fv-h" style="display:flex;align-items:center;gap:6px;height:30px;padding:0 10px;background:var(--head);font-size:12px;color:var(--mu)">${ic('file', 'xs')}What ${AGENT_NAMES[call.agent]} sent · ${call.acp.length} messages</div><div class="json" style="padding:8px 10px;max-height:560px;overflow:hidden">${call.acp.map(jsonHtml).join('\n\n')}</div></div></div>`, { w: 1230, h: 10, style: 'height:auto' }); } },
    { key: 'B', name: 'An ACP log for the thread', from: 'Zed (dev: Open ACP Logs)', desc: 'Every message between agentZ and the agent, newest last, each opening to its JSON; a row’s menu jumps to its own.',
      mock: () => { const call = rawCall(); const rows = call.acp.map((message, i) => `<div style="padding:3px 8px;${i === 0 ? 'background:var(--hov);border-radius:4px' : ''};display:flex;gap:10px"><span class="dim">← notification</span><span>session/update</span><span style="color:var(--ac)">${esc(message.sessionUpdate)}</span><span class="dim trunc">${esc(message.status || message.title || '')}</span></div>`).join(''); return frame(`<div style="width:900px;background:var(--ed);font:12px/18px Lilex,'IBM Plex Mono',Menlo,monospace;color:var(--t);padding:8px">${'<div style="padding:3px 8px;display:flex;gap:10px"><span class="dim">→ request</span><span>session/prompt</span><span class="dim">#42</span></div>'}${rows}<div class="json" style="margin:6px 8px 0;padding:8px;border-top:1px solid var(--bv)">${jsonHtml(call.acp[0])}</div></div>`, { w: 900, h: 10, style: 'height:auto' }); } },
  ],
});
