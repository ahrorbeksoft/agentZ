// Tool calls that aren't a file or a command (MCP servers, the agent's own small tools, the web),
// and a turn that failed. Styles are in tool-calls.css. Needs ../board/mock.js and
// ../panels/mock-panels.js only. The base is design/tool-calls-4: a row is a sentence in one gray,
// icons say what failed, what opens is a rounded block under the row, every call a row.

Object.assign(ICONS, {
  'tcx-wrench': '<path d="M14.7 6.3a1 1 0 0 0 0 1.4l1.6 1.6a1 1 0 0 0 1.4 0l3.77-3.77a6 6 0 0 1-7.94 7.94l-6.91 6.91a2.12 2.12 0 0 1-3-3l6.91-6.91a6 6 0 0 1 7.94-7.94l-3.76 3.76z"/>',
  'tcx-blocks': '<path d="M10 21V8a1 1 0 0 0-1-1H4a1 1 0 0 0-1 1v12a1 1 0 0 0 1 1h12a1 1 0 0 0 1-1v-5a1 1 0 0 0-1-1H3"/><rect width="7" height="7" x="14" y="3" rx="1"/>',
  'tcx-book': '<path d="M4 19.5v-15A2.5 2.5 0 0 1 6.5 2H20v20H6.5a2.5 2.5 0 0 1 0-5H20"/>',
  'tcx-retry': '<path d="M21 12a9 9 0 1 1-9-9c2.52 0 4.93 1 6.74 2.74L21 8"/><path d="M21 3v5h-5"/>',
  'tcx-square': '<rect width="12" height="12" x="6" y="6" rx="1.5" fill="currentColor"/>',
  'tcx-up-right': '<path d="M7 17 17 7"/><path d="M7 7h10v10"/>',
});

// ---------- the calls every sheet shares, with what each agent really sends for them ----------
// verb, subj: the sentence. out: what came of it. server: the MCP server. fn: the call as made.
const TCX = {
  tools: { icon: 'tcx-blocks', verb: 'Loaded tools', subj: 'SendMessage, TaskStop', code: true, fn: ['ToolSearch', 'query: "select:SendMessage,TaskStop"'], result: '2 tools' },
  stop: { icon: 'stop', verb: 'Stopped', subj: 'npm run dev', code: true, out: 'ran 4m 12s', fn: ['TaskStop', 'task_id: "b7k2m9xqd"'], result: 'stopped' },
  message: { icon: 'chat', verb: 'Messaged', subj: 'Cart review: also check the empty cart', out: '', fn: ['SendMessage', 'to: "a41f0c", message: "Also check the empty…"'], result: 'queued' },
  monitor: { icon: 'activity', verb: 'Watching', subj: 'failed Stripe payments', out: 'until 14:31', fn: ['Monitor', 'description: "failed Stripe payments"'], result: 'started' },
  query: { icon: 'tcx-wrench', server: 'postgres', name: 'Postgres', verb: 'Ran query', subj: 'select status, count(*), sum(total) from orders group by status', code: true, out: '4 rows', fn: ['postgres.run_query', 'sql: "select status, count(*), sum(total) from orders…"'] },
  issue: { icon: 'tcx-wrench', server: 'linear', name: 'Linear', verb: 'Created issue', subj: 'Pay button does nothing in Safari', out: 'STO-142', fn: ['linear.create_issue', 'title: "Pay button does nothing in Safari", team: "STO"'] },
  docs: { icon: 'tcx-wrench', server: 'stripe', name: 'Stripe', verb: 'Searched docs', subj: 'confirm a payment with the Payment Element', out: '', fn: ['stripe.search_docs', 'query: "confirm a payment with the Payment Element"'] },
  skill: { icon: 'tcx-book', verb: 'Loaded skill', subj: 'frontend-design', code: true, out: '', fn: ['Skill', 'skill: "frontend-design"'], result: 'loaded' },
  web: { icon: 'globe', verb: 'Searched the web for', subj: 'stripe payment element next.js 15', out: '6 results', fn: ['WebSearch', 'query: "stripe payment element next.js 15"'] },
  failed: { icon: 'tcx-wrench', server: 'sentry', name: 'Sentry', verb: 'List issues', subj: 'checkout', out: 'not signed in', failed: true, fn: ['sentry.list_issues', 'project: "checkout"'] },
  running: { icon: 'tcx-wrench', server: 'vercel', name: 'Vercel', verb: 'Getting deployment logs', subj: 'storefront-9f2c', code: true, out: '14s', running: true, fn: ['vercel.get_deployment_logs', 'id: "storefront-9f2c"'] },
  read: { icon: 'eye', verb: 'Read', subj: 'src/app/checkout/page.tsx', code: true },
  edit: { icon: 'pencil', verb: 'Edited', subj: 'src/lib/pay.ts', code: true, tail: '<span class="sm" style="flex:none"><span class="okc">+24</span> <span class="delc">−3</span></span>' },
  test: { icon: 'terminal', verb: 'Ran', subj: 'npm test -- checkout', code: true },
  build: { icon: 'terminal', verb: 'Running', subj: 'npm run build', code: true, running: true },
};

const tcxMark = (server, letter) => `<span class="tcx-mark ${server}">${letter || server[0].toUpperCase()}</span>`;
const tcxSubj = (call) => (call.subj ? `<span class="tcx-subj ${call.code ? 'tcx-code' : ''}">${pnEsc(call.subj)}</span>` : '');
const tcxOut = (call, cls = '') => (call.out ? `<span class="tcx-out ${cls}">${call.out}</span>` : '');
/// A row: `live` runs a shine over its words, `end` goes last, `hover` draws it under the pointer.
function tcxRow(call, { icon, lab, after = '', out = '' }, { live = false, end = '', hover = false } = {}) {
  const mark = call.failed ? `<span class="tcx-bad" title="Failed">${ic('x', 'xs')}</span>` : call.running && !live ? '<span class="tcx-spin"></span>' : '';
  return `<div class="tcx-r ${live ? 'tcx-live' : ''} ${hover ? 'tcx-hov' : ''}"><span class="tcx-ri">${icon}</span><span class="tcx-lab">${lab}</span>${call.tail || ''}${after}${out}${mark}${end}<span class="tcx-chev">${ic('chev-down', 'xs')}</span></div>`;
}
/// A row and the block it opens to. It opens and closes on a click.
const tcxCall = (row, body = '', { open = true } = {}) => `<div class="tcx-call ${body ? 'can' : ''} ${body && open ? 'open' : ''}" ${body ? 'onclick="if(!event.target.closest(\'.tcx-block\'))this.classList.toggle(\'open\')"' : ''}>${row}${body ? `<div class="tcx-block">${body}</div>` : ''}</div>`;
/// `h` is the sheet's measured height: the board and the handoff read it from the mock.
const tcxSheet = (html, h, { w = 680, air = false } = {}) => frame(`<div class="tcx-sheet ${air ? 'air' : ''}">${html}</div>`, h ? { w, h } : { w, h: 10, style: 'height:auto' });
const tcxGrow = '<span class="grow"></span>';

/// Today's look, redrawn from the app's code, for the board's Today view: raw names in one gray,
/// a wrench, and the answer as the agent printed it.
function tcxToday(rows, h, w = 680) {
  const row = ([icon, text, body = '', bad = false]) => `<div class="r"><svg viewBox="0 0 24 24">${ICONS[icon]}</svg><span>${text}</span>${bad ? '<i>✕</i>' : ''}</div>${body ? `<pre>${pnEsc(body)}</pre>` : ''}`;
  const css = 'body{margin:0;background:#282c33;padding:14px 16px;box-sizing:border-box;font:13px "IBM Plex Sans",-apple-system,sans-serif;color:#8b909c;-webkit-font-smoothing:antialiased}.r{display:flex;align-items:center;gap:6px;height:24px;margin-bottom:2px;white-space:nowrap}.r span{overflow:hidden;text-overflow:ellipsis}svg{width:14px;height:14px;margin:0 5px;flex:none;fill:none;stroke:currentColor;stroke-width:2;stroke-linecap:round;stroke-linejoin:round}i{color:#d07277;font-style:normal}code{font:12px "IBM Plex Mono",Menlo,monospace}pre{margin:2px 0 8px 30px;padding:8px 10px;border:1px solid #464b57;border-radius:6px;font:12px/17px "IBM Plex Mono",Menlo,monospace;color:#c8ccd4;white-space:pre-wrap;word-break:break-word;max-height:200px;overflow:hidden}';
  return { nowUrl: `data:text/html;charset=utf-8,${encodeURIComponent(`<!doctype html><style>${css}</style>${rows.map(row).join('')}`)}`, nowSize: [w, h] };
}

// ---------- 1. a row ----------
const TCX_TEN = [TCX.tools, TCX.stop, TCX.message, TCX.monitor, TCX.query, TCX.issue, TCX.skill, TCX.web, TCX.failed, TCX.running];
const tcxTen = (ui) => tcxSheet(TCX_TEN.map((call) => tcxCall(ui.callRow(call))).join(''), 288);
const tcxPlainLab = (call) => `<span>${call.verb}</span>${tcxSubj(call)}`;
const tcxKindIcon = (call) => ic(call.icon, 'sm');
TOPICS.push({
  id: 'call-names', section: 'Tool calls', title: 'A call that isn’t a file or a command', component: true, size: 'wide', rec: 'B',
  ask: 'What does the row say, and where does the server go?',
  now: 'The tool’s raw name and a wrench: “ToolSearch”, “TaskStop”, “cloudflare-mcp: execute”. Files, commands and agentZ’s own tools already read as sentences.',
  issues: ['The row doesn’t say what was stopped, watched, sent or found.', 'A watch that started can show as failed.', 'Every MCP server looks the same.'],
  ...tcxToday([['tcx-wrench', 'ToolSearch'], ['tcx-wrench', 'TaskStop'], ['tcx-wrench', 'SendMessage'], ['tcx-wrench', 'Monitor', '', true], ['tcx-wrench', 'postgres: run_query'], ['tcx-wrench', 'linear: create_issue'], ['tcx-wrench', 'Load skill: frontend-design'], ['globe', 'Search "stripe payment element next.js 15"'], ['tcx-wrench', 'sentry: list_issues', '', true], ['tcx-wrench', 'vercel: get_deployment_logs']], 288),
  options: [
    { key: 'A', name: 'A sentence, the server last', from: 'agentZ’s rows today; t3code', desc: 'What it did, what it acted on, then dimmer the server and what came of it. An MCP tool’s name turns into words: create_issue is “Created issue”.', good: 'Reads like every other row.', cost: 'The server is easy to miss. A tool with an odd name reads oddly, since the words come from its name.',
      ui: { callRow: (call, o) => tcxRow(call, { icon: tcxKindIcon(call), lab: tcxPlainLab(call), after: call.server ? `<span class="tcx-srv">${call.server}</span>` : '', out: tcxOut(call) }, o) },
      mock: tcxTen },
    { key: 'B', name: 'The server’s mark, then the sentence', from: 't3code’s server icons; Claude', desc: 'As A, but an MCP call starts with its server’s icon and name. The agent’s own tools keep plain icons.', good: 'You see at a glance which calls left the agent, and where they went.', cost: 'Some color in a gray list. A server that gives no icon gets its first letter.',
      ui: { callRow: (call, o) => tcxRow(call, { icon: call.server ? tcxMark(call.server) : tcxKindIcon(call), lab: `${call.server ? `<span class="tcx-name">${call.name}</span>` : ''}${tcxPlainLab(call)}`, out: tcxOut(call) }, o) },
      mock: tcxTen },
    { key: 'C', name: 'The call as it was made', from: 'Codex’s “Called server.tool(…)”', desc: 'The real tool name and what it was given, as code, then what came back.', good: 'Exact: nothing is reworded, and any tool works.', cost: 'Reads like code, and an id stays an id: “TaskStop(b7k2m9xqd)” doesn’t say what stopped.',
      ui: { callRow: (call, o) => tcxRow(call, call.fn && (call.server || call.fn) ? { icon: tcxKindIcon(call), lab: `<span class="tcx-subj tcx-code"><span class="tcx-name" style="font-weight:400">${pnEsc(call.fn[0])}</span>(${pnEsc(call.fn[1])})</span>`, out: `<span class="tcx-out bare">${call.running ? call.out : call.result || call.out ? `→ ${call.result || call.out}` : ''}</span>` } : { icon: tcxKindIcon(call), lab: tcxPlainLab(call), out: tcxOut(call) }, o) },
      mock: tcxTen },
    { key: 'D', name: 'What came of it, at the right edge', from: 'Linear’s and Raycast’s lists', desc: 'The sentence at the left; the result, reason or time lined up at the right.', good: 'Run your eye down one edge to see every result.', cost: 'In a wide thread the result is far from its sentence. Files and commands would need the same edge to match.',
      ui: { callRow: (call, o) => tcxRow(call, { icon: tcxKindIcon(call), lab: tcxPlainLab(call), after: `${call.server ? `<span class="tcx-srv">${call.server}</span>` : ''}${tcxGrow}`, out: tcxOut(call, 'bare') }, o) },
      mock: tcxTen },
  ],
});

// ---------- 2. what an MCP call opens to ----------
const TCX_SQL = 'select status, count(*), sum(total)\nfrom orders\nwhere created_at > now() - interval \'30 days\'\ngroup by status';
const TCX_ROWS = [{ status: 'paid', count: 1284, sum: 96410.5 }, { status: 'pending', count: 37, sum: 2918 }, { status: 'refunded', count: 21, sum: 1504.25 }, { status: 'failed', count: 12, sum: 843 }];
const TCX_ISSUE = { id: 'STO-142', title: 'Pay button does nothing in Safari', state: 'Todo', assignee: null, labels: ['bug', 'checkout'], url: 'https://linear.app/storefront/issue/STO-142' };
const TCX_DOC = '## Confirm the payment\n\nCall `stripe.confirmPayment` with the Element and a `return_url`. Stripe sends the customer there once the payment is done.\n\n1. Disable the button while it runs.\n2. Show `error.message` if it comes back with an error.\n3. Check the payment on your server from the webhook, not from the page.\n\n## Handle the return\n…';
TCX.query.body = { request: { sql: TCX_SQL }, answer: TCX_ROWS, shape: 'list', time: '42ms' };
TCX.issue.body = { request: { title: 'Pay button does nothing in Safari', team: 'STO', labels: ['bug', 'checkout'] }, answer: TCX_ISSUE, shape: 'object', time: '610ms' };
TCX.docs.body = { request: { query: 'confirm a payment with the Payment Element' }, answer: TCX_DOC, shape: 'markdown', time: '1.2s' };

const tcxJson = (value) => pnEsc(typeof value === 'string' ? value : JSON.stringify(value, null, 2));
const tcxPre = (text, max) => `<div class="tcx-pre ${max ? 'tcx-fade' : ''}" ${max ? `style="max-height:${max}px"` : ''}>${text}</div>`;
const tcxMd = (max) => `<div class="tcx-md ${max ? 'tcx-fade' : ''}" ${max ? `style="max-height:${max}px"` : ''}><p><b>Confirm the payment</b></p><p>Call <code>stripe.confirmPayment</code> with the Element and a <code>return_url</code>. Stripe sends the customer there once the payment is done.</p><ol><li>Disable the button while it runs.</li><li>Show <code>error.message</code> if it comes back with an error.</li><li>Check the payment on your server from the webhook, not from the page.</li></ol><p><b>Handle the return</b></p></div>`;
const tcxMoney = (n) => n.toLocaleString('en-US', { minimumFractionDigits: 2 });
const tcxKv = (pairs) => `<div class="tcx-kv">${pairs.map(([k, v]) => `<span>${k}</span><span>${v}</span>`).join('')}</div>`;
const tcxIssueKv = () => tcxKv([['Id', 'STO-142'], ['Title', 'Pay button does nothing in Safari'], ['State', 'Todo'], ['Labels', 'bug, checkout'], ['Url', '<span class="tcx-link">linear.app/storefront/issue/STO-142</span>']]);
const tcxRequestPre = (body) => (body.request.sql ? pnEsc(body.request.sql) : Object.entries(body.request).map(([k, v]) => `<span class="tcx-sub">${k}</span> ${pnEsc(Array.isArray(v) ? v.join(', ') : v)}`).join('\n'));
const tcxTab = (i, name, on) => `<span class="t ${on ? 'on' : ''}" onclick="const b=this.closest('.tcx-two');b.dataset.on=${i};b.querySelectorAll('.t').forEach((t,n)=>t.classList.toggle('on',n===${i}))">${name}</span>`;
function tcxTree(value, key = '', open = true) {
  const label = key === '' ? '' : `<i>${pnEsc(key)}:</i> `;
  if (value === null || typeof value !== 'object') return `<div class="leaf">${label}${typeof value === 'string' ? `"${pnEsc(value)}"` : value}</div>`;
  const entries = Object.entries(value);
  const short = (v) => (v === null || typeof v !== 'object' ? String(v).replace(/\s+/g, ' ').replace(/^(.{34}).+$/, '$1…') : '…');
  const hint = Array.isArray(value) ? `[${entries.length}]` : `{${Object.values(value).slice(0, 2).map((v) => pnEsc(short(v))).join(', ')}${entries.length > 2 ? ', …' : ''}}`;
  return `<details ${open ? 'open' : ''}><summary>${label}<i>${hint}</i></summary>${entries.map(([k, v], i) => tcxTree(v, k, open === 'all' || (open === true && Array.isArray(value) && i === 0))).join('')}</details>`;
}
/// The answer drawn by what it is: a list of objects a table, one object its fields, Markdown text.
const tcxDrawn = (body) => (body.shape === 'list'
  ? `<table class="tcx-table"><tr><th>status</th><th class="r">count</th><th class="r">sum</th></tr>${body.answer.map((r) => `<tr><td>${r.status}</td><td class="r">${r.count.toLocaleString('en-US')}</td><td class="r">${tcxMoney(r.sum)}</td></tr>`).join('')}</table>`
  : `<div class="tcx-pad">${body.shape === 'object' ? tcxIssueKv() : tcxMd(140)}</div>`);
const tcxOpenSheet = (ui, h) => tcxSheet([TCX.query, TCX.issue, TCX.docs].map((call) => tcxCall(ui.callRow(call), ui.callBody(call))).join(''), h);
TOPICS.push({
  id: 'call-open', section: 'Tool calls', title: 'What an MCP call opens to', component: true, size: 'wide', rec: 'C',
  ask: 'How do the request and the answer show? Click a row, tab or JSON in the full view.',
  now: 'Only the answer, as the server printed it: usually raw JSON. What the agent asked for isn’t there; it’s in “What the agent sent”, in the row’s menu.',
  issues: ['You can’t see what was asked.', 'JSON is hard to read, and long.'],
  ...tcxToday([['tcx-wrench', 'postgres: run_query', JSON.stringify(TCX_ROWS, null, 2)], ['tcx-wrench', 'linear: create_issue', JSON.stringify(TCX_ISSUE)], ['tcx-wrench', 'stripe: search_docs', TCX_DOC]], 620),
  options: [
    { key: 'A', name: 'The answer in words', from: 'agentZ’s own tools today', desc: 'The answer’s fields as lines, a list one item a line. “Request” at the foot unfolds what was asked.', good: 'Quiet, and the same as agentZ’s own tools.', cost: 'Numbers in a list don’t line up. The request takes a second click.',
      ui: { callBody: (call) => { const b = call.body; return `<div class="tcx-pad">${b.shape === 'list' ? b.answer.map((r) => `<div class="tcx-line"><span class="n">${r.status}</span><span class="d">count ${r.count.toLocaleString('en-US')} · sum ${tcxMoney(r.sum)}</span></div>`).join('') : b.shape === 'object' ? tcxIssueKv() : tcxMd(140)}</div><div class="tcx-fold tcx-rule"><div class="tcx-foot" style="cursor:pointer" onclick="this.parentNode.classList.toggle('open')">${ic('chev-right', 'xs')}Request</div><div class="in" style="padding:0 12px 8px 32px">${tcxPre(tcxRequestPre(b))}</div></div>`; } },
      mock: (ui) => tcxOpenSheet(ui, 610) },
    { key: 'B', name: 'Two tabs: Answer, Request', from: 'Postman; Chrome’s Network panel', desc: 'The answer first and the request a tab away, both as sent, with Copy.', good: 'One height for both, and nothing is reworded.', cost: 'Never both at once, and JSON stays JSON.',
      ui: { callBody: (call) => { const b = call.body; return `<div class="tcx-two" data-on="0"><div class="tcx-tabs">${tcxTab(0, 'Answer', true)}${tcxTab(1, 'Request', false)}${tcxGrow}<span class="xs">${b.time}</span>${ibtn('copy', 'sm')}</div><div class="b b0 tcx-pad">${b.shape === 'markdown' ? tcxMd(140) : tcxPre(tcxJson(b.answer), 144)}</div><div class="b b1 tcx-pad">${tcxPre(tcxRequestPre(b))}</div></div>`; } },
      mock: (ui) => tcxOpenSheet(ui, 711) },
    { key: 'C', name: 'The request, then the answer drawn by its shape', from: 'TablePlus; Raycast; new', desc: 'What was asked on top. Under it a list is a table, one thing is its fields, Markdown is text. “JSON” switches to the answer as sent.', good: 'Easiest to read, with the raw answer one click away.', cost: 'The most to build. A table with many columns scrolls sideways.',
      ui: { callBody: (call) => { const b = call.body; const long = b.request.sql; return `<div class="tcx-shape"><div class="tcx-pad row" style="align-items:flex-start;gap:10px"><div class="grow">${tcxPre(tcxRequestPre(b))}</div><span class="tcx-toggle" onclick="this.closest('.tcx-shape').classList.toggle('json')">${b.shape === 'markdown' ? 'Raw' : 'JSON'}</span></div><div class="tcx-rule drawn">${tcxDrawn(b)}</div><div class="tcx-rule raw tcx-pad">${tcxPre(tcxJson(b.answer))}</div></div>`; } },
      mock: (ui) => tcxOpenSheet(ui, 740) },
    { key: 'D', name: 'A tree that folds', from: 'Chrome’s Network preview', desc: 'The request and the answer as two trees; each level opens on a click.', good: 'Any answer fits, however big, and you open only what you need.', cost: 'More clicks, and it reads like code. Markdown shows as one long string unless it’s drawn as text, as here.',
      ui: { callBody: (call) => { const b = call.body; return `<div class="tcx-tree">${tcxTree(b.request, 'request', call === TCX.query ? true : 'x')}${b.shape === 'markdown' ? '' : tcxTree(b.answer, 'answer', b.shape === 'object' ? 'x' : true)}</div>${b.shape === 'markdown' ? `<div class="tcx-rule tcx-pad">${tcxMd(140)}</div>` : ''}`; } },
      mock: (ui) => tcxOpenSheet(ui, 798) },
    { key: 'E', name: 'Like a command', from: 'tool-calls-4’s command block; t3code', desc: 'The request as the line that was run, then the answer as printed, then how long it took.', good: 'One look for everything that runs. The least to build.', cost: 'The answer is still JSON, and a long one is cut until you scroll the block.',
      ui: { callBody: (call) => { const b = call.body; return `<div class="tcx-pad">${tcxPre(`<span class="tcx-sub">›</span> ${call.fn[0]}\n${tcxRequestPre(b).split('\n').map((l) => `  ${l}`).join('\n')}`)}</div><div class="tcx-rule tcx-pad">${b.shape === 'markdown' ? tcxMd(140) : tcxPre(tcxJson(b.answer), 144)}</div><div class="tcx-foot tcx-rule">Took ${b.time}</div>`; } },
      mock: (ui) => tcxOpenSheet(ui, 954) },
  ],
});

// ---------- 3. what the small ones open to ----------
const TCX_FIVE = [TCX.stop, TCX.monitor, TCX.tools, TCX.message, TCX.skill];
const TCX_MESSAGE = 'Also check the empty cart: the total should read $0.00, and the pay button should be off. Tell me which test covers it.';
const tcxFive = (ui, bodies, h, calls = TCX_FIVE) => tcxSheet(calls.map((call, i) => tcxCall(ui.callRow(call), bodies[i])).join(''), h);
const tcxEvent = (time, text) => `<div class="tcx-line"><span class="d tcx-out bare" style="width:36px">${time}</span><span class="tcx-code d" style="color:#c8ccd4">${text}</span></div>`;
TOPICS.push({
  id: 'call-small-open', section: 'Tool calls', title: 'What the small calls open to', size: 'wide', rec: 'A',
  ask: 'Stopping a command, a watch, loading tools, a message, a skill.',
  now: 'The answer as sent: TaskStop and SendMessage open to one line of JSON, Monitor to instructions written for the agent, ToolSearch to “Tool: SendMessage”, a skill to “Launching skill: …” or nothing.',
  issues: ['The message that was sent, or what’s being watched, isn’t shown.', 'The text is written for the agent, not for you.', 'Claude often doesn’t send us a message’s text (20 of 22 in your threads). Those rows can only say a message was sent, whatever you pick.'],
  ...tcxToday([['tcx-wrench', 'TaskStop', '{"message":"Successfully stopped task: b7k2m9xqd (npm run dev)","task_id":"b7k2m9xqd","task_type":"local_bash","command":"npm run dev"}'], ['tcx-wrench', 'Monitor', 'Monitor started (task b3n8w1rtz, expires in 30m unless the source ends first; you get one notice at expiry — re-arm if you still need the watch). You will be notified on each event. Keep working — do not poll or sleep.', true], ['tcx-wrench', 'ToolSearch', 'Tool: SendMessage\n\nTool: TaskStop'], ['tcx-wrench', 'SendMessage', '{"success":true,"message":"Message queued for delivery to a41f0c at its next tool round."}'], ['tcx-wrench', 'Load skill: frontend-design', 'Launching skill: frontend-design']], 470),
  options: [
    { key: 'A', name: 'The one thing worth seeing', from: 'tool-calls-4’s command block; new', desc: 'Each opens to its own thing: the command and its last lines, the watch and what it saw, the tools, the message, what the skill is for.', good: 'Answers the question you opened it with.', cost: 'Five small views to build. A tool or skill agentZ doesn’t know shows its name only, a watch’s events show only if the agent reports them, and a message we didn’t get the text of doesn’t open.',
      mock: (ui) => tcxFive(ui, [
        `<div class="tcx-pad">${tcxPre('<span class="tcx-sub">$</span> npm run dev')}</div><div class="tcx-rule tcx-pad">${tcxPre('✓ Compiled /checkout in 812ms\nGET /checkout 200 in 41ms\nPOST /api/orders 201 in 96ms')}</div>`,
        `<div class="tcx-pad">${tcxPre('<span class="tcx-sub">$</span> stripe listen --events payment_intent.payment_failed')}</div><div class="tcx-rule tcx-pad" style="padding:5px 12px">${tcxEvent('14:04', 'payment_failed  card_declined  $48.00')}${tcxEvent('14:09', 'payment_failed  expired_card  $112.50')}</div>`,
        `<div class="tcx-pad" style="padding:5px 12px"><div class="tcx-line"><span class="n tcx-code">SendMessage</span><span class="d">Sends a message to a subagent that’s still open</span></div><div class="tcx-line"><span class="n tcx-code">TaskStop</span><span class="d">Stops a command left running in the background</span></div></div>`,
        `<div class="tcx-pad tcx-md">${TCX_MESSAGE}</div>`,
        `<div class="tcx-pad"><div class="tcx-md">Designs and builds web pages with a clear style of their own.</div><div class="tcx-link" style="margin-top:4px">~/.agents/skills/frontend-design/SKILL.md</div></div>`,
      ], 585) },
    { key: 'B', name: 'They don’t open; the row says it all', from: 'tool-calls-4, for calls with nothing to show', desc: 'No chevron. The row holds what fits: the command and its time, the watch and its count, the start of the message.', good: 'The cleanest: five lines, nothing to unfold.', cost: 'The last lines, the events, the rest of the message and the skill’s text are only in “What the agent sent”.',
      mock: (ui) => tcxFive(ui, ['', '', '', '', ''], 158, TCX_FIVE.map((call) => (call === TCX.monitor ? { ...call, out: '2 events · until 14:31', result: '2 events' } : call))) },
    { key: 'C', name: 'The same facts sheet for all', from: 'Raycast’s details; agentZ’s own tools', desc: 'Every one opens to a short list: a name dim at the left, its value at the right.', good: 'One view to build, and every call looks alike.', cost: 'A command’s output and a long message sit badly in a column, so only the last line shows. A message we didn’t get the text of has nothing to list.',
      mock: (ui) => tcxFive(ui, [
        [['Command', '<span class="tcx-code">npm run dev</span>'], ['Ran for', '4m 12s'], ['Last line', '<span class="tcx-code">POST /api/orders 201 in 96ms</span>']],
        [['Watching', '<span class="tcx-code">stripe listen --events payment_intent.payment_failed</span>'], ['Until', '14:31, or when it ends'], ['Seen', '2 events, the last at 14:09']],
        [['Asked for', '<span class="tcx-code">SendMessage, TaskStop</span>'], ['Found', 'Both']],
        [['To', 'Cart review, a subagent'], ['Message', `<span style="white-space:normal">${TCX_MESSAGE}</span>`]],
        [['Skill', '<span class="tcx-code">frontend-design</span>'], ['For', 'Web pages with a clear style of their own'], ['File', '<span class="tcx-link">~/.agents/skills/frontend-design/SKILL.md</span>']],
      ].map((pairs) => `<div class="tcx-pad">${tcxKv(pairs)}</div>`), 582) },
    { key: 'D', name: 'A way to the thing it’s about', from: 'Linear’s linked issues; new', desc: 'Opens to a card of the command, subagent or skill it acted on, as it is now. Show jumps to its own row, where the output is.', good: 'The output or conversation stays in one place, always up to date.', cost: 'You leave the row you were on. Loaded tools have nowhere to go, so they don’t open, and the message itself is in the subagent’s conversation.',
      mock: (ui) => { const target = (icon, name, info, go) => `<div class="tcx-target">${icon}${name}<span class="sm ph">${info}</span>${tcxGrow}<span class="tcx-link sm">${go}${ic('tcx-up-right', 'xs')}</span></div>`; return tcxFive(ui, [
        target(ic('terminal', 'sm'), '<span class="tcx-code">npm run dev</span>', 'stopped after 4m 12s', 'Show'),
        target('<span class="tcx-dot"></span>', '<span class="tcx-code trunc">stripe listen --events payment_failed</span>', '2 events · 22m left', 'Show'),
        '',
        target(glyph('claude', 'sm'), '<span>Cart review</span>', 'working · 2m 08s', 'Open'),
        target(ic('tcx-book', 'sm'), '<span>SKILL.md</span>', '~/.agents/skills/frontend-design', 'Open'),
      ], 354); } },
  ],
});

// ---------- 4. while a call runs ----------
const tcxClock = (from, pre = '') => `<span class="tcx-clock" style="--tcx-from:${from}">${pre}</span>`;
const tcxStop = `<span class="tcx-stop">${ic('tcx-square', 'xs')}Stop</span>`;
const TCX_BUILD = ['Creating an optimized production build ...', '✓ Compiled successfully in 41s', 'Linting and checking types ...', 'Collecting page data ...', 'Generating static pages (12/38)', 'Generating static pages (24/38)', 'Generating static pages (31/38)', 'Generating static pages (38/38)', 'Finalizing page optimization ...'];
const tcxRunning = () => ({ build: { ...TCX.build, out: tcxClock(12, '1m ') }, logs: { ...TCX.running, out: tcxClock(9) }, web: { ...TCX.web, verb: 'Searching the web for', out: tcxClock(2), running: true } });
const tcxTicker = (lines) => `<div class="tcx-ticker"><div>${lines.map((l) => `<div class="tcx-pre">${l}</div>`).join('')}</div></div>`;
TOPICS.push({
  id: 'call-live', section: 'Tool calls', title: 'While a call runs', size: 'wide', rec: 'B',
  ask: 'A long command, a slow MCP call and a web search. The mocks move.',
  now: 'The row says “Running …” with a small spinner at its end. In a turn that’s still going, the last step is one line whose words shine. No time anywhere; a command’s output and its Stop show once you open it. What’s left running after a turn has its own line at the end, with a time and Stop.',
  issues: ['A build stuck for ten minutes looks like one that just started.'],
  ...tcxToday([['terminal', 'Running <code>npm run build</code> ◌'], ['tcx-wrench', 'vercel: get_deployment_logs ◌'], ['globe', 'Search "stripe payment element next.js 15" ◌']], 110),
  options: [
    { key: 'A', name: 'A shine and a clock', from: 't3code; agentZ’s live line', desc: 'The words shine and the time counts up. Stop comes on hover.', good: 'One line per call, and nothing jumps when it ends.', cost: 'You still open it to see how far it got. Stop shows only where the agent can stop a single call.',
      mock: (ui) => { const r = tcxRunning(); return tcxSheet(`${tcxCall(ui.callRow(r.build, { live: true, hover: true, end: tcxStop }))}${tcxCall(ui.callRow(r.logs, { live: true }))}${tcxCall(ui.callRow(r.web, { live: true }))}`, 106); } },
    { key: 'B', name: 'And its last line under it', from: 'Claude Code; Codex', desc: 'As A, with one dim line under the row: the last thing it printed, changing in place. It goes when the call ends.', good: 'Tells working from stuck without opening anything.', cost: 'Rows below move up one line as it ends. MCP calls and searches have a second line only if the agent passes on their progress; most don’t yet.',
      mock: (ui) => { const r = tcxRunning(); return tcxSheet(`${tcxCall(ui.callRow(r.build, { live: true, hover: true, end: tcxStop }))}${tcxTicker(TCX_BUILD.slice(3, 8))}${tcxCall(ui.callRow(r.logs, { live: true }))}<div class="tcx-said">Page 3 of 8</div>${tcxCall(ui.callRow(r.web, { live: true }))}`, 146); } },
    { key: 'C', name: 'A small window on the output', from: 'Warp; Cursor’s terminal', desc: 'A running command shows its last five lines as they come, then folds to its row when it ends.', good: 'You follow a build as you would in a terminal.', cost: 'Takes six lines, and the thread jumps as it folds. Only commands have output to show.',
      mock: (ui) => { const r = tcxRunning(); return tcxSheet(`<div class="tcx-call open">${ui.callRow(r.build, { live: true, end: tcxStop })}<div class="tcx-block"><div class="tcx-window"><div>${TCX_BUILD.map((l) => `<div class="tcx-pre">${l}</div>`).join('')}</div></div></div></div>${tcxCall(ui.callRow(r.logs, { live: true }))}${tcxCall(ui.callRow(r.web, { live: true }))}`, 219); } },
    { key: 'D', name: 'Docked over the composer', from: 'Zed’s activity bar', desc: 'What runs sits over the composer with its time and Stop, however far you’ve scrolled. Its row stays in the thread, with a spinner.', good: 'Stop is always in the same place.', cost: 'One more bar beside the queue and subthreads there, and each call shows twice. Stop only where the agent can stop a single call.',
      mock: (ui) => { const r = tcxRunning(); const still = (call) => tcxCall(ui.callRow({ ...call, out: '' })); return tcxSheet(`${still(r.build)}${still(r.logs)}${still(r.web)}<div style="height:18px"></div><div class="tcx-dock">${ui.callRow(r.build, { live: true, end: `${tcxGrow}${tcxStop}` })}${ui.callRow(r.logs, { live: true, end: `${tcxGrow}${tcxStop}` })}${ui.callRow(r.web, { live: true, end: `${tcxGrow}${tcxStop}` })}</div>${pnComposer()}`, 298); } },
    { key: 'E', name: 'A bar from last time', from: 'GitHub’s merge queue; new', desc: 'A command you’ve run in this project before gets a thin bar filled by how long it took last time, and “about 40s left”.', good: 'Says whether to wait or go do something else.', cost: 'A guess: a cold cache makes it wrong, and past its time the bar just waits at the end. First runs, MCP calls and searches get only the clock.',
      mock: (ui) => { const r = tcxRunning(); return tcxSheet(`${tcxCall(ui.callRow({ ...r.build, out: `${r.build.out} · about 40s left` }, { live: true, hover: true, end: tcxStop }))}<div class="tcx-bar"><i></i></div>${tcxCall(ui.callRow(r.logs, { live: true }))}${tcxCall(ui.callRow(r.web, { live: true }))}`, 114); } },
  ],
});

// ---------- 5. calls that say nothing to a person ----------
const TCX_SMALL = {
  load: { icon: 'tcx-blocks', verb: 'Loaded tools', subj: 'Monitor, TaskStop', code: true, fn: ['ToolSearch', 'query: "select:Monitor,TaskStop"'], result: '2 tools' },
  list: { icon: 'tcx-blocks', verb: 'Listed the tools of', subj: 'linear', fn: ['ListTools', 'server: "linear"'], result: '23 tools' },
  check: { icon: 'terminal', verb: 'Checked on', subj: 'npm test -- checkout', code: true, fn: ['task_status', 'id: "b3n8w1"'], result: 'running' },
  wait: { icon: 'clock', verb: 'Waited for', subj: 'npm test -- checkout', code: true, out: '2m 05s', fn: ['background_wait', 'id: "b3n8w1"'], result: 'ended' },
};
const TCX_TURN = [TCX.read, TCX_SMALL.load, TCX.edit, TCX.test, TCX_SMALL.check, TCX_SMALL.wait, TCX_SMALL.check, TCX_SMALL.list, TCX.issue];
const tcxIsSmall = (call) => Object.values(TCX_SMALL).includes(call);
const tcxTurn = (rows, h) => tcxSheet(`<div class="pn-meta" style="height:24px;padding-left:4px">Worked for 3m 41s ${ic('chev-down', 'xs')}</div>${rows}<div class="tcx-md" style="padding:8px 4px 0"><p>The pay button now sends the order, and the checkout tests pass. I filed the Safari problem as STO-142.</p></div>`, h);
const tcxDim = (call, lead = '') => `<div class="tcx-dim">${lead}<span>${call.verb}</span><span class="${call.code ? 'tcx-code' : ''}">${call.subj}</span>${call.out ? `<span>· ${call.out}</span>` : ''}</div>`;
/// The turn's rows with each run of small calls handed to `fold`, and the call after it.
function tcxGrouped(ui, fold) {
  const out = [];
  let run = [];
  for (const call of TCX_TURN) {
    if (tcxIsSmall(call)) { run.push(call); continue; }
    out.push(fold(run, call));
    run = [];
  }
  return out.join('');
}
TOPICS.push({
  id: 'housekeeping', section: 'Tool calls', title: 'Calls that say nothing to you', size: 'wide', rec: 'D',
  ask: 'Loading or listing tools, checking on a command again, waiting for one: do they show?',
  now: 'Each is a row like any other: “ToolSearch”, “Run manage_task”, “Listed MCP tools for linear”. Devin’s “Read shell” already joins its command’s row (tool-calls-3), and hooks that ran fine are hidden.',
  issues: ['ToolSearch alone made 179 rows in 220 of your threads.'],
  ...tcxToday([['eye', 'Read <code>src/app/checkout/page.tsx</code>'], ['tcx-wrench', 'ToolSearch'], ['pencil', 'Edited <code>src/lib/pay.ts</code>'], ['terminal', 'Ran <code>npm test -- checkout</code>'], ['tcx-wrench', 'Run manage_task'], ['tcx-wrench', 'Run manage_task'], ['tcx-wrench', 'Run manage_task'], ['tcx-wrench', 'Listed MCP tools for linear'], ['tcx-wrench', 'linear: create_issue']], 262),
  options: [
    { key: 'A', name: 'A row like the rest', from: 'today; tool-calls-4’s “every call a row”', desc: 'Every one is a full row, in the words picked above.', good: 'Nothing is left out.', cost: 'The four rows that matter sit among five that don’t.',
      mock: (ui) => tcxTurn(TCX_TURN.map((call) => tcxCall(ui.callRow(call))).join(''), 318) },
    { key: 'B', name: 'A smaller, dimmer line', from: 'Linear’s activity list', desc: 'Still one line each, but smaller, dimmer and without an icon.', good: 'Everything is there, and your eye skips it.', cost: 'Saves almost no height. Two sizes of row in one list, and small gray text is harder to read.',
      mock: (ui) => tcxTurn(TCX_TURN.map((call) => (tcxIsSmall(call) ? tcxDim(call) : tcxCall(ui.callRow(call)))).join(''), 298) },
    { key: 'C', name: 'Folded into one line', from: 'Cursor’s “Explored”; Claude Code', desc: 'Small calls in a row fold into one dim line where they happened. A click lists them.', good: 'Short, in order, and nothing is lost.', cost: 'One more thing that folds. A single small call still takes a line.',
      mock: (ui) => tcxTurn(tcxGrouped(ui, (run, call) => `${run.length === 1 ? tcxDim(run[0]) : run.length ? `<div class="tcx-fold"><div class="tcx-dim" onclick="this.parentNode.classList.toggle('open')"><span>${run.length} small steps, waited 2m 05s</span>${ic('chev-right', 'xs')}</div><div class="in">${run.map((c) => tcxDim(c)).join('')}</div></div>` : ''}${tcxCall(ui.callRow(call))}`), 232) },
    { key: 'D', name: 'Hidden, unless one fails', from: 'agentZ’s hooks and Read shell (tool-calls-3)', desc: 'They make no row. While one runs, the live line still says it (“Waiting for npm test”); one that fails is a row.', good: 'A turn reads as what was done.', cost: 'Once they’re done, nothing in the thread says they happened, and you can’t open them or see what the agent sent for them.',
      mock: (ui) => tcxTurn(tcxGrouped(ui, (run, call) => tcxCall(ui.callRow(call))), 188) },
    { key: 'E', name: 'A count on the next row', from: 'new', desc: 'They hide behind a small “+4” at the end of the row they led to. A click lists them there.', good: 'No lines of their own, yet still there.', cost: 'A new sign to learn, and a check on a test ends up on an unrelated row.',
      mock: (ui) => tcxTurn(tcxGrouped(ui, (run, call) => `<div class="tcx-fold">${ui.callRow(call, { end: run.length ? `<span class="tcx-plus" onclick="this.closest('.tcx-fold').classList.toggle('open')">+${run.length}</span>` : '' })}<div class="in" style="padding:0 0 4px">${run.map((c) => tcxDim(c)).join('')}</div></div>`), 188) },
  ],
});

// ---------- 6. web searches and pages ----------
const TCX_PAGES = [
  ['stripe', 'S', 'Accept a payment with the Payment Element', 'docs.stripe.com', 'Build a checkout form that takes cards and wallets.'],
  ['next', 'N', 'Forms and mutations in the App Router', 'nextjs.org', 'Use server actions to send a form and show its state.'],
  ['git', 'G', 'stripe-samples/nextjs-payment-element', 'github.com', 'A sample checkout with Next.js 15 and the Element.'],
  ['mdn', 'M', 'Payment Request API', 'developer.mozilla.org', 'How a browser asks for a payment, and where it works.'],
  ['web', 'W', 'Stripe with React 19, step by step', 'webcraft.example', 'Loading Stripe once and keeping the form in place.'],
  ['next', 'V', 'Checkout pages on the edge', 'vercel.com', 'Where to run the order route, and what it costs.'],
];
const tcxPage = ([cls, letter, title, site], end = '') => `<div class="tcx-page">${tcxMark(cls, letter)}<span class="n">${title}</span><span class="d">${site}</span>${tcxGrow}${end}</div>`;
const TCX_FETCH = { icon: 'globe', verb: 'Read', subj: 'docs.stripe.com/payments/payment-element', code: true, fn: ['WebFetch', 'url: "https://docs.stripe.com/payments/payment-element"'], out: '' };
const tcxPageText = (max, title = true) => `<div class="tcx-md tcx-fade" style="max-height:${max}px">${title ? '<p><b>Accept a payment with the Payment Element</b></p>' : ''}<p>The Payment Element is a form that takes cards, wallets and bank payments in one place. Create a PaymentIntent on your server, pass its <code>client_secret</code> to the page, then mount the Element.</p><p>Keep the secret out of logs and addresses: anyone who has it can finish the payment. The next step is to confirm it.</p></div>`;
TOPICS.push({
  id: 'search-pages', section: 'Tool calls', title: 'Web searches and pages', size: 'wide', rec: 'A',
  ask: 'What a search’s results and a page the agent read open to.',
  now: 'A search opens to its results as one block of text: names with long addresses in brackets. A page opens to the text the agent got, first a line about how it was fetched. Devin sends only “Found 6 results”, or nothing.',
  issues: ['The sites are hard to pick out.', 'The results aren’t links you can click.'],
  ...tcxToday([['globe', 'Search "stripe payment element next.js 15"', TCX_PAGES.map(([, , t, s]) => `${t} (https://${s}/…)`).join('\n')], ['globe', 'Fetch https://docs.stripe.com/payments/payment-element', 'Fetched https://docs.stripe.com/payments/payment-element (HTTP 200 OK, text/html, 19147 characters).\n<fetched-web-content>\n# Accept a payment with the Payment Element\n\nThe Payment Element is a form that takes cards, wallets and bank payments in one place. Create a PaymentIntent on your server…']], 330),
  options: [
    { key: 'A', name: 'A list with site icons', from: 't3code’s links; ChatGPT’s sources', desc: 'One line a result: the site’s icon, the title, the site. A click opens it in the browser. A page opens to its text, drawn, not printed.', good: 'Quick to scan, and works for two results or twenty.', cost: 'No excerpts, even when an agent sends them. The app loads each site’s icon, so that site sees a visit.',
      mock: (ui) => tcxSheet(`${tcxCall(ui.callRow(TCX.web), `<div style="padding:4px 0">${TCX_PAGES.map((p) => tcxPage(p)).join('')}</div>`)}${tcxCall(ui.callRow(TCX_FETCH), `<div class="tcx-pad">${tcxPageText(118)}</div>`)}`, 400) },
    { key: 'B', name: 'Icons in the row, nothing to open', from: 'Perplexity; ChatGPT', desc: 'The row ends in the sites’ icons. Hover one for its title, click it to open the page.', good: 'You see where it looked without opening anything.', cost: 'Titles only on hover, and the text the agent read isn’t in the thread at all. Six icons at most, then a count. Icons load from the sites.',
      mock: (ui) => tcxSheet(`${tcxCall(ui.callRow({ ...TCX.web, out: '' }, { end: `<span class="tcx-favs">${TCX_PAGES.map(([c, l, t]) => `<span title="${t}" style="display:inline-flex">${tcxMark(c, l)}</span>`).join('')}</span>` }))}${tcxCall(ui.callRow(TCX_FETCH, { end: tcxMark('stripe', 'S') }))}`, 80) },
    { key: 'C', name: 'Cards', from: 'Perplexity’s sources; Slack’s link previews', desc: 'Results as cards, three across: site, title and two lines from the page. A page the agent read is one wide card.', good: 'The richest look, and the excerpt says why it matters.', cost: 'Six results take 230 px. Most agents send no excerpt, so many cards would be a title alone; a page’s card shows its first lines only.',
      mock: (ui) => tcxSheet(`${tcxCall(ui.callRow(TCX.web))}<div class="tcx-cards">${TCX_PAGES.map(([c, l, t, s, e]) => `<div class="tcx-card"><div class="h">${tcxMark(c, l)}<span class="trunc">${s}</span></div><div class="n">${t}</div><div class="s">${e}</div></div>`).join('')}</div>${tcxCall(ui.callRow(TCX_FETCH))}<div class="tcx-cards" style="grid-template-columns:1fr"><div class="tcx-card"><div class="h">${tcxMark('stripe', 'S')}<span>docs.stripe.com</span></div><div class="n" style="height:17px">Accept a payment with the Payment Element</div><div class="s">The Payment Element is a form that takes cards, wallets and bank payments in one place. Create a PaymentIntent on your server, pass its client_secret to the page, then mount the Element.</div></div></div>`, 438) },
    { key: 'D', name: 'The pages it read, inside the search', from: 'tool-calls-3’s joined rows; new', desc: 'Pages the agent went on to read come first, each with its text under it. The rest are one line. A page read from a search makes no row of its own.', good: 'Shows which results it used.', cost: 'A page read much later appears back up in the search’s row, where you may not look. A page reached another way still has its own row.',
      mock: (ui) => tcxSheet(tcxCall(ui.callRow({ ...TCX.web, out: '6 results, read 2' }), `<div style="padding-top:4px">${tcxPage(TCX_PAGES[0], '<span class="d">read</span>')}<div style="padding:2px 12px 8px 36px">${tcxPageText(84, false)}</div></div><div class="tcx-rule" style="padding:4px 0">${tcxPage(TCX_PAGES[2], `<span class="d">read</span><span style="color:var(--ph);display:inline-flex">${ic('chev-right', 'xs')}</span>`)}</div><div class="tcx-foot tcx-rule"><span class="tcx-favs">${[1, 3, 4, 5].map((i) => tcxMark(TCX_PAGES[i][0], TCX_PAGES[i][1])).join('')}</span>4 not read</div>`), 254) },
  ],
});

// ---------- 7. a failed turn, in the sidebar ----------
const tcxFailDot = '<span class="sf-dot tcx-dot" style="background:var(--del)"></span>';
const tcxFailPill = (text = 'Failed') => `<span class="pill delc">${tcxFailDot}${text}</span>`;
const tcxCard = ({ title, pill = tcxFailPill(), third = `${ic('laptop', 'sm')}<span>This Mac</span>`, cls = '', agent = 'claude' }) => `<div class="pn-thread-card ${cls}"><div class="pn-card-l1">${mono('ST', 'g')}<span>storefront</span>${tcxGrow}${pill}</div><div class="pn-card-l2"><span class="trunc">${title}</span></div><div class="pn-card-l3">${third}${tcxGrow}${glyph(agent, 'sm')}</div></div>`;
const tcxCards = (cards) => frame(`<div class="tcx-list">${pnThreadCard({ ...PN_THREADS[0], title: 'Product page photos', subs: 0 })}${cards.join('')}${pnThreadCard(PN_THREADS[3])}</div>`, { w: 290, h: 330 });
const TCX_FAILED = ['Checkout page with pay button', 'Upgrade Next.js to 15'];
const tcxWhy = (text) => `<span class="tcx-errc row g15" style="min-width:0">${ic('alert', 'sm')}<span class="trunc">${text}</span></span>`;
TOPICS.push({
  id: 'failed-sidebar', section: 'A failed turn', title: 'In the sidebar', size: 'narrow', rec: 'D',
  now: 'A turn that ended with an error says “Completed”, in green.', nowImg: '../side-and-full/img/now-failed.png',
  issues: ['Nothing tells you to go back to it.'],
  options: [
    { key: 'A', name: 'Failed, in red', from: 'agentZ’s state pills; GitHub Actions', desc: '“Failed” with a red dot where “Completed” was. It goes once you open the thread, as Completed does.', good: 'Reads like every other state.', cost: 'Doesn’t say why, and it’s gone after one look.',
      mock: () => tcxCards([tcxCard({ title: TCX_FAILED[0] }), tcxCard({ title: TCX_FAILED[1], agent: 'codex' })]) },
    { key: 'B', name: 'Failed, with why under it', from: 'new', desc: 'As A, with the reason on the last line in place of the machine. It stays until you retry or send something.', good: 'A lost connection and a used-up limit ask for different things.', cost: 'The machine’s name gives way to it. Two red spots on one card.',
      mock: () => tcxCards([tcxCard({ title: TCX_FAILED[0], third: tcxWhy('Connection lost') }), tcxCard({ title: TCX_FAILED[1], third: tcxWhy('Usage limit reached'), agent: 'codex' })]) },
    { key: 'C', name: 'Failed, with Retry on hover', from: 'agentZ’s Archive on hover', desc: 'As A; under the pointer, Retry shows beside Archive.', good: 'Fixes a lost connection without opening the thread.', cost: 'You retry something you haven’t read, and the pill is hidden while you point at it.',
      mock: () => tcxCards([tcxCard({ title: TCX_FAILED[0], cls: 'hov', pill: `<span class="btn sm" style="height:20px">${ic('tcx-retry', 'xs')} Retry</span><span class="btn sm ghost" style="height:20px;padding:0 4px">Archive</span>` }), tcxCard({ title: TCX_FAILED[1], agent: 'codex' })]) },
    { key: 'D', name: 'The reason is the state', from: 'agentZ’s “Pending Approval”, “Awaiting Input”', desc: 'The red pill says what went wrong in two words: “Connection lost”, “Limit reached”. It stays until you retry or send something.', good: 'One red spot says it all, and the machine stays.', cost: 'Only errors agentZ knows get words; any other says “Failed”.',
      mock: () => tcxCards([tcxCard({ title: TCX_FAILED[0], pill: tcxFailPill('Connection lost') }), tcxCard({ title: TCX_FAILED[1], pill: tcxFailPill('Limit reached'), agent: 'codex' })]) },
  ],
});

// ---------- 8. a failed turn, in its conversation ----------
const tcxRetry = `<span class="btn sm">${ic('tcx-retry', 'xs')} Retry</span>`;
const tcxConv = (ui, { head = `<div class="pn-meta">Worked for 48s ${ic('chev-right', 'xs')}</div>`, after = '', callout = '' }) => frame(`<div class="tcx-conv"><div class="say">${pnBubble('Wire the pay button to the API')}${head}<div class="tcx-md"><p>I’ve added the request in <code>pay.ts</code>. Next I’ll call it from the button and show the error under it, so</p></div>${after}</div>${callout ? `<div class="tcx-joined">${callout}${pnComposer()}</div>` : pnComposer()}</div>`, { w: 640, h: 380 });
TOPICS.push({
  id: 'failed-thread', section: 'A failed turn', title: 'In the conversation', size: 'medium', rec: 'A',
  now: 'Your message says “Not sent · Retry” although the agent had started to answer it, and a red callout over the composer says “The agent stopped with an error”, with a second Retry.', nowImg: '../side-and-full/img/now-failed.png',
  issues: ['“Not sent” is untrue once there’s a reply.', 'Two Retry buttons for one failure.'],
  options: [
    { key: 'A', name: 'The error where the reply stopped', from: 'Zed’s thread error; t3code’s failed turn', desc: 'A red box ends the reply: what went wrong, Retry and Copy. No callout, and nothing under your message. “Not sent” stays for a message that got no reply at all.', good: 'One error, in the place it happened, kept in the history.', cost: 'It scrolls away with the conversation.',
      mock: (ui) => tcxConv(ui, { after: `<div class="tcx-err">${ic('alert', 'sm')}<span class="b5" style="flex:none">Connection lost</span><span class="mu sm trunc grow">API Error: Connection error.</span>${tcxRetry}${ibtn('copy')}</div>` }) },
    { key: 'B', name: 'Only the callout over the composer', from: 'agentZ today, without “Not sent”', desc: 'Today’s callout with the only Retry. Your message has nothing under it once the agent has answered anything.', good: 'Always in sight.', cost: 'Once dismissed, the reply just stops, with no word of why.',
      mock: (ui) => tcxConv(ui, { callout: `<div class="tcx-callout"><span class="tcx-errc" style="line-height:18px">${ic('alert', 'sm')}</span><div class="grow"><div class="b5">The agent stopped with an error</div><div class="sm mu">API Error: Connection error.</div></div>${tcxRetry}${ibtn('copy')}${ibtn('x')}</div>` }) },
    { key: 'C', name: 'In the turn’s own line', from: 'agentZ’s “Worked for 48s”', desc: '“Worked for 48s” turns into “Failed after 48s · Connection lost · Retry”, in red, over the reply.', good: 'The lightest, and there’s no extra box.', cost: 'It’s over the reply, not where it stopped, so it’s off screen after a long turn. The whole error shows only on hover.',
      mock: (ui) => tcxConv(ui, { head: `<div class="pn-meta"><span class="tcx-errc">Failed after 48s</span><span>· Connection lost</span>${ic('chev-right', 'xs')}<span class="tcx-link" style="margin-left:6px">Retry</span></div>` }) },
    { key: 'D', name: 'A last row, like a tool call', from: 'tool-calls-4’s rows; new', desc: 'The turn ends in a row with a red ✕: “Stopped by an error · Connection lost”, with Retry at its end. It opens to the whole error, however long.', good: 'Quiet, in place, and a long error stays folded.', cost: 'Easier to scroll past than a box.',
      mock: (ui) => tcxConv(ui, { after: tcxCall(`<div class="tcx-r"><span class="tcx-ri tcx-errc">${ic('x', 'sm')}</span><span class="tcx-lab"><span style="color:var(--t)">Stopped by an error</span></span><span class="tcx-out">Connection lost</span>${tcxGrow}<span class="tcx-link sm">Retry</span><span class="tcx-chev">${ic('chev-down', 'xs')}</span></div>`, `<div class="tcx-pad">${tcxPre('API Error: Connection error.\nTried again 3 times over 21s.')}</div>`) }) },
  ],
});
