// Model Picker Round 5: 5 topics for the t3code 3-column picker & Mode inside.

// 1. 3-column card & icon rail
TOPICS.push({
  id: 'three-col',
  section: 'Model Picker',
  title: '3-column card & icon rail',
  size: 'wide',
  rec: 'A',
  now: 'A 2-column popover with a 100 px usage-heavy left rail (<code>28%</code>, <code>50%</code>, <code>4%</code>, dimmed <code>Dec 13</code>), pool usage headings (<code>5h 78% · Wk 34%</code>), per-model <code>93%</code> badges, and a boxed bottom Effort strip that disappears on Favorites or non-Effort models — resizing the popover height on tab switches.',
  nowImg: 'img/now-picker-antigravity.png',
  issues: [
    'Usage percentages crowd the rail, headings, and rows even though usage belongs in the Usage popover and thread panel.',
    'Stacking Effort below the list makes the popover taller and jumps in height whenever you switch to Favorites or a model without Effort.',
    't3code’s latest 3-column fixed-height card (<code>h-86.5</code>) keeps the rail, model search, and Thinking/Mode options in one calm, never-resizing frame.',
  ],
  options: [
    {
      key: 'A',
      name: 'Exact t3code 3-column card (44 px rail + models + 192 px right column)',
      from: 't3code 3-column (Neutral Dark)',
      desc: 'Strict fixed <code>560 × 356 px</code> Neutral Dark card across every tab: <code>44 px</code> icon rail with <code>★</code> Favorites, 2-letter dark circular corner badges (<code>CP</code>, <code>C2</code>, <code>A2</code>, <code>AP</code>), right-edge blue active bar, and quiet <code>⚙</code> Manage icon pinned at bottom; borderless search with accent underline + <code>⌘1–⌘4</code> keycaps; and a docked <code>192 px</code> right column aligned on the same top rule with <code>Thinking</code> + active model, vertical radio levels, hairline, <code>Mode: YOLO ›</code>, and <code>Speed: Standard ›</code>.',
      good: 'Faithful to the latest t3code picker you liked, zero usage clutter, zero footer height, and strictly identical <code>560 × 356 px</code> dimensions on every tab.',
      cost: 'Wider than a 2-column picker (560 px vs ~390 px), though still well inside a normal thread width.',
      mock: () => mp5SideBySide(
        mp5ThreeColCard({
          w: 560, h: 356, tab: 'claude-cp', rightHeading: 'Thinking', rightModel: 'Opus 5.5',
          effortLevel: 'High', modeValue: 'YOLO', speedValue: 'Standard',
        }),
        'Claude Personal · 560 × 356 px',
        mp5ThreeColCard({
          w: 560, h: 356, tab: 'agy-a2', rightHeading: 'Thinking', rightModel: 'Gemini 4 Neon',
          effortLevel: 'Max', modeValue: 'YOLO', speedValue: 'Standard',
        }),
        'Antigravity 2 · 560 × 356 px',
        { w: 1180, h: 432, noteText: 'Strict fixed 560 × 356 px on Claude, Antigravity, Devin, Favorites, and Search — zero usage numbers, zero resize' },
      ),
    },
    {
      key: 'B',
      name: 't3code 3-column with colored account squares',
      from: 't3code + agentZ account badges',
      desc: 'Identical <code>560 × 356 px</code> 3-column geometry, right-edge accent indicator, and docked Thinking/Mode column — but keeps agentZ’s existing colored rounded-square account tiles in the rail and rows instead of 2-letter dark corner badges.',
      good: 'Distinguishes multi-account agents purely by color tile with zero tiny initials to read.',
      cost: 'Brand logos become monochrome white inside colored tiles, so Claude/Antigravity colors stand out less than in Option A.',
      mock: () => mp5SideBySide(
        mp5ThreeColCard({
          w: 560, h: 356, tab: 'claude-cp', badgeStyle: 'colored-square',
          rightHeading: 'Thinking', rightModel: 'Opus 5.5', effortLevel: 'High', modeValue: 'YOLO',
        }),
        'Claude Personal · Colored squares',
        mp5ThreeColCard({
          w: 560, h: 356, tab: 'favorites', badgeStyle: 'colored-square',
          rightHeading: 'Thinking', rightModel: 'Opus 5.5', effortLevel: 'High', modeValue: 'YOLO',
        }),
        'Favorites · Same 560 × 356 px',
        { w: 1180, h: 432, noteText: 'Same fixed 560 × 356 px 3-column frame — multi-account identity uses agentZ colored squares' },
      ),
    },
    {
      key: 'C',
      name: 'Slightly wider 3-column (600 × 364 px) with comfortable 14 px scale',
      from: 't3code + app-redesign Comfortable Modern',
      desc: 'Steps up to <code>600 × 364 px</code> (<code>44 px</code> rail + <code>352 px</code> list + <code>204 px</code> right column) with generous <code>36 px</code> model rows and <code>14 px</code> text to match agentZ’s Comfortable Modern thread and composer typography.',
      good: 'More breathing room for long model names (<code>Gemini 4 Hydrogen</code>, <code>Claude Sonnet 5.5</code>) and easier hit targets.',
      cost: '40 px wider than Option A — slightly tighter when the thread pane is split side-by-side.',
      mock: () => mp5SideBySide(
        mp5ThreeColCard({
          w: 600, h: 364, rightW: 204, rowH: 36, fontSize: 14,
          tab: 'agy-a2', rightHeading: 'Thinking', rightModel: 'Gemini 4 Neon', effortLevel: 'Max', modeValue: 'YOLO',
        }),
        'Antigravity 2 · 600 × 364 px (14 px)',
        mp5ThreeColCard({
          w: 600, h: 364, rightW: 204, rowH: 36, fontSize: 14,
          tab: 'favorites', rightHeading: 'Thinking', rightModel: 'Opus 5.5', effortLevel: 'High', modeValue: 'YOLO',
        }),
        'Favorites · 600 × 364 px (14 px)',
        { w: 1260, h: 440, noteText: 'Comfortable 14 px scale & 36 px rows — fixed 600 × 364 px across every tab' },
      ),
    },
    {
      key: 'D',
      name: '3-column with full-width search header & quiet 34 px footer',
      from: 't3code / Raycast hybrid',
      desc: 'Fixed <code>560 × 364 px</code> card where the search input spans cleanly across both the middle and right columns (showing the active model pill on the right), while <code>Manage…</code> and a subtle keyboard hint live in a quiet <code>34 px</code> bottom strip.',
      good: 'Long search queries never get squeezed by the right column, and <code>Manage…</code> stays spelled out instead of an icon-only gear.',
      cost: 'Breaks t3code’s signature aligned top rule between Search and the Thinking header, and spends 34 px on a footer.',
      mock: () => mp5SideBySide(
        mp5ThreeColCard({
          w: 560, h: 364, tab: 'claude-cp', searchSpan: 'full', footerMode: 'manage-quiet', railGear: false,
          rightHeading: 'Thinking', rightModel: 'Opus 5.5', effortLevel: 'High', modeValue: 'YOLO',
        }),
        'Claude Personal · Full-width search header',
        mp5ThreeColCard({
          w: 560, h: 364, tab: 'agy-a2', searchSpan: 'full', footerMode: 'manage-quiet', railGear: false,
          rightHeading: 'Thinking', rightModel: 'Gemini 4 Neon', effortLevel: 'Max', modeValue: 'YOLO',
        }),
        'Antigravity 2 · Same 560 × 364 px',
        { w: 1180, h: 440, noteText: 'Full-width search bar + quiet 34 px Manage footer — fixed 560 × 364 px everywhere' },
      ),
    },
  ],
});

// 2. One Mode control inside the picker — fixing t3code's duplicate access bug
TOPICS.push({
  id: 'mode-placement',
  section: 'Model Picker',
  title: 'One Mode control inside the picker (fixing t3code’s duplicate access bug)',
  size: 'wide',
  rec: 'A',
  now: 'In latest t3code (<code>ComposerModelEffort.tsx</code>), ACP <code>Session Mode</code> renders as an <code>OptionMenuRow</code> in the right column <i>and</i> a separate <code>PermissionsMenu</code> (<code>Full access ⌃</code> / <code>Supervised ⌃</code>) renders in <code>ComposerPickerFooter</code> — creating two competing access/mode controls inside the same popup. Meanwhile in agentZ today, Mode sits permanently in the composer footer even though people rarely change it.',
  nowImg: 'img/ref-t3code-picker.png',
  issues: [
    '<b>t3code’s bug:</b> Showing both <code>Session Mode</code> (Code / Plan / Ask / Bypass) in the right column and <code>Permissions</code> (Full access / Supervised) in the footer confuses which one controls agent access.',
    'In agentZ, every agent has <b>one canonical ACP Mode</b> (e.g. <code>YOLO / Plan / Ask / Auto</code>, or Devin’s <code>Code / Smart / Ask / Plan / Bypass</code>).',
    'Moving that single Mode control inside the model picker eliminates both t3code’s duplicate selector and everyday composer clutter.',
  ],
  options: [
    {
      key: 'A',
      name: 'Mode & Speed rows in the right column under Effort; zero footer bar',
      from: 't3code right column (bug fixed)',
      desc: 'Matches the user’s screenshot cleanly with <b>zero footer bar</b> and <b>zero duplicate permissions control</b>. Below Effort + hairline: <code>Mode / YOLO ›</code> (opens a clean side flyout with <code>YOLO</code>, <code>Plan</code>, <code>Ask</code>, <code>Auto</code>), <code>Speed / Standard ›</code>, and an inline <code>Ultracode</code> switch row when the model offers it. <code>⚙</code> Manage Models stays pinned quietly at the bottom of the 44 px left rail.',
      good: 'Exact match to the screenshot’s serene 3-column silhouette, single source of truth for Mode, and zero footer chrome.',
      cost: 'Picking a new Mode opens a side flyout menu next to the right column (1 extra hover/click target).',
      mock: () => mp5Stage(
        `<div style="display:flex;align-items:flex-end;gap:8px">
          ${mp5ThreeColCard({
            w: 560, h: 356, tab: 'claude-cp', rightHeading: 'Thinking', rightModel: 'Opus 5.5',
            effortLevel: 'High', modeValue: 'YOLO', modeOpen: true, speedValue: 'Standard',
            showSpeedInCol: true, showUltracodeInCol: false, footerMode: 'none', railGear: true,
          })}
          <div style="margin-bottom:46px">${mp5ModeFlyout('yolo')}</div>
        </div>
        <div style="display:flex;align-items:center;gap:6px;font-size:12px;color:${MP5.muted}"><span style="width:6px;height:6px;border-radius:50%;background:${MP5.ok}"></span><span>Single Mode control (no duplicate footer PermissionsMenu) · ⚙ Manage pinned at rail bottom</span></div>`,
        { w: 820, h: 422 },
      ),
    },
    {
      key: 'B',
      name: 'Mode in right column; Speed, Ultracode & Manage in fixed 38 px footer',
      from: 't3code ComposerPickerFooter (de-duplicated)',
      desc: 'Keeps t3code’s fixed <code>38 px</code> footer bar for <code>[Standard | Fast]</code>, <code>Ultracode</code>, and <code>⚙ Manage…</code> — but <b>removes</b> t3code’s duplicate <code>PermissionsMenu</code> from the footer. The right column holds Effort + the single <code>Mode / YOLO ›</code> row.',
      good: 'Fast and Ultracode remain 1-click toggles in the footer, while the right column stays uncluttered with Effort + Mode only.',
      cost: 'Adds a 38 px bottom bar across every tab (including agents without Fast/Ultracode, where only Manage sits on the right).',
      mock: () => mp5Stage(
        `<div style="display:flex;align-items:flex-end;gap:8px">
          ${mp5ThreeColCard({
            w: 560, h: 374, tab: 'claude-cp', rightHeading: 'Thinking', rightModel: 'Opus 5.5',
            effortLevel: 'High', modeValue: 'YOLO', modeOpen: true,
            showSpeedInCol: false, footerMode: 'speed-manage', railGear: false,
          })}
          <div style="margin-bottom:68px">${mp5ModeFlyout('yolo')}</div>
        </div>
        <div style="display:flex;align-items:center;gap:6px;font-size:12px;color:${MP5.muted}"><span style="width:6px;height:6px;border-radius:50%;background:${MP5.ok}"></span><span>t3code’s duplicate PermissionsMenu removed from footer — Mode lives once in the right column</span></div>`,
        { w: 820, h: 440 },
      ),
    },
    {
      key: 'C',
      name: 'Right column = Effort only; single 38 px footer holds Speed, Mode ⌃ & Manage',
      from: 't3code footer + pure Effort column',
      desc: 'Keeps the right column 100% pure for Effort levels (<code>Low</code>–<code>Max ✓</code>) with zero stacked rows below. A single fixed <code>38 px</code> footer holds <code>[Standard | Fast]</code>, the single <code>Mode: YOLO ⌃</code> menu trigger, and <code>Manage…</code>.',
      good: 'Purest right column (never scrolls even on 5+ effort levels) and puts Mode at a predictable bottom-center anchor.',
      cost: 'Puts Mode into the footer instead of the right column shown in the reference screenshot.',
      mock: () => mp5Stage(
        `<div style="position:relative;display:flex;flex-direction:column;align-items:flex-start">
          ${mp5ThreeColCard({
            w: 560, h: 374, tab: 'claude-cp', rightHeading: 'Thinking', rightModel: 'Opus 5.5',
            effortLevel: 'High', rightMode: 'effort-only', modeValue: 'YOLO', modeOpen: true,
            footerMode: 'speed-mode-manage', railGear: false,
          })}
          <div style="position:absolute;left:156px;bottom:44px">${mp5ModeFlyout('yolo', { w: 204 })}</div>
        </div>
        <div style="display:flex;align-items:center;gap:6px;font-size:12px;color:${MP5.muted}"><span style="width:6px;height:6px;border-radius:50%;background:${MP5.ok}"></span><span>Right column stays Effort-only · one Mode ⌃ menu in the fixed 38 px footer</span></div>`,
        { w: 660, h: 440 },
      ),
    },
    {
      key: 'D',
      name: 'Inline drill-in Mode view inside the right column (no side flyout)',
      from: 'new (drill-in column)',
      desc: 'Same clean zero-footer <code>560 × 356 px</code> layout as Option A, except clicking <code>Mode / YOLO ›</code> swaps the right column in place to a clean <code>← Mode</code> radio list (<code>YOLO ✓</code>, <code>Plan</code>, <code>Ask</code>, <code>Auto</code> with descriptions). Picking a mode or pressing <code>←</code> returns immediately to Effort.',
      good: 'Never spawns a second floating popup beside the picker — works smoothly even near the right edge of the screen.',
      cost: 'Temporarily hides the Effort list while you pick a Mode.',
      mock: () => mp5SideBySide(
        mp5ThreeColCard({
          w: 560, h: 356, tab: 'claude-cp', rightHeading: 'Thinking', rightModel: 'Opus 5.5',
          effortLevel: 'High', modeValue: 'YOLO', speedValue: 'Standard', footerMode: 'none', railGear: true,
        }),
        'Default · Effort + Mode row',
        mp5ThreeColCard({
          w: 560, h: 356, tab: 'claude-cp', rightMode: 'drill-mode', modeValue: 'YOLO',
          footerMode: 'none', railGear: true,
        }),
        'After clicking Mode · Swaps right column in place',
        { w: 1180, h: 432, noteText: 'Zero floating submenus — Mode drills inside the same fixed 192 px right column' },
      ),
    },
  ],
});

// 3. Right column on Favorites, Search, or models without Effort — keeping fixed size
TOPICS.push({
  id: 'no-effort',
  section: 'Model Picker',
  title: 'Right column on Favorites, Search & models without Effort',
  size: 'wide',
  rec: 'A',
  now: 'Today, switching to Favorites or a model without Effort removes the entire Effort section, visibly collapsing the popover height and shifting controls under the cursor.',
  nowImg: 'img/now-picker-claude.png',
  issues: [
    'The 3-column popover must keep one exact fixed width and height whether you are on a 5-level model, a model with no Effort (like Haiku 5.5), Favorites, or Search.',
    'Because Mode now lives inside the right column, the column is always useful — never an empty dead zone.',
  ],
  options: [
    {
      key: 'A',
      name: 'Quiet "No effort levels" above Mode & Speed; active model on Favorites',
      from: 't3code NoEffortRow',
      desc: 'Follows t3code’s exact <code>NoEffortRow</code>: when the selected model has no Effort levels (e.g. <code>Haiku 5.5</code>), the column shows a calm <code>No effort levels</code> row above the hairline + <code>Mode</code> and <code>Speed</code>. On <b>Favorites</b> and <b>Search</b>, the column stays bound to the currently selected model so you can still adjust Effort & Mode without leaving Favorites.',
      good: 'Zero layout shift, crystal-clear feedback that the model doesn’t take Effort, and Favorites stays fully functional.',
      cost: 'Shows one muted status line above the hairline on non-Effort models.',
      mock: () => mp5SideBySide(
        mp5ThreeColCard({
          w: 560, h: 356, tab: 'claude-cp', modelsKey: 'no-effort',
          rightHeading: 'Effort', rightModel: 'Haiku 5.5', rightMode: 'no-effort-quiet',
          modeValue: 'YOLO', speedValue: 'Standard',
        }),
        'Model without Effort (Haiku 5.5)',
        mp5ThreeColCard({
          w: 560, h: 356, tab: 'favorites',
          rightHeading: 'Thinking', rightModel: 'Opus 5.5', effortLevel: 'High',
          modeValue: 'YOLO', speedValue: 'Standard',
        }),
        'Favorites tab (shows active model’s Effort & Mode)',
        { w: 1180, h: 432, noteText: 'Exact 560 × 356 px on every tab — Favorites keeps active model’s Effort & Mode editable' },
      ),
    },
    {
      key: 'B',
      name: 'Promote Mode choices directly as radio rows when there’s no Effort',
      from: 'new (adaptive radio column)',
      desc: 'When a model has no Effort levels, instead of printing <code>No effort levels</code> above a nested Mode flyout, promote the 4 Mode choices (<code>YOLO ✓</code>, <code>Plan</code>, <code>Ask</code>, <code>Auto</code>) directly into the radio list under a <code>Mode</code> header, with <code>Speed</code> below the hairline.',
      good: 'Saves a click when switching Mode on non-Effort models and eliminates the placeholder text.',
      cost: 'Mode switches between a flyout row (on Effort models) and a top-level radio list (on non-Effort models).',
      mock: () => mp5SideBySide(
        mp5ThreeColCard({
          w: 560, h: 356, tab: 'claude-cp', modelsKey: 'no-effort',
          rightHeading: 'Mode', rightModel: 'Haiku 5.5', rightMode: 'no-effort-promote',
          modeValue: 'YOLO', speedValue: 'Standard',
        }),
        'Model without Effort · Mode promoted to radio rows',
        mp5ThreeColCard({
          w: 560, h: 356, tab: 'favorites',
          rightHeading: 'Thinking', rightModel: 'Opus 5.5', effortLevel: 'High',
          modeValue: 'YOLO', speedValue: 'Standard',
        }),
        'Favorites tab · Active model’s Effort & Mode',
        { w: 1180, h: 432, noteText: 'Zero wasted vertical space on non-Effort models — Mode becomes 1-click radio rows' },
      ),
    },
    {
      key: 'C',
      name: 'Clean "Options" header with Mode & Speed shifted to top',
      from: 't3code Options heading',
      desc: 'Drops the <code>No effort levels</code> row completely when a model has no Effort: renames the column header to <code>Options</code> + model name and places <code>Mode</code> and <code>Speed</code> cleanly right at the top.',
      good: 'No negative phrasing ("No effort levels") and consistent Mode/Speed row styling across all models.',
      cost: 'Leaves calm negative space in the lower half of the 192 px column on non-Effort models.',
      mock: () => mp5SideBySide(
        mp5ThreeColCard({
          w: 560, h: 356, tab: 'claude-cp', modelsKey: 'no-effort',
          rightHeading: 'Options', rightModel: 'Haiku 5.5', rightMode: 'no-effort-options',
          modeValue: 'YOLO', speedValue: 'Standard',
        }),
        'Model without Effort · Options header',
        mp5ThreeColCard({
          w: 560, h: 356, tab: 'favorites',
          rightHeading: 'Thinking', rightModel: 'Opus 5.5', effortLevel: 'High',
          modeValue: 'YOLO', speedValue: 'Standard',
        }),
        'Favorites tab · Active model’s Effort & Mode',
        { w: 1180, h: 432, noteText: 'Same OptionRow shape everywhere — header simply reads Options when Effort isn’t offered' },
      ),
    },
    {
      key: 'D',
      name: 'Live-preview hovered row’s Effort & Mode while browsing or searching',
      from: 'new (inspector preview)',
      desc: 'While browsing Favorites, Search, or another agent tab, the right column defaults to the active thread’s model — and as you arrow/hover over another row (e.g. <code>Gemini 4 Neon</code>), it live-previews that model’s Effort levels and Mode with a subtle tinted <code>Preview</code> pill.',
      good: 'Lets you see what Effort levels and Modes a model supports before picking it, and keeps the column alive during Search.',
      cost: 'Right column contents change as you move the mouse over the list (some prefer it strictly tied to the active selection).',
      mock: () => mp5SideBySide(
        mp5ThreeColCard({
          w: 560, h: 356, tab: 'favorites', searchQuery: 'gem', modelsKey: 'agy-a2',
          rightHeading: 'Thinking', rightModel: 'Gemini 4 Neon', effortLevel: 'Max',
          modeValue: 'YOLO', speedValue: 'Standard', previewLabel: 'Preview · Gemini 4 Neon',
        }),
        'Searching "gem" · Live preview of hovered row',
        mp5ThreeColCard({
          w: 560, h: 356, tab: 'devin',
          rightHeading: 'Thinking', rightModel: 'SWE-2.1', effortLevel: 'High',
          modeValue: 'Code', speedValue: 'Standard', previewLabel: 'Preview · Devin',
        }),
        'Browsing Devin · Previews Devin’s Code mode',
        { w: 1180, h: 432, noteText: 'Right column previews hovered/highlighted models across Search and other agent tabs' },
      ),
    },
  ],
});

// 4. Composer footer once Mode moves inside the picker
TOPICS.push({
  id: 'composer',
  section: 'Composer',
  title: 'Composer footer once Mode moves inside the picker',
  size: 'wide',
  rec: 'A',
  now: 'The composer footer permanently shows a separate Mode selector chip beside the model chip, even though most threads stay in your default mode (<code>YOLO</code> / <code>Auto</code>) and rarely change.',
  issues: [
    'Keeping a full Mode dropdown in the composer adds visual weight to every single thread for a control people touch infrequently.',
    'However, if you toggle into <b>Plan mode</b> (via the picker or <code>⇧Tab</code>), you still need an unmistakable cue so you don’t wonder why the agent isn’t editing files.',
  ],
  options: [
    {
      key: 'A',
      name: 'Clean model chip; quiet tinted Plan badge appears only in Plan mode',
      from: 't3code + agentZ Plan cue',
      desc: 'In everyday default mode (<code>YOLO</code> / <code>Auto</code>), the composer footer is ultra-clean: <code>[paperclip]</code> <code>[✻ Opus 5.5 · High ⌄]</code> … <code>[context ring]</code> <code>[↑]</code>. The moment you switch to <b>Plan</b> (via picker or <code>⇧Tab</code>), a quiet violet-tinted <code>Plan ×</code> pill appears right beside the chip so you can see and exit Plan mode in one click.',
      good: 'Maximum everyday calm while making Plan mode impossible to forget — and 1-click to leave Plan mode.',
      cost: 'Other non-default modes (like <code>Ask</code>) stay hidden inside the picker unless you check.',
      mock: () => mp5SideBySide(
        mp5ComposerCard({ w: 540, promptText: 'Fix the flaky session resume test in agent_thread…' }),
        'Default mode (YOLO) · Ultra-clean composer',
        mp5ComposerCard({
          w: 540,
          promptText: 'Design the migration path before touching any files…',
          extraPill: `<span style="display:inline-flex;align-items:center;gap:5px;height:28px;padding:0 9px;border-radius:8px;background:${MP5.planBg};border:1px solid ${MP5.planBorder};color:${MP5.planText};font-size:12px;font-weight:500;flex:none">${ic('compass', 'xs')}<span>Plan</span><span style="opacity:.65;margin-left:1px">×</span></span>`,
        }),
        'Plan mode (⇧Tab or picker) · Quiet tinted Plan pill',
        { w: 1140, h: 196, noteText: 'Everyday composer has one clean chip + context ring + ↑ Send; Plan pill appears only when Plan is active' },
      ),
    },
    {
      key: 'B',
      name: 'Show any non-default mode (Plan, Ask) as a quiet pill; hide default',
      from: 'new (exception badge)',
      desc: 'Same ultra-clean footer when running in your default mode (<code>YOLO</code> or <code>Auto</code>), and surfaces a quiet tinted pill whenever <b>any</b> non-default mode is active — violet for <code>Plan</code>, soft amber for <code>Ask</code>.',
      good: 'Never leaves you guessing why an agent is asking permission on every edit or refusing to write code.',
      cost: 'Slightly more visual states than a Plan-only pill if you frequently run in Ask mode.',
      mock: () => mp5SideBySide(
        mp5ComposerCard({
          w: 540,
          promptText: 'Draft a step-by-step plan for the server handoff…',
          extraPill: `<span style="display:inline-flex;align-items:center;gap:5px;height:28px;padding:0 9px;border-radius:8px;background:${MP5.planBg};border:1px solid ${MP5.planBorder};color:${MP5.planText};font-size:12px;font-weight:500;flex:none">${ic('compass', 'xs')}<span>Plan</span></span>`,
        }),
        'Plan mode · Soft violet pill',
        mp5ComposerCard({
          w: 540,
          promptText: 'Audit the production config and confirm before editing…',
          extraPill: `<span style="display:inline-flex;align-items:center;gap:5px;height:28px;padding:0 9px;border-radius:8px;background:${MP5.askBg};border:1px solid ${MP5.askBorder};color:${MP5.askText};font-size:12px;font-weight:500;flex:none">${ic('shield', 'xs')}<span>Ask</span></span>`,
        }),
        'Ask mode · Soft amber pill (hidden in default YOLO/Auto)',
        { w: 1140, h: 196, noteText: 'Default mode stays invisible; any exception mode (Plan or Ask) surfaces a quiet tinted pill' },
      ),
    },
    {
      key: 'C',
      name: 'Model chip alone — Plan mode tints the model chip with an inline Plan tag',
      from: 'new (unified chip)',
      desc: 'Never adds a second pill to the composer footer. In Plan mode, the single model chip itself picks up a subtle violet border/tint and a compact inline <code>Plan</code> tag (<code>[✻ Opus 5.5 · High  Plan ⌄]</code>).',
      good: 'Strict single-chip composer in every mode — zero layout movement when toggling <code>⇧Tab</code>.',
      cost: 'Can’t exit Plan mode with a direct click on a separate pill; uses <code>⇧Tab</code> or the picker.',
      mock: () => mp5SideBySide(
        mp5ComposerCard({ w: 540, promptText: 'Fix the flaky session resume test in agent_thread…' }),
        'Default mode (YOLO) · Single chip',
        mp5ComposerCard({
          w: 540,
          promptText: 'Design the migration path before touching any files…',
          chipTinted: true,
          chipTag: `<span style="padding:1px 6px;border-radius:5px;background:rgba(139,124,246,.24);color:${MP5.planText};font-size:11px;font-weight:600">Plan</span>`,
        }),
        'Plan mode · Same single chip tinted with inline Plan tag',
        { w: 1140, h: 196, noteText: 'Zero extra chips — toggling Plan never shifts controls horizontally in the composer footer' },
      ),
    },
    {
      key: 'D',
      name: 'Keep a tiny 1-click mode icon beside the model chip',
      from: 'Claude Desktop / Cursor',
      desc: 'Places a minimal <code>28 × 28 px</code> icon-only mode button right beside the model chip (quiet gray shield in default mode, tinted violet compass in Plan mode). Clicking opens the Mode list directly without opening the full model picker.',
      good: '1-click Mode switching without text clutter, and always discoverable if you forget Mode lives inside the picker.',
      cost: 'Keeps a permanent icon button in the composer footer even when you never touch Mode.',
      mock: () => mp5SideBySide(
        mp5ComposerCard({
          w: 540,
          promptText: 'Fix the flaky session resume test in agent_thread…',
          extraPill: `<span style="width:28px;height:28px;border-radius:8px;background:rgba(255,255,255,.045);border:1px solid ${MP5.line};color:${MP5.muted};display:inline-grid;place-items:center;flex:none" title="Mode: YOLO">${ic('shield', 'xs')}</span>`,
        }),
        'Default mode (YOLO) · Quiet icon button',
        mp5ComposerCard({
          w: 540,
          promptText: 'Design the migration path before touching any files…',
          extraPill: `<span style="width:28px;height:28px;border-radius:8px;background:${MP5.planBg};border:1px solid ${MP5.planBorder};color:${MP5.planText};display:inline-grid;place-items:center;flex:none" title="Mode: Plan">${ic('compass', 'xs')}</span>`,
        }),
        'Plan mode · Tinted compass icon (1-click menu)',
        { w: 1140, h: 196, noteText: 'Icon-only 28 × 28 px mode shortcut beside the model chip — zero text weight' },
      ),
    },
  ],
});

// 5. Multi-account icons & row details in rail + list
TOPICS.push({
  id: 'account-badges',
  section: 'Accounts & Rows',
  title: 'Multi-account icons & row details in rail + list',
  size: 'medium',
  rec: 'A',
  now: 'Multi-account agents (like two Claude or two Antigravity accounts) currently show monochrome white logos inside colored rounded squares, while single-account agents show full-color brand logos.',
  issues: [
    'Color-only squares work for 2 accounts, but lose the agent’s own brand colors (Claude orange, Antigravity rainbow) and give no textual hint until hovered.',
    't3code’s dark circular 2-letter corner badges (<code>CP</code>, <code>C2</code>, <code>A2</code>, <code>AP</code>) keep the brand logo intact in both the rail and every model row.',
  ],
  options: [
    {
      key: 'A',
      name: 'Dark circular 2-letter corner badge on logo (CP, C2, A2, AP) + ⌘1–⌘9 keycaps',
      from: 't3code ProviderInstanceIcon',
      desc: 'Preserves every agent’s full-color brand mark and stamps a crisp 2-letter account badge (<code>CP</code>, <code>C2</code>, <code>A2</code>, <code>AP</code>) on the bottom-right corner in a dark circular pill. Hovering a rail icon shows the account email; model rows show hover star + <code>⌘1–⌘4</code> keycaps.',
      good: 'Matches the reference screenshot closely, preserves instant brand recognition, and makes account initials readable in rail, rows, and composer trigger.',
      cost: '7–8 px corner initials are compact at small icon sizes (15–17 px in rows and composer trigger).',
      mock: () => mp5Stage(
        `<div style="display:flex;flex-direction:column;align-items:center;gap:14px">
          <div style="display:flex;align-items:center;gap:16px">
            <div style="position:relative;width:44px;background:${MP5.rail};border:1px solid ${MP5.line};border-radius:12px;padding:6px 4px;display:flex;flex-direction:column;align-items:center;gap:4px">
              ${MP5_ACCOUNTS.map((acc, i) => `${i === 1 ? `<div style="width:24px;height:1px;background:${MP5.line};margin:2px 0"></div>` : ''}<div style="position:relative;width:34px;height:34px;border-radius:8px;display:grid;place-items:center;${acc.id === 'agy-a2' ? 'background:rgba(255,255,255,.05)' : ''}">${mp5AccountIcon(acc, { size: 20, badgeStyle: 'dark-corner', ringBg: MP5.rail })}${acc.id === 'agy-a2' ? `<span style="position:absolute;right:2px;top:6px;bottom:6px;width:2.5px;border-radius:99px;background:${MP5.accent}"></span>` : ''}</div>`).join('')}
            </div>
            <div style="width:320px;background:${MP5.card};border:1px solid ${MP5.line};border-radius:12px;padding:8px;display:flex;flex-direction:column;gap:3px">
              <div style="padding:2px 8px 5px;font-size:11px;color:${MP5.muted};display:flex;justify-content:space-between"><span>Favorites · Rail hover tooltip</span><span style="color:${MP5.sub}">alexu3b@gmail.com</span></div>
              ${MP5_MODELS.favorites.map((m) => `<div style="height:34px;padding:0 9px;border-radius:8px;background:${m.hover ? MP5.hover : 'transparent'};display:flex;align-items:center;gap:9px">${mp5AccountIcon(m.accountId, { size: 17, badgeStyle: 'dark-corner', ringBg: m.hover ? '#292d35' : MP5.card })}<span style="font-size:13.5px;font-weight:${m.current ? 500 : 400};color:${MP5.text}">${m.name}</span>${m.current ? mp5Check(13, MP5.accent) : ''}<span style="flex:1"></span>${m.hover ? mp5Star(true, 13, MP5.warn) : ''}${mp5Kbd(m.jump)}</div>`).join('')}
            </div>
          </div>
          <div style="display:flex;align-items:center;gap:10px">
            <span style="font-size:11.5px;color:${MP5.muted}">Composer chip:</span>
            <span style="display:inline-flex;align-items:center;gap:7px;height:29px;padding:0 10px;border-radius:8px;background:${MP5.composer};border:1px solid ${MP5.lineStrong};font-size:12.5px;font-weight:500;color:${MP5.text}">${mp5AccountIcon('agy-a2', { size: 16, badgeStyle: 'dark-corner', ringBg: MP5.composer })}<span>Gemini 4 Neon · Max</span>${ic('chev-down', 'xs mu')}</span>
          </div>
        </div>`,
        { w: 460, h: 310 },
      ),
    },
    {
      key: 'B',
      name: 'Colored circular corner initials badge',
      from: 't3code accent badge',
      desc: 'Same brand logo + corner initials badge geometry (<code>CP</code>, <code>C2</code>, <code>A2</code>, <code>AP</code>), but fills each badge with the account’s assigned color (blue, violet, green, amber) so multiple accounts pop apart by both color <i>and</i> initials.',
      good: 'Fastest visual distinction between accounts of the same agent while keeping original brand logos.',
      cost: 'Slightly more color accents in the rail compared to monochrome dark badges.',
      mock: () => mp5Stage(
        `<div style="display:flex;flex-direction:column;align-items:center;gap:14px">
          <div style="display:flex;align-items:center;gap:16px">
            <div style="position:relative;width:44px;background:${MP5.rail};border:1px solid ${MP5.line};border-radius:12px;padding:6px 4px;display:flex;flex-direction:column;align-items:center;gap:4px">
              ${MP5_ACCOUNTS.map((acc, i) => `${i === 1 ? `<div style="width:24px;height:1px;background:${MP5.line};margin:2px 0"></div>` : ''}<div style="position:relative;width:34px;height:34px;border-radius:8px;display:grid;place-items:center;${acc.id === 'agy-a2' ? 'background:rgba(255,255,255,.05)' : ''}">${mp5AccountIcon(acc, { size: 20, badgeStyle: 'colored-corner', ringBg: MP5.rail })}${acc.id === 'agy-a2' ? `<span style="position:absolute;right:2px;top:6px;bottom:6px;width:2.5px;border-radius:99px;background:${MP5.accent}"></span>` : ''}</div>`).join('')}
            </div>
            <div style="width:320px;background:${MP5.card};border:1px solid ${MP5.line};border-radius:12px;padding:8px;display:flex;flex-direction:column;gap:3px">
              <div style="padding:2px 8px 5px;font-size:11px;color:${MP5.muted};display:flex;justify-content:space-between"><span>Favorites · Color + initials</span><span style="color:${MP5.sub}">alexu3b@gmail.com</span></div>
              ${MP5_MODELS.favorites.map((m) => `<div style="height:34px;padding:0 9px;border-radius:8px;background:${m.hover ? MP5.hover : 'transparent'};display:flex;align-items:center;gap:9px">${mp5AccountIcon(m.accountId, { size: 17, badgeStyle: 'colored-corner', ringBg: m.hover ? '#292d35' : MP5.card })}<span style="font-size:13.5px;font-weight:${m.current ? 500 : 400};color:${MP5.text}">${m.name}</span>${m.current ? mp5Check(13, MP5.accent) : ''}<span style="flex:1"></span>${m.hover ? mp5Star(true, 13, MP5.warn) : ''}${mp5Kbd(m.jump)}</div>`).join('')}
            </div>
          </div>
          <div style="display:flex;align-items:center;gap:10px">
            <span style="font-size:11.5px;color:${MP5.muted}">Composer chip:</span>
            <span style="display:inline-flex;align-items:center;gap:7px;height:29px;padding:0 10px;border-radius:8px;background:${MP5.composer};border:1px solid ${MP5.lineStrong};font-size:12.5px;font-weight:500;color:${MP5.text}">${mp5AccountIcon('agy-a2', { size: 16, badgeStyle: 'colored-corner', ringBg: MP5.composer })}<span>Gemini 4 Neon · Max</span>${ic('chev-down', 'xs mu')}</span>
          </div>
        </div>`,
        { w: 460, h: 310 },
      ),
    },
    {
      key: 'C',
      name: 'Colored rounded-square tile (agentZ current multi-account badge)',
      from: 'agentZ current',
      desc: 'Keeps agentZ’s existing multi-account style: white brand glyph centered inside a rounded square filled with the account’s color — no miniature 2-letter text anywhere in the rail, rows, or composer chip.',
      good: 'Zero tiny text to squint at and 100% consistent with existing account color squares in Settings and Usage.',
      cost: 'Drops brand colors for multi-account agents and relies on remembering which color maps to which account.',
      mock: () => mp5Stage(
        `<div style="display:flex;flex-direction:column;align-items:center;gap:14px">
          <div style="display:flex;align-items:center;gap:16px">
            <div style="position:relative;width:44px;background:${MP5.rail};border:1px solid ${MP5.line};border-radius:12px;padding:6px 4px;display:flex;flex-direction:column;align-items:center;gap:4px">
              ${MP5_ACCOUNTS.map((acc, i) => `${i === 1 ? `<div style="width:24px;height:1px;background:${MP5.line};margin:2px 0"></div>` : ''}<div style="position:relative;width:34px;height:34px;border-radius:8px;display:grid;place-items:center;${acc.id === 'agy-a2' ? 'background:rgba(255,255,255,.05)' : ''}">${mp5AccountIcon(acc, { size: 22, badgeStyle: 'colored-square', ringBg: MP5.rail })}${acc.id === 'agy-a2' ? `<span style="position:absolute;right:2px;top:6px;bottom:6px;width:2.5px;border-radius:99px;background:${MP5.accent}"></span>` : ''}</div>`).join('')}
            </div>
            <div style="width:320px;background:${MP5.card};border:1px solid ${MP5.line};border-radius:12px;padding:8px;display:flex;flex-direction:column;gap:3px">
              <div style="padding:2px 8px 5px;font-size:11px;color:${MP5.muted};display:flex;justify-content:space-between"><span>Favorites · Colored square tiles</span><span style="color:${MP5.sub}">alexu3b@gmail.com</span></div>
              ${MP5_MODELS.favorites.map((m) => `<div style="height:34px;padding:0 9px;border-radius:8px;background:${m.hover ? MP5.hover : 'transparent'};display:flex;align-items:center;gap:9px">${mp5AccountIcon(m.accountId, { size: 18, badgeStyle: 'colored-square', ringBg: m.hover ? '#292d35' : MP5.card })}<span style="font-size:13.5px;font-weight:${m.current ? 500 : 400};color:${MP5.text}">${m.name}</span>${m.current ? mp5Check(13, MP5.accent) : ''}<span style="flex:1"></span>${m.hover ? mp5Star(true, 13, MP5.warn) : ''}${mp5Kbd(m.jump)}</div>`).join('')}
            </div>
          </div>
          <div style="display:flex;align-items:center;gap:10px">
            <span style="font-size:11.5px;color:${MP5.muted}">Composer chip:</span>
            <span style="display:inline-flex;align-items:center;gap:7px;height:29px;padding:0 10px;border-radius:8px;background:${MP5.composer};border:1px solid ${MP5.lineStrong};font-size:12.5px;font-weight:500;color:${MP5.text}">${mp5AccountIcon('agy-a2', { size: 18, badgeStyle: 'colored-square', ringBg: MP5.composer })}<span>Gemini 4 Neon · Max</span>${ic('chev-down', 'xs mu')}</span>
          </div>
        </div>`,
        { w: 460, h: 310 },
      ),
    },
  ],
});
