// Topics 5 to 8: the subthreads' list, the top of an open one, going between them, and the
// parent's conversation.

const sfListPanel = (html, h = 400) => frame(`<div class="col" style="width:100%;height:100%;background:var(--panel);padding-top:4px;overflow:hidden">${html}</div>`, { w: 300, h });
TOPICS.push({
  id: 'list', section: 'Subthreads', title: 'The list of subthreads', size: 'narrow', rec: 'A',
  now: '“Lineage · 2 running”, a “Running” group, and the ended ones folded under “Previous agents”. One that waits for your approval sits under Running with the same blue dot as the rest; only its second line, “Edit .env”, hints at it. The one you have open isn’t marked.',
  nowImg: 'img/now-list.png',
  issues: ['A subthread waiting for you looks like one that’s working.', 'A failed one is hidden in a folded group.', 'Nothing marks the one that’s open.'],
  options: [
    { key: 'A', name: 'What needs you first, answered there', from: 'herdr’s attention order; agentZ’s sidebar states',
      desc: 'One list: needs you, failed, running, then done. Each dot has its state’s color, the open one is highlighted, and an approval has its buttons in the row.',
      good: 'You see what’s stuck and unstick it without opening it.', cost: 'Rows move as states change.',
      mock: () => sfListPanel(`${pnHeading('Subthreads · 1 needs you · 1 running')}${[sfReview, sfLogin, sfPort, sfTests].map((item) => sfRow(item, { open: item === sfPort, answers: true })).join('')}`) },
    { key: 'B', name: 'One line each', from: 'agentZ’s Archived rows; Zed’s thread list',
      desc: 'The dot, the title, and the state or time. What it’s doing shows on hover.',
      good: 'Twelve fit where five do now.', cost: 'You can’t see what each is doing.',
      mock: () => sfListPanel(`${pnHeading('Subthreads · 1 needs you · 1 running')}${sfSubs.map((item) => `<div class="sf-row ${item === sfPort ? 'on' : ''}" style="align-items:center;height:28px;padding:0 10px">${sfDot(item.state)}<span class="grow trunc" style="font-size:13px">${item.title}</span><span class="xs" style="color:var(--${item.state === 'pending' || item.state === 'failed' ? SF_STATE[item.state][1] : 'ph'})">${item.state === 'pending' ? 'Needs you' : item.state === 'failed' ? 'Failed' : item.time}</span></div>`).join('')}`, 220) },
    { key: 'C', name: 'Cards with the last steps', from: 'Zed’s subagent cards',
      desc: 'Each running one is a small card with its last two steps, updating live; ended ones are one line.',
      good: 'Follow the work without opening anything.', cost: 'Two running ones fill the panel.',
      mock: () => sfListPanel(`${pnHeading('Subthreads · 1 needs you · 1 running')}${[[sfReview, ['Read src/lib/pay.ts', 'Wants to run npm audit']], [sfPort, ['Edited IconPicker.tsx +118', 'Running cargo test -p icons']]].map(([item, steps]) => `<div class="card" style="margin:4px 8px;padding:8px 10px"><div class="row g2" style="font-size:13px">${sfIcon(item)}<span class="grow trunc b5">${item.title}</span><span class="xs">${sfState(item)}</span></div>${steps.map((s) => `<div class="xs ph trunc" style="padding:3px 0 0 24px">${s}</div>`).join('')}</div>`).join('')}${[sfTests, sfLogin].map((item) => sfRow(item)).join('')}`) },
    { key: 'D', name: 'Today’s groups, with states', from: 'agentZ today (t3code’s Lineage)',
      desc: 'Running and Previous agents stay. Each dot gets its state’s color, a waiting one says “Needs you”, and the open one is highlighted.',
      good: 'The smallest change.', cost: 'Failed ones stay folded away.',
      mock: () => sfListPanel(`${pnHeading('Lineage · 2 running')}${pnHeading('Running')}${sfRow(sfPort, { open: true })}${sfRow(sfReview)}${pnRowItem('bot', 'Previous agents', '<span class="xs delc">1 failed</span>&nbsp;<span class="xs ph">2</span>' + pnChev(false))}`, 260) },
  ],
});

const sfTopScene = (top, item = sfTests) => (ui) => frame(`<div class="col" style="width:100%;height:100%">${ui.bar([item], 0, {})}${sfConversation({ item, top })}</div>`, { w: 480, h: 600 });
const sfResult = `<div class="card" style="padding:0;font-size:13px;border-color:rgba(161,193,129,.45)"><div class="row g2" style="height:30px;padding:0 10px;border-bottom:1px solid var(--bv)"><span class="okc">${ic('check', 'sm')}</span><span class="b5 grow">Done in 2m 30s</span><span class="okc sm">+214</span><span class="delc sm">−0</span><span class="btn sm">Changes</span></div><div style="padding:8px 10px;line-height:19px">Added nine tests for the cart, the pay button and the failed payment. All pass.</div></div>`;
TOPICS.push({
  id: 'top', section: 'Subthreads', title: 'The top of an open subthread', size: 'medium', rec: 'A',
  now: 'It opens at the end of its conversation. What it was asked is a card at the very top, which you scroll up to; its result is wherever its last message is, and the files it changed aren’t shown.',
  nowImg: 'img/now-subthread-1600.png',
  options: [
    { key: 'A', name: 'The task on one line, then the result', from: 't3code’s SubagentTooltipContent; new',
      desc: 'The task stays pinned as one line that opens. Once it ends, its result follows: outcome, time, lines changed and Changes, which opens its diff.',
      good: 'Asked, answered, changed: in one look.', cost: 'The result repeats its last message.',
      mock: sfTopScene(`<div class="row g2 card" style="height:30px;padding:0 10px;font-size:13px">${ic('chev-right', 'xs mu')}<span class="mu none">Task</span><span class="trunc grow">Write tests for the checkout page: the cart, the pay button and…</span></div>${sfResult}`) },
    { key: 'B', name: 'Only the result, pinned', from: 'GitHub Actions’ job summary',
      desc: 'No task at the top; it’s the first message. Once done, the result card stays pinned over the conversation as you scroll.',
      good: 'The answer is always in sight.', cost: 'You scroll up to see what was asked.',
      mock: sfTopScene(sfResult) },
    { key: 'C', name: 'A footer when it ends', from: 'agentZ’s turn footer',
      desc: 'The conversation is as today. When it ends, a line at the bottom has its time, lines changed, Changes and Open Parent.',
      good: 'It’s where you already are: the end.', cost: 'Nothing about the task.',
      mock: (ui) => frame(`<div class="col" style="width:100%;height:100%">${ui.bar([sfTests], 0, {})}${sfConversation({ item: sfTests, composer: false })}<div class="row g2" style="height:36px;flex:none;border-top:1px solid var(--b);padding:0 12px;font-size:12px"><span class="okc">${ic('check', 'sm')}</span>Done in 2m 30s<span class="okc">+214</span><span class="grow"></span><span class="btn sm">Changes</span><span class="btn sm">Open Parent</span></div>${pnComposer('Message the subthread…', true)}</div>`, { w: 480, h: 600 }) },
    { key: 'D', name: 'As it is', from: 'agentZ today', desc: 'The task’s card, then the conversation.', good: 'Nothing changes.', cost: 'The outcome stays buried.',
      mock: sfTopScene(sfTaskCard(sfTests)) },
  ],
});

const sfNavMenu = pnMenu([{ lbl: 'Subthreads' }, { label: `<span class="row g2">${sfDot('pending')} Review the pay route</span>`, kb: 'Needs you' }, { label: `<span class="row g2">${sfDot('working')} Port the icon picker</span>`, hl: true, kb: '6m' }, { label: `<span class="row g2">${sfDot('done')} Write checkout tests</span>`, kb: '2m 30s' }, { label: `<span class="row g2">${sfDot('failed')} Fix the flaky login test</span>`, kb: 'Failed' }], { left: 60, top: 36, w: 270 });
const sfCell = (item) => `<div class="col grow" style="min-width:0;border:1px solid var(--bv);border-radius:8px;overflow:hidden"><div class="row g2" style="height:32px;flex:none;padding:0 10px;font-size:12px;background:var(--panel);border-bottom:1px solid var(--bv)">${sfIcon(item)}<span class="b5 grow trunc" style="font-size:13px">${item.title}</span>${sfState(item)}</div>${sfConversation({ item, composer: false, top: '' })}</div>`;
TOPICS.push({
  id: 'between', section: 'Subthreads', title: 'Going from one subthread to the next', size: 'wide', type: 'multi', rec: 'AB',
  ask: 'Pick any.',
  now: 'Back to the details for each one, and each click leaves another tab. In full screen the list isn’t there at all.',
  nowImg: 'img/now-subthread-1600.png',
  options: [
    { key: 'A', name: 'The list at the left in Full', from: 'Mail’s list and message; Zed’s agent panel sidebar',
      desc: 'In Full, the parent’s subthreads are a list at the left, with their states and approvals. A click shows one at the right.',
      good: 'Go through eight subthreads with the arrow keys.', cost: 'Three columns with the sidebar.',
      mock: (ui) => sfWin(sfSide() + sfFull(`${ui.bar([sfPort], 0, { full: true })}<div class="row grow" style="align-items:stretch;min-height:0"><div class="sf-list">${sfList({ open: sfPort })}</div>${sfConversation({ item: sfPort })}</div>`)) },
    { key: 'B', name: 'One tab, reused', from: 'Zed’s and VS Code’s preview tabs',
      desc: 'A click on another subthread or file replaces the one in the tab, its title in italics. Writing to it, or a double-click, keeps the tab.',
      good: 'Looking around doesn’t leave ten tabs behind.', cost: 'Italics for “not kept” is an editor’s habit.',
      mock: (ui) => sfWin(sfSide() + sfThread() + sfColumn(`${ui.bar([{ ...sfPort, preview: true }], 0, {})}${sfConversation({ item: sfPort })}<span class="overlay-note" style="left:20px;top:420px">Italics: the next one you click takes its place</span>`, 460)) },
    { key: 'C', name: 'Next and previous, with a menu', from: 'agentZ’s breadcrumb; t3code’s thread switching',
      desc: 'The subthread’s name opens a menu of its siblings with their states, and Ctrl-Shift-↑ and ↓ step through them, at the side too.',
      good: 'Works at the side, where a list has no room.', cost: 'One more menu.',
      mock: (ui) => sfWin(sfSide() + sfThread() + sfColumn(`${ui.bar([sfPort], 0, {})}${sfConversation({ item: sfPort })}${sfNavMenu}`, 460)) },
    { key: 'D', name: 'All of them at once', from: 'herdr’s panes; agentZ’s Workspaces',
      desc: 'Full gets a “All” view: every running subthread live in a grid, up to six. A click opens one.',
      good: 'Watch a whole batch work.', cost: 'Tiny text at a laptop’s size, and the most to draw.',
      mock: () => sfWin(sfSide() + sfFull(`<div class="row g2" style="height:36px;flex:none;border-bottom:1px solid var(--b);padding:0 10px;font-size:13px">${sfBack}<span class="ph">/</span><span class="b5">All subthreads</span><span class="grow"></span>${sfSeg(true)}${ibtn('x')}</div><div class="col grow" style="padding:10px;gap:10px;min-height:0">${[[sfReview, sfPort], [sfTests, { ...sfPort, title: 'Translate the receipts', steps: [['Read', 'src/emails/receipt.tsx'], ['Edited', 'src/i18n/uz.json', '+41']], words: 'Uzbek and Russian are in. German is next.' }]].map((pair) => `<div class="row grow" style="gap:10px;align-items:stretch;min-height:0">${pair.map(sfCell).join('')}</div>`).join('')}</div>`)) },
  ],
});

const sfParent = (body, h = 470) => sfCrop(`<div class="pn-conv-col" style="height:100%"><div class="pn-messages">${pnBubble('Finish the checkout page')}<div class="pn-md"><p>I split it into four parts and started a subthread for each.</p></div>${body}</div></div>`, 720, h);
const sfCardRow = (item) => `<div class="row g2" style="min-height:34px;padding:0 10px;border-top:1px solid var(--bv);font-size:13px">${sfIcon(item)}<span class="b5 none">${item.title}</span><span class="ph sm trunc grow">${item.note}</span>${item.state === 'pending' ? '<span class="btn sm primary">Allow Once</span><span class="btn sm">Deny</span>' : item.state === 'failed' ? `<span class="btn sm">${ic('retry', 'xs')} Retry</span><span class="xs delc">Failed</span>` : `<span class="xs ph">${item.state === 'done' ? 'Done · ' : ''}${item.time}</span>`}</div>`;
const sfOldRow = (icon, color, verb, title, time) => `<div class="row g2" style="font-size:13px"><span style="color:var(--${color})">${ic(icon, 'sm')}</span><span class="mu none">${verb}</span><span class="trunc">${title}</span><span class="grow"></span><span class="xs ph">${time}</span><span class="pn-openlink">Open ${ic('external', 'xs')}</span></div>`;
TOPICS.push({
  id: 'parent', section: 'Subthreads', title: 'In the parent’s conversation', size: 'medium', rec: 'A',
  now: 'A card when they start, a separate “Subthread finished: …” row for each result, a “Waiting on 2 subthreads” line, and a permission card for each one that asks, all in different places.',
  nowImg: 'img/now-parent-1600.png',
  issues: ['Four kinds of row for one batch.', 'A failed one has no Retry.'],
  options: [
    { key: 'A', name: 'One card that keeps up', from: 'Zed’s subagent cards; GitHub’s checks list',
      desc: 'The batch’s card updates in place: states, results, approvals to answer and Retry on a failed one. No separate rows for each end. Once the card scrolls away, “Waiting on 2 subthreads” links back to it.',
      good: 'One place for the batch from start to end.', cost: 'Results no longer show at the moment they came in.',
      mock: () => sfParent(`<div class="card" style="padding:0;overflow:hidden"><div class="row g2" style="height:34px;padding:0 10px;font-size:13px"><span class="b5 grow">4 subthreads</span><span class="xs warnc">1 needs you</span><span class="xs ph">· 1 running · 1 done · <span class="delc">1 failed</span></span></div>${sfSubs.map(sfCardRow).join('')}</div><div class="pn-meta">Waiting on 2 subthreads ${ic('arrow-up', 'xs')}</div>`) },
    { key: 'B', name: 'The card, then one row for the results', from: 'agentZ’s “4 subthreads finished” row',
      desc: 'The start card stops changing once the turn moves on. As they end, one row collects the results and grows: “2 ended · 1 failed”, opened by default.',
      good: 'The conversation keeps its order in time.', cost: 'Two places for one batch.',
      mock: () => sfParent(`<div class="card" style="padding:8px 10px;font-size:13px"><span class="b5">Started 4 subthreads</span></div><div class="card" style="padding:0;overflow:hidden"><div class="row g2" style="height:32px;padding:0 10px;font-size:13px">${ic('chev-down', 'xs mu')}<span class="b5">2 ended</span><span class="delc sm">1 failed</span></div>${[sfTests, sfLogin].map(sfCardRow).join('')}</div><div class="card" style="padding:0;overflow:hidden;border-color:rgba(222,193,132,.5)">${sfCardRow(sfReview)}</div><div class="pn-meta">Waiting on 2 subthreads</div>`) },
    { key: 'C', name: 'As it is', from: 'agentZ today', desc: 'A row for each end, and a card for each question.', good: 'Nothing changes.', cost: 'Eight subthreads leave eight rows.',
      mock: () => sfParent(`<div class="card" style="padding:8px 10px;font-size:13px"><span class="b5">Started 4 subthreads</span></div>${sfOldRow('check', 'ok', 'Subthread finished:', 'Write checkout tests', '2m 30s')}${sfOldRow('alert', 'del', 'Subthread failed:', 'Fix the flaky login test', '12s')}<div class="pn-meta">Waiting on 2 subthreads</div><div class="card" style="padding:0;font-size:13px"><div class="row g2" style="height:32px;padding:0 10px;border-bottom:1px solid var(--bv)">${ic('alert', 'sm warnc')}<span class="mu">Claude in “Review the pay route” wants to:</span>npm audit</div><div style="padding:6px 10px"><div>✓ Allow once</div><div>× Deny</div></div></div>`) },
  ],
});
