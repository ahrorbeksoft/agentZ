// Thread panel 3: the panel as built today (blocks.rs, arrange.rs, thread_inspector/rows.rs)
// and the arranging list. Self-contained over board/mock.js; names start with p3.

ICONS.check = '<path d="M20 6 9 17l-5-5"/>';
ICONS.grip = '<circle cx="9" cy="12" r="1"/><circle cx="9" cy="5" r="1"/><circle cx="9" cy="19" r="1"/><circle cx="15" cy="12" r="1"/><circle cx="15" cy="5" r="1"/><circle cx="15" cy="19" r="1"/>';
ICONS.eye = '<path d="M2.06 12.35a1 1 0 0 1 0-.7 10.75 10.75 0 0 1 19.88 0 1 1 0 0 1 0 .7 10.75 10.75 0 0 1-19.88 0"/><circle cx="12" cy="12" r="3"/>';
ICONS['eye-off'] = '<path d="M10.73 5.08A10.43 10.43 0 0 1 12 5c7 0 10 7 10 7a13.16 13.16 0 0 1-1.67 2.68"/><path d="M6.61 6.61A13.53 13.53 0 0 0 2 12s3 7 10 7a9.74 9.74 0 0 0 5.39-1.61"/><path d="M14.12 14.12a3 3 0 1 1-4.24-4.24"/><path d="m2 2 20 20"/>';
ICONS.commit = '<circle cx="12" cy="12" r="3"/><line x1="12" x2="12" y1="3" y2="9"/><line x1="12" x2="12" y1="15" y2="21"/>';
ICONS['file-diff'] = '<path d="M15 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V7Z"/><path d="M9 10h6"/><path d="M12 7v6"/><path d="M9 17h6"/>';
ICONS.chat2 = '<path d="M7.9 20A9 9 0 1 0 4 16.1L2 22Z"/>';
ICONS.gauge = '<path d="m12 14 4-4"/><path d="M3.34 19a10 10 0 1 1 17.32 0"/>';
ICONS.cpu = '<rect width="16" height="16" x="4" y="4" rx="2"/><rect width="6" height="6" x="9" y="9" rx="1"/><path d="M15 2v2"/><path d="M15 20v2"/><path d="M2 15h2"/><path d="M2 9h2"/><path d="M20 15h2"/><path d="M20 9h2"/><path d="M9 2v2"/><path d="M9 20v2"/>';
ICONS.filter = '<polygon points="22 3 2 3 10 12.46 10 19 14 21 14 12.46 22 3"/>';
ICONS['to-bottom'] = '<path d="M12 4v12"/><path d="m6 10 6 6 6-6"/><path d="M5 20h14"/>';
ICONS['to-top'] = '<path d="M12 20V8"/><path d="m6 14 6-6 6 6"/><path d="M5 4h14"/>';
ICONS.subagent = '<circle cx="8" cy="8" r="3"/><circle cx="16" cy="16" r="3"/><path d="M8 11v2a3 3 0 0 0 3 3h2"/>';

const P3_HAIR = 'rgba(70,75,87,.65)';
const p3Zed = (size = 14) => `<span style="width:${size}px;height:${size}px;border-radius:3px;background:#0751cf;color:#fff;display:inline-grid;place-items:center;font:700 9px -apple-system,sans-serif;flex:none">Z</span>`;

// The blocks (blocks.rs PANEL_BLOCKS), their icon in the list, group, and whether they take the
// room left. Context isn't one any more: it moved to the composer's ring (b5d2c655).
const P3_BLOCKS = {
  machine: { label: 'Machine and folder', icon: 'laptop', group: 'ws' },
  open_in: { label: 'Open in editor', iconHtml: () => p3Zed(13), group: 'ws' },
  branch: { label: 'Branch', icon: 'branch', group: 'vc' },
  commit: { label: 'Commit', icon: 'commit', group: 'vc' },
  changes: { label: 'Changes', icon: 'file-diff', group: 'vc' },
  servers: { label: 'Servers', icon: 'globe' },
  lineage: { label: 'Lineage', icon: 'subagent', fills: true },
  chats: { label: 'Chats', icon: 'chat2', fills: true },
  usage: { label: 'Usage limits', icon: 'gauge', group: 'meters', meter: true },
  machine_load: { label: 'Machine load', icon: 'cpu', meter: true },
};
const P3_TOP = ['machine', 'open_in', 'branch', 'commit', 'changes', 'servers', 'lineage', 'chats'];
const P3_BOTTOM = ['usage', 'machine_load'];
const p3BlockIcon = (id, size = 'sm') => {
  const b = P3_BLOCKS[id];
  return `<span style="width:16px;display:inline-flex;justify-content:center;color:var(--ph);flex:none">${b.iconHtml ? b.iconHtml() : ic(b.icon, size)}</span>`;
};

// The panel's rows (rows.rs): 32 px, 13 px medium at 80%, a muted 16 px icon, 10 px padding.
const p3Row = (icon, label, end = '', { muted = false, iconHtml, hov = false } = {}) => `<div class="row" style="height:32px;gap:10px;padding:0 10px;border-radius:8px;font-size:13px;font-weight:500;color:rgba(220,224,229,${muted ? 0.6 : 0.8});${hov ? 'background:rgba(220,224,229,.08)' : ''}">${iconHtml || `<span style="width:16px;display:inline-flex;justify-content:center;color:var(--ph)">${ic(icon, 'sm')}</span>`}<span class="grow trunc">${label}</span>${end}</div>`;
const p3Chev = () => `<span style="color:var(--ph);display:inline-flex">${ic('chev-down', 'xs')}</span>`;
const p3Heading = (text) => `<div class="row" style="height:26px;padding:0 10px;font-size:11px;color:var(--ph)">${text}</div>`;
const p3Meter = (label, used, value, color = 'var(--ac)') => `<div class="row" style="height:28px;gap:12px;padding:0 10px;font-size:12px"><span style="color:var(--mu);width:52px;flex:none">${label}</span><span class="grow" style="height:4px;border-radius:2px;background:#3a3f4a;position:relative"><i style="position:absolute;left:0;top:0;bottom:0;width:${Math.max(used * 100, 2)}%;border-radius:2px;background:${color}"></i></span><span style="min-width:86px;text-align:right">${value}</span></div>`;
const p3Sub = (title, ago) => `<div class="row" style="height:32px;gap:10px;padding:0 10px;font-size:13px;color:rgba(220,224,229,.8)"><span style="width:16px;display:inline-flex;justify-content:center;color:var(--ph)">${ic('subagent', 'sm')}</span><span class="grow trunc">${title}</span><span class="xs" style="color:var(--ph)">${ago}</span></div>`;

// Each block's content, as the panel draws it for the demo thread.
const P3_DRAW = {
  machine: () => p3Row('laptop', 'This Mac', `<span style="color:var(--ph);display:inline-flex">${ic('folder', 'sm')}</span>`),
  open_in: () => p3Row('', 'Open in Zed', p3Chev(), { iconHtml: `<span style="width:16px;display:inline-flex;justify-content:center">${p3Zed()}</span>` }),
  branch: () => p3Row('branch', 'main', p3Chev()),
  commit: () => p3Row('commit', 'Commit', p3Chev()),
  changes: () => p3Row('file-diff', 'Changes <span style="color:var(--ph)">vs origin/main</span>', '<span class="okc sm">+266</span> <span class="delc sm">−5</span>'),
  servers: () => p3Heading('Servers') + p3Row('globe', ':3000 <span style="color:var(--ph)">npm run dev</span>', ''),
  lineage: () => p3Heading('Lineage · 3 running') + p3Heading('Running') + p3Sub('Subthread instructions for agents', '4m') + p3Sub('Keep steer answers visible', '4m') + p3Sub('Port Zed and GPUI fixes', '4m'),
  chats: () => p3Heading('Chats') + p3Sub('Why does the foot need a rule?', '12m'),
  usage: () => `<div class="row" style="height:28px;gap:6px;padding:0 10px;font-size:12px;color:var(--mu)">${glyph('claude', 'sm')}<span class="grow">Max</span></div>` + p3Meter('5-hour', 0.52, '48% left', 'var(--ok)') + p3Meter('Weekly', 0.29, '71% left', 'var(--ok)'),
  machine_load: () => p3Meter('CPU', 0.21, '21%') + p3Meter('Memory', 1, '8.00 GB / 8.00 GB', 'var(--warn)') + p3Meter('Disk', 0.86, '197 GB / 228 GB'),
};

// A block in its frame: its grip in the gutter on hover, the accent line where a drop lands.
const p3Frame = (id, { grip = false, faded = false, line = '' } = {}) => `<div style="position:relative;${faded ? 'opacity:.4' : ''}">${P3_DRAW[id]()}${grip ? `<span style="position:absolute;left:-10px;top:0;height:${P3_BLOCKS[id].meter ? 28 : 32}px;width:10px;display:grid;place-items:center;color:rgba(169,175,188,.7)">${ic('grip', 'xs')}</span>` : ''}${line ? `<i style="position:absolute;left:8px;right:8px;height:2px;border-radius:1px;background:var(--ac);${line === 'below' ? 'bottom:-1px' : 'top:-1px'}"></i>` : ''}</div>`;
// Neighbors of one group share a section (arrange.rs group_units).
function p3Sections(ids, opts) {
  const sections = [];
  for (const id of ids) {
    const g = P3_BLOCKS[id].group;
    const last = sections[sections.length - 1];
    if (last && g && last.group === g) last.ids.push(id); else sections.push({ group: g, ids: [id] });
  }
  return sections.map((s, i) => `<div style="padding:4px 10px;${i > 0 || opts.lineFirst ? `border-top:1px solid ${P3_HAIR}` : ''}">${s.ids.map((id) => p3Frame(id, (opts.frames || {})[id] || {})).join('')}</div>`).join('');
}

// The panel: Top's blocks, the ones that take the room left scrolling in what's left, then
// Bottom pinned at the foot under a line.
function p3Panel({ top = P3_TOP, bottom = P3_BOTTOM, hidden = [], frames = {}, w = 280, style = '' } = {}) {
  const shown = (ids) => ids.filter((id) => !hidden.includes(id));
  const t = shown(top), b = shown(bottom);
  const fillAt = t.findIndex((id) => P3_BLOCKS[id].fills);
  const before = fillAt < 0 ? t : t.slice(0, fillAt);
  const fills = fillAt < 0 ? [] : t.slice(fillAt).filter((id) => P3_BLOCKS[id].fills);
  const after = fillAt < 0 ? [] : t.slice(fillAt).filter((id) => !P3_BLOCKS[id].fills);
  const fillHtml = fills.length ? `<div class="grow" style="overflow:hidden;min-height:0;${before.length ? `border-top:1px solid ${P3_HAIR}` : ''}">${fills.map((id, i) => `<div style="padding:4px 10px;${i ? `border-top:1px solid ${P3_HAIR}` : ''}">${p3Frame(id, frames[id] || {})}</div>`).join('')}</div>` : '<div class="grow"></div>';
  return `<div class="col none" style="width:${w}px;height:100%;background:var(--panel);border-left:1px solid var(--b);${style}">
    <div class="none">${p3Sections(before, { frames })}</div>${fillHtml}
    ${after.length ? `<div class="none">${p3Sections(after, { frames, lineFirst: true })}</div>` : ''}
    ${b.length ? `<div class="none" style="border-top:1px solid var(--b)">${p3Sections(b, { frames })}</div>` : ''}</div>`;
}

// The thread beside the panel: its header and a muted stand-in for the conversation.
const p3Convo = () => `<div class="col grow" style="min-width:0;padding:18px 20px;gap:10px">
  <div style="align-self:flex-end;background:#3b4048;border-radius:10px;padding:7px 11px;font-size:13px">yeah, do that now</div>
  <div style="font-size:13px;color:var(--mu);line-height:20px">Ran 23 commands, started 3 subthreads, and performed 4 other actions</div>
  <div style="font-size:13px;line-height:20px">Setting up the temporary render test now (dev-dependencies plus a test module, all reverted afterwards).</div></div>`;
const p3Header = () => `<div class="row" style="height:36px;flex:none;padding:0 10px;gap:6px;border-bottom:1px solid var(--b);background:var(--title);font-size:13px">${mono('AZ', 'p')}<span class="mu">agentZ</span><span class="mu">/</span><span class="trunc">Redesign Threads, Composer and Usage</span>${ic('chev-down', 'xs mu')}<span class="grow"></span>${ibtn('sidebar', 'on')}</div>`;
// The thread and its panel, with something floating over them (a menu or popover).
const p3Scene = (panel, over = '', { w = 640, h = 660 } = {}) => frame(`<div class="col" style="height:100%">${p3Header()}<div class="row grow" style="min-height:0;align-items:stretch">${p3Convo()}${panel}</div>${over}</div>`, { w, h });

// Zed's ContextMenu (ui::ContextMenu): a header, entries 26 px, a separator.
const p3Menu = (inner, { left = 40, top = 120, w = 236, style = '' } = {}) => `<div class="menu" style="left:${left}px;top:${top}px;width:${w}px;${style}">${inner}</div>`;
const p3Lbl = (text, end = '') => `<div class="row lbl" style="gap:6px"><span class="grow">${text}</span>${end}</div>`;
const p3Sep = () => '<div class="hr"></div>';
const p3Entry = (label, { dis = false, icon = '', hl = false } = {}) => `<div class="it ${dis ? 'dis' : ''} ${hl ? 'hl' : ''}">${icon ? ic(icon, 'sm') : ''}${label}</div>`;
const p3Check = (on) => `<span style="width:14px;display:inline-flex;color:var(--t)">${on ? ic('check', 'sm') : ''}</span>`;
// Today's toggleable entry: the check at its start, then the name.
const p3Toggle = (id, on = true) => `<div class="it">${p3Check(on)}${P3_BLOCKS[id].label}</div>`;

// A row of the sortable list. kind: 'check' (Zed's toggle with a grip), 'switch' (Settings ›
// Models), 'eye'. state: hl (hovered), faded (the one being dragged), line ('above' | 'below').
const p3Switch = (on) => `<span style="width:26px;height:15px;border-radius:8px;flex:none;position:relative;background:${on ? 'var(--ac)' : '#4a4f5a'}"><i style="position:absolute;top:2px;${on ? 'right:2px' : 'left:2px'};width:11px;height:11px;border-radius:50%;background:#fff"></i></span>`;
function p3Item(id, { kind = 'check', shown = true, hl = false, faded = false, line = '', grip = 'hover', end = '' } = {}) {
  const gripHtml = `<span style="width:12px;display:inline-flex;justify-content:center;color:var(--ph);opacity:${grip === 'always' || hl ? 1 : 0}">${ic('grip', 'xs')}</span>`;
  const name = `<span class="grow trunc" style="color:${shown ? 'var(--t)' : 'var(--ph)'}">${P3_BLOCKS[id].label}</span>`;
  const icon = `<span style="opacity:${shown ? 1 : 0.5};display:inline-flex">${p3BlockIcon(id)}</span>`;
  let body;
  if (kind === 'switch') body = `${gripHtml}${icon}${name}${end}${p3Switch(shown)}`;
  else if (kind === 'eye') body = `${gripHtml}${icon}${name}${end}<span style="display:inline-flex;color:${shown ? 'var(--mu)' : 'var(--ph)'}">${ic(shown ? 'eye' : 'eye-off', 'sm')}</span>`;
  else body = `${gripHtml}${p3Check(shown)}${icon}${name}${end}`;
  const lineHtml = line ? `<i style="position:absolute;left:8px;right:8px;height:2px;border-radius:1px;background:var(--ac);${line === 'below' ? 'bottom:-1px' : 'top:-1px'}"></i>` : '';
  return `<div class="it ${hl ? 'hl' : ''}" style="position:relative;gap:6px;padding:0 6px;${faded ? 'opacity:.4' : ''}">${body}${lineHtml}</div>`;
}
const p3Items = (ids, opts = {}, per = {}) => ids.map((id) => p3Item(id, { ...opts, ...(per[id] || {}) })).join('');
// The row under the pointer while it's dragged: a raised row, as the panel's DraggedBlockView.
const p3Lifted = (id, { left = 50, top = 200, w = 220, kind = 'check' } = {}) => `<div style="position:absolute;z-index:30;left:${left}px;top:${top}px;width:${w}px;height:28px;display:flex;align-items:center;gap:6px;padding:0 6px;border-radius:6px;border:1px solid var(--b);background:#3b414d;box-shadow:0 8px 20px rgba(0,0,0,.45);font-size:13px;transform:rotate(-1deg)"><span style="color:var(--mu);display:inline-flex">${ic('grip', 'xs')}</span>${kind === 'check' ? p3Check(true) : ''}${p3BlockIcon(id)}<span class="grow">${P3_BLOCKS[id].label}</span></div>`;
// An empty part's slot.
const p3Slot = (text = 'Drag a block here') => `<div style="margin:2px 6px;height:26px;border:1px dashed var(--b);border-radius:5px;display:grid;place-items:center;font-size:11px;color:var(--ph)">${text}</div>`;
// A list closeup on its own, the menu at real size in a frame.
const p3Alone = (menu, { w = 300, h = 440, extra = '' } = {}) => frame(`${menu}${extra}`, { w, h, style: 'background:var(--ed)' });
