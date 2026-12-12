// Topics 3 to 6: Top and Bottom, Lineage and Chats, the panel's own grips, Reset and feedback.

// The menu at the pointer over the panel, with the list and Reset.
const p3MenuOver = (list, { foot = p3Entry('Reset to default'), top = 110, left = 396 } = {}) => p3Menu(list + p3Sep() + foot, { left, top, w: 236 });
// Branch moved to Bottom, the example the topics share.
const P3_TOP_B = P3_TOP.filter((id) => id !== 'branch');
const P3_BOTTOM_B = ['branch', ...P3_BOTTOM];

TOPICS.push({
  id: 'parts', section: 'Top and Bottom', title: 'Top and Bottom',
  size: 'wide', rec: 'A',
  now: 'There are no parts to choose. The panel draws the blocks in the saved order (<code>AppSettings::thread_panel_order</code>); Usage limits and Machine load (<code>at_foot</code>) sit in a foot under a line at the panel’s bottom only while they end that order, and any other block is always above. So a Branch can’t be pinned to the foot, and a meter moved up loses its place there.',
  issues: ['“It mostly shows things at the top or pins them to the bottom”: the split follows from the order instead of being the user’s choice.'],
  options: [
    { key: 'A', name: 'Two labeled groups you drag between', from: 'new, Zed’s menu headers',
      desc: 'The list has a “Top” and a “Bottom” header. Dragging a row under Bottom pins the block to the panel’s foot; above, it’s in the top part. Any block can go to either part (Lineage and Chats: topic 4). The meters start in Bottom, as today, and in Top they’re ordinary sections. An empty part keeps its header and shows a dashed “Drag a block here” slot so it stays a drop target.',
      good: 'The list reads like the panel: what’s under Bottom is what sits at its foot.',
      cost: 'A move between parts is a drag across a header; the slot is one more row.',
      mock: () => p3Scene(p3Panel({ top: P3_TOP_B, bottom: P3_BOTTOM_B }), p3MenuOver(p3List({ top: P3_TOP_B, bottom: P3_BOTTOM_B, per: { branch: { hl: true } } }), { left: 110 })) },
    { key: 'B', name: 'A Move to Bottom button on each row', from: 'new (wording from Zed’s dock menu, “Dock Bottom”)',
      desc: 'The two labeled parts, but moving between them is a button: on hover each row shows an arrow at its right, ⤓ “Move to Bottom” in Top and ⤒ “Move to Top” in Bottom (with that tooltip), which moves it to the end of the other part. Dragging orders a block within its part.',
      good: 'One click, no long drag across the header; the button says what it does.',
      cost: 'Two ways to move a row; a block moved down lands at the end of Bottom, then needs a drag to sit higher.',
      mock: () => p3Scene(p3Panel(), p3MenuOver(p3Lbl('Top') + p3Items(P3_TOP, {}, { branch: { hl: true, end: `<span class="ibtn sm" style="background:var(--sel);color:var(--t)">${ic('to-bottom', 'xs')}</span>` } }) + p3Lbl('Bottom') + p3Items(P3_BOTTOM)) + note('Move to Bottom', 'left:500px;top:222px')) },
    { key: 'C', name: 'A divider row you drag', from: 'new',
      desc: 'One list, no headers: a divider row, “─ Pinned to bottom ─” with its own grip, splits it. Everything under the divider sits at the panel’s foot. Drag a block across it, or drag the divider itself to pin or unpin several at once.',
      good: 'Compact; one drag can move a run of blocks to the foot.',
      cost: 'A row that isn’t a block is easy to miss or drag by mistake.',
      mock: () => p3Scene(p3Panel(), p3MenuOver(p3Lbl('Show in thread details') + p3Items(P3_TOP) + `<div class="row" style="height:22px;gap:6px;padding:0 6px;color:var(--ph);font-size:11px"><span style="display:inline-flex">${ic('grip', 'xs')}</span><span style="height:1px;width:8px;background:var(--b)"></span>Pinned to bottom<span class="grow" style="height:1px;background:var(--b)"></span></div>` + p3Items(P3_BOTTOM))) },
  ],
});

// A panel whose Lineage sits in Bottom and still takes the room left (C).
function p3PanelFillAnywhere() {
  const top = P3_TOP.filter((id) => id !== 'lineage');
  const fill = `<div class="grow" style="overflow:hidden;min-height:0;border-top:1px solid ${P3_HAIR}"><div style="padding:4px 10px">${p3Frame('lineage')}</div></div>`;
  return `<div class="col none" style="width:280px;height:100%;background:var(--panel);border-left:1px solid var(--b)"><div class="none">${p3Sections(top.filter((id) => id !== 'chats'), {})}</div><div class="none" style="border-top:1px solid ${P3_HAIR};padding:4px 10px">${p3Frame('chats')}</div><div class="none" style="border-top:1px solid var(--b)">${p3Sections(['usage'], {})}</div>${fill}<div class="none" style="border-top:1px solid ${P3_HAIR}">${p3Sections(['machine_load'], {})}</div></div>`;
}

TOPICS.push({
  id: 'fills', section: 'Top and Bottom', title: 'Lineage and Chats, which take the room left',
  size: 'wide', rec: 'A',
  now: 'Lineage and Chats (<code>fills</code>) take whatever height the panel has left between the blocks above them and the foot, and scroll there with a scrollbar; a Lineage with 30 subthreads doesn’t push the foot away. Every other block keeps its own height.',
  issues: ['With a Bottom part of its own choosing, a filling block in Bottom has no obvious meaning: the foot is meant to keep its height.'],
  options: [
    { key: 'A', name: 'Top only', from: 'new, keeps today’s layout',
      desc: 'Lineage and Chats always sit in Top, as the panel’s scrolling middle between Top’s other blocks and Bottom. In the list they move within Top; dragged over Bottom, no line shows and the drop does nothing.',
      good: 'The foot stays short and fixed, whatever the lineage holds.',
      cost: 'Two blocks that can’t do what the others can.',
      mock: () => p3Alone(p3Menu(p3List({ per: { lineage: { faded: true } } }), { left: 30, top: 14 }) + p3Lifted('lineage', { left: 60, top: 300, w: 200 }) + note('No line: Lineage stays in Top', 'left:70px;top:340px'), { h: 410 }) },
    { key: 'B', name: 'A middle part of their own', from: 'new',
      desc: 'The list has three headers that match the panel: Top, “Fills the rest” (Lineage and Chats, which can be reordered there and only there) and Bottom. The other blocks go in Top or Bottom.',
      good: 'The list shows the panel’s real structure, scrolling middle included.',
      cost: 'A third part for two blocks; more to read in a menu.',
      mock: () => p3Alone(p3Menu(p3Lbl('Top') + p3Items(P3_TOP.filter((id) => !P3_BLOCKS[id].fills)) + p3Lbl('Fills the rest') + p3Items(['lineage', 'chats']) + p3Lbl('Bottom') + p3Items(P3_BOTTOM), { left: 30, top: 14 }), { h: 420 }) },
    { key: 'C', name: 'Anywhere, and they still fill', from: 'new',
      desc: 'Lineage and Chats go in either part. Wherever one is, it takes the room left: the blocks before it stack down from the top, the ones after it stack up from the foot. Put under Usage limits in Bottom, the lineage scrolls between Usage and Machine load.',
      good: 'No exceptions in the list.',
      cost: 'Bottom’s blocks above a filling one no longer sit at the foot, so “Bottom” stops meaning the bottom.',
      mock: () => p3Scene(p3PanelFillAnywhere(), p3MenuOver(p3List({ top: P3_TOP.filter((id) => id !== 'lineage'), bottom: ['usage', 'lineage', 'machine_load'], per: { lineage: { hl: true } } }))) },
  ],
});

TOPICS.push({
  id: 'grips', section: 'The panel', title: 'Dragging in the panel itself',
  size: 'wide', rec: 'A',
  now: 'Each block has a grip in its section’s 10 px gutter, clear until the block is hovered, and its first row’s icon drags it too (the user’s ask of December 9, 2026). Dropping a meter above another block moves it out of the foot.',
  options: [
    { key: 'A', name: 'Keep them, across the parts', from: 'agentZ’s panel today',
      desc: 'The grips and icons still drag in the panel. A block dropped among Bottom’s blocks joins Bottom, and one dropped above them joins Top: the same setting the menu edits.',
      good: 'Quick moves stay where the user already makes them; the menu is for the full picture and hiding.',
      cost: 'An empty Bottom has nothing to drop on from the panel; the menu’s slot is the way there.',
      mock: () => p3Scene(p3Panel({ frames: { branch: { faded: true, grip: true }, usage: { line: 'above' } } }), p3Lifted('branch', { left: 380, top: 488, w: 236, kind: 'none' })) },
    { key: 'B', name: 'Menu only', from: 'new',
      desc: 'The panel’s grips and its icons’ drag go; arranging is only in the right-click menu. A press on a row’s icon is a press on the row again.',
      good: 'One way to arrange; rows behave as plain rows.',
      cost: 'Takes away the icon drag the user asked for on December 9.',
      mock: () => p3Scene(p3Panel({ frames: { branch: {} } })) },
    { key: 'C', name: 'Grips while the menu is open', from: 'new',
      desc: 'The panel’s grips show on every block while the arranging menu is open, so you can drag in either; otherwise the panel has none and its icons don’t drag.',
      good: 'The panel looks clean until you arrange.',
      cost: 'A drag in the panel needs the menu open first.',
      mock: () => p3Scene(p3Panel({ frames: Object.fromEntries([...P3_TOP, ...P3_BOTTOM].map((id) => [id, { grip: true }])) }), p3MenuOver(p3List())) },
  ],
});

TOPICS.push({
  id: 'feedback', section: 'The panel', title: 'Reset and feedback',
  size: 'wide', type: 'multi', rec: 'AB',
  now: 'Reset to default ends the menu, dimmed while the order and every check are the defaults; it clears both. A check closes the menu, so the panel updates behind it; a drag in the panel saves on drop.',
  options: [
    { key: 'A', name: 'Reset to default', from: 't3code (today’s)',
      desc: 'Reset to default stays at the list’s end, dimmed while nothing differs: it brings back the default order, Top and Bottom parts and every block.',
      good: 'One way back from any mess.',
      cost: 'None beyond today’s.',
      mock: () => p3Alone(p3Menu(p3List({ top: P3_TOP_B, bottom: P3_BOTTOM_B, hidden: ['servers'] }) + p3Sep() + p3Entry('Reset to default', { hl: true }), { left: 30, top: 14 }), { h: 420 }) },
    { key: 'B', name: 'The panel changes live', from: 'macOS’s toolbar customization',
      desc: 'Each check and drop saves at once and the panel beside the open menu redraws, so you see where a block lands while you keep arranging; the menu stays open, and opens beside the panel’s left edge rather than over it, so the panel stays in view.',
      good: 'No guessing how the list maps onto the panel.',
      cost: 'The panel moves behind the menu as you work.',
      mock: () => p3Scene(p3Panel({ top: P3_TOP_B, bottom: P3_BOTTOM_B, hidden: ['servers'] }), p3MenuOver(p3List({ top: P3_TOP_B, bottom: P3_BOTTOM_B, hidden: ['servers'], per: { servers: { hl: true } } }), { left: 110 })) },
    { key: 'C', name: 'A Done button', from: 'macOS’s toolbar customization sheet',
      desc: 'A Done button at the list’s foot, beside Reset to default, closes the menu. Escape and a click outside close it too, as now.',
      good: 'An obvious way out of a menu that no longer closes on a click.',
      cost: 'A button in a context menu, which Zed’s don’t have.',
      mock: () => p3Alone(p3Menu(p3List() + p3Sep() + `<div class="row" style="height:30px;padding:0 4px 0 8px;font-size:13px"><span class="grow" style="color:var(--ph)">Reset to default</span><span class="row" style="height:22px;padding:0 10px;border-radius:5px;background:var(--sel);font-size:12px">Done</span></div>`, { left: 30, top: 14 }), { h: 420 }) },
  ],
});
