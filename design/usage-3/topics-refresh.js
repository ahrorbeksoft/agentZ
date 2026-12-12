// Topic 3: the per-agent ↻ in the agent card's header. Drawn on 1 A + 2 B, Claude's header
// hovered (Codex at rest under it), then spinning.

const U3_REFRESH_BASE = u3Spec(U3_TEXT.A, U3_BOX.B);

const u3RefreshMock = (agentOver) => {
  const spec = u3Merge(U3_REFRESH_BASE, { agent: agentOver });
  return `<div style="display:flex;flex-direction:column;gap:14px">
    <div>${u3Sheet(spec, { only: [1, 2], opts: { hovered: true } })}${u3Cap('Claude’s header hovered · Codex at rest')}</div>
    <div>${u3Sheet(spec, { only: [1], opts: { spinning: true } })}${u3Cap('Claude reading again (spinning)')}</div></div>`;
};

TOPICS.push({
  id: 'refresh', section: 'Refresh', title: 'The per-agent ↻', size: 'wide', rec: 'B',
  now: 'Since today each agent card has its own ↻ (the sheet header has none): the last thing in the header, after the pooled figures, a 28 px button (<code>ButtonSize::Medium</code>) with a 14 px muted icon, always shown. It reads the agent’s accounts again on every machine shown and spins until they come in (at most a minute). Account rows aren’t clickable; they keep their hover card.',
  nowImg: 'img/now-header.png',
  issues: [
    'At 28 px it’s the largest control in the card, beside 12–16 px text.',
    'It sits at the far right after the figures, 22 px from the last one, so it reads as part of the figures’ row.',
    'Nothing says when the agent was read last; the age is only in each row’s hover card.',
  ],
  options: [
    { key: 'A', name: 'Keep today’s', from: 'agentZ today',
      desc: 'Last in the header, always shown, 28 px with a 14 px icon.',
      good: 'No change; easy to find.', cost: 'Keeps the largest control in the card.',
      mock: () => u3RefreshMock({ refresh: 'end', refreshBox: 28, refreshIcon: 14 }) },
    { key: 'B', name: 'Same place, a header-sized icon button', from: 'Zed’s IconButton (ButtonSize::Default, 22 px)',
      desc: 'Still last and always shown, but 22 px (Zed’s default icon button) with the 14 px icon, as the timeline’s and Settings’ section controls. Its tooltip says “Refresh Claude Agent’s usage · read 2m ago”.',
      good: 'The smallest change that fits the smaller header; where Stats’ ↻ sits in its header, too.',
      cost: 'Still reads with the figures beside it.',
      mock: () => u3RefreshMock({ refresh: 'end', refreshBox: 22, refreshIcon: 14 }) },
    { key: 'C', name: 'Beside the agent’s name', from: 'new (as Settings’ section actions sit by their title)',
      desc: 'A 20 px button with a 12 px icon right after the agent’s name, so the figures keep the right edge to themselves.',
      good: 'The figures line up across cards; the ↻ is clearly the agent’s, not a figure’s.',
      cost: 'Moves with the name’s length, so it isn’t in one column from card to card.',
      mock: () => u3RefreshMock({ refresh: 'name', refreshBox: 20, refreshIcon: 12 }) },
    { key: 'D', name: 'In the subtitle, with the read’s age', from: 'agentZ thread panel (“read 40m ago”, usage-panel-2 topic 1)',
      desc: 'Under the name: “2 accounts · read 2m ago ↻”, the ↻ a 16 px button with a 12 px icon in the subtitle’s placeholder color. The age is the oldest read of the agent’s accounts.',
      good: 'Says when the numbers are from, next to the way to renew them; the quietest.',
      cost: 'The smallest target; the age adds a line of text that changes every minute.',
      mock: () => u3RefreshMock({ refresh: 'subtitle', refreshBox: 16, refreshIcon: 12 }) },
    { key: 'E', name: 'Last, shown on hover', from: 'agentZ thread panel’s Refresh (shown on hover)',
      desc: 'B’s 22 px button, shown only while the header is hovered or while it spins; at rest the header ends with the figures.',
      good: 'Calm at rest; one fewer icon per card.',
      cost: 'Hidden until hovered: harder to discover, and the header’s right edge moves when it shows unless its room is kept (as drawn).',
      mock: () => u3RefreshMock({ refresh: 'hover', refreshBox: 22, refreshIcon: 14 }) },
  ],
});
