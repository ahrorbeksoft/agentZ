// Topics 13 and 14: a turn that failed, in the sidebar and in its conversation.

const sfFailCard = ({ pill = '', third = '', extra = '' } = {}) => `<div class="pn-thread-card"><div class="pn-card-l1">${mono('ST', 'g')}<span>storefront</span><span class="grow"></span>${pill}</div><div class="pn-card-l2"><span class="trunc">Checkout page with pay button</span></div>${extra}<div class="pn-card-l3">${third || `${ic('laptop', 'sm')}<span>This Mac</span>`}<span class="grow"></span>${glyph('claude', 'sm')}</div></div>`;
const sfFailPill = `<span class="pill delc">${sfDot('failed')}Failed</span>`;
const sfFailList = (card) => frame(`<div class="col" style="width:100%;height:100%;background:var(--panel);padding-top:4px">${pnThreadCard(PN_THREADS[1])}${card}${pnThreadCard(PN_THREADS[3])}</div>`, { w: 280, h: 250 });
TOPICS.push({
  id: 'failed-sidebar', section: 'A failed turn', title: 'In the sidebar', size: 'narrow', rec: 'B',
  now: 'A turn that ended with an error says “Completed”, in green.', nowImg: 'img/now-failed.png',
  issues: ['Wrong: nothing tells you to go back to it.'],
  options: [
    { key: 'A', name: 'Failed, in red', from: 'agentZ’s state pills; GitHub Actions', desc: '“Failed” with a red dot where “Completed” was. It goes once you open the thread, as Completed does.', good: 'Reads like every other state.', cost: 'Doesn’t say why.',
      mock: () => sfFailList(sfFailCard({ pill: sfFailPill })) },
    { key: 'B', name: 'Failed, with why', from: 'new', desc: 'As A, with the error on the last line in place of the machine, and it stays until a retry or a new message.', good: '“Connection error” and “Usage limit” ask for different things.', cost: 'The machine’s name gives way to it.',
      mock: () => sfFailList(sfFailCard({ pill: sfFailPill, third: '<span class="delc trunc">API Error: Connection error</span>' })) },
    { key: 'C', name: 'Failed, with Retry on hover', from: 'agentZ’s Archive on hover', desc: 'As A; hovering the card shows Retry beside Archive.', good: 'Fix a dropped connection without opening the thread.', cost: 'Retries something you haven’t read.',
      mock: () => sfFailList(sfFailCard({ pill: `<span class="btn sm" style="height:20px">${ic('retry', 'xs')} Retry</span><span class="btn sm ghost" style="height:20px">Archive</span>` })) },
  ],
});

const sfFailConv = (body, callout = '') => sfCrop(`<div class="pn-conv-col" style="height:100%"><div class="pn-messages">${body}</div>${callout}${pnComposer()}</div>`, 640, 400);
const sfUserMsg = (under = '') => `<div class="col" style="align-items:flex-end;gap:4px">${pnBubble('Wire the pay button to the API')}${under}</div>`;
const sfPartial = '<div class="pn-md"><p>I’ll add the request in <b>pay.ts</b> first, then call it from the button. Let me</p></div>';
TOPICS.push({
  id: 'failed-thread', section: 'A failed turn', title: 'In the conversation', size: 'medium', rec: 'A',
  now: 'Your message says “Not sent · Retry” although the agent had started to answer it, and a red callout over the composer says “The agent stopped with an error”, with a second Retry. “Not sent” was picked in the Login round for a message that never got there.', nowImg: 'img/now-failed.png',
  issues: ['“Not sent” is untrue once there’s a reply.', 'Two Retry buttons for one failure.'],
  options: [
    { key: 'A', name: 'The error where the reply stopped', from: 'Zed’s thread error; t3code’s failed turn', desc: 'A red line ends the reply: what went wrong, after how long, Retry and Copy. No callout, and nothing under your message. “Not sent” stays for a message that got no reply at all.', good: 'One error, in the place it happened, kept in the history.', cost: 'It scrolls away with the conversation.',
      mock: () => sfFailConv(`${sfUserMsg()}${sfPartial}<div class="card sf-err" style="border-color:rgba(208,114,119,.45);background:rgba(208,114,119,.08);padding:0 10px;height:38px">${ic('alert', 'sm')}<span class="b5">Failed after 4s</span><span class="mu trunc grow">API Error: Connection error.</span><span class="btn sm">${ic('retry', 'xs')} Retry</span>${ibtn('copy')}</div>`) },
    { key: 'B', name: 'Only the callout over the composer', from: 'agentZ today, without “Not sent”', desc: 'Today’s callout with the only Retry. Your message has nothing under it once the agent has answered anything.', good: 'Always in sight.', cost: 'Gone once dismissed: the reply just stops.',
      mock: () => sfFailConv(`${sfUserMsg()}${sfPartial}`, `<div class="sf-err" style="align-items:flex-start;background:rgba(208,114,119,.12);border:1px solid rgba(208,114,119,.35);border-radius:10px;padding:9px 11px;margin-bottom:-4px">${ic('alert', 'sm')}<div class="grow"><div class="b5" style="color:var(--t)">The agent stopped with an error</div><div class="sm mu">API Error: Connection error.</div></div><span class="btn sm">Retry</span>${ibtn('x', 'sm')}</div>`) },
    { key: 'C', name: 'In the turn’s own line', from: 'agentZ’s “Worked for 29s”', desc: '“Worked for 4s” becomes “Failed after 4s · Connection error · Retry”, in red, over the reply.', good: 'The lightest.', cost: 'Over the reply, not where it stopped; easy to miss.',
      mock: () => sfFailConv(`${sfUserMsg()}<div class="sf-err sm">Failed after 4s <span class="mu">· Connection error ·</span> <span style="color:var(--ac)">Retry</span></div>${sfPartial}`) },
  ],
});
