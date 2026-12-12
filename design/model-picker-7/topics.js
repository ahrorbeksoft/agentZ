// Model Picker Round 7: the one-line Mode/Speed rows with a long value, and the Mode flyout's
// descriptions. Every mock is the picker as built (round 6, all B) with only its own part changed.

TOPICS.push({
  id: 'long-value',
  section: 'Right column',
  title: 'A one-line row with a long value',
  size: 'wide',
  rec: 'A',
  now: 'Mode, Speed and switch rows are one 28 px line: the label ("Mode", 12 px muted) on the left, the value (12 px) and › on the right. With Claude Agent on "Bypass permissions" the row reads "… Bypass permissions ›": the label is squeezed to an ellipsis. Why: the label sits in a <code>flex_1</code> box (grow 1, shrink 1, <b>basis 0</b>) and the value in a box sized to its text, so the value keeps its full ~112 px and the label only gets what\'s left of the row\'s 148 px after the 12 px chevron and two 6 px gaps (~18 px). "Accept edits" (~74 px) and Antigravity\'s "YOLO" leave room, so their labels show.',
  nowImg: 'img/now-mode.png',
  issues: [
    'The label, not the value, gives way: round 6 expected the value to truncate.',
    '"Mode" + "Bypass permissions" need ~162 px of a 148 px row, so one of them has to give, wrap, or change.',
    'Speed and switch rows share the same code: a long Speed value or a long switch name would lose its label too.',
  ],
  options: [
    {
      key: 'A', name: 'The label keeps its place, the value truncates', from: 'agentZ Settings rows, Zed context menu',
      desc: '"Mode" keeps its width; the value takes the rest, right-aligned, and ends in … when it\'s too long ("Bypass permiss…"). The row\'s tooltip names the whole value. Every row stays 28 px; Speed and Ultracode unchanged.',
      good: 'One-line rows as picked in round 6, just the right part giving way. Smallest change; works for any agent\'s names.', cost: 'Claude\'s "Bypass permissions" reads cut off; the full name is in the tooltip and the flyout.',
      mock: () => mp7ModeMock('label', { tooltipOn: 0, tooltip: 'Mode: Bypass permissions', note: 'Hovering Claude\'s Mode row shows its tooltip.' }),
    },
    {
      key: 'B', name: 'Two lines only when it doesn\'t fit', from: 't3code OptionRowText',
      desc: 'A row stays on one line while label and value fit; one that doesn\'t puts the label (11 px muted) over the value (12 px), about 40 px tall, as t3code does for every row. Accept edits, YOLO and Speed stay one line.',
      good: 'Both the label and the whole value always show.', cost: 'Two row heights in one column again, and the rows below move down when the mode changes to a long one.',
      mock: () => mp7ModeMock('wrap'),
    },
    {
      key: 'C', name: 'An icon in place of the label', from: 'new (Zed\'s lock, gauge and sparkle icons)',
      desc: 'A 12 px muted icon replaces the word: a lock for Mode, a gauge for Speed, a sparkle for Ultracode (which keeps its name, since its value is the switch). The value starts at the left and gets ~112 px; the tooltip says "Mode" or "Speed".',
      good: 'Still one 28 px row, and the value gets almost the whole row.', cost: 'The word "Mode" is gone too, just as an icon; what the icon means is learned. "Bypass permissions" (~112 px) only just fits, and any longer name truncates.',
      mock: () => mp7ModeMock('icon'),
    },
    {
      key: 'D', name: 'A heading above, like Thinking', from: 'agentZ model list\'s group headings',
      desc: '"Mode" and "Speed" become 22 px headings (11 px muted) over rows that hold only the value and ›, as "Older models" heads its models. Ultracode stays a switch row.',
      good: 'The value has the whole row (~130 px); the label never competes with it.', cost: 'Two 22 px headings: the column\'s rows fill 267 of its 280 px, so a model with more settings scrolls sooner.',
      mock: () => mp7ModeMock('heading'),
    },
    {
      key: 'E', name: 'A wider right column', from: 'new',
      desc: 'The right column grows from 176 to 200 px and the model list gives up the 24 px; the card stays 496 × 316. Rows are as in A, so a value that still doesn\'t fit truncates.',
      good: '"Mode  Bypass permissions ›" fits on one line.', cost: 'Model names get 24 px less; any longer custom mode truncates as in A.',
      mock: () => mp6Stage(
        [[mp7Card('label', MP7_CASES[0], { right: 200 }), 'Claude Agent · Bypass permissions · card stays 496 × 316'],
          [mp7Column(MP7, 'label', MP7_CASES[2], { width: 200 }), 'Antigravity · YOLO']],
        { w: 496 + 28 + 200 + 48, h: MP7.h + 22 + 44 + 14 },
      ),
    },
  ],
});

TOPICS.push({
  id: 'descriptions',
  section: 'Mode flyout',
  title: 'The flyout\'s descriptions',
  size: 'wide',
  rec: 'A',
  now: 'The "Agent Mode" flyout is 188 px wide (5 px padding). Each choice is a 12 px name over an 11 px muted description, with 6 px above and below. Both lines use GPUI\'s default line height, <b>1.618</b>: 19 px lines for the name and <b>18 px lines for an 11 px description</b>, so the descriptions read nearly as large as the names. In the 142 px left for text they wrap: Claude\'s over two lines each, Antigravity\'s over two or three ("Ask before edits and / commands, per your / permission settings."). Antigravity\'s flyout is about 410 px tall.',
  nowImg: 'img/now-flyout.png',
  issues: [
    'The description is 1 px smaller than the name but its lines are as tall, so it doesn\'t read as secondary.',
    'A narrow 142 px text column wraps every description; three-line choices make Antigravity\'s flyout taller than the picker card (316 px).',
  ],
  options: [
    {
      key: 'A', name: '10 px descriptions, tight lines, a little wider', from: 'agentZ (round 6\'s 1 B scale, one step down), Zed\'s menu line heights',
      desc: 'Descriptions at 10 px muted with 1.35 line height (13.5 px lines), names at 1.35 too; 5 px above and below each choice, 1 px between name and description. The flyout grows to 216 px, so Claude\'s descriptions fit one line and Antigravity\'s two.',
      good: 'Clearly secondary text; every description still shows whole. Antigravity\'s flyout drops from ~410 to ~290 px.', cost: '10 px is the picker\'s only text under 11 px (round 6 removed 10 px elsewhere).',
      mock: () => mp7FlyMock(mp7Fly({ w: 216, py: 5, nameLh: 1.35, descLh: 1.35, descFont: 10 })),
    },
    {
      key: 'B', name: '11 px, dimmer, wider', from: 't3code\'s option menu (max-w-72, muted text)',
      desc: 'Descriptions stay 11 px but in the dimmer placeholder color, with 1.35 line height; the flyout grows to 248 px, so most descriptions fit one line.',
      good: 'Keeps round 6\'s "nothing under 11 px"; the dimmer color and tight lines make them read smaller.', cost: 'A 248 px flyout is half the card\'s width; Antigravity\'s longest still wrap.',
      mock: () => mp7FlyMock(mp7Fly({ w: 248, py: 5, nameLh: 1.35, descLh: 1.35, descFont: 11, descColor: MP6C.placeholder })),
    },
    {
      key: 'C', name: 'One line each, the rest in a tooltip', from: 'Zed\'s context menu (one-line entries)',
      desc: 'Each description is one 10 px line ending in … when it\'s too long, as in A otherwise (216 px, tight lines); hovering a choice shows its whole description in a tooltip.',
      good: 'Every choice the same height; the flyout is the shortest that still shows descriptions.', cost: 'Antigravity\'s long descriptions are cut mid-sentence until hovered.',
      mock: () => mp7FlyMock(mp7Fly({ w: 216, py: 5, nameLh: 1.35, descLh: 1.35, descFont: 10, desc: 'line' }), { hover: 2, tooltip: true, note: 'The third choice is hovered.' }),
    },
    {
      key: 'D', name: 'Only the chosen mode\'s description', from: 'new',
      desc: 'Choices are names only, except the chosen one, which shows its description under it (10 px, tight, 216 px). Hovering another choice shows its description in a tooltip.',
      good: 'A short list of names to scan; the current mode is explained where you look first.', cost: 'You see what other modes do only by hovering them.',
      mock: () => mp7FlyMock(mp7Fly({ w: 216, py: 5, nameLh: 1.35, descLh: 1.35, descFont: 10, desc: 'chosen' }), { hover: 2, tooltip: true, note: 'The third choice is hovered.' }),
    },
    {
      key: 'E', name: 'Names only, the description beside them', from: 'Zed agent mode selector (documentation aside)',
      desc: 'The flyout lists names only (188 px); hovering a choice shows its description in a small card beside the flyout, level with the choice, as Zed\'s mode and profile menus do.',
      good: 'The most compact flyout; descriptions get room to read at 12 px.', cost: 'A third floating card; nothing explains the modes until you hover.',
      mock: () => mp7FlyMock(mp7Fly({ w: 188, py: 5, nameLh: 1.35, desc: 'none' }), { hover: 2, aside: true, note: 'The third choice is hovered.' }),
    },
  ],
});
