// Mobile view: a phone and a tablet drawn at their real CSS sizes (iPhone 15 at 390×844, iPad
// mini at 744×1133), and agentZ's pieces at touch sizes in One Dark. Loaded after board/mock.js;
// names start with mv so they don't clash with it.

Object.assign(ICONS, {
  menu: '<line x1="4" x2="20" y1="6" y2="6"/><line x1="4" x2="20" y1="12" y2="12"/><line x1="4" x2="20" y1="18" y2="18"/>',
  'chev-left': '<path d="m15 18-6-6 6-6"/>',
  mic: '<path d="M12 2a3 3 0 0 0-3 3v7a3 3 0 0 0 6 0V5a3 3 0 0 0-3-3Z"/><path d="M19 10v2a7 7 0 0 1-14 0v-2"/><line x1="12" x2="12" y1="19" y2="22"/>',
  clip: '<path d="m21.44 11.05-9.19 9.19a6 6 0 0 1-8.49-8.49l8.57-8.57A4 4 0 1 1 18 8.84l-8.59 8.57a2 2 0 0 1-2.83-2.83l8.49-8.48"/>',
  'arrow-up': '<path d="m5 12 7-7 7 7"/><path d="M12 19V5"/>',
  'arrow-down': '<path d="M12 5v14"/><path d="m19 12-7 7-7-7"/>',
  square: '<rect width="14" height="14" x="5" y="5" rx="2"/>',
  image: '<rect width="18" height="18" x="3" y="3" rx="2" ry="2"/><circle cx="9" cy="9" r="2"/><path d="m21 15-3.09-3.09a2 2 0 0 0-2.82 0L6 21"/>',
  archive: '<rect width="20" height="5" x="2" y="3" rx="1"/><path d="M4 8v11a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V8"/><path d="M10 12h4"/>',
  'more-h': '<circle cx="12" cy="12" r="1"/><circle cx="19" cy="12" r="1"/><circle cx="5" cy="12" r="1"/>',
  'share-ios': '<path d="M4 12v8a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2v-8"/><polyline points="16 6 12 2 8 6"/><line x1="12" x2="12" y1="2" y2="15"/>',
  smartphone: '<rect width="14" height="20" x="5" y="2" rx="2" ry="2"/><path d="M12 18h.01"/>',
  tablet: '<rect width="16" height="20" x="4" y="2" rx="2" ry="2"/><line x1="12" x2="12.01" y1="18" y2="18"/>',
  'square-plus': '<rect width="18" height="18" x="3" y="3" rx="2"/><path d="M8 12h8"/><path d="M12 8v8"/>',
  refresh: '<path d="M3 12a9 9 0 0 1 9-9 9.75 9.75 0 0 1 6.74 2.74L21 8"/><path d="M21 3v5h-5"/><path d="M21 12a9 9 0 0 1-9 9 9.75 9.75 0 0 1-6.74-2.74L3 16"/><path d="M8 16H3v5"/>',
  hand: '<path d="M18 11V6a2 2 0 0 0-4 0v5"/><path d="M14 10V4a2 2 0 0 0-4 0v2"/><path d="M10 10.5V6a2 2 0 0 0-4 0v8"/><path d="M18 8a2 2 0 1 1 4 0v6a8 8 0 0 1-8 8h-2c-2.8 0-4.5-.86-5.99-2.34l-3.6-3.6a2 2 0 0 1 2.83-2.82L7 15"/>',
  user: '<path d="M19 21v-2a4 4 0 0 0-4-4H9a4 4 0 0 0-4 4v2"/><circle cx="12" cy="7" r="4"/>',
  lock: '<rect width="18" height="11" x="3" y="11" rx="2" ry="2"/><path d="M7 11V7a5 5 0 0 1 10 0v4"/>',
  wifi: '<path d="M12 20h.01"/><path d="M2 8.82a15 15 0 0 1 20 0"/><path d="M5 12.86a10 10 0 0 1 14 0"/><path d="M8.5 16.43a5 5 0 0 1 7 0"/>',
  gauge: '<path d="m12 14 4-4"/><path d="M3.34 19a10 10 0 1 1 17.32 0"/>',
  qr: '<rect width="5" height="5" x="3" y="3" rx="1"/><rect width="5" height="5" x="16" y="3" rx="1"/><rect width="5" height="5" x="3" y="16" rx="1"/><path d="M21 16h-3a2 2 0 0 0-2 2v3"/><path d="M21 21v.01"/><path d="M12 7v3a2 2 0 0 1-2 2H7"/><path d="M3 12h.01"/><path d="M12 3h.01"/><path d="M12 16v.01"/><path d="M16 12h1"/><path d="M21 12v.01"/><path d="M12 21v-1"/>',
  shield: '<path d="M20 13c0 5-3.5 7.5-7.66 8.95a1 1 0 0 1-.67-.01C7.5 20.5 4 18 4 13V6a1 1 0 0 1 1-1c2 0 4.5-1.2 6.24-2.72a1.17 1.17 0 0 1 1.52 0C14.51 3.81 17 5 19 5a1 1 0 0 1 1 1z"/>',
  sparkle: '<path d="M9.937 15.5A2 2 0 0 0 8.5 14.063l-6.135-1.582a.5.5 0 0 1 0-.962L8.5 9.936A2 2 0 0 0 9.937 8.5l1.582-6.135a.5.5 0 0 1 .963 0L14.063 8.5A2 2 0 0 0 15.5 9.937l6.135 1.581a.5.5 0 0 1 0 .964L15.5 14.063a2 2 0 0 0-1.437 1.437l-1.582 6.135a.5.5 0 0 1-.963 0z"/>',
  question: '<circle cx="12" cy="12" r="10"/><path d="M9.09 9a3 3 0 0 1 5.83 1c0 2-3 3-3 3"/><path d="M12 17h.01"/>',
});
GLYPHS.devin = '◆';

// The demo world: four machines, a few projects, threads with real-looking titles.
const MV_MACHINES = [
  { id: 'mac', name: 'This Mac', icon: 'laptop', state: 'ok' },
  { id: 'devbox1', name: 'devbox1', icon: 'server', state: 'ok' },
  { id: 'proton', name: 'proton', icon: 'server', state: 'ok' },
  { id: 't3', name: 't3-home', icon: 'monitor', state: 'off' },
];
const MV_THREADS = [
  { title: 'Make the web app mobile-friendly', agent: 'claude', project: 'agentZ', machine: 'This Mac', state: 'working', ago: 'now', act: 'Editing shell.rs' },
  { title: 'Fix SSH proxy hang on exit', agent: 'devin', project: 'agentZ', machine: 'devbox1', state: 'pending', ago: '1m', act: 'Allow cargo test -p agentz_server?' },
  { title: 'Account sync for Codex auth.json', agent: 'claude', project: 'agentZ', machine: 'proton', state: 'awaiting', ago: '4m', act: 'Which machine is the source?' },
  { title: 'Pairing QR code in Settings', agent: 'devin', project: 'agentZ', machine: 'This Mac', state: 'done', ago: '12m', act: 'Added the QR code and 4 tests' },
  { title: 'Download only selected tinyasr packs', agent: 'claude', project: 'dictation', machine: 'This Mac', state: 'done', ago: '1h', act: 'Merged into main' },
  { title: 'Port GPUI list remeasure fix', agent: 'devin', project: 'agentZ', machine: 'devbox1', state: 'idle', ago: '3h', act: '+42 −17' },
  { title: 'Usage stats chart per account', agent: 'claude', project: 'agentZ', machine: 'proton', state: 'idle', ago: 'Yesterday', act: '+188 −40' },
];
const MV_PROJECTS = [
  { name: 'agentZ', mono: 'AZ', color: 'p', count: 6 },
  { name: 'dictation', mono: 'DI', color: 't', count: 1 },
  { name: 't3code', mono: 'T3', color: 'o', count: 0 },
];

const mvAvatar = (size = 30) => `<span style="width:${size}px;height:${size}px;border-radius:50%;background:#3d4f6e;color:#cfe2ff;display:inline-grid;place-items:center;font-size:${Math.round(size * 0.44)}px;font-weight:600;flex:none">A</span>`;
const mvGlyph = (agent, size = 18) => `<span class="glyph" style="width:${size}px;height:${size}px;font-size:${Math.round(size * 0.6)}px;border-radius:5px;${agent === 'devin' ? 'background:#2f4548;color:#6eb4bf' : 'background:#4a3e33;color:#e5a66a'}">${GLYPHS[agent]}</span>`;
const mvIbtn = (name, { size = 40, on = false, color = 'var(--t)', badge = '', style = '' } = {}) => `<span style="width:${size}px;height:${size}px;border-radius:${size / 2}px;display:inline-grid;place-items:center;color:${color};flex:none;position:relative;${on ? 'background:var(--sel);' : ''}${style}">${ic(name, size >= 40 ? 'lg' : '')}${badge}</span>`;
const mvBadge = (n, color = 'var(--warn)') => `<span style="position:absolute;top:3px;right:2px;min-width:16px;height:16px;padding:0 4px;border-radius:8px;background:${color};color:#1b1f26;font-size:10px;font-weight:700;display:grid;place-items:center">${n}</span>`;
const mvBtn = (label, { kind = '', icon = '', h = 44, grow = false, style = '' } = {}) => {
  const look = {
    primary: 'background:var(--ac);border-color:var(--ac);color:#1b1f26;font-weight:600',
    danger: 'background:rgba(208,114,119,.14);border-color:rgba(208,114,119,.45);color:var(--del)',
    ghost: 'background:none;border-color:transparent;color:var(--mu)',
    '': 'background:var(--hov);border-color:var(--b);color:var(--t)',
  }[kind];
  return `<span class="row" style="height:${h}px;padding:0 16px;border-radius:${Math.min(12, h / 3.6)}px;border:1px solid;gap:8px;justify-content:center;font-size:${h >= 44 ? 16 : 14}px;white-space:nowrap;${grow ? 'flex:1;' : 'flex:none;'}${look};${style}">${icon ? ic(icon, '') : ''}${label}</span>`;
};
const mvMono = (p, size = 22) => `<span class="mono ${p.color}" style="width:${size}px;height:${size}px;border-radius:6px;font-size:${Math.round(size * 0.4)}px">${p.mono}</span>`;
const mvNote = (text, style) => note(text, style);
const mvSection = (text, style = '') => `<div class="xs b6" style="padding:18px 16px 6px;color:var(--ph);text-transform:uppercase;letter-spacing:.5px;${style}">${text}</div>`;

// iOS status bar and home indicator: the safe-area insets every option has to keep clear.
const mvStatus = (bg = 'var(--panel)') => `<div class="row" style="height:47px;flex:none;padding:14px 30px 0 40px;background:${bg};font-size:16px;font-weight:600;justify-content:space-between;color:#f2f4f7"><span>9:41</span><span class="row" style="gap:6px"><span class="row" style="gap:1.5px;align-items:flex-end">${[4, 6, 8, 10].map((h) => `<i style="width:3px;height:${h}px;background:#f2f4f7;border-radius:1px;display:block"></i>`).join('')}</span>${ic('wifi', 'sm')}<span style="width:25px;height:12px;border:1.5px solid rgba(242,244,247,.6);border-radius:4px;padding:1px;display:inline-flex"><i style="flex:.8;background:#f2f4f7;border-radius:1.5px"></i></span></span></div>`;
const mvHomeBar = (bg = 'var(--ed)') => `<div style="height:34px;flex:none;background:${bg};display:grid;place-items:center"><i style="width:134px;height:5px;border-radius:3px;background:#f2f4f7;display:block;margin-top:8px"></i></div>`;
// Safari's compact bottom bar on iOS 26: the URL pill, as the page sits in a browser tab.
const mvSafari = () => `<div class="row" style="height:52px;flex:none;background:#1d2026;padding:0 14px;gap:10px;border-top:1px solid #2a2e36">${ic('chev-left', 'lg mu')}<span class="row grow" style="height:38px;border-radius:19px;background:#2c3038;justify-content:center;gap:6px;font-size:15px;color:#e6e9ee">${ic('lock', 'xs mu')}agent.1lc.uz</span>${ic('more-h', 'lg mu')}</div>`;

// The phone: a bezel around a 390×844 screen. `body` fills between status bar and home bar.
function mvPhone(body, { w = 390, h = 844, top = 'var(--panel)', bottom = 'var(--ed)', browser = false, overlay = '', homeBar = true } = {}) {
  return `<div style="width:${w + 16}px;height:${h + 16}px;border-radius:56px;background:#0b0c0f;padding:8px;flex:none;box-shadow:0 0 0 1px #2a2d33, 0 20px 50px rgba(0,0,0,.5)">
    <div class="col" style="width:${w}px;height:${h}px;border-radius:48px;overflow:hidden;position:relative;background:var(--ed)">
      ${mvStatus(top)}<div class="col" style="flex:1;min-height:0;position:relative">${body}</div>${browser ? mvSafari() : ''}${homeBar ? mvHomeBar(browser ? '#1d2026' : bottom) : ''}
      <i style="position:absolute;top:11px;left:50%;margin-left:-62px;width:124px;height:36px;border-radius:18px;background:#000;display:block;z-index:40"></i>
      ${overlay}
    </div></div>`;
}
// A tablet in portrait (iPad mini, 744×1133) or landscape.
function mvTablet(body, { w = 744, h = 1133 } = {}) {
  return `<div style="width:${w + 28}px;height:${h + 28}px;border-radius:36px;background:#0b0c0f;padding:14px;flex:none;box-shadow:0 0 0 1px #2a2d33, 0 20px 50px rgba(0,0,0,.5)">
    <div class="col" style="width:${w}px;height:${h}px;border-radius:22px;overflow:hidden;position:relative;background:var(--ed)">
      <div class="row" style="height:24px;flex:none;padding:0 22px;background:var(--panel);font-size:13px;font-weight:600;justify-content:space-between;color:#f2f4f7"><span>9:41 Mon 14 Dec</span><span class="row g1">${ic('wifi', 'xs')}<span>82%</span></span></div>
      <div class="col" style="flex:1;min-height:0;position:relative">${body}</div>
      <div style="height:20px;flex:none;display:grid;place-items:center;background:var(--ed)"><i style="width:180px;height:5px;border-radius:3px;background:#f2f4f7;display:block"></i></div>
    </div></div>`;
}
// Several screens side by side on a stage, each with a caption, arrows between them if asked.
// The stage's size comes from its screens' (each screen's markup starts with its width).
const mvWidthOf = (html) => Number((/width:(\d+)px/.exec(html) || [0, 406])[1]);
const mvHeightOf = (html) => Number((/height:(\d+)px/.exec(html) || [0, 860])[1]);
function mvStage(items, { arrows = false, gap = 36, pad = 28, w, h, captionH = 40 } = {}) {
  const arrowW = arrows ? 28 + gap : 0;
  const width = w ?? pad * 2 + items.reduce((sum, [screen]) => sum + mvWidthOf(screen), 0) + (items.length - 1) * (gap + arrowW);
  const height = h ?? pad * 2 + Math.max(...items.map(([screen]) => mvHeightOf(screen))) + (items.some(([, caption]) => caption) ? captionH : 0);
  const cells = items.map(([screen, caption], i) => `${i && arrows ? `<span class="col" style="align-self:center;align-items:center;gap:6px;color:var(--ph);flex:none;width:28px">${ic('chev-right', 'xl')}${typeof arrows === 'string' ? `<span class="xs" style="white-space:nowrap">${arrows}</span>` : ''}</span>` : ''}<div class="col" style="gap:14px;align-items:center;flex:none">${screen}${caption ? `<span class="sm mu" style="max-width:${mvWidthOf(screen)}px;text-align:center">${caption}</span>` : ''}</div>`).join('');
  return frame(`<div class="row" style="gap:${gap}px;padding:${pad}px;align-items:flex-start;justify-content:center;background:#1a1d22;height:100%">${cells}</div>`, { w: width, h: height, style: 'background:#1a1d22' });
}
const mvOne = (screen, caption = '') => mvStage([[screen, caption]]);
const mvTwo = (a, b, opts = {}) => mvStage([a, b], opts);
const mvThree = (a, b, c, opts = {}) => mvStage([a, b, c], opts);

// A header bar under the status bar: `left`, a title (and subtitle), `right`.
const mvHeader = ({ left = '', title = '', sub = '', right = '', center = false, h = 52, style = '' } = {}) => `<div class="row" style="height:${h}px;flex:none;padding:0 8px;gap:4px;background:var(--panel);border-bottom:1px solid var(--b);${style}">
  <span class="row none" style="gap:2px;min-width:${center ? 84 : 0}px">${left}</span>
  <span class="col grow" style="min-width:0;padding:0 4px;${center ? 'align-items:center;text-align:center' : ''}"><span class="trunc b6" style="font-size:16px;max-width:100%">${title}</span>${sub ? `<span class="trunc xs mu" style="max-width:100%">${sub}</span>` : ''}</span>
  <span class="row none" style="gap:2px;min-width:${center ? 84 : 0}px;justify-content:flex-end">${right}</span></div>`;
const mvBack = (label = '') => `<span class="row" style="height:40px;padding:0 6px 0 2px;color:var(--ac);font-size:16px;gap:0">${ic('chev-left', 'lg')}${label}</span>`;
const mvViewSeg = (active = 'Agents', { h = 32 } = {}) => `<span class="row none" style="height:${h}px;border-radius:${h / 2}px;background:var(--ed);border:1px solid var(--b);padding:2px;font-size:13px">${['Agents', 'Workspaces'].map((v) => `<span class="row" style="height:100%;padding:0 12px;border-radius:${h / 2}px;${v === active ? 'background:#3d4a5c;color:var(--ac);font-weight:500' : 'color:var(--mu)'}">${v}</span>`).join('')}</span>`;
const mvProjectSwitch = (name = 'agentZ', { chev = true } = {}) => `<span class="row none" style="height:36px;gap:6px;padding:0 8px;border-radius:10px;font-size:16px;font-weight:600">${mvMono(MV_PROJECTS[0], 20)}${name}${chev ? ic('chev-down', 'sm mu') : ''}</span>`;

// A thread row in the list at touch height.
function mvThreadRow(t, { h = 68, sel = false, swipe = 0, check = null, compact = false } = {}) {
  const right = t.state === 'idle' || t.state === 'done' ? `<span class="xs ph">${t.ago}</span>` : `<span class="xs" style="color:var(--${t.state === 'working' ? 'ac' : t.state === 'pending' ? 'warn' : 'pur'})">${t.state === 'working' ? '<span class="spin"></span>' : STATE[t.state].short}</span>`;
  const row = `<div class="row" style="height:${h}px;padding:0 16px;gap:12px;background:${sel ? 'var(--sel)' : 'var(--panel)'};border-bottom:1px solid var(--bv);position:relative;transform:translateX(${-swipe}px)">
    ${check === null ? '' : `<span style="width:22px;height:22px;border-radius:11px;flex:none;display:grid;place-items:center;${check ? 'background:var(--ac);color:#1b1f26' : 'border:1.5px solid var(--ph)'}">${check ? ic('check', 'xs') : ''}</span>`}
    <span style="position:relative;flex:none">${mvGlyph(t.agent, 28)}${t.state !== 'idle' ? `<span class="dot ${t.state}" style="position:absolute;right:-2px;bottom:-2px;width:9px;height:9px;border:2px solid var(--panel)"></span>` : ''}</span>
    <span class="col grow" style="gap:3px"><span class="row g2"><span class="trunc grow" style="font-size:15px;${t.state === 'done' ? 'font-weight:600' : ''}">${t.title}</span>${right}</span>
    ${compact ? '' : `<span class="trunc sm mu">${t.state === 'idle' || t.state === 'done' ? `${t.project} · ${t.machine}` : t.act}</span>`}</span></div>`;
  if (!swipe) return row;
  const actions = `<div class="row" style="position:absolute;right:0;top:0;height:${h}px;width:${swipe}px">
    <span class="col" style="flex:1;height:100%;background:#4a6b9a;align-items:center;justify-content:center;gap:2px;font-size:11px;color:#fff">${ic('clock', '')}Snooze</span>
    <span class="col" style="flex:1;height:100%;background:#b58a4a;align-items:center;justify-content:center;gap:2px;font-size:11px;color:#fff">${ic('archive', '')}Archive</span></div>`;
  return `<div style="position:relative;overflow:hidden">${actions}${row}</div>`;
}
const mvThreadList = (threads = MV_THREADS, opts = {}) => threads.map((t) => mvThreadRow(t, opts)).join('');
const mvSearch = (text = 'Search threads') => `<div style="padding:8px 16px;background:var(--panel);flex:none"><span class="row" style="height:38px;border-radius:10px;background:var(--ed);padding:0 12px;gap:8px;color:var(--ph);font-size:15px">${ic('search', 'sm')}${text}</span></div>`;

// The conversation, at 15px for a phone.
const mvUser = (text) => `<div class="row" style="justify-content:flex-end;padding:6px 0"><div style="max-width:84%;background:#3a3f4b;border-radius:16px 16px 4px 16px;padding:9px 13px;font-size:15px;line-height:21px">${text}</div></div>`;
const mvAgentText = (html) => `<div style="font-size:15px;line-height:22px;padding:6px 0">${html}</div>`;
const mvCode = (text) => `<code style="font:13px 'IBM Plex Mono',Menlo,monospace;background:var(--hov);padding:1px 4px;border-radius:4px">${text}</code>`;
const mvTool = (icon, verb, target, { status = 'done', extra = '', open = false, body = '' } = {}) => `<div class="col" style="border:1px solid var(--bv);border-radius:10px;margin:4px 0;overflow:hidden;background:var(--panel)">
  <div class="row" style="height:42px;padding:0 12px;gap:8px;font-size:14px">${ic(icon, 'sm mu')}<span class="mu none">${verb}</span><span class="trunc grow mono-font" style="font-size:13px">${target}</span>${extra}${status === 'run' ? '<span class="spin"></span>' : status === 'fail' ? ic('x', 'sm delc') : ic('check', 'sm okc')}${ic(open ? 'chev-up' : 'chev-down', 'xs ph')}</div>${open ? body : ''}</div>`;
const mvWorkGroup = (summary, { open = false, rows = '' } = {}) => `<div class="col" style="margin:4px 0">
  <div class="row" style="height:36px;gap:8px;font-size:14px;color:var(--mu)">${ic(open ? 'chev-down' : 'chev-right', 'sm')}<span class="trunc grow">${summary}</span></div>${open ? `<div class="col" style="padding-left:10px;border-left:2px solid var(--bv);margin-left:6px">${rows}</div>` : ''}</div>`;
const MV_DIFF = [
  ['@@', '@@ -212,7 +212,11 @@ impl Shell'],
  [' ', '    fn render(&mut self, window: &mut Window,'],
  ['-', '        let sidebar = self.sidebar.clone();'],
  ['+', '        let narrow = window.viewport_size()'],
  ['+', '            .width < px(640.);'],
  ['+', '        let sidebar = (!narrow)'],
  ['+', '            .then(|| self.sidebar.clone());'],
  [' ', '        h_flex().size_full()'],
];
const mvDiff = (lines = MV_DIFF, { size = 12, wrap = false } = {}) => `<div class="mono-font" style="font-size:${size}px;line-height:${size + 7}px;background:var(--ed);border-top:1px solid var(--bv);padding:4px 0;${wrap ? 'white-space:pre-wrap;word-break:break-all' : 'white-space:pre;overflow:hidden'}">${lines.map(([k, t]) => `<div style="padding:0 10px;${k === '+' ? 'background:rgba(161,193,129,.13);color:#b9d69a' : k === '-' ? 'background:rgba(208,114,119,.13);color:#e29a9e' : k === '@@' ? 'color:var(--ac);background:rgba(116,173,232,.07)' : 'color:#c8ccd4'}">${k === '@@' ? '' : `<span style="opacity:.5;display:inline-block;width:12px">${k}</span>`}${t.replace(/</g, '&lt;')}</div>`).join('')}</div>`;
const mvChatHead = (opts = {}) => mvHeader({ left: mvBack(), title: 'Make the web app mobile-friendly', sub: `${mvDotHtml('working')} Claude Agent · agentZ · This Mac`, right: mvIbtn('more-h'), ...opts });
const mvDotHtml = (state) => `<span class="dot ${state}" style="vertical-align:1px"></span>`;
const mvTalk = () => mvUser('On a phone the sidebar eats the screen. Make the thread usable at 390px wide.') +
  mvAgentText(`I’ll switch the shell to one pane below 640px and give the sidebar its own screen. First I’ll read how ${mvCode('Shell')} lays out the sidebar.`) +
  mvWorkGroup('Read 3 files, searched 2 times') +
  mvTool('pencil', 'Edit', 'crates/app/src/shell.rs', { extra: '<span class="xs"><span class="okc">+4</span> <span class="delc">−1</span></span>' }) +
  mvAgentText('The shell now drops the sidebar below 640px. Next, the thread header gets a back button.');
const mvConversation = (inner = mvTalk(), { pad = '8px 14px' } = {}) => `<div class="col grow" style="min-height:0;overflow:hidden;padding:${pad};justify-content:flex-end">${inner}</div>`;

// The composer variants all start from this: a rounded field and a row of controls.
const mvSend = ({ stop = false, ready = true, size = 36 } = {}) => `<span style="width:${size}px;height:${size}px;border-radius:${size / 2}px;display:grid;place-items:center;flex:none;background:${stop ? 'var(--t)' : ready ? 'var(--ac)' : 'var(--sel)'};color:#1b1f26">${ic(stop ? 'square' : 'arrow-up', '')}</span>`;
const mvPill = (lead, label, { chev = true, h = 32 } = {}) => `<span class="row none" style="height:${h}px;gap:5px;padding:0 10px;border-radius:${h / 2}px;border:1px solid var(--b);font-size:13px;color:var(--mu);white-space:nowrap">${lead}${label}${chev ? ic('chev-down', 'xs') : ''}</span>`;
const mvComposer = ({ text = '', ready = !!text, stop = false, controls, pad = '8px 10px 8px' } = {}) => {
  const body = text ? `<span style="font-size:16px;line-height:22px">${text}<span style="display:inline-block;width:2px;height:19px;background:var(--ac);vertical-align:-4px"></span></span>` : '<span class="ph" style="font-size:16px">Message Claude Agent…</span>';
  const row = controls ?? `${mvIbtn('plus', { size: 36, color: 'var(--mu)' })}${mvPill(mvGlyph('claude', 16), 'Opus 5.5')}<span class="grow"></span>${mvIbtn('mic', { size: 36, color: 'var(--mu)' })}${mvSend({ stop, ready })}`;
  return `<div style="padding:${pad};background:var(--ed);border-top:1px solid var(--b);flex:none"><div class="col" style="border:1px solid var(--b);border-radius:20px;background:var(--panel);padding:10px 8px 6px 14px;gap:6px"><div style="min-height:24px">${body}</div><div class="row" style="gap:4px;margin-left:-6px">${row}</div></div></div>`;
};

// The iOS keyboard, which takes 336px of a 844px screen.
const mvKeyboard = () => {
  const key = (k, w = 32) => `<span style="width:${w}px;height:42px;border-radius:5px;background:#6b6e74;color:#fff;display:grid;place-items:center;font-size:20px;box-shadow:0 1px 0 #111">${k}</span>`;
  const rowK = (keys, pad = 0) => `<div class="row" style="gap:6px;justify-content:center;padding:0 ${pad}px">${keys}</div>`;
  return `<div class="col" style="height:291px;flex:none;background:#2b2d31;padding:8px 3px 0;gap:11px">
    <div class="row" style="height:36px;justify-content:space-around;color:#e6e9ee;font-size:16px;margin-top:-4px"><span>the</span><span style="width:1px;height:22px;background:#555"></span><span>shell</span><span style="width:1px;height:22px;background:#555"></span><span>sidebar</span></div>
    ${rowK([...'qwertyuiop'].map((k) => key(k)).join(''))}${rowK([...'asdfghjkl'].map((k) => key(k)).join(''), 16)}
    ${rowK(key('⇧', 44) + [...'zxcvbnm'].map((k) => key(k)).join('') + key('⌫', 44))}
    ${rowK(key('123', 88) + key('space', 182) + key('return', 88))}</div>`;
};

// A bottom sheet over a dimmed screen. `top` is where its top edge sits.
const mvSheet = (inner, { top = 380, title = '', right = '', dim = true } = {}) => `${dim ? '<div style="position:absolute;inset:0;background:rgba(0,0,0,.45);z-index:20"></div>' : ''}
  <div class="col" style="position:absolute;left:0;right:0;bottom:0;top:${top}px;z-index:21;background:var(--panel);border-radius:18px 18px 0 0;border-top:1px solid var(--b);box-shadow:0 -12px 40px rgba(0,0,0,.45)">
    <i style="width:36px;height:5px;border-radius:3px;background:#5b606b;display:block;margin:7px auto 2px;flex:none"></i>
    ${title ? `<div class="row" style="height:44px;padding:0 16px;flex:none"><span class="b6 grow" style="font-size:17px">${title}</span>${right}</div>` : ''}
    <div class="col grow" style="min-height:0;overflow:hidden">${inner}</div><div style="height:34px;flex:none"></div></div>`;
const mvSheetRow = (lead, label, { sub = '', right = '', on = false, h = 52 } = {}) => `<div class="row" style="min-height:${h}px;padding:0 16px;gap:12px;${on ? 'background:var(--sel);' : ''}">${lead}<span class="col grow" style="gap:1px"><span style="font-size:15px">${label}</span>${sub ? `<span class="xs mu">${sub}</span>` : ''}</span>${right}${on ? ic('check', 'sm ac') : ''}</div>`;

// Settings rows at touch size, iOS-style grouped list.
const mvGroup = (rows, { title = '' } = {}) => `${title ? mvSection(title, 'padding-top:16px') : '<div style="height:16px"></div>'}<div style="margin:0 16px;border-radius:12px;background:var(--panel);border:1px solid var(--bv);overflow:hidden">${rows.join('<div style="height:1px;background:var(--bv);margin-left:52px"></div>')}</div>`;
const mvSetRow = (icon, label, { value = '', chev = true, color = '#5a6f99', toggle = null } = {}) => `<div class="row" style="height:48px;padding:0 14px;gap:12px"><span style="width:28px;height:28px;border-radius:7px;background:${color};display:grid;place-items:center;color:#fff;flex:none">${ic(icon, 'sm')}</span><span class="grow" style="font-size:15px">${label}</span>${value ? `<span class="sm mu">${value}</span>` : ''}${toggle !== null ? mvToggle(toggle) : chev ? ic('chev-right', 'sm ph') : ''}</div>`;
const mvToggle = (on) => `<span style="width:46px;height:28px;border-radius:14px;flex:none;position:relative;display:inline-block;background:${on ? '#5a7099' : '#3b404a'}"><i style="position:absolute;top:2px;${on ? 'right:2px' : 'left:2px'};width:24px;height:24px;border-radius:50%;background:#e6e9ee;display:block"></i></span>`;

// A bottom tab bar (above the home indicator).
const mvTabBar = (items, active = 0) => `<div class="row" style="height:56px;flex:none;background:var(--panel);border-top:1px solid var(--b);justify-content:space-around">${items.map(([icon, label, badge], i) => `<span class="col" style="align-items:center;gap:2px;width:72px;position:relative;font-size:10.5px;color:${i === active ? 'var(--ac)' : 'var(--ph)'}">${ic(icon, 'lg')}${label}${badge ? `<span style="position:absolute;top:-2px;left:42px;min-width:16px;height:16px;padding:0 4px;border-radius:8px;background:var(--warn);color:#1b1f26;font-size:10px;font-weight:700;display:grid;place-items:center">${badge}</span>` : ''}</span>`).join('')}</div>`;

// The desktop thread at desktop sizes: 13px text, 22px chips that overflow a phone.
const c2like = () => `<div style="align-self:flex-end;max-width:80%;background:#3a3f4b;border-radius:10px;padding:6px 10px;line-height:19px">On a phone the sidebar eats the screen.</div><div style="line-height:19px">I’ll switch the shell to one pane below 640px.</div><div class="row g1 xs mu" style="height:24px">${ic('file', 'xs')}Read crates/app/src/shell.rs</div><div class="row g1 xs mu" style="height:24px">${ic('pencil', 'xs')}Edit crates/app/src/shell.rs <span class="okc">+4</span></div><div style="border-top:1px solid var(--b);margin:0 -12px -12px;padding:8px"><div class="ph" style="padding:2px 2px 8px">Message the agent…</div><div class="row" style="gap:4px;white-space:nowrap;overflow:hidden">${ibtn('plus')}<span class="chip">✻ Claude Agent</span><span class="chip">Personal</span><span class="chip">69%</span><span class="chip">Default</span><span class="chip">Opus 5.5</span></div></div>`;
// Desktop shell squeezed into a width, as the web app draws it today.
const mvDesktopShell = (w, { sidebarW = 290 } = {}) => `<div class="col" style="height:100%;background:var(--ed)">
  <div class="row" style="height:36px;flex:none;background:var(--title);border-bottom:1px solid var(--b);padding:0 8px;gap:8px">${ic('sidebar', 'sm mu')}<span class="row g1 sm trunc">${ic('list', 'xs mu')}All projects${ic('chev-down', 'xs mu')}</span><span class="grow"></span><span class="viewtabs" style="margin:0;font-size:12px;display:flex;border:1px solid var(--b);border-radius:6px;overflow:hidden"><span style="padding:2px 8px;background:#3d4a5c;color:var(--ac)">Agents</span><span style="padding:2px 8px">Workspaces</span></span></div>
  <div class="row" style="flex:1;min-height:0;align-items:stretch">${sidebarW ? `<div class="col" style="width:${sidebarW}px;flex:none;background:var(--panel);border-right:1px solid var(--b)">${sbHead()}<div class="col" style="padding:4px 0">${MV_THREADS.slice(0, 6).map((t) => `<div class="row" style="height:30px;padding:0 12px;gap:8px;font-size:13px">${dot(t.state === 'idle' ? '' : t.state)}<span class="trunc grow">${t.title}</span><span class="xs ph">${t.ago}</span></div>`).join('')}</div></div>` : ''}
  <div class="col grow" style="padding:12px;font-size:13px;overflow:hidden;justify-content:flex-end;gap:6px">${c2like()}</div></div></div>`;
