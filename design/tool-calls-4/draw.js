// Drawing a view (model.js) with the component picks: `ui` holds the picked option's helpers of
// each component topic (row, marks, card, fileView, terminal, readBody, empty). Rows open and
// close on a click when a mock is open full size.

Object.assign(ICONS, {
  image: '<rect width="18" height="18" x="3" y="3" rx="2"/><circle cx="9" cy="9" r="2"/><path d="m21 15-3.1-3.1a2 2 0 0 0-2.8 0L6 21"/>',
  plug: '<path d="M12 22v-5"/><path d="M9 8V2"/><path d="M15 8V2"/><path d="M18 8v5a4 4 0 0 1-4 4h-4a4 4 0 0 1-4-4V8Z"/>',
  book: '<path d="M4 19.5v-15A2.5 2.5 0 0 1 6.5 2H20v20H6.5a2.5 2.5 0 0 1 0-5H20"/>',
  hammer: '<path d="m15 12-8.4 8.4a2.1 2.1 0 1 1-3-3L12 9"/><path d="M17.6 15 22 10.6"/><path d="m20.9 11.7-1.3-1.3a1.8 1.8 0 0 1-.5-1.3V8.2l-2.5-2.5A5.6 5.6 0 0 0 12.6 4H9l.9.8A6.2 6.2 0 0 1 12 9.5V11l2 2h1.2c.5 0 1 .2 1.3.5l1.3 1.3"/>',
  pen: '<path d="M12 20h9"/><path d="M16.4 3.6a2.1 2.1 0 1 1 3 3L7 19l-4 1 1-4Z"/>',
  'x-circle': '<circle cx="12" cy="12" r="10"/><path d="m15 9-6 6"/><path d="m9 9 6 6"/>',
  slash: '<circle cx="12" cy="12" r="10"/><path d="m4.9 4.9 14.2 14.2"/>',
});

const MONO = "Lilex, 'IBM Plex Mono', 'SF Mono', Menlo, monospace";

// A small highlighter for the code the samples hold: Rust, TypeScript, Python, shell, JSON.
const KEYWORDS = new Set('fn let mut pub impl struct enum use mod match if else for in while return self Self crate super async await const import from export function type interface new def class with as try except raise not and or None True False echo cd then fi do done'.split(' '));
function hl(line) {
  const pattern = /(\/\/.*$|#(?![!\[]).*$)|('(?:[^'\\]|\\.)*'|"(?:[^"\\]|\\.)*"|`[^`]*`)|(\b\d+(?:\.\d+)?\b)|([A-Za-z_][\w]*)|(\s+)|([^\sA-Za-z_\d'"`]+)/g;
  let html = '';
  let match;
  while ((match = pattern.exec(line))) {
    const [all, comment, string, number, word, space] = match;
    const rest = line.slice(pattern.lastIndex);
    if (comment) html += `<span class="c-com">${esc(comment)}</span>`;
    else if (string) html += `<span class="c-str">${esc(string)}</span>`;
    else if (number) html += `<span class="c-num">${esc(number)}</span>`;
    else if (word) html += KEYWORDS.has(word) ? `<span class="c-kw">${word}</span>` : /^\s*\(/.test(rest) ? `<span class="c-fn">${word}</span>` : /^[A-Z]/.test(word) ? `<span class="c-ty">${word}</span>` : esc(word);
    else if (space) html += space;
    else html += `<span class="c-pun">${esc(all)}</span>`;
  }
  return html;
}
const code = (line, lang) => (lang === 'txt' || lang === 'md' ? esc(line) : hl(line));

// An edit's diff, as tool-calls-2 picked: a header per file with Open, the new file's numbers.
function diffView(files) {
  return files.map((file) => `<div class="dv">
    <div class="dv-head">${ic('file', 'xs')}<span class="mono-t trunc">${esc(file.path)}</span><span class="stat"><b class="ok">+${file.added}</b> <b class="del">−${file.removed}</b></span><span class="grow"></span><span class="open-link">Open ${ic('external', 'xs')}</span></div>
    ${file.hunks.slice(0, 3).map((hunk) => `<div class="dv-hunk">${hunk.slice(0, 18).map(([kind, text, , newNo]) => `<div class="dl ${kind === '+' ? 'add' : kind === '-' ? 'rem' : ''}"><span class="ln">${newNo ?? ''}</span><span class="sg">${kind === ' ' ? '' : kind === '-' ? '−' : '+'}</span><span class="tx">${code(text, file.lang) || ' '}</span></div>`).join('')}</div>`).join('<div class="dv-gap">⋯</div>')}
  </div>`).join('');
}
// Plain output as printed (tool text, MCP answers).
const printed = (lines) => `<div class="printed">${lines.slice(0, 40).map((line) => esc(line) || ' ').join('\n')}${lines.length > 40 ? `\n<span class="dim">… ${lines.length - 40} more lines</span>` : ''}</div>`;
const linksBlock = (links) => (links.length ? `<div class="links">${links.map((link) => `<span class="lk">${ic('external', 'xs')}<span class="trunc">${esc(shortPath(link.uri))}</span></span>`).join('')}</div>` : '');
const imageBlock = (body) => `<div class="img-ph" style="aspect-ratio:${body.size ? `${body.size[0]}/${body.size[1]}` : '16/10'}"><span>${ic('image', 'sm')}${esc(body.path.split('/').pop())}${body.size ? ` · ${body.size[0]} × ${body.size[1]}` : ''}</span></div>`;

// What an opened call shows, by the picks; null when it has nothing to open to.
function bodyOf(ui, v) {
  let body = v.body;
  if (v.kind === 'read') body = ui.readBody(v);
  const empty = (body?.type === 'terminal' && v.noOutput && !body.script) || (!body && (v.nothingSent || v.kind === 'command'));
  if (empty) {
    const outcome = ui.empty(v);
    return { html: outcome.html || '', mark: outcome.mark, detail: outcome.detail };
  }
  if (!body) return { html: '' };
  let html = '';
  if (body.type === 'file') html = ui.fileView(body);
  else if (body.type === 'terminal') html = ui.terminal(body);
  else if (body.type === 'diff') html = diffView(body.files);
  else if (body.type === 'image') html = imageBlock(body);
  else if (body.type === 'text') html = printed(body.lines);
  return { html: html + linksBlock(v.links) };
}

// One call: its row, and what it opens to.
function drawCall(ui, v, { open = false } = {}) {
  const body = bodyOf(ui, v);
  const shown = { ...v, marks: [...v.marks, ...(body.mark ? [body.mark] : [])], detail: [v.place, v.detail, body.detail, v.more, v.reads ? `read ${v.reads}×` : ''].filter(Boolean).join(' · ') };
  const openable = !!body.html;
  const row = ui.row(shown, { open: open && openable, openable, marks: ui.marks(shown.marks) });
  const failed = v.marks.some((mark) => mark.type === 'exit-bad' || mark.type === 'failed');
  return `<div class="tc ${open && openable ? 'open' : ''}" ${openable ? 'onclick="if(!event.target.closest(\'.tc-body\'))this.classList.toggle(\'open\')"' : ''}>${ui.card(row, openable ? body.html : '', { failed, kind: v.kind })}</div>`;
}

// A column of calls under the agent's name.
const agentHead = (agent, extra = '') => `<div class="ah"><span class="glyph ${agent}"></span>${AGENT_NAMES[agent]}${extra}</div>`;
const thread = (html, w = 560) => `<div class="thread" style="width:${w}px">${html}</div>`;
