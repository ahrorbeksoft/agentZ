// App Redesign (Foundation): curated palettes inspired by Codex app, Claude Desktop,
// t3code, and macOS/Linear, plus full-window thread/sidebar/sheet mock primitives.
// Loaded after ../board/mock.js; names start with ar so they never clash.

Object.assign(ICONS, {
  sidebar: '<rect width="18" height="18" x="3" y="3" rx="2"/><line x1="9" x2="9" y1="3" y2="21"/>',
  compose: '<path d="M12 20h9"/><path d="M16.5 3.5a2.12 2.12 0 0 1 3 3L7 19l-4 1 1-4Z"/>',
  gauge: '<path d="m12 14 4-4"/><path d="M3.34 19a10 10 0 1 1 17.32 0"/>',
  chart: '<line x1="18" x2="18" y1="20" y2="10"/><line x1="12" x2="12" y1="20" y2="4"/><line x1="6" x2="6" y1="20" y2="14"/>',
  layers: '<polygon points="12 2 2 7 12 12 22 7 12 2"/><polyline points="2 17 12 22 22 17"/><polyline points="2 12 12 17 22 12"/>',
  grid: '<rect width="7" height="7" x="3" y="3" rx="1"/><rect width="7" height="7" x="14" y="3" rx="1"/><rect width="7" height="7" x="14" y="14" rx="1"/><rect width="7" height="7" x="3" y="14" rx="1"/>',
  diff: '<path d="M12 3v14"/><path d="M5 10h14"/><path d="M5 21h14"/>',
  send: '<path d="M12 19V5"/><path d="m5 12 7-7 7 7"/>',
  spark: '<path d="m12 3 1.9 5.1L19 10l-5.1 1.9L12 17l-1.9-5.1L5 10l5.1-1.9Z"/>',
  paperclip: '<path d="m21.44 11.05-9.19 9.19a6 6 0 0 1-8.49-8.49l8.57-8.57A4 4 0 1 1 18 8.84l-8.59 8.57a2 2 0 0 1-2.83-2.83l8.49-8.48"/>',
  file: '<path d="M14.5 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V7.5L14.5 2z"/><polyline points="14 2 14 8 20 8"/>',
  check: '<polyline points="20 6 9 17 4 12"/>',
  bell: '<path d="M6 8a6 6 0 0 1 12 0c0 7 3 9 3 9H3s3-2 3-9"/><path d="M10.3 21a1.94 1.94 0 0 0 3.4 0"/>',
  laptop: '<rect width="18" height="12" x="3" y="4" rx="2"/><line x1="2" x2="22" y1="20" y2="20"/>',
});

// Hand-crafted semantic palettes (only ~12 tokens each).
const AR_THEMES = {
  codex: {
    name: 'Neutral Dark',
    ref: 'Codex app / t3code',
    isLight: false,
    sidebar: '#131417',
    canvas: '#191b1f',
    surface: '#21242a',
    raised: '#272b33',
    hover: 'rgba(255,255,255,.055)',
    selected: 'rgba(255,255,255,.095)',
    line: 'rgba(255,255,255,.08)',
    lineStrong: 'rgba(255,255,255,.13)',
    text: '#f1f3f7',
    sub: '#b6bcc8',
    muted: '#868d9c',
    accent: '#4f86f7',
    accentFg: '#ffffff',
    bubble: '#23262d',
    codeBg: '#121418',
    ok: '#6bc484',
    warn: '#e5bc69',
    err: '#e66e77',
    shadow: '0 10px 30px rgba(0,0,0,.32)',
  },
  claude: {
    name: 'Warm Studio',
    ref: 'Claude Desktop',
    isLight: false,
    sidebar: '#1c1b18',
    canvas: '#24231f',
    surface: '#2d2b26',
    raised: '#34322c',
    hover: 'rgba(255,248,235,.05)',
    selected: 'rgba(255,248,235,.09)',
    line: 'rgba(255,248,235,.085)',
    lineStrong: 'rgba(255,248,235,.14)',
    text: '#f0eee8',
    sub: '#bcb8ae',
    muted: '#918d84',
    accent: '#d97757',
    accentFg: '#ffffff',
    bubble: '#2f2d27',
    codeBg: '#191815',
    ok: '#7ec28b',
    warn: '#e4be73',
    err: '#e07272',
    shadow: '0 10px 30px rgba(0,0,0,.28)',
  },
  linear: {
    name: 'Midnight Slate',
    ref: 'Linear / Raycast',
    isLight: false,
    sidebar: '#14161b',
    canvas: '#1a1d24',
    surface: '#222630',
    raised: '#282d39',
    hover: 'rgba(220,232,255,.055)',
    selected: 'rgba(110,165,255,.13)',
    line: 'rgba(220,232,255,.08)',
    lineStrong: 'rgba(220,232,255,.14)',
    text: '#eef1f8',
    sub: '#aeb6c8',
    muted: '#7f899e',
    accent: '#639bff',
    accentFg: '#0e1420',
    bubble: '#242936',
    codeBg: '#12141a',
    ok: '#72c88d',
    warn: '#e7c172',
    err: '#e87481',
    shadow: '0 12px 32px rgba(0,0,0,.38), inset 0 1px 0 rgba(255,255,255,.06)',
  },
  t3black: {
    name: 'Pure Black',
    ref: 't3code Dark',
    isLight: false,
    sidebar: '#000000',
    canvas: '#0a0a0b',
    surface: '#131315',
    raised: '#1a1a1d',
    hover: 'rgba(255,255,255,.06)',
    selected: 'rgba(255,255,255,.11)',
    line: 'rgba(255,255,255,.09)',
    lineStrong: 'rgba(255,255,255,.15)',
    text: '#f5f5f7',
    sub: '#b4b4bc',
    muted: '#888892',
    accent: '#3b73f5',
    accentFg: '#ffffff',
    bubble: '#17171a',
    codeBg: '#060607',
    ok: '#6bc484',
    warn: '#e8bd68',
    err: '#ea6c75',
    shadow: '0 10px 32px rgba(0,0,0,.55)',
  },
  paper: {
    name: 'Warm Paper',
    ref: 'Claude / Codex Light',
    isLight: true,
    sidebar: '#f1efe9',
    canvas: '#f9f8f5',
    surface: '#ffffff',
    raised: '#ffffff',
    hover: 'rgba(28,25,20,.05)',
    selected: 'rgba(28,25,20,.085)',
    line: 'rgba(28,25,20,.09)',
    lineStrong: 'rgba(28,25,20,.15)',
    text: '#1c1b18',
    sub: '#57534a',
    muted: '#7d786d',
    accent: '#c96442',
    accentFg: '#ffffff',
    bubble: '#efede6',
    codeBg: '#f3f1eb',
    ok: '#2f855a',
    warn: '#b7791f',
    err: '#c53030',
    shadow: '0 8px 26px rgba(28,25,20,.08)',
  },
};

const AR_THREADS = [
  { project: 'agentZ', title: 'Redesign Usage & Stats readability', agent: 'Claude', time: '2m', status: 'working', active: true, branch: 'feat/usage-v2', diff: '+142 -38' },
  { project: 'agentZ', title: 'Fix mid-turn Antigravity steering', agent: 'Devin', time: '18m', status: 'done', branch: 'main' },
  { project: 'agentZ', title: 'Audit sidebar scroll latch on Linux', agent: 'Claude', time: '1h', status: 'awaiting', branch: 'fix/scroll' },
  { project: 'storefront', title: 'Stripe webhook retry idempotency', agent: 'Codex', time: '3h', status: 'idle', branch: 'fix/webhooks' },
  { project: 'storefront', title: 'Checkout skeleton loading states', agent: 'Claude', time: '5h', status: 'idle', branch: 'ui/checkout' },
];

const arLights = () => `<span style="display:inline-flex;gap:7px;align-items:center"><i style="width:11px;height:11px;border-radius:50%;background:#ff5f56;display:block"></i><i style="width:11px;height:11px;border-radius:50%;background:#ffbd2e;display:block"></i><i style="width:11px;height:11px;border-radius:50%;background:#27c93f;display:block"></i></span>`;

const arDot = (status, t) => {
  const map = { working: t.accent, done: t.ok, awaiting: t.warn, idle: 'transparent' };
  const border = status === 'idle' ? `1.5px solid ${t.muted}` : 'none';
  return `<span style="width:8px;height:8px;border-radius:50%;background:${map[status]};border:${border};flex:none;display:inline-block"></span>`;
};

const arFont = 'font-family:-apple-system,BlinkMacSystemFont,"IBM Plex Sans","Helvetica Neue",sans-serif;font-variant-numeric:tabular-nums';

// Renders a full modern desktop window in a given theme, for Topic 1 & Topic 3 comparisons.
const arFullWindow = (t, {
  w = 1180,
  h = 720,
  uiSize = 14,
  proseSize = 15,
  metaSize = 12.5,
  sidebarW = 264,
  navStyle = 'full-height', // 'full-height' | 'rail' | 'topbar' | 'top-dest'
  threadStyle = 'bubbles',  // 'bubbles' | 'document'
} = {}) => {
  const sidebarItems = AR_THREADS.map((item, idx) => {
    const showGroup = idx === 0 || AR_THREADS[idx - 1].project !== item.project;
    const head = showGroup ? `<div style="padding:${idx ? '14px' : '6px'} 12px 6px;font-size:${Math.max(11.5, metaSize - 0.5)}px;font-weight:600;color:${t.muted};display:flex;align-items:center;justify-content:space-between"><span>${item.project}</span><span style="opacity:.65">+</span></div>` : '';
    return head + `<div style="margin:2px 8px;padding:9px 11px;border-radius:10px;background:${item.active ? t.selected : 'transparent'};display:flex;flex-direction:column;gap:4px">
      <div style="display:flex;align-items:center;gap:8px">${arDot(item.status, t)}<span style="font-size:${uiSize}px;font-weight:${item.active ? 600 : 500};color:${item.active ? t.text : t.sub};overflow:hidden;white-space:nowrap;text-overflow:ellipsis;flex:1">${item.title}</span></div>
      <div style="display:flex;align-items:center;gap:8px;padding-left:16px;font-size:${metaSize}px;color:${t.muted}"><span>${item.agent}</span>${item.diff ? `<span style="color:${t.ok}">+142</span><span style="color:${t.err}">-38</span>` : ''}<span style="flex:1"></span><span>${item.time}</span></div>
    </div>`;
  }).join('');

  const rail = navStyle === 'rail' ? `<div style="width:54px;flex:none;background:${t.sidebar};border-right:1px solid ${t.line};display:flex;flex-direction:column;align-items:center;padding:14px 0 14px;gap:8px">
    <div style="height:26px;display:flex;align-items:center;margin-bottom:6px">${arLights().replace(/gap:7px/g, 'gap:4px').replace(/11px/g, '9px')}</div>
    ${[
      ['spark', true, 'Threads'],
      ['grid', false, 'Workspaces'],
      ['layers', false, 'Artifacts'],
    ].map(([ico, on]) => `<div style="width:36px;height:36px;border-radius:10px;display:grid;place-items:center;background:${on ? t.selected : 'transparent'};color:${on ? t.text : t.muted}">${ic(ico, 'sm')}</div>`).join('')}
    <div style="flex:1"></div>
    ${['gauge', 'chart', 'settings'].map((ico) => `<div style="width:36px;height:36px;border-radius:10px;display:grid;place-items:center;color:${t.muted}">${ic(ico, 'sm')}</div>`).join('')}
  </div>` : '';

  const topBar = navStyle === 'topbar' ? `<div style="height:50px;flex:none;background:${t.sidebar};border-bottom:1px solid ${t.line};display:flex;align-items:center;padding:0 16px;gap:14px">
    ${arLights()}
    <span style="color:${t.muted};margin-left:6px">${ic('sidebar', 'sm')}</span>
    <span style="padding:5px 10px;border-radius:8px;background:${t.surface};border:1px solid ${t.line};font-size:${uiSize - 0.5}px;font-weight:500;color:${t.text};display:inline-flex;align-items:center;gap:6px">All projects ${ic('chev-down', 'xs')}</span>
    <div style="flex:1;display:flex;justify-content:center">
      <div style="display:inline-flex;background:${t.canvas};border:1px solid ${t.line};border-radius:10px;padding:3px;gap:2px;font-size:${uiSize - 0.5}px">
        <span style="padding:4px 14px;border-radius:7px;background:${t.raised};color:${t.text};font-weight:600">Threads</span>
        <span style="padding:4px 14px;border-radius:7px;color:${t.muted};font-weight:500">Workspaces</span>
      </div>
    </div>
    <span style="padding:4px 10px;border-radius:999px;background:rgba(229,188,105,.15);color:${t.warn};font-size:${metaSize}px;font-weight:600">1 waiting</span>
    <span style="padding:5px 10px;border-radius:8px;color:${t.sub};font-size:${uiSize - 1}px;display:inline-flex;align-items:center;gap:5px">${ic('gauge', 'xs')} Usage</span>
    <span style="padding:5px 10px;border-radius:8px;color:${t.sub};font-size:${uiSize - 1}px;display:inline-flex;align-items:center;gap:5px">${ic('chart', 'xs')} Stats</span>
  </div>` : '';

  const sbHead = navStyle === 'full-height' || navStyle === 'top-dest'
    ? `<div style="height:50px;flex:none;display:flex;align-items:center;padding:0 14px;gap:10px">${arLights()}<span style="flex:1"></span><span style="width:30px;height:30px;border-radius:8px;display:grid;place-items:center;color:${t.muted}">${ic('sidebar', 'sm')}</span><span style="width:30px;height:30px;border-radius:8px;display:grid;place-items:center;color:${t.text};background:${t.hover}">${ic('compose', 'sm')}</span></div>`
    : `<div style="height:46px;flex:none;display:flex;align-items:center;padding:0 14px;gap:8px;border-bottom:1px solid ${t.line}"><span style="font-size:${uiSize}px;font-weight:600;color:${t.text}">Threads</span><span style="flex:1"></span><span style="padding:4px 9px;border-radius:7px;background:${t.hover};font-size:${metaSize}px;color:${t.sub};font-weight:500">+ New</span></div>`;

  const topDestNav = navStyle === 'top-dest' ? `<div style="padding:4px 8px 10px;border-bottom:1px solid ${t.line};display:flex;flex-direction:column;gap:2px">
    ${[
      ['compose', 'New thread', false],
      ['grid', 'Workspaces', false],
      ['layers', 'Artifacts · 4', false],
      ['gauge', 'Usage & Stats', false],
    ].map(([ico, lbl]) => `<div style="padding:8px 10px;border-radius:9px;display:flex;align-items:center;gap:10px;font-size:${uiSize}px;font-weight:500;color:${t.sub}">${ic(ico, 'sm')}<span>${lbl}</span></div>`).join('')}
  </div>` : '';

  const sbFoot = navStyle === 'full-height'
    ? `<div style="padding:10px 8px;border-top:1px solid ${t.line};display:flex;flex-direction:column;gap:2px">
        ${[
          ['grid', 'Workspaces', '3'],
          ['gauge', 'Usage & Stats', '28%'],
          ['settings', 'Settings', ''],
        ].map(([ico, lbl, badge]) => `<div style="padding:7px 10px;border-radius:9px;display:flex;align-items:center;gap:10px;font-size:${uiSize - 0.5}px;font-weight:500;color:${t.sub}">${ic(ico, 'sm')}<span style="flex:1">${lbl}</span>${badge ? `<span style="font-size:${metaSize - 0.5}px;color:${t.muted}">${badge}</span>` : ''}</div>`).join('')}
      </div>`
    : navStyle === 'top-dest'
    ? `<div style="padding:10px 12px;border-top:1px solid ${t.line};display:flex;align-items:center;gap:10px;font-size:${uiSize - 0.5}px;color:${t.sub}">${ic('settings', 'sm')}<span>Settings</span><span style="flex:1"></span><span style="font-size:${metaSize - 0.5}px;color:${t.ok}">● 2 machines</span></div>`
    : navStyle === 'topbar'
    ? `<div style="padding:10px 12px;border-top:1px solid ${t.line};display:flex;align-items:center;gap:10px;font-size:${uiSize - 0.5}px;color:${t.sub}">${ic('settings', 'sm')}<span>Settings</span><span style="flex:1"></span><span style="font-size:${metaSize - 0.5}px;color:${t.muted}">This Mac · devbox1</span></div>`
    : '';

  const paneHead = `<div style="height:50px;flex:none;display:flex;align-items:center;padding:0 22px;gap:12px;border-bottom:1px solid ${t.line}">
    <span style="font-size:${uiSize + 1}px;font-weight:600;color:${t.text};letter-spacing:-0.01em">Redesign Usage &amp; Stats readability</span>
    <span style="padding:3px 9px;border-radius:999px;background:${t.surface};border:1px solid ${t.line};font-size:${metaSize}px;color:${t.sub};font-weight:500">agentZ · feat/usage-v2</span>
    <span style="flex:1"></span>
    <span style="padding:5px 10px;border-radius:8px;background:${t.surface};border:1px solid ${t.line};font-size:${metaSize}px;color:${t.sub};display:inline-flex;align-items:center;gap:6px"><span style="color:${t.ok};font-weight:600">+142</span><span style="color:${t.err};font-weight:600">-38</span></span>
    <span style="width:30px;height:30px;border-radius:8px;display:grid;place-items:center;color:${t.sub}">${ic('terminal', 'sm')}</span>
    <span style="width:30px;height:30px;border-radius:8px;display:grid;place-items:center;color:${t.sub}">${ic('layers', 'sm')}</span>
  </div>`;

  const userTurn = threadStyle === 'document'
    ? `<div style="padding:14px 18px;border-radius:12px;background:${t.surface};border-left:3px solid ${t.accent};font-size:${proseSize}px;line-height:1.55;color:${t.text}">Make the Usage and Stats views actually readable — bigger type, calmer contrast, and fix the timeline bars that clip off-screen.</div>`
    : `<div style="display:flex;justify-content:flex-end"><div style="max-width:78%;padding:12px 16px;border-radius:16px 16px 4px 16px;background:${t.bubble};border:1px solid ${t.line};font-size:${proseSize}px;line-height:1.55;color:${t.text}">Make the Usage and Stats views actually readable — bigger type, calmer contrast, and fix the timeline bars that clip off-screen.</div></div>`;

  const body = `<div style="flex:1;min-height:0;display:flex;flex-direction:column;background:${t.canvas}">
    ${paneHead}
    <div style="flex:1;min-height:0;overflow:hidden;padding:24px 28px 0">
      <div style="max-width:740px;margin:0 auto;display:flex;flex-direction:column;gap:20px">
        ${userTurn}
        <div style="display:flex;flex-direction:column;gap:12px">
          <div style="display:flex;align-items:center;gap:8px;font-size:${metaSize}px;color:${t.muted};padding:6px 12px;border-radius:9px;background:${t.surface};width:fit-content;border:1px solid ${t.line}">
            <span style="color:${t.ok}">${ic('check', 'xs')}</span>
            <span>Read <b style="color:${t.sub};font-weight:500">usage_view/rows.rs</b> and <b style="color:${t.sub};font-weight:500">usage_timeline.rs</b> · Edited 2 files</span>
          </div>
          <div style="font-size:${proseSize}px;line-height:1.62;color:${t.text}">
            Updated the reading scale across both sheets and unified the meter direction so every bar fills with remaining quota:
          </div>
          <ul style="margin:0;padding-left:20px;display:flex;flex-direction:column;gap:7px;font-size:${proseSize}px;line-height:1.55;color:${t.sub}">
            <li><b style="color:${t.text};font-weight:600">Centered 1,040 px canvas</b> — stops labels from stretching across 1,400 px of empty space.</li>
            <li><b style="color:${t.text};font-weight:600">Readable scale</b> — bumped metadata from 11 px to 13 px, body to 14.5 px, and progress meters to 10 px.</li>
            <li><b style="color:${t.text};font-weight:600">Pace colors</b> — amber now marks fast burn (<span style="color:${t.warn}">78% left · runs out in 2h 27m</span>), keeping red strictly for low or exhausted accounts.</li>
          </ul>
          <div style="background:${t.codeBg};border:1px solid ${t.line};border-radius:10px;padding:12px 15px;font-family:'IBM Plex Mono',monospace;font-size:${Math.max(12, proseSize - 2)}px;line-height:1.55;color:${t.sub}">
            <span style="color:${t.muted}">const</span> <span style="color:${t.text}">CONTENT_MAX_WIDTH</span>: Pixels = <span style="color:${t.accent}">px</span>(<span style="color:${t.ok}">1040.</span>);<br>
            <span style="color:${t.muted}">const</span> <span style="color:${t.text}">METER_HEIGHT</span>: Pixels = <span style="color:${t.accent}">px</span>(<span style="color:${t.ok}">10.</span>);
          </div>
        </div>
      </div>
    </div>
    <div style="padding:14px 28px 20px">
      <div style="max-width:740px;margin:0 auto;background:${t.raised};border:1px solid ${t.lineStrong};border-radius:16px;padding:14px 16px 12px;box-shadow:${t.shadow}">
        <div style="font-size:${proseSize}px;color:${t.muted};margin-bottom:14px">Ask a follow-up or drop files here…</div>
        <div style="display:flex;align-items:center;gap:8px">
          <span style="padding:5px 11px;border-radius:9px;background:${t.surface};border:1px solid ${t.line};font-size:${metaSize}px;font-weight:500;color:${t.text};display:inline-flex;align-items:center;gap:6px">Claude Opus 4.6 ${ic('chev-down', 'xs')}</span>
          <span style="padding:5px 10px;border-radius:9px;font-size:${metaSize}px;color:${t.sub};display:inline-flex;align-items:center;gap:5px">High ${ic('chev-down', 'xs')}</span>
          <span style="padding:5px 10px;border-radius:9px;font-size:${metaSize}px;color:${t.sub}">Plan</span>
          <span style="flex:1"></span>
          <span style="width:30px;height:30px;border-radius:8px;display:grid;place-items:center;color:${t.muted}">${ic('paperclip', 'sm')}</span>
          <span style="width:32px;height:32px;border-radius:999px;background:${t.accent};color:${t.accentFg};display:grid;place-items:center">${ic('send', 'sm')}</span>
        </div>
      </div>
    </div>
  </div>`;

  return frame(
    `<div style="${arFont};display:flex;flex-direction:column;height:100%;background:${t.canvas};color:${t.text}">
      ${topBar}
      <div style="flex:1;min-height:0;display:flex">
        ${rail}
        <div style="width:${sidebarW}px;flex:none;background:${t.sidebar};border-right:1px solid ${t.line};display:flex;flex-direction:column">
          ${sbHead}
          ${topDestNav}
          <div style="flex:1;min-height:0;overflow:hidden;padding:4px 0">${sidebarItems}</div>
          ${sbFoot}
        </div>
        ${body}
      </div>
    </div>`,
    { w, h, style: `border:1px solid ${t.lineStrong};border-radius:14px;background:${t.canvas}` },
  );
};
