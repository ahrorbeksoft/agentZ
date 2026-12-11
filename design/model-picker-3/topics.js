// Model picker round 3: unified single-popover picker (t3-clawd & t3code).

// 1. Overall popover layout.
TOPICS.push({
  id: 'layout',
  section: 'Popover shape',
  title: 'Unified popover layout',
  size: 'wide',
  rec: 'A',
  now: 'Two floating menus side by side (agents/favorites on the left, models + search + Effort + switches on the right) plus a third floating Effort submenu. Separate menus invite diagonal mouse misses and take up a lot of width.',
  issues: [
    'Two/three separate floating popovers feel fragmented compared to one cohesive card.',
    'Effort still needs a third floating submenu.',
  ],
  options: [
    {
      key: 'A',
      name: 't3-clawd compact card: top icon tabs + search + models + inline Effort bar',
      from: 'rohit3a/t3-clawd model-picker.gif',
      desc: 'One compact ~360 px popover: top bar holds ★ Favorites and each agent/account icon (with tiny usage bar underneath and active account label at the right), full-width Search models… directly below, scrollable model list with ⌘1–⌘4 jump badges and hover stars, an inline Effort segmented strip, and a compact footer bar for Fast mode, Ultracode, and Manage Models….',
      good: 'Zero cascading submenus, zero hover traps, one-click Effort, super compact footprint.',
      cost: 'Multi-account names live in the active-tab header / tooltips rather than a full vertical list.',
      mock: () => mp3Scene(
        mp3Popover(
          mp3TopBar({ selected: 'claude', mode: 'per-account', usageBars: true })
          + mp3Search({ accent: '#d97757' })
          + mp3ModelsList({ items: MP3_CLAUDE_MODELS, hlIndex: 0, starHoverIndex: 1 })
          + mp3EffortBar({ style: 'segmented', model: 'Opus 5.5', level: 'High', accent: '#d97757' })
          + mp3Footer({ kind: 'pills' }),
          { w: 364 },
        ),
        { h: 480 },
      ),
    },
    {
      key: 'B',
      name: 't3code 3-column card: left icon rail + models + docked Effort column',
      from: 't3code ModelPickerContent + ModelPickerSidebar',
      desc: 'One ~510 px popover: narrow 44 px icon rail on the left (★ Favorites, each agent/account with usage bar, Settings at bottom), search + scrollable models in the middle, and a dedicated Effort column on the right with full vertical level names.',
      good: 'Effort levels never abbreviate; familiar t3code shape; zero floating submenus.',
      cost: 'Wider card (~510 px) and still uses icons for accounts.',
      mock: () => mp3Scene(
        mp3Popover(
          `<div class="row" style="align-items:stretch">
            ${mp3LeftRail({ selected: 'claude' })}
            <div class="col grow" style="min-width:0">
              ${mp3Search({ accent: '#74ade8' })}
              ${mp3ModelsList({ items: MP3_CLAUDE_MODELS, hlIndex: 0, starHoverIndex: 1 })}
            </div>
            ${mp3EffortColumn({ model: 'Opus 5.5', level: 'High' })}
          </div>`
          + mp3Footer({ kind: 'segmented-speed', showManage: false }),
          { w: 516 },
        ),
        { h: 410 },
      ),
    },
    {
      key: 'C',
      name: 'Two-column split: named agent/account list + t3-clawd models & inline Effort',
      from: 't3-clawd + agentZ named accounts',
      desc: 'One unified ~530 px popover: left column (~192 px) keeps full readable account names and usage % (★ Favorites, Antigravity 100%, Claude 15%, alex.work@gmail.com 4%, …), while the right column holds search, scrollable models, inline Effort bar, and compact footer pills.',
      good: 'Readable account names and exact % at a glance, PLUS one-click inline Effort and zero hover traps.',
      cost: 'Widest option (~530 px).',
      mock: () => mp3Scene(
        mp3Popover(
          `<div class="row" style="align-items:stretch">
            ${mp3NamedSidebar({ selected: 'devin:work', w: 192 })}
            <div class="col grow" style="min-width:0">
              ${mp3Search({ accent: '#74ade8' })}
              ${mp3ModelsList({ items: MP3_DEVIN_MODELS, hlIndex: 0, showAgent: false, scrollable: true })}
              ${mp3EffortBar({ style: 'segmented', model: 'Claude Opus 5.5', level: 'High' })}
              ${mp3Footer({ kind: 'pills', showManage: false })}
            </div>
          </div>`,
          { w: 536 },
        ),
        { h: 455, chipAgent: 'devin', chipLabel: 'Claude Opus 5.5 · High' },
      ),
    },
    {
      key: 'D',
      name: 'Ultra-compact t3-clawd: top icon tabs + models + single compact footer bar',
      from: 't3-clawd slim variant',
      desc: 'Same top icon tabs, search, and models as A, but folds Effort into a compact “Effort · High ⌄” pill on the bottom toolbar beside Fast mode and Ultracode so the popover stays shorter.',
      good: 'Shortest vertical height; leaves maximum room for long model lists.',
      cost: 'Changing Effort takes two clicks instead of one.',
      mock: () => mp3Scene(
        mp3Popover(
          mp3TopBar({ selected: 'claude', mode: 'per-account', usageBars: true })
          + mp3Search({ accent: '#d97757' })
          + mp3ModelsList({ items: MP3_CLAUDE_MODELS, hlIndex: 0, showMore: true })
          + mp3Footer({ kind: 'compact-effort' }),
          { w: 356 },
        ),
        { h: 420 },
      ),
    },
  ],
});

// 2. Multi-account agents & usage in the top bar / rail.
TOPICS.push({
  id: 'accounts-bar',
  section: 'Agents & usage',
  title: 'Multiple accounts and usage in the tab bar',
  size: 'wide',
  rec: 'A',
  now: 'Each account of a multi-account agent (like three Devin accounts) has its own colored badge and usage percentage (4%, 3%, Dec 13).',
  issues: [
    'Icon-only tabs need a clear way to show which account is which and how much quota is left.',
  ],
  options: [
    {
      key: 'A',
      name: 'One icon per account + usage bar underneath + active account label on right',
      from: 't3code ProviderInstanceIcon + usage bar',
      desc: 'Every account gets its own colored icon button in the top bar with a 2.5 px usage bar underneath (green normally, red under 10%, dimmed when empty). The right side of the top bar names the selected account and its exact % (“alex.work · 4%”); hovering any other icon shows its full tooltip.',
      good: 'One click to any account; compact top bar; exact account name & % always visible for the open tab.',
      cost: 'Reading exact % on unselected accounts requires hovering or reading the tiny bar.',
      mock: () => mp3Scene(
        mp3Popover(
          mp3TopBar({ selected: 'devin:work', mode: 'per-account', usageBars: true, activeMeta: true })
          + mp3Search({ accent: '#45a86b' })
          + mp3ModelsList({ items: MP3_DEVIN_MODELS, hlIndex: 0, scrollable: true })
          + mp3EffortBar({ style: 'segmented', model: 'Claude Opus 5.5', level: 'High', accent: '#45a86b' })
          + mp3Footer({ kind: 'pills' }),
          { w: 376 },
        ),
        { h: 485, chipAgent: 'devin', chipLabel: 'Claude Opus 5.5 · High' },
      ),
    },
    {
      key: 'B',
      name: 'Agent icons on top; account pills only when a multi-account agent is active',
      from: 'nested sub-tabs',
      desc: 'The top bar shows one icon per agent (★, Antigravity, Claude, Devin). Selecting Devin reveals a slim second row of account pills (“● alex.work 4%”, “● alex.personal 3%”, “● alex.side Dec 13”) with color dots and exact usage.',
      good: 'Top bar stays tiny even with 5+ accounts; every account’s name and % is readable when you pick Devin.',
      cost: 'Two clicks to reach a specific Devin account; adds a second header row for Devin.',
      mock: () => mp3Scene(
        mp3Popover(
          mp3TopBar({ selected: 'devin', mode: 'agent-only', usageBars: true, activeMeta: true })
          + mp3Search({ accent: '#45a86b' })
          + mp3ModelsList({ items: MP3_DEVIN_MODELS.slice(0, 4), hlIndex: 0 })
          + mp3EffortBar({ style: 'segmented', model: 'Claude Opus 5.5', level: 'High', accent: '#45a86b' })
          + mp3Footer({ kind: 'pills' }),
          { w: 386 },
        ),
        { h: 495, chipAgent: 'devin', chipLabel: 'Claude Opus 5.5 · High' },
      ),
    },
    {
      key: 'C',
      name: 'Icon + exact % pill on every tab',
      from: 'dashboard tabs',
      desc: 'Each tab in the top bar shows the agent/account icon with its remaining % right beside it (“100%”, “15%”, “4%”, “3%”, “Dec 13”). Full email appears on hover.',
      good: 'Every single account’s exact quota is visible at a glance in one row.',
      cost: 'Top bar scrolls horizontally if you have many agents/accounts.',
      mock: () => mp3Scene(
        mp3Popover(
          mp3TopBar({ selected: 'devin:work', mode: 'usage-pills', activeMeta: false })
          + mp3Search({ accent: '#45a86b' })
          + mp3ModelsList({ items: MP3_DEVIN_MODELS, hlIndex: 0, scrollable: true })
          + mp3EffortBar({ style: 'segmented', model: 'Claude Opus 5.5', level: 'High', accent: '#45a86b' })
          + mp3Footer({ kind: 'pills' }),
          { w: 400 },
        ),
        { h: 485, chipAgent: 'devin', chipLabel: 'Claude Opus 5.5 · High' },
      ),
    },
  ],
});

// 3. Effort / Reasoning control style.
TOPICS.push({
  id: 'effort-style',
  section: 'Bottom controls',
  title: 'Effort control style',
  size: 'medium',
  rec: 'A',
  now: 'Effort is a row (“Effort   High ›”) at the bottom of the models menu that opens a third floating submenu.',
  options: [
    {
      key: 'A',
      name: 'Segmented pill bar with header (“Effort   Opus 5.5”)',
      from: 't3-clawd model-picker.gif',
      desc: 'A quiet “Effort” + active model header above a full-width rounded segmented track (Low · Medium · High · Xhigh · Max). One click switches effort with immediate highlight.',
      good: 'Matches t3-clawd’s calm visual rhythm; big clear click targets; zero submenu.',
      cost: 'Takes ~56 px of vertical height when the agent offers Effort.',
      mock: () => csFrame(
        `<div class="row" style="height:100%;align-items:center;justify-content:center">${mp3Popover(
          mp3ModelsList({ items: MP3_CLAUDE_MODELS.slice(0, 3), hlIndex: 0 })
          + mp3EffortBar({ style: 'segmented', model: 'Opus 5.5', level: 'High', accent: '#d97757' })
          + mp3Footer({ kind: 'pills' }),
          { w: 364 },
        )}</div>`,
        { w: 430, h: 270, pad: '10px' },
      ),
    },
    {
      key: 'B',
      name: 'Single-row inline segmented bar (“Effort  [Low|Med|High|Max]”)',
      from: 'macOS / Zed compact inspector',
      desc: 'Puts “Effort” on the left and the compact segmented pill bar on the right of the same 38 px row.',
      good: 'Saves ~20 px of vertical height while keeping one-click effort switching.',
      cost: 'Tighter when an agent has 6 effort levels (Default through Max).',
      mock: () => csFrame(
        `<div class="row" style="height:100%;align-items:center;justify-content:center">${mp3Popover(
          mp3ModelsList({ items: MP3_CLAUDE_MODELS.slice(0, 3), hlIndex: 0 })
          + mp3EffortBar({ style: 'inline-row', level: 'High', accent: '#d97757' })
          + mp3Footer({ kind: 'pills' }),
          { w: 364 },
        )}</div>`,
        { w: 430, h: 250, pad: '10px' },
      ),
    },
    {
      key: 'C',
      name: 'Docked vertical column on the right (t3code)',
      from: 't3code ComposerModelEffort',
      desc: 'Lists every effort level vertically in a dedicated column beside the models list, with a checkmark on the current level.',
      good: 'Handles 6+ long level names (“Default”, “Extra High”) with zero crowding.',
      cost: 'Adds ~145 px of width to the popover.',
      mock: () => csFrame(
        `<div class="row" style="height:100%;align-items:center;justify-content:center">${mp3Popover(
          `<div class="row" style="align-items:stretch"><div class="col grow" style="min-width:0">${mp3ModelsList({ items: MP3_CLAUDE_MODELS, hlIndex: 0 })}</div>${mp3EffortColumn({ model: 'Opus 5.5', level: 'High' })}</div>`,
          { w: 450 },
        )}</div>`,
        { w: 500, h: 240, pad: '10px' },
      ),
    },
  ],
});

// 4. Bottom toolbar (Fast mode, Ultracode, Manage Models…).
TOPICS.push({
  id: 'footer-bar',
  section: 'Bottom controls',
  title: 'Bottom toolbar (Fast mode, Ultracode, Manage)',
  size: 'medium',
  rec: 'A',
  now: 'Plain switch rows (“Fast mode”, “Ultracode”) stacked above a divider and “Manage Models…”.',
  options: [
    {
      key: 'A',
      name: 'Compact toggle pills on left, “Manage…” on right (no bolt)',
      from: 't3-clawd footer, plain labels',
      desc: 'One slim 40 px footer strip: clickable toggle pills (“Fast mode”, “Ultracode” — highlighted when on, no lightning bolt icon) on the left, and “⚙ Manage…” on the right.',
      good: 'Replaces 3–4 stacked rows with one sleek toolbar; matches t3-clawd’s density.',
      cost: 'On/off state is shown by pill tint/border rather than a sliding switch.',
      mock: () => csFrame(
        `<div class="row" style="height:100%;align-items:center;justify-content:center">${mp3Popover(
          mp3EffortBar({ style: 'segmented', model: 'Opus 5.5', level: 'High', accent: '#d97757' })
          + mp3Footer({ kind: 'pills', fast: true, ultracode: false }),
          { w: 364 },
        )}</div>`,
        { w: 430, h: 170, pad: '10px' },
      ),
    },
    {
      key: 'B',
      name: '“[Standard | Fast]” pill pair + “[Ultracode]” pill + “Manage…”',
      from: 't3-clawd exact footer (no bolt)',
      desc: 'Matches t3-clawd’s footer bar directly (without the bolt icon before Fast): a two-segment “Standard | Fast” pill, an “Ultracode” toggle pill, and “⚙ Manage…” at the right.',
      good: 'Makes Standard vs Fast completely explicit at a glance, just like t3-clawd.',
      cost: 'Takes slightly more horizontal width than a single Fast mode pill.',
      mock: () => csFrame(
        `<div class="row" style="height:100%;align-items:center;justify-content:center">${mp3Popover(
          mp3EffortBar({ style: 'segmented', model: 'Opus 5.5', level: 'High', accent: '#d97757' })
          + mp3Footer({ kind: 'segmented-speed', fast: false, ultracode: true }),
          { w: 380 },
        )}</div>`,
        { w: 430, h: 170, pad: '10px' },
      ),
    },
    {
      key: 'C',
      name: 'Stacked switch rows below the Effort bar',
      from: 'agentZ today',
      desc: 'Keeps full-width rows with real toggle switches (“Fast mode”, “Ultracode”) and “Manage Models…” below a divider.',
      good: 'Unmistakable toggle switches; scales cleanly if an agent has 3+ extra settings.',
      cost: 'Adds ~95 px of height to the popover.',
      mock: () => csFrame(
        `<div class="row" style="height:100%;align-items:center;justify-content:center">${mp3Popover(
          mp3EffortBar({ style: 'segmented', model: 'Opus 5.5', level: 'High', accent: '#d97757' })
          + mp3Footer({ kind: 'switches', fast: false, ultracode: false }),
          { w: 364 },
        )}</div>`,
        { w: 430, h: 230, pad: '10px' },
      ),
    },
  ],
});

// 5. Search scope & initial tab.
TOPICS.push({
  id: 'search-scope',
  section: 'Search & favorites',
  title: 'Initial tab and search scope',
  size: 'wide',
  rec: 'A',
  now: 'Opening the picker shows the current agent’s models with search scoped only to that agent.',
  options: [
    {
      key: 'A',
      name: 'Open on current agent; typing searches across all agents',
      from: 't3code + current-agent focus',
      desc: 'Clicking the chip opens directly on the current thread’s agent/account tab (so its models and Effort are right in front of you; ★ Favorites is the first tab one click away, and ⌘1–⌘9 still work globally). Typing in “Search models…” immediately searches every agent & account at once, showing each match’s icon and account name.',
      good: 'Best of both worlds: Effort & current agent’s models on open, plus instant cross-agent search when you type.',
      cost: 'Typing “opus” shows matches from multiple agents (distinguished by their badge & muted account label).',
      mock: () => mp3Scene(
        mp3Popover(
          mp3TopBar({ selected: 'claude', mode: 'per-account', usageBars: true })
          + mp3Search({ query: 'opus', accent: '#74ade8' })
          + mp3ModelsList({
            items: [
              { name: 'Opus 5.5', agent: 'claude', current: true, fav: true, sub: 'Claude Agent' },
              { name: 'Claude Opus 5.5', agent: 'devin', account: 'work', fav: true, sub: 'alex.work' },
              { name: 'Claude Opus 5.5', agent: 'devin', account: 'personal', sub: 'alex.personal' },
              { name: 'Claude Opus 5.5', agent: 'antigravity', sub: 'Antigravity' },
            ],
            hlIndex: 0,
            query: 'opus',
          })
          + mp3EffortBar({ style: 'segmented', model: 'Opus 5.5', level: 'High' })
          + mp3Footer({ kind: 'pills' }),
          { w: 376 },
        ),
        { h: 480 },
      ),
    },
    {
      key: 'B',
      name: 'Open on ★ Favorites when you have favorites; typing searches all agents',
      from: 't3code & t3-clawd default',
      desc: 'When you have starred favorites, opening the picker lands on the ★ Favorites tab (with ⌘1–⌘9 jump keys right beside them). Click any agent tab to browse its models, or start typing to search across every agent.',
      good: 'Fastest access to your daily-driver models across agents.',
      cost: 'One extra click on the agent tab when you want a non-favorite model on the current agent.',
      mock: () => mp3Scene(
        mp3Popover(
          mp3TopBar({ selected: 'favorites', mode: 'per-account', usageBars: true })
          + mp3Search({ accent: '#74ade8' })
          + mp3ModelsList({ items: MP3_FAV_MODELS, hlIndex: 0 })
          + mp3EffortBar({ style: 'segmented', model: 'Opus 5.5', level: 'High' })
          + mp3Footer({ kind: 'pills' }),
          { w: 376 },
        ),
        { h: 480 },
      ),
    },
    {
      key: 'C',
      name: 'Open on current agent; typing filters only the selected tab',
      from: 'strict per-tab filtering',
      desc: 'Search strictly filters whichever tab is active (★ Favorites or the selected agent/account) and never mixes in other agents.',
      good: 'Never accidentally switches agents from a search result.',
      cost: 'To search another agent’s models you click its tab first.',
      mock: () => mp3Scene(
        mp3Popover(
          mp3TopBar({ selected: 'devin:work', mode: 'per-account', usageBars: true })
          + mp3Search({ query: 'swe', accent: '#45a86b' })
          + mp3ModelsList({
            items: [
              { name: 'SWE-2.1', agent: 'devin', account: 'work', fav: true },
              { name: 'SWE-2 Flash', agent: 'devin', account: 'work' },
            ],
            hlIndex: 0,
            query: 'swe',
          })
          + mp3EffortBar({ style: 'segmented', model: 'SWE-2.1', level: 'High', accent: '#45a86b' })
          + mp3Footer({ kind: 'pills' }),
          { w: 376 },
        ),
        { h: 430, chipAgent: 'devin', chipLabel: 'SWE-2.1 · High' },
      ),
    },
  ],
});
