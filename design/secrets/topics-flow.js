// Secret requests, part 3: who asks, how the user hears of it, and how a request ends.

TOPICS.push({
  id: 'subthreads', section: 'Who and when', title: 'A subthread asks',
  size: 'wide', rec: 'B',
  ask: 'A delegated subthread (“Deploy staging”) reaches the Cloudflare login and calls <code>request_secret</code>. Where does the card show, and who may answer it?',
  now: 'A subthread’s <b>permission</b> shows in its parent’s conversation too (<code>render_subthread_permissions</code>), and the parent shows Pending Approval. A subthread’s <b>question</b> shows only in the subthread; the parent’s agent is woken (“Delegated task 3 is blocked on a question…”) and may answer it with <code>agentz_pending_request</code> when the answer follows from the user’s instructions. Subthreads make no sound or notification; their requests show on their top-level thread.',
  options: [
    {
      key: 'A', name: 'In the subthread; the parent shows it waits', from: 't3code (the card is in the child’s thread; userOnly rolls up as Input on every parent)',
      desc: 'The card is in the subthread only. The parent shows Awaiting Input and its Subthreads panel marks the row “Needs input”; the user opens the subthread to answer. No agent can read or answer it: it’s left out of <code>agentz_pending_request</code>, and the parent’s agent isn’t woken about it.',
      good: 'The card sits where its reason makes sense.', cost: 'One more click to reach it; differs from how agentZ shows a subthread’s permission.',
      mock: () => scThread({ head: scHead('Ship the release', 'awaiting'), conv: scUser('Ship the release: deploy staging, then prod') + scRow('users', 'Delegated', 'Deploy staging', { trailing: `<span class="row g1 xs" style="color:var(--pur)">${ic('lock', 'xs')}Needs input</span>` }) + scPara('I’ve handed staging to a subthread and will do prod once it’s done.') + scGen('Awaiting your input in Deploy staging', '2m 3s'), h: 300 }),
    },
    {
      key: 'B', name: 'In the parent too, as permissions are', from: 'agentZ’s subthread permissions (render_subthread_permissions), with t3code’s user-only rule',
      desc: 'The card shows in the subthread and in its parent’s conversation, headed “Deploy staging asks”, and can be answered in either; answered in one, it goes from both. The value goes to the subthread’s file on the subthread’s machine. As in A, no agent can read or answer it.',
      good: 'The user answers where they’re looking, as with a subthread’s permission.', cost: 'The parent’s conversation holds a card that isn’t its agent’s.',
      mock: () => scThread({ head: scHead('Ship the release', 'awaiting'), conv: scUser('Ship the release: deploy staging, then prod') + scRow('users', 'Delegated', 'Deploy staging', { trailing: scSpin() }) + scCard({ title: `<span class="ph">Deploy staging asks ·</span> ${SC.label}`, body: `${scReason()}<div class="row g2">${scOpen()}<span class="grow"></span></div><div class="row g2">${scSecret({ focus: true })}${scBtn('Save securely')}</div>`, foot: `${scPrivacy('Kept out of chat, in a private file only that subthread’s commands can read, for 24 hours')}<span class="grow"></span>${scBtn('Decline', { kind: 'ghost' })}` }) + scGen('Awaiting your input', '2m 3s'), h: 470 }),
    },
    {
      key: 'C', name: 'Subthreads can’t ask', from: 'new',
      desc: 'A subthread’s <code>request_secret</code> fails with “Ask the parent thread”; the subthread ends and the parent asks, then gives it the file with <code>task_send</code>.',
      good: 'Every card is in a thread the user started.', cost: 'Ends the subthread’s work at the wall; t3code’s eval “child-signin-wall” is the opposite rule (the child opens its own card).',
      mock: () => scDiagram(scNote('request_secret, from a subthread', '{"code": "capability_denied", "message": "Only a top-level thread asks for secrets. Say what you need and end your turn; your parent asks."}', { color: 'var(--warn)' }), { caption: 'The parent asks in its own card, then sends the file’s path with task_send.', h: 170 }),
    },
  ],
});

TOPICS.push({
  id: 'attention', section: 'Who and when', title: 'While it waits',
  size: 'wide', rec: 'A',
  ask: 'The card waits for the user, who is in another thread or another app. How do they find out?',
  now: 'A question or form waiting shows as Awaiting Input (purple) on the thread’s card in the sidebar, in the title bar’s Waiting list, as a system notification “Waiting for your input” while agentZ isn’t in front, and with the input sound (Always by default). <code>agentz_thread_list</code> reports <code>waiting_for_input</code>; the machine may sleep while a thread only waits on the user.',
  options: [
    {
      key: 'A', name: 'As a question does', from: 'agentZ’s Awaiting Input (t3code’s Input, herdr’s states)',
      desc: 'Everything a waiting question does: Awaiting Input on the thread and in the Waiting list, the notification, the sound. The server counts a waiting secret request as awaiting input.',
      good: 'Nothing new to learn; every place that shows waiting already works.', cost: 'Doesn’t say it’s a secret until the thread is opened.',
      mock: () => `<div class="row g3" style="align-items:flex-start">${scSidebar(scSideRow({ title: 'Deploy the worker', state: 'awaiting', active: false }) + scSideRow({ title: 'Fix the rate limiter', state: 'working', project: 'edge-api' }), { w: 300, h: 200 })}${frame(scToast('Deploy the worker', 'Waiting for your input', 'left:12px;top:12px'), { w: 350, h: 90 })}</div>`,
    },
    {
      key: 'B', name: 'Its own label', from: 'new',
      desc: 'As A, but labeled “Needs a secret” with a lock, on the thread, in the Waiting list and in the notification (“Claude Agent needs Cloudflare API token”).',
      good: 'The user knows what’s asked before switching.', cost: 'A new state among the four; the label is the agent’s words, shown on the lock screen.',
      mock: () => `<div class="row g3" style="align-items:flex-start">${scSidebar(scSideRow({ title: 'Deploy the worker', state: 'awaiting', label: 'Needs a secret', icon: 'lock' }) + scSideRow({ title: 'Fix the rate limiter', state: 'working', project: 'edge-api' }), { w: 300, h: 200 })}${frame(scToast('Deploy the worker', 'Claude Agent needs Cloudflare API token', 'left:12px;top:12px'), { w: 350, h: 90 })}</div>`,
    },
  ],
});

TOPICS.push({
  id: 'outcomes', section: 'Who and when', title: 'Declined, timed out, cancelled: what the agent reads',
  size: 'wide', rec: 'A',
  ask: 'The request ends without a secret. What does the tool return, word for word, so the agent neither asks in chat nor keeps retrying?',
  now: 'A declined form returns ACP’s <code>decline</code> with no words; agents often ask again in chat.',
  options: [
    {
      key: 'A', name: 't3code’s notes', from: 't3code SECRET_REQUEST_UNSAVED_NOTE, worded for agentZ',
      desc: 'Each ending returns <code>{"status": …, "note": …}</code>. Declined: the user chose not to; don’t ask again in chat or another way; say what’s blocked and go on without it. Cancelled (the turn was stopped, or the user sent a message that ended it): ask again with a new <code>clientRequestId</code> only if still needed. Timed out: don’t ask in chat; ask again only if still needed.',
      good: 'Tested in t3code’s evals against the mistakes agents made (asking in chat after a decline, retrying the blocked command).', cost: 'None beyond writing them.',
      mock: () => scDiagram(`<div class="col g2">${scNote('declined', '{"status": "declined", "note": "The user declined. Don\'t ask for it in chat or another way; say what\'s blocked and go on without it."}')}${scNote('cancelled', '{"status": "cancelled", "note": "The card closed as the turn ended. Ask again with a new clientRequestId only if the secret is still needed."}')}${scNote('timed_out', '{"status": "timed_out", "note": "No answer in time. Don\'t ask in chat; ask again with a new clientRequestId only if it is still needed."}')}</div>`, { h: 280 }),
    },
    {
      key: 'B', name: 'A, and Decline can say why', from: 'new',
      desc: 'As A, plus a “Why? (optional)” line that Decline opens, sent in the note: “The user declined: use the staging account instead.”',
      good: 'The agent can take another route the user names.', cost: 'Another field on the card; the user can say the same in a message.',
      mock: () => frame(`<div style="padding:12px">${scCard({ body: `${scReason()}<div class="row g2">${scSecret()}${scBtn('Save securely')}</div><div class="row g2">${scSecret({ plain: 'Use the staging account’s token from .env.staging instead', eye: false, focus: true })}</div>`, foot: `${scPrivacy()}<span class="grow"></span>${scBtn('Cancel', { kind: 'ghost' })}${scBtn('Decline', { kind: 'outline' })}` })}</div>`, { w: 620, h: 220 }),
    },
  ],
});

TOPICS.push({
  id: 'timeout', section: 'Who and when', title: 'How long the card waits',
  size: 'medium', rec: 'A',
  ask: 'How long does the tool call wait for the user before it gives up?',
  now: '<code>agentz_thread_wait</code> waits 10 minutes by default and 60 at most (<code>DEFAULT_WAIT</code>, <code>MAX_WAIT</code>); a waiting call ends when its client goes (the agent cancelled it, its bridge died). t3code raised Claude’s and Codex’s MCP tool timeouts to 65 minutes for this tool; whether every agent agentZ runs waits that long isn’t verified.',
  options: [
    {
      key: 'A', name: '10 minutes, up to an hour', from: 't3code (timeoutMs: default 10 min, 1 s to 60 min)',
      desc: 'The card waits 10 minutes unless the agent asks for longer (<code>timeoutMs</code>, at most 60 minutes), then returns <code>timed_out</code>. The card closes as “No answer in time”. Stopping the turn, or the user sending a message that ends it, closes it as <code>cancelled</code>.',
      good: 'An agent never hangs on an unanswered card; the user who comes back later sees why it stopped.', cost: 'A user away for 11 minutes finds the card gone and asks the agent to ask again.',
      mock: () => frame(`<div style="padding:12px">${scRow('lock', 'Asked for', SC.label, { trailing: `<span class="row g1 xs ph">${ic('minus', 'xs')}No answer in time</span>` })}${scPara('The token request timed out, so I didn’t deploy. Say when you have it and I’ll ask again.')}</div>`, { w: 520, h: 110 }),
    },
    {
      key: 'B', name: 'Until the turn is stopped', from: 'new',
      desc: 'No timeout of agentZ’s: the card waits as long as the agent’s MCP call does, and closes when the turn is stopped.',
      good: 'The card is there when the user comes back.', cost: 'Each agent ends a long MCP call at its own limit (some at a minute or two), so the card would vanish at a different time for each agent, with a worse note.',
      mock: () => frame(`<div style="padding:12px">${scRow('lock', 'Asking for', SC.label, { trailing: scSpin() })}<div class="xs ph" style="margin:4px 0 0 32px">Claude Agent: until its MCP timeout · Codex: its own · others: unknown</div></div>`, { w: 520, h: 90 }),
    },
  ],
});
