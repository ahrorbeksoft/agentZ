// Windows: the OS's own chrome (caption buttons, a system title bar, Windows Terminal, a setup
// wizard, a Start menu entry) drawn in a Segoe-like system font, around agentZ's own UI, which
// keeps the board's mock styles. Loaded after board/mock.js and mock-base.js
// (its wa* helpers: Settings rows, dialogs, machine rows); names here start with wn.

Object.assign(ICONS, {
  menu: '<line x1="4" x2="20" y1="6" y2="6"/><line x1="4" x2="20" y1="12" y2="12"/><line x1="4" x2="20" y1="18" y2="18"/>',
  windows: '<rect x="3" y="3" width="8" height="8"/><rect x="13" y="3" width="8" height="8"/><rect x="3" y="13" width="8" height="8"/><rect x="13" y="13" width="8" height="8"/>',
  download: '<path d="M21 15v4a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2v-4"/><polyline points="7 10 12 15 17 10"/><line x1="12" x2="12" y1="15" y2="3"/>',
  package: '<path d="M11 21.73a2 2 0 0 0 2 0l7-4A2 2 0 0 0 21 16V8a2 2 0 0 0-1-1.73l-7-4a2 2 0 0 0-2 0l-7 4A2 2 0 0 0 3 8v8a2 2 0 0 0 1 1.73z"/><path d="M12 22V12"/><path d="m3.3 7 7.703 4.734a2 2 0 0 0 1.994 0L20.7 7"/>',
  hdd: '<line x1="22" x2="2" y1="12" y2="12"/><path d="M5.45 5.11 2 12v6a2 2 0 0 0 2 2h16a2 2 0 0 0 2-2v-6l-3.45-6.89A2 2 0 0 0 16.76 4H7.24a2 2 0 0 0-1.79 1.11z"/><line x1="6" x2="6.01" y1="16" y2="16"/><line x1="10" x2="10.01" y1="16" y2="16"/>',
});

const WN_FONT = "'Segoe UI Variable Text', 'Segoe UI', system-ui, -apple-system, sans-serif";
const WN_MONO = "'Cascadia Mono', 'Cascadia Code', Consolas, 'IBM Plex Mono', monospace";
const WN_HOME = 'C:\\Users\\sam';

// The demo machines: this Windows PC, devbox1 (Linux, SSH), studio (a Mac, SSH) and winbox (a
// Windows mini PC reached over SSH).
Object.assign(WA_MACHINES, {
  pc: { name: 'This Computer', icon: 'monitor' },
  winbox: { name: 'winbox', icon: 'server', ssh: 'sam@winbox' },
});

// Windows 11's caption buttons as Zed draws them (platform_windows.rs: Segoe Fluent Icons'
// E921, E922/E923, E8BB), 46 px wide, the full height of the title bar; Close turns red.
const wnGlyph = {
  min: '<svg width="10" height="10" viewBox="0 0 10 10"><path d="M0 5.5h10" stroke="currentColor" stroke-width="1"/></svg>',
  max: '<svg width="10" height="10" viewBox="0 0 10 10"><rect x=".5" y=".5" width="9" height="9" rx="1.5" fill="none" stroke="currentColor" stroke-width="1"/></svg>',
  restore: '<svg width="10" height="10" viewBox="0 0 10 10"><rect x=".5" y="2.5" width="7" height="7" rx="1.2" fill="none" stroke="currentColor"/><path d="M2.5 2.5V1.8A1.3 1.3 0 0 1 3.8.5h4.4A1.3 1.3 0 0 1 9.5 1.8v4.4a1.3 1.3 0 0 1-1.3 1.3h-.7" fill="none" stroke="currentColor"/></svg>',
  close: '<svg width="10" height="10" viewBox="0 0 10 10"><path d="M.5.5l9 9M9.5.5l-9 9" stroke="currentColor" stroke-width="1"/></svg>',
};
function wnCaption({ h = 34, hover = '', maximized = false, color = 'var(--t)', light = false } = {}) {
  const button = (key, glyph) => {
    const on = hover === key;
    const bg = on ? (key === 'close' ? '#c42b1c' : light ? 'rgba(0,0,0,.06)' : 'rgba(255,255,255,.08)') : 'transparent';
    return `<span style="width:46px;height:${h}px;display:grid;place-items:center;background:${bg};color:${on && key === 'close' ? '#fff' : color};flex:none">${glyph}</span>`;
  };
  return `<span class="row none" style="align-self:stretch">${button('min', wnGlyph.min)}${button('max', maximized ? wnGlyph.restore : wnGlyph.max)}${button('close', wnGlyph.close)}</span>`;
}

// Snap layouts, the flyout Windows 11 opens over a maximize button it recognizes (GPUI answers
// HTMAXBUTTON for it through WindowControlArea::Max).
const wnSnap = (style) => {
  const zone = (w, h, on) => `<span style="display:inline-block;width:${w}px;height:${h}px;border-radius:3px;background:${on ? '#4cc2ff' : '#4a4a4a'};border:1px solid #5a5a5a"></span>`;
  const layout = (cells) => `<span class="row" style="gap:2px;padding:3px;border-radius:5px;background:#2c2c2c">${cells}</span>`;
  return `<div style="position:absolute;z-index:26;${style};padding:10px;border-radius:8px;background:#2b2b2b;border:1px solid #3d3d3d;box-shadow:0 8px 24px rgba(0,0,0,.5);display:grid;grid-template-columns:auto auto;gap:8px">${layout(zone(30, 40, true) + zone(30, 40))}${layout(zone(40, 40) + zone(20, 40))}${layout(zone(20, 40) + zone(20, 40) + zone(20, 40))}${layout(`${zone(30, 40)}<span class="col" style="gap:2px">${zone(30, 19)}${zone(30, 19)}</span>`)}</div>`;
};

// agentZ's title bar on Windows: the sidebar button, the project switcher, the view switch,
// then (depending on the option) the caption buttons at the right edge.
function wnAgentzTitle({ lead = '', caption = wnCaption(), h = 34, inactive = false, extra = '' } = {}) {
  return `<div class="row" style="height:${h}px;flex:none;background:var(--title);border-bottom:1px solid var(--b);padding-left:10px;gap:10px;${inactive ? 'opacity:.6;' : ''}">${lead}${ic('sidebar', 'sm mu')}<span class="row g15 sm">${ic('list', 'xs mu')}All projects${ic('chev-down', 'xs mu')}</span>${extra}<span class="grow"></span><div class="viewtabs" style="margin:0 6px 0 0"><span class="on">Agents</span><span>Workspaces</span></div>${caption}</div>`;
}

// The OS's own title bar (a native frame): the icon, the title in Segoe UI, the buttons.
const wnNativeTitle = (title = 'agentZ', { dark = true } = {}) => `<div class="row" style="height:32px;flex:none;background:${dark ? '#202020' : '#f3f3f3'};color:${dark ? '#fff' : '#1b1b1b'};font:12px ${WN_FONT};padding-left:10px;gap:8px"><span style="width:16px;height:16px;border-radius:4px;background:#3f4552;color:#dce0e5;display:grid;place-items:center;font-size:10px;font-weight:600">Z</span>${title}<span class="grow"></span>${wnCaption({ h: 32, color: dark ? '#fff' : '#1b1b1b', light: !dark })}</div>`;

// A Windows 11 window: 8 px corners, a hairline border and its shadow.
const wnWindow = (inside, { w = 1000, h = 600, bg = 'var(--ed)' } = {}) => `<div class="m" style="width:${w}px;height:${h}px;border-radius:8px;border:1px solid #3b3b3b;box-shadow:0 10px 30px rgba(0,0,0,.45);display:flex;flex-direction:column;overflow:hidden;background:${bg}">${inside}</div>`;

// The app's window body: the sidebar and an open thread (network-access's waAppInside).
const WN_THREADS = [['Serve the protocol over a named pipe', 'working', 'This Computer'], ['Fix ConPTY resize on Windows 10', 'done', 'This Computer'], ['Job objects for agent processes', 'awaiting', 'devbox1'], ['Release the setup .exe in CI', '', 'studio'], ['Split terminals/pty.rs per platform', '', 'This Computer']];
const wnBody = (w, h) => {
  const rows = WN_THREADS.map(([title, state, machine], index) => `<div class="row g15" style="height:30px;padding:0 10px;margin:0 6px;border-radius:6px;${index === 0 ? 'background:var(--sel);' : ''}">${state ? dot(state) : '<span style="width:6px"></span>'}<span class="grow trunc" style="font-size:13px">${title}</span><span class="xs" style="color:var(--ph)">${machine}</span></div>`).join('');
  return `<div class="row" style="width:${w}px;height:${h}px;align-items:stretch;background:var(--ed)"><div class="col" style="width:270px;background:var(--panel);border-right:1px solid var(--b);flex:none"><div class="row g15" style="height:36px;padding:0 12px;font-size:13px;color:var(--ph);border-bottom:1px solid var(--b)">${ic('search', 'sm')}<span class="grow">Search…</span>${ic('plus', 'sm mu')}</div><div class="col" style="gap:1px;padding-top:4px">${rows}</div><div class="grow"></div><div class="sb-foot">${ic('settings', 'sm')}<span class="sm">Settings</span></div></div><div class="col grow" style="padding:18px 28px;gap:14px"><span style="font-size:14px;font-weight:500">Serve the protocol over a named pipe</span><div class="col" style="gap:10px;font-size:13px;line-height:1.55"><div style="align-self:flex-end;background:var(--hov);border-radius:10px;padding:8px 12px;max-width:420px">Listen on a named pipe on Windows, owner only, same frames as server.sock.</div><div style="color:var(--t);max-width:560px">I’ll add a <code>listener</code> module with the Unix socket and a named pipe behind one type, and give the pipe a security descriptor for this user only.</div><div class="row g15 sm mu">${ic('file', 'xs')}Edited listener.rs <span style="color:var(--ok)">+142</span> <span style="color:var(--del)">−18</span></div></div><div class="grow"></div><div style="border:1px solid var(--b);border-radius:10px;padding:10px 12px;color:var(--ph);font-size:13px;background:var(--panel)">Message Claude Agent…</div></div></div>`;
};

// A plain desktop behind windows, Windows 11's default dark wallpaper.
const wnDesktop = (inside, { w = 1040, h = 640 } = {}) => `<div class="m" style="width:${w}px;height:${h}px;background:radial-gradient(ellipse at 70% 40%, #1d4f8f 0%, #0d2547 45%, #071226 100%);position:relative;overflow:hidden;font-family:${WN_FONT}">${inside}</div>`;

// Windows Terminal with PowerShell, for commands typed by hand.
const wnPs = (path = WN_HOME) => `<span style="color:#cccccc">PS ${path}&gt; </span>`;
function wnTerminalApp(lines, { w = 760, h = 360, tab = 'Windows PowerShell' } = {}) {
  return `<div class="m" style="width:${w}px;height:${h}px;border-radius:8px;border:1px solid #3b3b3b;overflow:hidden;display:flex;flex-direction:column;background:#0c0c0c;font-family:${WN_FONT}">
    <div class="row" style="height:36px;background:#1f1f1f;flex:none;padding-left:8px;gap:4px"><span class="row g2" style="height:30px;margin-top:6px;padding:0 10px;border-radius:6px 6px 0 0;background:#0c0c0c;color:#fff;font-size:12px;align-self:flex-start">${ic('terminal', 'xs')}${tab}${ic('x', 'xs')}</span><span style="color:#aaa;padding:0 8px">${ic('plus', 'xs')}</span><span style="color:#aaa">${ic('chev-down', 'xs')}</span><span class="grow"></span>${wnCaption({ h: 36, color: '#fff' })}</div>
    <div style="flex:1;padding:8px 12px;font:12.5px/1.5 ${WN_MONO};color:#cccccc;white-space:pre;overflow:hidden">${lines.join('\n')}</div></div>`;
}

// A setup wizard as Inno Setup draws one (Zed's zed.iss), in Windows' light theme.
function wnWizard(title, body, { w = 520, h = 400, buttons = ['< Back', 'Install', 'Cancel'], primary = 1, side = true } = {}) {
  return `<div class="m" style="width:${w}px;height:${h}px;border:1px solid #8a8a8a;box-shadow:0 10px 30px rgba(0,0,0,.45);display:flex;flex-direction:column;background:#f0f0f0;color:#1b1b1b;font:12px ${WN_FONT}">
    <div class="row" style="height:30px;background:#fff;padding-left:10px;gap:8px;flex:none"><span style="width:16px;height:16px;border-radius:4px;background:#3f4552;color:#dce0e5;display:grid;place-items:center;font-size:10px;font-weight:600">Z</span>Setup - agentZ<span class="grow"></span>${wnCaption({ h: 30, color: '#1b1b1b', light: true })}</div>
    <div class="row" style="flex:1;align-items:stretch;min-height:0">${side ? `<div style="width:150px;background:linear-gradient(160deg,#2f343e,#1d2026);display:grid;place-items:center;flex:none"><span style="width:56px;height:56px;border-radius:12px;background:#3f4552;color:#dce0e5;display:grid;place-items:center;font-size:30px;font-weight:600">Z</span></div>` : ''}<div class="col" style="flex:1;padding:18px 20px;gap:10px;background:#fff;min-width:0"><span style="font-size:15px;font-weight:600">${title}</span>${body}</div></div>
    <div class="row" style="height:46px;border-top:1px solid #dcdcdc;padding:0 12px;gap:8px;justify-content:flex-end;flex:none">${buttons.map((label, index) => `<span style="min-width:76px;height:24px;display:grid;place-items:center;border:1px solid ${index === primary ? '#0067c0' : '#adadad'};background:${index === primary ? '#e5f1fb' : '#e1e1e1'};border-radius:3px;padding:0 8px">${label}</span>`).join('')}</div></div>`;
}

// A light Windows dialog or panel row, for the OS's own settings and tools.
const wnPanel = (title, body, { w = 520, h } = {}) => `<div class="m" style="width:${w}px;${h ? `height:${h}px;` : ''}border-radius:8px;border:1px solid #3b3b3b;overflow:hidden;background:#202020;color:#fff;font:13px ${WN_FONT};display:flex;flex-direction:column"><div class="row" style="height:32px;padding-left:12px;font-size:12px;flex:none">${title}<span class="grow"></span>${wnCaption({ h: 32, color: '#fff' })}</div><div class="col" style="flex:1;padding:8px 18px 18px;gap:8px">${body}</div></div>`;
const wnPanelRow = (icon, title, sub, right = '') => `<div class="row" style="gap:14px;padding:12px 14px;border-radius:6px;background:#2b2b2b">${icon}<div class="col grow" style="gap:1px"><span>${title}</span>${sub ? `<span style="font-size:12px;color:#c5c5c5">${sub}</span>` : ''}</div>${right}</div>`;
const wnToggle = (on) => `<span style="width:40px;height:20px;border-radius:10px;display:inline-block;position:relative;flex:none;background:${on ? '#4cc2ff' : 'transparent'};border:1px solid ${on ? '#4cc2ff' : '#c5c5c5'}"><i style="position:absolute;top:3px;${on ? 'right:4px' : 'left:4px'};width:12px;height:12px;border-radius:50%;background:${on ? '#000' : '#c5c5c5'}"></i></span>`;
const wnAppIcon = (size = 24) => `<span style="width:${size}px;height:${size}px;border-radius:${size / 4}px;background:#3f4552;color:#dce0e5;display:grid;place-items:center;font-size:${size * 0.55}px;font-weight:600;flex:none">Z</span>`;

// A terminal pane in agentZ with a Windows shell.
const wnPsLines = (path = `${WN_HOME}\\projects\\storefront`) => [`${C('faint', 'PowerShell 7.4.6')}`, '', `${C('tg', 'PS')} ${path}&gt; git status -sb`, `## checkout-flow...origin/main ${C('tg', '[ahead 2]')}`, ` M src/app/checkout/page.tsx`, `${C('tg', 'PS')} ${path}&gt; <span class="cursor"></span>`];
const wnCmdLines = (path = `${WN_HOME}\\projects\\storefront`) => ['Microsoft Windows [Version 10.0.26100.2605]', '(c) Microsoft Corporation. All rights reserved.', '', `${path}&gt;git status -sb`, `## checkout-flow...origin/main [ahead 2]`, ` M src/app/checkout/page.tsx`, '', `${path}&gt;<span class="cursor"></span>`];
const wnBashLines = () => [`${C('tg', 'sam@PC')} ${C('tm', 'MINGW64')} ${C('ty', '~/projects/storefront')} ${C('tc', '(checkout-flow)')}`, '$ git status -sb', `## checkout-flow...origin/main ${C('tg', '[ahead 2]')}`, ` M src/app/checkout/page.tsx`, '', `${C('tg', 'sam@PC')} ${C('tm', 'MINGW64')} ${C('ty', '~/projects/storefront')} ${C('tc', '(checkout-flow)')}`, '$ <span class="cursor"></span>'];

// A flow of boxes for "how it works" mocks.
const wnBox = (title, sub = '', { accent = false, w = 200 } = {}) => `<div class="col" style="width:${w}px;padding:10px 12px;border-radius:8px;border:1px solid ${accent ? 'var(--bf)' : 'var(--b)'};background:var(--panel);gap:3px;flex:none"><span style="font-size:13px">${title}</span>${sub ? `<span class="xs mu" style="line-height:1.4">${sub}</span>` : ''}</div>`;
const wnArrow = (label = '') => `<div class="col" style="align-items:center;gap:2px;flex:none;min-width:70px"><span class="xs" style="color:var(--ph)">${label}</span><span style="color:var(--mu)">⟶</span></div>`;
const wnFlow = (rows, { w = 760, h } = {}) => `<div class="m" style="width:${w}px;${h ? `height:${h}px;` : ''}background:var(--ed);padding:22px 24px;display:flex;flex-direction:column;gap:14px">${rows.map((row) => `<div class="row" style="gap:10px">${row.join('')}</div>`).join('')}</div>`;
