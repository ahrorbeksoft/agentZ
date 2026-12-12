// Model Picker topics (1–4): structure & fixed size, Effort placement, Neutral Dark surface, and footer.

TOPICS.push({
  id: 'layout',
  section: 'Model Picker',
  title: 'Popover structure & agent switcher',
  size: 'wide',
  rec: 'A',
  now: 'A 2-column popover with a 100 px left rail packed with usage percentages (<code>63%</code>, <code>78%</code>, <code>4%</code>, dimmed <code>Dec 13</code>), pool usage headings (<code>5h 78% · Wk 34%</code>), per-model <code>93%</code> badges, and an Effort + footer stack that disappears on Favorites or agents without Effort — making the popover jump in height every time you switch tabs.',
  nowImg: 'img/now-picker-antigravity.png',
  issues: [
    'Usage numbers dominate the left rail, pool headings, and model rows even though usage already lives in the thread panel and composer gauge.',
    'Switching between Claude, Antigravity, and Favorites visibly resizes the popover height.',
    'Because the rail shows <code>63%</code> instead of agent identity, you rely purely on tiny logos anyway — yet still pay 100 px of horizontal width.',
  ],
  options: [
    {
      key: 'A',
      name: 'Sleek 44 px icon rail + clean model list',
      from: 't3code rail (Neutral Dark)',
      desc: 'Strict fixed <code>388 × 336 px</code> popover across every tab. A quiet 44 px recessed icon rail holds Favorites and each agent/account icon (colored badges for Devin accounts, zero percentages, zero dimming, full name on hover and in the top-right header). Model rows and group headings are completely free of usage numbers.',
      good: 'Compact width, instant one-click switching, zero visual clutter, and rock-solid identical height across every tab.',
      cost: 'Multi-account agents rely on account badge color + tooltip/header text rather than always-visible account names.',
      mock: () => mp4SideBySide(
        mp4PickerCard({ w: 388, h: 336, tab: 'claude', layout: 'rail44' }),
        'Claude Agent · 388 × 336 px',
        mp4PickerCard({ w: 388, h: 336, tab: 'antigravity', layout: 'rail44', hasSwitches: false }),
        'Google Antigravity · 388 × 336 px',
        { w: 836, h: 408, noteText: 'Exact 388 × 336 px on Claude, Antigravity, Favorites, Devin accounts, and Search — zero height jump' },
      ),
    },
    {
      key: 'B',
      name: 'Named agent sidebar',
      from: 'Linear / Raycast split',
      desc: 'Strict fixed <code>432 × 336 px</code> two-column card. A 154 px left sidebar lists Favorites and every agent/account by name (<code>Claude Agent</code>, <code>Google Antigravity</code>, <code>Devin · work</code>, <code>Devin · personal</code>, <code>Devin · side</code>) with clean icons and zero usage badges.',
      good: 'Zero ambiguity between multiple Devin accounts — every tab is readable at a glance without hovering.',
      cost: '44 px wider than the icon rail; slightly heavier next to a narrow composer.',
      mock: () => mp4SideBySide(
        mp4PickerCard({ w: 432, h: 336, tab: 'claude', layout: 'sidebar' }),
        'Claude Agent · 432 × 336 px',
        mp4PickerCard({ w: 432, h: 336, tab: 'favorites', layout: 'sidebar' }),
        'Favorites · 432 × 336 px',
        { w: 924, h: 408, noteText: 'Exact 432 × 336 px across every tab — Favorites keeps the same shell and footer height' },
      ),
    },
    {
      key: 'C',
      name: 'Top horizontal agent pills',
      from: 't3-clawd / Codex',
      desc: 'Strict fixed <code>388 × 336 px</code> single-column popover. A calm top strip holds Favorites + agent/account icon tiles with the active agent’s name on the right, giving the model list the full width below.',
      good: 'Single-column mental model with generous horizontal room for long model names.',
      cost: 'Top bar crowds if you add 6+ accounts across multiple agents.',
      mock: () => mp4SideBySide(
        mp4PickerCard({ w: 388, h: 336, tab: 'claude', layout: 'top-pills' }),
        'Claude Agent · 388 × 336 px',
        mp4PickerCard({ w: 388, h: 336, tab: 'antigravity', layout: 'top-pills', hasSwitches: false }),
        'Google Antigravity · 388 × 336 px',
        { w: 836, h: 408, noteText: 'Exact 388 × 336 px single-column geometry on every tab' },
      ),
    },
    {
      key: 'D',
      name: 'Search-first palette with filter chips',
      from: 'Raycast / Command Palette',
      desc: 'Strict fixed <code>396 × 336 px</code> command palette. Search sits right at the top, followed by rounded filter pills (<code>★ Favorites</code>, <code>Claude</code>, <code>Antigravity</code>, <code>Devin</code>) and a unified list where each row shows its agent icon.',
      good: 'Feels like a native macOS quick switcher; keyboard-first with one unified layout whether filtering or browsing.',
      cost: 'Separating multiple accounts of the same agent takes an extra chip or sub-label.',
      mock: () => mp4SideBySide(
        mp4PickerCard({ w: 396, h: 336, tab: 'favorites', layout: 'palette' }),
        'Favorites · 396 × 336 px',
        mp4PickerCard({ w: 396, h: 336, tab: 'antigravity', layout: 'palette', hasSwitches: false }),
        'Antigravity · 396 × 336 px',
        { w: 852, h: 408, noteText: 'Exact 396 × 336 px — filter chips never change card dimensions' },
      ),
    },
    {
      key: 'E',
      name: 'Compact 52 px rail with tiny labels',
      from: 'Arc / Slack mini-rail',
      desc: 'Strict fixed <code>400 × 336 px</code> popover. A 52 px left rail stacks each icon over a crisp 10 px 1-word label (<code>Favs</code>, <code>Claude</code>, <code>Agy</code>, <code>Work</code>, <code>Home</code>, <code>Side</code>) so accounts stay legible without taking 154 px of sidebar width.',
      good: 'Distinguishes Devin accounts at a glance while staying nearly as compact as a pure icon rail.',
      cost: 'Slightly denser vertically in the rail when you have 7+ tabs.',
      mock: () => mp4SideBySide(
        mp4PickerCard({ w: 400, h: 336, tab: 'claude', layout: 'rail52' }),
        'Claude Agent · 400 × 336 px',
        mp4PickerCard({ w: 400, h: 336, tab: 'devin:work', layout: 'rail52', hasSwitches: false }),
        'Devin · work · 400 × 336 px',
        { w: 860, h: 408, noteText: 'Exact 400 × 336 px across every agent and account' },
      ),
    },
  ],
});

TOPICS.push({
  id: 'effort',
  section: 'Model Picker',
  title: 'Where and how Effort selection lives',
  size: 'wide',
  rec: 'A',
  now: 'A full-width bordered 5-segment Effort bar (<code>Low | Medium | High | Xhigh | Max</code>) with an <code>Effort   Opus 5.5</code> header sits inside the bottom of the model picker. It adds ~62 px of boxed chrome to agents that support Effort and vanishes completely on Favorites or models without Effort.',
  nowImg: 'img/now-picker-claude.png',
  issues: [
    'Makes the model picker taller, noisier, and inconsistent in height between tabs.',
    'Forces you to open the full model picker just to bump Effort from Medium to High.',
    'Five cramped bordered buttons clash with the calm Neutral Dark composer aesthetic.',
  ],
  options: [
    {
      key: 'A',
      name: 'Separate Effort chip in composer footer',
      from: 't3code / Codex / Claude Desktop',
      desc: 'Take Effort out of the model picker completely! Right beside the Model chip (<code>Opus 5.5 ▾</code>) sits an independent Effort chip (<code>High ▾</code>) that opens a tiny 204 px menu with short level descriptions. The model picker stays a pure, calm, fixed-height model switcher; on models without Effort, the composer chip simply hides.',
      good: 'One click to change Effort without opening the model picker, cleanest picker by far, and zero height impact across tabs.',
      cost: 'Adds one compact chip to the composer footer when the active model supports Effort.',
      mock: () => {
        const effortChip = `<span style="display:inline-flex;align-items:center;gap:5px;height:28px;padding:0 9px;border-radius:8px;background:rgba(255,255,255,.045);border:1px solid ${MP4.line};font-size:12.5px;font-weight:500;color:${MP4.sub};flex:none">${ic('sliders', 'xs')}<span>High</span>${ic('chev-down', 'xs mu')}</span>`;
        const effortChipOpen = `<span style="display:inline-flex;align-items:center;gap:5px;height:28px;padding:0 9px;border-radius:8px;background:${MP4.selected};border:1px solid ${MP4.lineStrong};font-size:12.5px;font-weight:500;color:${MP4.text};flex:none">${ic('sliders', 'xs')}<span>High</span>${ic('chev-down', 'xs mu')}</span>`;
        const effortMenu = `<div style="width:216px;background:${MP4.card};border-radius:13px;box-shadow:${MP4.shadow};padding:6px;display:flex;flex-direction:column;gap:2px">
          <div style="padding:4px 9px 5px;font-size:11.5px;font-weight:600;color:${MP4.muted}">Reasoning effort</div>
          ${[
            ['Low', 'Quick answers, minimal thinking'],
            ['Medium', 'Balanced speed and depth'],
            ['High', 'Thorough reasoning for coding', true],
            ['Xhigh', 'Deep multi-step planning'],
            ['Max', 'Unconstrained thinking budget'],
          ].map(([name, desc, on]) => `<div style="padding:6px 9px;border-radius:8px;background:${on ? MP4.selected : 'transparent'};display:flex;align-items:center;gap:8px"><div style="flex:1;min-width:0"><div style="font-size:13px;font-weight:${on ? 500 : 400};color:${MP4.text}">${name}</div><div style="font-size:11.5px;color:${MP4.muted};margin-top:1px">${desc}</div></div>${on ? mp4Check(13) : ''}</div>`).join('')}
        </div>`;

        const left = `<div style="display:flex;flex-direction:column;align-items:flex-start;gap:10px">
          ${mp4PickerCard({ w: 388, h: 316, tab: 'claude', layout: 'rail44' })}
          ${mp4Composer({ w: 388, modelLabel: 'Opus 5.5', effortChip })}
        </div>`;
        const right = `<div style="display:flex;flex-direction:column;align-items:flex-start;gap:10px">
          <div style="height:316px;display:flex;align-items:flex-end;padding-left:108px">${effortMenu}</div>
          ${mp4Composer({ w: 388, modelLabel: 'Opus 5.5', effortChip: effortChipOpen })}
        </div>`;
        return mp4SideBySide(left, 'Model picker (no Effort clutter)', right, 'Dedicated Effort chip popover', {
          w: 844,
          h: 468,
          noteText: 'Model picker stays fixed at 388 × 316 px; Effort is 1 click away right in the composer',
        });
      },
    },
    {
      key: 'B',
      name: 'Compact Effort pill in picker’s single bottom bar',
      from: 'Cursor / VS Code',
      desc: 'Removes the multi-button Effort section completely and folds Effort into a single compact dropdown pill (<code>Effort High ▾</code>) inside the picker’s fixed 40 px bottom bar beside <code>Fast</code> and <code>Manage…</code>. Clicking it cycles or opens a tiny list; tabs without Effort show muted <code>Effort · Default</code> in the same fixed 40 px slot.',
      good: 'Zero extra chips in the composer footer, zero extra vertical height in the picker, identical height on every tab.',
      cost: 'Two clicks to pick a specific Effort level instead of one.',
      mock: () => mp4SideBySide(
        mp4PickerCard({ w: 388, h: 336, tab: 'claude', layout: 'rail44', effortMode: 'footer-pill' }),
        'Claude Agent · Effort pill in footer',
        mp4PickerCard({ w: 388, h: 336, tab: 'favorites', layout: 'rail44', effortMode: 'footer-pill', hasEffort: false }),
        'Favorites · Same 388 × 336 px height',
        { w: 836, h: 408, noteText: 'Effort lives inside the single 40 px bottom bar — no separate Effort band' },
      ),
    },
    {
      key: 'C',
      name: 'Fixed docked right Effort column',
      from: 'macOS Inspector column',
      desc: 'A sleek 112 px vertical Effort column docked on the right side of the popover (<code>Low</code> … <code>Max</code> as calm vertical rows with a blue checkmark). Popover stays one fixed <code>484 × 324 px</code> size; tabs without Effort show a quiet <code>Default</code> note in the same column.',
      good: 'One-click Effort selection without stretching popover height; vertical list reads more cleanly than 5 narrow horizontal buttons.',
      cost: 'Makes the popover ~96 px wider even on tabs that don’t configure Effort.',
      mock: () => mp4SideBySide(
        mp4PickerCard({ w: 460, h: 324, tab: 'claude', layout: 'rail44', effortMode: 'right-col' }),
        'Claude Agent · 460 × 324 px',
        mp4PickerCard({ w: 460, h: 324, tab: 'favorites', layout: 'rail44', effortMode: 'right-col', hasEffort: false }),
        'Favorites · 460 × 324 px',
        { w: 976, h: 396, noteText: 'Fixed 460 × 324 px — Effort sits beside models instead of stacking underneath' },
      ),
    },
    {
      key: 'D',
      name: 'Quiet inline effort pills on active model row',
      from: 'Linear inline row controls',
      desc: 'No separate Effort section at all. Only the active model row gently expands to show a whisper-quiet second line of borderless effort pills (<code>Low  Med  High  Xhigh  Max</code>) with a soft blue highlight on the active level.',
      good: 'Effort is visually attached to the exact model it configures; zero chrome dividers or extra composer chips.',
      cost: 'Uses ~26 px inside the scrollable model list for the active row.',
      mock: () => mp4SideBySide(
        mp4PickerCard({ w: 388, h: 336, tab: 'claude', layout: 'rail44', effortMode: 'inline-row' }),
        'Claude Agent · Inline under active model',
        mp4PickerCard({ w: 388, h: 336, tab: 'antigravity', layout: 'rail44', effortMode: 'inline-row', hasSwitches: false }),
        'Google Antigravity · Same 388 × 336 px',
        { w: 836, h: 408, noteText: 'Effort is scoped directly to the active model — popover stays strictly 388 × 336 px' },
      ),
    },
    {
      key: 'E',
      name: 'Refined borderless segmented strip with reserved slot',
      from: 'macOS Sequoia segmented track',
      desc: 'Keeps the bottom Effort strip, but strips its boxed borders and heading into a single slim 44 px row (<code>Effort</code> label on the left + smooth recessed track with elevated active pill). Always reserves that 44 px slot on every tab so Favorites and non-Effort agents never jump.',
      good: 'Familiar one-click strip, much cleaner in Neutral Dark, and never resizes the popover.',
      cost: 'Still spends 44 px of vertical space inside the picker even on tabs that don’t use Effort.',
      mock: () => mp4SideBySide(
        mp4PickerCard({ w: 388, h: 360, tab: 'claude', layout: 'rail44', effortMode: 'reserved-strip' }),
        'Claude Agent · 388 × 360 px',
        mp4PickerCard({ w: 388, h: 360, tab: 'favorites', layout: 'rail44', effortMode: 'reserved-strip', hasEffort: false }),
        'Favorites · Reserved 44 px slot',
        { w: 836, h: 432, noteText: 'Exact 388 × 360 px everywhere — reserved 44 px slot prevents jumping' },
      ),
    },
  ],
});

TOPICS.push({
  id: 'surface',
  section: 'Model Picker',
  title: 'Surface, rows & spacing (Neutral Dark)',
  size: 'medium',
  rec: 'A',
  now: 'Inherits Zed’s generic <code>elevation_3</code> chrome: tight 28 px rows, 11–12 px muted labels, hard opaque borders between sections, and smaller radius — making it look visually disconnected from the Neutral Dark composer card (<code>#272b33</code>, 14–16 px radius, comfortable 14 px typography).',
  nowImg: 'img/now-picker-favorites.png',
  issues: [
    'Sharp borders and cramped 28 px rows feel like an old IDE dropdown floating above a modern rounded composer.',
    'Favorites drops both the Effort bar and footer bar, visibly collapsing the card height.',
  ],
  options: [
    {
      key: 'A',
      name: 'Composer-matched elevated card',
      from: 'Neutral Dark (app-redesign)',
      desc: '<code>#21242a</code> elevated card with <code>14 px</code> radius, <code>rgba(255,255,255,.09)</code> hairline, subtle <code>inset 0 1px 0 rgba(255,255,255,.06)</code> top highlight, soft 44 px shadow, recessed <code>#181a1f</code> rail, and comfortable <code>34 px</code> rows at <code>13.5 px</code> text.',
      good: 'Looks natively built alongside the Neutral Dark composer, sidebar, and Usage/Stats sheets.',
      cost: 'Shows 5–6 visible model rows before scrolling inside the 336 px height.',
      mock: () => mp4Stage(
        `<div style="display:flex;flex-direction:column;align-items:flex-start;gap:10px">
          ${mp4PickerCard({ w: 388, h: 320, tab: 'claude', layout: 'rail44', surface: 'elevated' })}
          ${mp4Composer({ w: 388, modelLabel: 'Opus 5.5' })}
        </div>`,
        { w: 440, h: 452 },
      ),
    },
    {
      key: 'B',
      name: 'Recessed rail + floating search pill',
      from: 'Raycast / Arc',
      desc: '<code>16 px</code> card radius with a deeper sidebar-matched <code>#131417</code> rail and an inset rounded search pill (<code>#15171c</code>, <code>9 px</code> radius) with breathing margin instead of a full-bleed top hairline.',
      good: 'Strongest depth separation between navigation rail, search input, and model list.',
      cost: 'Search pill takes ~8 px more vertical space inside the fixed height.',
      mock: () => mp4Stage(
        `<div style="display:flex;flex-direction:column;align-items:flex-start;gap:10px">
          ${mp4PickerCard({ w: 388, h: 320, tab: 'antigravity', layout: 'rail44', surface: 'recessed-pill', hasSwitches: false })}
          ${mp4Composer({ w: 388, modelIcon: 'antigravity', modelLabel: 'Claude Opus 4.6' })}
        </div>`,
        { w: 440, h: 452 },
      ),
    },
    {
      key: 'C',
      name: 'Ultra-minimal borderless sheet',
      from: 'Claude Desktop / macOS popover',
      desc: 'Uniform <code>#232730</code> surface across rail and list (separated only by a whisper-thin <code>rgba(255,255,255,.055)</code> hairline), <code>16 px</code> radius, spacious <code>36 px</code> rows, and <code>14 px</code> model typography.',
      good: 'Calmest, most airy visual feel — zero boxed chrome.',
      cost: 'Slightly less contrast between the icon rail and model list; fits 1 fewer row without scrolling.',
      mock: () => mp4Stage(
        `<div style="display:flex;flex-direction:column;align-items:flex-start;gap:10px">
          ${mp4PickerCard({ w: 388, h: 320, tab: 'claude', layout: 'rail44', surface: 'borderless' })}
          ${mp4Composer({ w: 388, modelLabel: 'Opus 5.5' })}
        </div>`,
        { w: 440, h: 452 },
      ),
    },
    {
      key: 'D',
      name: 'Compact crisp list',
      from: 'Linear / VS Code',
      desc: 'Tighter <code>#1e2127</code> popover (<code>12 px</code> radius) with crisp <code>rgba(255,255,255,.11)</code> outline, <code>30 px</code> rows at <code>13 px</code> text, and a slim <code>36 px</code> footer.',
      good: 'Fits 7–8 models without scrolling inside the same fixed card height.',
      cost: 'Slightly tighter than the 14 px Neutral Dark composer scale.',
      mock: () => mp4Stage(
        `<div style="display:flex;flex-direction:column;align-items:flex-start;gap:10px">
          ${mp4PickerCard({ w: 388, h: 320, tab: 'antigravity', layout: 'rail44', surface: 'compact', hasSwitches: false })}
          ${mp4Composer({ w: 388, modelIcon: 'antigravity', modelLabel: 'Claude Opus 4.6' })}
        </div>`,
        { w: 440, h: 452 },
      ),
    },
  ],
});

TOPICS.push({
  id: 'footer',
  section: 'Model Picker',
  title: 'Model switches & Manage (Fast, Ultracode, Manage…)',
  size: 'medium',
  rec: 'A',
  now: 'A boxed bottom toolbar packs a two-segment <code>[Standard | Fast]</code> pill, an <code>Ultracode</code> toggle pill, and <code>⚙ Manage…</code> on agent tabs — and disappears completely on the Favorites tab.',
  issues: [
    '<code>[Standard | Fast]</code> uses a heavy segmented box for a simple boolean toggle.',
    'Hiding the footer on Favorites causes the popover to shrink and removes direct access to Manage Models.',
  ],
  options: [
    {
      key: 'A',
      name: 'Quiet fixed bottom bar always present',
      from: 'Neutral Dark / Linear',
      desc: 'A single fixed <code>40 px</code> bottom bar stays on every tab (including Favorites, where it shows a quiet <code>⌘1–⌘9</code> hint + <code>Manage…</code> so height never changes). <code>Fast</code> and <code>Ultracode</code> become calm single toggle pills that tint softly blue only when enabled.',
      good: 'Replaces the clunky <code>[Standard | Fast]</code> box with one clean toggle, preserves fixed height on Favorites, and keeps <code>Manage…</code> always reachable.',
      cost: 'Tabs without model switches keep a mostly quiet 40 px footer strip.',
      mock: () => mp4Stage(
        mp4PickerCard({ w: 388, h: 332, tab: 'claude', layout: 'rail44', footerVariant: 'quiet', fastOn: true, ultraOn: false }),
        { w: 440, h: 376 },
      ),
    },
    {
      key: 'B',
      name: 'Clean mini toggle switches in fixed footer',
      from: 'macOS / t3code Settings',
      desc: 'Fixed <code>40 px</code> footer where <code>Fast</code> and <code>Ultracode</code> use crisp macOS-style mini toggle switches (24 × 14 px) beside <code>12 px</code> labels, with a subtle gear icon button (Manage Models…) on the far right.',
      good: 'Unmistakable on/off state at a glance — looks instantly like native macOS controls.',
      cost: 'Uses slightly more horizontal room when an agent has 3+ boolean switches.',
      mock: () => mp4Stage(
        mp4PickerCard({ w: 388, h: 332, tab: 'claude', layout: 'rail44', footerVariant: 'switches', fastOn: true, ultraOn: false }),
        { w: 440, h: 376 },
      ),
    },
    {
      key: 'C',
      name: 'Pure model picker — move toggles out',
      from: 'Claude Desktop / Codex',
      desc: 'The model picker picks models only. <code>Fast</code> and <code>Ultracode</code> move to a quiet sliders button in the composer (or agent settings), leaving a minimal <code>38 px</code> footer with only <code>Manage…</code> on every tab.',
      good: 'Maximally clean popover — zero feature toggles competing with model selection.',
      cost: 'Changing Fast mode or Ultracode requires clicking a separate control.',
      mock: () => mp4Stage(
        `<div style="display:flex;flex-direction:column;align-items:flex-start;gap:10px">
          ${mp4PickerCard({ w: 388, h: 304, tab: 'claude', layout: 'rail44', footerVariant: 'manage-only' })}
          ${mp4Composer({
            w: 388,
            modelLabel: 'Opus 5.5',
            effortChip: `<span style="display:inline-flex;align-items:center;gap:5px;height:28px;padding:0 9px;border-radius:8px;background:rgba(255,255,255,.045);border:1px solid ${MP4.line};font-size:12.5px;color:${MP4.sub}">${ic('sliders', 'xs')}<span>High · Fast</span></span>`,
          })}
        </div>`,
        { w: 440, h: 436 },
      ),
    },
    {
      key: 'D',
      name: 'Rail-bottom gear + minimal toggles',
      from: 'VS Code / Slack rail',
      desc: 'Pins the <code>⚙</code> Manage Models icon permanently to the bottom of the left icon rail. The right pane’s fixed <code>36 px</code> bottom strip holds quiet text-only toggles (<code>Fast · On</code> | <code>Ultracode · Off</code>) with zero pill boxes.',
      good: 'Zero button borders in the footer and a consistent home for Manage Models in the rail.',
      cost: 'Text-only toggles are subtler to discover as clickable controls.',
      mock: () => mp4Stage(
        mp4PickerCard({ w: 388, h: 332, tab: 'claude', layout: 'rail44', footerVariant: 'text-toggles', railBottomGear: true, fastOn: true, ultraOn: false }),
        { w: 440, h: 376 },
      ),
    },
  ],
});
