// Theme colors: the window drawn from a Zed theme's tokens, with each part reading the token
// an option picks. Loaded after board/mock.js; names start with tc so they don't clash.

ICONS['panel-right'] = '<rect width="18" height="18" x="3" y="3" rx="2"/><path d="M15 3v18"/>';
ICONS.send = '<path d="m5 12 7-7 7 7"/><path d="M12 19V5"/>';
ICONS.commit = '<circle cx="12" cy="12" r="3"/><line x1="12" x2="12" y1="3" y2="9"/><line x1="12" x2="12" y1="15" y2="21"/>';
ICONS['file-diff'] = '<path d="M15 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V7Z"/><path d="M9 10h6"/><path d="M12 7v6"/><path d="M9 17h6"/>';

// The tokens from assets/themes (JetBrains Dark is the user's theme in both screenshots).
// Unset tokens take what Zed's fallback gives them.
const TC_THEMES = {
  jb: {
    name: 'JetBrains Dark', title: '#26282b', panel: '#26282b', ed: '#1e1f22', tab: '#26282b', elev: '#26282b',
    b: '#393b41', bv: '#393b41', bf: '#467ff2', pfb: '#3474f0', el: '#393b41', elh: '#3c3e41', ela: '#494a4d', els: '#43454a',
    gh: '#3c3e41', ghs: '#43454a', t: '#dfe1e5', mu: '#b0b1b3', ph: '#6f737a', ac: '#3474f0', edfg: '#bcbec4',
    ok: '#73bd7a', del: '#f75464', err: '#fa6675', errbg: 'rgba(250,102,117,.12)', errb: '#fa6675',
    info: '#3592c4', infobg: 'rgba(53,146,196,.16)', infob: '#3592c4', warn: '#f2c55c', shadow: 'rgba(0,0,0,.45)',
  },
  od: {
    name: 'One Dark', title: '#3b414d', panel: '#2f343e', ed: '#282c33', tab: '#2f343e', elev: '#2f343e',
    b: '#464b57', bv: '#363c46', bf: '#47679e', pfb: '#47679e', el: '#2e343e', elh: '#363c46', ela: '#454a56', els: '#454a56',
    gh: '#363c46', ghs: '#454a56', t: '#dce0e5', mu: '#a9afbc', ph: '#878a98', ac: '#74ade8', edfg: '#acb2be',
    ok: '#a1c181', del: '#d07277', err: '#d07277', errbg: 'rgba(208,114,119,.1)', errb: '#4c2b2c',
    info: '#74ade8', infobg: 'rgba(116,173,232,.1)', infob: '#293b5b', warn: '#dec184', shadow: 'rgba(0,0,0,.45)',
  },
  ol: {
    name: 'One Light', title: '#dcdcdd', panel: '#ebebec', ed: '#fafafa', tab: '#ebebec', elev: '#ebebec',
    b: '#c9c9ca', bv: '#dfdfe0', bf: '#7d82e8', pfb: '#7d82e8', el: '#ebebec', elh: '#dfdfe0', ela: '#cacaca', els: '#cacaca',
    gh: '#dfdfe0', ghs: '#cacaca', t: '#242529', mu: '#58585a', ph: '#7e8086', ac: '#5c78e2', edfg: '#242529',
    ok: '#669f59', del: '#d36151', err: '#d36151', errbg: '#fbdfd9', errb: '#f6c6bd',
    info: '#5c78e2', infobg: '#e2e2fa', infob: '#cbcdf6', warn: '#a48819', shadow: 'rgba(0,0,0,.14)',
  },
};
const tcVars = (th) => Object.entries(TC_THEMES[th]).filter(([k]) => k !== 'name').map(([k, v]) => `--z-${k}:${v}`).join(';');
const Z = (k) => `var(--z-${k})`;
// A theme's text a tenth over a color: today's bubble and view switch, which mix their own.
const tcMix = (base, pct) => `color-mix(in srgb, ${Z('t')} ${pct}%, ${Z(base)})`;

// What today does and what each topic recommends, so a topic's mock varies only its part.
const TC_REC = { surf: 'A', comp: 'A', btn: 'A', row: 'A', bub: 'A', card: 'A' };
const TC_TODAY = { surf: 'C', comp: 'T', btn: 'B', row: 'B', bub: 'D', card: 'C' };

// Surfaces: which token each region of the window reads.
function tcSurfaces(o) {
  switch (o.surf) {
    case 'B': return { title: 'title', side: 'panel', head: 'panel', thread: 'panel', dock: 'panel' };
    case 'C': return { title: 'title', side: 'panel', head: 'panel', thread: 'panel', dock: 'panel' };
    case 'D': return { title: 'title', side: 'panel', head: 'tab', thread: 'ed', dock: 'panel' };
    default: return { title: 'title', side: 'panel', head: 'ed', thread: 'ed', dock: 'panel' };
  }
}

const tcText = (s, k = 't', extra = '') => `<span style="color:${Z(k)};${extra}">${s}</span>`;
const tcIcon = (name, k = 'mu', size = 'sm') => `<span style="color:${Z(k)};display:inline-flex">${ic(name, size)}</span>`;
const tcAz = () => '<span style="background:#4b3034;color:#e06c75;width:14px;height:14px;border-radius:3px;font:600 7px/14px \'IBM Plex Mono\',monospace;text-align:center;flex:none">AZ</span>';

// Buttons, in each option's styles.
function tcIconBtn(name, o, { hover = false, on = false } = {}) {
  const bg = hover ? Z('gh') : 'transparent';
  const color = on ? 'ac' : 'mu';
  return `<span style="width:24px;height:24px;border-radius:6px;display:inline-grid;place-items:center;background:${bg};flex:none">${tcIcon(name, color)}</span>`;
}
function tcPicker(label, o, hover = false) {
  const bg = hover ? Z('gh') : 'transparent';
  return `<span class="row g1" style="height:24px;padding:0 6px;border-radius:6px;background:${bg};font-size:13px;color:${Z('mu')};flex:none">${label}${ic('chev-down', 'xs')}</span>`;
}
function tcStop(o) {
  if (o.btn === 'B') return `<span style="width:28px;height:28px;border-radius:50%;background:${Z('err')};display:inline-grid;place-items:center;flex:none"><span style="width:9px;height:9px;border-radius:2px;background:#1b1d22"></span></span>`;
  if (o.btn === 'C') return `<span style="width:26px;height:26px;border-radius:6px;background:${Z('err')};display:inline-grid;place-items:center;flex:none"><span style="width:9px;height:9px;border-radius:2px;background:${Z('ed')}"></span></span>`;
  return `<span style="width:24px;height:24px;border-radius:6px;background:${Z('errbg')};border:1px solid ${Z('errb')};display:inline-grid;place-items:center;flex:none"><span style="width:9px;height:9px;border-radius:2px;background:${Z('err')}"></span></span>`;
}
function tcSend(o) {
  if (o.btn === 'C') return `<span style="width:26px;height:26px;border-radius:6px;background:${Z('ac')};display:inline-grid;place-items:center;flex:none;color:${Z('ed')}">${ic('send', 'sm')}</span>`;
  if (o.btn === 'B') return `<span style="width:28px;height:28px;border-radius:50%;background:${Z('ac')};display:inline-grid;place-items:center;flex:none;color:#1b1d22">${ic('send', 'sm')}</span>`;
  return `<span style="width:24px;height:24px;border-radius:6px;background:${Z('el')};display:inline-grid;place-items:center;flex:none;color:${Z('mu')}">${ic('send', 'sm')}</span>`;
}
function tcSwitch(o) {
  const items = ['Agents', 'Workspaces'];
  if (o.btn === 'B') {
    return `<span class="row" style="gap:2px;font-size:13px">${items.map((x, i) => `<span style="padding:4px 10px;border-radius:6px;background:${i === 0 ? tcMix('title', 12) : 'transparent'};color:${Z(i === 0 ? 't' : 'mu')}">${x}</span>`).join('')}</span>`;
  }
  if (o.btn === 'C') {
    return `<span class="row" style="gap:2px;font-size:13px">${items.map((x, i) => `<span style="padding:3px 10px;border-radius:6px;background:${i === 0 ? Z('ghs') : 'transparent'};color:${Z(i === 0 ? 't' : 'mu')}">${x}</span>`).join('')}</span>`;
  }
  // Zed's ToggleButtonGroup: Filled sides, the selected one Tinted(Accent), in a faint border.
  return `<span class="row" style="border:1px solid color-mix(in srgb, ${Z('b')} 60%, transparent);border-radius:6px;overflow:hidden;font-size:13px">${items.map((x, i) => `<span style="padding:3px 10px;background:${i === 0 ? Z('infobg') : Z('el')};color:${Z(i === 0 ? 'ac' : 'mu')};${i === 0 ? `box-shadow:inset 0 0 0 1px ${Z('infob')}` : ''}">${x}</span>`).join('')}</span>`;
}
function tcDialogButtons(o) {
  const ghost = `<span style="height:28px;padding:0 11px;border-radius:6px;display:inline-flex;align-items:center;font-size:13px;color:${Z('t')};${o.btn === 'B' ? `border:1px solid ${Z('b')}` : `background:${Z('el')}`}">Cancel</span>`;
  const primary = o.btn === 'A'
    ? `<span style="height:28px;padding:0 11px;border-radius:6px;display:inline-flex;align-items:center;font-size:13px;color:${Z('ac')};background:${Z('infobg')};border:1px solid ${Z('infob')}">Log in</span>`
    : `<span style="height:28px;padding:0 11px;border-radius:6px;display:inline-flex;align-items:center;font-size:13px;font-weight:600;color:${o.btn === 'B' ? '#1b1d22' : Z('ed')};background:${Z('ac')}">Log in</span>`;
  return `<span class="row g2">${ghost}${primary}</span>`;
}

// Sidebar rows.
function tcRow(content, o, state = '') {
  const bg = state === 'hover' ? Z('gh') : state.startsWith('selected') ? Z('ghs') : 'transparent';
  const focused = state === 'selected focused';
  if (o.row === 'A') {
    return `<div style="padding:8px 12px;background:${bg};border:1px solid ${focused ? Z('pfb') : 'transparent'};border-right-width:2px">${content}</div>`;
  }
  const ring = o.row === 'C' && focused ? `box-shadow:inset 0 0 0 1px ${Z('pfb')};` : '';
  return `<div style="margin:0 6px;padding:8px 10px;border-radius:8px;background:${bg};${ring}">${content}</div>`;
}
function tcThreadRow(title, meta, right, o, state) {
  return tcRow(`<div class="row g15" style="font-size:12px;color:${Z('mu')}">${tcAz()}<span class="grow">agentZ</span>${right}</div>
    <div class="trunc" style="font-size:14px;color:${Z('t')};margin-top:4px">${title}</div>
    <div class="row g1" style="font-size:12px;color:${Z('ph')};margin-top:3px">${ic('laptop', 'xs')}This Mac · ${meta}</div>`, o, state);
}
function tcSidebarList(o, { focused = false } = {}) {
  return `<div class="col" style="gap:2px;padding:6px 0">
    ${tcThreadRow('Theme colors from Zed', 'main', tcText('Draft', 'mu', 'font-size:11px;border:1px solid ' + Z('b') + ';border-radius:4px;padding:0 4px'), o, '')}
    ${tcThreadRow('what’s this project about?', 'next-version', tcText('44m', 'ph', 'font-size:12px'), o, 'hover')}
    <div class="row g2" style="padding:6px 14px 2px;font-size:12px;color:${Z('mu')}">Working<span class="grow" style="height:1px;background:${Z('bv')}"></span></div>
    ${tcThreadRow('Sidebar design options for new thread v…', 'main', tcText('◌ Working', 'ac', 'font-size:12px'), o, focused ? 'selected focused' : 'selected')}
  </div>`;
}

// The conversation.
function tcBubble(text, o) {
  const s = tcSurfaces(o);
  if (o.bub === 'C') return `<div style="border:1px solid ${Z('b')};border-radius:6px;background:${Z('ed')};padding:8px 12px;font-size:14px;color:${Z('t')}">${text}</div>`;
  const style = o.bub === 'B' ? `border:1px solid ${Z('b')};background:transparent`
    : o.bub === 'D' ? `background:${tcMix(s.thread, 10)}`
      : `background:${Z('el')}`;
  return `<div class="col" style="align-items:flex-end;gap:4px"><div style="${style};border-radius:14px;padding:8px 14px;font-size:14px;color:${Z('t')};max-width:70%">${text}</div><span style="font-size:11px;color:${Z('ph')}">09:14</span></div>`;
}
function tcCard(o) {
  const s = tcSurfaces(o);
  const head = o.card === 'C' ? `background:color-mix(in srgb, ${Z('edfg')} 2.5%, ${Z('el')})` : o.card === 'B' ? `background:${Z('panel')}` : 'background:transparent';
  const body = o.card === 'B' ? Z('panel') : o.card === 'C' ? Z(s.thread) : Z('ed');
  const border = o.card === 'C' ? `color-mix(in srgb, ${Z('b')} 80%, transparent)` : Z('b');
  return `<div style="border:1px solid ${border};border-radius:8px;overflow:hidden;font-size:13px">
    <div class="row g2" style="${head};padding:6px 10px;border-bottom:1px solid ${border};color:${Z('mu')}">${ic('terminal', 'sm')}<span style="font-family:'IBM Plex Mono',monospace;font-size:12px;color:${Z('t')}" class="grow trunc">cargo test -p app theme</span>${tcText('Passed', 'ok', 'font-size:12px')}</div>
    <div style="background:${body};padding:8px 10px;font:12px/1.5 'IBM Plex Mono',monospace;color:${Z('edfg')}">running 4 tests<br>test theme::surfaces_follow_zed ... <span style="color:${Z('ok')}">ok</span><br>test theme::bubble_shows_in_light ... <span style="color:${Z('ok')}">ok</span></div>
  </div>`;
}
function tcConversation(o) {
  const li = (b, t) => `<li style="margin:5px 0"><b>${b}</b> ${t}</li>`;
  return `<div class="col" style="gap:14px;padding:18px 40px 8px;font-size:14px;line-height:1.5;color:${Z('t')}">
    <ol style="margin:0;padding-left:20px">${li('What the panel is:', 'a column docked on the right, under the header.')}${li('What stays in the header:', 'the title, Terminal and the panel’s toggle.')}${li('The panel on a new thread:', 'the machine, folder and branch pickers move into it.')}</ol>
    <div>Tell me when you’ve picked and I’ll build from <span style="font-family:'IBM Plex Mono',monospace;font-size:13px;background:${tcMix('ed', 6)};padding:1px 4px;border-radius:4px">design/thread-panel/decisions.md</span>.</div>
    ${tcBubble('i’ve picked', o)}
    <div class="row g2" style="font-size:13px;color:${Z('mu')}">Working for 11m 0s ${ic('chev-right', 'xs')}<span style="color:${Z('ok')}">+318</span><span style="color:${Z('del')}">−0</span></div>
    ${tcCard(o)}
  </div>`;
}

// The composer, in each option's shape.
function tcComposerInner(o) {
  return `<div style="padding:10px 12px 0;font-size:14px;color:${Z('ph')}">Message the agent…</div>
    <div class="row g1" style="padding:16px 8px 8px">${tcIconBtn('plus', o)}${tcPicker('<span style="color:' + Z('t') + '">✳ Claude Agent</span>', o)}<span class="grow"></span>${tcPicker('Opus 5.5 · High', o)}${tcPicker('Bypass permissions', o)}<span style="width:4px"></span>${tcStop(o)}</div>`;
}
function tcComposer(o) {
  const s = tcSurfaces(o);
  if (o.surf === 'B' || o.comp === 'C') {
    const bg = o.surf === 'B' ? Z('ed') : Z('panel');
    return `<div style="flex:none;border-top:1px solid ${Z('b')};background:${bg}">${tcComposerInner(o)}</div>`;
  }
  const bg = o.comp === 'B' ? Z('elev') : Z('ed');
  const shadow = o.comp === 'B' ? `box-shadow:0 6px 18px ${Z('shadow')};` : '';
  return `<div style="flex:none;padding:6px 40px 14px;background:${Z(s.thread)}"><div style="border:1px solid ${Z('b')};border-radius:10px;background:${bg};${shadow}">${tcComposerInner(o)}</div></div>`;
}

// The thread panel (decided in design/thread-panel): docked at the right.
function tcDock(o) {
  const s = tcSurfaces(o);
  const r = (icon, label, right = '') => `<div class="row g2" style="height:32px;padding:0 12px;margin:0 6px;border-radius:6px;font-size:13px;color:${Z('t')}">${tcIcon(icon)}<span class="grow">${label}</span>${right}</div>`;
  const hr = `<div style="height:1px;background:${Z('bv')};margin:6px 0"></div>`;
  return `<div class="col" style="width:250px;flex:none;background:${Z(s.dock)};border-left:1px solid ${Z('b')};padding-top:6px">
    ${r('laptop', 'This Mac', tcIcon('folder', 'ph'))}${hr}${r('branch', 'main', tcIcon('chev-down', 'ph', 'xs'))}${r('commit', 'Commit', tcIcon('chev-down', 'ph', 'xs'))}${r('file-diff', 'Changes', `<span style="font-size:12px;color:${Z('ok')}">+684</span> <span style="font-size:12px;color:${Z('del')}">−130</span>`)}${hr}${r('plus', 'New Subchat')}
    <span class="grow"></span>
    <div class="row g2" style="padding:10px 14px;border-top:1px solid ${Z('bv')};font-size:12px;color:${Z('mu')}">Context<span class="grow" style="height:4px;border-radius:2px;background:${Z('b')};position:relative"><i style="position:absolute;left:0;top:0;bottom:0;width:24%;border-radius:2px;background:${Z('ac')}"></i></span><span style="color:${Z('t')}">237k / 1M</span></div>
  </div>`;
}

// The whole window.
function tcWin(opts = {}, { th = 'jb', w = 1100, h = 660, focused = false } = {}) {
  const o = { ...TC_REC, ...opts };
  const s = tcSurfaces(o);
  const title = `<div class="row g2" style="height:38px;flex:none;padding:0 10px 0 76px;background:${Z(s.title)};border-bottom:1px solid ${Z('b')}">
    <span style="position:absolute;left:12px;top:13px" class="row g1">${['#ff5f57', '#febc2e', '#28c840'].map((c) => `<i style="width:11px;height:11px;border-radius:50%;background:${c};display:inline-block;margin-right:3px"></i>`).join('')}</span>
    ${tcIconBtn('sidebar', o)}${tcPicker(`<span style="color:${Z('t')}">All projects</span>`, o)}<span class="grow"></span>${tcSwitch(o)}</div>`;
  const side = `<div class="col" style="width:280px;flex:none;background:${Z(s.side)};border-right:1px solid ${Z('b')}">
    <div class="row g2" style="height:40px;padding:0 12px;border-bottom:1px solid ${Z('bv')};color:${Z('ph')};font-size:14px">${ic('search', 'sm')}<span class="grow">Search…</span>${tcIcon('plus')}</div>
    ${tcSidebarList(o, { focused })}<span class="grow"></span>
    <div class="row g2" style="height:40px;padding:0 14px;border-top:1px solid ${Z('bv')};font-size:14px;color:${Z('t')}">${tcIcon('settings')}Settings</div></div>`;
  const head = `<div class="row g2" style="height:40px;flex:none;padding:0 10px 0 14px;background:${Z(s.head)};border-bottom:1px solid ${Z('b')}">
    ${tcAz()}<span style="font-size:13px;color:${Z('mu')}">agentZ</span><span style="color:${Z('ph')}">/</span><span class="row g1" style="font-size:13px;color:${Z('t')}">Sidebar design options for new thread view${ic('chev-down', 'xs')}</span>
    <span class="grow"></span>${tcIconBtn('terminal', o, { hover: true })}${tcIconBtn('panel-right', o, { on: true })}</div>`;
  const thread = `<div class="col grow" style="min-width:0;background:${Z(s.thread)}">${head}<div class="row grow" style="min-height:0;align-items:stretch"><div class="col grow" style="min-width:0"><div class="grow" style="overflow:hidden">${tcConversation(o)}</div>${tcComposer(o)}</div>${tcDock(o)}</div></div>`;
  return frame(`<div class="col" style="height:100%;${tcVars(th)};font-family:'IBM Plex Sans',-apple-system,sans-serif">${title}<div class="row grow" style="min-height:0;align-items:stretch">${side}${thread}</div></div>`, { w, h, style: `background:${TC_THEMES[th].ed};border-radius:10px` });
}

// A part drawn once per theme, side by side, so an option shows how a theme carries over.
function tcSheet(part, { w = 360, h = 260, pad = 14 } = {}) {
  const col = (th) => `<div class="col" style="width:${w}px;flex:none;${tcVars(th)};background:${Z('panel')};border-right:1px solid #0003">
    <div style="padding:6px ${pad}px;font:600 11px 'IBM Plex Sans',sans-serif;color:${Z('ph')};letter-spacing:.04em;text-transform:uppercase">${TC_THEMES[th].name}</div>
    <div class="grow" style="min-height:0">${part(th)}</div></div>`;
  return frame(`<div class="row" style="height:100%;align-items:stretch;font-family:'IBM Plex Sans',-apple-system,sans-serif">${['jb', 'od', 'ol'].map(col).join('')}</div>`, { w: w * 3, h, style: 'border-radius:10px' });
}
