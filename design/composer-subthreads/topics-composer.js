// Part 1: the composer in t3code's style, Steer and Queue, the queue, and changing the agent,
// model or effort while the agent works.

const CS_COMPOSER_NOW = 'The composer is a card: the text, then <b>+</b> and the agent’s picker (Claude Agent ⌄) at the left, and model · effort ⌄, mode ⌄ and Send at the right (<code>agent_view/composer.rs</code>). While the agent works Send turns into Stop, and a message typed then joins the queue: it waits for the turn to end. The agent picker is greyed out until then (<code>agent_switch</code>), and a subthread shows its agent’s name without a picker.';

// 1. The composer's look.
TOPICS.push({
  id: 'composer-look', section: 'Composer', title: 'The composer, in t3code’s style',
  size: 'wide', rec: 'A',
  now: CS_COMPOSER_NOW, nowImg: 'img/now-thread-working.png',
  issues: ['The controls are spread to both ends with nothing grouping them; the agent and its model sit apart.', 'Nothing shows how full the context is, or the account’s usage, without the side panel.'],
  options: [
    {
      key: 'A', name: 'Who answers on one chip, context at the right', from: 't3code’s ComposerFooterControls and ComposerModelEffort',
      desc: 'The footer’s left holds + then one chip for who answers: the agent’s logo, its model and effort (“✻ Opus 5.5 · High ⌄”), whose menu picks the agent, its account, model and effort; then the mode. The right holds the context ring (hover for tokens and the account’s usage) and Send.',
      good: 'One place for who answers, as t3code has it; the footer reads left to right.', cost: 'The agent’s name gives way to its logo and model.',
      mock: () => csThreadColumn({ composer: csComposer({ working: true, left: `${csChip(`${csLogo('claude')}Opus 5.5 · High ${ic('chev-down', 'xs mu')}`, 'background:rgba(255,255,255,.05)')}${csChip(`${ic('zap', 'xs mu')}Bypass ${ic('chev-down', 'xs mu')}`)}`, right: `${csRing(25)}` }), h: 420 }),
    },
    {
      key: 'B', name: 'Agent, model and mode as three chips', from: 't3code’s compact controls, spelled out',
      desc: 'Three bordered chips after +: the agent (logo and name), the model · effort and the mode, each with its own menu. The context ring and Send at the right.',
      good: 'Every choice is visible and one click away.', cost: 'Wider; a narrow pane folds the chips to icons.',
      mock: () => csThreadColumn({ composer: csComposer({ working: true, left: `${csChip(`${csLogo('claude')}Claude Agent ${ic('chev-down', 'xs mu')}`, 'border:1px solid var(--b)')}${csChip(`Opus 5.5 · High ${ic('chev-down', 'xs mu')}`, 'border:1px solid var(--b)')}${csChip(`Bypass ${ic('chev-down', 'xs mu')}`, 'border:1px solid var(--b)')}`, right: csRing(25) }), h: 420 }),
    },
    {
      key: 'C', name: 'Resting composer that grows on focus', from: 't3code’s resting composer (useComposerRestingTransition)',
      desc: 'While you read, the composer rests as one line (“Message the agent…”, the who-answers chip and Send); clicking it or typing grows it to A’s full composer. The conversation gets the room back.',
      good: 'More conversation on screen.', cost: 'The controls hide until you focus it; one more state to learn.',
      mock: () => csThreadColumn({ composer: `<div class="row g2" style="height:44px;border:1px solid var(--b);border-radius:22px;background:#2c313a;padding:0 8px 0 16px"><span class="grow" style="color:var(--ph);font-size:14px">Message the agent…</span>${csChip(`${csLogo('claude')}Opus 5.5 ${ic('chev-down', 'xs mu')}`)}${csStop()}</div>`, h: 420 }),
    },
  ],
});

// 2. Steer and Queue.
const CS_TYPED = 'Also check the cart reducer while you’re in there.';
TOPICS.push({
  id: 'steer-queue', section: 'Composer', title: 'Sending while the agent works: Steer, ⌘-click to queue',
  size: 'wide', rec: 'A',
  now: CS_COMPOSER_NOW + ' A queued message can be steered from the queue afterwards (Steer beside Send Now).',
  nowImg: 'img/now-thread-working.png',
  issues: ['You picked Steer as the default: a message sent mid-turn goes into the running turn, and ⌘-click (or ⌘↵) queues it instead.'],
  options: [
    {
      key: 'A', name: 'Send becomes Steer, Stop beside it', from: 't3code’s ComposerPrimaryActions',
      desc: 'With text typed while the agent works, Stop stays and Send shows as Steer (↑) beside it. Its tooltip: “Click to steer, ⌘-click to queue”. ↵ steers, ⌘↵ queues. Settings › Threads gets t3code’s Follow-ups row: “Queue follow-ups while the agent runs or steer the current run. Press ⌘ + Enter to do the opposite for one message.” with Steer ⌄ / Queue.',
      good: 't3code’s, word for word; Stop is always where it was.', cost: 'Two round buttons side by side.',
      mock: () => csThreadColumn({ composer: csComposer({ text: CS_TYPED, working: true, send: `${csStop()}${csSteer()}` }) + csTip('Click to steer, ⌘-click to queue', 'right:20px;bottom:64px'), h: 420 }),
    },
    {
      key: 'B', name: 'One button that says what it does', from: 'new',
      desc: 'Stop stays; the send button carries its word: “Steer ↵”, and holding ⌘ turns it into “Queue ⌘↵”.',
      good: 'You see what Enter will do before pressing it.', cost: 'A wide button in a footer of icons.',
      mock: () => csThreadColumn({ composer: csComposer({ text: CS_TYPED, working: true, send: `${csStop()}<span class="row g1 sm" style="height:30px;padding:0 12px;border-radius:15px;background:var(--ac);color:#1b1f26;font-weight:500">${ic('steer', 'xs')}Steer <span style="opacity:.7">↵</span></span>` }), h: 420 }),
    },
    {
      key: 'C', name: 'Steer, with a hint line under the composer', from: 'new',
      desc: 'A’s buttons, and while the agent works a faint line under the composer reads “↵ steers into this turn · ⌘↵ queues it”.',
      good: 'Teaches the shortcut without hovering.', cost: 'A line of text under the composer while it works.',
      mock: () => csThreadColumn({ composer: csComposer({ text: CS_TYPED, working: true, send: `${csStop()}${csSteer()}`, hint: `<div class="xs" style="color:var(--ph);margin:6px 4px 0">↵ steers into this turn · ⌘↵ queues it</div>` }), h: 430 }),
    },
  ],
});

// 3. The queue.
TOPICS.push({
  id: 'queue', section: 'Composer', title: 'Queued messages',
  size: 'wide', rec: 'A',
  now: 'Queued messages sit over the composer in a list that starts open (“2 queued”), each with Edit, Steer, Send Now (moves it first and stops the turn) and ×, and Clear All (<code>activity_bar.rs</code>). Edit takes the message off the queue and puts it in the composer; sending it queues it again, last.',
  nowImg: 'img/now-thread-working.png',
  options: [
    {
      key: 'A', name: 'Edit in place of the composer, keeping its place', from: 't3code’s QueuedRunsControl and useQueuedRunEdit',
      desc: '“2 queued messages” over the composer, each row its text and, on hover, “Send into the current turn” (↑), Edit (pencil) and ×. Edit puts it in the composer but keeps its place in the queue: the row shows it’s being edited and Send becomes “Update queued message”. Send Now goes; steering it does what Send Now did for agents that can’t steer.',
      good: 't3code’s; an edit no longer moves the message to the back.', cost: 'Send Now’s “stop and send” is gone as a separate button.',
      mock: () => csThreadColumn({ above: csQueueBox(`${csQueueRow(CS_QUEUED[0], csMuted('Editing…'), { first: true, editing: true })}${csQueueRow(CS_QUEUED[1], `<span class="row g2 mu">${ic('steer', 'xs')}${ic('pencil', 'xs')}${ic('x', 'xs')}</span>`)}`, `<div class="row xs" style="height:24px;padding:0 10px;color:var(--mu);border-bottom:1px solid var(--b)">2 queued messages</div>`), composer: csComposer({ text: CS_QUEUED[0], working: true, send: `${csStop()}<span class="row g1 sm" style="height:30px;padding:0 12px;border-radius:15px;background:var(--ac);color:#1b1f26">Update queued message</span>` }), h: 520 }),
    },
    {
      key: 'B', name: 'Today’s queue, t3code’s look', from: 'agentZ’s queue with t3code’s rows',
      desc: 'Today’s buttons (Edit, Steer, Send Now, ×) as icons on hover in t3code’s rows; Edit still takes the message off the queue.',
      good: 'Nothing changes in how it works.', cost: 'Editing still sends the message to the back.',
      mock: () => csThreadColumn({ above: csQueueBox(`${csQueueRow(CS_QUEUED[0], `<span class="row g2 mu">${ic('pencil', 'xs')}${ic('steer', 'xs')}${ic('play', 'xs')}${ic('x', 'xs')}</span>`, { first: true })}${csQueueRow(CS_QUEUED[1], '')}`, `<div class="row xs" style="height:24px;padding:0 10px;color:var(--mu);border-bottom:1px solid var(--b)">2 queued<span class="grow"></span>Clear all</div>`), h: 500 }),
    },
    {
      key: 'C', name: 'Queued messages as faded bubbles at the end', from: 'chat apps',
      desc: 'Each queued message shows at the end of the conversation as your bubble, faded, marked “Queued”, with Steer, Edit and × on hover; it becomes a normal bubble once sent.',
      good: 'Reads like the conversation it’ll be.', cost: 'Mixes what’s sent with what isn’t; long queues push the conversation up.',
      mock: () => csThreadColumn({ conversation: `${csWorkingConversation()}${CS_QUEUED.map((text) => `<div style="opacity:.55">${puBubble(text, { after: `<span class="xs" style="color:var(--ph);margin-top:3px">Queued</span>` })}</div>`).join('')}`, h: 560 }),
    },
  ],
});

// 4. Changing the agent mid-turn.
TOPICS.push({
  id: 'agent-mid-turn', section: 'Composer', title: 'Changing the agent while it works',
  size: 'wide', rec: 'A',
  now: 'The agent picker is greyed out while the agent works; between turns, picking another agent or account carries the thread on with it, and its next message brings a context handoff (t3code’s divider “Context handoff · Claude Agent → Devin”). t3code doesn’t lock its picker: the pick applies to the next turn.',
  nowImg: 'img/now-thread-working.png',
  options: [
    {
      key: 'A', name: 'Pick any time; it answers from the next message', from: 't3code (no lock on the picker)',
      desc: 'The picker works while the agent does. The running turn goes on with the agent it started on; the composer already shows the new one, and the next message (a queued one too) goes to it with the handoff. A steer still goes to the running agent.',
      good: 'Never blocked; matches t3code.', cost: 'For a moment the composer shows an agent that isn’t the one working.',
      mock: () => csThreadColumn({ composer: csComposer({ working: true, agent: 'devin', left: csChip(`${csLogo('devin')}Opus 5.5 · High ${ic('chev-down', 'xs mu')}`, 'background:rgba(255,255,255,.05)'), right: csRing(25) }), h: 420 }),
    },
    {
      key: 'B', name: 'A, with a note of what happens', from: 'new',
      desc: 'A, and a line over the composer says “Devin answers from your next message · Claude Agent finishes this turn”, with Undo.',
      good: 'Says plainly who answers what.', cost: 'One more line over the composer.',
      mock: () => csThreadColumn({ above: `<div class="row g2 sm" style="margin:0 16px 6px;padding:6px 10px;border:1px solid var(--b);border-radius:8px;background:var(--panel)">${csLogo('devin')}<span class="grow">Devin answers from your next message · Claude Agent finishes this turn</span><span style="color:var(--ac)">Undo</span></div>`, composer: csComposer({ working: true, agent: 'devin', left: csChip(`${csLogo('devin')}Opus 5.5 · High ${ic('chev-down', 'xs mu')}`, 'background:rgba(255,255,255,.05)'), right: csRing(25) }), h: 450 }),
    },
    {
      key: 'C', name: 'Ask: after this turn, or stop and switch now', from: 'new',
      desc: 'Picking another agent mid-turn opens a small menu: “After this turn” (A) or “Stop and switch now”, which stops the turn and sends what’s typed to the new agent.',
      good: 'Lets you cut a turn that’s going wrong.', cost: 'A question every time.',
      mock: () => csThreadColumn({ composer: csComposer({ working: true }) + `<div class="menu" style="left:40px;bottom:58px"><div class="it hl">${csLogo('devin')}Switch to Devin after this turn</div><div class="it">${ic('stop', 'sm')}Stop and switch now</div></div>`, h: 420 }),
    },
  ],
});

// 5. Model or effort mid-turn.
TOPICS.push({
  id: 'model-mid-turn', section: 'Composer', title: 'Changing the model or effort while it works',
  size: 'wide', rec: 'A',
  now: 'The model and effort pickers work mid-turn and agentZ sends the change at once (<code>set_config_option</code>); whether the running turn uses it is up to the agent (Claude Agent likely from its next step, Codex from the next turn: not verifiable without prompting real agents). The running turn and its reply’s footer show the thread’s current pick, so a switch Sonnet → Opus mid-turn labels the whole turn Opus.',
  nowImg: 'img/now-thread-working.png',
  options: [
    {
      key: 'A', name: 'The turn keeps the model it started on; a divider where it changed', from: 't3code’s model switch divider',
      desc: 'A turn’s working row, footer and tooltip name the model and effort it started on. A change mid-turn draws t3code’s small divider in the running turn where you made it (“Sonnet 5.5 → Opus 5.5”), and the footer says both (“Sonnet 5.5 → Opus 5.5”).',
      good: 'Honest about what ran, wherever the agent applied it.', cost: 'Can’t show the exact step the agent switched at.',
      mock: () => csThreadColumn({ conversation: `${puBubble(CS_ASK)}${csWorkingRow()}${csStep('terminal', 'Ran <span style="font-family:IBM Plex Mono,monospace">npm run build -- --profile</span>')}<div class="row g2 xs" style="color:var(--ph);margin:6px 0"><span style="flex:1;height:1px;background:var(--b)"></span>Sonnet 5.5 → Opus 5.5<span style="flex:1;height:1px;background:var(--b)"></span></div>${csStep('file', 'Read <span style="font-family:IBM Plex Mono,monospace">src/checkout/index.tsx</span>')}`, composer: csComposer({ working: true, model: 'Opus 5.5 · High' }), h: 440 }),
    },
    {
      key: 'B', name: 'Only the footer tells', from: 'agentZ’s reply footer',
      desc: 'Nothing in the running turn; once it ends, its footer’s agent icon tooltip lists “Started on Sonnet 5.5 · switched to Opus 5.5 at 9:43”.',
      good: 'Quiet.', cost: 'Easy to miss while it works.',
      mock: () => csFrame(`${puPara('Split the bundle; first load is down to 1.6 s.')}<div class="row" style="gap:12px;color:var(--ph)">${ic('clock', 'xs')}<span class="xs">2m 14s</span>${csLogo('claude', { size: 12 })}</div>${csTip('Started on Sonnet 5.5 · switched to Opus 5.5 at 9:43', 'left:90px;top:64px')}`, { h: 140 }),
    },
    {
      key: 'C', name: 'A, and the picker says when it applies', from: 'new',
      desc: 'A, and while the agent works the model menu notes under its list: “Claude Agent uses it from its next step” or, for agents that fix it per turn, “Applies from the next message”.',
      good: 'Sets the right expectation per agent.', cost: 'agentZ has to know each agent’s behavior; unknown agents get the cautious line.',
      mock: () => csFrame(`<div class="menu" style="left:200px;top:10px;width:260px"><div class="it">Sonnet 5.5</div><div class="it hl">${ic('check', 'xs')}Opus 5.5</div><div class="it">Haiku 5.5</div><div class="hr"></div><div class="xs" style="padding:6px 10px;color:var(--ph)">Claude Agent uses it from its next step.</div></div>`, { h: 200 }),
    },
  ],
});
