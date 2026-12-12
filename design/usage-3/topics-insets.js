// Topic 4 (added for consistency): where the text starts inside the cards. Drawn on 1 A with
// today's boxes, so only the insets differ; topic 2's options already use one inset.

const u3InsetGuide = (x, label) => `<div style="position:absolute;top:56px;bottom:0;left:${x}px;width:1px;background:rgba(229,188,105,.7)"><span style="position:absolute;top:2px;left:4px;font:10px sans-serif;color:#e5bc69;white-space:nowrap">${label}</span></div>`;

const u3InsetMock = (over, guides) => `<div style="position:relative;display:inline-block">${u3Sheet(u3Spec(U3_TEXT.A, over), { only: [2, 'timeline'], status: true })}${guides}</div>`;

TOPICS.push({
  id: 'insets', section: 'Alignment', title: 'Where text starts', size: 'wide', rec: 'A',
  now: 'Added for consistency: in the timeline card, the title starts 20 px in (as the agent cards’ text), but the axis, the agent group rows and the lanes start 12 px in (<code>px_3</code>) and the legend 14 px (<code>px_3p5</code>). The status line under the header starts 18 px in, the header’s title 22. The guides mark the cards’ 20 px inset.',
  nowImg: 'img/now-timeline.png',
  issues: [
    'Three left edges in one card (20, 12, 14), so the lanes’ names don’t line up under “Limit windows” or under the account names in the cards above.',
    'The status line (18) and the header’s title (22) start at different places.',
  ],
  options: [
    { key: 'A', name: 'One inset per card', from: 'agentZ Settings (one inset per group)',
      desc: 'Everything inside a card starts at the card’s inset: the timeline’s axis, group rows, lanes and legend at 20 (or topic 2’s 16), as its title and the agent cards. The status line starts at the header’s 22.',
      good: 'Names line up from the agent cards down through the timeline.',
      cost: 'The lanes’ column loses 8 px of room for names.',
      mock: () => u3InsetMock({ tl: { inset: 20, legendInset: 20 }, status: { px: 22 } }, u3InsetGuide(52, 'cards’ text, 20 in')) },
    { key: 'B', name: 'Keep today’s', from: 'agentZ today',
      desc: 'As now: the timeline’s rows 12 in, its legend 14, the status line 18.',
      good: 'No change.', cost: 'Three edges in the timeline card.',
      mock: () => u3InsetMock({}, u3InsetGuide(52, 'cards’ text, 20 in')) },
  ],
});
