// Model picker topics: usage per pool in the models list, and what the rail's % means.

const upRail = (selected, values = {}) => ({
  html: [
    upRailTab({ mark: upStar }),
    upRailTab({ mark: upLogo('claude', 16), value: values.claude ?? '28%', on: selected === 'claude' }),
    upRailTab({ mark: upLogo('antigravity', 16), value: values.antigravity ?? '50%', on: selected === 'antigravity', sub: values.agySub }),
    upRailTab({ mark: upAvatar(UP.devin.accounts[0], 16), value: '<span style="color:var(--del)">4%</span>' }),
    upRailTab({ mark: upAvatar(UP.devin.accounts[1], 16), value: '<span style="color:var(--ph)">Sun</span>' }),
  ].join(''),
});

const upPct = (left, pace) => `<span style="font-size:11px;color:${left <= 10 ? 'var(--del)' : left <= 20 || pace ? 'var(--warn)' : 'var(--mu)'};white-space:nowrap">${left}%</span>`;
const upAgyModels = { gemini: ['Gemini 3 Pro', 'Gemini 3 Flash'], other: ['Claude Opus 4.6', 'GPT-OSS 120B'] };

TOPICS.push({
  id: 'picker-pool', section: 'Model picker', title: 'Usage per pool in the models list',
  size: 'wide', rec: 'A',
  now: 'The models list has no usage at all. The rail’s tab shows one % per agent or account, the window the Usage setting picks from the first pool: Antigravity’s tab says 78% (Gemini’s 5-hour) while Claude Opus 4.6, whose Claude and GPT pool has 50% weekly left, is selected. Claude’s Fable row says nothing about Weekly · Fable.',
  nowImg: 'img/now-picker-antigravity.jpg',
  issues: ['You can’t tell before picking a model whether its pool has room.'],
  options: [
    { key: 'A', name: 'Pool headings with their %, only when there are pools', from: 'new, the panel’s pool (topic 3) in the list',
      desc: 'An agent with several pools groups its models under a quiet heading per pool with that pool’s tightest window: “Gemini Models  5h 78% · Wk 34%”, “Claude and GPT models  5h 100% · Wk 50%”. Claude (one pool) has no headings; Fable’s own window shows as a % at the end of Fable’s row. Same tiers and colors as the panel.',
      good: 'Reads once per pool, not per row; agents with one pool look as today.',
      cost: 'Reorders Antigravity’s models by pool.',
      mock: () => upPicker({ rail: upRail('antigravity'), models: `${upGroupHead('Gemini Models', `5h ${upPct(78, true)} · Wk ${upPct(34)}`)}${upAgyModels.gemini.map((m) => upModelRow(m)).join('')}${upGroupHead('Claude and GPT models', `5h ${upPct(100)} · Wk ${upPct(50)}`)}${upAgyModels.other.map((m, i) => upModelRow(m, { on: i === 0 })).join('')}`, h: 440 }) },
    { key: 'B', name: 'A % on every model row', from: 'model-picker-3 topic 2 C (the rail’s pill) on rows',
      desc: 'Each model row ends with its pool’s tightest % (“50%”), in the tier color; Fable shows its own window’s.',
      good: 'Answer right beside the model you’re about to pick.',
      cost: 'The same number repeats on every row of a pool.',
      mock: () => upPicker({ rail: upRail('antigravity'), models: [...upAgyModels.gemini.map((m) => upModelRow(m, { right: upPct(34) })), ...upAgyModels.other.map((m, i) => upModelRow(m, { on: i === 0, right: upPct(50) }))].join(''), h: 400 }) },
    { key: 'C', name: 'A usage strip above Effort for the hovered model', from: 't3-clawd inline Effort card',
      desc: 'Between the list and Effort, a strip shows the pool of the model under the cursor (or the selected one) as two of the panel’s meter rows: 5-hour and Weekly with resets.',
      good: 'Full detail, exactly the panel’s rows.',
      cost: 'Changes as you hover; adds 60 px to the picker.',
      mock: () => upPicker({ rail: upRail('antigravity'), models: [...upAgyModels.gemini, ...upAgyModels.other].map((m, i) => upModelRow(m, { on: i === 2 })).join(''), below: `<div style="border-top:1px solid var(--b);padding:4px 0">${upHeading('Claude and GPT models')}${upAgyPool(1).windows.map((w) => upMeter(w.label, w.left, { value: `${w.left}% · ${w.reset}` })).join('')}</div>`, h: 500 }) },
    { key: 'D', name: 'Tooltip on hover only', from: 'Zed model selector tooltips',
      desc: 'The list stays as today; hovering a model shows a tooltip with its pool’s windows and resets.',
      good: 'No visual change.',
      cost: 'Hidden until hover; slow to compare.',
      mock: () => upPicker({ rail: upRail('antigravity'), models: [...upAgyModels.gemini, ...upAgyModels.other].map((m, i) => upModelRow(m, { on: i === 2 })).join('') + csTip('Claude and GPT models · 5-hour 100% · Weekly 50% (resets in 6d 2h)', 'left:120px;top:150px'), h: 400 }) },
  ],
});

TOPICS.push({
  id: 'picker-rail', section: 'Model picker', title: 'What the rail tab’s % means',
  size: 'medium', rec: 'A',
  now: 'Each rail tab shows the agent or account’s icon and one %, the window the Usage setting picks (by default 5-hour unless a longer one is used up), always from the first pool, in red under 10% and as the reset day (“Dec 13”) when used up. Claude’s tab says 63% though Weekly has 28%.',
  nowImg: 'img/now-picker-claude.jpg',
  options: [
    { key: 'A', name: 'The tightest window of the pool in use', from: 'the panel’s pool (topic 3), Usage sheet’s tightest window',
      desc: 'The tab shows the lowest % among the windows that limit its current model: for the thread’s tab, the selected model; for the others, the model that account would start on. Claude reads 28% (Weekly), Antigravity on Opus reads 50%. Same tiers and colors as the panel; used up keeps the reset day.',
      good: 'The tab and the panel always agree, and it’s the number that stops you.',
      cost: 'Changes when you switch model within an agent.',
      mock: () => upPicker({ rail: upRail('claude', { claude: '28%', antigravity: '50%' }), models: upClaudeModels(), h: 380, w: 440 }) },
    { key: 'B', name: 'The tightest window of any pool', from: 'Usage sheet’s pooled header',
      desc: 'The lowest % across all of the account’s windows, whatever the model: Antigravity reads 34% (Gemini weekly) even on Opus.',
      good: 'Stable; warns about any pool.',
      cost: 'Can disagree with the panel.',
      mock: () => upPicker({ rail: upRail('claude', { claude: '28%', antigravity: '34%' }), models: upClaudeModels(), h: 380, w: 440 }) },
    { key: 'C', name: 'Two numbers: 5-hour over Weekly', from: 'new',
      desc: 'The tab shows both windows stacked (“63%” over “28%”), for the pool in use.',
      good: 'Both windows, like the panel.',
      cost: 'A busy rail; tabs get taller.',
      mock: () => upPicker({ rail: { html: [upRailTab({ mark: upStar }), upRailTab({ mark: upLogo('claude', 16), value: '63%', sub: 'wk 28%', on: true }), upRailTab({ mark: upLogo('antigravity', 16), value: '100%', sub: 'wk 50%' }), upRailTab({ mark: upAvatar(UP.devin.accounts[0], 16), value: '<span style="color:var(--del)">4%</span>', sub: 'wk' })].join('') }, models: upClaudeModels(), h: 380, w: 440 }) },
    { key: 'D', name: 'A small ring instead of a number', from: 'Zed context ring',
      desc: 'Each tab’s icon sits in a ring of the pool’s tightest window; the % shows on hover.',
      good: 'Calm; quick sense of “room / no room”.',
      cost: 'No exact number without hovering.',
      mock: () => upPicker({ rail: { html: [upRailTab({ mark: upStar }), ...[['claude', 28, true], ['antigravity', 50], ['devin', 4]].map(([a, l, on]) => upRailTab({ on, mark: `<span style="position:relative;display:inline-grid;place-items:center">${upRing(l, 30, 3)}<span style="position:absolute">${a === 'devin' ? upAvatar(UP.devin.accounts[0], 14) : upLogo(a, 14)}</span></span>` }))].join('') }, models: upClaudeModels(), h: 380, w: 440 }) },
  ],
});

// Claude's models as the picker lists them, Fable with its own window's %.
function upClaudeModels() {
  return [['Opus 5.5', true], ['Sonnet 5.5'], ['Fable 5.2', false, upPct(93)], ['Haiku 5.5']].map(([m, on, right]) => upModelRow(m, { on, agent: 'claude', right: right || '' })).join('');
}
