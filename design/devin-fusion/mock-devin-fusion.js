// Devin Fusion round: the picker as built (round 6 all B, round 7 1 D and 2 A, from the two
// copied mock files loaded first) given Devin's real models (devin-models.js). All names
// start with df.

const DF = MP7;
const DF_FONT = MP7_FONT;
const DF_MONO = "'IBM Plex Mono',ui-monospace,monospace";

// The rail as this Mac has it: Claude Agent, Antigravity and Devin's three accounts.
MP6_TARGETS.splice(0, MP6_TARGETS.length,
  { id: 'claude-1', glyph: 'claude', color: '#d97757', label: 'Claude Agent' },
  { id: 'agy', glyph: 'antigravity', color: '#6b9be2', label: 'Antigravity' },
  { id: 'devin', glyph: 'devin', tile: '#16a34a', label: 'Devin · Account 4' },
  { id: 'devin-2', glyph: 'devin', tile: '#8b5cf6', label: 'Devin · Account 5' },
  { id: 'devin-3', glyph: 'devin', tile: '#e5a50a', label: 'Devin · Account 6' });

// ---- Devin's ids --------------------------------------------------------------------------

const DF_EFFORT_WORDS = ['none', 'low', 'medium', 'high', 'xhigh', 'max'];
const DF_EFFORT_NAMES = { none: 'None', low: 'Low', medium: 'Medium', high: 'High', xhigh: 'XHigh', max: 'Max' };

// A plain id's family and the effort it starts on: claude-opus-5-5-medium → claude-opus-5-5, medium.
function dfSplitEffort(id) {
  const match = id.match(/^(.+)-(none|low|medium|high|xhigh|max)$/);
  return match ? { family: match[1], effort: match[2] } : { family: id, effort: null };
}

// A name without its effort words: "GPT-6.2 Sol High Thinking" → "GPT-6.2 Sol".
const dfStripEffortName = (name) => name.replace(/ (None|Low|Medium|High|XHigh|Max)( Thinking)?(?= Priority$|$)/, '');

const DF_FUSION = DEVIN_MODELS.filter(([id]) => id.startsWith('fusion-')).map(([id, name]) => {
  const [, lead, sidekick] = id.match(/^fusion-(.+)-sidekick-(.+)$/);
  const [, leadName, sidekickName] = name.match(/^Fusion \((.+) \+ (.+)\)$/);
  return { id, name, lead, leadName, sidekick, sidekickName };
});
const DF_PLAIN = DEVIN_MODELS.filter(([id]) => !id.startsWith('fusion-'));
const dfUnique = (list, key) => list.filter((item, index) => list.findIndex((other) => other[key] === item[key]) === index);
const DF_LEADS = dfUnique(DF_FUSION, 'lead').map((f) => ({ id: f.lead, ...dfSplitEffort(f.lead), name: dfStripEffortName(f.leadName), full: f.leadName }));
const DF_SIDEKICKS = dfUnique(DF_FUSION, 'sidekick').map((f) => ({ id: f.sidekick, name: f.sidekickName.replace(' High Thinking', ' High') }));
const dfPaired = (lead, sidekick) => DF_FUSION.some((f) => f.lead === lead && f.sidekick === sidekick);

// ---- Picker pieces ------------------------------------------------------------------------

const dfSvg = mp6Svg;
const DF_PATHS = {
  ...MP6_PATHS,
  noImage: '<path d="m2 2 20 20"/><path d="M10.4 4.5H19a2 2 0 0 1 2 2v8.6"/><path d="M21 21H5a2 2 0 0 1-2-2V5"/><path d="m3 16 5-5 4 4"/>',
  plus: '<path d="M5 12h14"/><path d="M12 5v14"/>',
  fusion: '<circle cx="9" cy="12" r="5"/><circle cx="16" cy="12" r="3.2"/>',
  disclosure: '<path d="m9 18 6-6-6-6"/>',
  open: '<path d="m6 9 6 6 6-6"/>',
};

// One model row, as mp6Row draws it, with what this round adds: a muted suffix after the
// name, a trailing chevron, an indent, a disclosure triangle and a count.
function dfRow(row, { selected = false, hover = false, search = false } = {}) {
  const s = DF;
  const bg = selected || hover ? MP6C.hover : 'transparent';
  const star = row.fav
    ? dfSvg(DF_PATHS.star, 12, MP6C.warn, { fill: MP6C.warn, width: 1.8 })
    : hover ? dfSvg(DF_PATHS.star, 12, MP6C.muted, { width: 1.8 }) : '<span style="width:12px;flex:none"></span>';
  const lead = row.disclosure
    ? dfSvg(row.disclosure === 'open' ? DF_PATHS.open : DF_PATHS.disclosure, 10, MP6C.muted)
    : '';
  const icon = row.indent ? `<span style="width:${16 + (row.disclosureSpace ? 18 : 0)}px;flex:none"></span>` : mp6Icon(row.target || 'devin', 16);
  const suffix = row.suffix ? `<span style="flex:0 1 auto;min-width:0;${mp7Trunc};color:${MP6C.muted};font-size:11px">${row.suffix}</span>` : '';
  const end = [
    row.count ? `<span style="flex:none;color:${MP6C.placeholder};font-size:11px">${row.count}</span>` : '',
    row.account && search ? `<span style="flex:none;color:${MP6C.muted};font-size:11px">${row.account}</span>` : '',
    row.noImage ? `<span title="No images" style="display:inline-flex">${dfSvg(DF_PATHS.noImage, 11, MP6C.placeholder)}</span>` : '',
    row.chevron ? dfSvg(DF_PATHS.chevronRight, 12, MP6C.muted) : star,
  ].join('');
  const nameColor = row.dim ? MP6C.placeholder : MP6C.text;
  return `<div style="height:${s.rowH}px;padding:0 ${s.rowPx}px;display:flex;align-items:center;gap:${row.indent ? 6 : s.rowGap}px;border-radius:${s.rowRadius}px;background:${bg};flex:none">
    ${lead}${icon}
    <span style="display:flex;align-items:center;gap:6px;min-width:0;flex:0 1 auto">
      <span style="${mp7Trunc};${row.suffix ? 'flex:none;' : ''}font-size:12px;font-weight:${row.current ? 500 : 400};color:${nameColor}">${mp6Name(row.name, row.hl)}</span>
      ${suffix}
      ${row.current ? mp6Check(12, 'accent') : ''}
    </span>
    <span style="flex:1"></span>${end}
  </div>`;
}

// A list of rows and headings ({ heading }); `selected` and `hover` are row indexes.
function dfList(items, { selected = -1, hover = -1, search = false } = {}) {
  let index = -1;
  return items.map((item) => {
    if (item.heading) return mp6Heading(DF, item.heading);
    if (item.html) return item.html;
    index += 1;
    return dfRow(item, { selected: index === selected, hover: index === hover, search });
  }).join('');
}

// The right column: Thinking's levels, a rule, then sections ({ heading, value, open },
// { switch }, { note }).
function dfRight({ title = 'Thinking', model = 'Claude Opus 5.5', efforts = ['Low', 'Medium', 'High', 'XHigh', 'Max'], effort = 'High', sections = [], width = DF.right, scrolled = false } = {}) {
  const s = DF;
  const levels = efforts.length
    ? efforts.map((level) => {
      const active = level === effort;
      return `<div style="height:${s.effortH}px;padding:0 ${s.rowPx}px;display:flex;align-items:center;justify-content:space-between;border-radius:${s.effortRadius}px;background:${active ? MP6C.selected : 'transparent'};flex:none">
        <span style="font-size:12px;color:${active ? MP6C.text : MP6C.muted};font-weight:${active ? 500 : 400}">${level}</span>
        ${active ? mp6Check(12, 'accent') : ''}
      </div>`;
    }).join('')
    : `<div style="height:${s.effortH}px;padding:0 ${s.rowPx}px;display:flex;align-items:center;color:${MP6C.muted};font-size:12px">No effort levels</div>`;
  const rest = sections.map((section) => {
    if (section.switch) return mp7SwitchRow(s, 'heading', section.switch);
    if (section.note) return `<div style="padding:2px ${s.rowPx}px;color:${MP6C.placeholder};font-size:10px;line-height:1.35">${section.note}</div>`;
    return mp7OptionRow(s, 'heading', section.heading, section.value, { open: section.open });
  }).join('');
  const body = scrolled
    ? `<div style="margin-top:-${scrolled}px;display:flex;flex-direction:column;gap:${s.listGap}px">${levels}<i style="height:1px;margin:5px 4px;background:${MP6C.line};flex:none"></i>${rest}</div>`
    : `${levels}<i style="height:1px;margin:5px 4px;background:${MP6C.line};flex:none"></i>${rest}`;
  return `<div style="width:${width}px;flex:none;display:flex;flex-direction:column;background:${MP6C.right};border-left:1px solid ${MP6C.line};position:relative">
    <div style="height:${s.header}px;padding:0 ${s.headerPx}px;display:flex;flex:none;background:${MP6C.right};position:relative;z-index:1">
      <div style="flex:1;min-width:0;display:flex;align-items:center;justify-content:space-between;gap:8px;border-bottom:1px solid ${MP6C.line}">
        <span style="color:${MP6C.muted};font-size:12px;flex:none">${efforts.length ? title : 'Effort'}</span>
        <span style="color:${MP6C.muted};font-size:11px;${mp7Trunc}">${model}</span>
      </div>
    </div>
    <div style="flex:1;min-height:0;overflow:hidden;padding:${s.listPad}px;display:flex;flex-direction:column;gap:${s.listGap}px">${body}</div>
  </div>`;
}

// The 496 × 316 card on Devin's first account.
function dfCard({ items = [], selected = -1, hover = -1, query = '', right = {}, tab = 'devin', search = false, scrollbar = null } = {}) {
  const s = DF;
  const bar = scrollbar
    ? `<i style="position:absolute;right:2px;top:${scrollbar.top}px;width:4px;height:${scrollbar.height}px;border-radius:4px;background:rgba(255,255,255,.18)"></i>`
    : '';
  return `<div style="position:relative;width:${s.w}px;height:${s.h}px;border-radius:${s.radius}px;background:${MP6C.card};box-shadow:${MP6C.shadow};display:flex;overflow:hidden;font-family:${DF_FONT};line-height:1.35;color:${MP6C.text};flex:none">
    ${mp6Rail(s, search ? null : tab)}
    <div style="flex:1;min-width:0;display:flex;flex-direction:column">
      ${mp6Search(s, query)}
      <div style="position:relative;flex:1;min-height:0;overflow:hidden;padding:${s.listPad}px;display:flex;flex-direction:column;gap:${s.listGap}px">${dfList(items, { selected, hover, search })}${bar}</div>
    </div>
    ${dfRight(right)}
  </div>`;
}

// A flyout card (round 7's: 216 px, 10 px descriptions at 1.35).
function dfFlyout({ title, items, w = 216, maxRows = 0 }) {
  const rows = items.map((item) => {
    if (item.heading) return `<div style="padding:6px 8px 2px;color:${MP6C.muted};font-size:10px">${item.heading}</div>`;
    const bg = item.chosen ? MP6C.selected : item.hover ? MP6C.hover : 'transparent';
    return `<div style="padding:5px 8px;display:flex;align-items:center;gap:8px;border-radius:7px;background:${bg}">
      <span style="flex:1;display:flex;flex-direction:column;gap:1px;min-width:0">
        <span style="font-size:12px;line-height:1.35;color:${item.dim ? MP6C.placeholder : MP6C.text};font-weight:${item.chosen ? 500 : 400};${mp7Trunc}">${item.name}${item.suffix ? `<span style="color:${MP6C.muted};font-size:11px"> ${item.suffix}</span>` : ''}</span>
        ${item.desc ? `<span style="font-size:10px;line-height:1.35;color:${MP6C.muted}">${item.desc}</span>` : ''}
      </span>
      ${item.chosen ? mp6Check(12, 'accent') : ''}
    </div>`;
  }).join('');
  return `<div style="width:${w}px;background:${MP6C.card};border-radius:10px;box-shadow:${MP6C.shadow};padding:5px;display:flex;flex-direction:column;gap:1px;font-family:${DF_FONT};color:${MP6C.text};flex:none;${maxRows ? `max-height:${maxRows}px;overflow:hidden` : ''}">
    ${title ? `<div style="padding:4px 8px 3px;color:${MP6C.muted};font-size:11px;line-height:1.35;font-weight:600">${title}</div>` : ''}
    ${rows}
  </div>`;
}

// A card with a flyout beside it, `top` px below the card's top, 14 px off its right edge
// (or `left` px from its left edge).
function dfWithFly(card, fly, { top = 0, left = DF.w + 8 } = {}) {
  return `<div style="position:relative;display:inline-block;flex:none">${card}<div style="position:absolute;top:${top}px;left:${left}px;z-index:2">${fly}</div></div>`;
}

// A stage of captioned mocks on the app's canvas.
const dfStage = (items, { w, h, gap = 28, note = '' }) => mp6Stage(items, { w, h, gap, note });

// ---- Rows for the Devin tab ---------------------------------------------------------------

// Devin's own order and names: today's list.
const dfTodayRows = (from, count, current) => DEVIN_MODELS.slice(from, from + count).map(([id, name, images]) => ({
  name, current: id === current, noImage: false, id,
}));

// ---- Composer chip --------------------------------------------------------------------------

// The composer's footer at a width, with the who-answers chip holding `label` (model in
// text color, the rest muted) and capped at `chipMax` px, as the chip shrinks with the footer.
function dfComposer({ w = 560, model, rest = '', extra = '', chipMax = 300, icon = 'devin', badge = '' }) {
  return `<div style="width:${w}px;border-radius:14px;background:#272b33;box-shadow:0 0 0 1px rgba(255,255,255,.08);padding:12px 12px 10px;font-family:${DF_FONT};flex:none">
  <div style="color:${MP6C.placeholder};font-size:14px;margin-bottom:12px">Ask Devin…</div>
  <div style="display:flex;align-items:center;gap:8px">
    <span style="max-width:${chipMax}px;min-width:0;height:28px;padding:0 8px;display:inline-flex;align-items:center;gap:6px;border-radius:8px;background:rgba(255,255,255,.1);border:1px solid ${MP6C.line};font-size:12px;color:${MP6C.text}">
      ${mp6Icon(icon, 12)}${badge}
      <span style="${mp7Trunc};min-width:0">${model}${rest ? `<span style="color:${MP6C.muted}">${rest}</span>` : ''}</span>${extra}
      ${dfSvg(DF_PATHS.chevronDown, 12, MP6C.muted)}
    </span>
    <span style="flex:1"></span>
    <span style="color:${MP6C.placeholder};font-size:11px">⌘⏎</span>
    <span style="width:28px;height:28px;border-radius:50%;background:${MP6C.text};display:inline-flex;align-items:center;justify-content:center">${dfSvg('<path d="M12 19V5"/><path d="m5 12 7-7 7 7"/>', 14, '#191b1f', { width: 2.4 })}</span>
  </div>
</div>`;
}

// ---- Code panels (agent control) ------------------------------------------------------------

const dfEscape = (text) => text.replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/>/g, '&gt;');
const dfTokens = (text) => Math.round(text.length / 4);
const dfKb = (text) => (text.length / 1024).toFixed(1);

// A JSON or text panel at 11 px mono, `w` × `h`, cut at the bottom with a fade when longer.
function dfCode(text, { w = 520, h = 420, title = '', footer = '' } = {}) {
  return `<div style="width:${w}px;height:${h}px;display:flex;flex-direction:column;border-radius:10px;background:#1e2127;box-shadow:0 0 0 1px rgba(255,255,255,.08);overflow:hidden;flex:none">
    ${title ? `<div style="height:28px;flex:none;padding:0 10px;display:flex;align-items:center;gap:8px;border-bottom:1px solid ${MP6C.line};font:500 11px ${DF_FONT};color:${MP6C.muted}">${title}</div>` : ''}
    <pre style="flex:1;min-height:0;margin:0;padding:8px 10px;overflow:hidden;font:11px/1.45 ${DF_MONO};color:#c8ccd4;white-space:pre-wrap;word-break:break-all;-webkit-mask-image:linear-gradient(#000 85%,transparent)">${dfEscape(text)}</pre>
    ${footer ? `<div style="height:26px;flex:none;padding:0 10px;display:flex;align-items:center;border-top:1px solid ${MP6C.line};font:11px ${DF_FONT};color:${MP6C.muted}">${footer}</div>` : ''}
  </div>`;
}
