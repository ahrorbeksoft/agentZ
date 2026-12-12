// Topic 2: size and density. Only boxes change here, drawn with topic 1 A's text.

const U3_BOX = {
  A: {
    body: { px: 24, py: 20, gap: 16 },
    card: { radius: 12 },
    agent: { px: 16, py: 12, gap: 10, tile: 24, tileRadius: 7, icon: 14, figGap: 18 },
    row: { px: 16, py: 12, gap: 16, accountW: 232, avatar: 28, avatarGap: 10 },
    meter: { px: 12, py: 10, gap: 7, radius: 9, between: 10, bar: 8 },
    tl: { headPx: 16, headPy: 12, col: 232, inset: 16, legendInset: 16, lane: 48, avatar: 20, barTop: 12, barH: 24, barRadius: 7 },
  },
  B: {
    body: { px: 24, py: 20, gap: 16 },
    card: { radius: 12 },
    agent: { px: 16, py: 10, gap: 10, tile: 22, tileRadius: 6, icon: 14, figGap: 16 },
    row: { px: 16, py: 12, gap: 16, accountW: 220, avatar: 24, avatarGap: 8 },
    meter: { px: 10, py: 8, gap: 6, radius: 8, between: 8, bar: 6 },
    tl: { headPx: 16, headPy: 10, col: 220, inset: 16, legendInset: 16, lane: 44, avatar: 18, barTop: 11, barH: 22, barRadius: 6 },
  },
  C: {
    body: { px: 24, py: 18, gap: 14 },
    card: { radius: 12 },
    agent: { px: 16, py: 10, gap: 8, tile: 0, icon: 16, figGap: 16 },
    row: { px: 16, py: 12, gap: 20, accountW: 216, avatar: 22, avatarGap: 8 },
    meter: { style: 'flat', py: 0, gap: 5, between: 10, betweenX: 24, bar: 4 },
    tl: { headPx: 16, headPy: 10, col: 216, inset: 16, legendInset: 16, lane: 40, avatar: 18, barTop: 10, barH: 20, barRadius: 6 },
  },
  D: {
    body: { px: 22, py: 16, gap: 12 },
    card: { radius: 10 },
    agent: { px: 14, py: 8, gap: 8, tile: 0, icon: 14, figGap: 14, oneLine: true, figStyle: 'inline' },
    row: { px: 14, py: 10, gap: 18, accountW: 200, avatar: 20, avatarGap: 8 },
    meter: { style: 'flat', py: 0, gap: 4, between: 8, betweenX: 20, bar: 4 },
    tl: { headPx: 14, headPy: 8, col: 200, inset: 14, legendInset: 14, lane: 34, avatar: 16, barTop: 8, barH: 18, barRadius: 5, oneLine: true },
  },
};

const u3BoxMock = (key) => u3Sheet(u3Spec(U3_TEXT.A, U3_BOX[key]), { only: [0, 1, 'timeline'] });

TOPICS.push({
  id: 'density', section: 'Size', title: 'Size and density', size: 'wide', rec: 'B',
  now: 'Boxes from usage-stats-2’s “elevated soft cards”: the body 26 / 24 in, cards 20 apart, rounded 14. An agent’s header 20 / 16 in with a 28 px tile; account rows 20 / 16 in, a 242 px account column with a 32 px avatar; each window a boxed card 14 / 12 in, rounded 11, with a 12 px bar, cards 12 apart. The timeline: 56 px lanes, 26 px bars, a 20 px avatar, its lanes and axis 12 in and its legend 14 in. Drawn here with topic 1 A’s text so only the boxes differ.',
  nowImg: 'img/now-full.png',
  issues: [
    'Claude’s card with two accounts is about 350 px tall and Antigravity’s with one about 330; at the sheet’s largest (820 px) the Limits tab shows less than two agents before scrolling.',
    'Rows are 16 px in top and bottom, where Settings’ rows (the sheet’s model) are 12, and the panel’s and popover’s 24–28 px rows hold the same windows.',
    'In three-across window cards the pace and reset don’t fit: Claude’s “Runs out in 1h 38m” shows as “Runs out in…”.',
    'A 12 px bar is three times the panel’s and the popover’s (3–4 px) and twice the Stats tab’s share bars.',
    'The 32 px avatar is the largest account avatar in the app (lanes 20, hover card 22, popover 18, menus 16).',
    'Inside the timeline card the head is 20 in, the lanes and axis 12, the legend 14 (topic 4).',
  ],
  options: [
    { key: 'A', name: 'A notch smaller', from: 'agentZ today, tightened',
      desc: 'Same structure, about 20% off: cards rounded 12 (Settings’ radius), headers 16 / 12 in with a 24 px tile, rows 16 / 12 in with a 28 px avatar, window cards 12 / 10 in with an 8 px bar, the timeline’s lanes 48 px with 24 px bars. Every inset in a card 16.',
      good: 'Looks like today, just less airy; no element changes kind.',
      cost: 'Still the roomiest surface in the app; boxed windows inside boxed cards stay.',
      mock: () => u3BoxMock('A') },
    { key: 'B', name: 'Settings’ rows', from: 'agentZ Settings (render_row: px_4 py_3, SETTINGS_CORNER_RADIUS 12)',
      desc: 'Rows the size of Settings’ (16 / 12 in), so the sheet reads as one of its pages: headers 16 / 10 in with a 22 px tile, a 24 px avatar, window cards 10 / 8 in, rounded 8, with a 6 px bar, 8 apart. Timeline lanes 44 px with 22 px bars and an 18 px avatar (as the popover). Every inset in a card 16.',
      good: 'Matches the Settings sheet beside it; about a third smaller than today, with every window still boxed.',
      cost: 'Window cards get tight at three across (“Claude &amp; GPT Weekly” truncates sooner).',
      mock: () => u3BoxMock('B') },
    { key: 'C', name: 'Flat meters, as the popover', from: 'agentZ usage popover and thread panel (unboxed rows, 3–4 px bars)',
      desc: 'Windows lose their boxes: each is its name and value, a 4 px bar, and its pace and reset, in columns 24 apart, as the popover’s and the panel’s windows. The agent’s logo without its tile. Rows 16 / 12 in with a 22 px avatar; lanes 40 px with 20 px bars.',
      good: 'Clearly smaller and calmer: one box (the card) instead of two levels; the same meter as everywhere else in the app.',
      cost: 'Drops usage-stats-2’s recessed window cards; the 4 px bar is quieter, so a warning shows mostly in its text color.',
      mock: () => u3BoxMock('C') },
    { key: 'D', name: 'Compact: one-line heads', from: 'new (C, tightened)',
      desc: 'C, with the agent’s name, account count and pooled figures on one line (“28% Weekly”), cards rounded 10, rows 14 / 10 in with a 20 px avatar, and the timeline’s lanes one line high (avatar, name, window) at 34 px with 18 px bars.',
      good: 'The densest: all three agents and the timeline fit in the sheet’s 820 px.',
      cost: 'Pooled figures become inline text; the lanes lose the plan. Furthest from today.',
      mock: () => u3BoxMock('D') },
  ],
});
