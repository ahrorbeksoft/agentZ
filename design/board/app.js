// The board: one topic at a time, picks and comments saved to the server as they change.
// Each round is a folder in the project's design/ directory whose page sets data-area and
// data-title on <body>. Served by the design-board tool (see its SKILL.md).
//
// Looks like T3 Code and follows the user's T3 theme (theme.js). Works with every round's
// index.html, old or new: it builds its own page and ignores the old skeleton.
//
// Routes: #<topic>  ·  #<topic>/<key> full-size live mock  ·  #<topic>/now Today  ·  #summary

// Everything lives in this function's scope: rounds' own scripts (mock.js, topics) declare globals
// like ICONS, ic or row, and a second top-level declaration of a name is a SyntaxError.
(() => {
const AREA = document.body.dataset.area;
const TITLE = document.body.dataset.title || AREA;
const DIR = document.body.dataset.dir || 'design';
const PROJECT = document.body.dataset.project || document.querySelector('.top h1 a')?.textContent?.trim() || '';
const API = `/api/${AREA}/choices`;
// The Summary page's address, unless a topic already uses it.
const SUMMARY = TOPICS.some((t) => t.id === 'summary') ? 'all-picks' : 'summary';

let state = { topics: {} };
let saveTimer = null;
let onlyUndecided = readPref('undecided') === '1';
let flipKey = null;

const $ = (selector, root = document) => root.querySelector(selector);
const $$ = (selector, root = document) => [...root.querySelectorAll(selector)];
const esc = (text) => String(text ?? '').replace(/[&<>"]/g, (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;' })[c]);
const strip = (html) => String(html ?? '').replace(/<[^>]+>/g, '').replace(/&lt;/g, '<').replace(/&gt;/g, '>').replace(/&quot;/g, '"').replace(/&amp;/g, '&').replace(/\s+/g, ' ').trim();

function readPref(name) {
  try { return localStorage.getItem(`design-board:${name}`); } catch { return null; }
}
function writePref(name, value) {
  try { localStorage.setItem(`design-board:${name}`, value); } catch { /* private window: fine */ }
}

// lucide icons
const ICONS = {
  check: '<path d="M20 6 9 17l-5-5"/>',
  plus: '<path d="M5 12h14"/><path d="M12 5v14"/>',
  x: '<path d="M18 6 6 18"/><path d="m6 6 12 12"/>',
  message: '<path d="M21 15a2 2 0 0 1-2 2H7l-4 4V5a2 2 0 0 1 2-2h14a2 2 0 0 1 2 2z"/>',
  maximize: '<path d="M15 3h6v6"/><path d="M9 21H3v-6"/><path d="m21 3-7 7"/><path d="m3 21 7-7"/>',
  list: '<path d="M3 12h.01M3 18h.01M3 6h.01M8 12h13M8 18h13M8 6h13"/>',
  filter: '<path d="M22 3H2l8 9.46V19l4 2v-8.54L22 3z"/>',
  search: '<circle cx="11" cy="11" r="8"/><path d="m21 21-4.3-4.3"/>',
  left: '<path d="m15 18-6-6 6-6"/>', right: '<path d="m9 18 6-6-6-6"/>',
  sparkle: '<path d="M12 3v3M12 18v3M3 12h3M18 12h3M5.6 5.6l2.1 2.1M16.3 16.3l2.1 2.1M5.6 18.4l2.1-2.1M16.3 7.7l2.1-2.1"/>',
  globe: '<circle cx="12" cy="12" r="10"/><path d="M12 2a14.5 14.5 0 0 0 0 20 14.5 14.5 0 0 0 0-20"/><path d="M2 12h20"/>',
  image: '<rect width="18" height="18" x="3" y="3" rx="2"/><circle cx="9" cy="9" r="2"/><path d="m21 15-3.1-3.1a2 2 0 0 0-2.8 0L6 21"/>',
  ban: '<circle cx="12" cy="12" r="10"/><path d="m4.9 4.9 14.2 14.2"/>',
  done: '<circle cx="12" cy="12" r="10"/><path d="m9 12 2 2 4-4"/>',
};
const ic = (name, cls = '') => `<svg class="i ${cls}" viewBox="0 0 24 24">${ICONS[name] || ''}</svg>`;

// ---------- state ----------
const topicState = (id) => {
  const s = (state.topics[id] ??= { pick: null, picks: [], none: false, comments: {}, note: '' });
  s.also ??= [];
  s.picks ??= [];
  s.comments ??= {};
  return s;
};
const isMulti = (topic) => topic.type === 'multi';
const isPicked = (topic, s, key) => (isMulti(topic) ? s.picks.includes(key) : s.pick === key);
const isAlso = (topic, s, key) => !isMulti(topic) && !!s.pick && s.pick !== key && s.also.includes(key);

function isDecided(topic) {
  const s = state.topics[topic.id];
  if (!s) return false;
  return s.none || (isMulti(topic) ? (s.picks || []).length > 0 || s.decided : !!s.pick);
}
function hasComments(topic) {
  const s = state.topics[topic.id];
  return !!s && (Object.values(s.comments || {}).some((c) => c.trim()) || (s.note || '').trim());
}
function pickLabel(topic) {
  const s = state.topics[topic.id];
  if (!s) return '';
  if (s.none) return '—';
  if (isMulti(topic)) return (s.picks || []).length ? s.picks.slice().sort().join('') : s.decided ? '∅' : '';
  return s.pick ? [s.pick, ...(s.also || []).filter((key) => key !== s.pick).sort()].join('+') : '';
}

async function load() {
  try {
    const response = await fetch(API, { cache: 'no-store' });
    const saved = await response.json();
    if (saved && saved.topics) state = saved;
  } catch {
    setSaved('Offline', true);
  }
}

function setSaved(text, error = false) {
  const el = $('#saved');
  if (!el) return;
  el.innerHTML = error ? esc(text) : `${text === 'Saved' ? ic('check', 'xs') : ''}${esc(text)}`;
  el.classList.toggle('err', error);
  el.title = error ? 'Not saved: is design-board serve running?' : '';
}

function save() {
  clearTimeout(saveTimer);
  setSaved('Saving…');
  saveTimer = setTimeout(async () => {
    state.updated = new Date().toISOString();
    try {
      const decisions = decisionsMarkdown(TOPICS, state, { title: TITLE, area: AREA, dir: DIR });
      const response = await fetch(API, { method: 'PUT', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify({ state, decisions }) });
      if (!response.ok) throw new Error(response.statusText);
      setSaved('Saved');
    } catch {
      setSaved('Not saved', true);
    }
  }, 350);
}

// One circle per option. Nothing picked yet: click picks. Something picked: click another option
// to take parts of it too (Also), click the pick to clear it. Keys 1–9 set the pick, ⇧1–9 Also.
function clickCircle(topic, key) {
  const s = topicState(topic.id);
  if (isMulti(topic)) {
    s.picks = s.picks.includes(key) ? s.picks.filter((k) => k !== key) : [...s.picks, key];
  } else if (s.pick === key) {
    s.pick = s.also.shift() || null;
  } else if (!s.pick) {
    s.pick = key;
    s.also = s.also.filter((k) => k !== key);
  } else {
    s.also = s.also.includes(key) ? s.also.filter((k) => k !== key) : [...s.also, key];
  }
  if (s.pick || s.picks.length) s.none = false;
  changed(topic);
}
function setPick(topic, key) {
  const s = topicState(topic.id);
  if (isMulti(topic)) return clickCircle(topic, key);
  s.pick = s.pick === key ? null : key;
  s.also = s.also.filter((k) => k !== key);
  if (s.pick) s.none = false;
  changed(topic);
}
function setAlso(topic, key) {
  const s = topicState(topic.id);
  if (isMulti(topic) || s.pick === key) return;
  if (!s.pick) return setPick(topic, key);
  s.also = s.also.includes(key) ? s.also.filter((k) => k !== key) : [...s.also, key];
  s.none = false;
  changed(topic);
}
function changed(topic) {
  save();
  refreshPicks(topic);
}

// ---------- the page skeleton ----------
const initials = (name) => (name || TITLE || '?').split(/[\s._-]+/).filter(Boolean).slice(0, 2).map((w) => w[0]).join('').toUpperCase();

function buildShell() {
  $$('body > .top, body > nav.nav, body > main.page, body > .lightbox').forEach((el) => el.remove());
  const app = document.createElement('div');
  app.id = 'app';
  const intro = strip(window.ROUND_INTRO || '');
  app.innerHTML = `<aside class="side">
      <a class="side-head" href="/" title="${esc(intro)}"><span class="mono">${esc(initials(PROJECT))}</span><span class="side-title"><b>${esc(TITLE)}</b><span>${esc(PROJECT || 'design board')}</span></span></a>
      <nav class="side-list" id="nav"></nav>
      <div class="side-foot"><a class="nr" href="#${SUMMARY}" id="nav-sum">${ic('list', 'sm')}<span class="t">Summary</span></a></div>
    </aside>
    <div class="main"><header class="bar" id="bar"></header><main class="page" id="page"></main></div>`;
  document.body.prepend(app);
  const palette = document.createElement('div');
  palette.className = 'palette';
  palette.id = 'palette';
  palette.innerHTML = `<div class="box"><div class="q">${ic('search', 'sm')}<input id="pq" placeholder="Jump to a topic" autocomplete="off"></div><div class="list" id="plist"></div></div>`;
  document.body.append(palette);
  if (!document.querySelector('script[src$="board/theme.js"]')) {
    const script = document.createElement('script');
    script.src = '../board/theme.js';
    document.head.append(script);
  }
}

function renderBar(topic, label) {
  const decided = TOPICS.filter(isDecided).length;
  const crumbs = topic ? `<span>${esc(topic.section)}</span><i>/</i><b>${esc(topic.title)}</b>` : `<b>${esc(label || '')}</b>`;
  $('#bar').innerHTML = `<div class="crumbs">${crumbs}</div><span class="grow"></span>
    <div class="progress"><div class="pbar"><i style="width:${(100 * decided) / TOPICS.length}%"></i></div><span>${decided} of ${TOPICS.length}</span></div>
    <span class="saved" id="saved"></span>
    <button class="ib ${onlyUndecided ? 'on' : ''}" id="undecided" title="Only undecided topics">${ic('filter', 'sm')}</button>
    <button class="ib" id="kopen" title="Jump to a topic">${ic('search', 'sm')}<span class="kbd">⌘K</span></button>`;
  $('#undecided').onclick = () => { onlyUndecided = !onlyUndecided; writePref('undecided', onlyUndecided ? '1' : '0'); route(); };
  $('#kopen').onclick = openPalette;
}

function navRow(topic, current) {
  const label = pickLabel(topic);
  return `<a href="#${topic.id}" class="nr ${topic.id === current ? 'on' : ''}"><span class="dot ${isDecided(topic) ? 'ok' : 'open'}"></span><span class="t">${esc(topic.title)}</span>${hasComments(topic) ? '<span class="c" title="Has comments"></span>' : ''}<span class="k">${esc(label)}</span></a>`;
}

function renderNav(current) {
  let html = '';
  let section = null;
  for (const topic of TOPICS) {
    if (onlyUndecided && isDecided(topic) && topic.id !== current) continue;
    if (topic.section !== section) {
      section = topic.section;
      html += `<div class="side-sec">${esc(section)}</div>`;
    }
    html += navRow(topic, current);
  }
  if (!html) html = '<div class="side-sec">Everything is decided</div>';
  $('#nav').innerHTML = html;
  $('#nav-sum').classList.toggle('on', current === SUMMARY);
}

// ---------- mocks ----------
// Each mock renders in its own iframe, so board styles and mock styles never meet: a mock can use
// any class or tag selector, :root tokens, @font-face, position: fixed. board.css styles the board;
// every other stylesheet on the page (mock.css, a round's own <link>/<style>) styles the mocks only.
const MOCK_STYLES = [...document.querySelectorAll('link[rel="stylesheet"], style')]
  .filter((el) => !(el.tagName === 'LINK' && /(^|\/)board\.css$/.test(el.getAttribute('href'))))
  .map((el) => {
    el.disabled = true;
    return el.tagName === 'LINK' ? `<link rel="stylesheet" href="${esc(el.href)}">` : el.outerHTML;
  })
  .join('');

// Mocks keep their real size and are scaled to fit their box: scaleFor(w, h) gives the scale.
function mountMock(box, html, scaleFor, css = '', { live = false } = {}) {
  const frame = document.createElement('iframe');
  frame.tabIndex = live ? 0 : -1;
  frame.style.pointerEvents = live ? 'auto' : 'none';
  frame.srcdoc = `<!doctype html><html><head><meta charset="utf-8"><base href="${esc(location.href)}">`
    + `<style>*,*::before,*::after{box-sizing:border-box}</style>${MOCK_STYLES}${css ? `<style>${css}</style>` : ''}`
    + '<style>html,body{margin:0;background:transparent}body{display:flex;align-items:flex-start;width:max-content}body>*{flex:none}</style>'
    + `</head><body>${html}</body></html>`;
  box.replaceChildren(frame);
  box.fit = () => {
    const w = Number(frame.dataset.w), h = Number(frame.dataset.h);
    if (!w || !h) return;
    const scale = scaleFor(w, h);
    Object.assign(frame.style, { width: `${w}px`, height: `${h}px`, transform: `scale(${scale})` });
    Object.assign(box.style, { width: `${w * scale}px`, height: `${h * scale}px` });
  };
  const measure = () => {
    const body = frame.contentDocument?.body;
    if (!body) return;
    frame.dataset.w = Math.ceil(Math.max(body.offsetWidth, body.scrollWidth));
    frame.dataset.h = Math.ceil(Math.max(body.offsetHeight, body.scrollHeight));
    box.fit();
  };
  frame.addEventListener('load', () => {
    measure();
    frame.contentDocument?.fonts?.ready.then(measure);
    // Keys typed inside a live mock still drive the board (Esc, 1–9, Space), unless it's a field.
    frame.contentDocument?.addEventListener('keydown', (event) => {
      if (event.target.closest?.('input, textarea, select, [contenteditable]')) return;
      onKey(event);
    });
    frame.contentDocument?.addEventListener('keyup', onKeyUp);
  });
}
function fitMocks() {
  $$('.mock-box').forEach((box) => box.fit?.());
}

// ---------- topic page ----------
function pickCircle(topic, key) {
  const s = topicState(topic.id);
  const picked = isPicked(topic, s, key);
  const also = isAlso(topic, s, key);
  const title = isMulti(topic) ? (picked ? 'Wanted · click to drop' : 'Want this')
    : picked ? 'Picked · click to clear' : also ? 'Also · click to drop' : s.pick ? 'Also take parts of this' : 'Pick';
  return `<button class="pk ${picked ? 'on' : ''} ${also ? 'also' : ''}" data-pick="${esc(key)}" title="${title}">${picked ? ic('check', 'sm') : also ? ic('plus', 'xs') : ''}</button>`;
}

function commentBox(name, value, placeholder) {
  return `<label class="cm ${value && value.includes('\n') ? 'tall' : ''}">${ic('message', 'sm')}<textarea rows="1" data-cm="${esc(name)}" placeholder="${esc(placeholder)}">${esc(value || '')}</textarea></label>`;
}

function optionCard(topic, option) {
  const s = topicState(topic.id);
  const rec = topic.rec && topic.rec.includes(option.key);
  const details = [option.desc ? `<p>${option.desc}</p>` : '',
    option.good || option.cost ? `<div class="pc">${option.good ? `<span>+</span><span>${option.good}</span>` : ''}${option.cost ? `<span>−</span><span>${option.cost}</span>` : ''}</div>` : '',
    option.from ? `<div class="from">from ${esc(option.from)}</div>` : ''].join('');
  return `<div class="oc ${isPicked(topic, s, option.key) ? 'picked' : ''} ${isAlso(topic, s, option.key) ? 'also' : ''}" data-key="${esc(option.key)}">
    <a class="mk" href="#${topic.id}/${esc(option.key)}" title="Open live, full size"><div class="mock-box"></div><span class="x">${ic('maximize', 'sm')}</span></a>
    <div class="oh"><span class="key">${esc(option.key)}</span><span class="name">${esc(option.name)}</span>${rec ? '<span class="chip ac">Rec</span>' : ''}<span class="grow"></span>${pickCircle(topic, option.key)}
      ${details ? `<div class="det">${details}</div>` : ''}</div>
    <div class="oc-c">${commentBox(option.key, s.comments[option.key], 'Comment')}</div>
  </div>`;
}

function todayChip(topic) {
  const label = strip(topic.now) || 'Today';
  const thumb = topic.nowUrl ? `<span class="ph">${ic('globe', 'sm')}</span>` : topic.nowImg ? `<img src="${esc(topic.nowImg)}" alt="">` : '';
  const issues = (topic.issues || []).map((i) => `\n· ${strip(i)}`).join('');
  return `<a class="today-chip ${thumb ? '' : 'noimg'}" href="#${topic.id}/now" title="${esc(label + issues)}">${thumb}<span class="grow" style="white-space:nowrap;overflow:hidden;text-overflow:ellipsis"><b style="color:var(--text);font-weight:500">Today</b> · ${esc(label)}</span></a>`;
}

function renderTopic(topic) {
  const s = topicState(topic.id);
  const index = TOPICS.indexOf(topic);
  const prev = TOPICS[index - 1];
  const next = TOPICS[index + 1];
  const hint = readPref('hint') === 'seen' ? '' : `<div class="hint" id="hint">${ic('sparkle', 'sm')}<span class="grow">${isMulti(topic) ? 'Want as many as you like' : 'Pick one per topic'} · click a mock to use it full size · it saves as you go</span><button class="btn" id="hint-ok">Got it</button></div>`;
  const chips = [topic.component ? '<span class="chip" title="Every screen after this is drawn with your pick">Component</span>' : '', isMulti(topic) ? '<span class="chip">Pick any</span>' : ''].join('');
  return `<div class="inner">${hint}
    <div class="head"><div class="head-text"><div class="eyebrow">${esc(topic.section)} · ${index + 1} of ${TOPICS.length}${chips}</div><h1>${esc(topic.title)}</h1>${topic.ask ? `<div class="ask">${topic.ask}</div>` : ''}</div>${todayChip(topic)}</div>
    <div class="drawn" id="drawn"></div>
    <div class="grid ${topic.size || 'wide'}">${topic.options.map((option) => optionCard(topic, option)).join('')}</div>
    <div class="foot">${commentBox('note', s.note, `Note on ${topic.title.toLowerCase()}: a mix, something missing, another idea…`)}
      <button class="toggle ${s.none ? 'on' : ''}" id="none" title="Keep it as it is, or do what the note says">${ic('ban', 'sm')}None of these</button>
      ${isMulti(topic) ? `<button class="toggle ${s.decided ? 'on' : ''}" id="decided">${ic('done', 'sm')}Done</button>` : ''}</div>
    <div class="pager">${prev ? `<a href="#${prev.id}">${ic('left', 'sm')}${esc(prev.title)}</a>` : '<span></span>'}${next ? `<a href="#${next.id}">${esc(next.title)}${ic('right', 'sm')}</a>` : `<a href="#${SUMMARY}">Summary${ic('right', 'sm')}</a>`}</div>
  </div>`;
}

function autosize(textarea) {
  textarea.style.height = 'auto';
  textarea.style.height = `${Math.max(30, textarea.scrollHeight)}px`;
  textarea.closest('.cm')?.classList.toggle('tall', textarea.scrollHeight > 34);
}

function bindComments(topic, root = document) {
  const s = topicState(topic.id);
  $$('textarea[data-cm]', root).forEach((textarea) => {
    autosize(textarea);
    textarea.addEventListener('input', () => {
      const name = textarea.dataset.cm;
      if (name === 'note') s.note = textarea.value;
      else s.comments[name] = textarea.value;
      // Keep the other copy (card ↔ full-size page) in step.
      $$(`textarea[data-cm="${CSS.escape(name)}"]`).forEach((other) => { if (other !== textarea) other.value = textarea.value; });
      autosize(textarea);
      save();
      renderNav(topic.id);
    });
  });
}

function bindTopic(topic) {
  const s = topicState(topic.id);
  const used = [];
  $$('.oc').forEach((card) => {
    const option = topic.options.find((o) => o.key === card.dataset.key);
    const mock = renderMock(TOPICS, state, topic, option);
    used.push(...mock.used);
    const fit = $('.mk', card);
    mountMock($('.mock-box', card), mock.html, (w) => Math.min(1, fit.clientWidth / w), mock.css);
  });
  renderDrawn(topic, used);
  $$('[data-pick]').forEach((button) => button.addEventListener('click', (event) => {
    event.preventDefault();
    if (event.shiftKey) setAlso(topic, button.dataset.pick);
    else clickCircle(topic, button.dataset.pick);
  }));
  bindComments(topic);
  $('#none').addEventListener('click', () => {
    s.none = !s.none;
    if (s.none) { s.pick = null; s.picks = []; s.also = []; }
    save();
    route();
  });
  $('#decided')?.addEventListener('click', () => {
    s.decided = !s.decided;
    save();
    route();
  });
  $('#hint-ok')?.addEventListener('click', () => { writePref('hint', 'seen'); $('#hint').remove(); });
}

function refreshPicks(topic) {
  const s = topicState(topic.id);
  $$('.oc').forEach((card) => {
    const key = card.dataset.key;
    card.classList.toggle('picked', isPicked(topic, s, key));
    card.classList.toggle('also', isAlso(topic, s, key));
  });
  $$('[data-pick]').forEach((button) => { button.outerHTML = pickCircle(topic, button.dataset.pick); });
  $$('[data-pick]').forEach((button) => button.addEventListener('click', (event) => {
    event.preventDefault();
    if (event.shiftKey) setAlso(topic, button.dataset.pick);
    else clickCircle(topic, button.dataset.pick);
  }));
  $('#none')?.classList.toggle('on', s.none);
  renderBar(topic);
  renderNav(topic.id);
  setSaved('Saving…');
}

// Which component picks this topic's mocks are drawn with, linked back to them, so it's clear
// whether you're looking at your own picks or at recommendations standing in for them.
function renderDrawn(topic, used) {
  const groups = drawnWith(used, topic);
  const el = $('#drawn');
  if (!el) return;
  if (!groups.length) { el.remove(); return; }
  el.innerHTML = `<span>Drawn with</span>${groups.map((g) => `<a href="#${g.topic.id}" class="${g.picked ? '' : 'stand-in'}" title="${esc(g.picked ? g.names.map((n) => `ui.${n}`).join(', ') : 'Recommended, not picked yet')}">${esc(g.topic.title)} <b>${esc(g.option.key)}</b></a>`).join('')}`;
}

// ---------- full-size page: the mock live at real size, flip options in place ----------
function renderFull(topic, key) {
  const s = topicState(topic.id);
  const showNow = key === 'now';
  const option = showNow ? null : topic.options.find((o) => o.key === key) || topic.options[0];
  flipKey = option ? option.key : null;
  const rec = option && topic.rec && topic.rec.includes(option.key);
  const now = topic.nowUrl
    ? `<div class="mock-box live-box"></div>`
    : topic.nowImg ? `<img class="now-img" src="${esc(topic.nowImg)}" alt="Today">` : '';
  const nowText = `<div class="now-text"><b>Today.</b> ${topic.now || 'Nothing yet.'}${(topic.issues || []).length ? `<div class="mute" style="margin-top:4px">${topic.issues.map((i) => `· ${i}`).join('<br>')}</div>` : ''}</div>`;
  const page = document.createElement('div');
  page.className = `full ${showNow ? 'showing-now' : ''}`;
  page.id = 'full';
  page.innerHTML = `<div class="full-bar">
      <a class="ib" href="#${topic.id}" title="Back to the board (Esc)">${ic('left', 'sm')}<span>${esc(topic.title)}</span></a>
      <span class="dim">·</span>
      ${option ? `<span class="key" style="font:600 12px var(--mono);color:var(--mute)">${esc(option.key)}</span><span class="name">${esc(option.name)}</span>${rec ? '<span class="chip ac">Rec</span>' : ''}` : '<span class="name">Today</span>'}
      <span class="grow"></span>
      ${option ? `${commentBox(option.key, s.comments[option.key], 'Comment')}${pickCircle(topic, option.key)}` : ''}
      <a class="ib" href="#${topic.id}" title="Close (Esc)">${ic('x', 'sm')}</a>
    </div>
    <div class="stage" id="stage">${option ? '<div class="mock-box"></div>' : ''}</div>
    <div class="today-layer" id="today">${now ? `<span class="chip tag">Today</span>` : ''}<div class="stage" style="width:100%">${now}</div>${nowText}</div>
    <div class="flip">${topic.options.map((o, i) => `<button data-flip="${esc(o.key)}" class="${option && o.key === option.key ? 'on' : ''}" title="${esc(o.name)}"><span class="kbd">${i + 1}</span>${esc(o.key)}${isPicked(topic, s, o.key) ? ic('check', 'xs') : ''}</button>`).join('')}
      <span class="sep"></span><span class="space"><span class="kbd">Space</span>Today</span></div>`;
  document.body.append(page);

  const stage = $('#stage', page);
  if (option) {
    const mock = renderMock(TOPICS, state, topic, option);
    mountMock($('.mock-box', stage), mock.html, (w) => Math.min(1, (stage.clientWidth - 48) / w), mock.css, { live: true });
  }
  if (topic.nowUrl) {
    const box = $('.live-box', page);
    const [w, h] = topic.nowSize || [1280, 800];
    const frame = document.createElement('iframe');
    frame.className = 'live';
    frame.src = topic.nowUrl;
    box.append(frame);
    box.fit = () => {
      const scale = Math.min(1, (innerWidth - 48) / w, (innerHeight - 96) / h);
      Object.assign(frame.style, { width: `${w}px`, height: `${h}px`, transform: `scale(${scale})`, transformOrigin: '0 0', position: 'absolute' });
      Object.assign(box.style, { width: `${w * scale}px`, height: `${h * scale}px` });
    };
    box.fit();
  }
  $$('[data-flip]', page).forEach((button) => button.addEventListener('click', () => { location.hash = `${topic.id}/${button.dataset.flip}`; }));
  $$('[data-pick]', page).forEach((button) => button.addEventListener('click', (event) => {
    if (event.shiftKey) setAlso(topic, button.dataset.pick); else clickCircle(topic, button.dataset.pick);
    page.remove();
    renderFull(topic, button.dataset.pick);
  }));
  bindComments(topic, page);
  document.title = `${option ? `${option.key}. ${option.name}` : 'Today'} · ${topic.title} · ${TITLE}`;
}

// ---------- summary ----------
function renderSummary() {
  const cards = TOPICS.map((topic) => {
    const s = state.topics[topic.id] || {};
    const keys = isMulti(topic) ? s.picks || [] : s.pick ? [s.pick] : [];
    const notes = [...keys.map((k) => (s.comments || {})[k]), s.note].filter((c) => (c || '').trim());
    const quote = notes.length ? `<div class="q">“${esc(notes[0].trim())}”${notes.length > 1 ? ` <span class="dim">+${notes.length - 1}</span>` : ''}</div>` : '';
    if (s.none) {
      return `<a class="sum-card" href="#${topic.id}"><div class="none">${ic('ban', 'sm')} None of these</div><div class="oh"><span class="name">${esc(topic.title)}</span><span class="chip">—</span></div>${quote}</a>`;
    }
    if (!keys.length) {
      return `<a class="sum-card open" href="#${topic.id}"><div><div style="font-weight:600">${esc(topic.title)}</div><div class="s">Not decided</div></div></a>`;
    }
    return `<a class="sum-card" href="#${topic.id}" data-topic="${topic.id}" data-key="${esc(keys[0])}"><div class="mk"><div class="mock-box"></div></div><div class="oh"><span class="name">${esc(topic.title)}</span><span class="chip ac code">${esc(pickLabel(topic))}</span></div>${quote}</a>`;
  }).join('');
  const open = TOPICS.filter((t) => !isDecided(t)).length;
  return `<div class="inner"><div class="head"><div class="head-text"><div class="eyebrow">${open ? `${open} still open` : 'Everything decided'}</div><h1>Summary</h1><div class="ask">Saved as you go to <code>${esc(DIR)}/${esc(AREA)}/decisions.md</code></div></div></div>
    <div class="sum-grid">${cards}</div></div>`;
}
function bindSummary() {
  $$('.sum-card[data-topic]').forEach((card) => {
    const topic = TOPICS.find((t) => t.id === card.dataset.topic);
    const option = topic.options.find((o) => o.key === card.dataset.key);
    if (!option) return;
    const mock = renderMock(TOPICS, state, topic, option);
    const fit = $('.mk', card);
    mountMock($('.mock-box', card), mock.html, (w, h) => Math.min(1, fit.clientWidth / w, 260 / h), mock.css);
  });
}

// ---------- ⌘K ----------
let paletteIndex = 0;
function openPalette() {
  $('#palette').classList.add('on');
  $('#pq').value = '';
  renderPalette();
  $('#pq').focus();
}
function closePalette() {
  $('#palette').classList.remove('on');
}
function paletteItems() {
  const q = $('#pq').value.trim().toLowerCase();
  const all = [...TOPICS.map((t) => ({ id: t.id, title: t.title, sub: `${t.section}${pickLabel(t) ? ` · ${pickLabel(t)}` : isDecided(t) ? '' : ' · open'}`, done: isDecided(t) })),
    { id: SUMMARY, title: 'Summary', sub: '', done: true }];
  return q ? all.filter((i) => `${i.title} ${i.sub}`.toLowerCase().includes(q)) : all;
}
function renderPalette() {
  const items = paletteItems();
  paletteIndex = Math.min(paletteIndex, Math.max(0, items.length - 1));
  $('#plist').innerHTML = items.map((item, i) => `<a class="nr ${i === paletteIndex ? 'sel' : ''}" href="#${item.id}"><span class="dot ${item.done ? 'ok' : 'open'}"></span><span class="t">${esc(item.title)}</span><span class="s">${esc(item.sub)}</span></a>`).join('') || '<div class="nr">Nothing matches</div>';
  $$('#plist a').forEach((a) => a.addEventListener('click', closePalette));
}

// ---------- routing ----------
function route() {
  $('#full')?.remove();
  flipKey = null;
  const [id, sub] = (location.hash.slice(1) || '').split('/');
  const topic = TOPICS.find((t) => t.id === id);
  if (!topic && id !== SUMMARY) {
    // No start page: open on the first topic still to decide (or the first one).
    const first = TOPICS.find((t) => !isDecided(t)) || TOPICS[0];
    if (first) { history.replaceState(null, '', `#${first.id}`); return route(); }
  }
  document.title = `${topic ? `${topic.title} · ` : id === SUMMARY ? 'Summary · ' : ''}${TITLE} · Design Board`;
  renderBar(topic, id === SUMMARY ? 'Summary' : '');
  renderNav(topic ? topic.id : id);
  const page = $('#page');
  if (topic) {
    page.innerHTML = renderTopic(topic);
    page.scrollTop = 0;
    bindTopic(topic);
    if (sub) renderFull(topic, sub);
  } else {
    page.innerHTML = renderSummary();
    page.scrollTop = 0;
    bindSummary();
  }
  setSaved(state.updated ? 'Saved' : '');
}

// ---------- keys ----------
function currentTopic() {
  return TOPICS.find((t) => t.id === location.hash.slice(1).split('/')[0]);
}
function onKey(event) {
  const palette = $('#palette').classList.contains('on');
  if ((event.metaKey || event.ctrlKey) && event.key.toLowerCase() === 'k') {
    event.preventDefault();
    return palette ? closePalette() : openPalette();
  }
  if (palette) {
    const items = paletteItems();
    if (event.key === 'Escape') closePalette();
    else if (event.key === 'ArrowDown' || event.key === 'ArrowUp') {
      event.preventDefault();
      paletteIndex = (paletteIndex + (event.key === 'ArrowDown' ? 1 : -1) + items.length) % Math.max(1, items.length);
      renderPalette();
    } else if (event.key === 'Enter' && items[paletteIndex]) {
      location.hash = items[paletteIndex].id;
      closePalette();
    }
    return;
  }
  const topic = currentTopic();
  const full = $('#full');
  if (event.key === 'Escape' && full && topic) { location.hash = topic.id; return; }
  if (event.target.closest?.('textarea, input') || event.metaKey || event.ctrlKey || event.altKey) return;
  if (full && topic) {
    const keys = topic.options.map((o) => o.key);
    if (event.code === 'Space') {
      event.preventDefault();
      if (!event.repeat && flipKey) full.classList.add('showing-now');
    } else if (/^Digit[1-9]$/.test(event.code) && keys[Number(event.code.slice(5)) - 1]) {
      location.hash = `${topic.id}/${keys[Number(event.code.slice(5)) - 1]}`;
    } else if ((event.key === 'ArrowRight' || event.key === 'ArrowLeft') && flipKey) {
      const i = keys.indexOf(flipKey) + (event.key === 'ArrowRight' ? 1 : -1);
      if (keys[i]) location.hash = `${topic.id}/${keys[i]}`;
    } else if ((event.key === 'Enter' || event.key.toLowerCase() === 'p') && flipKey) {
      $('[data-pick]', full)?.click();
    }
    return;
  }
  const id = location.hash.slice(1).split('/')[0];
  const index = TOPICS.findIndex((t) => t.id === id);
  if (event.key === 'ArrowRight' || event.key === 'ArrowLeft') {
    const step = event.key === 'ArrowRight' ? 1 : -1;
    if (index === -1) location.hash = step > 0 ? TOPICS[0].id : TOPICS[TOPICS.length - 1].id;
    else if (TOPICS[index + step]) location.hash = TOPICS[index + step].id;
    else if (step > 0) location.hash = SUMMARY;
  }
  if (topic && /^Digit[1-9]$/.test(event.code)) {
    const option = topic.options[Number(event.code.slice(5)) - 1];
    if (option) (event.shiftKey ? setAlso : setPick)(topic, option.key);
  }
  if (topic && event.key.toLowerCase() === 'f') {
    const s = topicState(topic.id);
    location.hash = `${topic.id}/${s.pick || s.picks[0] || topic.options[0].key}`;
  }
}
function onKeyUp(event) {
  if (event.code === 'Space' && flipKey) $('#full')?.classList.remove('showing-now');
}

buildShell();
document.addEventListener('keydown', onKey);
document.addEventListener('keyup', onKeyUp);
$('#pq').addEventListener('input', () => { paletteIndex = 0; renderPalette(); });
$('#palette').addEventListener('click', (event) => { if (event.target.id === 'palette') closePalette(); });
window.addEventListener('hashchange', route);
window.addEventListener('resize', fitMocks);
document.fonts?.ready.then(fitMocks);

// Draw at once, then again with the saved choices.
route();
load().then(route);
})();
