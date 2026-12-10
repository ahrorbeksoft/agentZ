// The model picker's first topic, its layout (decided: C, agent first, then its models).
// The rest are drawn on C in topics-cascade.js.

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
