// Skills sharing: Settings as settings_page draws it today (the 226 px sections list, t3code's
// 48 px header with its breadcrumb, a 720 px column of rows), Settings › Skills' rows as
// skills.rs draws them, agents' glyphs, file trees, terminals and small diagrams. Loaded after
// board/mock.js only (so decisions.js can load the topics too); names start with sk.

Object.assign(ICONS, {
  book: '<path d="M4 19.5v-15A2.5 2.5 0 0 1 6.5 2H19a1 1 0 0 1 1 1v18a1 1 0 0 1-1 1H6.5a1 1 0 0 1 0-5H20"/>',
  hammer: '<path d="m15 12-8.373 8.373a1 1 0 1 1-3-3L12 9"/><path d="m18 15 4-4"/><path d="m21.5 11.5-1.914-1.914A2 2 0 0 1 19 8.172V7l-2.26-2.26a6 6 0 0 0-4.202-1.756L9 2.96l.92.82A6.18 6.18 0 0 1 12 8.4V10l2 2h1.172a2 2 0 0 1 1.414.586L18.5 14.5"/>',
  sparkle: '<path d="M9.937 15.5A2 2 0 0 0 8.5 14.063l-6.135-1.582a.5.5 0 0 1 0-.962L8.5 9.936A2 2 0 0 0 9.937 8.5l1.582-6.135a.5.5 0 0 1 .963 0L14.063 8.5A2 2 0 0 0 15.5 9.937l6.135 1.581a.5.5 0 0 1 0 .964L15.5 14.063a2 2 0 0 0-1.437 1.437l-1.582 6.135a.5.5 0 0 1-.963 0z"/>',
  share: '<circle cx="18" cy="5" r="3"/><circle cx="6" cy="12" r="3"/><circle cx="18" cy="19" r="3"/><line x1="8.59" x2="15.42" y1="13.51" y2="17.49"/><line x1="15.41" x2="8.59" y1="6.51" y2="10.49"/>',
  database: '<ellipse cx="12" cy="5" rx="9" ry="3"/><path d="M3 5V19A9 3 0 0 0 21 19V5"/><path d="M3 12A9 3 0 0 0 21 12"/>',
  lock: '<rect width="18" height="11" x="3" y="11" rx="2" ry="2"/><path d="M7 11V7a5 5 0 0 1 10 0v4"/>',
  updown: '<path d="m7 15 5 5 5-5"/><path d="m7 9 5-5 5 5"/>',
  'arrow-up-right': '<path d="M7 7h10v10"/><path d="M7 17 17 7"/>',
  'arrow-right': '<path d="M5 12h14"/><path d="m12 5 7 7-7 7"/>',
  'arrow-left': '<path d="m12 19-7-7 7-7"/><path d="M19 12H5"/>',
  warn: '<path d="m21.73 18-8-14a2 2 0 0 0-3.48 0l-8 14A2 2 0 0 0 4 21h16a2 2 0 0 0 1.73-3"/><path d="M12 9v4"/><path d="M12 17h.01"/>',
  refresh: '<path d="M3 12a9 9 0 0 1 9-9 9.75 9.75 0 0 1 6.74 2.74L21 8"/><path d="M21 3v5h-5"/><path d="M21 12a9 9 0 0 1-9 9 9.75 9.75 0 0 1-6.74-2.74L3 16"/><path d="M8 16H3v5"/>',
  link: '<path d="M10 13a5 5 0 0 0 7.54.54l3-3a5 5 0 0 0-7.07-7.07l-1.72 1.71"/><path d="M14 11a5 5 0 0 0-7.54-.54l-3 3a5 5 0 0 0 7.07 7.07l1.71-1.71"/>',
  github: '<path d="M15 22v-4a4.8 4.8 0 0 0-1-3.5c3 0 6-2 6-5.5.08-1.25-.27-2.48-1-3.5.28-1.15.28-2.35 0-3.5 0 0-1 0-3 1.5-2.64-.5-5.36-.5-8 0C6 2 5 2 5 2c-.3 1.15-.3 2.35 0 3.5A5.403 5.403 0 0 0 4 9c0 3.5 3 5.5 6 5.5-.39.49-.68 1.05-.85 1.65-.17.6-.22 1.23-.15 1.85v4"/><path d="M9 18c-4.51 2-5-2-7-2"/>',
  dots: '<circle cx="12" cy="12" r="1"/><circle cx="19" cy="12" r="1"/><circle cx="5" cy="12" r="1"/>',
  cloud: '<path d="M17.5 19H9a7 7 0 1 1 6.71-9h1.79a4.5 4.5 0 1 1 0 9Z"/>',
  ban: '<circle cx="12" cy="12" r="10"/><path d="m4.9 4.9 14.2 14.2"/>',
  scroll: '<path d="M15 12h-5"/><path d="M15 8h-5"/><path d="M19 17V5a2 2 0 0 0-2-2H4"/><path d="M8 21h12a2 2 0 0 0 2-2v-1a1 1 0 0 0-1-1H11a1 1 0 0 0-1 1v1a2 2 0 1 1-4 0V5a2 2 0 1 0-4 0v2a1 1 0 0 0 1 1h3"/>',
});

// The agents, as their icons stand in the app: a glyph on its own color.
const SK_AGENTS = {
  claude: { name: 'Claude Agent', glyph: '✻', color: '#e07a5f' },
  codex: { name: 'Codex', glyph: '◎', color: '#dce0e5' },
  devin: { name: 'Devin', glyph: 'D', color: '#7fc8a9' },
  grok: { name: 'Grok Build', glyph: 'G', color: '#c8ccd4' },
  agy: { name: 'Antigravity', glyph: '✦', color: '#b477cf' },
  qoder: { name: 'Qoder', glyph: 'Q', color: '#61afef' },
};
const skGlyph = (kind, { size = 16, dim = false } = {}) => {
  const a = SK_AGENTS[kind];
  return `<span title="${a.name}" style="width:${size}px;height:${size}px;border-radius:4px;background:#3f4552;color:${a.color};display:inline-grid;place-items:center;font-size:${Math.round(size * 0.62)}px;flex:none;line-height:1;font-weight:600;${dim ? 'opacity:.35' : ''}">${a.glyph}</span>`;
};
const skGlyphs = (kinds, opts) => `<span class="row" style="gap:3px">${kinds.map((kind) => skGlyph(kind, opts)).join('')}</span>`;

// Small pieces, as settings_page draws them.
const skTag = (text, color = 'mu', icon = '') => `<span class="xs none row" style="gap:3px;padding:1px 6px;border-radius:4px;background:var(--hov);color:var(--${color});white-space:nowrap">${icon ? ic(icon, 'xs') : ''}${text}</span>`;
const skDd = (label, { icon = '', open = false, w } = {}) => `<span class="row" style="gap:6px;height:26px;padding:0 6px 0 8px;border-radius:6px;border:1px solid ${open ? 'var(--bf)' : 'var(--b)'};white-space:nowrap;font-size:13px;${w ? `width:${w}px;justify-content:space-between;` : ''}">${icon}${label}${ic('chev-down', 'xs mu')}</span>`;
const skBtn = (label, { icon = '', primary = false, ghost = false, sm = false, dim = false } = {}) => `<span class="btn ${sm ? 'sm' : ''} ${primary ? 'primary' : ''} ${ghost ? 'ghost' : ''}" style="${dim ? 'opacity:.5;' : ''}${ghost || primary ? '' : 'background:none;'}">${icon ? ic(icon, 'xs') : ''}${label}</span>`;
const skOpen = () => skBtn(`Open${ic('arrow-up-right', 'xs')}`);
const skSwitch = (on) => `<span style="width:34px;height:20px;border-radius:10px;flex:none;display:inline-block;position:relative;vertical-align:middle;background:${on ? '#74ade8' : 'transparent'};border:1px solid ${on ? '#74ade8' : 'var(--b)'}"><i style="position:absolute;top:3px;${on ? 'right:3px' : 'left:3px'};width:12px;height:12px;border-radius:50%;background:${on ? '#282c33' : '#6b717d'}"></i></span>`;
const skCheck = (on, dim = false) => `<span style="width:14px;height:14px;border-radius:3px;flex:none;display:inline-grid;place-items:center;${on ? 'background:var(--ac);color:#1b1f26' : 'border:1px solid var(--b)'};${dim ? 'opacity:.45' : ''}">${on ? ic('check', 'xs') : ''}</span>`;
const skPath = (text, color = 'ph') => `<span class="mono-font" style="font-size:11.5px;color:var(--${color})">${text}</span>`;
const skWarn = (text) => `<span class="sm warnc">${text}</span>`;

// A row: title (with tags), description and lines under it, then its controls.
const skRow = (title, desc, control = '', { after = '', pad = '14px 16px', dim = false, sub = false } = {}) => `<div class="row" style="padding:${pad};gap:20px;${dim ? 'opacity:.5;' : ''}"><div class="col grow" style="gap:3px;min-width:0"><span class="row g2" style="${sub ? 'font-size:13px' : ''}">${title}</span>${desc ? `<span class="sm mu" style="line-height:1.45">${desc}</span>` : ''}${after}</div>${control ? `<div class="none row g2">${control}</div>` : ''}</div>`;
const skCard = (rows, { style = '' } = {}) => `<div class="card" style="overflow:visible;${style}">${rows.map((row, index) => `<div style="${index ? 'border-top:1px solid var(--b)' : ''}">${row}</div>`).join('')}</div>`;
const skLead = (text, right = '') => `<div class="row" style="justify-content:space-between;gap:12px;min-height:20px"><span class="b6">${text}</span>${right}</div>`;
const skNote = (text) => `<span class="sm mu" style="line-height:1.45">${text}</span>`;

// agentZ's skills as rows of Settings › Skills (skills.rs): name, description, a warning line
// for each agent that keeps its own, the accounts menu, Delete and Open ↗.
const SK_SKILLS = {
  review: 'Review a diff for bugs and missing tests before merging. Use when asked to review changes or a pull request.',
  'release-notes': 'Write release notes from the pull requests merged since the last tag.',
  'frontend-design': 'Distinctive, intentional visual design when building new UI or reshaping an existing one.',
  'design-board': 'Run a design round: every part of a UI change as topics with mocked options to pick from.',
  'prune-tests': 'Prune tests that guard no behavior.',
  'find-skills': 'Helps users discover and install agent skills when they ask how to do something a skill might cover.',
  'deploy-proton': 'Deploy the storefront to proton with the release script.',
  'db-migrate': 'Write and check a database migration for the storefront schema.',
  deploy: 'Deploy this repo’s preview with the project’s script.',
  pdf: 'Read, fill and create PDF files.',
  'webapp-testing': 'Test a local web app with Playwright: screenshots, logs, clicks.',
  'skill-creator': 'Create new skills, improve existing ones and measure how they trigger.',
};
const skSkillRow = (name, { tags = '', warn = '', reach = 'Every account', controls, desc } = {}) => skRow(
  `<span>${name}</span>${tags}${warn ? `<span class="warnc" style="display:inline-flex">${ic('warn', 'xs')}</span>` : ''}`,
  desc === undefined ? SK_SKILLS[name] : desc,
  controls === undefined ? `${reach ? skDd(reach) : ''}<span class="ibtn">${ic('trash', 'sm')}</span>${skOpen()}` : controls,
  { after: warn ? skWarn(warn) : '' },
);

// The settings window: the sections list and t3code's header over a centered 720 px column.
const SK_NAV = [
  ['agentZ', [['General', 'settings'], ['Appearance', 'eye'], ['Notifications', 'bell'], ['Permissions', 'lock']]],
  ['Threads', [['Threads', 'chat'], ['Subthreads', 'users'], ['Thread titles', 'pencil'], ['Artifacts', 'file']]],
  ['Agents', [['Agents', 'sparkle'], ['Skills', 'book'], ['MCP Servers', 'hammer']]],
  ['Machines', [['Machines', 'server'], ['Sharing', 'share'], ['Storage', 'database']]],
  ['Projects', [['storefront', 'folder'], ['agentZ', 'folder']]],
];
function skNav(on, { extra = {} } = {}) {
  const groups = SK_NAV.map(([heading, rows]) => [heading, [...rows, ...(extra[heading] || [])]]);
  return `<div class="col" style="width:226px;flex:none;border-right:1px solid var(--b);background:var(--panel);height:100%">
    <div style="height:48px;border-bottom:1px solid var(--b);padding:8px 10px;flex:none"><div class="row g2" style="height:30px;border:1px solid var(--b);border-radius:6px;padding:0 8px;color:var(--ph);font-size:13px">${ic('search', 'sm')}Search settings…</div></div>
    <div class="col" style="padding:6px 8px;gap:2px;overflow:hidden">${groups.map(([heading, rows]) => `<div class="xs mu b5" style="padding:10px 10px 4px">${heading}</div>${rows.map(([label, icon]) => `<div class="row" style="gap:10px;height:30px;padding:0 10px;border-radius:8px;font-size:13.5px;${label === on ? 'background:var(--sel);color:var(--t)' : 'color:var(--mu)'}">${ic(icon, 'sm')}${label}</div>`).join('')}`).join('')}</div></div>`;
}
const skHeader = (crumbs, actions = '') => `<div class="row" style="height:48px;flex:none;border-bottom:1px solid var(--b);padding:0 14px 0 20px;gap:10px"><span class="row grow" style="gap:8px;font-size:14px;font-weight:500">${crumbs.map((crumb, index) => `${index ? ic('chev-right', 'xs mu') : ''}<span style="color:var(--${index === crumbs.length - 1 ? 't' : 'mu'})">${crumb}</span>`).join('')}</span>${actions}<span class="ibtn">${ic('x', 'sm')}</span></div>`;
const SK_MACHINE = (name = 'This Mac') => skDd(name, { icon: ic(name === 'Shared' ? 'layers' : name === 'This Mac' ? 'laptop' : 'server', 'sm mu') });
const SK_ADD = (label = 'Add Skill') => `<span class="row g1" style="font-size:13px;color:var(--mu)">${ic('plus', 'xs')}${label}${ic('chev-down', 'xs')}</span>`;
function skSheet(body, { nav = 'Skills', crumbs = ['Settings', 'Skills'], actions = `${SK_MACHINE()}${SK_ADD()}`, w = 1100, h = 640, extraNav, over = '', top = 28 } = {}) {
  return `<div class="m" style="width:${w}px;height:${h}px;display:flex;border:1px solid #1e2127;border-radius:10px">${skNav(nav, { extra: extraNav })}<div class="col grow" style="position:relative;min-width:0">${skHeader(crumbs, actions)}<div class="col" style="flex:1;min-height:0;overflow:hidden;align-items:center;padding:${top}px 24px 24px"><div class="col" style="width:720px;gap:16px">${body}</div></div>${over}</div></div>`;
}
// Just the page's column, for mocks that don't need the window.
const skPiece = (body, { w = 760, h } = {}) => `<div class="m" style="width:${w}px;${h ? `height:${h}px;` : ''}padding:22px 20px 24px"><div class="col" style="gap:16px">${body}</div></div>`;

// A menu at a spot: items are [label, {icon, hl, dis, danger, kb, check, sub}], 'hr' or {lbl}.
function skMenu(items, style, width = 230) {
  return `<div class="menu" style="${style};width:${width}px">${items.map((item) => {
    if (item === 'hr') return '<div class="hr"></div>';
    if (item.lbl) return `<div class="lbl">${item.lbl}</div>`;
    const [label, o = {}] = item;
    return `<div class="it ${o.hl ? 'hl' : ''} ${o.dis ? 'dis' : ''} ${o.danger ? 'danger' : ''}">${o.check !== undefined ? `<span style="width:14px;display:inline-grid;place-items:center">${o.check ? ic('check', 'xs') : ''}</span>` : o.icon ? ic(o.icon, 'sm') : ''}<span class="grow">${label}</span>${o.kb ? `<span class="kb">${o.kb}</span>` : ''}${o.sub ? ic('chev-right', 'xs mu') : ''}</div>`;
  }).join('')}</div>`;
}

// A dialog over a dimmed sheet.
const skDialog = (title, body, { buttons = '', w = 520, sub = '' } = {}) => `<div class="pop" style="position:relative;width:${w}px;padding:18px 20px 16px;display:flex;flex-direction:column;gap:14px"><div class="col" style="gap:4px"><span style="font-size:15px;font-weight:500">${title}</span>${sub ? `<span class="sm mu" style="line-height:1.45">${sub}</span>` : ''}</div>${body}${buttons ? `<div class="row g2" style="justify-content:flex-end">${buttons}</div>` : ''}</div>`;
const skOver = (dialog, { at = '' } = {}) => `<div class="modal-back"></div><div style="position:absolute;${at || 'inset:0;display:grid;place-items:center'};z-index:16">${dialog}</div>`;
const skField = (value, { placeholder = '', focus = false, mono = false } = {}) => `<span class="field ${focus ? 'focus' : ''}" style="height:30px;${mono ? 'font-family:\'IBM Plex Mono\',monospace;font-size:12px;' : ''}color:${value ? 'var(--t)' : 'var(--ph)'}">${value || placeholder}</span>`;
const skLabel = (text, field, hint = '') => `<div class="col" style="gap:5px"><span class="sm">${text}</span>${field}${hint ? `<span class="xs ph" style="line-height:1.4">${hint}</span>` : ''}</div>`;

// A file tree, one line per entry: [depth, name, {note, color, link}].
const skTree = (entries, { w = 520, title = '' } = {}) => `<div class="card" style="width:${w}px;padding:10px 12px;font-family:'IBM Plex Mono',monospace;font-size:12px;line-height:19px">${title ? `<div class="xs mu" style="font-family:'IBM Plex Sans';margin-bottom:6px">${title}</div>` : ''}${entries.map(([depth, name, o = {}]) => `<div class="row" style="padding-left:${depth * 16}px;gap:6px;white-space:nowrap"><span style="color:var(--${o.color || 't'})">${name}</span>${o.link ? `<span style="color:var(--ac)">→ ${o.link}</span>` : ''}${o.note ? `<span style="color:var(--ph);font-family:'IBM Plex Sans';font-size:11px">${o.note}</span>` : ''}</div>`).join('')}</div>`;

// A piece on its own, for a tree or table that needs no window.
const skFrame = (html, { w = 680 } = {}) => `<div class="m" style="width:${w}px;padding:16px 18px">${html}</div>`;

// A terminal pane, as terminal_view draws one.
const skTerm = (lines, { w = 640, h = 240, title = 'zsh · storefront', head = '' } = {}) => `<div class="m" style="width:${w}px;height:${h}px;display:flex;flex-direction:column;border:1px solid #1e2127;border-radius:8px"><div class="phead" style="background:var(--ed);color:var(--t)">${ic('terminal', 'sm mu')}<span>${title}</span><span class="grow"></span>${head}</div><div class="term" style="white-space:pre-wrap">${lines.join('\n')}</div></div>`;

// Boxes and arrows for the topics about how it behaves.
const skBox = (icon, name, sub, { accent = false, w = 180, extra = '' } = {}) => `<div class="col" style="width:${w}px;padding:10px 12px;gap:4px;border:1px solid ${accent ? 'var(--bf)' : 'var(--b)'};border-radius:8px;background:var(--panel);flex:none"><span class="row g2">${ic(icon, 'sm mu')}<span>${name}</span></span><span class="xs" style="color:var(--ph);line-height:1.45">${sub}</span>${extra}</div>`;
const skArrow = (label, { color = 'mu', dashed = false, w = 120, back = false } = {}) => `<div class="col" style="width:${w}px;align-items:center;gap:3px;flex:none"><span class="xs" style="color:var(--${color});text-align:center;line-height:1.3">${label}</span><span class="row" style="width:100%;color:var(--${color})">${back ? ic('arrow-left', 'xs') : ''}<i style="flex:1;border-top:1.5px ${dashed ? 'dashed' : 'solid'} currentColor"></i>${back ? '' : ic('arrow-right', 'xs')}</span></div>`;
const skFlow = (...parts) => `<div class="row" style="gap:10px;align-items:center">${parts.join('')}</div>`;
const skDiagram = (html, { w = 900, h = 240, caption = '' } = {}) => `<div class="m" style="width:${w}px;height:${h}px;padding:18px 20px;display:flex;flex-direction:column;gap:14px">${html}${caption ? `<span class="sm mu" style="margin-top:auto;line-height:1.45">${caption}</span>` : ''}</div>`;

// Today's Skills page on This Mac, as the `now` image shows it.
const skTodayRows = () => [
  skSkillRow('frontend-design', { warn: 'Claude Agent has its own skill named frontend-design, so it keeps that one.' }),
  skSkillRow('release-notes', { reach: '3 of 4' }),
  skSkillRow('review'),
];
