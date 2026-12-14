// User accounts & Cloudflare D1 cloud sync mock helpers.
// Loaded after board/mock.js and network-access/mock-network.js; names start with ua.

Object.assign(ICONS, {
  user: '<path d="M19 21v-2a4 4 0 0 0-4-4H9a4 4 0 0 0-4 4v2"/><circle cx="12" cy="7" r="4"/>',
  cloud: '<path d="M17.5 19H9a7 7 0 1 1 6.71-9h1.79a4.5 4.5 0 1 1 0 9Z"/>',
  'cloud-off': '<path d="m2 2 20 20"/><path d="M5.782 5.782A7 7 0 0 0 9 19h8.5a4.5 4.5 0 0 0 1.307-.193"/><path d="M21.532 16.5A4.5 4.5 0 0 0 17.5 10h-1.79A7.008 7.008 0 0 0 10 5.07"/>',
  fingerprint: '<path d="M12 10a2 2 0 0 0-2 2c0 1.02-.1 2.51-.26 4"/><path d="M14 13.12c0 2.38 0 6.38-1 8.88"/><path d="M17.29 21.02c.12-.6.43-2.3.5-3.02"/><path d="M2 12a10 10 0 0 1 18-6"/><path d="M2 16h.01"/><path d="M21.8 16c.2-2 .131-5.354 0-6"/><path d="M5 19.5C5.5 18 6 15 6 12a6 6 0 0 1 .34-2"/><path d="M8.65 22c.21-.66.45-1.32.57-2"/><path d="M9 6.8a6 6 0 0 1 9 5.2v2"/>',
  logout: '<path d="M9 21H5a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2h4"/><polyline points="16 17 21 12 16 7"/><line x1="21" x2="9" y1="12" y2="12"/>',
  refresh: '<path d="M3 12a9 9 0 0 1 9-9 9.75 9.75 0 0 1 6.74 2.74L21 8"/><path d="M21 3v5h-5"/><path d="M21 12a9 9 0 0 1-9 9 9.75 9.75 0 0 1-6.74-2.74L3 16"/><path d="M8 16H3v5"/>',
  merge2: '<circle cx="18" cy="18" r="3"/><circle cx="6" cy="6" r="3"/><path d="M13 6h3a2 2 0 0 1 2 2v7"/><path d="M6 9v12"/>',
  upload: '<path d="M21 15v4a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2v-4"/><polyline points="17 8 12 3 7 8"/><line x1="12" x2="12" y1="3" y2="15"/>',
  download: '<path d="M21 15v4a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2v-4"/><polyline points="7 10 12 15 17 10"/><line x1="12" x2="12" y1="15" y2="3"/>',
});

const uaAvatar = (initials = 'A', { size = 32, bg = '#3d4f6e', fg = '#cfe2ff' } = {}) =>
  `<span style="width:${size}px;height:${size}px;border-radius:50%;background:${bg};color:${fg};display:inline-grid;place-items:center;font-size:${Math.round(size * 0.42)}px;font-weight:600;flex:none;letter-spacing:-.2px">${initials}</span>`;

const uaBadge = (text, tone = 'mu', icon = '') => {
  const styles = {
    ok: 'background:rgba(161,193,129,.14);color:var(--ok);border:1px solid rgba(161,193,129,.3)',
    ac: 'background:rgba(116,173,232,.14);color:var(--ac);border:1px solid rgba(116,173,232,.3)',
    warn: 'background:rgba(222,193,132,.14);color:var(--warn);border:1px solid rgba(222,193,132,.3)',
    del: 'background:rgba(208,114,119,.14);color:var(--del);border:1px solid rgba(208,114,119,.3)',
    mu: 'background:var(--hov);color:var(--mu);border:1px solid var(--bv)',
  }[tone] || 'background:var(--hov);color:var(--mu);border:1px solid var(--bv)';
  return `<span class="xs row g1 none" style="padding:2px 7px;border-radius:999px;${styles};white-space:nowrap">${icon ? ic(icon, 'xs') : ''}${text}</span>`;
};

const uaBox = (title, body, { sub = '', tone = 'b', w = '', icon = '' } = {}) => {
  const border = tone === 'ac' ? 'var(--bf)' : tone === 'ok' ? 'rgba(161,193,129,.45)' : tone === 'warn' ? 'rgba(222,193,132,.45)' : 'var(--b)';
  return `<div class="col" style="${w ? `width:${w}px;` : 'flex:1;min-width:0;'}padding:12px 14px;border-radius:8px;border:1px solid ${border};background:var(--panel);gap:6px">
    <div class="row g15">${icon ? ic(icon, 'sm mu') : ''}<span class="b5" style="font-size:13px">${title}</span>${sub ? `<span class="xs ph" style="margin-left:auto">${sub}</span>` : ''}</div>
    <div class="col" style="gap:4px;font-size:12px;color:var(--mu)">${body}</div>
  </div>`;
};

const uaArrow = (label = '', tone = 'mu') =>
  `<div class="col" style="align-items:center;justify-content:center;gap:3px;flex:none;padding:0 2px;min-width:74px">
    ${label ? `<span class="xs" style="color:var(--${tone});white-space:nowrap">${label}</span>` : ''}
    <div class="row" style="width:100%;align-items:center"><div style="flex:1;height:1.5px;background:var(--${tone === 'mu' ? 'b' : tone})"></div>${ic('chev-right', 'xs ' + (tone === 'mu' ? 'mu' : tone === 'ok' ? 'okc' : tone === 'ac' ? 'ac' : 'warnc'))}</div>
  </div>`;

const uaCodeLine = (text, color = 'mu') =>
  `<div class="mono-font trunc" style="font-size:11px;padding:3px 7px;border-radius:4px;background:var(--ed);border:1px solid var(--bv);color:var(--${color})">${text}</div>`;

// Settings shell with left nav + header breadcrumb + right content, mirroring settings_page.rs.
function uaSettingsShell({ active = 'Account', hasAccountNav = true, body = '', w = 960, h = 540 } = {}) {
  const groups = [
    ['agentZ', [
      ...(hasAccountNav ? [['Account', 'user']] : []),
      ['General', 'settings'],
      ['Appearance', 'eye'],
      ['Notifications', 'bell'],
      ['Permissions', 'lock'],
    ]],
    ['Threads', [
      ['Threads', 'chat'],
      ['Subthreads', 'users'],
      ['Artifacts', 'file'],
    ]],
    ['Agents', [
      ['Agents', 'sparkle'],
      ['Skills', 'book'],
      ['MCP Servers', 'hammer'],
    ]],
    ['Machines', [
      ['Machines', 'server'],
      ['Sharing', 'share'],
      ['Storage', 'database'],
    ]],
  ];
  const navHtml = groups.map(([heading, items]) => `
    <div class="col" style="gap:2px;margin-top:8px">
      <span class="xs ph" style="padding:4px 10px 2px">${heading}</span>
      ${items.map(([label, icon]) => `<div class="row g2" style="height:30px;padding:0 10px;border-radius:6px;font-size:13px;${label === active ? 'background:var(--sel);color:var(--t);font-weight:500' : 'color:var(--mu)'}">${ic(icon, 'sm ' + (label === active ? '' : 'mu'))}<span>${label}</span></div>`).join('')}
    </div>`).join('');

  return `<div class="m win" style="width:${w}px;height:${h}px;overflow:hidden">
    <div class="row" style="flex:1;min-height:0;align-items:stretch">
      <div class="col" style="width:210px;flex:none;background:var(--panel);border-right:1px solid var(--b)">
        <div class="row" style="height:44px;padding:0 10px;border-bottom:1px solid var(--bv);flex:none">
          <span class="field" style="height:28px;width:100%;font-size:12px;color:var(--ph)">${ic('search', 'xs mu')}Search settings…</span>
        </div>
        <div class="col" style="padding:4px 8px;overflow:hidden;flex:1">${navHtml}</div>
      </div>
      <div class="col grow" style="background:var(--ed);min-width:0">
        <div class="row" style="height:44px;padding:0 20px;border-bottom:1px solid var(--bv);gap:8px;flex:none;font-size:13px">
          <span class="mu">Settings</span>${ic('chev-right', 'xs ph')}<span>${active}</span>
          <span class="grow"></span>${ic('x', 'sm mu')}
        </div>
        <div class="col grow" style="overflow:hidden">${body}</div>
      </div>
    </div>
  </div>`;
}

// Sidebar snippet showing footer variations.
function uaSidebarStrip({ footer = '', topExtra = '', h = 420 } = {}) {
  const rows = NA_THREADS.slice(0, 4).map(([title, state, machine], i) =>
    `<div class="row g15" style="height:30px;padding:0 10px;margin:0 6px;border-radius:6px;${i === 0 ? 'background:var(--sel);' : ''}">${state ? dot(state) : '<span style="width:7px"></span>'}<span class="grow trunc" style="font-size:12.5px">${title}</span><span class="xs ph">${machine}</span></div>`
  ).join('');
  return `<div class="col" style="width:255px;height:${h}px;background:var(--panel);border-right:1px solid var(--b);flex:none">
    <div class="row g15" style="height:36px;padding:0 12px;font-size:13px;border-bottom:1px solid var(--bv)">${ic('list', 'xs mu')}All projects${ic('chev-down', 'xs mu')}<span class="grow"></span>${ic('plus', 'sm mu')}</div>
    ${topExtra}
    <div class="col" style="gap:2px;padding-top:6px">${rows}</div>
    <div class="grow"></div>
    <div class="sb-foot" style="padding:0 10px;gap:8px">${footer}</div>
  </div>`;
}

// Centered welcome card used for first-visit browser mocks.
const uaSiteMark = () => '<span style="width:44px;height:44px;border-radius:10px;background:#3f4552;display:grid;place-items:center;font-size:22px;font-weight:700;color:var(--t);flex:none">Z</span>';
const uaWelcomeShell = (inner, { w = 960, h = 520, url = 'agent.1lc.uz' } = {}) =>
  naBrowser(url, `<div class="col" style="height:100%;align-items:center;justify-content:center;gap:14px;background:var(--ed);padding:24px">${inner}</div>`, { w, h });
