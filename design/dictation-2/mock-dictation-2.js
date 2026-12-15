// Dictation 2 mocks: agentZ's composer, Settings sheet and window in One Dark at real sizes.
// Self-contained over ../board/mock.js; every public helper starts with d2.

Object.assign(ICONS, {
  mic: '<path d="M12 2a3 3 0 0 0-3 3v7a3 3 0 0 0 6 0V5a3 3 0 0 0-3-3Z"/><path d="M19 10v2a7 7 0 0 1-14 0v-2"/><line x1="12" x2="12" y1="19" y2="22"/>',
  'mic-off': '<line x1="2" x2="22" y1="2" y2="22"/><path d="M9 5v3a3 3 0 0 0 5.12 2.12"/><path d="M15 9.34V5a3 3 0 0 0-5.94-.6"/><path d="M17 16.95A7 7 0 0 1 5 12v-2"/><path d="M18.36 18.36A7 7 0 0 0 19 12v-2"/><line x1="12" x2="12" y1="19" y2="22"/>',
  sparkles: '<path d="m12 3 1.9 5.8a2 2 0 0 0 1.3 1.3L21 12l-5.8 1.9a2 2 0 0 0-1.3 1.3L12 21l-1.9-5.8a2 2 0 0 0-1.3-1.3L3 12l5.8-1.9a2 2 0 0 0 1.3-1.3Z"/><path d="M5 3v4"/><path d="M19 17v4"/><path d="M3 5h4"/><path d="M17 19h4"/>',
  swap: '<path d="m16 3 4 4-4 4"/><path d="M20 7H4"/><path d="m8 21-4-4 4-4"/><path d="M4 17h16"/>',
  image: '<rect width="18" height="18" x="3" y="3" rx="2"/><circle cx="9" cy="9" r="2"/><path d="m21 15-3.1-3.1a2 2 0 0 0-2.8 0L6 21"/>',
  warning: '<path d="m21.73 18-8-14a2 2 0 0 0-3.48 0l-8 14A2 2 0 0 0 4 21h16a2 2 0 0 0 1.73-3"/><path d="M12 9v4"/><path d="M12 17h.01"/>',
  paperclip: '<path d="m21.44 11.05-9.19 9.19a6 6 0 0 1-8.49-8.49l8.57-8.57A4 4 0 1 1 18 8.84l-8.59 8.57a2 2 0 0 1-2.83-2.83l8.49-8.48"/>',
  'arrow-up': '<path d="m5 12 7-7 7 7"/><path d="M12 19V5"/>',
  keyboard2: '<rect width="20" height="16" x="2" y="4" rx="2"/><path d="M6 8h.01"/><path d="M10 8h.01"/><path d="M14 8h.01"/><path d="M18 8h.01"/><path d="M6 12h.01"/><path d="M10 12h.01"/><path d="M14 12h.01"/><path d="M18 12h.01"/><path d="M8 16h8"/>',
});

const D2 = {
  card: '#2f343e',
  outline: 'rgba(255,255,255,.05)',
  highlight: 'rgba(255,255,255,.03)',
  claude: '#d97757',
  error: '#d07277',
};

// Inline text --------------------------------------------------------------------------------
const d2Caret = () => '<span class="d2-caret"></span>';
const d2Ph = (text) => `<span style="color:var(--ph)">${text}</span>`;
const d2Muted = (text) => `<span class="d2-muted">${text}</span>`;
const d2Guess = (text) => `<span style="opacity:.5">${text}</span>`;
const d2New = (text) => `<span style="color:var(--ac)">${text}</span>`;
const d2Dim = (text) => `<span style="opacity:.45">${text}</span>`;
const d2Shimmer = (text) => `<span class="d2-shimmer">${text}</span>`;
const d2Changed = (text, heard = '') => `<span class="d2-change">${text}${heard ? `<span class="d2-heard">Heard: “${heard}”</span>` : ''}</span>`;
const d2Key = (text) => `<span class="d2-key">${text}</span>`;
const d2Err = (text) => `<span class="d2-err">${text}</span>`;

// Small controls -----------------------------------------------------------------------------
const d2Spin = () => '<span class="d2-spin" aria-label="working"></span>';
const d2X = () => `<span class="d2-x">${ic('x', 'xs')}</span>`;

function d2Bars(count, { color = 'error', h = 14, fade = false } = {}) {
  const heights = [8, 13, 5, 11, 7, 14, 4, 10, 6, 12, 9, 5, 13, 7, 11, 4];
  const bars = Array.from({ length: count }, (_, i) => {
    const height = Math.max(3, Math.round((heights[i % heights.length] / 14) * h));
    return `<i style="height:${height}px"></i>`;
  }).join('');
  return `<span class="d2-bars ${fade ? 'fade' : ''}" data-color="${color}" style="height:${h}px">${bars}</span>`;
}

function d2LevelRow() {
  const heights = [9, 19, 12, 26, 15, 30, 11, 22, 17, 27, 8, 20, 13, 24, 10, 18];
  const bars = Array.from({ length: 96 }, (_, i) => `<i style="height:${heights[i % heights.length]}px"></i>`).join('');
  return `<div class="d2-level-row">${bars}</div>`;
}

function d2Mic(kind, { tip = '', dot = false, hover = false } = {}) {
  const tooltip = tip ? `<span class="d2-tip ${tip.length > 30 ? 'long' : ''}">${tip}</span>` : '';
  const badge = dot ? '<span class="d2-dot"></span>' : '';
  const wrap = (cls, inner) => `<span class="d2-mic-wrap ${cls} ${hover ? 'hover' : ''}">${inner}${badge}${tooltip}</span>`;
  switch (kind) {
    case 'circle':
      return wrap('d2-mic-circle', ic('mic', 'sm'));
    case 'ghost':
      return wrap('d2-mic-ghost', ic('mic', 'sm'));
    case 'off':
      return wrap('d2-mic-circle dimmed', ic('mic-off', 'sm'));
    case 'spin':
      return wrap('d2-mic-circle', d2Spin());
    case 'stop':
      return wrap('d2-mic-ghost', '<span class="d2-stop"></span>');
    case 'pill': {
      const bars = d2Bars(5, { color: 'error', h: 14 });
      return wrap('d2-mic-pill', `${bars}<span class="d2-stop small"></span>`);
    }
    case 'ring':
      return wrap('d2-mic-ring', ic('mic', 'sm'));
    case 'sparkle':
      return wrap('d2-mic-ghost', ic('sparkles', 'sm'));
    case 'warn':
      return wrap('d2-mic-circle', `${ic('mic', 'sm')}<span class="d2-warn-badge">${ic('warning', 'xs')}</span>`);
    default:
      return '';
  }
}

function d2Btn(label, { kind = 'ghost', icon = '' } = {}) {
  return `<span class="d2-btn ${kind}">${icon ? ic(icon, 'xs') : ''}<span>${label}</span></span>`;
}
const d2Capsule = (html, { tone = '' } = {}) => `<span class="d2-capsule ${tone === 'black' ? 'black' : ''}">${html}</span>`;
const d2Toast = (html) => `<span class="d2-toast">${html}</span>`;
const d2Pop = (html, { w = 280 } = {}) => `<div class="d2-pop" style="width:${w}px">${html}</div>`;

function d2Menu(items, { w = 220 } = {}) {
  const rows = items.map(([label, meta = {}]) => {
    if (meta.sep) return '<div class="hr"></div>';
    if (meta.head) return `<div class="menu-head">${label}</div>`;
    const check = meta.check === true ? ic('check', 'xs') : meta.check === false ? '<span style="width:12px"></span>' : '';
    return `<div class="menu-row ${meta.hl ? 'hl' : ''} ${meta.dis ? 'dis' : ''}">${meta.icon ? ic(meta.icon, 'sm') : ''}${check}<span class="trunc" style="flex:1;min-width:0">${label}</span>${meta.key ? `<span class="menu-key">${meta.key}</span>` : ''}</div>`;
  }).join('');
  return `<div class="d2-menu" style="width:${w}px">${rows}</div>`;
}

function d2Callout({ title, desc, actions = '' }) {
  return `<div class="d2-callout"><span class="d2-callout-icon">${ic('alert', 'sm')}</span><div class="grow" style="min-width:0">
    <div class="row" style="gap:8px;justify-content:space-between"><span style="font-size:12px;color:var(--t)">${title}</span><span class="row" style="gap:5px;flex:none">${actions}${d2X()}</span></div>
    ${desc ? `<div style="font-size:12px;color:var(--mu);margin-top:2px">${desc}</div>` : ''}</div></div>`;
}

const d2Check = (on) => `<span class="d2-check ${on ? 'on' : ''}">${on ? ic('check', 'xs') : ''}</span>`;
const d2Tag = (text, color = 'mu') => `<span class="d2-tag" style="color:var(--${color});border-color:color-mix(in srgb,var(--${color}) 36%,transparent)">${text}</span>`;

// Composer -----------------------------------------------------------------------------------
function d2Send(kind) {
  const icon = kind === 'stop' ? '<span class="d2-send-stop"></span>' : ic(kind === 'mic' ? 'mic' : 'arrow-up', 'sm');
  return `<span class="d2-send ${kind}">${icon}</span>`;
}
const d2Who = () => `<span class="d2-who"><span style="color:${D2.claude};font-size:14px;line-height:1">✻</span><span>Opus 5.5 · High</span>${ic('chev-down', 'xs')}</span>`;

function d2Composer({ editor = d2Caret() + d2Ph('Message the agent…'), mic = d2Mic('circle'), send = 'off', afterAttach = '', left = '', right = '', strip = '', top = '', rim = '', float = '', floatAlign = 'right' } = {}) {
  const floating = float ? `<div class="d2-float ${floatAlign}">${float}</div>` : '';
  const attachSide = afterAttach.replace(/class="d2-tip/g, 'class="d2-tip left');
  return `<div class="d2-composer ${rim === 'red' ? 'rim-red' : ''}">${floating}${top ? `<div class="d2-top">${top}</div>` : ''}
    <div class="d2-editor">${editor}</div>
    ${strip ? `<div class="d2-strip">${strip}</div>` : ''}
    <div class="d2-footer">
      <span class="d2-attach">${ic('paperclip', 'sm')}</span>${attachSide}${d2Who()}
      ${left ? `<span class="d2-inline-left">${left}</span>` : ''}
      <span class="grow"></span>
      ${right ? `<span class="d2-inline-right">${right}</span>` : ''}
      ${mic}${d2Send(send)}
    </div>
  </div>`;
}

function d2Thread(composer, { w = 700, h = 216 } = {}) {
  return frame(`<div class="col" style="height:100%;overflow:hidden">
    <div class="grow" style="overflow:hidden;padding:10px 26px 0;display:flex;flex-direction:column;justify-content:flex-end">
      <div style="display:flex;justify-content:flex-end;padding-bottom:8px"><div style="max-width:80%;padding:7px 11px;border-radius:12px;background:#3d424c;font-size:13px;line-height:20px">Add a pay button to the checkout page</div></div>
      <div style="line-height:22px;padding-bottom:7px;font-size:13px">Added the pay button and wired it to the checkout mutation. The cart total now stays visible through the payment step.</div>
      <div class="row" style="gap:12px;color:var(--ph);padding-bottom:9px">${ic('copy', 'xs')}${ic('branch', 'xs')}<span class="xs">12:34</span></div>
    </div>
    <div style="padding:0 16px 12px;flex:none;position:relative;z-index:2">${composer}</div>
  </div>`, { w, h });
}

function d2Steps(steps, { w = 700, h } = {}) {
  const body = steps.map(([caption, html]) => `<div class="d2-step"><div class="d2-step-caption">${caption}</div>${html}</div>`).join('');
  return frame(`<div class="d2-steps">${body}</div>`, { w, h: h || 1000, style: h ? '' : 'height:auto' });
}

// Settings -----------------------------------------------------------------------------------
const d2Switch = (on) => `<span class="d2-switch ${on ? 'on' : ''}"><i></i></span>`;
const d2Select = (label, { w, dis = false } = {}) => `<span class="d2-select ${dis ? 'dis' : ''}" ${w ? `style="width:${w}px"` : ''}><span class="trunc">${label}</span>${ic('chev-down', 'xs')}</span>`;
const d2Field = (value, { placeholder = '', w = 200, mono = false } = {}) => `<span class="d2-field ${mono ? 'mono-font' : ''}" style="width:${w}px">${value ? `<span class="trunc">${value}</span>` : `<span class="trunc" style="color:var(--ph)">${placeholder}</span>`}</span>`;
const d2Area = (text, { h = 120, dim = false } = {}) => `<div class="d2-area ${dim ? 'dim' : ''}" style="height:${h}px">${text}</div>`;
const d2Progress = (pct, { w = 120 } = {}) => `<span class="d2-progress" style="width:${w}px"><i style="width:${pct}%"></i></span>`;
const d2Tabs = (names, active) => `<div class="d2-tabs">${names.map((name) => `<span class="${name === active ? 'on' : ''}">${name}</span>`).join('')}</div>`;

function d2Row(title, desc, control = '', { compact = false, dim = false } = {}) {
  const empty = !title && !desc;
  return `<div class="d2-set-row ${compact ? 'compact' : ''} ${dim ? 'dim' : ''} ${empty ? 'empty' : ''}">
    ${empty ? '' : `<div class="grow" style="min-width:0"><div class="d2-row-title">${title}</div>${desc ? `<div class="d2-row-desc">${desc}</div>` : ''}</div>`}
    ${control ? `<div class="d2-row-control ${empty ? 'fill' : ''}">${control}</div>` : ''}
  </div>`;
}

function d2Section(title, rows, { note = '', right = '' } = {}) {
  return `<section class="d2-section"><div class="d2-section-head"><span>${title}</span>${right ? `<span class="grow"></span><span>${right}</span>` : ''}</div><div class="d2-section-card">${rows}</div>${note ? `<div class="d2-section-note">${note}</div>` : ''}</section>`;
}

function d2Group(title, summary, { open = false, body = '' } = {}) {
  return `<div class="d2-group"><div class="row" style="gap:8px;min-height:36px;padding:0 10px">${ic(open ? 'chev-down' : 'chev-right', 'xs mu')}<span style="font-size:13px">${title}</span><span class="grow"></span><span class="d2-muted">${summary}</span></div>${open && body ? `<div style="border-top:1px solid var(--bv);padding:8px">${body}</div>` : ''}</div>`;
}

function d2Settings(active, body, { w = 1000, h = 620, over = '', overStyle = '', rename } = {}) {
  const groups = [
    ['agentZ', [['settings', 'General'], ['users', 'Account'], ['eye', 'Appearance'], ['bell', 'Notifications'], ['check-circle', 'Permissions'], ['mic', 'Dictation']]],
    ['Threads', [['chat', 'Threads'], ['users', 'Subthreads'], ['pencil', 'Thread titles'], ['file', 'Artifacts']]],
    ['Agents', [['bot', 'Agents'], ['layers', 'Skills'], ['note', 'Instructions'], ['server', 'MCP Servers'], ['activity', 'Activity']]],
    ['Machines', [['server', 'Machines'], ['broadcast', 'Sharing'], ['folder', 'Storage']]],
  ];
  const nav = groups.map(([head, items]) => `<div class="d2-nav-group">${head}</div>${items.map(([icon, label]) => {
    const shown = rename && label === rename[0] ? rename[1] : label;
    const on = shown === active || label === active;
    return `<div class="d2-nav-row ${on ? 'on' : ''}">${ic(icon, 'sm')}${shown}</div>`;
  }).join('')}`).join('');
  return frame(`<div class="d2-settings">
    <div class="d2-settings-nav"><div class="d2-search">${ic('search', 'sm')}<span>Search settings…</span></div><div class="d2-nav-scroll">${nav}</div></div>
    <div class="d2-settings-main"><div class="d2-settings-header"><span style="color:var(--mu)">Settings</span><span style="color:var(--ph);padding:0 8px">›</span><span>${active}</span><span class="grow"></span>${ic('x', 'sm mu')}</div>
      <div class="d2-settings-scroll"><div class="d2-settings-body">${body}</div></div>
    </div>
    ${over ? `<div class="d2-settings-over" style="${overStyle}">${over}</div>` : ''}
  </div>`, { w, h, style: 'border:1px solid #20242b;border-radius:10px' });
}

// Window -------------------------------------------------------------------------------------
function d2ThreadCard({ title, project, active = false, mark = '', status = 'Completed' }) {
  return `<div class="d2-card ${active ? 'on' : ''}">
    <div class="row" style="gap:6px;min-width:0"><span class="mono ${project === 'storefront' ? 'g' : 't'}">${project === 'storefront' ? 'ST' : 'AP'}</span><span class="mu sm">${project}</span><span class="grow"></span><span class="d2-card-status">${mark || status}</span></div>
    <div class="trunc" style="font-size:13px;margin-top:4px">${title}</div>
    <div class="row sm" style="gap:5px;color:var(--ph);margin-top:4px">${ic('laptop', 'xs')}This Computer</div>
  </div>`;
}

function d2Window({ top = '', bottom = '', cardMark = '', note: caption = '', w = 1000, h = 520 } = {}) {
  return frame(`<div class="d2-window">
    <div class="d2-titlebar">${lights()}${ic('sidebar', 'sm mu')}<span class="sm mu">All projects</span><div class="viewtabs"><span class="on">Threads</span><span>Workspaces</span></div></div>
    <div class="d2-window-body">
      <div class="d2-side"><div class="sb-head">${ic('search', 'sm')}<span class="grow sm">Search…</span>${ibtn('plus')}</div>
        ${d2ThreadCard({ title: 'Checkout page with pay button', project: 'storefront', mark: cardMark })}
        ${d2ThreadCard({ title: 'Fix flaky login test', project: 'api', active: true })}
        ${d2ThreadCard({ title: 'Rate limiter tests', project: 'api', status: 'Completed' })}
        <div class="grow"></div><div class="sb-foot">${ic('settings', 'sm')}<span class="sm">Settings</span></div>
      </div>
      <div class="d2-main">
        <div class="d2-main-head"><span class="mono t">AP</span><span class="mu">api</span><span style="color:var(--ph)">/</span><span>Fix flaky login test</span><span class="grow"></span>${ic('more', 'sm mu')}</div>
        ${top ? `<div class="d2-window-top">${top}</div>` : ''}
        <div class="d2-conversation">
          <div style="display:flex;justify-content:flex-end"><div style="max-width:70%;padding:7px 11px;border-radius:12px;background:#3d424c;font-size:13px;line-height:20px">Fix the flaky login test</div></div>
          <div style="font-size:13px;line-height:21px;margin-top:12px">The test raced the session refresh. I made the fake clock explicit and reran the suite ten times; it passed each time.</div>
          <div class="row" style="gap:10px;color:var(--ph);margin-top:8px">${ic('copy', 'xs')}${ic('check', 'xs')}<span class="xs">18:22</span></div>
          ${caption ? `<div class="d2-window-note">${caption}</div>` : ''}
        </div>
        ${bottom ? `<div class="d2-window-bottom">${bottom}</div>` : ''}
        <div style="padding:0 16px 12px;flex:none;position:relative;z-index:2">${d2Composer()}</div>
      </div>
    </div>
  </div>`, { w, h, style: 'border:1px solid #1e2127;border-radius:10px' });
}
