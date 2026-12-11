// Model picker round 3: unified single-popover picker (t3-clawd & t3code inspired).
// Loaded after board/mock.js, planned-ui, composer-subthreads, model-picker and model-picker-2;
// names start with mp3 so they don't clash.

const MP3_TABS = [
  { key: 'favorites', kind: 'favorites', label: 'Favorites' },
  { key: 'antigravity', agent: 'antigravity', label: 'Google Antigravity', left: 100 },
  { key: 'claude', agent: 'claude', label: 'Claude Agent', left: 15 },
  { key: 'devin:work', agent: 'devin', account: 'work', label: 'alex.work@gmail.com', short: 'alex.work', left: 4 },
  { key: 'devin:personal', agent: 'devin', account: 'personal', label: 'alex.personal@gmail.com', short: 'alex.personal', left: 3 },
  { key: 'devin:side', agent: 'devin', account: 'side', label: 'alex.side@gmail.com', short: 'alex.side', left: 0, resets: 'Dec 13' },
];

const MP3_CLAUDE_MODELS = [
  { name: 'Opus 5.5', agent: 'claude', jump: '⌘1', current: true, fav: true },
  { name: 'Sonnet 5.5', agent: 'claude', jump: '⌘2', fav: true },
  { name: 'Fable 5.2', agent: 'claude', jump: '⌘3' },
  { name: 'Haiku 5.5', agent: 'claude', jump: '⌘4' },
];

const MP3_FAV_MODELS = [
  { name: 'Opus 5.5', agent: 'claude', jump: '⌘1', current: true, fav: true },
  { name: 'Gemini 4 Neon', agent: 'antigravity', jump: '⌘2', fav: true },
  { name: 'SWE-2.1', agent: 'devin', account: 'work', jump: '⌘3', fav: true },
  { name: 'Claude Opus 5.5', agent: 'devin', account: 'personal', jump: '⌘4', fav: true },
];

const MP3_DEVIN_MODELS = [
  { name: 'Claude Opus 5.5', agent: 'devin', account: 'work', jump: '⌘1', current: true, fav: true },
  { name: 'Claude Sonnet 5.5 (Extended)', agent: 'devin', account: 'work', jump: '⌘2' },
  { name: 'SWE-2.1', agent: 'devin', account: 'work', jump: '⌘3', fav: true },
  { name: 'SWE-2 Flash', agent: 'devin', account: 'work', jump: '⌘4' },
  { name: 'Gemini 4 Neon', agent: 'devin', account: 'work' },
];

const mp3TabMark = (tab, size = 16) => {
  if (tab.kind === 'favorites') {
    return `<span style="color:var(--t);display:inline-flex">${mpStar(true)}</span>`;
  }
  if (tab.account) return mp2Square(tab.agent, tab.account, size);
  return csLogo(tab.agent, { size: size - 1 });
};

const mp3UsageBar = (left) => {
  if (left === undefined) return '';
  const color = left === 0 ? 'var(--ph)' : left <= 10 ? 'var(--del)' : 'var(--ok)';
  const width = left === 0 ? 100 : Math.max(left, 8);
  const opacity = left === 0 ? 0.35 : 1;
  return `<span style="position:absolute;left:5px;right:5px;bottom:2px;height:2.5px;border-radius:2px;background:rgba(255,255,255,.12);overflow:hidden"><i style="display:block;height:100%;width:${width}%;border-radius:2px;background:${color};opacity:${opacity}"></i></span>`;
};

// Top horizontal provider/account tab bar (t3-clawd style).
const mp3TopBar = ({
  selected = 'claude',
  mode = 'per-account', // 'per-account' | 'agent-only' | 'usage-pills'
  usageBars = true,
  activeMeta = true,
} = {}) => {
  const tabs = mode === 'agent-only'
    ? [
      MP3_TABS[0],
      MP3_TABS[1],
      MP3_TABS[2],
      { key: 'devin', agent: 'devin', label: 'Devin', left: 4 },
    ]
    : MP3_TABS;

  const activeTab = tabs.find((t) => t.key === selected) || tabs[2];
  const buttons = tabs.map((tab, idx) => {
    const on = tab.key === selected;
    const dim = tab.left === 0;
    const sep = idx === 1 ? '<span style="width:1px;height:16px;background:var(--b);margin:0 2px;flex:none"></span>' : '';
    if (mode === 'usage-pills') {
      const badge = tab.kind === 'favorites'
        ? ''
        : `<span style="font-size:10.5px;color:${tab.left !== undefined && tab.left > 0 && tab.left < 10 ? 'var(--del)' : 'var(--mu)'}">${tab.resets ? tab.resets : `${tab.left}%`}</span>`;
      return `${sep}<span class="row g1" style="height:26px;padding:0 7px;border-radius:6px;flex:none;${on ? 'background:var(--sel);border:1px solid var(--b);color:var(--t)' : 'border:1px solid transparent;color:var(--mu)'};${dim ? 'opacity:.55' : ''}">${mp3TabMark(tab, 14)}${badge}</span>`;
    }
    return `${sep}<span style="position:relative;width:30px;height:${usageBars && tab.left !== undefined ? 30 : 28}px;border-radius:6px;display:inline-grid;place-items:center;flex:none;${on ? 'background:var(--sel);box-shadow:inset 0 0 0 1px var(--b)' : ''};${dim ? 'opacity:.5' : ''}">${mp3TabMark(tab, 16)}${usageBars ? mp3UsageBar(tab.left) : ''}</span>`;
  }).join('');

  const metaText = activeTab.kind === 'favorites'
    ? 'Favorites'
    : activeTab.account
      ? `<span class="trunc">${activeTab.short}</span><span style="color:${activeTab.left < 10 && activeTab.left > 0 ? 'var(--del)' : 'var(--ph)'}">${activeTab.resets || `${activeTab.left}%`}</span>`
      : `<span class="trunc">${activeTab.label}</span><span style="color:var(--ph)">${activeTab.left}%</span>`;

  const meta = activeMeta && mode !== 'usage-pills'
    ? `<span class="grow"></span><span class="row g1 xs trunc" style="color:var(--mu);max-width:130px">${metaText}</span>`
    : '';

  const subRow = mode === 'agent-only' && selected === 'devin'
    ? `<div class="row g1" style="padding:5px 8px;border-top:1px solid var(--bv);background:rgba(0,0,0,.1);overflow:hidden">${['work', 'personal', 'side'].map((k, i) => {
      const acc = MP2_ACCOUNTS[k];
      const on = i === 0;
      const usage = acc.resets || `${acc.left}%`;
      const uCol = acc.left > 0 && acc.left < 10 ? 'var(--del)' : 'var(--ph)';
      return `<span class="row g1 xs trunc" style="padding:3px 7px;border-radius:5px;${on ? 'background:var(--sel);color:var(--t);border:1px solid var(--b)' : 'color:var(--mu);border:1px solid transparent'};${acc.left === 0 ? 'opacity:.55' : ''}"><span style="width:7px;height:7px;border-radius:50%;background:${acc.color};flex:none"></span><span class="trunc">${acc.short}</span><span style="color:${uCol}">${usage}</span></span>`;
    }).join('')}</div>`
    : '';

  return `<div style="border-bottom:1px solid var(--bv);background:rgba(0,0,0,.14);flex:none"><div class="row g1" style="padding:6px 8px">${buttons}${meta}</div>${subRow}</div>`;
};

// Left vertical icon rail (t3code classic style).
const mp3LeftRail = ({ selected = 'claude', usageBars = true } = {}) => {
  const items = MP3_TABS.map((tab, idx) => {
    const on = tab.key === selected;
    const dim = tab.left === 0;
    const sep = idx === 1 ? '<div style="width:20px;height:1px;background:var(--b);margin:3px 0"></div>' : '';
    return `${sep}<div style="position:relative;width:32px;height:${usageBars && tab.left !== undefined ? 34 : 30}px;border-radius:6px;display:grid;place-items:center;${on ? 'background:rgba(255,255,255,.08)' : ''};${dim ? 'opacity:.5' : ''}">${mp3TabMark(tab, 17)}${usageBars ? mp3UsageBar(tab.left) : ''}${on ? '<span style="position:absolute;right:-5px;top:50%;margin-top:-8px;width:2.5px;height:16px;border-radius:2px;background:var(--ac)"></span>' : ''}</div>`;
  }).join('');
  return `<div class="col g1" style="width:44px;flex:none;padding:6px;background:rgba(0,0,0,.16);border-right:1px solid var(--bv);align-items:center">${items}<div class="grow"></div><div style="width:28px;height:28px;border-radius:6px;display:grid;place-items:center;color:var(--ph)">${ic('settings', 'xs')}</div></div>`;
};

// Left named sidebar (unified two-column split).
const mp3NamedSidebar = ({ selected = 'devin:work', w = 192 } = {}) => {
  const rows = MP3_TABS.map((tab, idx) => {
    const on = tab.key === selected;
    const dim = tab.left === 0;
    const sep = idx === 1 ? '<div style="height:1px;background:var(--bv);margin:4px 6px"></div>' : '';
    const usage = tab.kind === 'favorites'
      ? ''
      : `<span class="xs none" style="color:${tab.left > 0 && tab.left < 10 ? 'var(--del)' : 'var(--ph)'}">${tab.resets || `${tab.left}%`}</span>`;
    return `${sep}<div class="row g15" style="height:28px;padding:0 8px;border-radius:6px;font-size:12.5px;${on ? 'background:var(--sel);color:var(--t)' : dim ? 'color:var(--ph)' : 'color:var(--mu)'}">${mp3TabMark(tab, 14)}<span class="trunc grow">${tab.label}</span>${usage}</div>`;
  }).join('');
  return `<div class="col" style="width:${w}px;flex:none;padding:6px;background:rgba(0,0,0,.14);border-right:1px solid var(--bv);gap:1px">${rows}<div class="grow"></div><div class="row g15 xs" style="height:26px;padding:0 8px;color:var(--ph)">${ic('settings', 'xs')}<span>Manage Models…</span></div></div>`;
};

// Search input with subtle accent underline (t3-clawd style).
const mp3Search = ({ query = '', accent = '#74ade8', placeholder = 'Search models…' } = {}) =>
  `<div class="row g2" style="height:36px;padding:0 12px;border-bottom:1.5px solid ${accent};font-size:13px;flex:none">${ic('search', 'xs mu')}<span class="trunc" style="color:${query ? 'var(--t)' : 'var(--ph)'}">${query || placeholder}</span>${query ? '<span style="width:1.5px;height:14px;background:var(--ac);margin-left:-6px"></span>' : ''}</div>`;

const mp3ModelRow = (item, { hl = false, query = '', showAgent = true, starHover = false, sub = '' } = {}) => {
  const mark = showAgent
    ? (item.account ? mp2Square(item.agent, item.account, 15) : csLogo(item.agent, { size: 14 }))
    : '';
  return `<div class="row g2" style="height:30px;padding:0 9px;border-radius:6px;font-size:13px;${hl ? 'background:var(--hov);color:var(--t)' : 'color:var(--t)'}">${mark}<span class="trunc">${mp2Highlight(item.name, query)}</span>${item.current ? mp2Check() : ''}${sub ? `<span class="xs trunc" style="color:var(--ph)">${sub}</span>` : ''}<span class="grow"></span>${starHover || item.fav ? mpStar(!!item.fav, starHover) : ''}${item.jump ? mpKbd(item.jump) : ''}</div>`;
};

const mp3ModelsList = ({
  items = MP3_CLAUDE_MODELS,
  hlIndex = 0,
  query = '',
  showAgent = true,
  starHoverIndex = -1,
  showMore = false,
  scrollable = false,
} = {}) => {
  const rows = items.map((item, idx) => mp3ModelRow(item, {
    hl: idx === hlIndex,
    query,
    showAgent,
    starHover: idx === starHoverIndex,
    sub: item.sub || '',
  })).join('');
  const more = showMore ? '<div class="sm" style="padding:5px 10px 2px;color:var(--ph)">Show more</div>' : '';
  const bar = scrollable ? '<span style="position:absolute;top:8px;right:3px;width:4px;height:54px;border-radius:3px;background:rgba(220,224,229,.2)"></span>' : '';
  return `<div style="position:relative;padding:6px;flex:1;min-height:0;overflow:hidden">${rows}${more}${bar}</div>`;
};

// Inline Effort / Reasoning segmented bar (t3-clawd style).
const mp3EffortBar = ({
  style = 'segmented', // 'segmented' | 'inline-row' | 'none'
  model = 'Opus 5.5',
  level = 'High',
  levels = ['Low', 'Medium', 'High', 'Xhigh', 'Max'],
  accent = 'var(--ac)',
} = {}) => {
  if (style === 'none') return '';
  if (style === 'inline-row') {
    const pills = levels.map((name) => {
      const on = name === level;
      const short = name === 'Medium' ? 'Med' : name;
      return `<span style="padding:3px 7px;border-radius:5px;font-size:11.5px;white-space:nowrap;${on ? `background:var(--sel);color:${accent};font-weight:500` : 'color:var(--mu)'}">${short}</span>`;
    }).join('');
    return `<div class="row g2" style="padding:7px 10px;border-top:1px solid var(--bv);flex:none"><span class="xs" style="color:var(--mu)">Effort</span><span class="grow"></span><div class="row" style="gap:2px;padding:2px;border-radius:7px;background:rgba(0,0,0,.22);border:1px solid var(--bv)">${pills}</div></div>`;
  }
  const segs = levels.map((name) => {
    const on = name === level;
    return `<span style="flex:1;text-align:center;padding:4px 4px;border-radius:5px;font-size:12px;white-space:nowrap;${on ? `background:var(--sel);color:${accent};font-weight:500;box-shadow:inset 0 0 0 1px rgba(116,173,232,.25)` : 'color:var(--mu)'}">${name}</span>`;
  }).join('');
  return `<div style="padding:8px 10px 9px;border-top:1px solid var(--bv);flex:none"><div class="row xs" style="padding:0 2px 6px;color:var(--ph)"><span>Effort</span><span class="grow"></span><span style="color:var(--mu)">${model}</span></div><div class="row" style="gap:2px;padding:3px;border-radius:8px;background:rgba(0,0,0,.22);border:1px solid var(--bv)">${segs}</div></div>`;
};

// Docked right Effort column (t3code classic style).
const mp3EffortColumn = ({ model = 'Opus 5.5', level = 'High', levels = ['Low', 'Medium', 'High', 'Xhigh', 'Max'] } = {}) =>
  `<div class="col none" style="width:144px;border-left:1px solid var(--bv);background:rgba(0,0,0,.08)"><div class="row xs" style="height:36px;padding:0 10px;border-bottom:1px solid var(--bv);color:var(--mu)"><span>Effort</span><span class="grow"></span><span class="trunc" style="color:var(--ph)">${model}</span></div><div style="padding:6px">${levels.map((name) => `<div class="row g2" style="height:28px;padding:0 8px;border-radius:6px;font-size:13px;${name === level ? 'background:var(--hov);color:var(--t)' : 'color:var(--mu)'}"><span class="grow">${name}</span>${name === level ? mp2Check() : ''}</div>`).join('')}</div></div>`;

// Bottom toolbar footer.
const mp3Footer = ({
  kind = 'pills', // 'pills' | 'segmented-speed' | 'switches' | 'compact-effort'
  fast = false,
  ultracode = false,
  showManage = true,
} = {}) => {
  if (kind === 'switches') {
    return `<div style="padding:4px 6px;border-top:1px solid var(--bv);flex:none">
      ${mp2SettingRow({ label: 'Fast mode', toggle: fast })}
      ${mp2SettingRow({ label: 'Ultracode', toggle: ultracode })}
      ${showManage ? `<div class="hr" style="margin:4px 0"></div><div class="it" style="height:26px;padding:0 8px;gap:8px;color:var(--mu)">${ic('settings', 'xs')}<span>Manage Models…</span></div>` : ''}
    </div>`;
  }
  if (kind === 'compact-effort') {
    return `<div class="row g15 xs" style="height:38px;padding:0 10px;border-top:1px solid var(--bv);background:rgba(0,0,0,.14);flex:none">
      <span class="row g1" style="padding:4px 8px;border-radius:6px;background:var(--sel);border:1px solid var(--b);color:var(--t)">Effort · High ${ic('chev-down', 'xs mu')}</span>
      <span style="padding:4px 8px;border-radius:6px;border:1px solid var(--bv);color:var(--mu)">Fast mode</span>
      <span style="padding:4px 8px;border-radius:6px;border:1px solid var(--bv);color:var(--mu)">Ultracode</span>
      <span class="grow"></span>
      <span style="color:var(--ph);display:inline-flex">${ic('settings', 'xs')}</span>
    </div>`;
  }
  const speedPart = kind === 'segmented-speed'
    ? `<span class="row" style="padding:2px;border-radius:7px;background:rgba(0,0,0,.22);border:1px solid var(--bv)"><span style="padding:3px 8px;border-radius:5px;${!fast ? 'background:var(--sel);color:var(--t)' : 'color:var(--mu)'}">Standard</span><span style="padding:3px 8px;border-radius:5px;${fast ? 'background:var(--sel);color:var(--t)' : 'color:var(--mu)'}">Fast</span></span>`
    : `<span style="padding:4px 9px;border-radius:6px;border:1px solid ${fast ? 'var(--bf)' : 'var(--bv)'};background:${fast ? 'rgba(116,173,232,.14)' : 'rgba(255,255,255,.03)'};color:${fast ? 'var(--t)' : 'var(--mu)'}">Fast mode</span>`;

  const ultraPart = `<span style="padding:4px 9px;border-radius:6px;border:1px solid ${ultracode ? 'var(--bf)' : 'var(--bv)'};background:${ultracode ? 'rgba(116,173,232,.14)' : 'rgba(255,255,255,.03)'};color:${ultracode ? 'var(--t)' : 'var(--mu)'}">Ultracode</span>`;
  const managePart = showManage
    ? `<span class="row g1" style="color:var(--mu)">${ic('settings', 'xs')}<span>Manage…</span></span>`
    : '';

  return `<div class="row g15 xs" style="height:40px;padding:0 10px;border-top:1px solid var(--bv);background:rgba(0,0,0,.14);flex:none">${speedPart}${ultraPart}<span class="grow"></span>${managePart}</div>`;
};

const mp3Popover = (inner, { w = 360 } = {}) =>
  `<div style="width:${w}px;background:var(--panel);border:1px solid var(--b);border-radius:12px;box-shadow:0 16px 40px rgba(0,0,0,.55);overflow:hidden;display:flex;flex-direction:column">${inner}</div>`;

const mp3Scene = (popoverHtml, { w = 680, h = 470, chipAgent = 'claude', chipLabel = 'Opus 5.5 · High' } = {}) =>
  mp2Scene(popoverHtml, { w, h, chipAgent, chipLabel, align: 'flex-end' });
