// The model picker's topics: its layout, global favorites, starring, accounts, effort, where
// favorites are managed, and its keys.

const MP_NOW = 'The model chip (“Opus 5.5 · High ⌄”) opens a menu of the thread’s agent’s models only: search, the agent’s favorites on top (marked in Settings › Agents › Models, per agent), then its models, Manage Models…, Effort as a row whose levels open beside it, and the agent’s on/off settings (Fast mode, Ultracode). Changing agent is a separate picker (“✻ Claude Agent ⌄”). Topic 1 of the last round puts agent, account, model and effort on one chip; this round is what that chip opens.';
const MP_LIST = (rows, { label = '', search = '' } = {}) => `<div class="col grow" style="min-width:0">${mpSearch(search)}<div style="padding:4px 6px;overflow:hidden">${label}${rows}</div></div>`;

// 1. The layout.
TOPICS.push({
  id: 'layout', section: 'The picker', title: 'What the chip opens',
  size: 'wide', rec: 'A',
  now: MP_NOW, nowImg: 'img/now-picker.png',
  issues: ['Only the thread’s agent’s models: another agent’s means a second picker.', 'Effort hides behind a row; Fast mode and Ultracode take two rows each.'],
  options: [
    {
      key: 'A', name: 't3code’s: agents on a rail, models beside, effort docked', from: 't3code’s ProviderModelPicker (ModelPickerSidebar, ModelPickerContent, ComposerEffortColumn)',
      desc: 'A 44 px rail at the left: ★ Favorites, then every agent (each account of an agent with several, on its color), + Add Agent at the bottom. Beside it, search and the models of what’s picked on the rail; typing searches every agent at once, flat. The picked model’s effort levels are a column at the right, its speed (Standard / ⚡ Fast) and Manage Models… under both. Better than t3code: each account’s mark has a thin bar of its usage left (red under 10%).',
      good: 'Every agent and model in one popup; effort is one click, not a submenu.', cost: 'Wider (about 470 px) than today’s menu.',
      mock: () => mpScene(mpPopup(`<div class="row grow" style="min-height:0;align-items:stretch">${mpRail()}${MP_LIST(mpFavoriteRows({ hl: 1 }))}${mpEffort()}</div>${mpSpeed()}`)),
    },
    {
      key: 'B', name: 'One list, agents as sections', from: 'Zed’s agent model selector',
      desc: 'No rail: search, then Favorites, then a section per agent (its logo and name; an agent with several accounts a section per account), each with its models. Effort and Fast stay rows at the end, as today.',
      good: 'Narrow; scrolls like today’s menu.', cost: 'Long: four agents of 3–5 models each is a scroll; effort still a submenu.',
      mock: () => mpScene(mpPopup(`${mpSearch()}<div style="padding:4px 6px;overflow:hidden">${mpLabel('Favorites')}${mpFavoriteRows({ jump: false })}${mpLabel(`<span class="row g1">${csLogo('claude', { size: 11 })}Claude Agent</span>`)}${mpAgentRows('claude', { current: 'Opus 5.5', limit: 2 })}</div><div class="grow"></div><div style="border-top:1px solid var(--b);padding:4px 6px"><div class="row g2" style="height:28px;padding:0 8px;font-size:13px">Effort<span class="grow"></span><span style="color:var(--mu)">High ${ic('chev-right', 'xs')}</span></div></div>`, { w: 300, h: 360 })),
    },
    {
      key: 'C', name: 'Agent first, then its models', from: 'macOS cascading menus',
      desc: 'The chip opens a short menu of agents and accounts (logo, name, usage left); hovering one opens its models beside it, and the effort levels beside the model. Favorites first in the first menu.',
      good: 'Small first menu.', cost: 'Three menus deep to change model and effort; no search across agents.',
      mock: () => mpScene(`${mpPopup(`<div style="padding:4px">${mpLabel('Favorites')}${mpFavoriteRows({ jump: false, limit: 2 })}</div><div style="height:1px;background:var(--b)"></div><div style="padding:4px">${MP_AGENTS.map((agent, index) => `<div class="row g2" style="height:28px;padding:0 8px;border-radius:6px;font-size:13px;${index === 0 ? 'background:var(--hov)' : ''}">${csLogo(agent.id)}${agent.name}<span class="grow"></span>${ic('chev-right', 'xs mu')}</div>`).join('')}</div>`, { w: 220, h: 250 })}${mpPopup(`<div style="padding:4px">${mpAgentRows('claude', { current: 'Opus 5.5', hl: 'Opus 5.5' })}</div>`, { w: 190, h: 130, left: 262, bottom: 216 })}`),
    },
  ],
});

// 2. Accounts.
TOPICS.push({
  id: 'accounts', section: 'The picker', title: 'An agent with several accounts',
  size: 'wide', rec: 'A',
  now: 'The agent picker lists each account of an agent with several (Devin · Work, Devin · Personal, …) with its usage; the model menu is the thread’s account’s. Threads on an agent with several accounts show its logo in white on the account’s color (the icons decision, every account the first included).',
  nowImg: 'img/now-picker.png',
  options: [
    {
      key: 'A', name: 'A rail entry per account', from: 't3code (an instance per account, with a badge)',
      desc: 'Each account is its own rail entry, the logo white on the account’s color, a thin bar of its usage left under it; hover names it (“Devin · Work · 6% left this week”). Its models list under a header with the same.',
      good: 'Account and model in one pick; the usage is in sight as you choose.', cost: 'Three Devin accounts take three rail slots.',
      mock: () => mpScene(mpPopup(`<div class="row grow" style="min-height:0;align-items:stretch">${mpRail({ selected: 'devin:work' })}${MP_LIST(mpAgentRows('devin', { account: 'work', current: 'Claude Opus 5.5', hl: 'SWE-2.1' }), { label: mpLabel(`<span class="row g1">${mpSquare('devin', 'work', 12)}Devin · Work</span>`, '<span style="color:var(--del)">6% left</span>') })}${mpEffort({ model: 'Claude Opus 5.5', levels: ['Low', 'Medium', 'High', 'XHigh', 'Max'] })}</div>${mpSpeed()}`) + csTip('Devin · Work · 6% left this week', 'left:84px;bottom:292px')),
    },
    {
      key: 'B', name: 'A rail entry per agent, the account in its header', from: 'agentZ’s Settings › Agents (an Account menu)',
      desc: 'One rail entry per agent; its list’s header is an Account menu (“Work ⌄ · 6% left”) that switches the account.',
      good: 'A short rail.', cost: 'Two picks to change account; favorites still name the account.',
      mock: () => mpScene(mpPopup(`<div class="row grow" style="min-height:0;align-items:stretch">${mpRail({ selected: 'devin', perAccount: false, usage: false })}${MP_LIST(mpAgentRows('devin', { current: 'Claude Opus 5.5', hl: 'SWE-2.1' }), { label: mpLabel(`<span class="row g1" style="color:var(--t)">${mpSquare('devin', 'work', 12)}Work ${ic('chev-down', 'xs mu')}</span>`, '<span style="color:var(--del)">6% left</span>') })}${mpEffort({ model: 'Claude Opus 5.5' })}</div>${mpSpeed()}`)),
    },
    {
      key: 'C', name: 'Auto: the account with the most left', from: 'agentZ’s delegate_task (accounts with the most usage left)',
      desc: 'As B, but the Account menu starts with “Auto · most left”, the default: the thread runs on the account with the most usage left as each turn starts, and moves on when one runs out. Picking an account pins it.',
      good: 'You stop thinking about accounts.', cost: 'A thread can move between accounts (and their sessions) without you picking it.',
      mock: () => mpScene(mpPopup(`<div class="row grow" style="min-height:0;align-items:stretch">${mpRail({ selected: 'devin', perAccount: false, usage: false })}${MP_LIST(mpAgentRows('devin', { current: 'Claude Opus 5.5' }), { label: mpLabel(`<span class="row g1" style="color:var(--t)">Auto · most left ${ic('chev-down', 'xs mu')}</span>`, 'Work now · 6%') })}${mpEffort({ model: 'Claude Opus 5.5' })}</div>${mpSpeed()}`) + `<div class="menu" style="left:150px;bottom:300px;min-width:200px"><div class="it hl">${ic('check', 'xs')}Auto · most left</div><div class="hr"></div><div class="it">${mpSquare('devin', 'work', 14)}Work<span class="kb">6%</span></div><div class="it">${mpSquare('devin', 'personal', 14)}Personal<span class="kb">4%</span></div><div class="it dis">${mpSquare('devin', 'side', 14)}Side project<span class="kb">Dec 13</span></div></div>`),
    },
  ],
});

// 3. Effort and the model's other settings.
TOPICS.push({
  id: 'effort', section: 'The picker', title: 'Effort, Fast and the other settings',
  size: 'wide', rec: 'A',
  now: 'Effort is a row at the menu’s end (“Effort · High ›”) whose levels open beside the menu (model-visibility topic 13 A); the model’s on/off settings follow as switch rows (Fast mode, Ultracode).',
  nowImg: 'img/now-picker.png',
  options: [
    {
      key: 'A', name: 'A docked column, speed under it', from: 't3code’s ComposerEffortColumn and SpeedControl',
      desc: 'The picked model’s levels are always shown in a column at the right (its heading names the model); its other choices follow in the column, Standard / ⚡ Fast as a segmented control under both. → from the search moves into the column; picking a model moves focus to its levels.',
      good: 'Model and effort in two clicks without a submenu.', cost: 'The popup is wider.',
      mock: () => mpScene(mpPopup(`<div class="row grow" style="min-height:0;align-items:stretch">${mpRail({ selected: 'claude' })}${MP_LIST(mpAgentRows('claude', { current: 'Opus 5.5', hl: 'Opus 5.5' }))}<div class="col" style="width:150px;flex:none;border-left:1px solid var(--b)">${mpEffort().replace(/^<div class="col" style="width:150px;flex:none;border-left:1px solid var\(--b\)">/, '<div>')}<div class="row g2" style="height:28px;margin:0 6px;padding:0 8px;font-size:13px;border-top:1px solid var(--b)">Ultracode<span class="grow"></span>${puSwitch(false)}</div></div></div>${mpSpeed()}`)),
    },
    {
      key: 'B', name: 'Today’s row and submenu', from: 'agentZ today (model-visibility topic 13 A)',
      desc: 'A’s rail and list; under the list the Effort row (levels beside it) and the switch rows, as today.',
      good: 'Narrower.', cost: 'Effort a hover away; each switch a row.',
      mock: () => mpScene(mpPopup(`<div class="row grow" style="min-height:0;align-items:stretch">${mpRail({ selected: 'claude' })}<div class="col grow">${mpSearch()}<div style="padding:4px 6px">${mpAgentRows('claude', { current: 'Opus 5.5' })}</div><div class="grow"></div><div style="border-top:1px solid var(--b);padding:4px 6px"><div class="row g2" style="height:28px;padding:0 8px;font-size:13px;border-radius:6px;background:var(--hov)">Effort<span class="grow"></span><span style="color:var(--mu)">High ${ic('chev-right', 'xs')}</span></div><div class="row g2" style="height:28px;padding:0 8px;font-size:13px">${ic('zap', 'xs mu')}Fast mode<span class="grow"></span>${puSwitch(false)}</div></div></div></div>`, { w: 330, h: 330 })),
    },
    {
      key: 'C', name: 'Levels as a row of segments', from: 'Codex’s /model effort segments',
      desc: 'Under the list, one row of segments for the effort (Low · Medium · High · Xhigh · Max) and one for the speed.',
      good: 'Narrow and still one click.', cost: 'Five levels crowd one row; long level names don’t fit.',
      mock: () => mpScene(mpPopup(`<div class="row grow" style="min-height:0;align-items:stretch">${mpRail({ selected: 'claude' })}<div class="col grow">${mpSearch()}<div style="padding:4px 6px">${mpAgentRows('claude', { current: 'Opus 5.5' })}</div><div class="grow"></div><div class="row xs" style="margin:6px 8px;padding:2px;border-radius:7px;background:rgba(255,255,255,.05)">${['Low', 'Med', 'High', 'Xhigh', 'Max'].map((level) => `<span class="grow" style="text-align:center;padding:3px 0;border-radius:5px;${level === 'High' ? 'background:rgba(255,255,255,.1);color:var(--t)' : 'color:var(--mu)'}">${level}</span>`).join('')}</div></div></div>${mpSpeed()}`, { w: 340, h: 340 })),
    },
  ],
});

// 4. Keys.
TOPICS.push({
  id: 'keys', section: 'The picker', title: 'Keys',
  size: 'medium', rec: 'A',
  now: '⌥⌘/ (Ctrl-Alt-/ on Linux) opens the model menu and ⌥⇥ moves the thread to its agent’s next favorite (Zed’s, model-visibility topic 12 A). Up, Down and Enter pick in the menu.',
  nowImg: 'img/now-picker.png',
  options: [
    {
      key: 'A', name: 'Zed’s, across agents, plus t3code’s jumps', from: 'Zed’s ToggleModelSelector and CycleFavoriteModels, t3code’s modelPicker.jump',
      desc: '⌥⌘/ opens the picker on Favorites; ⌘1–⌘9 pick the favorite with that number (shown at its row’s end); ⌥⇥ cycles through every favorite, across agents. In the picker ← and → move between the rail, the list and the effort column.',
      good: 'Two keys to any favorite, any agent.', cost: '⌥⇥ can switch agent, which hands the thread over from the next message.',
      mock: () => mpScene(mpPopup(`<div class="row grow" style="min-height:0;align-items:stretch">${mpRail()}${MP_LIST(mpFavoriteRows({ hl: 0 }))}${mpEffort()}</div>${mpSpeed()}`)),
    },
    {
      key: 'B', name: 'As today, this agent’s favorites', from: 'agentZ today',
      desc: '⌥⌘/ opens the picker on the thread’s agent; ⌥⇥ cycles only its own favorites; no number keys.',
      good: 'A key never changes the agent.', cost: 'Reaching another agent’s favorite takes the mouse or a search.',
      mock: () => mpScene(mpPopup(`<div class="row grow" style="min-height:0;align-items:stretch">${mpRail({ selected: 'claude' })}${MP_LIST(mpAgentRows('claude', { current: 'Opus 5.5', hl: 'Opus 5.5' }))}${mpEffort()}</div>${mpSpeed()}`)),
    },
  ],
});

// 5. Favorites, global.
TOPICS.push({
  id: 'favorites', section: 'Favorites', title: 'Favorites across agents',
  size: 'wide', rec: 'A',
  now: 'Favorites are each agent’s own (the model-visibility round’s topic 11, “Each agent’s own”, as Zed): the picker lists only the thread’s agent’s, and ⌥⇥ cycles through them. You want them global now, as t3code’s are: its Favorites lists them from every provider, and picking one switches the provider.',
  nowImg: 'img/now-picker.png',
  options: [
    {
      key: 'A', name: 'An agent and a model', from: 't3code’s favorites (provider instance + model)',
      desc: 'A favorite is an agent with a model (and the account, for an agent with several): “✻ Opus 5.5”, “Devin · Work · Claude Opus 5.5”. Favorites lists them all with their marks; picking another agent’s switches the thread to it from your next message, with the handoff (topic 4 of the last round).',
      good: 'Exactly what runs; one click to Devin’s Opus or Antigravity’s Neon.', cost: 'The same model on two agents is two favorites.',
      mock: () => mpScene(mpPopup(`<div class="row grow" style="min-height:0;align-items:stretch">${mpRail()}${MP_LIST(mpFavoriteRows({ hl: 2 }))}${mpEffort()}</div>${mpSpeed()}`)),
    },
    {
      key: 'B', name: 'A model, whichever agent runs it', from: 'new',
      desc: 'A favorite is a model by name (“Claude Opus 5.5”); its row shows the marks of the agents that offer it, and picking it keeps the thread’s agent when it has the model, otherwise takes the one whose account has the most usage left.',
      good: 'Fewer favorites; follows your usage.', cost: 'Which agent runs it isn’t obvious; models named differently per agent (Opus 5.5 vs Claude Opus 5.5) need matching.',
      mock: () => mpScene(mpPopup(`<div class="row grow" style="min-height:0;align-items:stretch">${mpRail()}${MP_LIST(['Claude Opus 5.5', 'Gemini 4 Neon', 'GPT-6.1 Sol'].map((model, index) => `<div class="row g2" style="height:28px;padding:0 8px;border-radius:6px;font-size:13px;${index === 0 ? 'background:var(--hov)' : ''}"><span class="trunc">${model}</span>${index === 0 ? ic('check', 'xs') : ''}<span class="grow"></span><span class="row" style="gap:3px">${(index === 0 ? [['claude'], ['devin', 'work'], ['antigravity']] : index === 1 ? [['antigravity'], ['devin', 'work']] : [['codex']]).map(([agent, account]) => mpMark(agent, account, 11)).join('')}</span>${mpStar(true)}</div>`).join(''))}${mpEffort()}</div>${mpSpeed()}`)),
    },
    {
      key: 'C', name: 'A saved setup: agent, account, model and effort', from: 'new (t3code’s favorites with traits)',
      desc: 'As A, but a favorite keeps the effort and speed too (“✻ Opus 5.5 · High”, “Devin · Work · SWE-2.1 · Max”): picking one sets all of them.',
      good: 'One click to a whole setup.', cost: 'More favorites; changing a favorite’s effort means re-starring.',
      mock: () => mpScene(mpPopup(`<div class="row grow" style="min-height:0;align-items:stretch">${mpRail()}${MP_LIST(MP_FAVORITES.map((fav, index) => mpRow({ ...fav, model: `${fav.model} · ${['High', 'Max', 'High', 'Medium'][index]}${index === 0 ? '' : ''}`, fav: true, current: index === 0, hl: index === 1, jump: `⌘${index + 1}` })).join(''))}</div>${mpSpeed()}`, { w: 340 })),
    },
  ],
});

// 6. Starring.
TOPICS.push({
  id: 'star', section: 'Favorites', title: 'How you star a model',
  size: 'medium', rec: 'A',
  now: 'You star models only in Settings › Agents › Models (the model-visibility round’s topic 9, “Only in Settings”); the picker shows the favorites but has no star.',
  nowImg: 'img/now-picker.png',
  options: [
    {
      key: 'A', name: 'A star on every row, on hover', from: 't3code’s ModelListRow',
      desc: 'Every row has a star at its end: favorites’ are filled (amber), the others show on hover (“Add to favorites”). In Favorites every row is starred, so the star shows only on hover there (“Remove from favorites”). Settings keeps its stars too.',
      good: 'Star what you just used without leaving the picker.', cost: 'A star under the pointer can be hit by mistake.',
      mock: () => mpScene(mpPopup(`<div class="row grow" style="min-height:0;align-items:stretch">${mpRail({ selected: 'claude' })}${MP_LIST(mpAgentRows('claude', { current: 'Opus 5.5', hl: 'Sonnet 5.5' }))}${mpEffort()}</div>${mpSpeed()}`) + csTip('Add to favorites', 'left:300px;bottom:322px')),
    },
    {
      key: 'B', name: 'Only in Settings, as decided', from: 'agentZ today (model-visibility topic 9 C)',
      desc: 'The picker lists favorites but has no stars; you star them in Settings › Agents › Models (or topic 7’s place).',
      good: 'A calm picker.', cost: 'A trip to Settings for every favorite.',
      mock: () => mpScene(mpPopup(`<div class="row grow" style="min-height:0;align-items:stretch">${mpRail({ selected: 'claude' })}${MP_LIST(mpAgentRows('claude', { current: 'Opus 5.5', hl: 'Sonnet 5.5' }).replace(/<span style="color:(#e5c07b|var\(--ph\));opacity[^]*?<\/span><\/div>/g, '</div>'))}${mpEffort()}</div>${mpSpeed()}`)),
    },
  ],
});

// 7. Where favorites are managed.
TOPICS.push({
  id: 'manage', section: 'Favorites', title: 'Where you order and manage favorites',
  size: 'wide', rec: 'A',
  now: 'Each agent’s Settings › Agents › Models tab lists its models in Favorites, All and Hidden from picker, with a grip to reorder, a star and a Shown switch (model-visibility topics 1, 7, 8). With favorites global, their order is across agents.',
  nowImg: 'img/now-picker.png',
  options: [
    {
      key: 'A', name: 'A Favorites list on Settings › Agents', from: 't3code’s Settings › Providers (favorites list) with agentZ’s Models tabs',
      desc: 'Settings › Agents starts with Favorites: every favorite with its mark and agent, a grip to reorder (the order of the picker and of ⌘1–⌘9) and × to remove. Each agent’s Models tab keeps its stars, hiding and order of its own models.',
      good: 'One place for the global order; hiding stays per agent.', cost: 'Favorites and hiding live on two pages.',
      mock: () => csSettingsPage('Agents', mpGroups([['Favorites', MP_FAVORITES.map((fav, index) => `<div class="row g2" style="height:34px;border-bottom:1px solid var(--bv);font-size:13px">${ic('grip', 'xs mu')}${mpMark(fav.agent, fav.account)}<span>${fav.model}</span><span class="xs" style="color:var(--ph)">${MP_AGENTS.find((agent) => agent.id === fav.agent).name}${fav.account ? ` · ${MP_ACCOUNTS[fav.account].name}` : ''}</span><span class="grow"></span>${mpKbd(`⌘${index + 1}`)}${ic('x', 'xs mu')}</div>`).join('')], ['Installed', MP_AGENTS.map((agent) => `<div class="row g2" style="height:34px;border-bottom:1px solid var(--bv);font-size:13px">${csLogo(agent.id)}${agent.name}<span class="grow"></span>${ic('chev-right', 'xs mu')}</div>`).join('')]]), { w: 700, h: 420 }),
    },
    {
      key: 'B', name: 'A Settings › Models page for every agent', from: 'new',
      desc: 'One page: Favorites at the top (as A), then every agent’s models in groups, each with its star, Shown switch and grip. The agents’ Models tabs go.',
      good: 'Everything about models in one place.', cost: 'A long page; per-account settings (an account that keeps its own list) need a menu here too.',
      mock: () => csSettingsPage('Models', mpGroups([['Favorites', MP_FAVORITES.slice(0, 3).map((fav) => `<div class="row g2" style="height:32px;border-bottom:1px solid var(--bv);font-size:13px">${ic('grip', 'xs mu')}${mpMark(fav.agent, fav.account)}${fav.model}<span class="grow"></span>${mpStar(true)}</div>`).join('')], ['Claude Agent', MP_AGENTS[0].models.slice(1).map((model) => `<div class="row g2" style="height:32px;border-bottom:1px solid var(--bv);font-size:13px">${ic('grip', 'xs mu')}${csLogo('claude')}${model}<span class="grow"></span>${mpStar(false, true)}${puSwitch(true)}</div>`).join('')]]), { w: 700, h: 420 }),
    },
    {
      key: 'C', name: 'In the picker only', from: 't3code’s picker',
      desc: 'Favorites are ordered by dragging rows in the picker’s Favorites; Settings has no list of them.',
      good: 'Nothing to find in Settings.', cost: 'Dragging in a popup is fiddly.',
      mock: () => mpScene(mpPopup(`<div class="row grow" style="min-height:0;align-items:stretch">${mpRail()}${MP_LIST(mpFavoriteRows({ hl: 1 }).replace('⌘2', '⌘2').replace('<div class="row g2" style="height:28px;padding:0 8px;border-radius:6px;background:var(--hov);', `<div class="row g2" style="height:28px;padding:0 8px;border-radius:6px;background:var(--hov);box-shadow:0 6px 16px rgba(0,0,0,.4);transform:translateY(-6px);`))}${mpEffort()}</div>${mpSpeed()}`)),
    },
  ],
});
