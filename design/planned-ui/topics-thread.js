// Planned UI, part 2: editing an earlier message, turns that ended refused or at the output
// limit, an updated agent, Storage's additions and a server update that couldn't hand over.

const PU_EDIT_NOW = 'A sent message is a bubble at the right; under each finished reply are Copy, Fork from This Response, Reply to This Response, Start a Subchat and Read Aloud, then the time (<code>agent_view/reply_footer.rs</code>). A sent message can’t be edited. Sending an edit will replace the conversation from that message on: agentZ opens a new session handed the conversation before it, as Fork from This Response does (ACP can’t cut an agent’s conversation), and can put files back as they were before it (Revert’s checkpoints).';
const puConvFrame = (html, { w = 620, h = 420 } = {}) => frame(`<div style="padding:16px 22px 0;height:100%;overflow:hidden;position:relative">${html}</div>`, { w, h });
const puTip = (text, style) => `<span class="xs" style="position:absolute;${style};padding:4px 8px;background:var(--panel);border:1px solid var(--b);border-radius:6px;box-shadow:0 6px 16px rgba(0,0,0,.4);white-space:nowrap;z-index:5">${text}</span>`;
const puHoverRow = (icons, time = '9:45 AM') => `<div class="row" style="gap:10px;color:var(--ph);margin-top:4px;padding-right:4px"><span class="xs">${time}</span>${icons}</div>`;

// 7. Where Edit sits.
TOPICS.push({
  id: 'edit-where', section: 'Edit an earlier message', title: 'Where Edit sits',
  size: 'medium', rec: 'A',
  now: PU_EDIT_NOW, nowImg: 'img/now-finished-thread.png',
  issues: ['A typo or a wrong ask in an earlier message can only be fixed by sending another one, and the agent keeps both.'],
  options: [
    {
      key: 'A', name: 'Pencil under the message on hover', from: 't3code’s “Edit from here” (TimelineUserMessageRow)',
      desc: 'Hovering one of your messages shows a row under the bubble at the right: its time, a pencil (tooltip “Edit from Here”) and Copy. Off while the thread works.',
      good: 'Where t3code has it; matches the buttons under replies.', cost: 'Hidden until hover.',
      mock: () => puConvFrame(`${puPara(PU_REPLY1)}${puFooter('9:43 AM')}${puBubble(PU_ASK2, { after: puHoverRow(`<span style="color:var(--t);display:inline-flex">${ic('pencil-line', 'xs')}</span>${ic('copy', 'xs')}`) })}${puTip('Edit from Here', 'right:52px;top:208px')}${puFold('Worked for 41s')}`, { h: 300 }),
    },
    {
      key: 'B', name: 'Click the message to edit it in place', from: 'Zed’s agent panel (thread_view)',
      desc: 'Your messages are boxes that take a click: the text becomes editable in place, with × and ↵ floating on its top edge (“Editing will restart the thread from this point.”); Esc cancels. The composer isn’t used.',
      good: 'No button to find; you edit where you read.', cost: 'Not the composer the user asked for; a stray click starts an edit.',
      mock: () => puConvFrame(`${puPara(PU_REPLY1)}${puFooter('9:43 AM')}<div style="display:flex;justify-content:flex-end;padding:10px 0 12px;position:relative"><div style="width:78%;border:1px solid var(--bf);border-radius:10px;padding:8px 12px;line-height:21px;background:var(--ed)">Also check the signup and reset-password tests for the same race.<span class="cursor" style="display:inline-block;width:1px;height:16px;background:var(--t);vertical-align:middle"></span></div><span class="row g1" style="position:absolute;right:12px;top:0;padding:2px;border:1px solid var(--b);border-radius:6px;background:var(--panel)"><span class="ibtn sm" style="color:var(--del)">${ic('x', 'xs')}</span><span class="ibtn sm">↵</span></span></div><div style="opacity:.2">${puFold('Worked for 41s')}${puPara(PU_REPLY2)}</div>`, { h: 330 }),
    },
    {
      key: 'C', name: 'In a ⋯ menu', from: 'new',
      desc: 'Hovering your message shows ⋯ beside the bubble; its menu has Edit from Here, Copy and Fork from Here.',
      good: 'Room for more actions later.', cost: 'Two clicks to start an edit.',
      mock: () => puConvFrame(`${puPara(PU_REPLY1)}${puFooter('9:43 AM')}<div style="display:flex;justify-content:flex-end;align-items:center;gap:8px;padding:6px 0 12px;position:relative"><span class="ibtn hov">${ic('more', 'sm')}</span><div style="max-width:72%;background:#3a3f4b;border-radius:12px;padding:8px 12px;line-height:21px">${PU_ASK2}</div><div class="menu" style="left:120px;top:44px"><div class="it hl">${ic('pencil-line', 'sm')}Edit from Here</div><div class="it">${ic('copy', 'sm')}Copy</div><div class="it">${ic('fork', 'sm')}Fork from Here</div></div></div>`, { h: 300 }),
    },
    {
      key: 'D', name: 'Pencil beside the bubble', from: 'new',
      desc: 'On hover a pencil shows at the bubble’s left, centered on it, tooltip “Edit from Here”.',
      good: 'Close to the text; one click.', cost: 'Floats in the empty space at the left, unlike the rows under replies.',
      mock: () => puConvFrame(`${puPara(PU_REPLY1)}${puFooter('9:43 AM')}<div style="display:flex;justify-content:flex-end;align-items:center;gap:8px;padding:6px 0 12px"><span class="ibtn hov">${ic('pencil-line', 'sm')}</span><div style="max-width:72%;background:#3a3f4b;border-radius:12px;padding:8px 12px;line-height:21px">${PU_ASK2}</div></div>${puTip('Edit from Here', 'left:250px;top:180px')}`, { h: 300 }),
    },
    {
      key: 'E', name: 'Right-click only', from: 'new',
      desc: 'Right-clicking your message opens a menu with Edit from Here and Copy; nothing shows on hover.',
      good: 'Keeps the conversation quiet.', cost: 'Hard to discover.',
      mock: () => puConvFrame(`${puPara(PU_REPLY1)}${puFooter('9:43 AM')}${puBubble(PU_ASK2)}<div class="menu" style="left:330px;top:200px"><div class="it hl">${ic('pencil-line', 'sm')}Edit from Here</div><div class="it">${ic('copy', 'sm')}Copy</div></div>`, { h: 300 }),
    },
  ],
});

// 8. Editing in the composer.
const PU_EDITED = 'Also check the signup and reset-password tests for the same race.';
const puEditChip = (extra = '') => `<div class="row g15 sm" style="margin-bottom:8px;color:var(--mu)"><span class="row g15" style="height:22px;padding:0 8px;border-radius:5px;background:rgba(116,173,232,.12);color:var(--ac)">${ic('pencil-line', 'xs')}Editing your message from 9:45 AM</span>${extra}<span class="grow"></span>${ic('x', 'xs')}</div>`;
const puEditThread = ({ dimFrom = false, mark = false, above = '', composer, conversation } = {}) => {
  const bubble = mark ? puBubble(PU_ASK2).replace('background:#3a3f4b', 'background:#3a3f4b;outline:1px solid var(--bf)') : puBubble(PU_ASK2);
  const rest = bubble + puFold('Worked for 41s') + puPara(PU_REPLY2) + puFooter('9:47 AM');
  const all = conversation || `${puBubble(PU_ASK1)}${puFold('Worked for 3m 42s')}${puPara(PU_REPLY1)}${puFooter('9:43 AM')}${dimFrom ? `<div style="opacity:.3">${rest}</div>` : rest}`;
  return frame(`<div class="row" style="height:100%;align-items:stretch">${puThread({ header: puHeader('Fix the flaky login test'), conversation: all, above, composer: composer || puComposer({ text: PU_EDITED, top: puEditChip() }) })}</div>`, { w: 700, h: 640 });
};
TOPICS.push({
  id: 'edit-composer', section: 'Edit an earlier message', title: 'Editing in the composer',
  size: 'medium', rec: 'C',
  now: PU_EDIT_NOW, nowImg: 'img/now-finished-thread.png',
  options: [
    {
      key: 'A', name: 'A chip in the composer', from: 'agentZ’s Reply to This Response chip',
      desc: 'Edit puts the message’s text (and its images and files) in the composer, with a chip over it, “Editing your message from 9:45 AM” and ×, as Reply’s chip names a reply; the message is outlined in the conversation. Esc or × cancels and gives back what was typed before.',
      good: 'Reuses a known shape; the composer keeps working as usual.', cost: 'Doesn’t show how much the send will replace.',
      mock: () => puEditThread({ mark: true }),
    },
    {
      key: 'B', name: 'A banner over the composer', from: 'Zed’s callouts over the composer',
      desc: 'A bar over the composer says “Editing an earlier message. Sending replaces it and everything after it.” with Cancel; the text is in the composer below.',
      good: 'Says plainly what sending does.', cost: 'A full-width bar for a small state.',
      mock: () => puEditThread({ mark: true, composer: puComposer({ text: PU_EDITED }), above: puCallout({ tone: 'info', icon: 'pencil-line', title: 'Editing an earlier message', desc: 'Sending replaces it and everything after it.', actions: puButton('Cancel') }) }),
    },
    {
      key: 'C', name: 'Chip, and what goes dimmed', from: 'Zed’s edit overlay (thread_view), with A’s chip',
      desc: 'A’s chip, and everything from the edited message on is dimmed (Zed covers it at 80%), so you see what sending replaces; a click on the dimmed part cancels.',
      good: 'Shows the cost of the edit before it happens.', cost: 'The dimmed part is hard to read while editing.',
      mock: () => puEditThread({ dimFrom: true, composer: puComposer({ text: PU_EDITED, top: puEditChip('<span class="xs" style="color:var(--ph)">· replaces 2 messages</span>') }) }),
    },
    {
      key: 'D', name: 'Accent composer, Replace button', from: 'new',
      desc: 'The composer’s border turns the accent color and its send button reads “Replace”, with the chip from A.',
      good: 'Hard to miss that this send is different.', cost: 'A text button where the composer has an icon.',
      mock: () => puEditThread({ mark: true, composer: puComposer({ text: PU_EDITED, top: puEditChip(), border: 'var(--bf)', send: '<span class="btn sm primary">Replace</span>' }) }),
    },
    {
      key: 'E', name: 'Preview the cut', from: 'new',
      desc: 'While editing, the conversation stops at the message before the edited one, with “2 messages hidden while you edit · Cancel” where the rest was, as it will look once sent.',
      good: 'Shows the result exactly.', cost: 'The replaced part can’t be read while editing.',
      mock: () => puEditThread({ conversation: `${puBubble(PU_ASK1)}${puFold('Worked for 3m 42s')}${puPara(PU_REPLY1)}${puFooter('9:43 AM')}<div class="row g2 sm" style="height:30px;color:var(--mu);border:1px dashed var(--b);border-radius:6px;padding:0 10px">2 messages hidden while you edit<span class="grow"></span><span style="color:var(--ac)">Cancel</span></div>` }),
    },
  ],
});

// 9. Putting files back.
const puFileList = () => `<div style="margin:8px 0 0 24px;border:1px solid var(--b);border-radius:6px;padding:4px 0">${['tests/signup.spec.ts', 'tests/helpers/form.ts', 'playwright.config.ts'].map((path) => `<div class="row g2 sm" style="height:22px;padding:0 8px">${ic('file', 'xs mu')}<span class="grow" style="font-family:'IBM Plex Mono',monospace;font-size:11px">${path}</span><span class="okc xs">+${path.length % 9 + 2}</span><span class="delc xs">−${path.length % 4}</span></div>`).join('')}</div>`;
TOPICS.push({
  id: 'edit-files', section: 'Edit an earlier message', title: 'Putting files back',
  size: 'medium', rec: 'B',
  now: PU_EDIT_NOW + ' Revert today puts a thread’s files back to a turn’s checkpoint.', nowImg: 'img/now-finished-thread.png',
  options: [
    {
      key: 'A', name: 'Ask when Edit is clicked', from: 't3code’s “Edit from here?” dialog (ChatOverlayHosts.tsx)',
      desc: 'Edit asks first: “Edit from here?”, “Rewind to before this message. Your message returns to the composer. Put files back also undoes the 3 files changed since.”, with Cancel, Put Files Back Too and Keep Files.',
      good: 'One decision, made up front, as t3code does.', cost: 'A dialog before every edit, even a typo fix.',
      mock: () => frame(puDim(0.3) + puConfirm({ icon: 'pencil-line', w: 470, title: 'Edit from here?', message: 'Rewind to before this message. Your message returns to the composer. “Put Files Back Too” also undoes the 3 files changed since.', buttons: puGhost('Cancel') + puGhost('Put Files Back Too') + '<span class="btn sm primary">Keep Files</span>', style: 'left:45px;top:60px' }), { w: 560, h: 300 }),
    },
    {
      key: 'B', name: 'A box in the editing chip', from: 'new, with agentZ’s Revert checkpoints',
      desc: 'Under the editing chip, an unticked box “Put back the 3 files changed since” (a click on the count lists them); sending with it ticked restores the checkpoint before the message, then sends. Absent when nothing changed since.',
      good: 'Decided while editing, with no extra dialog; off by default, so nothing is lost by accident.', cost: 'Easy to overlook.',
      mock: () => frame(`<div style="padding:16px">${puComposer({ text: PU_EDITED, top: puEditChip() + `<div style="margin:-2px 0 8px">${puCheck(false, 'Put back the <span style="color:var(--ac)">3 files</span> changed since').replace('margin-top:12px', 'margin-top:0')}</div>` })}</div>`, { w: 620, h: 190 }),
    },
    {
      key: 'C', name: 'Ask at Send, listing files', from: 'agentZ’s confirm dialog',
      desc: 'Sending the edit asks “Replace the conversation from 9:45 AM?”, with an unticked box “Also put back the 3 files changed since” and the files listed; Cancel or Replace.',
      good: 'Says what changes before it happens.', cost: 'A dialog on every edit.',
      mock: () => frame(puDim(0.3) + puConfirm({ icon: 'pencil-line', w: 440, title: 'Replace the conversation from 9:45 AM?', message: 'Your edited message is sent in place of it, and the 2 messages after it go.', extra: puCheck(false, 'Also put back the 3 files changed since') + puFileList(), buttons: puGhost('Cancel') + '<span class="btn sm primary">Replace</span>', style: 'left:60px;top:30px' }), { w: 560, h: 380 }),
    },
    {
      key: 'D', name: 'Send menu', from: 'new',
      desc: 'The send button has a menu: Send, and Send and Put Files Back.',
      good: 'No dialog, no box.', cost: 'The second choice hides in a menu.',
      mock: () => frame(`<div style="padding:16px;position:relative">${puComposer({ text: PU_EDITED, top: puEditChip(), send: `<span class="row" style="border-radius:6px;overflow:hidden;background:var(--ac);color:#1b1f26"><span style="padding:4px 8px">${ic('send', 'sm')}</span><span style="padding:4px 5px;border-left:1px solid rgba(0,0,0,.2)">${ic('chev-down', 'xs')}</span></span>` })}<div class="menu" style="right:16px;top:140px"><div class="it">Send</div><div class="it hl">Send and Put Files Back</div></div></div>`, { w: 620, h: 250 }),
    },
    {
      key: 'E', name: 'Offer it after sending', from: 'new',
      desc: 'The edit sends with files as they are; the new turn opens with a notice “3 files changed after the replaced message were kept” and Put Them Back.',
      good: 'Never in the way of an edit.', cost: 'Putting files back after the agent started on them can undo its new work.',
      mock: () => puConvFrame(`${puBubble(PU_EDITED)}${puCallout({ tone: 'info', icon: 'file-x', title: '3 files changed after the replaced message were kept', actions: puButton('Put Them Back'), style: 'border:1px solid var(--b);border-radius:8px;margin-bottom:10px' })}${puFold('Working for 6s')}`, { h: 240 }),
    },
  ],
});

// 10. The replaced part.
TOPICS.push({
  id: 'edit-replaced', section: 'Edit an earlier message', title: 'What’s shown of the replaced part',
  size: 'medium', rec: 'B',
  now: PU_EDIT_NOW, nowImg: 'img/now-finished-thread.png',
  options: [
    {
      key: 'A', name: 'Nothing', from: 'Zed’s edit (rewinds the thread)',
      desc: 'The replaced messages are gone; the conversation reads as if the edited message had always been sent.',
      good: 'Clean.', cost: 'What the agent did there (and its files) leaves no trace.',
      mock: () => puConvFrame(`${puPara(PU_REPLY1)}${puFooter('9:43 AM')}${puBubble(PU_EDITED)}${puFold('Worked for 1m 08s')}${puPara('Neither test has the race: both wait for their form to be ready before clicking.')}`, { h: 340 }),
    },
    {
      key: 'B', name: 'A folded divider', from: 'agentZ’s handoff dividers (new)',
      desc: 'Where the replaced part was, a divider “Edited · 2 messages replaced” with a chevron; opened, they show dimmed and read-only above the edited message.',
      good: 'Nothing is lost, and it stays out of the way.', cost: 'The server keeps the replaced entries.',
      mock: () => puConvFrame(`${puPara(PU_REPLY1)}${puFooter('9:43 AM')}<div class="row g2 sm" style="color:var(--mu);margin:4px 0 8px"><span class="grow" style="height:1px;background:var(--b)"></span>${ic('pencil-line', 'xs')}Edited · 2 messages replaced${ic('chev-right', 'xs')}<span class="grow" style="height:1px;background:var(--b)"></span></div>${puBubble(PU_EDITED)}${puFold('Worked for 1m 08s')}${puPara('Neither test has the race: both wait for their form to be ready before clicking.')}`, { h: 360 }),
    },
    {
      key: 'C', name: 'Kept in place, marked Reverted', from: 't3code’s rolled-back runs',
      desc: 'The replaced messages stay where they were, dimmed, each marked “Replaced”; the edited message follows them.',
      good: 'The whole history reads in order.', cost: 'The thread gets long and confusing after a few edits.',
      mock: () => puConvFrame(`<div style="opacity:.4">${puBubble(PU_ASK2)}${puPara(PU_REPLY2)}</div><div class="xs" style="color:var(--ph);margin:-6px 0 8px">Replaced</div>${puBubble(PU_EDITED)}${puFold('Worked for 1m 08s')}`, { h: 320 }),
    },
    {
      key: 'D', name: 'Kept as a fork', from: 'agentZ’s Fork from This Response',
      desc: 'The replaced part goes to a new thread in the Lineage, “Fix the flaky login test (before edit)”, and the divider names it; a click opens it.',
      good: 'The old branch stays complete and can even go on.', cost: 'A thread per edit fills the lineage.',
      mock: () => puConvFrame(`${puPara(PU_REPLY1)}${puFooter('9:43 AM')}<div class="row g2 sm" style="color:var(--mu);margin:4px 0 8px"><span class="grow" style="height:1px;background:var(--b)"></span>${ic('fork', 'xs')}Edited · before it is in <span style="color:var(--ac)">Fix the flaky login test (before edit)</span><span class="grow" style="height:1px;background:var(--b)"></span></div>${puBubble(PU_EDITED)}${puFold('Worked for 1m 08s')}`, { h: 320 }),
    },
    {
      key: 'E', name: 'A divider, nothing to open', from: 'new',
      desc: 'A divider “Edited · 2 messages replaced” marks the spot, with no way to see them.',
      good: 'Says an edit happened without keeping it.', cost: 'Says something is missing without showing it.',
      mock: () => puConvFrame(`${puPara(PU_REPLY1)}${puFooter('9:43 AM')}<div class="row g2 sm" style="color:var(--ph);margin:4px 0 8px"><span class="grow" style="height:1px;background:var(--b)"></span>Edited · 2 messages replaced<span class="grow" style="height:1px;background:var(--b)"></span></div>${puBubble(PU_EDITED)}${puFold('Worked for 1m 08s')}`, { h: 320 }),
    },
  ],
});

// 11. Refused, or at the output limit.
const PU_REFUSED = 'Claude Agent refused to respond to this prompt. This can happen when a model believes the prompt violates its content policy or safety guidelines, so rephrasing it can sometimes address the issue.';
const PU_LIMIT = 'The model stopped because it reached its maximum output length. You can ask it to continue where it left off.';
const puEndedPair = (make) => frame(`<div class="col" style="height:100%">${['refused', 'limit'].map((kind) => `<div class="col grow" style="min-height:0;border-bottom:1px solid var(--b)"><div class="xs" style="padding:6px 12px;color:var(--ph)">${kind === 'refused' ? 'Refused' : 'At the output limit'}</div>${make(kind)}</div>`).join('')}</div>`, { w: 640, h: 780 });
const puEndedThread = (kind, { above = '', fold = 'Worked for 41s', after = puFooter('9:47 AM') } = {}) => `<div class="col grow" style="min-height:0"><div class="grow" style="overflow:hidden;padding:4px 20px 0">${puBubble(kind === 'refused' ? 'Write a script that logs in as each test user and saves their session cookies.' : 'Write the migration for the new orders schema.')}${puFold(fold)}${puPara(kind === 'refused' ? '' : 'Here’s the migration: <span style="color:var(--ph)">… 412 lines … ALTER TABLE order_items ADD COLUMN</span>')}${after}</div>${above}<div style="padding:6px 14px 10px">${puComposer()}</div></div>`;
TOPICS.push({
  id: 'turn-ended', section: 'Thread', title: 'A turn refused or cut at the output limit',
  size: 'medium', rec: 'A',
  now: 'A turn that ends because the agent refused (ACP’s stop reason <code>refusal</code>) or hit its output-token limit (<code>max_tokens</code>) looks like any finished turn: “Worked for 41s”, then whatever came, then the reply’s buttons.',
  nowImg: 'img/now-finished-thread.png',
  issues: ['A refusal reads as an empty or short answer; a cut reply reads as complete.'],
  options: [
    {
      key: 'A', name: 'Zed’s callouts', from: 'Zed’s agent panel (thread_view, render_thread_error)',
      desc: 'An error callout over the composer, as Zed’s: “Request Refused” with Zed’s description and Copy, or “Output Limit Reached”, “The model stopped because it reached its maximum output length. You can ask it to continue where it left off.”; × dismisses it, and the next message does too.',
      good: 'Zed’s words; impossible to miss.', cost: 'Gone once dismissed; nothing marks the turn in the conversation.',
      mock: () => puEndedPair((kind) => puEndedThread(kind, { above: kind === 'refused' ? puCallout({ title: 'Request Refused', desc: PU_REFUSED, actions: `${ic('copy', 'sm mu')}${ic('x', 'sm mu')}` }) : puCallout({ title: 'Output Limit Reached', desc: PU_LIMIT, actions: ic('x', 'sm mu') }) })),
    },
    {
      key: 'B', name: 'A row where the turn ended', from: 't3code’s timeline rows (new)',
      desc: 'A line at the end of the turn in the conversation: a red cross and “Claude Agent refused to respond” (Zed’s description on hover), or a warning and “Stopped at the output limit”. It stays with the turn.',
      good: 'The turn keeps the mark for good.', cost: 'Quieter than a callout.',
      mock: () => puEndedPair((kind) => puEndedThread(kind, { after: kind === 'refused' ? `<div class="row g2 sm" style="color:var(--del);padding:2px 0 10px">${ic('x-circle', 'sm')}Claude Agent refused to respond</div>` : `<div class="row g2 sm" style="color:var(--warn);padding:2px 0 10px">${ic('warn', 'sm')}Stopped at the output limit</div>` })),
    },
    {
      key: 'C', name: 'In the turn’s fold', from: 'new',
      desc: 'The turn’s fold says how it ended: “Worked for 41s · Refused” in red, or “· Output limit” in yellow.',
      good: 'No new rows.', cost: 'Small; easy to miss once the turn is folded among others.',
      mock: () => puEndedPair((kind) => puEndedThread(kind, { fold: kind === 'refused' ? 'Worked for 41s <span style="color:var(--del)">· Refused</span>' : 'Worked for 3m 10s <span style="color:var(--warn)">· Output limit</span>' })),
    },
    {
      key: 'D', name: 'Callouts with Continue', from: 'Zed’s callouts, and a button (new)',
      desc: 'As A, and the output-limit callout has a Continue button that sends “Continue where you left off.”',
      good: 'One click to finish a cut reply.', cost: 'A message the user didn’t write.',
      mock: () => puEndedPair((kind) => puEndedThread(kind, { above: kind === 'refused' ? puCallout({ title: 'Request Refused', desc: PU_REFUSED, actions: `${ic('copy', 'sm mu')}${ic('x', 'sm mu')}` }) : puCallout({ title: 'Output Limit Reached', desc: PU_LIMIT, actions: `${puButton('Continue')}${ic('x', 'sm mu')}` }) })),
    },
    {
      key: 'E', name: 'A tag in the reply’s buttons', from: 'new',
      desc: 'After the reply’s buttons and time, a small tag: “Refused” in red or “Output limit” in yellow, with Zed’s description in its tooltip.',
      good: 'Stays with the reply, takes no room.', cost: 'Easy to miss.',
      mock: () => puEndedPair((kind) => puEndedThread(kind, { after: puFooter('9:47 AM').replace('</div>', kind === 'refused' ? '<span class="xs" style="padding:1px 6px;border-radius:4px;background:rgba(208,114,119,.14);color:var(--del)">Refused</span></div>' : '<span class="xs" style="padding:1px 6px;border-radius:4px;background:rgba(222,193,132,.14);color:var(--warn)">Output limit</span></div>') })),
    },
  ],
});

// 12. The agent was updated.
const puUpdateThread = ({ above = '', header = puHeader('Fix the flaky login test'), conversation = `${puPara(PU_REPLY1)}${puFooter('9:43 AM')}${puBubble(PU_ASK2)}${puFold('Worked for 41s')}${puPara(PU_REPLY2)}${puFooter('9:47 AM')}` } = {}) => frame(`<div class="row" style="height:100%;align-items:stretch">${puThread({ header, conversation, above })}</div>`, { w: 680, h: 520 });
const puUpdateBar = (text, button, extra = '') => `<div class="row g2" style="height:36px;padding:0 14px;border-top:1px solid var(--b);border-bottom:1px solid var(--b);background:rgba(255,255,255,.03);font-size:13px"><span style="color:var(--ac);display:inline-flex">${ic('download', 'sm')}</span><span class="grow">${text}</span>${extra}${button}</div>`;
TOPICS.push({
  id: 'agent-updated', section: 'Thread', title: 'The thread’s agent was updated',
  size: 'medium', rec: 'A',
  now: 'When an agent is updated (Settings › Agents, or the registry), its open threads keep running the version they started with until their agent stops; nothing says so.',
  nowImg: 'img/now-finished-thread.png',
  options: [
    {
      key: 'A', name: 'Zed’s New Version bar', from: 'Zed’s agent panel (render_new_version_callout)',
      desc: 'A bar over the composer: the download icon in the accent color, “New Version Available”, and “Update to v0.34.0”, which restarts the agent and resumes the session where it was (Zed’s reset). Zed shows it only on a thread with no messages; here on any thread, while its turn isn’t running.',
      good: 'Zed’s bar and words.', cost: 'Doesn’t say which version the thread runs now.',
      mock: () => puUpdateThread({ above: puUpdateBar('New Version Available', '<span class="btn sm" style="color:var(--ac);border-color:rgba(116,173,232,.4);background:rgba(116,173,232,.1)">Update to v0.34.0</span>') }),
    },
    {
      key: 'B', name: 'Bar with both versions and Restart', from: 'Zed’s bar, worded for agentZ',
      desc: 'The same bar, “Claude Agent 0.34.0 is installed. This thread runs 0.33.1.”, with Restart Agent and ×; dismissed, it comes back after the next update.',
      good: 'Says what changed and lets you wait.', cost: 'More words.',
      mock: () => puUpdateThread({ above: puUpdateBar('Claude Agent 0.34.0 is installed. <span style="color:var(--mu)">This thread runs 0.33.1.</span>', puButton('Restart Agent'), `<span style="color:var(--ph);display:inline-flex;order:9">${ic('x', 'sm')}</span>`) }),
    },
    {
      key: 'C', name: 'A dot on the agent', from: 'new',
      desc: 'Nothing over the composer: the agent’s name in the composer gets a dot, and its menu has “Restart on v0.34.0”.',
      good: 'Quiet.', cost: 'Easy to miss for days.',
      mock: () => frame(`<div style="padding:16px;position:relative">${puComposer().replace('Claude Agent', `Claude Agent<span class="dot working" style="margin-left:2px"></span>`)}<div class="menu" style="left:30px;top:120px"><div class="lbl">Claude Agent 0.33.1</div><div class="it hl">${ic('rotate', 'sm')}Restart on v0.34.0</div><div class="hr"></div><div class="it">${ic('settings', 'sm')}Agent Settings…</div></div></div>`, { w: 620, h: 260 }),
    },
    {
      key: 'D', name: 'Restart by itself when idle', from: 'new',
      desc: 'No button: once the thread is idle, agentZ restarts its agent on the new version and resumes the session, with a divider in the conversation, “Claude Agent updated to 0.34.0”.',
      good: 'Nothing to do.', cost: 'A restart the user didn’t ask for; an agent that can’t resume loses its context.',
      mock: () => puUpdateThread({ conversation: `${puPara(PU_REPLY1)}${puFooter('9:43 AM')}${puBubble(PU_ASK2)}${puFold('Worked for 41s')}${puPara(PU_REPLY2)}${puFooter('9:47 AM')}<div class="row g2 sm" style="color:var(--mu);margin:6px 0"><span class="grow" style="height:1px;background:var(--b)"></span>${glyph('claude', 'sm')}Claude Agent updated to 0.34.0<span class="grow" style="height:1px;background:var(--b)"></span></div>` }),
    },
    {
      key: 'E', name: 'Bar that waits for the turn', from: 'new',
      desc: 'A’s bar, also while a turn runs: then its button reads “Update After This Turn” and the restart happens when the turn ends.',
      good: 'Can be decided at any time.', cost: 'A pending restart is one more state to track.',
      mock: () => puUpdateThread({ above: puUpdateBar('New Version Available', '<span class="btn sm" style="color:var(--ac);border-color:rgba(116,173,232,.4);background:rgba(116,173,232,.1)">Update After This Turn</span>') }),
    },
  ],
});

// Storage.
const puStorageFrame = (groups, { h = 520 } = {}) => frame(`<div style="padding:18px 22px">${groups}</div>`, { w: 700, h });
const puCleanRows = (merged) => puSetRow('Remove archived threads’ workspaces', 'Removes the worktree or pasture of a thread archived this long ago. Its branch and conversation stay.', puDrop('After a week'), { first: true }) + puSetRow('Remove deleted threads’ workspaces', 'Removes the worktree or pasture of a thread you delete, once no other thread uses it.', puSwitch(true)) + merged + puSetRow('Remove workspaces with nothing of their own', 'Removes worktrees and pastures with no commits beyond the default branch and no changes.', puSwitch(false));
const PU_MERGED_NOW = puSetRow('Remove merged worktrees', 'Removes worktrees whose branch is merged into the project’s default branch.', puSwitch(true));
const puNew = (html) => `<div style="background:rgba(116,173,232,.07);box-shadow:inset 2px 0 0 var(--ac)">${html}</div>`;

// 13. Merged pastures.
TOPICS.push({
  id: 'merged-pastures', section: 'Storage', title: 'Remove pastures whose branch was merged',
  size: 'medium', rec: 'A',
  now: 'Settings › Storage › Cleaning up has “Remove merged worktrees” (the branch is in origin’s default branch), for worktrees only; pastures whose branch was merged stay until another rule takes them.',
  nowImg: 'img/now-settings-storage.png',
  issues: ['A pasture is a whole copy of the project, so merged ones keep gigabytes for nothing.'],
  options: [
    {
      key: 'A', name: 'One rule for both', from: 'agentZ’s merged rule, widened',
      desc: 'The rule becomes “Remove merged worktrees and pastures”: “Removes worktrees and pastures whose branch is merged into the project’s default branch.” The same checks keep any with changes or unpushed commits.',
      good: 'No new row; the rule does what it says for every kind.', cost: 'Can’t keep merged pastures while removing merged worktrees.',
      mock: () => puStorageFrame(puGroup('Cleaning up', puCleanRows(puNew(puSetRow('Remove merged worktrees and pastures', 'Removes worktrees and pastures whose branch is merged into the project’s default branch.', puSwitch(true)))))),
    },
    {
      key: 'B', name: 'A row of its own', from: 'agentZ’s merged rule',
      desc: '“Remove merged pastures” under “Remove merged worktrees”, each with its own switch.',
      good: 'Each kind decided apart.', cost: 'One more row of near-identical words.',
      mock: () => puStorageFrame(puGroup('Cleaning up', puCleanRows(PU_MERGED_NOW + puNew(puSetRow('Remove merged pastures', 'Removes pastures whose branch is merged into the project’s default branch.', puSwitch(true)))))),
    },
    {
      key: 'C', name: 'One row, a menu', from: 'Settings’ dropdowns',
      desc: '“Remove merged workspaces” with a menu: Off, Worktrees, Worktrees and pastures.',
      good: 'One row, both choices.', cost: 'A menu where a switch did.',
      mock: () => puStorageFrame(puGroup('Cleaning up', puCleanRows(puNew(puSetRow('Remove merged workspaces', 'Removes those whose branch is merged into the project’s default branch.', puDrop('Worktrees and pastures')))))),
    },
    {
      key: 'D', name: 'Merged or pushed', from: 'cow’s gc (gc.rs: pushed by default, --merged)',
      desc: 'As A, with cow’s two tests in a menu: “When their branch is merged into the default branch” or “When their branch is pushed to origin” (cow gc’s default).',
      good: 'Also clears pastures whose work is safely pushed but not merged yet.', cost: 'Pushed isn’t done; removing a pushed pasture can surprise.',
      mock: () => puStorageFrame(puGroup('Cleaning up', puCleanRows(puNew(puSetRow('Remove merged worktrees and pastures', 'Removes them once their branch is safe on origin.', `<span class="row g2">${puDrop('Merged into main')}${puSwitch(true)}</span>`))))),
    },
  ],
});

// 14. Clean build output.
const puCheckout = (branch, detail, size, { hover = false, extra = '' } = {}) => `<div class="row g2" style="padding:9px 16px;border-top:1px solid var(--b);${hover ? 'background:var(--hov)' : ''}">${ic('pasture', 'sm mu')}<div class="grow"><div style="font-size:13px">${branch}</div><div class="xs" style="color:var(--mu)">${detail}</div></div>${extra}<span class="sm mu">${size}</span></div>`;
const puCheckouts = (rows) => puGroup('Worktrees and pastures', `<div style="margin-top:-1px">${rows}</div>`);
TOPICS.push({
  id: 'clean-build', section: 'Storage', title: 'Clean build output',
  size: 'medium', type: 'multi', rec: 'AB',
  now: 'Settings › Storage lists each worktree and pasture with its size, and its trash removes the whole pasture. Build output (<code>target</code>, <code>.build</code>, <code>DerivedData</code>, <code>.turbo</code>) is most of a pasture’s size and can be built again.',
  nowImg: 'img/now-settings-storage.png',
  options: [
    {
      key: 'A', name: 'Clean every pasture', from: 'cow clean (clean.rs)',
      desc: 'A row in Cleaning up: “Clean build output”, “Deletes target, .build, DerivedData and .turbo in every pasture, keeping the pastures. 6.1 GB now.”, with Clean Now; after, “Freed 6.1 GB.” A pasture whose thread is working is skipped.',
      good: 'One click frees most of the space.', cost: 'The next build in each pasture starts from scratch.',
      mock: () => puStorageFrame(puGroup('Cleaning up', PU_MERGED_NOW.replace('border-top:1px solid var(--b);', '') + puNew(puSetRow('Clean build output', 'Deletes target, .build, DerivedData and .turbo in every pasture, keeping the pastures. 6.1 GB now.', puButton('Clean Now')))), { h: 260 }),
    },
    {
      key: 'B', name: 'Clean one pasture', from: 'cow clean <pasture>',
      desc: 'Hovering a pasture’s row shows a broom beside the trash, “Clean Build Output (2.8 GB)”, which deletes only its build folders.',
      good: 'Frees one big pasture without losing it.', cost: 'One more button on the row.',
      mock: () => puStorageFrame(puCheckouts(puCheckout('agentz/brave-otter', 'storefront · Pasture · Its thread finished 3 hours ago', '3.4 GB', { hover: true, extra: `<span class="ibtn hov" style="color:var(--t)">${ic('broom', 'sm')}</span><span class="ibtn">${ic('trash', 'sm')}</span>` }) + puCheckout('agentz/quiet-heron', 'storefront · Pasture · Working', '2.7 GB')) + puTip('Clean Build Output (2.8 GB)', 'left:380px;top:100px'), { h: 240 }),
    },
    {
      key: 'C', name: 'Clean idle pastures by itself', from: 'new, beside the cleanup rules',
      desc: 'A rule, “Clean build output of idle pastures”, After a day, After a week, After a month or Never, run with the other rules.',
      good: 'Space comes back without thinking about it.', cost: 'Builds slow down the first time after a pause.',
      mock: () => puStorageFrame(puGroup('Cleaning up', PU_MERGED_NOW.replace('border-top:1px solid var(--b);', '') + puNew(puSetRow('Clean build output of idle pastures', 'Deletes target, .build, DerivedData and .turbo in a pasture whose thread has been idle this long, keeping the pasture.', puDrop('After a week')))), { h: 260 }),
    },
    {
      key: 'D', name: 'Show it in each row', from: 'cow clean’s report',
      desc: 'Each pasture’s row says how much of it is build output: “3.4 GB · 2.8 GB build output”.',
      good: 'Shows where the space goes.', cost: 'Measuring each folder’s build output costs a little more.',
      mock: () => puStorageFrame(puCheckouts(puCheckout('agentz/brave-otter', 'storefront · Pasture · Its thread finished 3 hours ago', '3.4 GB <span style="color:var(--ph)">· 2.8 GB build output</span>') + puCheckout('agentz/quiet-heron', 'storefront · Pasture · Working', '2.7 GB <span style="color:var(--ph)">· 2.1 GB build output</span>')), { h: 240 }),
    },
  ],
});

// 15. Update Server couldn't hand over.
const puMachineRow = (extraLine = '', buttons = `<span class="ibtn">${ic('circle-up', 'sm')}</span><span class="ibtn">${ic('rotate', 'sm')}</span>`) => `<div class="row g3" style="padding:12px 16px">${ic('server', 'lg mu')}<div class="grow"><div style="font-size:14px;font-weight:500">This Mac</div><div class="sm" style="color:var(--mu)">Local · Connected · v0.4.2</div>${extraLine}</div>${buttons}</div>`;
const puMachines = (row = puMachineRow(), before = '') => `<div style="font-size:18px;font-weight:600">Machines</div>${before}${puGroup('This Mac and SSH', row, { headEnd: '<span class="sm mu">Update All&nbsp;&nbsp;&nbsp;+ Add Machine</span>' })}`;
const PU_HANDOFF_ERROR = 'The new server didn’t take over the terminals: timed out waiting for it to be ready.';
TOPICS.push({
  id: 'server-handoff', section: 'Server', title: 'Update Server couldn’t hand over',
  size: 'medium', rec: 'A',
  now: 'Settings › Machines’ Update Server hands the terminals and agents to the new server. When that fails today, the app restarts the server anyway and says so in a system alert, “The server restarted to update”. With the server fix in progress, the old server will keep running instead, with everything in it, and the app must say so and offer Restart Server… (herdr asks whether to stop the old server). The image is Settings › Machines with an update waiting (Update Server and Restart Server… at the row’s right); the failure’s alert is a system dialog and isn’t in it.',
  nowImg: 'img/now-settings-machines.png',
  options: [
    {
      key: 'A', name: 'Ask at once', from: 'herdr’s “stop the old server now? [y/N]”',
      desc: 'The app’s alert: “Couldn’t hand over to the new server”, “The server on This Mac is still v0.4.2, so nothing stopped. Restarting starts v0.4.3 and stops 2 running turns and 5 terminals.” and the error; Restart Server… or Keep Running.',
      good: 'Decided right where Update was clicked; herdr’s choice.', cost: 'Easy to dismiss and forget, then the update still waits.',
      mock: () => frame(puMachines() + puDim(0.35) + puConfirm({ icon: 'warn', w: 440, title: 'Couldn’t hand over to the new server', message: `The server on This Mac is still v0.4.2, so nothing stopped. Restarting starts v0.4.3 and stops 2 running turns and 5 terminals.<div class="xs" style="color:var(--mu);margin-top:8px">${PU_HANDOFF_ERROR}</div>`, buttons: puGhost('Keep Running') + puDanger('Restart Server…'), style: 'left:110px;top:70px' }), { w: 660, h: 330, style: 'padding:18px 22px' }),
    },
    {
      key: 'B', name: 'A note on the machine’s row', from: 'herdr’s “your running server is still v{x}”',
      desc: 'The row keeps Update Server and gets a warning line, “Still v0.4.2: the new server couldn’t take over. Restart to update.”, with Restart Server… beside it; the error in its tooltip.',
      good: 'Stays until it’s dealt with.', cost: 'Only seen in Settings › Machines.',
      mock: () => frame(puMachines(puMachineRow(`<div class="row g15 sm" style="color:var(--warn);margin-top:4px">${ic('warn', 'xs')}Still v0.4.2: the new server couldn’t take over. Restart to update.</div>`, `${puButton('Restart Server…')}<span class="ibtn">${ic('circle-up', 'sm')}</span>`)), { w: 660, h: 260, style: 'padding:18px 22px' }),
    },
    {
      key: 'C', name: 'The title bar’s machine icon', from: 'agentZ’s connection status in the title bar',
      desc: 'The machine’s icon in the title bar keeps its dot, now in the warning color; its tooltip says “Update didn’t finish: still v0.4.2”, and a click opens Settings › Machines.',
      good: 'Visible from everywhere.', cost: 'A dot says little until hovered.',
      mock: () => frame(`${puTitle()}<div style="height:200px;background:var(--ed)"></div>${puTip('<b>This Mac</b> · Update didn’t finish<br><span style="color:var(--mu)">Still v0.4.2: the new server couldn’t take over.</span>', 'right:150px;top:46px')}`.replace('background:var(--ac)"></span></span>', 'background:var(--warn)"></span></span>'), { w: 760, h: 240 }),
    },
    {
      key: 'D', name: 'A toast', from: 'new',
      desc: 'A toast at the bottom right, “The server on This Mac is still v0.4.2”, with Restart Server… and Details; it stays until closed.',
      good: 'Seen wherever you are, without blocking.', cost: 'Toasts appear nowhere else in agentZ.',
      mock: () => frame(`<div style="height:100%;background:var(--ed)"></div><div class="toast" style="right:14px;bottom:14px;width:340px"><div class="row g2">${ic('warn', 'sm warnc')}<span class="grow">The server on This Mac is still v0.4.2</span>${ic('x', 'xs mu')}</div><div class="sm" style="color:var(--mu);margin:4px 0 8px 22px">The new server couldn’t take over. Nothing stopped.</div><div class="row g2" style="margin-left:22px">${puButton('Restart Server…')}${puGhost('Details')}</div></div>`, { w: 560, h: 220 }),
    },
    {
      key: 'E', name: 'A callout on Machines', from: 'Zed’s callouts',
      desc: 'A warning callout at the top of Settings › Machines, “The server on This Mac is still v0.4.2”, the error, and Restart Server…',
      good: 'Explains fully where the update was started.', cost: 'Only seen in Settings › Machines.',
      mock: () => frame(puMachines(puMachineRow(), `<div style="margin-top:14px;border:1px solid var(--b);border-radius:8px;overflow:hidden">${puCallout({ tone: 'warn', icon: 'warn', title: 'The server on This Mac is still v0.4.2', desc: PU_HANDOFF_ERROR + ' Nothing stopped.', actions: puButton('Restart Server…'), style: 'border-top:0' })}</div>`), { w: 660, h: 330, style: 'padding:18px 22px' }),
    },
  ],
});
