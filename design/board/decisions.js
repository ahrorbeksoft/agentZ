// A round's picks as Markdown, the spec agents build from. The board sends it with every save.
// From a shell (via `design-board decisions|check <round>`):
//   node decisions.js <round-dir> <board-dir>... [--check | --ids]
// <board-dir>s are searched in order for /board/ scripts (the project's design/board first, then
// the engine), the same way the server resolves them.

function plainText(html) {
  return String(html ?? '')
    .replace(/<code>(.*?)<\/code>/g, '`$1`')
    .replace(/<[^>]+>/g, '')
    .replace(/&lt;/g, '<').replace(/&gt;/g, '>').replace(/&quot;/g, '"').replace(/&amp;/g, '&')
    .replace(/\s+/g, ' ')
    .trim();
}

// Component topics (`component: true`) come first in a round: the parts that repeat across the
// screens (buttons, cards, rows, tokens…). Each of their options carries `ui`, named helpers that
// return HTML (`{ button: (label, kind) => … }`), and optional `css`. Every mock is called as
// mock(ui), where ui holds the picked option's helpers for each component topic (the recommended
// one until it's picked), so the screens after them redraw with whatever the user picked. A
// component option's own mock gets its own helpers instead, so it can preview itself.
function chosenOption(topic, state) {
  const s = state.topics?.[topic.id] || {};
  const picked = !s.none && s.pick && topic.options.find((o) => o.key === s.pick);
  if (picked) return { option: picked, picked: true };
  const rec = topic.rec && topic.options.find((o) => topic.rec.includes(o.key));
  return { option: rec || topic.options[0], picked: false };
}

function componentKit(topics, state, current, own) {
  const ui = {};
  const from = {};
  const css = [];
  for (const topic of topics) {
    if (!topic.component) continue;
    const chosen = topic === current ? { option: own, picked: true, own: true } : chosenOption(topic, state);
    for (const [name, fn] of Object.entries(chosen.option.ui || {})) {
      ui[name] = fn;
      from[name] = { topic, option: chosen.option, picked: chosen.picked, own: !!chosen.own };
    }
    if (chosen.option.css) css.push(chosen.option.css);
  }
  return { ui, from, css: css.join('\n') };
}

// Render one option's mock with the component kit. `used` lists the components it drew with
// (and where each came from); `missing` the ui.* names no component topic provides.
function renderMock(topics, state, topic, option) {
  const kit = componentKit(topics, state, topic, option);
  const used = new Set();
  const missing = new Set();
  const ui = new Proxy(kit.ui, {
    get(target, name) {
      if (typeof name !== 'string') return undefined;
      if (name in target) {
        used.add(name);
        return target[name];
      }
      missing.add(name);
      return () => `<span style="background:#e06c75;color:#fff;font:600 11px sans-serif;padding:2px 6px">missing ui.${name}</span>`;
    },
  });
  const html = option.mock(ui);
  return { html, css: kit.css, used: [...used].map((name) => ({ name, ...kit.from[name] })), missing: [...missing] };
}

// The component picks a mock was drawn with, grouped by component topic, minus the topic itself.
function drawnWith(used, topic) {
  const groups = new Map();
  for (const u of used) {
    if (u.topic === topic) continue;
    const group = groups.get(u.topic) || { topic: u.topic, option: u.option, picked: u.picked, names: [] };
    group.names.push(u.name);
    groups.set(u.topic, group);
  }
  return [...groups.values()];
}

// Topics that still need a decision before anyone can build them: nothing picked, or
// "None of these" (its note says what to do instead, which may itself need a design call).
function openTopics(topics, state) {
  return topics.filter((topic) => {
    const s = state.topics?.[topic.id] || {};
    if (s.none) return true;
    return topic.type === 'multi' ? !(s.picks || []).length : !s.pick;
  });
}

function decisionsMarkdown(topics, state, { title, area, dir = 'design' }) {
  const open = openTopics(topics, state);
  const lines = [
    `# ${title}: design decisions`,
    '',
    `Picked on the design board (\`${dir}/${area}/\`, served by \`design-board\`). Each section is the spec for that part: build the picked option as described, with the comments applied. Generated from \`choices.json\`; don't edit by hand.`,
    '',
    open.length
      ? `**Status: open.** ${topics.length - open.length} of ${topics.length} topics settled; still open: ${open.map((t) => t.title).join(', ')}.`
      : `**Status: settled.** All ${topics.length} topics are decided. \`design-board handoff ${area}\` exports the picked mocks for building.`,
    '',
  ];
  topics.forEach((topic, index) => {
    const s = state.topics?.[topic.id] || {};
    const keys = topic.type === 'multi' ? s.picks || [] : s.pick ? [s.pick] : [];
    const picked = keys.map((key) => topic.options.find((option) => option.key === key)).filter(Boolean);
    const also = topic.type === 'multi' || !s.pick ? [] : (s.also || []).filter((key) => key !== s.pick).map((key) => topic.options.find((option) => option.key === key)).filter(Boolean);
    const heading = s.none ? 'None of these' : picked.length ? [...picked.map((o) => `${o.key}. ${o.name}`), ...also.map((o) => `also ${o.key}. ${o.name}`)].join(' + ') : 'Not decided yet';
    lines.push(`## ${index + 1}. ${topic.title}: ${heading}`, '');
    lines.push(`*${topic.section}${topic.type === 'multi' ? ' · pick any' : ''}${topic.component ? ' · component, used by the topics after it' : ''}*`, '');
    lines.push(`**Today:** ${plainText(topic.now)}`, '');
    for (const option of picked) {
      lines.push(`**${option.key}. ${option.name}**${option.from ? ` (from ${option.from})` : ''}: ${plainText(option.desc)}`, '');
      if (topic.component) {
        const names = Object.keys(option.ui || {});
        if (names.length) lines.push(`**Provides:** ${names.map((n) => `\`ui.${n}\``).join(', ')}. Build these once and reuse them everywhere below.`, '');
      } else {
        const groups = drawnWith(renderMock(topics, state, topic, option).used, topic);
        if (groups.length) lines.push(`**Drawn with:** ${groups.map((g) => `${g.topic.title} ${g.option.key}. ${g.option.name}${g.picked ? '' : ' (not picked yet)'}`).join(', ')}.`, '');
      }
    }
    for (const option of also) {
      lines.push(`**Also take from ${option.key}. ${option.name}**${option.from ? ` (from ${option.from})` : ''}: ${plainText(option.desc)}`, '');
    }
    for (const [key, comment] of Object.entries(s.comments || {})) {
      if (comment.trim()) lines.push(`**Comment on ${key}:** ${comment.trim()}`, '');
    }
    if ((s.note || '').trim()) lines.push(`**Note:** ${s.note.trim()}`, '');
  });
  return lines.join('\n');
}

if (typeof module !== 'undefined' && require.main === module) {
  const fs = require('fs');
  const path = require('path');
  const vm = require('vm');
  const args = process.argv.slice(2);
  const check = args.includes('--check');
  const ids = args.includes('--ids');
  const [roundDir, ...boardDirs] = args.filter((a) => !a.startsWith('--'));
  if (!roundDir || !boardDirs.length) {
    console.error('usage: node decisions.js <round-dir> <board-dir>... [--check]');
    process.exit(2);
  }
  const area = path.basename(path.resolve(roundDir));
  const page = fs.readFileSync(path.join(roundDir, 'index.html'), 'utf8');
  const title = (page.match(/data-title="([^"]+)"/) || [])[1] || area;
  const dir = (page.match(/data-dir="([^"]+)"/) || [])[1] || 'design';

  // Run the page's scripts in page order (external and inline), minus the board UI itself.
  const resolve = (src) => {
    const board = src.match(/^(?:\.\.\/|\/)board\/(.+)$/);
    if (board) {
      for (const d of boardDirs) {
        const file = path.join(d, board[1]);
        if (fs.existsSync(file)) return file;
      }
      throw new Error(`no board file ${board[1]} in ${boardDirs.join(', ')}`);
    }
    return path.resolve(roundDir, src);
  };
  const scripts = [];
  for (const m of page.matchAll(/<script(?:\s+src="([^"]+)")?[^>]*>([\s\S]*?)<\/script>/g)) {
    const [, src, inline] = m;
    if (src) {
      if (/(^|\/)(app|decisions|theme)\.js$/.test(src)) continue;
      scripts.push({ name: src, code: fs.readFileSync(resolve(src), 'utf8') });
    } else if (inline.trim()) {
      scripts.push({ name: 'inline script', code: inline });
    }
  }
  const context = { console };
  context.window = context;
  vm.createContext(context);
  // `const TOPICS` in the page is block-scoped per script in browsers too, so join into one realm.
  vm.runInContext(scripts.map((s) => `// ---- ${s.name}\n${s.code}`).join('\n;\n') + '\n;this.TOPICS = TOPICS;', context, { filename: `${area}/index.html` });
  const topics = context.TOPICS;

  if (ids) {
    console.log(JSON.stringify(topics.map((t) => t.id)));
    process.exit(0);
  }

  if (check) {
    let failures = 0;
    const ids = new Set();
    for (const topic of topics) {
      const where = `${topic.id || '(no id)'}`;
      if (!topic.id || !topic.title || !topic.section) { console.log(`FAIL ${where}: needs id, title and section`); failures++; }
      if (ids.has(topic.id)) { console.log(`FAIL ${where}: duplicate topic id`); failures++; }
      ids.add(topic.id);
      if (!Array.isArray(topic.options) || !topic.options.length) { console.log(`FAIL ${where}: no options`); failures++; continue; }
      const keys = new Set();
      if (topic.component) {
        if (topic.type === 'multi') { console.log(`FAIL ${where}: a component topic is pick-one, not multi`); failures++; }
        const position = topics.indexOf(topic);
        if (topics.slice(0, position).some((t) => !t.component)) { console.log(`FAIL ${where}: component topics go before the screen topics`); failures++; }
        // Every option must provide the same helpers, or switching the pick breaks later mocks.
        const names = (o) => Object.keys(o.ui || {}).sort().join(', ');
        const first = names(topic.options[0]);
        if (!first) { console.log(`FAIL ${where}: component options need ui: { name: (…) => html }`); failures++; }
        for (const option of topic.options.slice(1)) {
          if (names(option) !== first) { console.log(`FAIL ${where}/${option.key}: provides [${names(option)}], ${topic.options[0].key} provides [${first}]; they must match`); failures++; }
        }
      }
      for (const option of topic.options) {
        if (keys.has(option.key)) { console.log(`FAIL ${where}/${option.key}: duplicate option key`); failures++; }
        keys.add(option.key);
        try {
          const { html, missing } = renderMock(topics, {}, topic, option);
          if (typeof html !== 'string' || !html.trim()) throw new Error('mock() returned no HTML');
          if (missing.length) throw new Error(`uses ${missing.map((n) => `ui.${n}`).join(', ')}, which no component topic provides`);
        } catch (error) {
          console.log(`FAIL ${where}/${option.key}: ${error.message}`);
          failures++;
        }
      }
      if (topic.nowImg && !fs.existsSync(path.join(roundDir, topic.nowImg))) { console.log(`FAIL ${where}: missing ${topic.nowImg}`); failures++; }
    }
    const count = topics.reduce((n, t) => n + (t.options?.length || 0), 0);
    console.log(failures ? `${failures} problem(s)` : `ok: ${topics.length} topics, ${count} mocks render`);
    process.exit(failures ? 1 : 0);
  }

  let state = {};
  try {
    state = JSON.parse(fs.readFileSync(path.join(roundDir, 'choices.json'), 'utf8'));
  } catch (error) {
    if (error.code !== 'ENOENT') throw error;
  }
  fs.writeFileSync(path.join(roundDir, 'decisions.md'), decisionsMarkdown(topics, state, { title, area, dir }));

  if (args.includes('--handoff')) {
    // Each picked option as a standalone page at its real size, styled exactly like on the
    // board (same mock stylesheets, same <base>), so whoever builds it copies a concrete target.
    const out = path.join(roundDir, 'handoff');
    fs.rmSync(out, { recursive: true, force: true });
    fs.mkdirSync(out, { recursive: true });
    const styles = [...page.matchAll(/<link[^>]+rel="stylesheet"[^>]*>|<style[\s\S]*?<\/style>/g)]
      .map((m) => m[0])
      .filter((tag) => !/href="[^"]*(^|\/)board\.css"/.test(tag))
      .join('\n');
    const manifest = [];
    const readme = [
      `# ${title}: build handoff`, '',
      `Generated by \`design-board handoff ${area}\` from \`choices.json\`; don't edit by hand.`,
      `Build each picked option to match its mock: same structure, spacing, type and colors, using the`,
      `project's real components and tokens. \`decisions.md\` has the full spec and the user's comments,`,
      `which override the mock where they differ. Mocks don't show hover/focus/loading/empty/error states,`,
      `narrow screens, or dark mode: follow the project's existing patterns for those.`,
      `Paths below are relative to \`${dir}/${area}/\`.`, '',
    ];
    const open = openTopics(topics, state);
    if (open.length) readme.push(`**Not settled, don't build yet:** ${open.map((t) => `${t.title} (\`${t.id}\`)`).join(', ')}.`, '');
    for (const topic of topics) {
      const s = state.topics?.[topic.id] || {};
      if (s.none) continue;
      const keys = topic.type === 'multi' ? s.picks || [] : s.pick ? [s.pick, ...(s.also || []).filter((k) => k !== s.pick)] : [];
      if (!keys.length) continue;
      readme.push(`## ${topic.title} (\`${topic.id}\`)`, '');
      keys.forEach((key, i) => {
        const option = topic.options.find((o) => o.key === key);
        if (!option) return;
        const { html, css, used } = renderMock(topics, state, topic, option);
        const head = html.slice(0, 400);
        const w = Number((head.match(/width:\s*(\d+)px/) || [])[1]) || 1280;
        const h = Number((head.match(/height:\s*(\d+)px/) || [])[1]) || 900;
        const file = `${topic.id}-${key}`;
        fs.writeFileSync(path.join(out, `${file}.html`),
          `<!doctype html>\n<html><head><meta charset="utf-8"><base href="../">\n<title>${topic.title}: ${key}. ${option.name}</title>\n`
          + `<style>*,*::before,*::after{box-sizing:border-box}</style>\n${styles}\n${css ? `<style>${css}</style>\n` : ''}`
          + '<style>html,body{margin:0;background:transparent}body{display:flex;align-items:flex-start;width:max-content}body>*{flex:none}</style>\n'
          + `</head><body>\n${html}\n</body></html>\n`);
        manifest.push({ file, w, h });
        const role = topic.type === 'multi' ? 'picked' : i === 0 ? 'picked' : 'also take parts from';
        readme.push(`- **${role}: ${key}. ${option.name}** (${w}×${h}): \`handoff/${file}.html\`, screenshot \`handoff/${file}.png\``);
        readme.push(`  ${plainText(option.desc)}`);
        if (topic.component) readme.push(`  Component: build it once as a shared piece; the screens below use it.`);
        const groups = drawnWith(used, topic);
        if (groups.length) readme.push(`  Drawn with the picked components: ${groups.map((g) => `${g.topic.title} ${g.option.key}`).join(', ')}. Reuse those, don't restyle them here.`);
        const comment = (s.comments || {})[key];
        if (comment && comment.trim()) readme.push(`  **User's comment:** ${comment.trim()}`);
      });
      if ((s.note || '').trim()) readme.push(`- **Note:** ${s.note.trim()}`);
      if (topic.nowImg) readme.push(`- Today: \`${topic.nowImg}\``);
      readme.push('');
    }
    fs.writeFileSync(path.join(out, 'README.md'), readme.join('\n'));
    fs.writeFileSync(path.join(out, 'manifest.json'), JSON.stringify(manifest, null, 1));
    console.log(JSON.stringify({ open: open.map((t) => t.id), manifest }));
    process.exit(0);
  }
  console.log(`wrote ${path.join(roundDir, 'decisions.md')}`);
}
