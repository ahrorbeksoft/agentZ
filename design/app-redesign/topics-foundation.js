// Topics 1–3: Visual direction, Theme system strategy, and App-wide typography & density.

// Topic 1: Overall aesthetic & visual direction.
TOPICS.push({
  id: 'direction', section: 'Design System', title: 'Overall aesthetic & visual direction',
  size: 'wide', rec: 'A',
  now: 'agentZ currently uses Zed’s IDE theme tokens and chrome: stacked title bar + sidebar + pane headers, 10–12 px labels in dim placeholder grey, and flat 1 px opaque borders across every box and sheet.',
  nowImg: 'img/now-window.png',
  issues: [
    'Feels like a dense code editor stitched onto an agent app rather than a calm native workspace.',
    'Low-contrast dim labels and small text make threads, sidebars, Usage, and Stats hard to scan.',
    'Heavy 1 px outlines around every box create visual noise without real surface hierarchy.',
  ],
  options: [
    {
      key: 'A', name: 'Neutral Dark (Codex / t3code calm)', from: 'Codex app + t3code',
      desc: 'Clean neutral dark surfaces (`#131417` sidebar, `#191b1f` canvas, `#21242a` cards, `#272b33` composer), ultra-subtle `rgba(255,255,255,.08)` hairlines, crisp `#f1f3f7` text with high-contrast `#b6bcc8` secondary copy, 14–15 px scale, and one restrained blue accent.',
      good: 'Effortless for long coding sessions; works equally well for prose, diffs, terminals, and charts.',
      cost: 'Less distinctive warmth than Claude Desktop’s stone palette.',
      mock: () => arFullWindow(AR_THEMES.codex),
    },
    {
      key: 'B', name: 'Warm Studio (Claude Desktop feel)', from: 'Claude Desktop',
      desc: 'Warm stone-charcoal surfaces (`#1c1b18` sidebar, `#24231f` canvas, `#2d2b26` cards, `#34322c` composer), soft ivory text (`#f0eee8`), generous editorial reading feel (`15 px / 1.62`), and a warm terracotta accent (`#d97757`).',
      good: 'Calm, human, and extraordinarily easy on the eyes during long reading sessions.',
      cost: 'Warm tint is a stronger personality choice if you prefer cool neutral developer tools.',
      mock: () => arFullWindow(AR_THEMES.claude, { proseSize: 15.5 }),
    },
    {
      key: 'C', name: 'Midnight Slate (Linear / Raycast)', from: 'Linear / Raycast',
      desc: 'Refined deep slate surfaces (`#14161b` / `#1a1d24` / `#222630`) with subtle 1 px top highlights on elevated surfaces, crisp status pills, sky-blue selection tints, and razor-sharp visual depth.',
      good: 'Polished macOS native craft with clear depth between floating cards and background.',
      cost: 'Slightly cooler and more technical than Claude or Codex.',
      mock: () => arFullWindow(AR_THEMES.linear),
    },
    {
      key: 'D', name: 'Pure Black (t3code high contrast)', from: 't3code Dark',
      desc: 'True OLED `#000000` sidebar, `#0a0a0b` thread canvas, `#131315` cards, `#1a1a1d` composer, crisp `#f5f5f7` text, and upgraded `#b4b4bc` secondary text (much more legible than t3code’s dim `#818181`).',
      good: 'Maximum contrast and zero muddy grey; makes syntax colors and charts pop.',
      cost: 'Pure black can feel stark in bright rooms.',
      mock: () => arFullWindow(AR_THEMES.t3black),
    },
    {
      key: 'E', name: 'Warm Paper (Light mode parity)', from: 'Claude / Codex Light',
      desc: 'Shows how the same semantic token system looks in light mode: warm alabaster `#f9f8f5` canvas, `#f1efe9` sidebar, crisp `#ffffff` floating composer with soft shadow, and `#1c1b18` ink — paired with A or B for dark mode.',
      good: 'Clean, book-like daytime legibility with zero harsh `#ffffff` glare.',
      cost: 'Light mode is a companion to your dark pick (use + Also if you want this exact light theme!).',
      mock: () => arFullWindow(AR_THEMES.paper),
    },
  ],
});

// Topic 2: Theme system (Zed themes vs. curated agentZ system).
const arSwatchCard = (t, active = false) => `<div style="border-radius:11px;padding:12px;background:${t.canvas};border:1.5px solid ${active ? t.accent : t.lineStrong};display:flex;flex-direction:column;gap:8px">
  <div style="display:flex;align-items:center;gap:6px">
    <span style="width:14px;height:14px;border-radius:4px;background:${t.sidebar};border:1px solid ${t.lineStrong}"></span>
    <span style="width:14px;height:14px;border-radius:4px;background:${t.surface};border:1px solid ${t.lineStrong}"></span>
    <span style="width:14px;height:14px;border-radius:4px;background:${t.accent}"></span>
    <span style="flex:1"></span>
    ${active ? `<span style="font-size:11px;font-weight:700;color:${t.accent}">Active</span>` : ''}
  </div>
  <div><div style="font-size:13.5px;font-weight:600;color:${t.text}">${t.name}</div><div style="font-size:11.5px;color:${t.muted}">${t.ref}</div></div>
</div>`;

TOPICS.push({
  id: 'themes', section: 'Design System', title: 'Theme system: drop Zed themes or normalize them?',
  size: 'medium', rec: 'B',
  now: 'agentZ bundles 16+ Zed theme JSON files (One, JetBrains, JetBrains Islands, Claude, t3code palettes). Because Zed’s schema has 60+ IDE tokens (`panel_background`, `editor_background`, `element_background`, `text.placeholder`, `border`), most Zed themes produce ugly borders, flat surfaces, or unreadable dim text in an agent app.',
  nowImg: 'img/now-window.png',
  issues: [
    'Every new view has to work around 16 uneven Zed themes where `border`, `surface`, and `placeholder` behave wildly differently.',
    'Only 2–3 of the bundled themes actually look decent; the rest look muddy or low-contrast.',
    'Zed’s IDE syntax tokens don’t map cleanly to modern app surfaces (cards, subtle elevation, soft hairlines, chart palettes).',
  ],
  options: [
    {
      key: 'A', name: 'Curated agentZ theme system (6 hand-tuned themes)', from: 'Claude Desktop / Codex app',
      desc: 'Drop Zed’s 60-token theme format for the UI chrome. Ship 6 hand-crafted, tested agentZ themes built on ~12 semantic tokens (Neutral Dark, Warm Studio, Midnight Slate, Pure Black, Warm Paper, Clean Light) + Follow macOS. Keep syntax colors derived cleanly per theme.',
      good: 'Every single screen, card, chart, and border is guaranteed crisp and high-contrast.',
      cost: 'Users can’t drop arbitrary community Zed theme JSON files in.',
      mock: () => {
        const cleanLight = { ...AR_THEMES.paper, name: 'Clean Light', ref: 't3code / Linear Light', sidebar: '#f4f5f7', canvas: '#ffffff', accent: '#3b73f5' };
        return frame(`<div style="${arFont};background:#181a1f;padding:20px;height:100%;display:flex;flex-direction:column;gap:14px">
          <div style="display:flex;align-items:center;justify-content:space-between"><div><div style="font-size:15px;font-weight:600;color:#f1f3f7">Appearance</div><div style="font-size:12.5px;color:#868d9c">6 hand-tuned themes · guaranteed contrast on every screen</div></div><span style="padding:5px 10px;border-radius:8px;background:#23262d;border:1px solid rgba(255,255,255,.1);font-size:12px;color:#b6bcc8">Auto · Match macOS</span></div>
          <div style="display:grid;grid-template-columns:repeat(3,1fr);gap:10px">
            ${arSwatchCard(AR_THEMES.codex, true)}
            ${arSwatchCard(AR_THEMES.claude)}
            ${arSwatchCard(AR_THEMES.linear)}
            ${arSwatchCard(AR_THEMES.t3black)}
            ${arSwatchCard(AR_THEMES.paper)}
            ${arSwatchCard(cleanLight)}
          </div>
        </div>`, { w: 660, h: 270 });
      },
    },
    {
      key: 'B', name: 'Curated 6 surfaces + Accent color picker', from: 'macOS / Linear / Arc',
      desc: 'Same 6 hand-tuned Dark & Light surface themes as A, PLUS an independent Accent picker (Blue, Terracotta, Emerald, Violet, Monochrome). You get full personalization while surface contrast, hairlines, and text legibility stay rock-solid.',
      good: 'Best of both worlds: effortless quality like Claude/Codex AND real personalization.',
      cost: 'One extra row of accent dots in Settings › Appearance.',
      mock: () => frame(`<div style="${arFont};background:#181a1f;padding:20px;height:100%;display:flex;flex-direction:column;gap:14px">
        <div style="font-size:15px;font-weight:600;color:#f1f3f7">Surface</div>
        <div style="display:grid;grid-template-columns:repeat(4,1fr);gap:10px">
          ${arSwatchCard(AR_THEMES.codex, true)}
          ${arSwatchCard(AR_THEMES.claude)}
          ${arSwatchCard(AR_THEMES.t3black)}
          ${arSwatchCard(AR_THEMES.paper)}
        </div>
        <div style="display:flex;align-items:center;gap:12px;padding-top:6px;border-top:1px solid rgba(255,255,255,.08)">
          <span style="font-size:13.5px;font-weight:600;color:#f1f3f7">Accent</span>
          ${[
            ['#4f86f7', 'Blue', true],
            ['#d97757', 'Terracotta', false],
            ['#5bb98c', 'Emerald', false],
            ['#a47cf3', 'Violet', false],
            ['#e5e7eb', 'Monochrome', false],
          ].map(([c, lbl, on]) => `<span style="display:inline-flex;align-items:center;gap:6px;padding:5px 10px;border-radius:999px;background:${on ? 'rgba(79,134,247,.16)' : '#23262d'};border:1px solid ${on ? c : 'rgba(255,255,255,.08)'};font-size:12px;color:#e5e7eb"><span style="width:10px;height:10px;border-radius:50%;background:${c}"></span>${lbl}</span>`).join('')}
        </div>
      </div>`, { w: 660, h: 270 }),
    },
    {
      key: 'C', name: 'Keep Zed themes, but auto-derive all UI surfaces', from: 'new (normalized adapter)',
      desc: 'Keep Zed theme files so you can pick from them, but stop reading Zed’s noisy `border` / `element_background` / `placeholder` tokens. Take ONLY `bg`, `text`, `accent`, and syntax colors — then derive every sidebar, card, hover, hairline, and readable muted color mathematically with guaranteed contrast.',
      good: 'Keeps compatibility with Zed themes while fixing ugly borders and dim text automatically.',
      cost: 'Some Zed themes still have weird base hues that look off in charts and cards.',
      mock: () => frame(`<div style="${arFont};background:#181a1f;padding:22px;height:100%;display:flex;flex-direction:column;justify-content:center;gap:16px">
        <div style="display:grid;grid-template-columns:1fr auto 1.35fr;align-items:center;gap:14px">
          <div style="background:#21242a;border:1px solid rgba(255,255,255,.08);border-radius:12px;padding:14px">
            <div style="font-size:12px;font-weight:600;color:#868d9c;text-transform:uppercase;margin-bottom:8px">From Zed JSON</div>
            <div style="display:flex;flex-direction:column;gap:6px;font-size:13px;color:#e5e7eb">
              <span class="row g2"><span style="width:12px;height:12px;border-radius:3px;background:#1e1f22;border:1px solid #444"></span>Base background</span>
              <span class="row g2"><span style="width:12px;height:12px;border-radius:3px;background:#eef0f4"></span>Primary text</span>
              <span class="row g2"><span style="width:12px;height:12px;border-radius:3px;background:#4f86f7"></span>Accent + syntax</span>
            </div>
          </div>
          <span style="font-size:20px;color:#868d9c">→</span>
          <div style="background:#21242a;border:1px solid rgba(255,255,255,.08);border-radius:12px;padding:14px">
            <div style="font-size:12px;font-weight:600;color:#6bc484;text-transform:uppercase;margin-bottom:8px">Derived with WCAG contrast</div>
            <div style="display:grid;grid-template-columns:1fr 1fr;gap:7px;font-size:12.5px;color:#b6bcc8">
              <span>• Sidebar (−4% L)</span><span>• Cards (+4% L)</span>
              <span>• Hairline (text 8%)</span><span>• Muted (≥ 5.5:1)</span>
              <span>• Hover (text 6%)</span><span>• Composer (+7% L)</span>
            </div>
          </div>
        </div>
        <div style="font-size:12.5px;color:#868d9c">Every Zed theme gets consistent modern surfaces, calm hairlines, and readable secondary text.</div>
      </div>`, { w: 660, h: 270 }),
    },
    {
      key: 'D', name: 'Prune to the 4 best existing themes & fix their tokens', from: 'Today, cleaned up',
      desc: 'Delete the weaker Zed themes and keep only the 4 strongest (T3 Code, Claude Warm, JetBrains Islands, One) — hand-editing their JSON files so `border`, `elevated_surface`, and `text.muted` are crisp and readable.',
      good: 'Smallest engineering change; preserves familiar names.',
      cost: 'Still tied to Zed’s token architecture under the hood.',
      mock: () => frame(`<div style="${arFont};background:#181a1f;padding:22px;height:100%;display:flex;flex-direction:column;justify-content:center;gap:12px">
        <div style="font-size:14px;font-weight:600;color:#f1f3f7">Keep 4 tuned themes · Remove 12 uneven ones</div>
        <div style="display:grid;grid-template-columns:1fr 1fr;gap:10px">
          ${[
            ['T3 Code (Dark / Light)', 'Pure neutral + blue', '#0a0a0b', '#3b73f5'],
            ['Claude Warm (Dark / Light)', 'Warm stone + terracotta', '#24231f', '#d97757'],
            ['JetBrains Islands', 'Clean slate + sky blue', '#191b1f', '#4f86f7'],
            ['One (Dark / Light)', 'Classic Atom palette', '#21252b', '#61afef'],
          ].map(([n, d, bg, ac]) => `<div style="background:${bg};border:1px solid rgba(255,255,255,.11);border-radius:10px;padding:12px 14px;display:flex;align-items:center;gap:10px"><span style="width:14px;height:14px;border-radius:50%;background:${ac};flex:none"></span><div><div style="font-size:13.5px;font-weight:600;color:#f1f3f7">${n}</div><div style="font-size:12px;color:#868d9c">${d}</div></div></div>`).join('')}
        </div>
      </div>`, { w: 660, h: 270 }),
    },
  ],
});

// Topic 3: App-wide typography scale & density rhythm.
const arTypeSample = (t, { ui, prose, meta, hero, rowH, barH, tag }) => `<div style="${arFont};background:${t.canvas};padding:18px 20px;height:100%;display:flex;flex-direction:column;gap:14px;color:${t.text}">
  <div style="display:flex;align-items:center;justify-content:space-between;padding-bottom:10px;border-bottom:1px solid ${t.line}">
    <span style="font-size:${ui}px;font-weight:600">${tag}</span>
    <span style="font-size:${meta}px;color:${t.muted}">UI ${ui}px · Prose ${prose}px · Meta ${meta}px</span>
  </div>
  <div style="display:grid;grid-template-columns:230px 1fr;gap:16px;flex:1;min-height:0">
    <div style="background:${t.sidebar};border:1px solid ${t.line};border-radius:10px;padding:8px;display:flex;flex-direction:column;gap:4px">
      ${[
        ['Redesign Usage & Stats', 'Claude · 2m', true],
        ['Fix Antigravity steering', 'Devin · 18m', false],
        ['Audit Linux scroll latch', 'Claude · 1h', false],
      ].map(([title, sub, on]) => `<div style="padding:0 10px;height:${rowH}px;border-radius:8px;background:${on ? t.selected : 'transparent'};display:flex;flex-direction:column;justify-content:center;gap:2px">
        <div style="font-size:${ui}px;font-weight:${on ? 600 : 500};color:${on ? t.text : t.sub}" class="trunc">${title}</div>
        <div style="font-size:${meta}px;color:${t.muted}">${sub}</div>
      </div>`).join('')}
    </div>
    <div style="display:flex;flex-direction:column;gap:12px">
      <div style="background:${t.surface};border:1px solid ${t.line};border-radius:10px;padding:12px 14px;display:flex;align-items:center;justify-content:space-between;gap:16px">
        <div>
          <div style="font-size:${meta}px;color:${t.muted};font-weight:500">Weekly limit left</div>
          <div style="font-size:${hero}px;font-weight:700;line-height:1.15;margin-top:2px">28%</div>
        </div>
        <div style="flex:1">
          <div style="display:flex;justify-content:space-between;font-size:${meta}px;color:${t.sub};margin-bottom:6px"><span>alex.work@northwind.dev</span><span>Resets in 1d 3h</span></div>
          <div style="height:${barH}px;border-radius:999px;background:rgba(255,255,255,.1);overflow:hidden"><span style="display:block;width:28%;height:100%;background:${t.accent};border-radius:999px"></span></div>
        </div>
      </div>
      <div style="font-size:${prose}px;line-height:1.58;color:${t.sub}">
        <b style="color:${t.text};font-weight:600">Assistant reply:</b> Bumped every secondary label to at least ${meta} px and replaced hollow 1 px outlines with clean tonal surfaces so numbers and prose read effortlessly.
      </div>
    </div>
  </div>
</div>`;

TOPICS.push({
  id: 'type-density', section: 'Design System', title: 'App-wide typography scale & density',
  size: 'medium', rec: 'A',
  now: 'Most UI text in agentZ uses Zed’s <code>LabelSize::Small</code> (12 px) and <code>LabelSize::XSmall</code> (10–11 px) in dim placeholder grey, with 5 px bars and 20 px KPI values. Even with ⌘+, the ratio between tiny 10 px chrome and 14 px prose stays awkward.',
  nowImg: 'img/now-usage.jpg',
  issues: [
    '10–11 px labels are too small for comfortable desktop reading.',
    'Huge gap between tiny chrome labels and body text makes every view feel cramped and uneven.',
  ],
  options: [
    {
      key: 'A', name: 'Comfortable Modern (14 px UI · 15 px prose · 12.5 px meta)', from: 'Codex app / t3code',
      desc: 'Sets a hard floor of 12.5 px (never 10–11 px). Sidebar rows & controls at 14 px, thread messages at 15 px (`1.6` line-height), hero stats at 30–34 px, bars at 10 px, and 44–48 px row height.',
      good: 'The sweet spot — genuinely readable all day while still showing plenty of threads and data.',
      cost: 'Slightly fewer rows fit in the sidebar than today’s cramped 12 px rows.',
      mock: () => frame(arTypeSample(AR_THEMES.codex, { ui: 14, prose: 15, meta: 12.5, hero: 30, rowH: 48, barH: 10, tag: 'Comfortable Modern' }), { w: 660, h: 270 }),
    },
    {
      key: 'B', name: 'Spacious Editorial (15 px UI · 16 px prose · 13.5 px meta)', from: 'Claude Desktop',
      desc: 'Even larger, calmer scale: 15 px sidebar & controls, 16 px prose, 13.5 px metadata, 34–38 px hero figures, 12 px bars, and roomy 54 px rows.',
      good: 'Zero squinting ever; feels effortless on 4K / Retina displays.',
      cost: 'More scrolling in long sidebars and multi-account Usage views.',
      mock: () => frame(arTypeSample(AR_THEMES.codex, { ui: 15, prose: 16, meta: 13.5, hero: 34, rowH: 54, barH: 12, tag: 'Spacious Editorial' }), { w: 660, h: 270 }),
    },
    {
      key: 'C', name: 'Crisp Pro (13.5 px UI · 14.5 px prose · 12 px meta)', from: 'Linear',
      desc: 'A tighter power-user scale with strong contrast (`#b6bcc8` metadata instead of faint grey), 13.5 px UI, 14.5 px prose, 28 px hero stats, and 8 px bars.',
      good: 'Fits more threads and breakdown rows on screen while staying way clearer than today.',
      cost: 'Still noticeably smaller than Claude Desktop or Codex app.',
      mock: () => frame(arTypeSample(AR_THEMES.codex, { ui: 13.5, prose: 14.5, meta: 12, hero: 28, rowH: 42, barH: 8, tag: 'Crisp Pro' }), { w: 660, h: 270 }),
    },
  ],
});
