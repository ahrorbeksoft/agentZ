// Grabbing a thread's card: what's held, where it can go, and how it lands. From the user's
// recording of December 22, 2026. Another thread is dragged over the open one.
const SG = PN_THREADS[1];
const sgChip = (verb = '', cls = '') => `<div class="sg-chip ${cls}">${glyph('codex', 'sm')}<span class="trunc">${SG.title}</span>${verb ? `<span class="sg-verb">${verb}</span>` : ''}</div>`;
const sgCard = (cls = '', badge = '') => { const card = pnThreadCard(SG, { raised: true }); return `<div class="sg-card ${cls}">${badge ? card.replace(/(<span class="grow"><\/span>)/, `$1<span class="sg-badge">${badge}</span><i hidden></i>`) : card}</div>`; };
const sgCursor = '<svg class="sg-cursor" viewBox="0 0 18 18"><path d="M5 8V4a2 2 0 0 1 4 0v3V3a2 2 0 0 1 4 0v5l1 4-2 4H6L3 9z" fill="#fff" stroke="#111" stroke-width="1.5"/></svg>';
// The sidebar with the held card's place empty (`gap`), faded (`dim`) or as it is.
const sgSidebar = (place = 'dim') => `<div class="sg-${place}" style="height:100%">${swSidebar()}</div>`;
// The window: the open thread with its agent panel, and what's held drawn over it.
function sgWindow(ui, { over = '', lit = '', place = 'dim', side = null, unitW = 1170, agent = 250 }) {
  const u = swUi(ui), pane = (x, w, html, cls = '') => `<div class="sw-pane ${cls}" style="left:${x}px;width:${w}px">${html}</div>`;
  return swWindow(`<div class="${lit}">${pane(0, 270, sgSidebar(place))}${pane(270, unitW, swUnitHtml({ agent }, u))}${side ? pane(270 + unitW, 1170 - unitW, side, 'line') : ''}${over}</div>`, { w: 1440, h: 900 });
}
const sgAt = (x, y, html) => `<div style="position:absolute;left:${x}px;top:${y}px;z-index:30">${html}</div>`;
// Played in a loop: from the sidebar to the message box and back.
const sgTravel = (held) => (ui) => sgWindow(ui, { lit: 'sg-lit', over: `${held}<div class="sg-go" style="left:150px;top:170px;z-index:31">${sgCursor}</div>` });
const sgNote = 'It plays in a loop: a thread is picked up, carried to the message box and back.';
TOPICS.push({
  id: 'grab', section: 'Grabbing a thread', title: 'What you hold', size: 'wide', rec: 'B',
  ask: sgNote,
  now: 'The card never leaves the sidebar. It only slides up and down there while your hand is somewhere else, so nothing is under the pointer.',
  issues: ['Nothing under the pointer once you leave the sidebar.', 'The card goes on saying “Archive” while you’re over the message box, and letting go over the chat did archive it (being fixed now).'],
  options: [
    { key: 'A', name: 'The card itself, everywhere', from: 'Trello, Linear', desc: 'The card lifts and stays in your hand wherever you go, held where you grabbed it. Its place in the list fades.', good: 'What you picked up is what you hold.', cost: 'A 270 px card covers what you’re aiming at.', mock: sgTravel(`<div class="sg-go" style="left:4px;top:122px">${sgCard()}</div>`) },
    { key: 'B', name: 'The card in the list, a small label outside', from: 't3code', desc: 'In the sidebar it’s the raised card. As you leave, it shrinks into a label with the agent and title beside the pointer, and the list goes back to how it was.', good: 'Always in your hand and never in the way.', cost: 'It changes shape at the sidebar’s edge.', mock: sgTravel(`<div class="sg-go" style="left:4px;top:122px"><div class="sg-morph-card">${sgCard()}</div></div><div class="sg-go" style="left:166px;top:176px"><div class="sg-morph-chip">${sgChip('Mention')}</div></div>`) },
    { key: 'C', name: 'The card, smaller and tilted', from: 'Things, iPadOS', desc: 'On pick-up the card shrinks to two thirds and tips a little, like paper in your hand.', good: 'Playful, and plainly “held”.', cost: 'Its text is small, and it tips over the list too.', mock: sgTravel(`<div class="sg-go" style="left:40px;top:130px">${sgCard('small')}</div>`) },
    { key: 'D', name: 'As today', from: 'agentZ', desc: 'The card stays in the sidebar’s column.', good: 'Nothing to build.', cost: 'What your recording shows.', mock: sgTravel(`<div class="sg-go y" style="left:4px;top:122px">${sgCard()}</div>`) },
  ],
});

const sgTile = (icon, name, note, on) => `<div class="sg-tile ${on ? 'on' : ''}">${ic(icon)}<b>${name}</b><span>${note}</span></div>`;
TOPICS.push({
  id: 'grab-places', section: 'Grabbing a thread', title: 'Showing where it can go', size: 'wide', rec: 'A',
  ask: 'The message box takes a thread in every mode, as a mention. In Side the right edge opens it there, and in Workspace every pane takes it (its own topic). In Full Screen there’s nothing else. Let go anywhere else, or press Esc, and nothing happens.',
  now: 'A red outline lies over half of the agent panel the whole time, with “Open beside” on top of your subthreads, even for the thread that’s already open.',
  options: [
    { key: 'A', name: 'Only the one you’re over', from: 't3code, Finder', desc: 'The window stays as it is. Over a place, that place gets a ring and the label in your hand says what letting go does.', good: 'The calmest: nothing lights up until it means something.', cost: 'You find out about Side by moving there once.', mock: (ui) => sgWindow(ui, { lit: 'sg-on', over: sgAt(640, 806, sgCursor) + sgAt(656, 822, sgChip('Mention')) }) },
    { key: 'B', name: 'Both, faintly, as you leave the sidebar', from: 'VS Code, Notion', desc: 'Both places get a thin dashed outline and a name; the one you’re over fills in.', good: 'You see at once what’s possible.', cost: 'Lines appear for every drag that leaves the sidebar.', mock: (ui) => sgWindow(ui, { lit: 'sg-on', over: `<div class="sg-faint" style="left:1352px;top:8px;width:80px;height:850px"><span style="writing-mode:vertical-rl">Open in Side</span></div>${sgAt(640, 806, sgCursor)}${sgAt(656, 822, sgChip('Mention'))}` }) },
    { key: 'C', name: 'Big tiles over the thread', from: 'macOS’ window tiling, Slack’s file drop', desc: 'The thread dims, and three large tiles come up in it: Mention, Open in Side, Open in Full.', good: 'Impossible to miss, and it adds Full.', cost: 'Covers the thread you may be aiming at.', mock: (ui) => sgWindow(ui, { over: `<div class="sg-dim-all" style="left:270px;top:40px;width:1170px;height:826px">${sgTile('chat', 'Mention', 'in your message', true)}${sgTile('panel-right', 'Open in Side', 'after this thread', false)}${sgTile('expand2', 'Open in Full', 'in this thread’s place', false)}</div>${sgAt(610, 440, sgCursor)}${sgAt(626, 456, sgChip())}` }) },
  ],
});

const sgColumn = `<div class="sg-room"><div class="sg-chip" style="box-shadow:none;border-color:transparent;background:none">${glyph('codex', 'sm')}${SG.title}</div><span>Open in Side</span></div>`;
const sgHeld = sgAt(1300, 560, sgCursor) + sgAt(1150, 588, sgChip('Open in Side'));
TOPICS.push({
  id: 'grab-side', section: 'Grabbing a thread', title: 'In Side: opening it beside', size: 'wide', rec: 'A',
  ask: 'You carry the thread to the window’s right edge.',
  now: 'A 240 px red box over the agent panel.',
  options: [
    { key: 'A', name: 'Room opens where it will be', from: 'Arc’s split view, niri', desc: 'The thread and its agent panel move over, and an empty column opens after them with the thread’s name. Move away and it closes.', good: 'You see the result before letting go, and nothing is covered.', cost: 'The thread’s text reflows as the column opens.', mock: (ui) => sgWindow(ui, { unitW: 780, side: sgColumn, over: sgHeld }) },
    { key: 'B', name: 'A bright edge', from: 'Zed’s and VS Code’s split line', desc: 'A thick line at the window’s right edge, and the label says Open in Side.', good: 'Nothing moves.', cost: 'You don’t see how much room it will take.', mock: (ui) => sgWindow(ui, { over: `<div style="position:absolute;right:0;top:0;bottom:0;width:5px;background:var(--ac);z-index:20;box-shadow:0 0 24px rgba(116,173,232,.7)"></div>${sgHeld}` }) },
    { key: 'C', name: 'A shade over the right half', from: 'Zed’s pane drop', desc: 'The part of the window it would take is shaded.', good: 'Shows the size without moving anything.', cost: 'Lies over the agent panel, as today’s box does.', mock: (ui) => sgWindow(ui, { over: `<div style="position:absolute;right:0;top:0;bottom:0;width:580px;background:rgba(116,173,232,.16);border-left:2px solid var(--ac);z-index:20"></div>${sgHeld}` }) },
  ],
});

// The list: the same drag at two moments.
const sgLabel = (text, on) => `<div class="sg-label ${on ? 'on' : ''}">${text}<i></i></div>`;
const sgSlot = '<div class="sg-slot"></div>', sgLine = '<div class="sg-line"></div>';
const sgPin = pnThreadCard({ ...PN_THREADS[4], state: 'idle' });
const sgRest = [PN_THREADS[0], PN_THREADS[2], PN_THREADS[3]].map((t) => pnThreadCard(t));
const sgMine = `<div class="sg-ghost">${pnThreadCard(SG)}</div>`;
const sgLists = (first, second, top1, top2, badge) => () => {
  const list = (name, rows, top, b) => `<div class="none"><div class="xs mu" style="padding:0 2px 6px">${name}</div><div style="position:relative;width:290px;height:480px;border:1px solid var(--b);border-radius:9px;background:var(--panel);overflow:hidden"><div style="padding:4px 0">${rows.join('')}</div><div style="position:absolute;left:14px;top:${top}px;z-index:5;width:270px">${sgCard('', b)}</div>${sgAt(160, top + 40, sgCursor)}</div></div>`;
  return frame(`<div class="row" style="width:100%;height:100%;gap:22px;background:#22252b;padding:16px;align-items:flex-start">${list('Just picked up', first, top1)}${list('Over the pinned ones', second, top2, badge)}</div>`, { w: 638, h: 536 });
};
const sgBadge = `${ic('pin', 'xs')}Pin`;
TOPICS.push({
  id: 'grab-list', section: 'Grabbing a thread', title: 'Moving it in the list', size: 'medium', rec: 'A',
  ask: '“Release notes for 0.9” is pinned. The card is picked up, then carried above it.',
  now: 'Picking a card up opens two labels at once, so the whole list jumps before you’ve moved.',
  options: [
    { key: 'A', name: 'Still until you cross', from: 'iOS’ Reminders', desc: 'Picking up moves nothing; the cards only make room as you pass them. The labels Pinned and Active come up once you reach the other group.', good: 'No jump, and you still see that it will be pinned.', cost: 'Until then nothing says that pinning is possible.', mock: sgLists([sgPin, sgRest[0], sgSlot, sgRest[1], sgRest[2]], [sgLabel('Pinned', true), sgSlot, sgPin, sgLabel('Active'), sgRest[0], sgRest[1]], 170, 40, sgBadge) },
    { key: 'B', name: 'Labels at once', from: 'agentZ today; t3code', desc: 'Pinned and Active open the moment you pick a card up, and the cards move down.', good: 'Both groups are named from the start.', cost: 'The list jumps by 48 px under your hand.', mock: sgLists([sgLabel('Pinned'), sgPin, sgLabel('Active', true), sgRest[0], sgSlot, sgRest[1], sgRest[2]], [sgLabel('Pinned', true), sgSlot, sgPin, sgLabel('Active'), sgRest[0], sgRest[1]], 218, 40, sgBadge) },
    { key: 'C', name: 'A line, and nothing moves', from: 'Finder, VS Code', desc: 'The cards stay where they are. A line shows where the thread lands, with a pin on it among the pinned ones.', good: 'The steadiest list.', cost: 'Less lively than cards making room.', mock: sgLists([sgPin, sgRest[0], sgMine, sgRest[1], sgRest[2]], [sgLine, sgPin, sgRest[0], sgMine, sgRest[1], sgRest[2]], 176, 24, sgBadge) },
  ],
});

const sgLetGo = (cls) => (ui) => sgWindow(ui, { over: `<div class="sg-back ${cls}" style="left:640px;top:380px">${sgChip()}</div><div class="sg-hand" style="left:624px;top:364px">${sgCursor}</div>` });
TOPICS.push({
  id: 'grab-drop', section: 'Grabbing a thread', title: 'Letting go', size: 'wide', rec: 'A',
  ask: 'In a loop: let go over the conversation, where nothing takes it.',
  now: 'It’s gone on the next frame, and the list jumps back.',
  options: [
    { key: 'A', name: 'It glides to where it goes', from: 'macOS, iOS', desc: 'Let go nowhere and it flies back to its place in the list. In the list it settles into its gap, and on the message box it shrinks into the mention.', good: 'You always see what became of it.', cost: 'About a sixth of a second of movement.', mock: sgLetGo('home') },
    { key: 'B', name: 'It fades where you let go', from: 't3code', desc: 'The label fades out under your hand, wherever that is.', good: 'Quick and quiet.', cost: 'Looks the same whether it did something or not.', mock: sgLetGo('fade') },
  ],
});
