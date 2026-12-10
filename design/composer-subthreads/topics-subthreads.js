// Part 2: subthreads, where they open, their tree, how the parent shows them, their composer,
// and an agent's own subagents.

const CS_SUB_NOW = 'A subthread opens full screen, with the breadcrumb project / parent / subthread, “Subagent of · parent” at the top, the parent’s task folded to one line, and a composer (Devin’s, as any thread’s, with mode and model but no agent picker). The panel’s Lineage lists the parent. In the parent, the subthreads it started share a card (“Started 3 subthreads · 3 running”: a row each with Stop and Open ↗), and Lineage lists them flat with their times.';

// 6. Where a subthread opens.
const csParentMini = () => `<div class="col grow" style="min-width:0"><div class="row g2" style="height:36px;border-bottom:1px solid var(--b);padding:0 12px;font-size:13px">${puMono()}<span class="mu">storefront</span><span class="mu">/</span>Speed up the checkout page</div><div class="grow" style="padding:12px 18px;overflow:hidden">${puBubble(CS_ASK)}${csWorkingRow('Working for 6m')}${csStep('terminal', 'Ran <span style="font-family:IBM Plex Mono,monospace">npm run build -- --profile</span>')}${puPara('The bundle is 1.4 MB. I started three subthreads: one splits the bundle, one memoizes the cart, one measures on a phone.')}</div><div style="padding:6px 12px 12px">${csComposer({ working: true })}</div></div>`;
const csSubPane = ({ w = 340, h = 520 } = {}) => csSidePanel(`<div class="row g2" style="height:36px;border-bottom:1px solid var(--b);padding:0 10px;font-size:13px">${csAvatar(CS_SUBS[1], { size: 20 })}<span class="grow trunc">${CS_SUBS[1].title}</span>${csMuted('6m')}${ic('maximize2', 'xs mu')}${ic('x', 'xs mu')}</div><div class="grow" style="padding:10px 12px;overflow:hidden">${puPara('Moving the address autocomplete into its own chunk. The vendor chunk drops from 410 kB to 160 kB.', 'font-size:13px')}${csStep('terminal', 'Ran <span style="font-family:IBM Plex Mono,monospace">npm run build</span>')}</div><div style="padding:6px 10px 10px">${csComposer({ placeholder: 'Message the subthread…', working: true, agentName: 'Claude Agent', right: '' })}</div>`, { w, h });
TOPICS.push({
  id: 'sub-open', section: 'Subthreads', title: 'Where a subthread opens',
  size: 'wide', rec: 'C',
  now: CS_SUB_NOW, nowImg: 'img/now-subthread.png',
  options: [
    {
      key: 'A', name: 'Full screen, as today', from: 'agentZ today (t3code’s main view)',
      desc: 'A click opens the subthread in place of its parent; the breadcrumb and ⌃− go back.',
      good: 'Room for its whole conversation.', cost: 'You lose sight of the parent while you read it.',
      mock: () => frame(`<div class="row" style="height:100%;align-items:stretch">${csParentMini().replace('Speed up the checkout page', 'Speed up the checkout page <span class="mu">/</span> Split the checkout bundle')}</div>`, { w: 760, h: 520 }),
    },
    {
      key: 'B', name: 'Beside the parent, in the side panel', from: 't3code’s Subagents panel (side thread pane)',
      desc: 'A click opens it in the right panel, beside the parent: its title, time, Open full screen and ×, its conversation and its own composer. The parent keeps working where you see it.',
      good: 'Parent and child side by side; quick to look in on several.', cost: 'Narrow for a long conversation.',
      mock: () => frame(`<div class="row" style="height:100%;align-items:stretch">${csParentMini()}${csSubPane()}</div>`, { w: 900, h: 520 }),
    },
    {
      key: 'C', name: 'A setting, with ⌘-click for the other', from: 't3code’s “Subagents and side chats” setting (sideThreadOpenTarget, #52117)',
      desc: 'Settings › Subthreads: “Where a click opens a subthread or a subchat. ⌘-click or middle-click opens it in the main view instead.” Side panel (default) or Main view. A click opens it there; ⌘-click the other.',
      good: 't3code’s; both ways, one click each.', cost: 'A setting to explain.',
      mock: () => csSettingsPage('Subthreads', puGroup('Subthreads and subchats', puSetRow('Where they open', 'Where a click opens a subthread or a subchat. ⌘-click or middle-click opens it in the main view instead.', puDrop('Side panel'), { first: true }) + puSetRow('Subthreads at once', 'How many subthreads a thread runs at once; more wait their turn.', puStepper('4'))), { h: 360 }),
    },
  ],
});

// 7. The tree.
const csTreeRow = (sub, { depth = sub.depth, rail = false, open = false } = {}) => `<div class="row g2" style="position:relative;min-height:44px;padding:4px 12px 4px ${12 + Math.min(depth, 3) * 18}px">${depth > 0 ? `<span style="position:absolute;left:${4 + depth * 18}px;top:0;height:50%;width:8px;border-left:1px solid var(--b);border-bottom:1px solid var(--b);border-bottom-left-radius:4px"></span>` : ''}${csAvatar(sub)}<span class="grow col" style="min-width:0"><span class="row g15" style="font-size:13px"><span class="trunc">${sub.title}</span>${open ? '<span style="width:6px;height:6px;border-radius:50%;background:var(--ac);flex:none"></span>' : ''}<span class="grow"></span><span class="xs">${csStateText(sub)}</span></span><span class="xs trunc" style="color:var(--ph)">${sub.preview}</span></span></div>`;
TOPICS.push({
  id: 'sub-tree', section: 'Subthreads', title: 'Subthreads of subthreads',
  size: 'medium', rec: 'A',
  now: 'A subthread may delegate only with <code>canDelegate</code>; Lineage lists a thread’s own subthreads flat (Running, then the rest), so a subthread’s children show only once you open it.',
  nowImg: 'img/now-thread-working.png',
  options: [
    {
      key: 'A', name: 'One tree, indented with corner lines', from: 't3code’s ThreadSubagentsPanel (SubagentRowLayout)',
      desc: 'The panel lists the whole tree: each row the agent’s logo (a dot while it runs), the title, its time or state, and its latest line under it; children indent under their parent with a corner line, up to 3 levels. A dot marks the one that’s open. Hover shows the model and result.',
      good: 't3code’s; the whole family at a glance.', cost: 'Deep trees get narrow (capped at 3 levels).',
      mock: () => frame(`${csPanelTop()}${puLineageHead('Subthreads · 2 running · 1 queued')}${CS_SUBS.map((sub, index) => csTreeRow(sub, { open: index === 1 })).join('')}`, { w: 340, h: 420 }),
    },
    {
      key: 'B', name: 'Flat, each child naming its parent', from: 'new',
      desc: 'One flat list in start order; a child has “↳ Split the checkout bundle” under its title.',
      good: 'Simple; full width for titles.', cost: 'The family shape is hard to see.',
      mock: () => frame(`${csPanelTop()}${puLineageHead('Subthreads · 2 running · 1 queued')}${CS_SUBS.map((sub) => csTreeRow({ ...sub, preview: sub.depth ? '↳ Split the checkout bundle' : sub.preview }, { depth: 0 })).join('')}`, { w: 340, h: 420 }),
    },
    {
      key: 'C', name: 'A, with families folded', from: 't3code’s workflow groups (workflowExpanded)',
      desc: 'A, but a subthread with children folds them under a count (“2 subthreads”) that opens on a click; a family with one running starts open.',
      good: 'Stays short with many tasks.', cost: 'A click to see grandchildren.',
      mock: () => frame(`${csPanelTop()}${puLineageHead('Subthreads · 2 running · 1 queued')}${csTreeRow(CS_SUBS[0])}${csTreeRow(CS_SUBS[1])}<div class="row g1 xs" style="padding:0 12px 6px 48px;color:var(--mu)">${ic('chev-right', 'xs')}2 subthreads · 1 running</div>${csTreeRow(CS_SUBS[4])}`, { w: 340, h: 360 }),
    },
  ],
});

// 8. In the parent's conversation.
const csCardRow = (sub, { preview = false } = {}) => `<div class="row g2" style="min-height:${preview ? 44 : 32}px;padding:4px 12px;border-top:1px solid var(--b);font-size:13px">${csStateIcon(sub.state)}${csAvatar(sub, { size: 20 })}<span class="grow col" style="min-width:0"><span class="row g15"><span class="trunc">${sub.title}</span>${csMuted(`· ${sub.model}`)}</span>${preview ? `<span class="xs trunc" style="color:var(--ph)">${sub.preview}</span>` : ''}</span><span class="xs">${csStateText(sub)}</span>${sub.state === 'running' ? `<span style="color:var(--del);display:inline-flex">${ic('stop', 'xs')}</span>` : ''}<span class="sm" style="color:var(--ac)">Open</span></div>`;
const CS_TOP = CS_SUBS.filter((sub) => sub.depth === 0);
TOPICS.push({
  id: 'sub-in-parent', section: 'Subthreads', title: 'Subthreads in the parent’s conversation',
  size: 'wide', rec: 'A',
  now: 'In the parent, the subthreads it started share one card, “Started 3 subthreads · 3 running”: a row each with a state icon, the title and model, the time, Stop and Open ↗. Nothing says which agent runs each one or what it is doing; you open it to see. Lineage in the panel lists them flat with their times.', nowImg: 'img/now-thread-working.png',
  options: [
    {
      key: 'A', name: 'Cards with the agent and its latest line', from: 't3code’s subagent cards (subagentCardDetail)',
      desc: 'The “Started 3 subthreads” card keeps its rows, each now with the agent’s logo (a dot while it runs), the title and model, and its latest line (or its result once done) under it; the time, Stop and Open at the right. A click opens it where the setting says.',
      good: 'See what each one is doing without opening it.', cost: 'Rows twice as tall.',
      mock: () => csFrame(`${puBubble(CS_ASK)}<div style="border:1px solid var(--b);border-radius:8px;overflow:hidden"><div class="row" style="height:32px;padding:0 12px;font-size:13px">Started 3 subthreads ${csMuted('&nbsp;· 1 running · 1 queued')}</div>${CS_TOP.map((sub) => csCardRow(sub, { preview: true })).join('')}</div>`, { w: 700, h: 330 }),
    },
    {
      key: 'B', name: 'Today’s card with the agent’s logo', from: 'agentZ today',
      desc: 'Today’s one-line rows, with each subthread’s agent logo in its color.',
      good: 'Compact.', cost: 'You open one to see what it’s doing.',
      mock: () => csFrame(`${puBubble(CS_ASK)}<div style="border:1px solid var(--b);border-radius:8px;overflow:hidden"><div class="row" style="height:32px;padding:0 12px;font-size:13px">Started 3 subthreads ${csMuted('&nbsp;· 1 running · 1 queued')}</div>${CS_TOP.map((sub) => csCardRow(sub)).join('')}</div>`, { w: 700, h: 280 }),
    },
    {
      key: 'C', name: 'A live strip over the composer', from: 't3code’s ProviderSubagentBar',
      desc: 'The card stays where they started; while any run, a strip over the composer shows their logos and “2 subthreads working · Split the checkout bundle 6m”, opening the panel on a click.',
      good: 'Always in sight, however far the conversation scrolls.', cost: 'One more strip over the composer.',
      mock: () => csThreadColumn({ above: `<div class="row g2 sm" style="margin:0 16px 6px;padding:6px 10px;border:1px solid var(--b);border-radius:8px;background:var(--panel)">${csAvatar(CS_SUBS[1], { size: 20 })}${csAvatar(CS_SUBS[2], { size: 20 })}<span class="grow">2 subthreads working ${csMuted('· Split the checkout bundle 6m')}</span>${ic('panel-right', 'sm mu')}</div>`, h: 460 }),
    },
  ],
});

// 9. A subthread's composer.
TOPICS.push({
  id: 'sub-composer', section: 'Subthreads', title: 'Messaging a subthread',
  size: 'wide', rec: 'A',
  now: 'A subthread agentZ delegated has a composer (its mode and model, no agent picker); your message goes to it without telling its parent. An agent’s own subagents, a queued task and one on another machine have none.',
  nowImg: 'img/now-subthread.png',
  options: [
    {
      key: 'A', name: 'The same composer as any thread', from: 't3code’s sideThreadComposer',
      desc: 'Topic 1’s composer, who-answers chip included: you can change its model and effort, and Steer / ⌘-click Queue work as in a thread. The placeholder says “Message the subthread…”.',
      good: 'Nothing new to learn; full control.', cost: 'Changing its agent makes it a different subthread in all but name.',
      mock: () => frame(`<div class="row" style="height:100%;align-items:stretch">${csParentMini()}${csSubPane()}</div>`, { w: 900, h: 520 }),
    },
    {
      key: 'B', name: 'A, without changing its agent', from: 'agentZ today',
      desc: 'A’s composer, but the chip only changes model and effort; the agent is fixed as the parent chose it.',
      good: 'Keeps what was delegated.', cost: 'To move it to another agent, delegate again.',
      mock: () => csThreadColumn({ conversation: `<div class="row g1 xs" style="justify-content:center;color:var(--mu);margin-bottom:10px">${ic('bot', 'xs')}Subagent of · Speed up the checkout page</div>${puPara('Moving the address autocomplete into its own chunk.')}`, composer: csComposer({ placeholder: 'Message the subthread…', working: true, left: csChip(`${csLogo('claude')}Claude Agent · ${ic('lock', 'xs mu')}`), model: 'Opus 5.5 · High' }), h: 380 }),
    },
    {
      key: 'C', name: 'A, telling the parent too', from: 'new',
      desc: 'A, with a switch under the composer: “Tell the parent” (off): on, the parent hears what you asked when the subthread ends.',
      good: 'The parent isn’t surprised by work it didn’t ask for.', cost: 'Another control.',
      mock: () => csThreadColumn({ conversation: puPara('Moving the address autocomplete into its own chunk.'), composer: csComposer({ placeholder: 'Message the subthread…', working: true, hint: `<div class="row g2 xs" style="color:var(--mu);margin:6px 4px 0">${puSwitch(false)}Tell the parent</div>` }), h: 360 }),
    },
  ],
});

// 10. An agent's own subagents.
const csReadOnlyBar = (text, action = '') => `<div class="row g2 sm" style="height:44px;border:1px solid var(--b);border-radius:12px;background:var(--panel);padding:0 12px;color:var(--mu)">${ic('lock', 'sm')}<span class="grow">${text}</span>${action}</div>`;
TOPICS.push({
  id: 'own-subagents', section: 'Subthreads', title: 'An agent’s own subagents',
  size: 'wide', rec: 'A',
  now: 'Claude’s own subagents (its Agent tool) open like subthreads, marked Subthread, with no composer and nothing saying why: the space just ends (thread “Room 7 NVIDIA 384.76 reinstall”). ACP can’t message them; t3code shows them read-only too.',
  nowImg: 'img/now-subagent.png',
  options: [
    {
      key: 'A', name: 'Marked Subagent, with t3code’s read-only bar', from: 't3code’s ReadOnlyComposerBar for provider subagents',
      desc: 'The crumb and Lineage say “Subagent” (agentZ’s own stay “Subthread”), and where the composer would be: “Claude runs this subagent itself, so it takes no messages. Message its parent instead.” with Open Parent.',
      good: 'Says why, and where to go.', cost: 'A bar that does nothing but explain.',
      mock: () => csThreadColumn({ conversation: `<div class="row g1 xs" style="justify-content:center;color:var(--mu);margin-bottom:10px">${csLogo('claude', { size: 11 })}Claude’s subagent of · Install NVIDIA Drivers Across Room 8</div>${puPara('Reinstalled 384.76 on PC-61 through PC-70; all ten boot to the game launcher.')}`, composer: csReadOnlyBar('Claude runs this subagent itself, so it takes no messages. Message its parent instead.', `<span class="btn sm">Open Parent</span>`), h: 330 }),
    },
    {
      key: 'B', name: 'A quiet line at the end', from: 'new',
      desc: 'Marked Subagent; the conversation ends with a faint centered line, “Claude’s own subagent · read-only”.',
      good: 'Light.', cost: 'Easy to overlook.',
      mock: () => csThreadColumn({ conversation: `${puPara('Reinstalled 384.76 on PC-61 through PC-70; all ten boot to the game launcher.')}`, composer: `<div class="xs" style="text-align:center;color:var(--ph);padding:10px">Claude’s own subagent · read-only</div>`, h: 260 }),
    },
    {
      key: 'C', name: 'Only inside the parent’s tool call', from: 'Zed’s agent panel',
      desc: 'They don’t open as threads at all: the parent’s subagent tool call opens to their conversation inline, and Lineage doesn’t list them.',
      good: 'Nothing that looks like a thread you can’t talk to.', cost: 'A long subagent makes a long tool call; no full view.',
      mock: () => csFrame(`${csStep('bot', 'Claude subagent: <b style="color:var(--t)">Room 7 NVIDIA 384.76 reinstall</b> · 36m')}<div style="margin:4px 0 0 22px;padding:8px 12px;border-left:2px solid var(--b);font-size:13px;color:var(--mu)">Reinstalled 384.76 on PC-61 through PC-70; all ten boot to the game launcher.</div>`, { h: 160 }),
    },
  ],
});
