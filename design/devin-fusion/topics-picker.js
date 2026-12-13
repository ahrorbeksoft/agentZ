// Devin Fusion round, picker topics: fusion in the model list (1), Devin's other families (2)
// and the composer chip (6). Mocks are the picker as built (496 × 316) with Devin's real models.

const DF_CURRENT_FUSION = 'fusion-claude-opus-5-5-medium-sidekick-swe-2-high';
const DF_FIRST_FUSION = DEVIN_MODELS.findIndex(([id]) => id.startsWith('fusion-'));
const DF_FIRST_OLDER = DF_FIRST_FUSION + DF_FUSION.length;

// Rows before Fusion, as today's names, ending at SWE-1.7.
const dfRowsBeforeFusion = (count) => DEVIN_MODELS.slice(DF_FIRST_FUSION - count, DF_FIRST_FUSION).map(([id, name]) => ({ name }));
const dfOlderRows = (count) => DEVIN_MODELS.slice(DF_FIRST_OLDER, DF_FIRST_OLDER + count).map(([id, name]) => ({ name }));

// The right column for a fusion led by Claude Opus 5.5 (its efforts and Speed, as Devin
// reports for that lead), with extra sections before Mode.
const dfFusionRight = (model, extra = [], opts = {}) => ({
  model, efforts: ['Low', 'Medium', 'High', 'XHigh', 'Max'], effort: 'High',
  sections: [...extra, { heading: 'Mode', value: 'Bypass Permissions' }, { heading: 'Speed', value: 'Standard' }],
  ...opts,
});

// The lead and sidekick lists of the fusion builder.
function dfBuilder({ lead = 'claude-opus-5-5-medium', sidekick = 'swe-2-high' } = {}) {
  const leadRows = DF_LEADS.map((l) => ({ name: l.name, suffix: DF_EFFORT_NAMES[l.effort], chosen: l.id === lead }));
  const sideRows = DF_SIDEKICKS.map((k) => ({ name: k.name, chosen: k.id === sidekick, dim: !dfPaired(lead, k.id) }));
  const column = (title, rows) => `<div style="flex:1;min-width:0;display:flex;flex-direction:column;gap:1px">
    <div style="padding:4px 8px 3px;color:${MP6C.muted};font-size:11px;font-weight:600">${title}</div>
    ${rows.map((row) => `<div style="height:24px;padding:0 8px;display:flex;align-items:center;gap:6px;border-radius:7px;background:${row.chosen ? MP6C.selected : 'transparent'}">
      <span style="flex:1;min-width:0;${mp7Trunc};font-size:12px;color:${row.dim ? MP6C.placeholder : MP6C.text};font-weight:${row.chosen ? 500 : 400}">${row.name}${row.suffix ? `<span style="color:${MP6C.muted};font-size:11px"> · ${row.suffix}</span>` : ''}</span>
      ${row.chosen ? mp6Check(12, 'accent') : ''}</div>`).join('')}
  </div>`;
  return `<div style="width:404px;background:${MP6C.card};border-radius:10px;box-shadow:${MP6C.shadow};padding:5px;display:flex;flex-direction:column;font-family:${DF_FONT};color:${MP6C.text}">
    <div style="display:flex;gap:4px">${column('Lead · plans and reviews', leadRows)}<i style="width:1px;background:${MP6C.line};margin:4px 0"></i>${column('Sidekick · does the work', sideRows)}</div>
    <div style="padding:6px 8px 3px;color:${MP6C.placeholder};font-size:10px;line-height:1.35;border-top:1px solid ${MP6C.line};margin-top:4px">The lead's effort is Thinking's. Dimmed: Devin has no such pairing.</div>
  </div>`;
}

TOPICS.push({
  id: 'fusion',
  section: 'Model list',
  title: 'How fusion shows in the picker',
  size: 'wide',
  rec: 'C',
  now: `Devin's <code>model</code> option lists <b>185 ids</b>: 67 models and <b>118 fusion pairings</b>, each a row named as Devin names it, "Fusion (Claude Opus 5.5 Medium + SWE-2 High)". They are 11 leads × 11 sidekicks less 3 pairs Devin doesn't make, in rows 52–169 of Devin's order, so the list is 185 rows (5,365 px) in the 280 px column, and a fusion name is cut off at "Fusion (Claude Opus 5.5 Medi…". You have hidden 180 models in Settings › Models (117 of them pairings), leaving 5. Pictures: where the pairings start, a search for "fusion opus 5.5", and the picker opened with a pairing chosen. The lead's effort in the id ("Medium") is only the Thinking level it starts on: Devin's Thinking row sets the lead's effort (low to max), and the sidekick's effort is part of the sidekick's choice ("SWE-2 Medium" and "SWE-2 High" are two sidekicks).`,
  nowImg: 'img/now-picker-fusion-three.png',
  issues: [
    '118 rows for one feature; every pairing is a row to scroll past or hide.',
    'The names are cut where they differ: the sidekick is past the ellipsis.',
    '"Medium" in the name says nothing once Thinking is changed: the lead runs at Thinking\'s level.',
    'Search "fusion opus 5.5" lists 11 rows that all read "Fusion (Claude Opus 5.5…": the sidekick is past the cut (middle picture).',
    'With a pairing chosen (right picture), the picker still opens at the top of the list, 130 rows above it.',
  ],
  options: [
    {
      key: 'A', name: 'Today: one row per pairing', from: 'agentZ today (Devin\'s own list)',
      desc: 'Keep every id a row in Devin\'s order and name; hide the ones you don\'t use in Settings › Models, as you have.',
      good: 'Nothing to build; exactly what Devin sends, so a new pairing shows the day Devin adds it.', cost: 'The 118 rows and cut names stay; the only remedy is hiding, per account set.',
      mock: () => dfStage([[dfCard({
        items: dfTodayRows(DF_FIRST_FUSION, 10, DF_CURRENT_FUSION).map((row) => ({ name: row.name, current: row.current })),
        hover: 3, scrollbar: { top: 83, height: 15 },
        right: dfFusionRight('Fusion (Claude Opus 5.5 Medium + SWE-2 Medium)', [], { effort: 'Medium' }),
      }), 'Today · Devin · Account 4, scrolled to row 52 of 185']], { w: 496 + 48, h: 316 + 80 }),
    },
    {
      key: 'B', name: 'One Fusion row that opens a builder', from: 'new (a flyout like Mode\'s, two lists)',
      desc: 'The 118 rows become one row, "Fusion", where Devin\'s first pairing was, naming the current pairing in muted text, with ›. It opens a 404 px flyout beside the card: <b>Lead</b> (11, each with the effort it starts on) and <b>Sidekick</b> (11) side by side; a pick in either column applies at once and keeps the flyout open. Pairings Devin doesn\'t make are dimmed. Thinking stays the lead\'s effort.',
      good: 'The list is 68 rows; the whole pairing space is visible at once; the two roles are named.', cost: 'A new kind of flyout (two columns, 320 px tall, past the card\'s bottom). Search finds "Fusion" but not "Opus as lead" unless the builder\'s names are searched too.',
      mock: () => {
        const items = [...dfRowsBeforeFusion(5), { name: 'Fusion', suffix: 'Claude Opus 5.5 + SWE-2 High', chevron: true, current: true }, ...dfOlderRows(4)];
        const card = dfCard({ items, selected: 5, right: dfFusionRight('Fusion · Claude Opus 5.5 + SWE-2 High') });
        return dfStage([[dfWithFly(card, dfBuilder(), { top: 128 }), 'Fusion row selected, builder open']], { w: 496 + 8 + 404 + 48, h: 128 + 340 + 70 });
      },
    },
    {
      key: 'C', name: 'Leads in the list, the sidekick a setting', from: 'new (Speed\'s heading-and-row, round 7 D)',
      desc: 'A <b>"Fusion" heading</b> over 11 rows, one per lead ("Claude Opus 5.5", muted "+ SWE-2 High": the sidekick it will use). The right column gets a <b>Sidekick</b> heading and row above Mode, whose flyout lists the 11 sidekicks (dimmed where Devin has no pairing). Thinking is the lead\'s effort, as Devin has it. A lead row picks that lead with its last sidekick (topic 3).',
      good: 'The list keeps rows of models; "opus" finds Opus leading. The sidekick reads like Speed: a property of the run. 118 rows become 11.', cost: 'Sidekick adds 50 px to the right column: with 5 efforts, Speed scrolls below the fold. Starring a lead stars it with its sidekick at the time.',
      mock: () => {
        const leads = DF_LEADS.slice(0, 7).map((lead, index) => ({ name: lead.name, suffix: index === 0 ? '+ SWE-2 High' : index === 3 ? '+ SWE-2 Medium' : '+ SWE-2 High', current: index === 0 }));
        const items = [...dfRowsBeforeFusion(2), { heading: 'Fusion' }, ...leads];
        const card = dfCard({ items, selected: 2, right: dfFusionRight('Claude Opus 5.5 + SWE-2 High', [{ heading: 'Sidekick', value: 'SWE-2 High', open: true }]) });
        const fly = dfFlyout({ title: 'Sidekick', items: DF_SIDEKICKS.map((k) => ({ name: k.name, chosen: k.id === 'swe-2-high' })) });
        return dfStage([[dfWithFly(card, fly, { top: 196 }), 'Claude Opus 5.5 leading, Sidekick flyout open']], { w: 496 + 8 + 216 + 48, h: 196 + 330 + 70 });
      },
    },
    {
      key: 'D', name: 'One Fusion row; lead and sidekick both settings', from: 'Devin\'s own config (fusion is one family in preferred_family_models)',
      desc: 'Like B\'s single "Fusion" row, but its choices live in the right column: <b>Lead</b> and <b>Sidekick</b> headings with rows and flyouts, above Mode. Fusion is a model like any other in the list, and its pairing are its settings.',
      good: 'Matches how Devin itself thinks of it (one family, a preferred variant). One row; the flyouts are the ones we have.', cost: 'Two 50 px sections: with 5 efforts, Mode and Speed scroll out of view. Picking a lead is two clicks deep.',
      mock: () => {
        const items = [...dfRowsBeforeFusion(5), { name: 'Fusion', current: true }, ...dfOlderRows(4)];
        const card = dfCard({ items, selected: 5, right: dfFusionRight('Fusion', [{ heading: 'Lead', value: 'Claude Opus 5.5', open: true }, { heading: 'Sidekick', value: 'SWE-2 High' }]) });
        const fly = dfFlyout({ title: 'Lead', items: DF_LEADS.map((l) => ({ name: l.name, chosen: l.id === 'claude-opus-5-5-medium' })) });
        return dfStage([[dfWithFly(card, fly, { top: 196 }), 'Fusion selected, Lead flyout open']], { w: 496 + 8 + 216 + 48, h: 196 + 330 + 70 });
      },
    },
    {
      key: 'E', name: 'Your pairings, and a New Pairing row', from: 'new (favorites-like presets)',
      desc: 'Under a "Fusion" heading, only the pairings you have used or starred, each one row ("Claude Opus 5.5 + SWE-2 High"), then a "New pairing…" row that opens B\'s builder. Starring works per pairing, as today.',
      good: 'Short list of what you actually run; favorites and ⌘1–9 keep working per pairing.', cost: 'A pairing you haven\'t used is a builder away. Two ways in (rows and builder) to explain.',
      mock: () => {
        const items = [...dfRowsBeforeFusion(3), { heading: 'Fusion' },
          { name: 'Claude Opus 5.5', suffix: '+ SWE-2 High', current: true, fav: true },
          { name: 'GPT-6.3 Astra', suffix: '+ SWE-2 Medium' },
          { name: 'Claude Fable 5.2', suffix: '+ SWE-2.1 Medium' },
          { name: 'New pairing…', chevron: true, target: 'devin' },
          ...dfOlderRows(2)];
        return dfStage([[dfCard({ items, hover: 6, right: dfFusionRight('Claude Opus 5.5 + SWE-2 High') }), 'Three pairings used; New pairing… opens B\'s builder']], { w: 496 + 48, h: 316 + 80 });
      },
    },
  ],
});

// Topic 2: names without the effort words, by Devin's id grammar.
const dfFamilyName = (name) => dfStripEffortName(name);
const DF_TOP = DEVIN_MODELS.slice(0, 10);

TOPICS.push({
  id: 'families',
  section: 'Model list',
  title: 'Devin\'s other models: names, groups and variants',
  size: 'wide',
  rec: 'C',
  now: `The 67 other models show in Devin's order with Devin's names. Names mix the effort in for some ("SWE-2.1 Medium", "SWE-2 High", "SWE-2 Medium Priority", "GLM-5.2 High") and not others ("Claude Opus 5.5" is <code>claude-opus-5-5-medium</code>). As with fusion, the effort in an id is only the Thinking level it starts on: Devin keeps <code>swe-2-high</code> when Thinking is set to Max. A few are true variants: SWE-2, SWE-2.1 and SWE-2 Flash each have a "Priority" twin (no Speed row, other efforts), Claude Opus and Sonnet 4.6 come in plain, Thinking, 1M and Thinking 1M, and GLM-5.2 in plain and 1M. The last 16 rows, after the fusion block, are older models. Devin's efforts differ per model: SWE-2 offers Medium–Max, SWE-2.1 Low–Max, GLM-5.2 None/High/Max, Gemini 4 Neon Low–XHigh, Claude Opus 4.6 none.`,
  nowImg: 'img/now-picker-top.png',
  issues: [
    '"SWE-2 High" with Thinking on Max reads as two efforts.',
    'No groups: makers interleave (SWE, Claude, GPT, Gemini, Kimi, GLM, Claude again…).',
    'Older models sit after the 118 fusion rows, unlabeled.',
  ],
  options: [
    {
      key: 'A', name: 'Today: Devin\'s names and order', from: 'agentZ today',
      desc: 'Every id a row, named and ordered as Devin sends it.',
      good: 'Exactly Devin\'s.', cost: 'The effort words that disagree with Thinking stay; no groups.',
      mock: () => dfStage([[dfCard({ items: DF_TOP.map(([id, name]) => ({ name, current: id === 'claude-opus-5-5-medium' })), selected: 8, right: dfFusionRight('Claude Opus 5.5') }), 'Today · top of Devin\'s list']], { w: 496 + 48, h: 316 + 80 }),
    },
    {
      key: 'B', name: 'Names without the effort', from: 'new (Devin\'s CLI names its families this way: swe-2, gpt-5.6-sol)',
      desc: 'Drop a trailing effort word ("Medium", "High", "High Thinking") from a Devin model\'s name when the id ends in that effort: "SWE-2.1", "SWE-2", "SWE-2 Priority", "GPT-6.2 Sol". "GLM-5.2 High" keeps its name: its id, <code>glm-5-2</code>, names no effort. Thinking shows the effort. Rows and order stay Devin\'s.',
      good: 'One effort on screen, Thinking\'s. Tiny change, Devin-only.', cost: 'Relies on Devin\'s ids ending in the effort the name repeats; checked against all 67 today, but a new naming would show names as Devin sends them again.',
      mock: () => dfStage([[dfCard({ items: DF_TOP.map(([id, name]) => ({ name: dfFamilyName(name), current: id === 'claude-opus-5-5-medium' })), selected: 8, right: dfFusionRight('Claude Opus 5.5') }), 'B · top of the list']], { w: 496 + 48, h: 316 + 80 }),
    },
    {
      key: 'C', name: 'B, grouped by maker, older models last', from: 'agentZ\'s group headings ("Older models", round 7)',
      desc: 'B\'s names under 22 px headings by the name\'s first word, in Devin\'s order of first appearance: <b>SWE</b> (Adaptive with it), <b>Claude</b>, <b>GPT</b>, <b>Gemini</b>, <b>Other</b> (Kimi, GLM, Grok, Muse, Ergo, Nemotron, DeepSeek: makers with fewer than three), then <b>Fusion</b> (topic 1), then the 16 models Devin lists after fusion under <b>Older models</b>.',
      good: 'Finding a maker\'s model is scanning one group; older ones stop mixing in.', cost: 'agentZ orders Devin\'s models (stable groups, Devin\'s order inside). "Older" is Devin\'s position, not a flag Devin sends.',
      mock: () => {
        const group = (prefix) => DF_PLAIN.slice(0, DF_FIRST_FUSION).filter(([id, name]) => name.startsWith(prefix));
        const swe = [['adaptive', 'Adaptive'], ...group('SWE')];
        const claude = group('Claude');
        const gpt = group('GPT');
        const rows = (list) => list.map(([id, name]) => ({ name: dfFamilyName(name), current: id === 'claude-opus-5-5-medium' }));
        const top = dfCard({ items: [{ heading: 'SWE' }, ...rows(swe)], right: dfFusionRight('Claude Opus 5.5') });
        const lower = dfCard({ items: [{ heading: 'Claude' }, ...rows(claude).slice(0, 5), { heading: 'GPT' }, ...rows(gpt).slice(0, 3)], selected: 1, right: dfFusionRight('Claude Opus 5.5') });
        return dfStage([[top, 'C · top'], [lower, 'C · scrolled to Claude and GPT']], { w: 2 * 496 + 28 + 48, h: 316 + 80 });
      },
    },
    {
      key: 'D', name: 'Variants as a setting', from: 'Devin\'s CLI (preferred_family_models: a family, a preferred variant)',
      desc: 'B\'s names, but a family is one row: "SWE-2.1" for SWE-2.1 and SWE-2.1 Priority, "Claude Opus 4.6" for its four. The right column gets a <b>Variant</b> heading and row ("Standard ›", flyout Standard · Priority; or Plain · Thinking · 1M · Thinking 1M). 67 rows become 57.',
      good: 'One row per model; the tier or context is chosen like Speed.', cost: 'agentZ has to parse Devin\'s names ("Priority", "Thinking", "1M") into variants, which Devin may rename any release; 10 rows saved.',
      mock: () => {
        const items = [{ name: 'Adaptive' }, { name: 'SWE-2.1', current: true }, { name: 'SWE-2' }, { name: 'SWE-2 Flash' }, { name: 'Claude Fable 5.2' }, { name: 'Claude Opus 5.5' }, { name: 'GPT-6.3 Astra' }, { name: 'GPT-6.2 Astra' }, { name: 'GPT-6 Astra' }];
        const card = dfCard({ items, selected: 1, right: { model: 'SWE-2.1', efforts: ['Low', 'Medium', 'High', 'XHigh', 'Max'], effort: 'Medium', sections: [{ heading: 'Variant', value: 'Standard', open: true }, { heading: 'Mode', value: 'Bypass Permissions' }] } });
        const fly = dfFlyout({ title: 'Variant', items: [{ name: 'Standard', chosen: true, desc: 'Speed: Standard or Ultrafast' }, { name: 'Priority', desc: 'No Speed setting' }] });
        return dfStage([[dfWithFly(card, fly, { top: 196 }), 'SWE-2.1 with its Variant flyout open']], { w: 496 + 8 + 216 + 48, h: 316 + 80 });
      },
    },
    {
      key: 'E', name: 'Families that unfold', from: 'Zed\'s outline disclosure rows',
      desc: 'A family with variants is one row with ▸ and a count; clicking ▸ unfolds its variants indented below it. B\'s names.',
      good: 'Variants stay rows (searchable, starrable) without crowding the list.', cost: 'A third row kind in the list; keyboard needs ←/→ to fold. Same name parsing as D.',
      mock: () => {
        const items = [{ name: 'Adaptive' }, { name: 'SWE-2.1', disclosure: 'open', count: '2', current: true }, { name: 'Priority', indent: true, disclosureSpace: true }, { name: 'SWE-2', disclosure: 'closed', count: '2' }, { name: 'SWE-2 Flash', disclosure: 'closed', count: '2' }, { name: 'Claude Fable 5.2', disclosureSpace: true }, { name: 'Claude Opus 5.5' }, { name: 'GPT-6.3 Astra' }, { name: 'GPT-6.2 Astra' }];
        return dfStage([[dfCard({ items, selected: 1, right: { model: 'SWE-2.1', efforts: ['Low', 'Medium', 'High', 'XHigh', 'Max'], effort: 'Medium', sections: [{ heading: 'Mode', value: 'Bypass Permissions' }, { heading: 'Speed', value: 'Standard' }] } }), 'SWE-2.1 unfolded']], { w: 496 + 48, h: 316 + 80 });
      },
    },
  ],
});

TOPICS.push({
  id: 'chip',
  section: 'Composer',
  title: 'The chip with a fusion pairing',
  size: 'wide',
  rec: 'B',
  now: 'The who-answers chip reads "{model name} · {effort}", truncated at the end only when the footer is too narrow. With a fusion pairing it reads "Fusion (Claude Opus 5.5 Medium + SWE-2 High) · High": about 350 px, the whole footer\'s left half in a 560 px window (picture), and in a narrower composer (a split pane) it ends in "…" before the sidekick. "Medium" is the lead\'s starting effort; it runs at "High".',
  nowImg: 'img/now-chip-fusion.png',
  issues: ['350 px for one chip; in a narrow pane the sidekick, the part that differs between pairings, is what gets cut.', 'Two efforts for one lead: "Medium" and "High".'],
  options: [
    {
      key: 'A', name: 'Today: Devin\'s name', from: 'agentZ today',
      desc: 'The model\'s name as Devin sends it, then the effort, truncated at the end.',
      good: 'Nothing to build.', cost: 'Cut before the sidekick; "Medium · High".',
      mock: () => dfStage([[dfComposer({ chipMax: 380, model: 'Fusion (Claude Opus 5.5 Medium + SWE-2 High)', rest: ' · High' }), '560 px composer'], [dfComposer({ w: 420, chipMax: 220, model: 'Fusion (Claude Opus 5.5 Medium + SWE-2 High)', rest: ' · High' }), 'Narrow composer']], { w: 560 + 420 + 28 + 48, h: 160 }),
    },
    {
      key: 'B', name: 'Lead, then the sidekick muted', from: 'agentZ chip\'s muted rest ("· High")',
      desc: '"Claude Opus 5.5" in text color, then muted "+ SWE-2 High · High". When it narrows, the muted rest is cut first, as today.',
      good: 'Reads as the pairing; the lead (what talks to you) is never cut first.', cost: 'Long: about 230 px at 12 px.',
      mock: () => dfStage([[dfComposer({ chipMax: 380, model: 'Claude Opus 5.5', rest: ' + SWE-2 High · High' }), '560 px composer'], [dfComposer({ w: 420, chipMax: 220, model: 'Claude Opus 5.5', rest: ' + SWE-2 High · High' }), 'Narrow composer']], { w: 560 + 420 + 28 + 48, h: 160 }),
    },
    {
      key: 'C', name: 'A fusion mark, the lead and effort', from: 'new',
      desc: 'A 12 px fusion glyph (two joined circles) after the agent icon, then "Claude Opus 5.5 · High". The tooltip and the picker name the sidekick.',
      good: 'As short as a plain model.', cost: 'The sidekick is hidden until you hover or open the picker; a new glyph to learn.',
      mock: () => dfStage([[dfComposer({ chipMax: 380, model: 'Claude Opus 5.5', rest: ' · High', badge: dfSvg(DF_PATHS.fusion, 12, MP6C.accent) }), '560 px composer'], [dfComposer({ w: 420, chipMax: 220, model: 'Claude Opus 5.5', rest: ' · High', badge: dfSvg(DF_PATHS.fusion, 12, MP6C.accent) }), 'Narrow composer']], { w: 560 + 420 + 28 + 48, h: 160 }),
    },
    {
      key: 'D', name: 'Short names: "Opus 5.5 + SWE-2"', from: 'agentZ\'s Claude Agent chip ("Opus 5.5")',
      desc: 'The maker\'s word and the sidekick\'s effort dropped: "Opus 5.5 + SWE-2 · High".',
      good: 'Short and still names both.', cost: 'SWE-2 Medium and SWE-2 High read the same; dropping "Claude"/"GPT" needs a maker list.',
      mock: () => dfStage([[dfComposer({ chipMax: 380, model: 'Opus 5.5', rest: ' + SWE-2 · High' }), '560 px composer'], [dfComposer({ w: 420, chipMax: 220, model: 'Opus 5.5', rest: ' + SWE-2 · High' }), 'Narrow composer']], { w: 560 + 420 + 28 + 48, h: 160 }),
    },
  ],
});
