// Model Picker Round 6: a little smaller, aligned with the rest of the app.
// Topic 1 changes only text (today's boxes); topic 2 only boxes (1 B's text); topics 3–6 are
// drawn on 1 B + 2 B and change only their own part.

// Text sizes per option of topic 1.
const MP6_TEXT = {
  A: {
    optionLabelFont: 11, headingModelFont: 11, capFont: 11, groupFont: 11, accountFont: 11,
    flyTitleFont: 11, flyDescFont: 11,
  },
  B: {
    nameFont: 12, searchFont: 12, effortFont: 12, optionValueFont: 12, optionLabelFont: 11,
    headingFont: 12, headingModelFont: 11, capFont: 11, groupFont: 11, accountFont: 11,
    flyTitleFont: 11, flyNameFont: 12, flyDescFont: 11, check: 12, effortCheck: 12,
  },
  C: {
    nameFont: 13, searchFont: 13, effortFont: 12, optionValueFont: 12, optionLabelFont: 11,
    headingFont: 12, headingModelFont: 11, capFont: 11, groupFont: 11, accountFont: 11,
    flyTitleFont: 11, flyNameFont: 13, flyDescFont: 11, check: 12, effortCheck: 12,
  },
  D: {
    nameFont: 12, searchFont: 12, effortFont: 12, optionValueFont: 12, optionLabelFont: 12,
    headingFont: 12, headingModelFont: 12, capFont: 12, groupFont: 12, accountFont: 12,
    flyTitleFont: 12, flyNameFont: 12, flyDescFont: 12, check: 12, effortCheck: 12,
  },
};

// Boxes per option of topic 2.
const MP6_BOX = {
  A: {
    w: 528, h: 336, rail: 42, tile: 34, railIcon: 18, favIcon: 14, gear: 30, header: 40,
    listPad: 6, rowH: 30, rowPx: 8, rowGap: 8, rowIcon: 16, right: 184, effortH: 28, flyW: 196,
  },
  B: {
    w: 496, h: 316, rail: 40, tile: 32, tileRadius: 7, railIcon: 16, favIcon: 14, gear: 28,
    gearIcon: 14, railGap: 2, header: 36, headerPx: 10, listPad: 6, listGap: 1, rowH: 28,
    rowPx: 8, rowGap: 8, rowRadius: 7, rowIcon: 16, star: 12, capH: 18, right: 176, effortH: 28,
    optionPy: 5, flyW: 188,
  },
  C: {
    w: 456, h: 288, radius: 12, rail: 36, tile: 28, tileRadius: 6, railIcon: 16, favIcon: 12,
    gear: 26, gearIcon: 12, railGap: 2, header: 32, headerPx: 10, listPad: 4, listGap: 1,
    rowH: 26, rowPx: 7, rowGap: 7, rowRadius: 6, rowIcon: 14, star: 12, capH: 17, right: 160,
    effortH: 26, effortRadius: 6, optionPy: 4, flyW: 176,
  },
};

const MP6_BASE = mp6(Object.assign({}, MP6_TEXT.B, MP6_BOX.B, { label: '1 B + 2 B' }));
const mp6On = (over) => Object.assign({}, MP6_BASE, over);

// Today's card with the flyout open, and the composer it opens from beneath it.
const mp6TextMock = (s) => {
  const card = mp6Card(s, { flyout: true });
  return mp6Stage([[`${card}<div style="height:12px"></div>${mp6Composer(560)}`, `${s.label} · today's ${mp6Size(s)} boxes · composer chip below at its 12 px`]],
    { w: 560 + 204 + 6 + 48, h: 356 + 120 + 70 });
};

TOPICS.push({
  id: 'text',
  section: 'Text',
  title: 'Text sizes',
  size: 'wide',
  rec: 'B',
  now: 'The picker mixes three text sizes and two scales of its own. Model names and the search are <b>14 px</b> (<code>LabelSize::Default</code>), Effort levels, Mode/Speed values and the flyout\'s names <b>12 px</b> (<code>Small</code>), and the smaller texts <b>10 px</b> (<code>XSmall</code>): ⌘ key caps, group headings ("Older models"), the account under a search match, the model name in the right header, the "Mode"/"Speed"/"Ultracode" labels, the flyout\'s title and its descriptions. The chip that opens it says the model at 12 px (<code>text_ui_sm</code>).',
  nowImg: 'img/now-picker.png',
  issues: [
    '<b>Model rows at 14 px</b> next to Effort rows at 12 px: the middle column reads a size larger than the column beside it, and than the chip that opened it.',
    'The app sizes controls, menus and meta text at <b>12 px</b> (<code>LabelSize::Small</code>: 443 uses in <code>crates/app</code>, against 86 <code>XSmall</code>); its sibling popover, the composer\'s usage card, draws 12 px rows and <b>11 px</b> small text, never 10 px.',
    '<b>10 px</b> is used for text that has to be read (Mode descriptions, the account of a search match, ⌘ keys): the smallest size in the <code>ui</code> scale, used elsewhere only for counts and badges.',
    'The search field types at 14 px (a <code>TextInput</code> takes the window\'s <code>text_ui</code>), the size of the rows under it today; it follows whatever size the rows get.',
  ],
  options: [
    {
      key: 'A', name: 'Only lift the 10 px texts to 11 px', from: 'agentZ usage popover (11 px small text)',
      desc: 'Model names and search stay 14 px, values 12 px; every 10 px text (key caps, headings, account, labels, flyout title and descriptions) becomes 11 px, as the usage popover\'s small text.',
      good: 'Smallest change; fixes the hard-to-read 10 px.', cost: 'Keeps the 14/12 split between the middle and right columns, so the picker still reads larger than the rest.',
      mock: () => mp6TextMock(mp6(Object.assign({}, MP6_TEXT.A, { label: 'A' }))),
    },
    {
      key: 'B', name: 'The app\'s menu scale: 12 px rows, 11 px secondary', from: 'agentZ composer chip + usage popover',
      desc: 'Every row reads 12 px, as the chip that opens it: model names, the search field, Effort levels, Mode/Speed values and the flyout\'s names. Secondary text is 11 px: the right header\'s model, "Mode"/"Speed" labels, ⌘ keys, group headings, a search match\'s account, the flyout\'s title and descriptions. Nothing at 10 px. Checks shrink to 12 px with the text.',
      good: 'One size for everything you pick, the same as the chip and the app\'s other controls; two sizes in all.', cost: 'Model names lose the emphasis 14 px gave them; the current one keeps its medium weight and check.',
      mock: () => mp6TextMock(mp6(Object.assign({}, MP6_TEXT.B, { label: 'B' }))),
    },
    {
      key: 'C', name: '13 px model names, 12 px controls, 11 px secondary', from: 'new',
      desc: 'Model names, the search field and the flyout\'s names at 13 px, a step above the 12 px Effort levels and values; secondary text at 11 px.',
      good: 'Keeps the model list a little more prominent than the settings beside it.', cost: 'A 13 px size the app uses nowhere else (only the usage card\'s big percentage).',
      mock: () => mp6TextMock(mp6(Object.assign({}, MP6_TEXT.C, { label: 'C' }))),
    },
    {
      key: 'D', name: 'One size: 12 px for everything', from: 'new',
      desc: 'Every text in the picker at 12 px, labels and keys included; hierarchy only by color (muted labels) and weight.',
      good: 'Simplest rule; nothing small.', cost: 'Labels above values (Mode / YOLO) and headings read as loud as the rows they label.',
      mock: () => mp6TextMock(mp6(Object.assign({}, MP6_TEXT.D, { label: 'D' }))),
    },
  ],
});

TOPICS.push({
  id: 'size',
  section: 'Size',
  title: 'Card size and density',
  size: 'wide',
  rec: 'B',
  now: 'A fixed <b>560 × 356 px</b> card with 14 px corners: a 44 px rail of 36 px tiles with 20 px logos (the Favorites star 14 px), a 44 px search header, 34 px model rows with 17 px icons, 8 px list padding, a 192 px right column with 30 px Effort rows and two-line (~40 px) Mode/Speed rows, and a 204 px flyout. Drawn here with 1 B\'s text, so only the boxes change.',
  nowImg: 'img/now-picker-flyout.png',
  issues: [
    'The app\'s rows and controls are <b>28 px</b> (22 uses in <code>crates/app</code>: the composer chip, the usage card\'s rows, settings rows, the sidebar\'s controls); the picker\'s 34 px rows are its own, and its 30 px Effort rows a third height.',
    '<b>17 px</b> and <b>20 px</b> icons are off the <code>IconSize</code> scale (12/14/16 px); the rail mixes 20 px logos with a 14 px star.',
    'With 4 models, about half the 356 px list is empty, while the card covers much of a thread.',
  ],
  options: [
    {
      key: 'A', name: 'Slightly smaller: 528 × 336', from: 'new',
      desc: '42 px rail, 34 px tiles, 18 px logos; 40 px header; 30 px model rows with 16 px icons; 6 px list padding; 184 px right column with 28 px Effort rows; 196 px flyout. Corners and everything else as today.',
      good: 'Feels like the same picker, a notch tighter.', cost: 'Rows are still their own height (30 px), not the app\'s 28 px.',
      mock: () => mp6Pair(mp6(Object.assign({}, MP6_TEXT.B, MP6_BOX.A, { label: 'A' }))),
    },
    {
      key: 'B', name: 'On the app\'s 28 px grid: 496 × 316', from: 'agentZ 28 px controls + t3code rail',
      desc: '40 px rail with 32 px tiles and 16 px logos (<code>IconSize::Medium</code>), 14 px star and gear; 36 px header; <b>28 px</b> model rows with 16 px icons, 8 px padding and 7 px corners; 6 px list padding, 1 px gaps; 176 px right column with 28 px Effort rows; 18 px key caps (if kept); 188 px flyout.',
      good: 'Every row the height of the app\'s controls, every icon on the scale; about 22% less area.', cost: 'Long names ("Claude Opus 5.5 (Thinking)") truncate a little sooner in the narrower list.',
      mock: () => mp6Pair(mp6(Object.assign({}, MP6_TEXT.B, MP6_BOX.B, { label: 'B' }))),
    },
    {
      key: 'C', name: 'Clearly smaller: 456 × 288', from: 'new',
      desc: '36 px rail with 28 px tiles and 16 px logos; 32 px header; 26 px rows with 14 px icons; 4 px list padding; 160 px right column with 26 px Effort rows; 176 px flyout; 12 px corners.',
      good: 'Smallest footprint; about 34% less area than today.', cost: 'Dense: 26 px rows are tighter than anything else clickable in the app, and the right column truncates longer values.',
      mock: () => mp6Pair(mp6(Object.assign({}, MP6_TEXT.B, MP6_BOX.C, { label: 'C' }))),
    },
    {
      key: 'D', name: 'B, with the height of its tallest column', from: 'new (not fixed-size)',
      desc: 'B\'s widths and rows, but the card is as tall as its tallest column for the agents shown when it opens (rail, list or right column), up to 316 px, and keeps that height while open: switching tabs or searching never resizes it.',
      good: 'No empty band under a short model list.', cost: 'The card\'s height differs between threads and agents; today\'s rule is one size always.',
      mock: () => {
        const s = mp6(Object.assign({}, MP6_TEXT.B, MP6_BOX.B, { label: 'D', h: 280 }));
        return mp6Stage([[mp6Card(s, { flyout: false }), 'D · 496 × 280 px when it opens (its rail is the tallest column)'],
          [mp6Card(s, { view: 'search' }), 'Search keeps that height']],
        { w: 496 * 2 + 28 + 48, h: 280 + 100 });
      },
    },
  ],
});

TOPICS.push({
  id: 'right-rows',
  section: 'Consistency',
  title: 'Mode, Speed and switch rows',
  size: 'wide',
  rec: 'B',
  now: 'Mode, Speed and boolean settings (Ultracode) are two-line rows, a 10 px muted label over a 12 px value, about 40 px tall, under 30 px one-line Effort rows. Needed only if the card shrinks: two-line rows are what fill the smaller right column first.',
  nowImg: 'img/now-picker.png',
  issues: [
    'Two row heights in one column (30 px Effort, ~40 px Mode/Speed); the app\'s settings rows put the label left and the value right on one 28 px line.',
  ],
  options: [
    {
      key: 'A', name: 'Keep two-line rows', from: 'agentZ today (t3code OptionMenuRow)',
      desc: 'Label over value, as today, at 1 B\'s sizes (11 px over 12 px).',
      good: 'The value is easiest to scan.', cost: 'Three rows take ~120 px of a 316 px card.',
      mock: () => mp6Pair(mp6On({ label: 'A' })),
    },
    {
      key: 'B', name: 'One line: label left, value and › right', from: 'agentZ settings rows, Zed context menu',
      desc: '"Mode ……… YOLO ›" on one 28 px line, the label muted, as tall as the Effort rows above; Ultracode\'s switch sits where the value would be.',
      good: 'One row height in the whole column; frees ~36 px.', cost: 'A long value (a custom mode\'s name) truncates sooner beside its label.',
      mock: () => mp6Pair(mp6On({ label: 'B', options: 'one' })),
    },
  ],
});

TOPICS.push({
  id: 'corners',
  section: 'Consistency',
  title: 'Corners',
  size: 'wide',
  rec: 'B',
  now: 'The card\'s corners are <b>14 px</b>, the flyout\'s 11 px, rows 8 px, Effort rows 7 px, rail tiles 8 px, key caps 6 px: five radii in one popover.',
  nowImg: 'img/now-picker-flyout.png',
  issues: [
    'The app\'s popovers use <b>10 px</b> ("Zed\'s popovers\' corners", the usage card) with 7 px rows inside; Zed\'s menus 8 px (<code>elevation_2</code>/<code>_3</code>\'s <code>rounded_lg</code>). 14 px is the composer\'s and thread cards\' radius, not a popover\'s.',
  ],
  options: [
    {
      key: 'A', name: 'Keep 14 px', from: 'agentZ today (t3code)',
      desc: '14 px card, 11 px flyout, rows as topic 2 sets them.',
      good: 'Matches the composer card it opens from.', cost: 'Rounder than every other popover.',
      mock: () => mp6Pair(mp6On({ label: 'A', radius: 14, flyRadius: 11 })),
    },
    {
      key: 'B', name: '10 px card and flyout, 7 px rows and tiles', from: 'agentZ usage popover (Zed\'s popovers)',
      desc: 'Card and flyout at 10 px, every row, Effort row and rail tile at 7 px, as the usage card beside the composer.',
      good: 'Two radii, the same as the app\'s other popover.', cost: 'A little squarer than the composer under it.',
      mock: () => mp6Pair(mp6On({ label: 'B', radius: 10, flyRadius: 10, rowRadius: 7, effortRadius: 7, tileRadius: 7 })),
    },
    {
      key: 'C', name: '8 px card, 6 px rows', from: 'Zed context menus (rounded_lg)',
      desc: 'Zed\'s menu corners: 8 px card and flyout, 6 px rows and tiles.',
      good: 'Matches the app\'s context menus (thread menu, + menu).', cost: 'Squarest; reads as a menu more than a card.',
      mock: () => mp6Pair(mp6On({ label: 'C', radius: 8, flyRadius: 8, rowRadius: 6, effortRadius: 6, tileRadius: 6 })),
    },
  ],
});

TOPICS.push({
  id: 'marks',
  section: 'Consistency',
  title: 'Checks, stars, key hints and the search rule',
  size: 'wide',
  rec: 'B',
  now: 'The current model has a 14 px <b>accent</b> check, the current Effort level a 14 px <b>white</b> check on a selected background, the flyout\'s choice an accent check. Favorites show boxed <b>21 px</b> ⌘1–⌘9 key caps; stars are 12 px; the search field has a 1.5 px accent underline.',
  nowImg: 'img/now-picker-favorites.png',
  issues: [
    'Two check colors for the same meaning ("this is chosen").',
    'Elsewhere the app shows shortcuts as plain muted glyphs (<code>ui::KeyBinding</code> in the command palette and shortcut sheet), not boxed caps; a 21 px cap in a 28 px row nearly fills it.',
    'Other search fields (go-to, projects) sit over a plain hairline, not an accent rule.',
  ],
  options: [
    {
      key: 'A', name: 'Keep as today', from: 'agentZ today',
      desc: 'Checks, caps, stars and underline as today, sized by topic 2.',
      good: 'No change.', cost: 'The inconsistencies above stay.',
      mock: () => mp6Pair(mp6On({ label: 'A', checkColor: 'accent', effortCheckColor: 'text', keys: 'box', underline: 1.5 }), { second: 'favorites' }),
    },
    {
      key: 'B', name: 'One accent check, plain ⌘ hints, hairline search', from: 'Zed ui::KeyBinding + go-to picker',
      desc: 'A 12 px accent check marks every chosen thing (model, Effort level, flyout choice); ⌘1–⌘9 are plain 11 px muted glyphs; stars 12 px; the search field sits over a 1 px hairline like the go-to picker\'s.',
      good: 'One way to show "chosen", shortcuts drawn as everywhere else.', cost: 'Loses the accent rule that marked where to type.',
      mock: () => mp6Pair(mp6On({ label: 'B', checkColor: 'accent', effortCheckColor: 'accent', keys: 'plain', underline: 1, underlineColor: 'line' }), { second: 'favorites' }),
    },
    {
      key: 'C', name: 'Selected background only in the right column', from: 'Zed context menu (toggled items)',
      desc: 'Effort levels and flyout choices show the chosen one by its selected background and weight, without a check; the current model keeps its accent check; caps stay boxed but 18 px; accent underline kept.',
      good: 'Quieter right column.', cost: 'The chosen Effort is told only by a faint background.',
      mock: () => mp6Pair(mp6On({ label: 'C', effortCheck: 0, keys: 'box', capH: 18, underline: 1.5 }), { second: 'favorites' }),
    },
    {
      key: 'D', name: 'B, without key hints in the rows', from: 'new',
      desc: 'As B, but Favorites rows show no ⌘ hints; ⌘1–⌘9 are named in the Favorites tab\'s tooltip, as today.',
      good: 'Cleanest rows.', cost: 'The shortcuts are harder to discover.',
      mock: () => mp6Pair(mp6On({ label: 'D', effortCheckColor: 'accent', keys: 'none', underline: 1, underlineColor: 'line' }), { second: 'favorites' }),
    },
  ],
});

TOPICS.push({
  id: 'scale',
  section: 'Consistency',
  title: 'With the app\'s text size (⌘+ / ⌘−)',
  size: 'wide',
  rec: 'B',
  now: 'The picker\'s boxes are in pixels (<code>px(560.)</code>, <code>px(34.)</code>), but its text is in rems, which ⌘+ and ⌘− grow from 10 to 24 px. At 16 px text the labels grow 14% inside the same boxes; the rest of the app (the go-to picker\'s <code>rems(34.)</code> width, <code>ui</code> components) grows with it.',
  nowImg: 'img/now-picker.png',
  issues: [
    'At larger text sizes names truncate and two-line rows crowd; at smaller ones the card looks empty.',
  ],
  options: [
    {
      key: 'A', name: 'Fixed pixels (today)', from: 'agentZ today',
      desc: 'Boxes stay at topic 2\'s pixels whatever the text size.',
      good: 'One size on every machine.', cost: 'Out of step with the app at any text size but 14 px.',
      mock: () => mp6Stage([
        [mp6Card(mp6On({ label: 'A', textScale: 16 / 14 })), 'A · text at 16 px, boxes unchanged'],
        [mp6Card(mp6On({ label: 'A', textScale: 12 / 14 })), 'A · text at 12 px, boxes unchanged'],
      ], { w: 496 * 2 + 28 + 48, h: 316 + 80 }),
    },
    {
      key: 'B', name: 'In rems: the card scales with the text', from: 'Zed ui (rems), agentZ go-to picker',
      desc: 'Every size in the picker in rems (<code>rems_from_px</code>), so at 16 px text the card is 567 × 361 and at 12 px 425 × 271, always in the same proportion as at 14 px.',
      good: 'Looks the same at every text size, as the rest of the app.', cost: 'At 18 px+ the card gets large (638 × 406 at 18 px).',
      mock: () => mp6Stage([
        [mp6Card(mp6On({ label: 'B', textScale: 16 / 14, boxScale: 16 / 14 })), 'B · text at 16 px: 567 × 361 px'],
        [mp6Card(mp6On({ label: 'B', textScale: 12 / 14, boxScale: 12 / 14 })), 'B · text at 12 px: 425 × 271 px'],
      ], { w: 567 + 425 + 28 + 48, h: 361 + 80 }),
    },
  ],
});
