// Model picker round 2: six refinements from real use of the cascading picker and
// the turn header / reply footer.

// 1. Account rows in the first menu.
TOPICS.push({
  id: 'accounts',
  section: 'Model picker',
  title: 'Account rows in the first menu',
  size: 'wide',
  rec: 'A',
  now: 'Multi-account rows repeat the agent’s name before the account (“Devin · ahrorbeksoft@g…”) even though the colored badge already carries the agent’s logo. That wastes ~45 px and truncates every email.',
  nowImg: 'img/now-picker.jpg',
  issues: [
    '“Devin · ” repeats what the colored logo badge already says.',
    'Email-named accounts truncate early (“ahrorbeksoft@g…”, “alkimyogar1@g…”).',
  ],
  options: [
    {
      key: 'A',
      name: 'Account name only',
      from: 'user request',
      desc: 'When a row is an account of a multi-account agent, drop the “Agent · ” prefix and show only the account’s name (or email). The colored badge carries the agent’s logo; single-account agents still show their agent name (“Google Antigravity”, “Claude Agent”). Hover tooltip can still show “Devin · alex.work@gmail.com”.',
      good: 'Full account names read cleanly without widening the menu; zero repeated prefix.',
      cost: 'If you have two different multi-account agents, you tell them apart by their logo badge.',
      mock: () => mp2Scene(
        mp2FirstMenu({ hl: 'devin:work', accountFormat: 'only', w: 242 })
        + mp2ModelsMenu({
          w: 256,
          models: MP2_LONG_MODELS.slice(0, 7),
          current: 'Claude Opus 5.5',
          hl: 'SWE-2.1',
          maxListH: 196,
          effort: 'segmented',
          ultracode: false,
        }),
        { h: 430 },
      ),
    },
    {
      key: 'B',
      name: 'Account name only, grouped under an agent heading',
      from: 'macOS / Zed menu sections',
      desc: 'Same account-only rows, separated under a quiet agent subheading (“Devin”) with a hairline rule above it. Single-account agents stay flat on top.',
      good: 'Zero width lost on the rows, and the agent is still named in text even for unfamiliar logos.',
      cost: 'Adds a heading row and divider per multi-account agent.',
      mock: () => mp2Scene(
        mp2FirstMenu({ hl: 'devin:work', accountFormat: 'grouped', w: 242 })
        + mp2ModelsMenu({
          w: 256,
          models: MP2_LONG_MODELS.slice(0, 7),
          current: 'Claude Opus 5.5',
          hl: 'SWE-2.1',
          maxListH: 196,
          effort: 'segmented',
          ultracode: false,
        }),
        { h: 430 },
      ),
    },
    {
      key: 'C',
      name: 'Account name only, short email handle',
      from: 'new',
      desc: 'For email-named accounts with no custom label, show only the handle before “@” (“alex.work”, “alex.personal”, “alex.side”) when unique among that agent’s accounts; full email on hover.',
      good: 'First menu stays narrow (~210 px) and nothing ever truncates.',
      cost: 'Two accounts with the same local part on different domains would still need the full email.',
      mock: () => mp2Scene(
        mp2FirstMenu({
          hl: 'devin:work',
          accountFormat: 'short',
          w: 214,
          tip: csTip('Devin · alex.work@gmail.com', 'left:12px;top:92px'),
        })
        + mp2ModelsMenu({
          w: 256,
          models: MP2_LONG_MODELS.slice(0, 7),
          current: 'Claude Opus 5.5',
          hl: 'SWE-2.1',
          maxListH: 196,
          effort: 'segmented',
          ultracode: false,
        }),
        { h: 430 },
      ),
    },
  ],
});

// 2. Search moved to the models menu.
TOPICS.push({
  id: 'search',
  section: 'Model picker',
  title: 'Search in the models menu',
  size: 'wide',
  rec: 'A',
  now: '“Search models…” sits pinned at the top of the first menu (which only lists 5 agents/accounts), while the models menu beside it has no search even when an agent offers dozens of models.',
  nowImg: 'img/now-picker.jpg',
  issues: [
    'Search chrome sits over a 5-row agent list where it is rarely needed.',
    'Once you hover into an agent with 20+ models, there is no local search in that list.',
  ],
  options: [
    {
      key: 'A',
      name: 'Pinned search at top of the models menu',
      from: 'user request',
      desc: 'Remove search from the first menu completely. The models menu opens with a pinned “Search models…” field at top that filters that agent/account’s models (fuzzy match, highlighted letters). Opening the picker opens the current agent’s models menu right away with search focused, so you can type immediately or arrow/hover the first menu to switch agents.',
      good: 'First menu becomes short and clean; search lives directly over the list it filters.',
      cost: 'To search another agent’s models you hover or arrow to that agent first.',
      mock: () => mp2Scene(
        mp2FirstMenu({ hl: 'devin:work', accountFormat: 'only', w: 238 })
        + mp2ModelsMenu({
          w: 266,
          search: true,
          searchQuery: 'son',
          models: ['Claude Sonnet 5.5 (Extended Context)'],
          current: '',
          hl: 'Claude Sonnet 5.5 (Extended Context)',
          effort: 'segmented',
          ultracode: false,
        }),
        { h: 390 },
      ),
    },
    {
      key: 'B',
      name: 'Show search only when an agent has many models (8+)',
      from: 'Zed’s adaptive pickers',
      desc: 'No search in the first menu. Short model lists (like Claude Agent’s 4 models) stay compact with no search bar; long model lists (8+ models, e.g., Devin or OpenCode) show the pinned “Search models…” bar at top.',
      good: 'Short agents like Claude stay minimal and uncluttered; long agents still get instant search.',
      cost: 'The models menu header appears/disappears as you hover between short and long agents.',
      mock: () => csFrame(`
        <div class="row" style="height:100%;align-items:flex-end;justify-content:space-around;padding-bottom:18px;gap:14px">
          <div class="col g1">
            <div class="xs" style="color:var(--ph);padding-left:4px">Short list (4 models) — no search bar</div>
            ${mp2ModelsMenu({ w: 238, search: false, models: MP2_CLAUDE_MODELS, current: 'Opus 5.5', hl: 'Opus 5.5', effort: 'segmented' })}
          </div>
          <div class="col g1">
            <div class="xs" style="color:var(--ph);padding-left:4px">Long list (12 models) — pinned search</div>
            ${mp2ModelsMenu({ w: 266, search: true, searchQuery: '', models: MP2_LONG_MODELS.slice(0, 7), current: 'Claude Opus 5.5', maxListH: 184, effort: 'segmented', ultracode: false })}
          </div>
        </div>
      `, { w: 720, h: 430, pad: '10px 18px' }),
    },
    {
      key: 'C',
      name: 'Pinned search in models menu, with “Other agents” below',
      from: 't3code / Spotlight fallback',
      desc: 'Same pinned search at the top of the models menu: typing filters the open agent first, and also shows matching models from other agents below a subtle “Other agents” heading with their icons.',
      good: 'Keeps the clean first menu AND lets you jump to any model on any agent by typing.',
      cost: 'Results mix agents when you type a common word like “opus” or “claude”.',
      mock: () => mp2Scene(
        mp2FirstMenu({ hl: 'claude', accountFormat: 'only', w: 238 })
        + mp2ModelsMenu({
          w: 274,
          search: true,
          searchQuery: 'opus',
          models: ['Opus 5.5'],
          current: 'Opus 5.5',
          hl: 'Opus 5.5',
          otherMatches: [
            { agent: 'devin', account: 'work', model: 'Claude Opus 5.5', label: 'alex.work' },
            { agent: 'antigravity', model: 'Claude Opus 5.5', label: 'Antigravity' },
          ],
          effort: 'segmented',
        }),
        { h: 410 },
      ),
    },
    {
      key: 'D',
      name: 'Type-to-filter strip on demand (no resting input)',
      from: 'macOS type-to-select',
      desc: 'Neither menu shows a search box until you start typing. As soon as you press a key, a slim “Filter: …” strip appears at the top of the models menu and narrows its list.',
      good: 'Absolute minimum height and visual chrome at rest.',
      cost: 'No visual cue that search exists; mouse-only users won’t discover it.',
      mock: () => mp2Scene(
        mp2FirstMenu({ hl: 'devin:work', accountFormat: 'only', w: 238 })
        + mp2ModelsMenu({
          w: 266,
          search: true,
          searchStrip: true,
          searchQuery: 'swe',
          models: ['SWE-2.1', 'SWE-2', 'SWE-2 Flash'],
          current: '',
          hl: 'SWE-2.1',
          effort: 'segmented',
          ultracode: false,
        }),
        { h: 390 },
      ),
    },
  ],
});

// 3. Models list width & scrolling.
TOPICS.push({
  id: 'models-sizing',
  section: 'Model picker',
  title: 'Models list max-width and scrolling',
  size: 'wide',
  rec: 'A',
  now: 'The models menu is a fixed 210 px wide and puts models, Speed, toggles, and Manage Models… inside one scroll box. Long model lists push the bottom controls out of view, and longer model names clip early.',
  nowImg: 'img/now-models-menu.png',
  issues: [
    'With 15–30 models, Effort, Speed, and Manage Models… scroll off the bottom.',
    '210 px clips common names like “Claude Sonnet 5.5 (Extended…)” or “deepseek/deepseek-r1…”.',
  ],
  options: [
    {
      key: 'A',
      name: 'Pinned search & footer, scrolling model list, 220–280 px max-width',
      from: 'user request',
      desc: 'Search stays fixed at top, only the model rows scroll (max-height ~210 px, ~7–8 visible rows), and Effort / Speed / toggles / Manage Models… stay pinned at the bottom. Menu width adapts to content between 220 px and a 280 px max-width, truncating longer names with a tooltip.',
      good: 'Effort, Speed, and Manage Models… are always reachable even with 40 models; balanced width fits most names cleanly.',
      cost: 'Very long provider/model IDs still ellipsize past 280 px.',
      mock: () => mp2Scene(
        mp2FirstMenu({ hl: 'devin:work', accountFormat: 'only', w: 236 })
        + mp2ModelsMenu({
          w: 278,
          search: true,
          models: MP2_LONG_MODELS,
          current: 'Claude Opus 5.5',
          hl: 'Claude Sonnet 5.5 (Extended Context)',
          maxListH: 196,
          effort: 'segmented',
          ultracode: false,
          widthNote: '<div style="position:absolute;top:5px;right:8px;font-size:10px;color:var(--ph)">max 280 px</div>',
        }),
        { h: 450 },
      ),
    },
    {
      key: 'B',
      name: 'Compact 236 px cap, pinned search & footer',
      from: 'current width, slightly widened',
      desc: 'Same independently scrolling model list with pinned search and pinned bottom controls, capped tighter at 236 px max-width so the two cascading menus take less horizontal room.',
      good: 'Stays tidy on narrower windows and never crowds the right edge.',
      cost: 'Longer model names clip earlier.',
      mock: () => mp2Scene(
        mp2FirstMenu({ hl: 'devin:work', accountFormat: 'only', w: 236 })
        + mp2ModelsMenu({
          w: 236,
          search: true,
          models: MP2_LONG_MODELS,
          current: 'Claude Opus 5.5',
          hl: 'Claude Sonnet 5.5 (Extended Context)',
          maxListH: 196,
          effort: 'segmented',
          ultracode: false,
          widthNote: '<div style="position:absolute;top:5px;right:8px;font-size:10px;color:var(--ph)">max 236 px</div>',
        }),
        { h: 450 },
      ),
    },
    {
      key: 'C',
      name: 'Roomy 320 px max-width, pinned search & footer',
      from: 't3code’s wider model list',
      desc: 'Allows the models menu to grow up to 320 px max-width when an agent has long provider-prefixed model names, while keeping the scrolling model region and pinned header/footer.',
      good: 'Almost no model name ever truncates.',
      cost: 'Two menus side by side span ~560 px across the composer.',
      mock: () => mp2Scene(
        mp2FirstMenu({ hl: 'devin:work', accountFormat: 'only', w: 236 })
        + mp2ModelsMenu({
          w: 320,
          search: true,
          models: MP2_LONG_MODELS,
          current: 'Claude Opus 5.5',
          hl: 'deepseek/deepseek-r1-0528:free',
          maxListH: 196,
          effort: 'segmented',
          ultracode: false,
          widthNote: '<div style="position:absolute;top:5px;right:8px;font-size:10px;color:var(--ph)">max 320 px</div>',
        }),
        { h: 450 },
      ),
    },
    {
      key: 'D',
      name: 'Single scroll body below search (280 px max-width)',
      from: 'current scroll behavior + pinned search',
      desc: 'Search stays fixed at top, while models and bottom settings scroll together in one container capped at 280 px wide.',
      good: 'More model rows visible at once when scrolled to top.',
      cost: 'With many models you have to scroll down past all of them to reach Effort or Manage Models….',
      mock: () => mp2Scene(
        mp2FirstMenu({ hl: 'devin:work', accountFormat: 'only', w: 236 })
        + mp2ModelsMenu({
          w: 278,
          search: true,
          models: MP2_LONG_MODELS,
          current: 'Claude Opus 5.5',
          hl: 'SWE-2.1',
          scrollAll: true,
          effort: 'segmented',
          ultracode: false,
        }),
        { h: 430 },
      ),
    },
  ],
});

// 4. Effort selection at the bottom of the models menu.
TOPICS.push({
  id: 'effort',
  section: 'Model picker',
  title: 'Effort selection at the bottom of the models menu',
  size: 'wide',
  rec: 'A',
  now: 'Hovering any model opens a 3rd floating “Effort” menu beside it, and every model row carries a “›” chevron. That creates three cascading menus across the screen.',
  nowImg: 'img/now-picker.jpg',
  issues: [
    'Every model row has a “›” chevron and spawns a 3rd menu on hover.',
    'Easy to accidentally close or cross menus when aiming for Effort.',
  ],
  options: [
    {
      key: 'A',
      name: 'Inline segmented bar at the bottom',
      from: 'Codex / t3code effort strip',
      desc: 'No 3rd menu and no “›” chevrons on model rows. A compact segmented Effort bar sits right above Speed in the pinned bottom section (shortening “Default” → “Auto” and “Medium” → “Med” when 5+ levels appear so all fit cleanly). One click changes effort immediately; clicking a model selects it with the chosen effort.',
      good: 'Two menus max; every effort level is visible and one click away.',
      cost: 'Needs short labels (“Med”) when an agent exposes 6 levels.',
      mock: () => mp2Scene(
        mp2FirstMenu({ hl: 'claude', accountFormat: 'only', w: 236 })
        + mp2ModelsMenu({
          w: 274,
          search: true,
          models: MP2_CLAUDE_MODELS,
          current: 'Opus 5.5',
          hl: 'Sonnet 5.5',
          starHover: 'Sonnet 5.5',
          effort: 'segmented',
          effortLevel: 'High',
        }),
        { h: 430 },
      ),
    },
    {
      key: 'B',
      name: 'Selection row with submenu (“Effort   High ›”)',
      from: 'macOS menu row, matching Speed',
      desc: 'Model rows drop their “›” chevron. At the bottom of the models menu, “Effort   High ›” sits right above “Speed   Standard ›” in the exact same row style, opening the small Effort list only when you hover/click Effort.',
      good: 'Full level names never abbreviate; handles any number of levels; super clean and consistent with Speed.',
      cost: 'Still uses a small 3rd popup when changing Effort (only on that one row).',
      mock: () => mp2Scene(
        mp2FirstMenu({ hl: 'claude', accountFormat: 'only', w: 232 })
        + mp2ModelsMenu({
          w: 248,
          search: true,
          models: MP2_CLAUDE_MODELS,
          current: 'Opus 5.5',
          effort: 'row',
          effortLevel: 'High',
          effortOpen: true,
        })
        + mp2SmallSubmenu('Effort', MP2_EFFORT_LEVELS, { current: 'High', w: 132, marginTop: 112 }),
        { h: 430 },
      ),
    },
    {
      key: 'C',
      name: 'Wrapping pill chips at the bottom',
      from: 'new',
      desc: 'A quiet “Effort” label followed by clickable rounded chips using full names (“Default”, “Low”, “Medium”, “High”, “Xhigh”, “Max”), wrapping neatly to a second line when there are many levels. Zero third menu.',
      good: 'Full names, one click, zero submenu, works cleanly at any menu width.',
      cost: 'Takes two lines of height when an agent has 5–6 effort levels.',
      mock: () => mp2Scene(
        mp2FirstMenu({ hl: 'claude', accountFormat: 'only', w: 236 })
        + mp2ModelsMenu({
          w: 266,
          search: true,
          models: MP2_CLAUDE_MODELS,
          current: 'Opus 5.5',
          hl: 'Opus 5.5',
          effort: 'chips',
          effortLevel: 'High',
        }),
        { h: 450 },
      ),
    },
    {
      key: 'D',
      name: 'Single-row inline stepper (“Effort   ‹ High ›”)',
      from: 'compact inline stepper',
      desc: 'One compact row at the bottom: “Effort” on the left, “‹ High ›” step buttons on the right. Clicking ‹ / › steps through levels in place without opening any submenu.',
      good: 'Smallest footprint (one row) and never spawns a 3rd menu.',
      cost: 'Stepping from Default to Max takes several clicks.',
      mock: () => mp2Scene(
        mp2FirstMenu({ hl: 'claude', accountFormat: 'only', w: 236 })
        + mp2ModelsMenu({
          w: 256,
          search: true,
          models: MP2_CLAUDE_MODELS,
          current: 'Opus 5.5',
          hl: 'Opus 5.5',
          effort: 'stepper',
          effortLevel: 'High',
        }),
        { h: 410 },
      ),
    },
  ],
});

// 5. Speed row without the bolt icon (and bottom settings).
TOPICS.push({
  id: 'settings-rows',
  section: 'Model picker',
  title: 'Speed row and bottom settings',
  size: 'medium',
  rec: 'A',
  now: '“⚡ Speed   Standard ›” has a lightning bolt before Speed, while “Ultracode” right beneath it has no icon — pushing Speed out of alignment with the rest of the menu.',
  nowImg: 'img/now-models-menu.png',
  issues: [
    'The bolt icon before “Speed” misaligns it against “Ultracode” and the model rows.',
  ],
  options: [
    {
      key: 'A',
      name: 'Plain “Speed” row, no bolt icon',
      from: 'user request',
      desc: 'Remove the bolt before “Speed” (and inside its Standard / Fast submenu). “Speed” and “Ultracode” share the exact same left margin as the models; “Manage Models…” keeps its quiet gear icon below the divider.',
      good: 'Clean vertical alignment across every setting row; keeps Standard / Fast explicit.',
      cost: 'Changing Speed still uses a tiny 2-item submenu.',
      mock: () => csFrame(`
        <div class="row" style="height:100%;align-items:center;justify-content:center;gap:6px">
          ${mp2ModelsMenu({ w: 258, search: true, models: MP2_CLAUDE_MODELS, current: 'Opus 5.5', effort: 'segmented', speedKind: 'plain-row', speedOpen: true })}
          ${mp2SmallSubmenu('Speed', ['Standard', 'Fast'], { current: 'Standard', w: 126, marginTop: 170 })}
        </div>
      `, { w: 460, h: 370, pad: '10px 14px' }),
    },
    {
      key: 'B',
      name: 'Plain “Fast mode” switch (no icon, no submenu)',
      from: 'matching Ultracode’s switch row',
      desc: 'Remove the bolt and turn Speed into a plain “Fast mode” switch row, matching “Ultracode” directly underneath it. One click toggles Fast mode on or off without any submenu.',
      good: 'Consistent with every other on/off setting; one click instead of hover + click.',
      cost: 'Says “Fast mode” off/on instead of naming “Standard”.',
      mock: () => csFrame(`
        <div class="row" style="height:100%;align-items:center;justify-content:center">
          ${mp2ModelsMenu({ w: 258, search: true, models: MP2_CLAUDE_MODELS, current: 'Opus 5.5', effort: 'segmented', speedKind: 'toggle', speedFast: false })}
        </div>
      `, { w: 420, h: 370, pad: '10px 14px' }),
    },
    {
      key: 'C',
      name: 'No leading icons anywhere in the models menu',
      from: 'minimal text-only menu',
      desc: 'Remove the bolt on “Speed” AND the gear icon on “Manage Models…”, so every single row in the models menu starts on one crisp left edge.',
      good: 'Maximum visual calm and uniform left margin top to bottom.',
      cost: '“Manage Models…” blends slightly more with the setting rows.',
      mock: () => csFrame(`
        <div class="row" style="height:100%;align-items:center;justify-content:center">
          ${mp2ModelsMenu({ w: 258, search: true, models: MP2_CLAUDE_MODELS, current: 'Opus 5.5', effort: 'segmented', speedKind: 'plain-row', manageIcon: false })}
        </div>
      `, { w: 420, h: 370, pad: '10px 14px' }),
    },
  ],
});

// 6. Model label on running turns and reply footers.
TOPICS.push({
  id: 'turn-model',
  section: 'Thread',
  title: 'Model label on running turns and reply footers',
  size: 'wide',
  rec: 'A',
  now: 'While a turn runs, its header puts “Gemini 4 Neon · High” at the far right of “Working for 17s”. Once it finishes, the reply footer repeats “· Gemini 4 Neon · High” after the timestamp.',
  nowImg: 'img/now-turn-model.png',
  issues: [
    'Floating model text on the right of “Working for 17s” looks cluttered and redundant with the composer chip right below.',
    'Repeating the model on every reply footer adds visual noise to the whole conversation.',
  ],
  options: [
    {
      key: 'A',
      name: 'Remove from both; show only in timestamp hover tooltip',
      from: 'user request + quiet inspection',
      desc: 'Remove the model label completely from “Working for …” and from every finished reply footer (leaving just the action icons and “23:14”). Hovering the timestamp quietly shows the model and effort in a tooltip if you ever want to check an older turn.',
      good: 'Completely clean conversation and running header, while keeping turn history inspectable on hover.',
      cost: 'Not visible at a glance without hovering the timestamp.',
      mock: () => mp2TurnScene({
        showRunningModel: false,
        showFooterModel: false,
        footerTooltip: 'Gemini 4 Neon · High',
      }),
    },
    {
      key: 'B',
      name: 'Remove completely (no text, no tooltip)',
      from: 'user request',
      desc: 'Strip the model label from both “Working for …” and reply footers everywhere, with no tooltip either. The composer chip (and agent handoff dividers) are the only places that show the model.',
      good: 'Simplest and cleanest; zero extra metadata on turns.',
      cost: 'Cannot inspect which model answered an older turn in the UI.',
      mock: () => mp2TurnScene({
        showRunningModel: false,
        showFooterModel: false,
      }),
    },
    {
      key: 'C',
      name: 'Hidden on normal turns; only show mid-turn switch divider',
      from: 't3code’s switch-only divider',
      desc: 'No model label on “Working for …” and none on reply footers. If you explicitly switch models in the middle of a running turn, keep just the subtle inline divider (“Sonnet 5.5 → Opus 5.5”) where the change happened.',
      good: 'Clean on 99% of turns, while still marking mid-turn model switches if they happen.',
      cost: 'Mid-turn switches still draw a divider line.',
      mock: () => mp2TurnScene({
        showRunningModel: false,
        showFooterModel: false,
        midTurnSwitch: true,
      }),
    },
  ],
});
