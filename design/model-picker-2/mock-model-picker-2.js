// Model picker round 2: pieces shared by its topics. Loaded after board/mock.js,
// planned-ui, composer-subthreads and model-picker/mock-model-picker.js; names start
// with mp2 so they don't clash.

const MP2_ACCOUNTS = {
  work: { email: 'alex.work@gmail.com', short: 'alex.work', color: '#45a86b', left: 4 },
  personal: { email: 'alex.personal@gmail.com', short: 'alex.personal', color: '#d49553', left: 3 },
  side: { email: 'alex.side@gmail.com', short: 'alex.side', color: '#a275c7', left: 0, resets: 'Dec 13' },
};

const MP2_CLAUDE_MODELS = [
  'Opus 5.5',
  'Fable 5.2',
  'Sonnet 5.5',
  'Haiku 5.5',
];

const MP2_LONG_MODELS = [
  'Claude Opus 5.5',
  'Claude Sonnet 5.5 (Extended Context)',
  'SWE-2.1',
  'SWE-2',
  'SWE-2 Flash',
  'Gemini 4 Neon',
  'Gemini 4 Hydrogen Preview',
  'GPT-6.1 Sol',
  'GPT-6.1 Terra',
  'deepseek/deepseek-r1-0528:free',
  'qwen/qwen3-coder-480b-instruct',
  'Haiku 5.5',
];

const MP2_EFFORT_LEVELS = ['Default', 'Low', 'Medium', 'High', 'Xhigh', 'Max'];
const MP2_EFFORT_SHORT = ['Auto', 'Low', 'Med', 'High', 'Xhigh', 'Max'];

const mp2Square = (agent, account, size = 16) =>
  `<span style="width:${size}px;height:${size}px;border-radius:${Math.round(size / 3.5)}px;background:${MP2_ACCOUNTS[account].color};display:inline-grid;place-items:center;flex:none">${csLogo(agent, { size: size - 5, color: '#fff' })}</span>`;

const mp2Check = () =>
  `<span style="color:var(--ac);display:inline-flex;flex:none">${ic('check', 'xs')}</span>`;

const mp2Highlight = (text, query) => {
  if (!query) return text;
  const idx = text.toLowerCase().indexOf(query.toLowerCase());
  if (idx < 0) return text;
  return `${text.slice(0, idx)}<span style="color:var(--ac);font-weight:600">${text.slice(idx, idx + query.length)}</span>${text.slice(idx + query.length)}`;
};

// First menu rows (no search field by default).
const mp2TargetRow = ({ icon, label, usage = '', usageColor, dim = false, hl = false }) =>
  `<div class="it ${hl ? 'hl' : ''} ${dim ? 'dis' : ''}" style="height:28px;padding:0 8px;gap:8px">${icon}<span class="trunc grow">${label}</span>${usage ? `<span class="xs none" style="color:${usageColor || 'var(--ph)'}">${usage}</span>` : ''}<span class="none" style="color:var(--ph);display:inline-flex">${ic('chev-right', 'xs')}</span></div>`;

const mp2FirstMenu = ({
  hl = 'claude',
  accountFormat = 'only', // 'only' | 'grouped' | 'short' | 'prefixed'
  favorites = false,
  w = 232,
  tip = '',
} = {}) => {
  const rows = [];
  if (favorites) {
    rows.push(`<div class="row g1 xs" style="padding:4px 8px 2px;color:var(--ph)">${mpStar(true)}<span>Favorites</span></div>`);
    rows.push(`<div class="it" style="height:26px;padding:0 8px;gap:8px">${csLogo('claude', { size: 14 })}<span class="trunc grow">Opus 5.5</span><span class="xs" style="color:var(--ph)">⌘1</span></div>`);
    rows.push(`<div class="it" style="height:26px;padding:0 8px;gap:8px">${csLogo('antigravity', { size: 14 })}<span class="trunc grow">Gemini 4 Neon</span><span class="xs" style="color:var(--ph)">⌘2</span></div>`);
    rows.push('<div class="hr"></div>');
  }
  rows.push(mp2TargetRow({
    icon: csLogo('antigravity', { size: 14 }),
    label: 'Google Antigravity',
    usage: '100%',
    hl: hl === 'antigravity',
  }));
  rows.push(mp2TargetRow({
    icon: csLogo('claude', { size: 14 }),
    label: 'Claude Agent',
    usage: '15%',
    hl: hl === 'claude',
  }));
  if (accountFormat === 'grouped') {
    rows.push('<div class="hr"></div>');
    rows.push('<div class="lbl" style="padding-top:3px">Devin</div>');
  }
  for (const key of ['work', 'personal', 'side']) {
    const acc = MP2_ACCOUNTS[key];
    const label = accountFormat === 'prefixed'
      ? `Devin · ${acc.email}`
      : accountFormat === 'short'
        ? acc.short
        : acc.email;
    rows.push(mp2TargetRow({
      icon: mp2Square('devin', key, 15),
      label,
      usage: acc.resets ? acc.resets : `${acc.left}%`,
      usageColor: acc.left > 0 && acc.left < 10 ? 'var(--del)' : 'var(--ph)',
      dim: acc.left === 0,
      hl: hl === `devin:${key}`,
    }));
  }
  return `<div class="menu" style="position:relative;width:${w}px;min-width:0;padding:4px;overflow:visible">${rows.join('')}${tip}</div>`;
};

const mp2SearchHeader = ({ query = '', placeholder = 'Search models…', focused = true, strip = false } = {}) => {
  if (strip) {
    return `<div class="row g15" style="height:28px;padding:0 10px;border-bottom:1px solid var(--b);background:rgba(116,173,232,.07);font-size:12px"><span style="color:var(--ph)">Filter:</span><span style="color:var(--t)">${query}</span><span style="width:1px;height:13px;background:var(--ac)"></span></div>`;
  }
  return `<div class="row g2" style="height:34px;padding:0 10px;border-bottom:1px solid var(--b);font-size:13px;flex:none">${ic('search', 'xs mu')}<span class="trunc" style="color:${query ? 'var(--t)' : 'var(--ph)'}">${query || placeholder}</span>${focused && !query ? '<span style="width:1.5px;height:14px;background:var(--ac);margin-left:-7px"></span>' : ''}${focused && query ? '<span style="width:1.5px;height:14px;background:var(--ac);margin-left:-6px"></span>' : ''}</div>`;
};

const mp2ModelRow = ({
  name,
  query = '',
  current = false,
  hl = false,
  fav = false,
  starHover = false,
  agentBadge = '',
  agentSuffix = '',
}) =>
  `<div class="it ${hl ? 'hl' : ''}" style="height:27px;padding:0 8px;gap:6px">${agentBadge}<span class="trunc">${mp2Highlight(name, query)}</span>${current ? mp2Check() : ''}${agentSuffix ? `<span class="xs trunc" style="color:var(--ph)">${agentSuffix}</span>` : ''}<span class="grow"></span>${mpStar(fav, starHover)}</div>`;

// Effort controls at the bottom of the models menu.
const mp2EffortControl = (kind = 'segmented', { level = 'High', openRow = false } = {}) => {
  if (kind === 'none') return '';
  if (kind === 'segmented') {
    const segs = MP2_EFFORT_SHORT.map((name) => {
      const on = name === level || (name === 'Auto' && level === 'Default');
      return `<span style="flex:1;text-align:center;padding:3px 2px;border-radius:4px;font-size:11px;white-space:nowrap;${on ? 'background:var(--sel);color:var(--t);font-weight:500' : 'color:var(--mu)'}">${name}</span>`;
    }).join('');
    return `<div style="padding:4px 6px 2px"><div class="xs" style="color:var(--ph);padding:0 2px 4px">Effort</div><div class="row" style="gap:2px;padding:2px;border-radius:6px;background:var(--ed);border:1px solid var(--bv)">${segs}</div></div>`;
  }
  if (kind === 'row') {
    return `<div class="it ${openRow ? 'hl' : ''}" style="height:27px;padding:0 8px;gap:8px"><span class="grow">Effort</span><span class="sm" style="color:var(--mu)">${level}</span><span style="color:var(--ph);display:inline-flex">${ic('chev-right', 'xs')}</span></div>`;
  }
  if (kind === 'chips') {
    const chips = MP2_EFFORT_LEVELS.map((name) => {
      const on = name === level;
      return `<span style="padding:2px 7px;border-radius:5px;font-size:11.5px;border:1px solid ${on ? 'var(--bf)' : 'var(--bv)'};background:${on ? 'rgba(116,173,232,.14)' : 'var(--ed)'};color:${on ? 'var(--t)' : 'var(--mu)'}">${name}</span>`;
    }).join('');
    return `<div style="padding:4px 8px 4px"><div class="xs" style="color:var(--ph);margin-bottom:5px">Effort</div><div style="display:flex;flex-wrap:wrap;gap:4px">${chips}</div></div>`;
  }
  if (kind === 'stepper') {
    return `<div class="it" style="height:27px;padding:0 8px;gap:8px"><span class="grow">Effort</span><span class="row" style="gap:4px;padding:1px 4px;border-radius:5px;background:var(--ed);border:1px solid var(--bv);font-size:12px"><span style="color:var(--ph);padding:0 3px">‹</span><span style="color:var(--t);min-width:44px;text-align:center">${level}</span><span style="color:var(--ph);padding:0 3px">›</span></span></div>`;
  }
  return '';
};

const mp2SettingRow = ({ label, value = '', toggle, icon = '', hl = false }) => {
  if (toggle !== undefined) {
    return `<div class="it ${hl ? 'hl' : ''}" style="height:27px;padding:0 8px;gap:8px">${icon}<span class="grow trunc">${label}</span>${puSwitch(toggle)}</div>`;
  }
  return `<div class="it ${hl ? 'hl' : ''}" style="height:27px;padding:0 8px;gap:8px">${icon}<span class="grow trunc">${label}</span><span class="sm" style="color:var(--mu)">${value}</span><span style="color:var(--ph);display:inline-flex">${ic('chev-right', 'xs')}</span></div>`;
};

const mp2ModelsMenu = ({
  w = 256,
  search = true,
  searchQuery = '',
  searchStrip = false,
  searchFocused = true,
  models = MP2_CLAUDE_MODELS,
  current = 'Opus 5.5',
  hl = '',
  favs = ['Opus 5.5'],
  starHover = '',
  maxListH = 0, // >0 shows bounded scrollable region with scrollbar thumb
  otherMatches = [],
  effort = 'segmented', // 'segmented' | 'row' | 'chips' | 'stepper' | 'none'
  effortLevel = 'High',
  effortOpen = false,
  speedKind = 'plain-row', // 'plain-row' | 'toggle' | 'bolt-row'
  speedOpen = false,
  speedFast = false,
  ultracode = true,
  manageIcon = true,
  scrollAll = false,
  widthNote = '',
} = {}) => {
  const modelRowsHtml = models.map((name) => mp2ModelRow({
    name,
    query: searchQuery,
    current: name === current,
    hl: name === hl,
    fav: favs.includes(name),
    starHover: name === starHover,
  })).join('');

  const otherHtml = otherMatches.length
    ? `<div class="hr"></div><div class="lbl" style="padding-top:2px">Other agents</div>${otherMatches.map((entry) => mp2ModelRow({
      name: entry.model,
      query: searchQuery,
      agentBadge: entry.account ? mp2Square(entry.agent, entry.account, 14) : csLogo(entry.agent, { size: 13 }),
      agentSuffix: entry.label,
    })).join('')}`
    : '';

  const scrollbar = maxListH > 0
    ? '<span style="position:absolute;top:6px;right:2px;width:4px;height:66px;border-radius:3px;background:rgba(220,224,229,.22)"></span>'
    : '';

  const listBlock = maxListH > 0
    ? `<div style="position:relative;max-height:${maxListH}px;overflow:hidden;padding:4px 8px 4px 4px">${modelRowsHtml}${otherHtml}${scrollbar}</div>`
    : `<div style="padding:4px">${modelRowsHtml}${otherHtml}</div>`;

  const speedRow = speedKind === 'toggle'
    ? mp2SettingRow({ label: 'Fast mode', toggle: speedFast })
    : mp2SettingRow({
      label: 'Speed',
      value: speedFast ? 'Fast' : 'Standard',
      icon: speedKind === 'bolt-row' ? ic('zap', 'xs') : '',
      hl: speedOpen,
    });

  const footerRows = [
    mp2EffortControl(effort, { level: effortLevel, openRow: effortOpen }),
    speedRow,
    ultracode ? mp2SettingRow({ label: 'Ultracode', toggle: false }) : '',
    '<div class="hr"></div>',
    `<div class="it" style="height:27px;padding:0 8px;gap:8px">${manageIcon ? ic('settings', 'xs') : ''}<span>Manage Models…</span></div>`,
  ].filter(Boolean).join('');

  const footerBlock = scrollAll
    ? ''
    : `<div style="border-top:1px solid var(--bv);padding:4px;flex:none">${footerRows}</div>`;

  const body = scrollAll
    ? `<div style="position:relative;max-height:245px;overflow:hidden;padding:4px 8px 4px 4px">${modelRowsHtml}<div class="hr"></div>${footerRows}${scrollbar}</div>`
    : `${listBlock}${footerBlock}`;

  return `<div class="menu" style="position:relative;width:${w}px;min-width:0;padding:0;overflow:hidden;display:flex;flex-direction:column">${search ? mp2SearchHeader({ query: searchQuery, focused: searchFocused, strip: searchStrip }) : ''}${body}${widthNote}</div>`;
};

const mp2SmallSubmenu = (title, items, { current = '', w = 136, marginTop = 0 } = {}) => {
  const rows = items.map((item) => {
    const label = typeof item === 'string' ? item : item.label;
    const icon = typeof item === 'string' ? '' : (item.icon || '');
    const on = label === current;
    return `<div class="it ${on ? 'hl' : ''}" style="height:26px;padding:0 8px;gap:6px">${icon}<span class="grow">${label}</span>${on ? mp2Check() : ''}</div>`;
  }).join('');
  return `<div class="menu" style="position:relative;width:${w}px;min-width:0;padding:4px;margin-top:${marginTop}px;align-self:flex-start">${title ? `<div class="lbl" style="padding-top:3px">${title}</div>` : ''}${rows}</div>`;
};

// Scene with composer at bottom and cascading menus floating above it.
const mp2Scene = (menusHtml, {
  w = 720,
  h = 460,
  chipAgent = 'antigravity',
  chipLabel = 'Gemini 4 Neon · High',
  composerText = '',
  align = 'flex-start',
} = {}) => {
  const chip = csChip(`${csLogo(chipAgent, { size: 13 })}${chipLabel} ${ic('chev-down', 'xs mu')}`, 'background:rgba(255,255,255,.07)');
  const modeChip = csChip(`YOLO ${ic('chev-down', 'xs mu')}`);
  const composer = csComposer({
    text: composerText,
    placeholder: 'Ask anything…',
    working: false,
    left: `${chip}${modeChip}`,
    right: `${ic('mic', 'sm mu')}`,
    send: csSendOn(),
  });
  return csFrame(`<div class="col" style="height:100%"><div class="grow" style="display:flex;align-items:flex-end;padding-bottom:8px;padding-left:22px"><div class="row" style="align-items:${align};gap:6px">${menusHtml}</div></div>${composer}<div style="height:12px"></div></div>`, { w, h, pad: '0 18px' });
};

// Turn scene for Topic 6: shows both a finished turn footer and a running turn header.
const mp2TurnScene = ({
  showRunningModel = false,
  showFooterModel = false,
  footerTooltip = '',
  midTurnSwitch = false,
  w = 660,
  h = 370,
} = {}) => {
  const runningRight = showRunningModel
    ? '<span class="grow"></span><span class="sm" style="color:var(--mu)">Gemini 4 Neon · High</span>'
    : '';
  const footerModel = showFooterModel
    ? '<span class="xs" style="color:var(--ph)">·</span><span class="xs" style="color:var(--ph)">Gemini 4 Neon · High</span>'
    : '';
  const footerTip = footerTooltip
    ? csTip(footerTooltip, 'left:128px;top:156px')
    : '';
  const midSwitchRow = midTurnSwitch
    ? '<div class="row g2" style="margin:6px 0 8px"><div class="grow" style="height:1px;background:var(--bv)"></div><span class="xs" style="color:var(--ph)">Sonnet 5.5 → Opus 5.5</span><div class="grow" style="height:1px;background:var(--bv)"></div></div>'
    : '';

  return csFrame(`
    <div style="position:relative">
      ${puBubble('Move the search bar into the models menu and drop the agent prefix on account rows.', { style: 'padding:2px 0 8px' })}
      ${puFold('Worked for 42s')}
      ${puPara('Updated the first menu to show account names only and moved search to the models menu.', 'padding:2px 0 6px')}
      <div class="row" style="gap:10px;color:var(--ph);padding:2px 0 14px">
        ${['copy', 'fork', 'reply', 'subchat', 'volume'].map((name) => ic(name, 'xs')).join('')}
        <span class="xs" style="${footerTooltip ? 'color:var(--t);text-decoration:underline dotted var(--ph)' : ''}">23:14</span>
        ${footerModel}
      </div>
      ${footerTip}
      ${puBubble('Now check the keyboard navigation tests.', { style: 'padding:2px 0 8px' })}
      <div class="row g2" style="height:24px;color:var(--mu);font-size:13px"><span>Working for 17s</span>${runningRight}</div>
      <div style="height:1px;background:var(--bv);margin:3px 0 8px"></div>
      ${midSwitchRow}
      <div class="row g2" style="height:24px;color:var(--mu);font-size:13px">${ic('search', 'xs')}<span class="trunc">Running <span class="mono-font" style="font-size:12px">cargo test -p app model_picker</span></span></div>
    </div>
  `, { w, h, pad: '14px 22px' });
};
