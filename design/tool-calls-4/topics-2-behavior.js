// What opens: two choices every agent's calls are drawn with, also picked before the screens.

const BEHAVIOR = 'What opens';
// Reads from each agent, including Devin's, which come with no lines.
function readViews(agent) {
  const views = [];
  const take = (v) => v.kind === 'read' && v.call.status !== 'failed' && v.body?.type !== 'image' && !views.some((other) => other.subject === v.subject);
  // Devin's reads that came with no lines first, so B shows what it adds.
  for (const call of DATA.runs[agent] || []) { const v = view(call); if (views.length < 2 && take(v) && v.nothingSent && v.now) views.push(v); }
  for (const category of ['read: lines by sed', 'read: a file', 'read: nothing sent']) {
    for (const call of samples(agent, category)) { const v = view(call); if (views.length < 3 && take(v)) views.push(v); }
  }
  return views.slice(0, 3);
}
const readSheet = (ui) => frame(`<div class="cols">${AGENT_IDS.map((agent) => thread(agentHead(agent) + readViews(agent).map((v, i) => drawCall(ui, v, { open: i === 0 || v.nothingSent })).join(''), 540)).join('')}</div>`, { w: 1676, h: 10, style: 'height:auto' });
const nowFile = (v) => v.now && { type: 'file', path: v.path, start: v.now.start, lines: v.now.lines, total: v.now.total, note: 'from the file now', lang: v.lang };

TOPICS.push({
  id: 'reads', section: BEHAVIOR, title: 'What a read opens to', component: true, size: 'wide', rec: 'A',
  ask: 'Every agent’s read should open the same way. What does it show?',
  now: 'Whatever the agent sent: Claude Agent’s numbered lines, Antigravity’s “Showing lines…” and “1: …”, Devin’s “280 lines” or, loaded again, nothing, so it opens to the read’s JSON. Devin’s sed reads open as a command.',
  options: [
    { key: 'A', name: 'The lines; nothing when none came', from: 'October’s build, Zed', desc: 'Every read opens to its lines in the file view. One that got none (Devin’s) has no chevron; its row says how many.',
      ui: { readBody: (v) => v.body || null },
      mock: (ui) => readSheet(ui) },
    { key: 'B', name: 'A, and Devin’s lines from the file', from: 'new (agentZ already reads Devin’s images this way)', desc: 'As A; a read with no lines shows them from the file as it is now, marked so.',
      ui: { readBody: (v) => v.body || nowFile(v) || null },
      mock: (ui) => readSheet(ui) },
    { key: 'C', name: 'Reads don’t open', from: 'tool-calls-2’s first pick', desc: 'A read is a row with its file and range; only an image opens.',
      ui: { readBody: (v) => (v.body?.type === 'image' ? v.body : null) },
      mock: (ui) => readSheet(ui) },
  ],
});

const EMPTY_CATS = ['command: no output', 'search: no results sent', 'search: web', 'edit: no diff', 'skill'];
TOPICS.push({
  id: 'empty', section: BEHAVIOR, title: 'Calls with nothing to show', component: true, size: 'wide', rec: 'A',
  ask: 'A command that printed nothing, a search whose results weren’t sent: what do they open to?',
  now: 'A command that printed nothing has a chevron and opens to nothing (808 of Claude Agent’s, 289 of Devin’s). A call with only its input opens to it as JSON: Devin’s grep and find, skills, Antigravity’s web searches.',
  options: [
    { key: 'A', name: 'No chevron; say so in the row', from: 't3code (“No output.”)', desc: 'They don’t open. A command ends in “no output”; a search says its results weren’t sent.',
      ui: { empty: (v) => (v.kind === 'command' ? { mark: { type: 'none-output', text: 'no output' } } : v.kind === 'search' ? { detail: 'results not sent' } : {}) },
      mock: (ui) => sheet(ui, EMPTY_CATS, { limit: 4 }) },
    { key: 'B', name: 'Open to “No output.” or the input', from: 't3code’s inspector', desc: 'Everything opens: “No output.”, or what the agent passed as name–value lines.',
      ui: { empty: (v) => (v.kind === 'command' ? { html: '<div class="kv dim">No output.</div>' } : { html: `<div class="kv">${Object.entries(v.call.input || {}).slice(0, 5).map(([key, value]) => `<div><b>${esc(key)}</b>${esc(typeof value === 'string' ? value : JSON.stringify(value)).slice(0, 120)}</div>`).join('')}</div>` }) },
      mock: (ui) => sheet(ui, EMPTY_CATS, { limit: 4, open: () => true }) },
  ],
});
