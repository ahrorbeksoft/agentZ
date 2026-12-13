// Secret requests, part 2: how the value reaches the agent, what's kept, where and how long.

const scMac = (sub, opts) => scBox('laptop', 'agentZ app', sub, opts);
const scServer = (sub, opts) => scBox('server', 'Thread’s server', sub, opts);
const scAgent = (sub, opts) => scBox('bot', 'Claude Agent', sub, opts);
const scVendor = (sub, opts) => scBox('globe', 'Anthropic', sub, opts);

TOPICS.push({
  id: 'delivery', section: 'Delivery', title: 'How the agent uses the value',
  size: 'wide', rec: 'A',
  ask: 'The user saved the token. How does the agent use it without ever seeing it? (It must not land in the agent’s context, its vendor’s logs, its session files or agentZ’s transcript.)',
  now: 'Nothing exists. agentZ’s tools that run things are <code>agentz_command_run</code> and <code>agentz_terminal_start</code>; agents mostly use their own shell tool. Every agent gets <code>AGENTZ_THREAD_ID</code>, <code>AGENTZ_SOCKET</code> and <code>AGENTZ_BIN_PATH</code> in its environment, fixed when it starts.',
  options: [
    {
      key: 'A', name: 'A private file its commands read', from: 't3code request_secret delivery: "file"',
      desc: 'The thread’s server writes the value to an owner-only file (<code>0600</code> in a <code>0700</code> folder in its data folder) and the tool returns only its path. The agent reads it inside the command that needs it: <code>CLOUDFLARE_API_TOKEN="$(cat "$file")" wrangler deploy</code>, or <code>sudo -S -p \'\' apt-get install -y … &lt; "$file"</code>. The tool’s description and instructions say never to print or copy it. agentZ has no tool that takes a reference yet, so this is the only delivery at first.',
      good: 'Works with every agent’s own shell tool, on every machine, with any CLI. The path is all that’s in the context and transcripts.', cost: 'An agent that ignores its instructions can still <code>cat</code> the file; nothing technical stops it (t3code’s evals check for this; agentZ can’t).',
      mock: () => scDiagram(scFlow(scMac('the user pastes, Save securely', { w: 140 }), scArrow('the value, over the machine’s link'), scServer(`writes ${scFileText('secrets/files/7f3a…', 'ok')}<br>0600, deleted after 24 h`, { accent: true, w: 170 }), scArrow('only the path'), scAgent(`runs<br>${scFileText('TOKEN="$(cat "$f")" wrangler deploy', 't')}`, { w: 190 })) + scNote('The tool’s result, all the agent sees', '{"status": "saved", "file": "/Users/you/Library/Application Support/agentZ/secrets/files/7f3a…c91e"}'), { caption: 'The value goes from the card to a file on the thread’s machine. The agent, its vendor and the transcript only ever see the path.', h: 280 }),
    },
    {
      key: 'B', name: 'A file, or a one-use reference for agentZ’s own tools', from: 't3code request_secret (secretRef, its default, and file)',
      desc: 'As A, plus <code>delivery: "secretRef"</code>: the value waits in the server under a one-use <code>secret-ref:…</code> that agentZ’s tools take in place of a value, such as <code>agentz_command_run</code> and <code>agentz_terminal_start</code> with <code>env: {"CLOUDFLARE_API_TOKEN": {"secretRef": "…"}}</code>, and later Settings › MCP servers’ headers. The server puts the value in that command’s environment; the agent never runs <code>cat</code>.',
      good: 'The value never passes through a command line the agent writes, and can be spent only once.', cost: 'Two ways to pick from, and a reference works only with agentZ’s tools, which agents use less than their own shell. t3code’s consumers (MCP server settings, webhook signatures) have no agentZ equivalent yet.',
      mock: () => scDiagram(scFlow(scMac('Save securely', { w: 110 }), scArrow('value'), scServer(`keeps it under<br>${scFileText('secret-ref:4c1e…', 'ok')}, one use`, { accent: true, w: 160 }), scArrow('ref only'), scAgent(`${scFileText('agentz_command_run', 't')}<br>env: {TOKEN: {secretRef}}`, { w: 170 })) + scNote('The server, as it runs the command', 'spends secret-ref:4c1e… → TOKEN in wrangler’s environment; the ref is gone'), { caption: 'For agentZ’s own tools, a reference the server resolves; for the agent’s shell, the file of A.', h: 280 }),
    },
    {
      key: 'C', name: 'A variable in the agent’s environment', from: 'new',
      desc: 'The value is set as <code>CLOUDFLARE_API_TOKEN</code> in the environment of the agent’s commands, so it just runs <code>wrangler deploy</code>.',
      good: 'The simplest command for the agent.', cost: 'An agent’s environment is fixed when it starts: agentZ would have to restart the agent (ending the turn that asked) and pass the variable to everything it runs from then on, for the rest of the session. Not worth it.',
      mock: () => scDiagram(scFlow(scMac('Save securely', { w: 110 }), scArrow('value', 'warn'), scServer('restarts the agent with the variable set', { warn: true, w: 170 }), scArrow('new session', 'warn'), scAgent('the turn that asked has ended; every command now has the token', { warn: true, w: 190 })), { caption: '<span class="delc">An agent’s environment can’t change while it runs, so this costs the turn and a restart.</span>', h: 220 }),
    },
    {
      key: 'D', name: 'The value as the tool’s answer', from: 'what ACP forms do today',
      desc: 'The tool returns the value itself, as a form’s answer does.',
      good: 'Nothing to build.', cost: 'The value goes into the model’s context, to the vendor, into the agent’s session files and agentZ’s transcript, which is everything this feature exists to avoid. Shown to compare.',
      mock: () => scDiagram(scFlow(scMac('Save', { w: 100 }), scArrow('value', 'del'), scAgent('reads cf_9Xq2…', { warn: true, w: 140 }), scArrow('value', 'del'), scVendor('the prompt, its logs', { warn: true, w: 140 })) + scNote('The tool’s result', '{"value": "cf_9Xq2LmP4vT7wR1sK8dH3nB6yE0aZ5uJcQ1w"}', { color: 'var(--del)' }), { caption: '<span class="delc">The secret ends up everywhere a message does.</span>', h: 250 }),
    },
  ],
});

TOPICS.push({
  id: 'pasted', section: 'Delivery', title: 'A secret the user already pasted in chat',
  size: 'medium', rec: 'A',
  ask: 'The user pasted a PIN into their message and went away; the agent needs to give it to a subthread or a script. What may it do?',
  now: 'Nothing guides it. A delegated task’s prompt is saved with the task, shown in the subthread and sent to its agent.',
  options: [
    {
      key: 'A', name: 'Save it to a file with value', from: 't3code request_secret value (“Pasted in this thread; no card.”)',
      desc: '<code>request_secret</code> with <code>value</code> shows no card: it writes the value to the same private file and returns its path, which the agent passes to the subthread or the script in place of the secret. agentZ hides <code>value</code> in the tool call it keeps (topic What’s kept).',
      good: 'The secret is in one message only, not copied into a task’s prompt, a note or a file in the project.', cost: 'Its first copy, in the user’s message, stays in the transcript and the agent’s context; this only stops more copies.',
      mock: () => frame(`<div class="col g2" style="padding:12px">${scNote('The agent calls', 'request_secret {"label": "Pairing PIN", "reason": "For the delegated pairing task", "value": "482916"}')}${scNote('It gets', '{"status": "saved", "file": "…/secrets/files/e01b…"}')}${scNote('Its delegate_task prompt', 'Pair the phone. The PIN is in the file …/secrets/files/e01b…; read it only inside the pairing command.')}</div>`, { w: 520, h: 250 }),
    },
    {
      key: 'B', name: 'No value: only words', from: 'new',
      desc: 'No <code>value</code>; the instructions say never to copy a pasted secret into a task, a note or a file, and to use it directly in at most a couple of commands.',
      good: 'One less thing to build.', cost: 'A subthread can’t get the secret at all, short of asking the user again; t3code’s case (a PIN put into a delegate’s prompt, a memory note and docs) is why it added <code>value</code>.',
      mock: () => frame(`<div class="col g2" style="padding:12px">${scNote('Instructions', 'A secret the user pasted: use it directly, in at most two commands. Never put it in a task, a note or a file.')}${scNote('The subthread', 'can’t be given the PIN; it asks the user with request_secret')}</div>`, { w: 520, h: 160 }),
    },
  ],
});

TOPICS.push({
  id: 'records', section: 'Delivery', title: 'What’s kept about a request',
  size: 'wide', rec: 'A',
  ask: 'What may agentZ’s transcript, its log, the app and the agent’s own files keep about a request?',
  now: 'agentZ’s transcript (<code>transcripts/&lt;id&gt;.json</code>, 0600) keeps every tool call’s input (<code>raw_input</code>) and its output text, and a form’s answer when it’s tied to a tool call. <code>agentz_thread_read</code>, a handoff to another agent and Markdown export all read from it. <code>server.log</code> never logs tool calls or their arguments. A pending form lives in memory only.',
  nowImg: 'img/now-answered.png',
  options: [
    {
      key: 'A', name: 'The request and its outcome; value hidden', from: 't3code (only status is recorded), plus hiding value, which agentZ needs because it keeps raw input',
      desc: 'Kept: the request (label, reason, page, field names), who answered and when, the outcome, and the file’s path. Never kept: the value, in the transcript, the log, the thread’s state sent to apps or a handoff. The tool call’s input keeps every argument but <code>value</code>, shown as “(hidden)”. The value reaches the server once, from the card, and lives only in the file. Errors never repeat what was typed.',
      good: 'Reading, handing off or exporting the thread shows that a secret was asked for and saved, and nothing of it.', cost: 'The agent’s own session files (Claude’s, Codex’s) keep the tool call as the agent sent it, <code>value</code> included; agentZ can’t change them.',
      mock: () => scDiagram(`<div class="row g3" style="align-items:flex-start">${scNote('transcripts/41.json: the tool call', '"title": "Asked for Cloudflare API token",\n"raw_input": {"label": "Cloudflare API token",\n  "reason": "To deploy…", "url": "https://dash…",\n  "delivery": "file"},\n"text": ["{\\"status\\": \\"saved\\", \\"file\\": \\"…/7f3a…\\"}"],\n"secret_request": {"status": "saved",\n  "fields": ["token"], "answered_at": "…"}')}${scNote('Never anywhere but the file', 'the value typed in the card\n(not in state, events, server.log,\n handoffs, exports, errors)', { color: 'var(--ok)' })}</div>`, { caption: 'What the thread keeps is enough to show the row and tell the agent what happened.', h: 260 }),
    },
    {
      key: 'B', name: 't3code’s, value kept', from: 't3code',
      desc: 'As A, but the tool call’s input is kept as the agent sent it. t3code doesn’t hide <code>value</code>: it was pasted in chat already.',
      good: 'One less rule.', cost: 'A pasted secret saved for a subthread is in the transcript twice, once more on the tool call that was meant to stop copies.',
      mock: () => scDiagram(scNote('transcripts/41.json: the tool call', '"raw_input": {"label": "Pairing PIN",\n  "value": "482916"}', { color: 'var(--warn)' }), { caption: 'The pasted value is kept again on the tool call.', h: 150 }),
    },
    {
      key: 'C', name: 'No tool call at all, only the card', from: 'new',
      desc: 'agentZ drops the tool call’s input and output for <code>request_secret</code>; the thread keeps the request’s row and outcome only.',
      good: 'Least kept.', cost: 'The file’s path isn’t in the transcript, so a handoff to another agent can’t tell it where the file is (it asks again).',
      mock: () => scDiagram(scNote('transcripts/41.json', '"secret_request": {"label": "Cloudflare API token",\n  "status": "saved"}'), { caption: 'Only the card’s row is kept.', h: 150 }),
    },
  ],
});

// A timeline: a bar with marks along it.
const scTimeline = (marks, { end = '24 h' } = {}) => `<div style="position:relative;height:64px;margin:6px 10px 0"><div style="position:absolute;left:0;right:0;top:28px;height:4px;border-radius:2px;background:var(--b)"></div>${marks.map(([at, text, color = 'mu', fill = '']) => `<div style="position:absolute;left:${at}%;top:0;transform:translateX(-50%);text-align:center;font-size:11px;color:var(--${color});white-space:nowrap">${text}<div style="width:10px;height:10px;border-radius:50%;margin:5px auto 0;background:${fill || `var(--${color})`}"></div></div>`).join('')}<div style="position:absolute;right:0;top:44px;font-size:11px;color:var(--ph)">${end}</div></div>`;
const scSpan = (from, to, color = 'ok') => `<div style="position:relative;height:6px;margin:0 10px"><div style="position:absolute;left:${from}%;width:${to - from}%;top:-34px;height:4px;border-radius:2px;background:var(--${color})"></div></div>`;

TOPICS.push({
  id: 'lifetime', section: 'Storage', title: 'How long the file lasts',
  size: 'wide', rec: 'B',
  ask: 'The token is in its file. When is it deleted? (The agent may need it again in a later turn: deploy now, again after a fix.)',
  now: 'Nothing like it. Server state survives an update (<code>agentz-server update</code> hands off to the new binary); files in the data folder survive a restart.',
  options: [
    {
      key: 'A', name: '24 hours', from: 't3code (SECRET_REF_TTL_MS, files swept hourly by age)',
      desc: 'Deleted 24 hours after it was saved, by a sweep at the server’s start and every hour.',
      good: 'Simple; covers a day’s work.', cost: 'A token saved for a thread the user archived a minute later stays for a day.',
      mock: () => scDiagram(scTimeline([[0, 'Saved', 'ok'], [12, 'deploy', 'mu'], [48, 'deploy again', 'mu'], [70, 'thread archived', 'warn'], [100, 'deleted', 'del']]) + scSpan(0, 100), { caption: 'It stays for the whole day whatever happens to the thread.', h: 160 }),
    },
    {
      key: 'B', name: '24 hours, or sooner', from: 't3code’s 24 hours, plus agentZ’s thread lifecycle',
      desc: 'As A, but deleted at once when the thread is archived or deleted, or when the user clicks Delete now on its row (topic What stays). A server that’s stopped deletes overdue files when it starts.',
      good: 'Lasts as long as the work, never past it.', cost: 'A command after Delete now fails, and the agent must ask again.',
      mock: () => scDiagram(scTimeline([[0, 'Saved', 'ok'], [12, 'deploy', 'mu'], [48, 'deploy again', 'mu'], [70, 'thread archived: deleted', 'del'], [100, '(24 h)', 'ph', 'var(--b)']]) + scSpan(0, 70), { caption: 'Whichever comes first: a day, archiving or deleting the thread, or Delete now.', h: 160 }),
    },
    {
      key: 'C', name: 'Until the turn ends', from: 'new',
      desc: 'Deleted as the turn that asked ends (or is stopped).',
      good: 'Shortest.', cost: 'Every turn that needs it asks again: deploy, fix, deploy means two cards.',
      mock: () => scDiagram(scTimeline([[0, 'Saved', 'ok'], [12, 'deploy', 'mu'], [20, 'turn ends: deleted', 'del'], [48, 'deploy again: asks again', 'warn']]) + scSpan(0, 20), { caption: 'Each turn asks anew.', h: 160 }),
    },
    {
      key: 'D', name: 'The user picks on the card', from: 'new',
      desc: 'A menu beside Save securely: For this turn, For a day (the default), Until I archive the thread.',
      good: 'The user decides.', cost: 'One more choice on every card, for something the defaults cover.',
      mock: () => frame(`<div style="padding:12px">${scCard({ body: `${scReason()}<div class="row g2">${scSecret({ typed: 40 })}<span class="row" style="height:26px;padding:0 8px;gap:4px;border:1px solid var(--b);border-radius:6px;font-size:12px;color:var(--mu)">For a day ${ic('chev-down', 'xs')}</span>${scBtn('Save securely', { kind: 'primary' })}</div>`, foot: `${scPrivacy('Kept out of chat, in a private file only this thread’s commands can read')}<span class="grow"></span>${scBtn('Decline', { kind: 'ghost' })}` })}</div>`, { w: 620, h: 200 }),
    },
  ],
});

TOPICS.push({
  id: 'machine', section: 'Storage', title: 'Which machine, and answering from elsewhere',
  size: 'wide', rec: 'A',
  ask: 'The thread runs on proton (a VPS); the user answers on This Mac’s app, or from the web app on their phone. Where does the value go, and how?',
  now: 'The app connects to each machine’s server itself: a local socket (0600), SSH, or this network and Tailscale with TLS pinned at pairing; the web app over <code>wss://</code> through <code>tailscale serve</code> (TLS ends at tailscaled on that machine, then loopback) or <code>ws://127.0.0.1</code>. Servers never talk to each other. A thread’s cards render from its own server’s state, and answers go back over the same connection.',
  options: [
    {
      key: 'A', name: 'Only on the thread’s machine, from any app', from: 'agentZ’s connections, as every answer goes',
      desc: 'The card shows wherever the thread does: the app on any machine, the web app. Save sends the value over that machine’s connection, already encrypted, to the thread’s server, which writes the file there, where the agent’s commands run. The app keeps nothing and clears the field. No other machine ever has it.',
      good: 'One copy, where it’s used; works from the phone.', cost: 'The web app holds the value in the browser’s memory until it’s sent.',
      mock: () => scDiagram(scFlow(scBox('phone', 'Web app', 'on the phone, over Tailscale', { w: 130 }), scArrow('wss, Tailscale TLS'), scBox('server', 'proton', `the thread’s server writes ${scFileText('secrets/files/…', 'ok')}`, { accent: true, w: 170 }), scArrow('path', 'mu'), scBox('bot', 'Claude Agent', 'on proton', { w: 120 })) + scFlow(scBox('laptop', 'This Mac’s app', 'or here instead', { w: 130 }), scArrow('SSH or pinned TLS'), `<div class="xs mu">the same server on proton; This Mac’s own server never sees it</div>`), { caption: 'The value travels once, from the card to the machine that uses it.', h: 270 }),
    },
    {
      key: 'B', name: 'Only from the desktop app', from: 'new',
      desc: 'As A, but the web app shows the card without a field: “Answer it in agentZ on your Mac or Linux machine”.',
      good: 'A secret is never typed into a browser.', cost: 'Can’t unblock an agent from the phone; the web app’s connection is as encrypted as the desktop’s.',
      mock: () => frame(`<div style="padding:12px">${scCard({ body: `${scReason()}<div class="row g2 sm mu">${ic('laptop', 'xs')}Answer it in the agentZ app on a computer.</div>`, foot: `<span class="grow"></span>${scBtn('Decline', { kind: 'ghost' })}` })}</div>`, { w: 560, h: 170 }),
    },
  ],
});

TOPICS.push({
  id: 'remember', section: 'Storage', title: 'Remembering a secret for next time',
  size: 'wide', rec: 'A',
  ask: 'Next week another thread needs the same Cloudflare token. Can the user answer without pasting it again?',
  now: 'agentZ keeps API keys for accounts in their folders (0600) and has a Keychain wrapper (gpui_apple) the server doesn’t use. It runs no secret manager.',
  options: [
    {
      key: 'A', name: 'Never: each request asks', from: 't3code without a secret provider set up',
      desc: 'Every request is answered fresh; nothing outlives its file.',
      good: 'Nothing to leak later; nothing to build.', cost: 'The user pastes the same token again.',
      mock: () => frame(`<div style="padding:12px">${scAgentzCard({ typed: 40 })}</div>`, { w: 620, h: 250 }),
    },
    {
      key: 'B', name: 'A 1Password reference', from: 't3code secret providers (reference: op://vault/item/field, read once through the op CLI)',
      desc: 'Beside the field, Value or 1Password: with 1Password the user types a reference (<code>op://Work/Cloudflare/token</code>) and the thread’s server reads the value once with <code>op read</code>, as the user, writing the file as A does. Nothing of the value is kept; the next card takes the same reference again (t3code doesn’t offer past ones).',
      good: 'The secret stays in the user’s vault; a reference is safe to keep in a note and paste each time.', cost: '<code>op</code> must be installed and signed in on the thread’s machine (on a VPS, a service account); only single-value cards; a provider to build and keep up with.',
      mock: () => frame(`<div style="padding:12px">${scCard({ body: `${scReason()}<div class="row g2"><span class="row" style="height:30px;padding:0 8px;gap:6px;border:1px solid var(--b);border-radius:6px;font-size:13px;flex:none">${ic('vault', 'xs')}1Password ${ic('chev-down', 'xs')}</span>${scSecret({ plain: 'op://Work/Cloudflare/token', eye: false, focus: true })}${scBtn('Save securely', { kind: 'primary' })}</div>`, foot: `${scPrivacy('Read once from 1Password into a private file only this thread’s commands can read')}<span class="grow"></span>${scBtn('Decline', { kind: 'ghost' })}` })}</div>`, { w: 620, h: 200 }),
    },
    {
      key: 'C', name: 'Remember on this machine', from: 'new (macOS Keychain; Linux’s Secret Service)',
      desc: 'A “Remember on proton” checkbox: the value goes to the machine’s keychain under the card’s label. A later card with the same label offers “Use saved Cloudflare API token”.',
      good: 'No vault needed.', cost: 'A VPS has no keychain (headless Linux), so it’s This Mac only in practice; a label an agent picks can match the wrong secret; agentZ becomes a password store to secure.',
      mock: () => frame(`<div style="padding:12px">${scCard({ body: `${scReason()}<div class="row g2">${scBtn('Use saved Cloudflare API token', { icon: 'key' })}<span class="xs ph">saved Dec 7</span></div><div class="row g2">${scSecret({ placeholder: 'or paste a new one' })}${scBtn('Save securely')}</div><div class="row g15 sm mu"><span style="width:14px;height:14px;border:1px solid var(--b);border-radius:3px;display:inline-block"></span>Remember on This Mac</div>`, foot: `${scPrivacy()}<span class="grow"></span>${scBtn('Decline', { kind: 'ghost' })}` })}</div>`, { w: 620, h: 250 }),
    },
  ],
});
