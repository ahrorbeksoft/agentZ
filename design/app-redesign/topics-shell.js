// Topics 4–6: Window chrome & navigation, Thread & composer feel, and Usage/Stats/Settings views.

// Topic 4: Window chrome & top-level navigation.
TOPICS.push({
  id: 'shell-nav', section: 'Navigation & Layout', title: 'Window chrome & top-level navigation',
  size: 'wide', rec: 'A',
  now: 'A full-width 40 px title bar holds Agents | Workspaces tabs, Project switcher, Artifacts, Waiting badge, and Machines; below it sits the sidebar (with tiny 28 px footer icon buttons for Settings, Usage, Stats) and a separate thread header bar.',
  nowImg: 'img/now-window.png',
  issues: [
    'Stacked top bars (40 px titlebar + sidebar header + thread header) eat vertical space and feel like an IDE.',
    'Usage, Stats, and Settings are hidden as tiny unlabeled 28 px icons at the bottom of the sidebar.',
    'The top bar is overcrowded with 6 unrelated controls.',
  ],
  options: [
    {
      key: 'A', name: 'Full-height sidebar (Codex / Claude style) + single pane header', from: 'Codex app / Claude Desktop',
      desc: 'Eliminates the full-width top title bar! The sidebar runs full-height with traffic lights + sidebar toggle + New Thread at the top, Projects & Threads in the middle, and clear labeled items (`Workspaces`, `Usage & Stats`, `Settings`) at the bottom. The main pane gets ONE calm 50 px header.',
      good: 'Instantly feels like a modern native macOS app; every destination has a readable label.',
      cost: 'Project filter moves into the sidebar header (or ⌘K), and Workspaces lives at the sidebar foot instead of top-left tabs.',
      mock: () => arFullWindow(AR_THEMES.codex, { navStyle: 'full-height' }),
    },
    {
      key: 'B', name: 'Slim icon rail (54 px) + collapsible Threads sidebar', from: 'Slack / Linear / VS Code simplified',
      desc: 'Adds a clean 54 px far-left rail for top-level spaces (`Threads`, `Workspaces`, `Artifacts` at top; `Usage`, `Stats`, `Settings` at bottom). Next to it sits the Projects & Threads list (which collapses cleanly when you open Workspaces or Usage).',
      good: 'Makes Threads, Workspaces, Usage, Stats, and Settings equal first-class destinations.',
      cost: 'Uses 54 px of horizontal width and relies on icons (with tooltips) for the rail.',
      mock: () => arFullWindow(AR_THEMES.codex, { navStyle: 'rail', sidebarW: 244 }),
    },
    {
      key: 'C', name: 'Clean unified top bar (50 px) + focused sidebar', from: 't3code, decluttered',
      desc: 'Keeps a single 50 px top bar with centered `Threads | Workspaces` pill tabs, Project picker on the left, and Waiting + labeled `Usage` / `Stats` buttons on the right. The sidebar stays 100% about your threads + Settings & Machines at the foot.',
      good: 'Closest to today’s muscle memory while dramatically cleaner and easier to read.',
      cost: 'Still has a top bar above both the sidebar and the main pane.',
      mock: () => arFullWindow(AR_THEMES.codex, { navStyle: 'topbar' }),
    },
    {
      key: 'D', name: 'Top destinations in sidebar + Threads below', from: 'Claude Desktop / ChatGPT / Codex',
      desc: 'Full-height sidebar puts primary actions & destinations right at the top (`New thread`, `Workspaces`, `Artifacts`, `Usage & Stats`), followed by your Projects & Threads list, with just `Settings` and machine status anchored at the bottom.',
      good: 'Most familiar pattern from Claude Desktop and Codex; Workspaces & Usage are front-and-center.',
      cost: 'Pushes the thread list ~150 px lower in the sidebar.',
      mock: () => arFullWindow(AR_THEMES.codex, { navStyle: 'top-dest' }),
    },
  ],
});

// Topic 5: Thread reading & composer feel.
const arThreadMock = (t, variant) => {
  const prose = `font-size:15px;line-height:1.62;color:${t.text}`;
  const sub = `font-size:13px;color:${t.muted}`;
  let turns = '';
  if (variant === 'bubbles') {
    turns = `
      <div style="display:flex;justify-content:flex-end"><div style="max-width:76%;padding:13px 17px;border-radius:18px 18px 5px 18px;background:${t.bubble};border:1px solid ${t.line};${prose}">Why do Claude and Antigravity look empty in the Limit windows timeline even though they have 93% and 34% left?</div></div>
      <div style="display:flex;flex-direction:column;gap:12px">
        <div style="display:inline-flex;align-items:center;gap:8px;padding:6px 12px;border-radius:9px;background:${t.surface};border:1px solid ${t.line};width:fit-content;${sub}"><span style="color:${t.ok}">${ic('check', 'xs')}</span>Read <b style="color:${t.sub};font-weight:500">usage_timeline.rs</b> · 1 match</div>
        <div style="${prose}">Because each weekly bar fills with <b style="font-weight:600">what’s used</b> starting 5–6 days before today — so everything under ~70% used sits off the left edge of the chart.</div>
        <div style="background:${t.codeBg};border:1px solid ${t.line};border-radius:11px;padding:13px 16px;font-family:'IBM Plex Mono',monospace;font-size:13px;line-height:1.55;color:${t.sub}">// Fill visible segment with remaining % instead<br><span style="color:${t.accent}">let</span> fill = window.left_percent() <span style="color:${t.accent}">as</span> f32 / <span style="color:${t.ok}">100.</span>;</div>
      </div>`;
  } else if (variant === 'document') {
    turns = `
      <div style="padding:14px 18px;border-radius:12px;background:${t.surface};border-left:3px solid ${t.accent}">
        <div style="font-size:12px;font-weight:600;color:${t.muted};margin-bottom:4px">You · 00:42</div>
        <div style="${prose}">Why do Claude and Antigravity look empty in the Limit windows timeline even though they have 93% and 34% left?</div>
      </div>
      <div style="padding:2px 4px;display:flex;flex-direction:column;gap:12px">
        <div style="display:flex;align-items:center;gap:8px;${sub}"><span style="width:7px;height:7px;border-radius:50%;background:${t.ok}"></span><b style="color:${t.text};font-weight:600">Claude Opus 4.6</b><span>· Read usage_timeline.rs</span></div>
        <div style="${prose}">Because each weekly bar fills with <b style="font-weight:600">what’s used</b> starting 5–6 days before today — so everything under ~70% used sits off the left edge of the chart.</div>
        <div style="background:${t.codeBg};border:1px solid ${t.line};border-radius:11px;padding:13px 16px;font-family:'IBM Plex Mono',monospace;font-size:13px;line-height:1.55;color:${t.sub}"><span style="color:${t.accent}">let</span> fill = window.left_percent() <span style="color:${t.accent}">as</span> f32 / <span style="color:${t.ok}">100.</span>;</div>
      </div>`;
  } else if (variant === 'context-strip') {
    turns = `
      <div style="display:flex;justify-content:flex-end"><div style="max-width:76%;padding:13px 17px;border-radius:18px 18px 5px 18px;background:${t.bubble};border:1px solid ${t.line};${prose}">Why do Claude and Antigravity look empty in the Limit windows timeline even though they have 93% and 34% left?</div></div>
      <div style="display:flex;flex-direction:column;gap:12px">
        <div style="display:inline-flex;align-items:center;gap:8px;${sub}"><span style="color:${t.ok}">${ic('check', 'xs')}</span>Inspected <b style="color:${t.sub};font-weight:500">usage_timeline.rs</b></div>
        <div style="${prose}">Because each weekly bar fills with <b style="font-weight:600">what’s used</b> starting 5–6 days before today — so everything under ~70% used sits off the left edge of the chart.</div>
      </div>`;
  } else {
    turns = `
      <div style="background:${t.surface};border:1px solid ${t.line};border-radius:14px;padding:18px 20px;display:flex;flex-direction:column;gap:14px">
        <div style="font-size:15px;font-weight:600;color:${t.text};padding-bottom:12px;border-bottom:1px solid ${t.line}">Why do Claude and Antigravity look empty in the Limit windows timeline?</div>
        <div style="display:inline-flex;align-items:center;gap:8px;${sub}"><span style="color:${t.ok}">${ic('check', 'xs')}</span>Read <b style="color:${t.sub};font-weight:500">usage_timeline.rs</b> · Edited 1 file</div>
        <div style="${prose}">Because each weekly bar fills with <b style="font-weight:600">what’s used</b> starting 5–6 days before today — so everything under ~70% used sits off the left edge of the chart.</div>
      </div>`;
  }

  const contextBar = variant === 'context-strip'
    ? `<div style="max-width:740px;margin:0 auto 8px;display:flex;align-items:center;gap:10px;padding:7px 14px;border-radius:10px;background:${t.surface};border:1px solid ${t.line};font-size:12.5px;color:${t.sub}">
        <span style="font-weight:600;color:${t.text}">agentZ</span><span>feat/usage-v2</span><span style="color:${t.ok}">+142</span><span style="color:${t.err}">-38</span><span style="flex:1"></span><span style="color:${t.muted}">Terminal · 1 running</span>
      </div>`
    : '';

  return frame(`<div style="${arFont};background:${t.canvas};height:100%;display:flex;flex-direction:column;color:${t.text}">
    <div style="flex:1;padding:24px 32px 0;overflow:hidden"><div style="max-width:740px;margin:0 auto;display:flex;flex-direction:column;gap:20px">${turns}</div></div>
    <div style="padding:12px 32px 20px">
      ${contextBar}
      <div style="max-width:740px;margin:0 auto;background:${t.raised};border:1px solid ${t.lineStrong};border-radius:16px;padding:14px 16px 12px;box-shadow:${t.shadow}">
        <div style="font-size:15px;color:${t.muted};margin-bottom:14px">Message Claude…</div>
        <div style="display:flex;align-items:center;gap:8px">
          <span style="padding:5px 11px;border-radius:9px;background:${t.surface};border:1px solid ${t.line};font-size:12.5px;font-weight:500;color:${t.text}">Claude Opus 4.6 ⌄</span>
          <span style="padding:5px 10px;border-radius:9px;font-size:12.5px;color:${t.sub}">High ⌄</span>
          <span style="padding:5px 10px;border-radius:9px;font-size:12.5px;color:${t.sub}">Plan</span>
          <span style="flex:1"></span>
          <span style="width:32px;height:32px;border-radius:999px;background:${t.accent};color:${t.accentFg};display:grid;place-items:center">${ic('send', 'sm')}</span>
        </div>
      </div>
    </div>
  </div>`, { w: 860, h: 460 });
};

TOPICS.push({
  id: 'thread-composer', section: 'Thread & Composer', title: 'Thread reading & composer feel',
  size: 'wide', rec: 'A',
  now: 'Thread messages sit in a centered column with right-aligned user bubbles and Zed-style bordered tool cards; the composer is a raised card with small 12 px pickers.',
  nowImg: 'img/now-thread.png',
  issues: [
    'Bordered tool cards and small labels interrupt the reading flow of answers.',
    'Composer controls feel small and visually busy.',
  ],
  options: [
    {
      key: 'A', name: 'Calm centered stream + quiet inline tools + floating composer', from: 'Claude Desktop / Codex app',
      desc: '740 px reading column, soft right-aligned user bubble, borderless assistant prose at 15 px (`1.62` line-height), quiet single-line tool pills that expand on click, and a generous 16 px-radius floating composer.',
      good: 'Airy, familiar, and puts 90% of visual focus on the conversation and code.',
      cost: 'Long multi-paragraph user prompts look slightly narrower in right-aligned bubbles.',
      mock: () => arThreadMock(AR_THEMES.codex, 'bubbles'),
    },
    {
      key: 'B', name: 'Document stream (full left-aligned prompts, no bubbles)', from: 'Codex app / Linear',
      desc: 'Every user message is a crisp full-width left-aligned tinted block with a subtle accent edge, and the agent’s response reads straight underneath like a clean engineering log.',
      good: 'Much easier to read long prompts, pasted stack traces, and multi-line specs.',
      cost: 'Less of a classic chat feel than bubbles.',
      mock: () => arThreadMock(AR_THEMES.codex, 'document'),
    },
    {
      key: 'C', name: 'Centered stream + slim context bar docked above composer', from: 'Cursor / Codex composer bar',
      desc: 'Same calm conversation as A, with branch, diff count (`+142 -38`), and running terminal status tucked into a slim bar right above the composer — leaving the top of the thread nearly chrome-free.',
      good: 'Everything you need before hitting Send sits right where your eyes already are.',
      cost: 'Adds one 34 px bar above the composer.',
      mock: () => arThreadMock(AR_THEMES.codex, 'context-strip'),
    },
    {
      key: 'D', name: 'Turn cards (each prompt + reply grouped cleanly)', from: 'new',
      desc: 'Each user prompt and its assistant reply live inside one calm rounded card with a subtle header rule, making long 30-turn sessions easy to skim and jump between.',
      good: 'Strong visual structure in very long coding sessions.',
      cost: 'Adds card chrome around conversation prose.',
      mock: () => arThreadMock(AR_THEMES.codex, 'cards'),
    },
  ],
});

// Topic 6: How Usage, Stats & Settings open and live in the app.
const arUsageBodyInner = (t) => `<div style="max-width:900px;margin:0 auto;padding:24px 28px;display:flex;flex-direction:column;gap:18px">
  <div style="display:flex;align-items:center;justify-content:space-between">
    <div><div style="font-size:22px;font-weight:700;letter-spacing:-0.02em">Usage</div><div style="font-size:13.5px;color:${t.muted}">All machines · updated just now</div></div>
    <div style="display:inline-flex;background:${t.sidebar};border:1px solid ${t.line};border-radius:10px;padding:3px;gap:2px;font-size:13.5px"><span style="padding:5px 14px;border-radius:7px;background:${t.raised};color:${t.text};font-weight:600">Limits</span><span style="padding:5px 14px;border-radius:7px;color:${t.muted}">Activity &amp; Cost</span></div>
  </div>
  <div style="display:grid;grid-template-columns:repeat(3,1fr);gap:14px">
    ${[
      ['Claude Agent', '28%', 'Weekly left · Session 100%', t.accent, 28],
      ['Devin (3 accounts)', '2%', 'Weekly left · resets Sun 13:00', t.err, 2],
      ['Google Antigravity', '34%', 'Weekly Gemini · 5h 78%', t.accent, 34],
    ].map(([n, p, s, c, v]) => `<div style="background:${t.surface};border:1px solid ${t.line};border-radius:14px;padding:18px">
      <div style="font-size:14px;font-weight:600;color:${t.sub}">${n}</div>
      <div style="font-size:32px;font-weight:700;margin:6px 0 4px;color:${c === t.err ? t.err : t.text}">${p}</div>
      <div style="font-size:13px;color:${t.muted};margin-bottom:12px">${s}</div>
      <div style="height:9px;border-radius:999px;background:rgba(255,255,255,.09);overflow:hidden"><span style="display:block;width:${v}%;height:100%;background:${c};border-radius:999px"></span></div>
    </div>`).join('')}
  </div>
  <div style="background:${t.surface};border:1px solid ${t.line};border-radius:14px;padding:18px 20px;display:flex;flex-direction:column;gap:12px">
    <div style="font-size:15px;font-weight:600">Upcoming resets · Sun, Dec 13</div>
    ${[
      ['02:59', 'Claude Agent · alex.work@northwind.dev', '28% left', t.accent],
      ['03:22', 'Google Antigravity · personal@northwind.dev', '34% left', t.accent],
      ['13:00', 'Devin · 3 accounts (work, ops, ci-bot)', '2% left', t.err],
    ].map(([tm, lbl, st, c]) => `<div style="display:flex;align-items:center;gap:14px;padding:10px 14px;border-radius:10px;background:${t.canvas};border:1px solid ${t.line};font-size:14px"><b style="width:52px">${tm}</b><span style="flex:1;color:${t.sub}">${lbl}</span><span style="color:${c};font-weight:600">${st}</span></div>`).join('')}
  </div>
</div>`;

TOPICS.push({
  id: 'sheets-pages', section: 'Navigation & Layout', title: 'How Usage, Stats & Settings open',
  size: 'wide', rec: 'A',
  now: 'Usage, Stats, and Settings each open as separate full-window overlay sheets (24 px from every window edge) with no max-width inside, covering the sidebar and stretching 12 px content across 1,400 px.',
  nowImg: 'img/now-stats.jpg',
  issues: [
    'Covering the entire window with a 1,400 px sheet makes Usage and Stats feel detached and overly wide.',
    'Usage and Stats are split into two separate sheets even though they answer two halves of the same question (“how much have I used / how much is left?”).',
  ],
  options: [
    {
      key: 'A', name: 'Main-pane views (sidebar stays visible) + combined Limits | Stats tabs', from: 'Linear / Claude Desktop / t3code tabs',
      desc: 'Clicking Usage & Stats or Settings opens cleanly in the main pane (centered at 1,000 px max width) while keeping the sidebar visible on the left so you can jump straight back to any thread in one click. Limits and Activity & Cost live as two tabs in one Usage view.',
      good: 'Feels completely native and cohesive; zero giant modal sheets; instant switching between threads and Usage.',
      cost: 'Replaces the Escape-to-dismiss overlay behavior (you click a thread or Back instead).',
      mock: () => {
        const t = AR_THEMES.codex;
        return frame(`<div style="${arFont};display:flex;height:100%;background:${t.canvas};color:${t.text}">
          <div style="width:248px;flex:none;background:${t.sidebar};border-right:1px solid ${t.line};display:flex;flex-direction:column">
            <div style="height:48px;display:flex;align-items:center;padding:0 14px">${arLights()}</div>
            <div style="flex:1;padding:6px 8px;display:flex;flex-direction:column;gap:4px">
              ${AR_THREADS.slice(0, 4).map((x) => `<div style="padding:8px 10px;border-radius:9px;font-size:13.5px;color:${t.muted}" class="trunc">${x.title}</div>`).join('')}
            </div>
            <div style="padding:10px 8px;border-top:1px solid ${t.line};display:flex;flex-direction:column;gap:2px">
              <div style="padding:8px 10px;border-radius:9px;font-size:13.5px;color:${t.sub};display:flex;align-items:center;gap:10px">${ic('grid', 'sm')}Workspaces</div>
              <div style="padding:8px 10px;border-radius:9px;font-size:13.5px;font-weight:600;color:${t.text};background:${t.selected};display:flex;align-items:center;gap:10px">${ic('gauge', 'sm')}Usage &amp; Stats</div>
              <div style="padding:8px 10px;border-radius:9px;font-size:13.5px;color:${t.sub};display:flex;align-items:center;gap:10px">${ic('settings', 'sm')}Settings</div>
            </div>
          </div>
          <div style="flex:1;overflow:hidden">${arUsageBodyInner(t)}</div>
        </div>`, { w: 1140, h: 560, style: `border:1px solid ${t.lineStrong};border-radius:14px;background:${t.canvas}` });
      },
    },
    {
      key: 'B', name: 'Focused centered modal sheet (max 1,020 px) + Limits | Stats tabs', from: 't3code AppRouteModal, sized cleanly',
      desc: 'Keeps the floating overlay sheet (Escape returns straight to your open thread), but caps the sheet itself at a crisp 1,020 px centered window over a dimmed backdrop instead of stretching to 1,400 px, combining Limits and Stats as tabs.',
      good: 'Fast peek-and-dismiss workflow with Escape, and comfortable reading proportions.',
      cost: 'Dims out the sidebar while open.',
      mock: () => {
        const t = AR_THEMES.codex;
        return frame(`<div style="${arFont};position:relative;height:100%;background:${t.sidebar};color:${t.text};display:flex;align-items:center;justify-content:center;padding:24px">
          <div style="position:absolute;inset:0;background:rgba(0,0,0,.45)"></div>
          <div style="position:relative;width:960px;height:510px;background:${t.canvas};border:1px solid ${t.lineStrong};border-radius:16px;box-shadow:0 24px 64px rgba(0,0,0,.6);overflow:hidden">${arUsageBodyInner(t)}</div>
        </div>`, { w: 1140, h: 560, style: `border:1px solid ${t.lineStrong};border-radius:14px` });
      },
    },
    {
      key: 'C', name: 'Separate main-pane views for Usage, Stats, and Settings', from: 'new',
      desc: 'Same clean main-pane navigation as A (sidebar stays visible, centered 1,000 px content), but keeps Usage (Limits) and Stats (Cost & Tokens) as two separate items in the sidebar rather than combining them behind tabs.',
      good: 'One click straight to Limits or straight to Stats with zero tab switching.',
      cost: 'One extra item in the sidebar navigation.',
      mock: () => {
        const t = AR_THEMES.codex;
        return frame(`<div style="${arFont};display:flex;height:100%;background:${t.canvas};color:${t.text}">
          <div style="width:248px;flex:none;background:${t.sidebar};border-right:1px solid ${t.line};display:flex;flex-direction:column">
            <div style="height:48px;display:flex;align-items:center;padding:0 14px">${arLights()}</div>
            <div style="flex:1;padding:6px 8px;display:flex;flex-direction:column;gap:4px">
              ${AR_THREADS.slice(0, 3).map((x) => `<div style="padding:8px 10px;border-radius:9px;font-size:13.5px;color:${t.muted}" class="trunc">${x.title}</div>`).join('')}
            </div>
            <div style="padding:10px 8px;border-top:1px solid ${t.line};display:flex;flex-direction:column;gap:2px">
              <div style="padding:7px 10px;border-radius:9px;font-size:13.5px;color:${t.sub};display:flex;align-items:center;gap:10px">${ic('grid', 'sm')}Workspaces</div>
              <div style="padding:7px 10px;border-radius:9px;font-size:13.5px;font-weight:600;color:${t.text};background:${t.selected};display:flex;align-items:center;gap:10px">${ic('gauge', 'sm')}Usage</div>
              <div style="padding:7px 10px;border-radius:9px;font-size:13.5px;color:${t.sub};display:flex;align-items:center;gap:10px">${ic('chart', 'sm')}Stats</div>
              <div style="padding:7px 10px;border-radius:9px;font-size:13.5px;color:${t.sub};display:flex;align-items:center;gap:10px">${ic('settings', 'sm')}Settings</div>
            </div>
          </div>
          <div style="flex:1;overflow:hidden">${arUsageBodyInner(t).replace('Limits</span><span style="padding:5px 14px;border-radius:7px;color:' + t.muted + '">Activity &amp; Cost', 'All machines ⌄</span><span style="display:none">')}</div>
        </div>`, { w: 1140, h: 560, style: `border:1px solid ${t.lineStrong};border-radius:14px;background:${t.canvas}` });
      },
    },
    {
      key: 'D', name: 'Keep full-window sheets, center content inside at 1,020 px', from: 'Today’s sheets, redesigned',
      desc: 'Keeps Usage, Stats, and Settings opening as full-window sheets just like today, and fixes the readability solely by centering content inside at 1,020 px max width with the new typography and surfaces.',
      good: 'Zero navigation changes; keeps existing sheet shortcuts.',
      cost: 'Still covers the sidebar and leaves wide empty margins inside the sheet.',
      mock: () => {
        const t = AR_THEMES.codex;
        return frame(`<div style="${arFont};height:100%;background:${t.canvas};color:${t.text};display:flex;flex-direction:column">
          <div style="height:48px;border-bottom:1px solid ${t.line};display:flex;align-items:center;padding:0 20px"><span style="font-size:15px;font-weight:600">Usage</span><span style="flex:1"></span><span style="color:${t.muted}">${ic('x', 'sm')}</span></div>
          <div style="flex:1;overflow:hidden">${arUsageBodyInner(t)}</div>
        </div>`, { w: 1140, h: 560, style: `border:1px solid ${t.lineStrong};border-radius:14px;background:${t.canvas}` });
      },
    },
  ],
});
