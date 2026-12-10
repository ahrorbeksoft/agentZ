// Topics 2–8, drawn on topic 1's pick C: the chip opens a short menu (favorites, then every
// agent or account), an agent's models open beside it, and a model's effort beside that.

const MP_C_NOW = 'Decided in topic 1: the chip opens a short menu of favorites and agents; hovering an agent opens its models beside it, and the effort levels beside a model. Today’s picker (the image) is one menu of the thread’s agent’s models, with a separate agent picker.';
const MP_CLAUDE = MP_AGENTS[0];

// 2. Accounts.
TOPICS.push({
  id: 'accounts', section: 'The picker', title: 'An agent with several accounts',
  size: 'wide', rec: 'A',
  now: `${MP_C_NOW} The agent picker lists each account of an agent with several (Devin · Work, Devin · Personal, …) with its usage. Threads on such an agent show its logo in white on the account’s color, every account the first included.`,
  nowImg: 'img/now-picker.png',
  options: [
    {
      key: 'A', name: 'Each account its own row', from: 'agentZ’s agent picker today',
      desc: 'The first menu lists every account of an agent with several as its own row (“Devin · Work”, its logo white on the account’s color) with its usage left at the right (red under 10%, the reset date when it’s used up, dimmed); its models open beside it.',
      good: 'Account and model in one move; usage in sight as you choose.', cost: 'Three Devin accounts are three rows.',
      mock: () => mpCascadeScene([{ w: 250, rows: mpFirstMenu({ hl: 'devin:work' }) }, { w: 210, rows: mpModelsMenu('devin', { account: 'work', hl: 'SWE-2.1', current: 'Claude Opus 5.5' }) }, { w: 140, rows: mpEffortMenu('High') }]),
    },
    {
      key: 'B', name: 'One row per agent, its accounts beside it', from: 'macOS cascading menus, one level more',
      desc: 'The first menu has one row per agent; Devin’s opens its accounts (each with its usage), and an account opens its models.',
      good: 'A short first menu.', cost: 'One more menu to reach a model.',
      mock: () => mpCascadeScene([{ w: 210, rows: mpFirstMenu({ hl: 'devin', perAccount: false }) }, { w: 200, rows: [{ label: 'Devin' }, ...['work', 'personal', 'side'].map((account, index) => ({ ...mpAccountRow('devin', account, { hl: index === 0 }), html: `${mpSquare('devin', account, 15)}${MP_ACCOUNTS[account].name}` }))] }, { w: 200, rows: mpModelsMenu('devin', { account: 'work', hl: 'SWE-2.1', sub: false }) }]),
    },
    {
      key: 'C', name: 'Auto: the account with the most left', from: 'agentZ’s delegate_task (accounts with the most usage left)',
      desc: 'As B, but Devin’s accounts start with “Auto · most left”, the default: the thread runs on the account with the most usage left as each turn starts, and moves on when one runs out. Picking an account pins it.',
      good: 'You stop thinking about accounts.', cost: 'A thread can move between accounts (and their sessions) without you picking it.',
      mock: () => mpCascadeScene([{ w: 210, rows: mpFirstMenu({ hl: 'devin', perAccount: false }) }, { w: 210, rows: [{ html: `${ic('check', 'xs')}Auto · most left`, hl: true, sub: true, kb: 'Work' }, '—', ...['work', 'personal', 'side'].map((account) => ({ ...mpAccountRow('devin', account), html: `${mpSquare('devin', account, 15)}${MP_ACCOUNTS[account].name}` }))] }, { w: 200, rows: mpModelsMenu('devin', { account: 'work', hl: 'SWE-2.1', sub: false }) }]),
    },
  ],
});

// 3. Effort, speed and the other settings, each in its own submenu.
TOPICS.push({
  id: 'effort', section: 'The picker', title: 'Effort, Fast and the other settings',
  size: 'wide', rec: 'A',
  now: `${MP_C_NOW} Today the effort is a row at the menu’s end whose levels open beside it, and the model’s on/off settings (Fast mode, Ultracode) are switch rows under it.`,
  nowImg: 'img/now-picker.png',
  options: [
    {
      key: 'A', name: 'A model’s effort beside it; its other settings at the end of its menu', from: 'topic 1 C, with the model’s settings where they belong',
      desc: 'Hovering a model opens its effort levels beside it (a click on the model keeps its current effort). The agent’s menu ends with the thread’s other settings, each a row with its own submenu: Speed (Standard / ⚡ Fast), and any on/off setting (Ultracode) as a switch row. Manage Models… last.',
      good: 'Model and effort in one sweep; the rest stays out of the way.', cost: 'Speed is one hover deeper than a switch.',
      mock: () => mpCascadeScene([{ w: 230, rows: mpFirstMenu({ hl: 'claude' }) }, { w: 210, rows: mpModelsMenu('claude', { hl: 'Opus 5.5', current: 'Opus 5.5', extra: ['—', { html: `${ic('zap', 'xs')}Speed`, sub: true, kb: 'Standard' }, { html: `Ultracode<span class="grow"></span>${puSwitch(false)}` }, '—', { html: `${ic('settings', 'xs')}Manage Models…` }] }) }, { w: 140, rows: mpEffortMenu('High') }]),
    },
    {
      key: 'B', name: 'Effort, Speed and Settings as rows of the first menu', from: 'macOS menus (each setting its own submenu)',
      desc: 'Models open from the agent without effort. The first menu ends with the thread’s current choices, each its own row and submenu: “Effort · High ›”, “Speed · Standard ›”, “Ultracode · Off ›”.',
      good: 'Each setting in its own place; the models menu stays plain.', cost: 'Changing model and effort are two trips.',
      mock: () => mpCascadeScene([{ w: 240, rows: mpFirstMenu({ hl: 'effort', extra: ['—', { html: 'Effort', sub: true, kb: 'High', hl: true }, { html: `${ic('zap', 'xs')}Speed`, sub: true, kb: 'Standard' }, { html: 'Ultracode', sub: true, kb: 'Off' }] }) }, { w: 140, rows: mpEffortMenu('High') }]),
    },
    {
      key: 'C', name: 'Effort in the model’s row', from: 'Codex’s /model effort segments',
      desc: 'No third menu: each model row in the agent’s menu ends with its effort (“High”), and ← / → or a click on it steps the level. Speed and Ultracode at the menu’s end as switch rows.',
      good: 'Two menus at most.', cost: 'Stepping through five levels in a row is slower than picking.',
      mock: () => mpCascadeScene([{ w: 230, rows: mpFirstMenu({ hl: 'claude' }) }, { w: 250, rows: mpModelsMenu('claude', { hl: 'Opus 5.5', current: 'Opus 5.5', sub: false, extra: ['—', { html: `${ic('zap', 'xs')}Fast mode<span class="grow"></span>${puSwitch(false)}` }, { html: `Ultracode<span class="grow"></span>${puSwitch(false)}` }] }).map((row, index) => (index < 4 ? { ...row, kb: `<span class="row g1">‹ ${index === 0 ? 'High' : 'Medium'} ›</span>` } : row)) }]),
    },
  ],
});

// 4. Searching across agents.
TOPICS.push({
  id: 'search', section: 'The picker', title: 'Searching every agent’s models',
  size: 'wide', rec: 'A',
  now: `${MP_C_NOW} C as drawn has no search; today’s menu searches the thread’s agent’s models (fuzzy, accents ignored).`,
  nowImg: 'img/now-picker.png',
  options: [
    {
      key: 'A', name: 'A search field on top of the first menu', from: 'today’s search, across every agent',
      desc: 'The first menu starts with “Search models…”, focused as it opens; typing turns the menu into one flat list of every agent’s matching models, each with its agent’s mark (and account), Up/Down/Enter to pick.',
      good: 'Type “neon” and pick it on any agent.', cost: 'One more row in the first menu.',
      mock: () => mpCascadeScene([{ w: 270, rows: [mpSearchRow('opus'), '—', mpFavRow({ agent: 'claude', model: 'Opus 5.5' }, { hl: true, extra: `<span class="xs" style="color:var(--ph);margin-left:4px">Claude Agent</span>` }), ...['work', 'personal'].map((account) => mpFavRow({ agent: 'devin', account, model: 'Claude Opus 5.5' }, { extra: `<span class="xs" style="color:var(--ph);margin-left:4px">${MP_ACCOUNTS[account].name}</span>` })), mpFavRow({ agent: 'antigravity', model: 'Claude Opus 5.5' }, { extra: '<span class="xs" style="color:var(--ph);margin-left:4px">Antigravity</span>' })] }]),
    },
    {
      key: 'B', name: 'Type to search, no field', from: 'macOS menus’ type-to-select',
      desc: 'The menus look as drawn; typing while one is open shows the query in a small strip over the menu and filters to matches, as A’s list.',
      good: 'The menu stays short until you type.', cost: 'Nothing says you can type.',
      mock: () => mpCascadeScene([{ w: 270, rows: [{ html: `<span class="xs" style="color:var(--ph)">Searching:</span><span style="color:var(--t)">neon</span>` }, '—', mpFavRow({ agent: 'antigravity', model: 'Gemini 4 Neon' }, { hl: true, extra: '<span class="xs" style="color:var(--ph);margin-left:4px">Antigravity</span>' }), mpFavRow({ agent: 'devin', account: 'work', model: 'Gemini 4 Neon' }, { extra: '<span class="xs" style="color:var(--ph);margin-left:4px">Work</span>' })] }]),
    },
    {
      key: 'C', name: 'No search', from: 'topic 1 C as drawn',
      desc: 'The menus only; models are found by their agent.',
      good: 'Simplest.', cost: 'Finding a model means knowing which agent has it.',
      mock: () => mpCascadeScene([{ w: 230, rows: mpFirstMenu({ hl: 'claude' }) }, { w: 200, rows: mpModelsMenu('claude', { hl: 'Opus 5.5', current: 'Opus 5.5' }) }]),
    },
  ],
});

// 5. Keys.
TOPICS.push({
  id: 'keys', section: 'The picker', title: 'Keys',
  size: 'medium', rec: 'A',
  now: '⌥⌘/ (Ctrl-Alt-/ on Linux) opens the model menu and ⌥⇥ moves the thread to its agent’s next favorite (Zed’s, model-visibility topic 12 A). Up, Down and Enter pick in the menu.',
  nowImg: 'img/now-picker.png',
  options: [
    {
      key: 'A', name: 'Zed’s, across agents, plus number keys', from: 'Zed’s ToggleModelSelector and CycleFavoriteModels, t3code’s modelPicker.jump',
      desc: '⌥⌘/ opens the first menu; ⌘1–⌘9 pick the favorite with that number (shown at its row’s end); ⌥⇥ cycles through every favorite, across agents. → opens a submenu, ← closes it, Enter picks.',
      good: 'Two keys to any favorite, any agent.', cost: '⌥⇥ can switch agent, which hands the thread over from the next message.',
      mock: () => mpCascadeScene([{ w: 250, rows: mpFirstMenu({ hl: 'fav1' }) }]),
    },
    {
      key: 'B', name: 'As today, this agent’s favorites only', from: 'agentZ today',
      desc: '⌥⌘/ opens the first menu with the thread’s agent highlighted; ⌥⇥ cycles only its favorites; no number keys.',
      good: 'A key never changes the agent.', cost: 'Another agent’s favorite takes the mouse or arrows.',
      mock: () => mpCascadeScene([{ w: 230, rows: mpFirstMenu({ hl: 'claude', jumps: false }) }, { w: 200, rows: mpModelsMenu('claude', { hl: 'Opus 5.5', current: 'Opus 5.5' }) }]),
    },
  ],
});

// 6. Favorites, global.
TOPICS.push({
  id: 'favorites', section: 'Favorites', title: 'Favorites across agents',
  size: 'wide', rec: 'A',
  now: 'Favorites are each agent’s own (the model-visibility round’s topic 11, as Zed): the picker lists only the thread’s agent’s. You want them global now, as t3code’s are: picking one switches the agent.',
  nowImg: 'img/now-picker.png',
  options: [
    {
      key: 'A', name: 'An agent and a model, on top of the first menu', from: 't3code’s favorites (provider instance + model)',
      desc: 'A favorite is an agent with a model (and the account, for an agent with several): its row in Favorites has the agent’s mark and the model’s name. Picking another agent’s switches the thread to it from your next message, with the handoff (last round’s topic 4); hovering it opens its effort levels.',
      good: 'Exactly what runs; one click to Devin’s Opus or Antigravity’s Neon.', cost: 'The same model on two agents is two favorites.',
      mock: () => mpCascadeScene([{ w: 250, rows: mpFirstMenu({ hl: 'fav2' }).map((row) => (row && row.hl ? { ...row, sub: true } : row)) }, { w: 140, rows: mpEffortMenu('High', ['Low', 'Medium', 'High']) }]),
    },
    {
      key: 'B', name: 'A model, whichever agent runs it', from: 'new',
      desc: 'A favorite is a model by name (“Claude Opus 5.5”); its row shows the marks of the agents that offer it. Picking it keeps the thread’s agent when that has the model, otherwise takes the one with the most usage left; hovering opens the agents to choose one.',
      good: 'Fewer favorites; follows your usage.', cost: 'Which agent runs it isn’t obvious; the same model named differently per agent needs matching.',
      mock: () => mpCascadeScene([{ w: 260, rows: [{ label: 'Favorites' }, ...[['Claude Opus 5.5', [['claude'], ['devin', 'work'], ['antigravity']]], ['Gemini 4 Neon', [['antigravity'], ['devin', 'work']]], ['GPT-6.1 Sol', [['codex']]]].map(([model, marks], index) => ({ html: `${model}<span class="grow"></span><span class="row" style="gap:3px">${marks.map(([agent, account]) => mpMark(agent, account, 11)).join('')}</span>`, hl: index === 0, sub: true, kb: `⌘${index + 1}` })), '—', ...MP_AGENTS.map((agent) => mpAgentRow(agent, { left: agent.accounts ? undefined : MP_USAGE[agent.id] }))] }, { w: 210, rows: [{ html: `${mpMark('claude')}Claude Agent`, hl: true, kb: '86%' }, { html: `${mpMark('devin', 'work')}Devin · Work`, kb: '6%', kbColor: 'var(--del)' }, { html: `${mpMark('antigravity')}Antigravity`, kb: '65%' }] }]),
    },
    {
      key: 'C', name: 'A saved setup: agent, account, model and effort', from: 'new (t3code’s favorites with traits)',
      desc: 'As A, but a favorite keeps the effort and speed too (“Opus 5.5 · High”, “SWE-2.1 · Max”): picking one sets all of them, so favorites need no third menu.',
      good: 'One click to a whole setup.', cost: 'More favorites; changing a favorite’s effort means starring again.',
      mock: () => mpCascadeScene([{ w: 280, rows: [{ label: 'Favorites' }, ...MP_FAVORITES.map((fav, index) => mpFavRow({ ...fav, model: `${fav.model} · ${['High', 'Max', 'High', 'Medium'][index]}` }, { hl: index === 1, jump: `⌘${index + 1}` })), '—', ...MP_AGENTS.slice(0, 2).map((agent) => mpAgentRow(agent, { left: MP_USAGE[agent.id] }))] }]),
    },
  ],
});

// 7. Starring.
TOPICS.push({
  id: 'star', section: 'Favorites', title: 'How you star a model',
  size: 'medium', rec: 'A',
  now: 'You star models only in Settings › Agents › Models (the model-visibility round’s topic 9); the picker shows favorites but has no star.',
  nowImg: 'img/now-picker.png',
  options: [
    {
      key: 'A', name: 'A star in the models menu, on hover', from: 't3code’s ModelListRow',
      desc: 'Each model row in an agent’s menu ends with a star: filled (amber) on favorites, shown on hover on the others (“Add to favorites”). In Favorites, hovering a row shows a filled star to remove it. Settings keeps its stars.',
      good: 'Star what you just used without leaving the picker.', cost: 'A star under the pointer can be hit by mistake.',
      mock: () => mpCascadeScene([{ w: 230, rows: mpFirstMenu({ hl: 'claude' }) }, { w: 210, rows: mpModelsMenu('claude', { hl: 'Sonnet 5.5', current: 'Opus 5.5', starHover: 'Sonnet 5.5' }) }]) ,
    },
    {
      key: 'B', name: 'Only in Settings, as decided before', from: 'agentZ today (model-visibility topic 9 C)',
      desc: 'The picker lists favorites but has no stars; you star them in Settings (topic 8’s place).',
      good: 'A calm picker.', cost: 'A trip to Settings for every favorite.',
      mock: () => mpCascadeScene([{ w: 230, rows: mpFirstMenu({ hl: 'claude' }) }, { w: 200, rows: mpModelsMenu('claude', { hl: 'Sonnet 5.5', current: 'Opus 5.5', fav: false }) }]),
    },
  ],
});

// 8. Where favorites are managed.
TOPICS.push({
  id: 'manage', section: 'Favorites', title: 'Where you order and manage favorites',
  size: 'wide', rec: 'A',
  now: 'Each agent’s Settings › Agents › Models tab lists its models in Favorites, All and Hidden from picker, with a grip to reorder, a star and a Shown switch (model-visibility topics 1, 7, 8). With favorites global, their order is across agents.',
  nowImg: 'img/now-picker.png',
  options: [
    {
      key: 'A', name: 'A Favorites list on Settings › Agents', from: 't3code’s Settings favorites with agentZ’s Models tabs',
      desc: 'Settings › Agents starts with Favorites: every favorite with its mark and agent, a grip to reorder (the order of the menu and of ⌘1–⌘9) and × to remove. Each agent’s Models tab keeps its stars, hiding and order of its own models.',
      good: 'One place for the global order; hiding stays per agent.', cost: 'Favorites and hiding live on two pages.',
      mock: () => csSettingsPage('Agents', mpGroups([['Favorites', MP_FAVORITES.map((fav, index) => `<div class="row g2" style="height:34px;border-bottom:1px solid var(--bv);font-size:13px">${ic('grip', 'xs mu')}${mpMark(fav.agent, fav.account)}<span>${fav.model}</span><span class="xs" style="color:var(--ph)">${MP_AGENTS.find((agent) => agent.id === fav.agent).name}${fav.account ? ` · ${MP_ACCOUNTS[fav.account].name}` : ''}</span><span class="grow"></span>${mpKbd(`⌘${index + 1}`)}${ic('x', 'xs mu')}</div>`).join('')], ['Installed', MP_AGENTS.map((agent) => `<div class="row g2" style="height:34px;border-bottom:1px solid var(--bv);font-size:13px">${csLogo(agent.id)}${agent.name}<span class="grow"></span>${ic('chev-right', 'xs mu')}</div>`).join('')]]), { w: 700, h: 420 }),
    },
    {
      key: 'B', name: 'A Settings › Models page for every agent', from: 'new',
      desc: 'One page: Favorites at the top (as A), then every agent’s models in groups, each with its star, Shown switch and grip. The agents’ Models tabs go.',
      good: 'Everything about models in one place.', cost: 'A long page; an account that keeps its own list needs a menu here too.',
      mock: () => csSettingsPage('Models', mpGroups([['Favorites', MP_FAVORITES.slice(0, 3).map((fav) => `<div class="row g2" style="height:32px;border-bottom:1px solid var(--bv);font-size:13px">${ic('grip', 'xs mu')}${mpMark(fav.agent, fav.account)}${fav.model}<span class="grow"></span>${mpStar(true)}</div>`).join('')], ['Claude Agent', MP_CLAUDE.models.slice(1).map((model) => `<div class="row g2" style="height:32px;border-bottom:1px solid var(--bv);font-size:13px">${ic('grip', 'xs mu')}${csLogo('claude')}${model}<span class="grow"></span>${mpStar(false, true)}${puSwitch(true)}</div>`).join('')]]), { w: 700, h: 420 }),
    },
    {
      key: 'C', name: 'Drag in the menu’s Favorites', from: 't3code’s picker',
      desc: 'Favorites are ordered by dragging their rows in the first menu; Settings has no list of them.',
      good: 'Nothing to find in Settings.', cost: 'Dragging in a menu is fiddly.',
      mock: () => mpCascadeScene([{ w: 250, rows: mpFirstMenu({ hl: 'fav1' }).map((row) => (row && row.hl ? { ...row, html: `${ic('grip', 'xs')}${row.html}` } : row)) }]),
    },
  ],
});
