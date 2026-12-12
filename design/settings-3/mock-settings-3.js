// Settings, round 3: the Settings sheet as settings_page.rs and settings_page/nav.rs draw it
// today, at the default text size (14 px text, 16 px rem) in Neutral Dark with the emerald
// accent (your theme; index.html sets mock.css's colors to it), with every size the
// topics vary given as a spec. Loaded after board/mock.js; names start with s3.

Object.assign(ICONS, {
  sparkle: '<path d="M9.937 15.5A2 2 0 0 0 8.5 14.063l-6.135-1.582a.5.5 0 0 1 0-.962L8.5 9.936A2 2 0 0 0 9.937 8.5l1.582-6.135a.5.5 0 0 1 .963 0L14.063 8.5A2 2 0 0 0 15.5 9.937l6.135 1.581a.5.5 0 0 1 0 .964L15.5 14.063a2 2 0 0 0-1.437 1.437l-1.582 6.135a.5.5 0 0 1-.963 0z"/>',
  book: '<path d="M4 19.5v-15A2.5 2.5 0 0 1 6.5 2H19a1 1 0 0 1 1 1v18a1 1 0 0 1-1 1H6.5a1 1 0 0 1 0-5H20"/>',
  hammer: '<path d="m15 12-8.373 8.373a1 1 0 1 1-3-3L12 9"/><path d="m18 15 4-4"/><path d="m21.5 11.5-1.914-1.914A2 2 0 0 1 19 8.172V7l-2.26-2.26a6 6 0 0 0-4.202-1.756L9 2.96l.92.82A6.18 6.18 0 0 1 12 8.4V10l2 2h1.172a2 2 0 0 1 1.414.586L18.5 14.5"/>',
  database: '<ellipse cx="12" cy="5" rx="9" ry="3"/><path d="M3 5V19A9 3 0 0 0 21 19V5"/><path d="M3 12A9 3 0 0 0 21 12"/>',
  lock: '<rect width="18" height="11" x="3" y="11" rx="2" ry="2"/><path d="M7 11V7a5 5 0 0 1 10 0v4"/>',
  'arrow-left': '<path d="m12 19-7-7 7-7"/><path d="M19 12H5"/>',
  'rotate': '<path d="M21 12a9 9 0 1 1-9-9c2.52 0 4.93 1 6.74 2.74L21 8"/><path d="M21 3v5h-5"/>',
});

const S3_PAGES = [
  ['agentZ', [['General', 'settings'], ['Appearance', 'eye'], ['Notifications', 'bell'], ['Permissions', 'lock']]],
  ['Threads', [['Threads', 'chat'], ['Subthreads', 'users'], ['Thread titles', 'pencil'], ['Artifacts', 'file']]],
  ['Agents', [['Agents', 'sparkle'], ['Skills', 'book'], ['MCP Servers', 'hammer']]],
  ['Machines', [['Machines', 'server'], ['Storage', 'database']]],
];
const S3_PROJECTS = [
  { name: 'agentZ', mono: 'AZ', bg: '#4b3034', fg: '#e06c75' },
  { name: 'ielts-today', mono: 'IT', bg: '#3b3a5c', fg: '#a7a2f0' },
  { name: 'fluency.uz', mono: 'FU', bg: '#4d3238', fg: '#e57887' },
];
// A short line under each page's title, for the headers that have one (new copy).
const S3_DESCRIPTIONS = {
  General: 'Projects across machines, the server, and features still being tried.',
  Appearance: 'Theme, text size, the picture behind the window, and motion.',
  Threads: 'How threads are listed, sent, shown and archived.',
  Agents: 'Install agents, and keep their accounts and defaults.',
  Storage: 'What workspaces and builds take on each machine, and cleaning up.',
  'Claude Agent': 'v0.33.1 · Claude Code over ACP',
};

const s3ProjectIcon = (project, size = 14) => `<span style="width:${size}px;height:${size}px;border-radius:4px;flex:none;display:inline-grid;place-items:center;background:${project.bg};color:${project.fg};font-size:${Math.round(size * 0.45)}px;font-weight:700;letter-spacing:-.2px">${project.mono}</span>`;

// Today's sizes, from the code. Every topic's option is this with some of it changed.
const S3_TODAY = {
  nav: {
    width: 226,
    // "Settings" over the search (nav.rs: Label, semibold, px_3 pt_3).
    title: { show: true, size: 14, weight: 600 },
    top: 'today',
    // render_search_box: m_2, 28 px, the text at 14.
    search: { h: 28, size: 14 },
    listPad: 4,
    gap: 1,
    // render_nav_heading: LabelSize::Small, muted, px_2 pt_3 pb_1.
    heading: { size: 12, weight: 400, color: 'var(--mu)', pt: 12, pb: 4, px: 8 },
    // render_nav_item: 28 px, px_2, gap_2, rounded_md, IconSize::Small, text_ui (14).
    row: { h: 28, px: 8, gap: 8, radius: 6, size: 14, weight: 400, onWeight: 400, icon: 14, margin: 0, project: 14 },
    sel: 'fill',
  },
  // Headline::new(..).size(HeadlineSize::Small): 1 rem, regular, at the top of the list.
  page: { size: 16, weight: 400, lh: 25.6 },
  header: 'today',
  // render_section_title: LabelSize::Large semibold; render_row_title: medium; descriptions Small.
  section: { size: 16, weight: 600, color: 'var(--t)', style: 'card' },
  rowTitle: { size: 14, weight: 500 },
  desc: { size: 12 },
  control: { size: 14 },
};

function s3Spec(change = {}) {
  const merge = (base, over) => {
    const out = { ...base };
    for (const [key, value] of Object.entries(over)) {
      out[key] = value && typeof value === 'object' && !Array.isArray(value) && base[key] && typeof base[key] === 'object' ? merge(base[key], value) : value;
    }
    return out;
  };
  return merge(S3_TODAY, change);
}

// ---- Controls, as settings_page.rs draws them -----------------------------------------------
const s3Switch = (on) => `<span style="width:30px;height:16px;border-radius:8px;flex:none;display:inline-block;position:relative;vertical-align:middle;background:${on ? '#4fb881' : '#26272a'};border:1px solid ${on ? '#4fb881' : '#2f3034'}"><i style="position:absolute;top:1px;${on ? 'right:1px' : 'left:1px'};width:12px;height:12px;border-radius:50%;background:${on ? '#131417' : '#868d9c'}"></i></span>`;
// DropdownStyle::Bordered with t3code's chevron.
const s3Dd = (label, size = 14, icon = '') => `<span class="row" style="gap:6px;height:26px;padding:0 6px 0 8px;border-radius:6px;border:1px solid var(--b);white-space:nowrap;font-size:${size}px">${icon}${label}${ic('chev-down', 'xs mu')}</span>`;
const s3Reset = () => `<span class="ibtn sm" style="color:var(--mu)">${ic('undo', 'xs')}</span>`;
const s3Close = (style = '') => `<span class="ibtn" style="${style}">${ic('x', 'sm')}</span>`;
const s3Btn = (label, icon = '') => `<span class="btn" style="height:26px;font-size:13px;background:none">${icon}${label}</span>`;

// ---- The nav ---------------------------------------------------------------------------------
function s3NavRow(label, icon, spec, { on = false, hover = false } = {}) {
  const row = spec.nav.row;
  const sel = spec.nav.sel;
  const accent = 'var(--ac)';
  let bg = 'transparent';
  let border = 'transparent';
  let bar = '';
  let color = row.color || 'var(--mu)';
  let iconColor = 'var(--mu)';
  let weight = row.weight;
  if (hover && !on) { bg = 'var(--hov)'; color = 'var(--t)'; iconColor = 'var(--t)'; }
  if (on) {
    color = 'var(--t)';
    iconColor = 'var(--t)';
    weight = row.onWeight;
    if (sel === 'fill') bg = 'var(--sel)';
    if (sel === 'fill-bar') { bg = 'var(--sel)'; bar = `<i style="position:absolute;left:0;top:7px;bottom:7px;width:3px;border-radius:2px;background:${accent}"></i>`; }
    if (sel === 'zed') { bg = 'rgba(56,58,65,.5)'; border = 'rgba(241,243,247,.14)'; }
    if (sel === 'tint') { bg = 'rgba(79,184,129,.15)'; iconColor = accent; }
    if (sel === 'edge') { bar = `<i style="position:absolute;left:-${row.margin + spec.nav.listPad}px;top:4px;bottom:4px;width:3px;border-radius:0 2px 2px 0;background:${accent}"></i>`; }
  }
  const glyph = typeof icon === 'string'
    ? `<span style="color:${iconColor};display:inline-flex">${ic(icon, row.icon >= 16 ? '' : 'sm')}</span>`
    : s3ProjectIcon(icon, row.project);
  return `<div class="row" style="position:relative;height:${row.h}px;padding:0 ${row.px}px;gap:${row.gap}px;border-radius:${row.radius}px;margin:0 ${row.margin}px;flex:none;background:${bg};border:1px solid ${border};font-size:${row.size}px;font-weight:${weight};color:${color}">${bar}${glyph}<span class="grow trunc">${label}</span></div>`;
}

function s3NavHeading(text, spec) {
  const h = spec.nav.heading;
  return `<div style="padding:${h.pt}px ${h.px + spec.nav.row.margin}px ${h.pb}px;font-size:${h.size}px;font-weight:${h.weight};color:${h.color};flex:none;${h.upper ? 'text-transform:uppercase;letter-spacing:.04em;' : ''}">${text}</div>`;
}

function s3Search(spec, style = 'margin:8px') {
  const s = spec.nav.search;
  return `<div class="row" style="height:${s.h}px;padding:0 2px 0 8px;gap:6px;border-radius:6px;border:1px solid var(--b);background:var(--ed);flex:none;font-size:${s.size}px;color:var(--ph);${style}">${ic('search', 'sm mu')}<span class="grow">Search settings…</span></div>`;
}

/** The nav column. `top` is today's title over the search, or html for a header's band. */
function s3Nav(spec, { on = 'General', hover = 'Notifications', top } = {}) {
  const items = [];
  for (const [heading, pages] of S3_PAGES) {
    items.push(s3NavHeading(heading, spec));
    for (const [label, icon] of pages) items.push(s3NavRow(label, icon, spec, { on: label === on, hover: label === hover }));
  }
  items.push(s3NavHeading('Projects', spec));
  for (const project of S3_PROJECTS) items.push(s3NavRow(project.name, project, spec, { on: project.name === on, hover: project.name === hover }));
  const t = spec.nav.title;
  const head = top !== undefined ? top
    : `${t.show ? `<div style="padding:12px 12px 0;font-size:${t.size}px;font-weight:${t.weight};flex:none">Settings</div>` : ''}${s3Search(spec)}`;
  return `<div class="col" style="width:${spec.nav.width}px;height:100%;flex:none;background:var(--panel);border-right:1px solid var(--b)">${head}<div class="col" style="flex:1;min-height:0;overflow:hidden;padding:0 ${spec.nav.listPad}px 4px;gap:${spec.nav.gap}px">${items.join('')}</div></div>`;
}

// ---- The page ----------------------------------------------------------------------------------
function s3Row(title, desc, control, spec, { reset = false } = {}) {
  return `<div class="row" style="padding:12px 16px;gap:24px"><div class="col grow" style="gap:2px"><span class="row g1" style="font-size:${spec.rowTitle.size}px;font-weight:${spec.rowTitle.weight}">${title}${reset ? s3Reset() : ''}</span>${desc ? `<span style="font-size:${spec.desc.size}px;color:var(--mu);line-height:1.4">${desc}</span>` : ''}</div><div class="none">${control}</div></div>`;
}

function s3Section(title, rows, spec) {
  const s = spec.section;
  const heading = s.style === 'zed'
    ? `<div class="col" style="gap:6px"><span class="mono-font" style="font-size:${s.size}px;color:${s.color};font-weight:${s.weight}">${title}</span><div style="height:1px;background:var(--bv)"></div></div>`
    : `<div class="row" style="min-height:${s.size >= 16 ? 28 : 20}px;font-size:${s.size}px;font-weight:${s.weight};color:${s.color};${s.upper ? 'text-transform:uppercase;letter-spacing:.04em;' : ''}">${title}</div>`;
  const body = s.style === 'zed'
    ? `<div class="col">${rows.join('')}</div>`
    : `<div class="col" style="border:1px solid var(--b);border-radius:8px;background:var(--panel)">${rows.map((row, index) => `<div style="${index < rows.length - 1 ? 'border-bottom:1px solid var(--b)' : ''}">${row}</div>`).join('')}</div>`;
  return `<div class="col" style="gap:${s.gap ?? 10}px">${heading}${body}</div>`;
}

const S3_GENERAL = (spec) => [
  s3Section('Projects', [
    s3Row('Combine matching repositories across machines', 'Checkouts of one repository, on this machine or others, share one entry in the projects list.', s3Switch(true), spec),
    s3Row('Combine by', 'Projects from the same repository share one row.', s3Dd('Repository', spec.control.size), spec),
  ], spec),
  s3Section('Server', [
    s3Row('Start at login', 'Starts the server when you log in, before agentZ opens, so scripts using agentz-server call can reach it.', s3Switch(false), spec),
    s3Row('Continue threads after restarts', 'When a server restarts (an update, a crash, a reboot), the turns it cut short go on by themselves, on every machine. Threads waiting for you, stopped, archived or snoozed don’t.', s3Switch(true), spec),
  ], spec),
  s3Section('Experimental', [
    s3Row('ACP v2', 'Asks agents for the draft ACP v2 before v1, on every machine. Most agents’ v2 isn’t stable yet. Agents started after it changes use it.', s3Switch(false), spec),
    s3Row('Suggest next prompt', 'Show a predicted next message in the empty composer after a turn. Tab uses it. Each is an extra request on your plan. Only Claude Agent sends them.', s3Switch(true), spec, { reset: true }),
  ], spec),
];

// Today's page title: a Headline at the top of the scrolling list.
const s3TodayTitle = (name, spec, right = '') => `<div class="row" style="justify-content:space-between;min-height:${spec.page.lh}px;font-size:${spec.page.size}px;font-weight:${spec.page.weight};line-height:${spec.page.lh}px">${name}${right}</div>`;

/** The page's column (720 px, centered, px_8), with the title block given, if any. */
function s3Column(sections, { title = '', top = 24, w = 720 } = {}) {
  return `<div class="col" style="max-width:${w}px;margin:0 auto;padding:${top}px 32px 24px;gap:24px">${title}${sections.join('')}</div>`;
}

/**
 * The sheet: the nav beside the page. `header` draws the page's header:
 *   'today'  the title atop the scrolling page and × in the corner
 *   fn(spec, name) → { band, bar, title, navTop, close }: a bar over the content (`bar`), one
 *   across the whole sheet (`band`), a title block inside the page (`title`), the nav's top.
 */
function s3Sheet(spec, { page = 'General', crumbs = [], navOn, sections, w = 1100, h = 700, hover = 'Notifications', header = spec.header, scrolled = 0, actions = '' } = {}) {
  const body = sections || S3_GENERAL(spec);
  let parts = { band: '', bar: '', title: '', navTop: undefined, close: s3Close('position:absolute;top:10px;right:10px;z-index:3'), top: 24 };
  if (header === 'today') {
    parts.title = crumbs.length
      ? `<div class="row" style="justify-content:space-between;height:28px"><span class="row g15" style="font-size:12px;color:var(--mu)">${ic('arrow-left', 'xs')}${crumbs[crumbs.length - 1]}</span>${actions}</div>${s3TodayTitle(page, spec)}`
      : s3TodayTitle(page, spec, actions);
  } else parts = { ...parts, ...header(spec, { page, crumbs, actions, scrolled }) };
  const content = `<div class="grow" style="position:relative;height:100%;display:flex;flex-direction:column;min-width:0">${parts.bar}<div style="flex:1;min-height:0;overflow:hidden;position:relative"><div style="margin-top:-${scrolled}px">${s3Column(body, { title: parts.title, top: parts.top })}</div></div></div>`;
  return `<div class="m" style="width:${w}px;height:${h}px;border:1px solid var(--b);border-radius:12px;display:flex;flex-direction:column;overflow:hidden;background:var(--ed)">${parts.band}<div class="row" style="flex:1;min-height:0;align-items:stretch;position:relative">${s3Nav(spec, { on: navOn || page, hover, top: parts.navTop })}${content}${parts.close}</div></div>`;
}

// The window around it, dimmed, for the full-size look (Settings is a sheet over the app).
function s3InWindow(sheet, { w = 1240, h = 820 } = {}) {
  return `<div class="m win" style="width:${w}px;height:${h}px"><div class="titlebar">${lights()}${ic('sidebar', 'sm mu')}<span class="row g15" style="font-size:12px;color:var(--mu)">agentZ / Settings page header</span><div class="viewtabs"><span class="on">Agents</span><span>Workspaces</span></div></div><div class="body" style="position:relative;background:#1f2329;display:grid;place-items:center">${sheet}</div></div>`;
}

// A small frame of the app beside a mock, for comparing sizes: a sidebar card and a menu, at
// the code's sizes (thread_card.rs, shelves.rs, ContextMenu).
const s3AppRef = () => `<div class="m" style="width:290px;padding:8px 4px;background:var(--panel);border:1px solid var(--b);border-radius:8px">
  <div class="row" style="height:32px;padding:0 8px;gap:8px;font-size:12px;font-weight:500;color:var(--mu)">Pinned<span class="grow"></span>2</div>
  <div style="margin:2px 0;padding:6px 10px;border-radius:6px;background:var(--sel)"><div class="row g15" style="font-size:12px;color:var(--mu)">${s3ProjectIcon(S3_PROJECTS[0])}<span class="grow">agentZ</span><span>4m</span></div><div style="margin-top:4px;font-size:14px;font-weight:500">Settings page header and nav</div></div>
  <div style="margin:2px 0;padding:6px 10px;border-radius:6px"><div class="row g15" style="font-size:12px;color:var(--mu)">${s3ProjectIcon(S3_PROJECTS[1])}<span class="grow">ielts-today</span><span>1h</span></div><div style="margin-top:4px;font-size:14px">Add the listening practice timer</div></div>
  <div class="row" style="height:32px;padding:0 10px;gap:8px;margin-top:6px;border-top:1px solid var(--b);font-size:14px;color:var(--mu)">${ic('settings', 'sm')}Settings<span style="width:12px"></span>${ic('gauge', 'sm')}Usage</div>
</div>`;
ICONS.gauge = '<path d="m12 14 4-4"/><path d="M3.34 19a10 10 0 1 1 17.32 0"/>';
