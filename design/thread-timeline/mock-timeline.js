// Thread timeline: the demo world and the pieces this round's mocks share. Loaded after
// board/mock.js; names start with tl so they don't clash with it. Sizes follow t3code's timeline
// (rows min-h-6 = 24 px, text-sm = 14 px, icons 16 px in a 24 px slot, hairlines border/60).

// lucide icons t3code uses for the timeline.
ICONS.brain = '<path d="M12 5a3 3 0 1 0-5.997.125 4 4 0 0 0-2.526 5.77 4 4 0 0 0 .556 6.588A4 4 0 1 0 12 18Z"/><path d="M12 5a3 3 0 1 1 5.997.125 4 4 0 0 1 2.526 5.77 4 4 0 0 1-.556 6.588A4 4 0 1 1 12 18Z"/><path d="M15 13a4.5 4.5 0 0 1-3-4 4.5 4.5 0 0 1-3 4"/>';
ICONS['square-pen'] = '<path d="M12 3H5a2 2 0 0 0-2 2v14a2 2 0 0 0 2 2h14a2 2 0 0 0 2-2v-7"/><path d="M18.375 2.625a1 1 0 0 1 3 3l-9.013 9.014a2 2 0 0 1-.853.505l-2.873.84a.5.5 0 0 1-.62-.62l.84-2.873a2 2 0 0 1 .506-.852z"/>';
ICONS.hammer = '<path d="m15 12-8.373 8.373a1 1 0 1 1-3-3L12 9"/><path d="m18 15 4-4"/><path d="m21.5 11.5-1.914-1.914A2 2 0 0 1 19 8.172V7l-2.26-2.26a6 6 0 0 0-4.202-1.756L9 2.96l.92.82A6.18 6.18 0 0 1 12 8.4V10l2 2h1.172a2 2 0 0 1 1.414.586L18.5 14.5"/>';
ICONS.wrench = '<path d="M14.7 6.3a1 1 0 0 0 0 1.4l1.6 1.6a1 1 0 0 0 1.4 0l3.77-3.77a6 6 0 0 1-7.94 7.94l-6.91 6.91a2.12 2.12 0 0 1-3-3l6.91-6.91a6 6 0 0 1 7.94-7.94l-3.76 3.76z"/>';
ICONS.reply = '<polyline points="9 17 4 12 9 7"/><path d="M20 18v-2a4 4 0 0 0-4-4H4"/>';
ICONS.fork = '<circle cx="12" cy="18" r="3"/><circle cx="6" cy="6" r="3"/><circle cx="18" cy="6" r="3"/><path d="M18 9v2c0 .6-.4 1-1 1H7c-.6 0-1-.4-1-1V9"/><path d="M12 12v3"/>';
ICONS.volume = '<path d="M11 4.702a.705.705 0 0 0-1.203-.498L6.413 7.587A1.4 1.4 0 0 1 5.416 8H3a1 1 0 0 0-1 1v6a1 1 0 0 0 1 1h2.416a1.4 1.4 0 0 1 .997.413l3.383 3.384A.705.705 0 0 0 11 19.298z"/><path d="M16 9a5 5 0 0 1 0 6"/>';
ICONS.sparkle = '<path d="M9.937 15.5A2 2 0 0 0 8.5 14.063l-6.135-1.582a.5.5 0 0 1 0-.962L8.5 9.936A2 2 0 0 0 9.937 8.5l1.582-6.135a.5.5 0 0 1 .963 0L14.063 8.5A2 2 0 0 0 15.5 9.937l6.135 1.581a.5.5 0 0 1 0 .964L15.5 14.063a2 2 0 0 0-1.437 1.437l-1.582 6.135a.5.5 0 0 1-.963 0z"/>';
ICONS.image = '<rect width="18" height="18" x="3" y="3" rx="2" ry="2"/><circle cx="9" cy="9" r="2"/><path d="m21 15-3.086-3.086a2 2 0 0 0-2.828 0L6 21"/>';
ICONS.subchat = '<path d="M14 9a2 2 0 0 1-2 2H6l-4 4V4a2 2 0 0 1 2-2h8a2 2 0 0 1 2 2z"/><path d="M18 9h2a2 2 0 0 1 2 2v11l-4-4h-6a2 2 0 0 1-2-2v-1"/>';
ICONS.loader = '<path d="M21 12a9 9 0 1 1-6.219-8.56"/>';
ICONS['file-code'] = '<path d="M10 12.5 8 15l2 2.5"/><path d="m14 12.5 2 2.5-2 2.5"/><path d="M14 2v4a2 2 0 0 0 2 2h4"/><path d="M15 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V7z"/>';
ICONS.xmark = '<path d="M18 6 6 18"/><path d="m6 6 12 12"/>';

// The user's dark theme, sampled from their recording of December 8, 2026.
const TL_THEME = '--ed:#232325;--panel:#26282b;--b:#3a3b3f;--hair:rgba(58,59,63,.6);--t:#e4e5e8;--mu:#a3a4a8;--ph:#7c7e83;--ac:#4573e8;--ok:#84bb80;--del:#e5737a;--bubble:#38383d;';
const tlFrame = (html, { w = 720, h = 400, style = '' } = {}) => frame(`<div style="padding:16px 28px 0;height:100%;overflow:hidden">${html}</div>`, { w, h, style: TL_THEME + 'background:var(--ed);' + style });
const TL_CODE = "font:12.5px 'IBM Plex Mono',Menlo,monospace";
const code = (text) => `<span style="${TL_CODE};background:#2e2f33;border-radius:4px;padding:1px 4px">${text}</span>`;

// Messages.
const tlBubble = (text) => `<div style="display:flex;justify-content:flex-end;padding:6px 0 14px"><div style="max-width:78%;background:var(--bubble);border-radius:14px;padding:8px 14px;line-height:21px">${text}</div></div>`;
const tlPara = (html, style = '') => `<div style="line-height:22px;padding:3px 0 8px;${style}">${html}</div>`;

// A hairline under a row (t3code's border-b border-border/60).
const tlHair = (style = '') => `<div style="height:1px;background:var(--hair);${style}"></div>`;
// A shimmering label, as a still: a lighter band across muted text.
const tlShimmer = (text) => `<span style="background:linear-gradient(90deg,var(--mu) 0%,var(--mu) 35%,#f2f3f5 50%,var(--mu) 65%,var(--mu) 100%);-webkit-background-clip:text;background-clip:text;color:transparent">${text}</span>`;
const tlTime = (text = '9:41 AM', show = false) => `<span class="xs" style="color:var(--ph);margin-left:auto;padding-left:8px;${show ? '' : 'opacity:0'}">${text}</span>`;

// t3code's WorkLogLine: a 24 px slot for the icon, then the muted label, then what trails it.
const tlIcon = (name, color = 'var(--ph)') => `<span style="width:24px;height:24px;display:inline-flex;align-items:center;justify-content:center;color:${color};flex:none">${ic(name)}</span>`;
const tlLine = (icon, label, { trailing = '', color = 'var(--mu)', wrap = false, iconColor, style = '' } = {}) => `<div class="row" style="min-height:24px;gap:6px;font-size:14px;line-height:22px;padding:1px 2px;${wrap ? 'align-items:flex-start' : ''};${style}">${icon ? tlIcon(icon, iconColor) : ''}<span class="${wrap ? '' : 'trunc'}" style="color:${color};min-width:0;flex:1">${label}</span>${trailing}</div>`;

// Tool calls of the world, with t3code's icon for each kind and agentZ's file icon (tool-calls 1B).
const TL_CALLS = {
  read1: { kind: 'eye', file: 'file-code', label: `Read ${code('crates/app/src/agent_view.rs')}` },
  search: { kind: 'search', file: 'search', label: `Searched for ${code('fn work_group')}` },
  read2: { kind: 'eye', file: 'file-code', label: `Read ${code('crates/gpui/src/elements/list.rs')}` },
  test1: { kind: 'terminal', file: 'terminal', label: `Ran ${code('cargo test -p app work_group')}` },
  edit: { kind: 'square-pen', file: 'file-code', label: `Edited ${code('agent_view.rs')} <span style="color:var(--ok)">+84</span> <span style="color:var(--del)">−31</span>` },
  test2: { kind: 'terminal', file: 'terminal', label: `Ran ${code('cargo test -p app')}` },
  img1: { kind: 'eye', file: 'image', label: `Read ${code('/tmp/scroll-before.png')}` },
  img2: { kind: 'eye', file: 'image', label: `Read ${code('/tmp/scroll-after.png')}` },
};
const tlCall = (call, { icons = 'kind', time = false, failed = false } = {}) => tlLine(icons === 'file' ? call.file : call.kind, call.label, {
  trailing: (failed ? `<span style="color:var(--del);display:inline-flex">${ic('xmark', 'xs')}</span>` : '') + tlTime('9:43 AM', time),
});

// A thought, as t3code's row: the brain, "Thought" and the thought's first lines, clamped.
const TL_THOUGHT = 'The list measures rows above the view ahead of time. A folded turn’s rows are still rows, drawn at zero height, so a long turn draws all of them each frame.';
const tlThought = ({ live = false, text = TL_THOUGHT } = {}) => tlLine('brain', `<span style="color:var(--t)">${live ? tlShimmer('Thinking') : 'Thought'}</span> <span style="color:var(--mu)">${text}</span>`, { wrap: true, style: 'display:flex' });

// A tool group's line (t3code's WorkGroupHeader): its icon and the words for what it did.
const TL_GROUP1 = { icon: 'hammer', words: 'Read 2 files, ran 1 command, and performed 1 other action', calls: ['read1', 'search', 'read2', 'test1'] };
const TL_GROUP2 = { icon: 'hammer', words: 'Changed 1 file, ran 1 command, and performed 2 other actions', calls: ['edit', 'test2', 'img1', 'img2'], changes: '<span style="color:var(--ok)">+84</span> <span style="color:var(--del)">−31</span>' };
const tlGroupLine = (group, { open = false, extra = '', chevron = false } = {}) => tlLine(group.icon, group.words + (chevron ? ` <span style="display:inline-flex;vertical-align:middle;color:var(--ph)">${ic(open ? 'chev-down' : 'chev-right', 'xs')}</span>` : ''), { trailing: extra + tlTime('9:43 AM') });
// An opened group: its rows in a list that scrolls past 18 rem.
const tlGroupRows = (group, opts = {}) => `<div style="padding:0 0 4px">${group.calls.map((key) => tlCall(TL_CALLS[key], opts)).join('')}</div>`;

// Screenshots the agent read, as thumbnails (t3code's viewed-images row: wrapping, gap-2).
const tlShot = (label, w = 150, h = 94) => `<div style="width:${w}px;height:${h}px;border-radius:8px;border:1px solid var(--b);background:#e9e9ec;position:relative;overflow:hidden;flex:none"><div style="position:absolute;left:8px;right:44px;top:10px;height:6px;border-radius:3px;background:#cfd0d4"></div><div style="position:absolute;left:8px;right:60px;top:22px;height:6px;border-radius:3px;background:#d9dade"></div><div style="position:absolute;right:6px;top:8px;width:30px;bottom:8px;border-radius:3px;background:#dcdde1"></div><div style="position:absolute;left:8px;bottom:6px;font:9px -apple-system,sans-serif;color:#7c7e83">${label}</div></div>`;
const tlGallery = (style = '') => `<div class="row" style="gap:8px;padding:4px 2px 10px;flex-wrap:wrap;${style}">${tlShot('scroll-before.png')}${tlShot('scroll-after.png')}</div>`;

// The rows at the head of a turn: t3code's working row and its turn fold, each with a hairline.
const tlWorking = (time = '1m 56s', { chevron = false } = {}) => `<div style="padding:4px 0 8px"><div class="row" style="height:24px;padding:0 4px;gap:4px;font-size:14px;color:var(--mu)">Working for <span style="font-variant-numeric:tabular-nums">${time}</span>${chevron ? `<span style="display:inline-flex;color:var(--ph)">${ic('chev-right', 'sm')}</span>` : ''}</div></div>${tlHair('margin-bottom:10px')}`;
const tlFold = (label = 'Worked for 21m 58s', { open = false, extra = '', hair = true, time = false } = {}) => `<div style="padding:4px 0 8px"><div class="row" style="height:24px;padding:0 4px;gap:4px;font-size:14px;color:var(--mu)">${label}<span style="display:inline-flex;color:var(--ph)">${ic(open ? 'chev-down' : 'chev-right', 'sm')}</span>${extra}${tlTime('9:41 AM', time)}</div></div>${hair ? tlHair('margin-bottom:10px') : ''}`;

// The turn's words.
const TL_ASK = 'Scrolling a long thread is laggy, especially past a big folded turn. Fix it.';
const TL_MSG1 = 'I’ll start with how the conversation list draws a folded turn.';
const TL_MSG2 = 'Every folded row is still a row in the list, drawn at zero height, so a long turn draws hundreds of them each frame. I’ll make a folded group one row.';
const TL_REPLY = `Scrolling is smooth again: a folded turn is one row now, and a frame draws only what’s on screen. All 418 app tests pass, and ${code('scroll-after.png')} shows the same thread at 120 fps.`;

// t3code's buttons under a reply (AssistantMessageMeta), 12 px icons in 24 px ghost buttons.
const tlBtn = (name) => `<span style="width:24px;height:24px;display:inline-flex;align-items:center;justify-content:center;color:var(--ph);border-radius:6px">${ic(name, 'xs')}</span>`;
const tlMetaT3 = ({ subchat = false } = {}) => `<div class="row" style="gap:2px;padding:0 2px 12px;font-size:12px">${tlBtn('copy')}${tlBtn('fork')}${tlBtn('reply')}${subchat ? tlBtn('subchat') : ''}${tlBtn('volume')}<span style="color:var(--ph);margin-left:6px">9:52 AM</span></div>`;
const tlMetaToday = () => `<div class="row" style="gap:10px;padding:0 2px 12px;font-size:12px;color:var(--ph)"><span class="row g1">${ic('clock', 'xs')}21m 59s</span>${ic('sparkle', 'xs')}${ic('copy', 'xs')}${ic('fork', 'xs')}${ic('subchat', 'xs')}</div>`;
