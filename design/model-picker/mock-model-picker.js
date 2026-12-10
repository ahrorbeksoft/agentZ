// The model picker the who-answers chip opens: its pieces. Loaded after board/mock.js and the
// composer-subthreads round's helpers (cs…); names here start with mp.

// Accounts of an agent with several get a square in the account's color with the logo in
// white (the icons decision), every account the first included.
const MP_ACCOUNTS = {
  work: { name: 'Work', color: '#2563eb', left: 6, plan: 'Max' },
  personal: { name: 'Personal', color: '#9333ea', left: 4, plan: 'Max' },
  side: { name: 'Side project', color: '#059669', left: 0, plan: 'Max', resets: 'Dec 13' },
};
const mpSquare = (agent, account, size = 16) => `<span style="width:${size}px;height:${size}px;border-radius:${Math.round(size / 3.5)}px;background:${MP_ACCOUNTS[account].color};display:inline-grid;place-items:center;flex:none">${csLogo(agent, { size: size - 5, color: '#fff' })}</span>`;
const mpMark = (agent, account, size = 14) => (account ? mpSquare(agent, account, size + 2) : csLogo(agent, { size }));

const MP_AGENTS = [
  { id: 'claude', name: 'Claude Agent', models: ['Opus 5.5', 'Fable 5.2', 'Sonnet 5.5', 'Haiku 5.5'] },
  { id: 'devin', name: 'Devin', accounts: ['work', 'personal', 'side'], models: ['SWE-2.1', 'SWE-2', 'SWE-2 Flash', 'Claude Opus 5.5', 'Gemini 4 Neon'] },
  { id: 'antigravity', name: 'Google Antigravity', models: ['Gemini 4 Neon', 'Gemini 4 Hydrogen', 'Claude Opus 5.5'] },
  { id: 'codex', name: 'Codex', models: ['GPT-6.1 Sol', 'GPT-6.1 Terra', 'GPT-6 Luna'] },
];
// Global favorites: an agent (and account, where it has several) with a model.
const MP_FAVORITES = [
  { agent: 'claude', model: 'Opus 5.5' },
  { agent: 'devin', account: 'work', model: 'Claude Opus 5.5' },
  { agent: 'antigravity', model: 'Gemini 4 Neon' },
  { agent: 'codex', model: 'GPT-6.1 Sol' },
];

const mpStar = (on, hover = false) => `<span style="color:${on ? '#e5c07b' : 'var(--ph)'};opacity:${on || hover ? 1 : 0};display:inline-flex">${on ? '<svg viewBox="0 0 24 24" style="width:12px;height:12px;fill:currentColor"><path d="M12 2l3.1 6.3 6.9 1-5 4.9 1.2 6.8L12 17.8 5.8 21l1.2-6.8-5-4.9 6.9-1z"/></svg>' : ic('star', 'xs')}</span>`;
const mpKbd = (text) => `<span class="kbd" style="height:16px;font-size:10px;padding:0 4px">${text}</span>`;

// One model row: the logo names the agent (so Favorites needs no second line), the name, a
// check on the thread's own, the star (on hover unless it's a favorite), a jump key.
const mpRow = ({ agent, account, model, current = false, fav = false, hl = false, starHover = false, jump = '', sub = '', dim = false }) => `<div class="row g2" style="height:28px;padding:0 8px;border-radius:6px;${hl ? 'background:var(--hov);' : ''}${dim ? 'color:var(--ph);' : 'color:var(--t);'}font-size:13px">${mpMark(agent, account)}<span class="trunc">${model}</span>${current ? ic('check', 'xs') : ''}${sub ? `<span class="xs trunc" style="color:var(--ph)">${sub}</span>` : ''}<span class="grow"></span>${jump ? mpKbd(jump) : ''}${mpStar(fav, starHover || hl)}</div>`;

const mpSearch = (text = '') => `<div class="row g2" style="height:34px;padding:0 10px;border-bottom:1px solid var(--b);font-size:13px">${ic('search', 'xs mu')}<span style="${text ? 'color:var(--t)' : 'color:var(--ph)'}">${text || 'Search models…'}</span></div>`;
const mpLabel = (text, end = '') => `<div class="row xs" style="height:24px;padding:4px 8px 0;color:var(--ph)">${text}<span class="grow"></span>${end}</div>`;

// t3code's provider rail: ★ Favorites, a rule, then each agent (each account of one with
// several), the selected one marked with a bar at the right; usage left as a thin bar under
// an account's mark (this round's addition).
const mpRail = ({ selected = 'favorites', usage = true, perAccount = true } = {}) => {
  const item = (key, html, left) => `<div style="position:relative;width:32px;height:${usage && left !== undefined ? 36 : 32}px;border-radius:6px;display:grid;place-items:center;${selected === key ? 'background:rgba(255,255,255,.06);' : ''}">${html}${usage && left !== undefined ? `<span style="position:absolute;left:5px;right:5px;bottom:2px;height:3px;border-radius:2px;background:rgba(255,255,255,.14)"><i style="display:block;height:100%;width:${Math.max(left, 4)}%;border-radius:2px;background:${left <= 10 ? 'var(--del)' : 'var(--ok)'}"></i></span>` : ''}${selected === key ? '<span style="position:absolute;right:-5px;top:50%;margin-top:-9px;width:3px;height:18px;border-radius:2px;background:var(--ac)"></span>' : ''}</div>`;
  const entries = [item('favorites', `<span style="color:var(--t)">${mpStar(true)}</span>`), '<div style="height:1px;background:var(--b);margin:2px 4px"></div>'];
  for (const agent of MP_AGENTS) {
    if (agent.accounts && perAccount) agent.accounts.forEach((account) => entries.push(item(`${agent.id}:${account}`, mpSquare(agent.id, account, 18), MP_ACCOUNTS[account].left)));
    else entries.push(item(agent.id, csLogo(agent.id, { size: 17 }), agent.id === 'claude' ? 86 : agent.id === 'antigravity' ? 65 : undefined));
  }
  entries.push(`<div class="grow"></div>${item('add', ic('plus', 'sm mu'))}`);
  return `<div class="col g1" style="width:44px;flex:none;padding:6px;background:rgba(0,0,0,.14);border-right:1px solid var(--b);align-items:center">${entries.join('')}</div>`;
};

// t3code's docked effort column: the picked model's levels, then its other options.
const mpEffort = ({ model = 'Opus 5.5', level = 'High', levels = ['Low', 'Medium', 'High', 'Xhigh', 'Max'] } = {}) => `<div class="col" style="width:150px;flex:none;border-left:1px solid var(--b)"><div class="row xs" style="height:34px;padding:0 10px;border-bottom:1px solid var(--b);color:var(--mu)">Effort<span class="grow"></span><span class="trunc" style="color:var(--ph)">${model}</span></div><div style="padding:6px">${levels.map((name) => `<div class="row g2" style="height:28px;padding:0 8px;border-radius:6px;font-size:13px;${name === level ? 'background:var(--hov);' : ''}">${name}<span class="grow"></span>${name === level ? ic('check', 'xs') : ''}</div>`).join('')}</div></div>`;
const mpSpeed = (fast = false) => `<div class="row g2 xs" style="height:36px;padding:0 10px;border-top:1px solid var(--b);color:var(--mu)"><span class="grow"></span><span class="row" style="padding:2px;border-radius:7px;background:rgba(255,255,255,.05)"><span style="padding:2px 8px;border-radius:5px;${fast ? '' : 'background:rgba(255,255,255,.1);color:var(--t)'}">Standard</span><span class="row g1" style="padding:2px 8px;border-radius:5px;${fast ? 'background:rgba(255,255,255,.1);color:var(--t)' : ''}">${ic('zap', 'xs')}Fast</span></span><span>Manage Models…</span></div>`;

// The popup over the composer's who-answers chip.
const mpPopup = (inner, { w = 470, h = 330, left = 36, bottom = 100 } = {}) => `<div style="position:absolute;left:${left}px;bottom:${bottom}px;width:${w}px;height:${h}px;background:var(--panel);border:1px solid var(--b);border-radius:10px;box-shadow:0 14px 36px rgba(0,0,0,.5);overflow:hidden;display:flex;flex-direction:column;z-index:5">${inner}</div>`;
const mpChip = (agent = 'claude', model = 'Opus 5.5 · High', account) => csChip(`${mpMark(agent, account)}${model} ${ic('chev-down', 'xs mu')}`, 'background:rgba(255,255,255,.07)');
const mpScene = (popup, { chip = mpChip(), w = 700, h = 500 } = {}) => csFrame(`<div class="col" style="height:100%"><div class="grow"></div>${popup}${csComposer({ working: false, left: `${chip}${csChip(`${ic('zap', 'xs mu')}Bypass ${ic('chev-down', 'xs mu')}`)}`, right: `${ic('mic', 'sm mu')}` })}<div style="height:12px"></div></div>`, { w, h, pad: '0 18px' });

Object.assign(ICONS, {
  mic: '<path d="M12 2a3 3 0 0 0-3 3v7a3 3 0 0 0 6 0V5a3 3 0 0 0-3-3Z"/><path d="M19 10v2a7 7 0 0 1-14 0v-2"/><line x1="12" x2="12" y1="19" y2="22"/>',
});

// The list for a rail entry: Favorites (every agent), or one agent's (or account's) models.
const mpFavoriteRows = ({ jump = true, current = 0, hl = -1, limit = 9 } = {}) => MP_FAVORITES.slice(0, limit).map((fav, index) => mpRow({ ...fav, fav: true, current: index === current, hl: index === hl, jump: jump ? `⌘${index + 1}` : '' })).join('');
const mpAgentRows = (agentId, { account, current = '', favorites = MP_FAVORITES, hl = '', limit = 9 } = {}) => {
  const agent = MP_AGENTS.find((entry) => entry.id === agentId);
  return agent.models.slice(0, limit).map((model) => mpRow({ agent: agentId, account, model, current: model === current, hl: model === hl, fav: favorites.some((fav) => fav.agent === agentId && fav.model === model && (!fav.account || fav.account === account)) })).join('');
};

// Settings groups: a small heading over each group's rows.
const mpGroups = (groups) => groups.map(([heading, body]) => `<div class="xs" style="color:var(--mu);margin:16px 0 6px">${heading}</div>${body}`).join('');

// Option C's cascading menus (decided for topic 1): rows are { html, hl, sub, kb, dim } items,
// '—' for a rule, or { label } for a small heading. A menu is placed by its top-left corner;
// the next one opens beside the highlighted row of the one before it.
const MP_ROW_HEIGHT = { it: 26, hr: 9, lbl: 21 };
const mpRowKind = (row) => (row === '—' ? 'hr' : row.label !== undefined ? 'lbl' : 'it');
const mpMenuHeight = (rows) => 8 + rows.reduce((sum, row) => sum + MP_ROW_HEIGHT[mpRowKind(row)], 0);
const mpRowTop = (rows, index) => 4 + rows.slice(0, index).reduce((sum, row) => sum + MP_ROW_HEIGHT[mpRowKind(row)], 0);
const mpRowHtml = (row) => {
  const kind = mpRowKind(row);
  if (kind === 'hr') return '<div class="hr"></div>';
  if (kind === 'lbl') return `<div class="lbl">${row.label}</div>`;
  return `<div class="it ${row.hl ? 'hl' : ''} ${row.dim ? 'dis' : ''}">${row.html}${row.kb !== undefined || row.sub ? `<span class="kb row g1" style="color:${row.kbColor || 'var(--ph)'}">${row.kb || ''}${row.sub ? ic('chev-right', 'xs') : ''}</span>` : ''}</div>`;
};
const mpMenuAt = (rows, { left, top, w }) => `<div class="menu" style="left:${left}px;top:${top}px;width:${w}px;min-width:0">${rows.map(mpRowHtml).join('')}</div>`;
// Lays out up to three menus: each after the first opens beside the first highlighted row of
// the one before it. The first menu's bottom sits just over the composer.
const mpCascade = (menus, { bottom = 372, left = 36 } = {}) => {
  let html = '';
  let x = left;
  let top = bottom - mpMenuHeight(menus[0].rows);
  menus.forEach((menu, index) => {
    if (index > 0) {
      const before = menus[index - 1];
      const hover = Math.max(0, before.rows.findIndex((row) => row && row.hl));
      top = top + mpRowTop(before.rows, hover) - 4;
      x += before.w + 4;
    }
    html += mpMenuAt(menu.rows, { left: x, top, w: menu.w });
  });
  return html;
};
// The scene grows to fit a tall first menu; the menus' bottom sits just over the composer.
const mpCascadeScene = (menus, options = {}) => {
  const h = Math.max(500, mpMenuHeight(menus[0].rows) + 150);
  return mpScene(mpCascade(menus, { ...options, bottom: h - 128 }), { w: options.w || 760, h });
};

// Rows the cascade's mocks share.
const mpSearchRow = (text = '') => ({ html: `${ic('search', 'xs')}<span style="${text ? 'color:var(--t)' : 'color:var(--ph)'}">${text || 'Search models…'}</span>` });
const mpAgentRow = (agent, { hl = false, left } = {}) => ({ html: `${csLogo(agent.id)}${agent.name}`, hl, sub: true, kb: left === undefined ? '' : `${left}%`, kbColor: left !== undefined && left <= 10 ? 'var(--del)' : undefined });
const mpAccountRow = (agent, account, { hl = false } = {}) => ({ html: `${mpSquare(agent, account, 15)}${MP_AGENTS.find((entry) => entry.id === agent).name} · ${MP_ACCOUNTS[account].name}`, hl, sub: true, kb: MP_ACCOUNTS[account].resets ? MP_ACCOUNTS[account].resets : `${MP_ACCOUNTS[account].left}%`, kbColor: MP_ACCOUNTS[account].left <= 10 ? 'var(--del)' : undefined, dim: MP_ACCOUNTS[account].left === 0 });
const mpFavRow = (fav, { hl = false, jump = '', star = false, extra = '' } = {}) => ({ html: `${mpMark(fav.agent, fav.account)}${fav.model}${extra}${star ? `<span style="margin-left:6px">${mpStar(true)}</span>` : ''}`, hl, kb: jump });
const mpModelRow = (model, { hl = false, current = false, fav = false, starHover = false, sub = true, level = '' } = {}) => ({ html: `${model}${current ? ic('check', 'xs') : ''}<span class="grow"></span>${mpStar(fav, starHover)}`, hl, sub, kb: level });
const MP_USAGE = { claude: 86, antigravity: 65, codex: 92 };
// The first menu as C draws it: favorites, then every agent (each account of one with several).
const mpFirstMenu = ({ hl = 'claude', search = false, favorites = true, jumps = true, perAccount = true, extra = [] } = {}) => [
  ...(search ? [mpSearchRow(), '—'] : []),
  ...(favorites ? [{ label: 'Favorites' }, ...MP_FAVORITES.map((fav, index) => mpFavRow(fav, { jump: jumps ? `⌘${index + 1}` : '', hl: hl === `fav${index}` })), '—'] : []),
  ...MP_AGENTS.flatMap((agent) => (agent.accounts && perAccount
    ? agent.accounts.map((account) => mpAccountRow(agent.id, account, { hl: hl === `${agent.id}:${account}` }))
    : [mpAgentRow(agent, { hl: hl === agent.id, left: agent.accounts ? undefined : MP_USAGE[agent.id] })])),
  ...extra,
];
const mpModelsMenu = (agentId, { hl = '', current = '', account, starHover = '', fav = true, sub = true, extra = [] } = {}) => [
  ...MP_AGENTS.find((agent) => agent.id === agentId).models.map((model) => mpModelRow(model, { hl: model === hl, current: model === current, fav: fav && MP_FAVORITES.some((entry) => entry.agent === agentId && entry.model === model && (!entry.account || entry.account === account)), starHover: model === starHover, sub })),
  ...extra,
];
const mpEffortMenu = (level = 'High', levels = ['Low', 'Medium', 'High', 'Xhigh', 'Max']) => [{ label: 'Effort' }, ...levels.map((name) => ({ html: `${name}${name === level ? `<span class="grow"></span>${ic('check', 'xs')}` : ''}`, hl: name === level }))];
