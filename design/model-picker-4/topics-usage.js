// Usage Popover topics (5–6): pool grouping & bar layout, and header / pace / footer chrome.
// Uses the user's exact real data from img/now-usage-popover.png (alexu3b@gmail.com).

TOPICS.push({
  id: 'usage-layout',
  section: 'Usage Popover',
  title: 'Usage popover layout & pool grouping',
  size: 'medium',
  rec: 'A',
  now: '<code>UsagePopover</code> flattens every pool into each row’s label (<code>5-hour · Ge…</code>, <code>Weekly · Gem…</code>, <code>Weekly · Clau…</code>) inside a narrow 140 px left column, squishing the progress bars and breaking row alignment whenever <code>~5% spare</code> stacks under <code>resets in 21h 25m</code>.',
  nowImg: 'img/now-usage-popover.png',
  issues: [
    'Pool names get chopped off into unreadable stubs (<code>Ge…</code>, <code>Gem…</code>, <code>Clau…</code>).',
    'Packing label, percentage, bar, and reset countdown onto one 420 px line squishes the progress bars to ~100 px.',
    'When a pace note (<code>~5% spare</code>) appears under the reset time, that row becomes taller and looks misaligned.',
  ],
  options: [
    {
      key: 'A',
      name: 'Grouped by pool with clean 2-line bars',
      from: 'Neutral Dark / OpenUsage',
      desc: 'Pools become clear section headings (<code>Gemini Models</code>, <code>Claude &amp; GPT</code>), so each window label is simply <code>5-hour</code> or <code>Weekly</code> — zero truncation. Each window gets a full-width <code>7 px</code> progress bar with a crisp pace tick, percentage right-aligned above, and reset countdown + pace note aligned on the same clean baseline below.',
      good: 'Zero label truncation, generous full-width bars, and rock-solid alignment whether or not a pace warning is present.',
      cost: 'Slightly taller than the squished single-row layout (~260 px vs ~185 px).',
      mock: () => mp4Stage(
        mp4UsageCard({ w: 368, layout: 'grouped-2line', chrome: 'separated' }),
        { w: 432, h: 390 },
      ),
    },
    {
      key: 'B',
      name: 'Pool tabs at top + spacious 2-line rows',
      from: 't3code / Linear segmented tabs',
      desc: 'A clean 2-tab switcher under the header (<code>Gemini Models</code> | <code>Claude &amp; GPT</code>, with a subtle red status dot on <code>Claude &amp; GPT</code> because it’s used up) shows one pool at a time with spacious 2-line bars.',
      good: 'Stays compact vertically even on accounts with 3+ pools while keeping full-width bars.',
      cost: 'Requires clicking a tab to read the other pool’s exact reset countdown.',
      mock: () => mp4Stage(
        `<div style="display:flex;flex-direction:column;gap:14px;align-items:center">
          ${mp4UsageCard({ w: 368, layout: 'pool-tabs', chrome: 'separated', activePool: 0 })}
          <div style="font-size:11.5px;color:${MP4.muted}">Red dot flags used-up Claude &amp; GPT tab without scrolling</div>
        </div>`,
        { w: 432, h: 344 },
      ),
    },
    {
      key: 'C',
      name: 'Recessed pool sub-cards matching Stats/Usage sheets',
      from: 'usage-stats-2 soft cards',
      desc: 'Each pool (<code>Gemini Models</code>, <code>Claude &amp; GPT</code>) sits inside its own subtle recessed <code>#1a1d22</code> rounded sub-card (<code>10 px</code> radius) inside the <code>#21242a</code> popover, mirroring the full Usage &amp; Stats sheet.',
      good: 'Instant visual separation between independent quota pools; matches the app’s card hierarchy.',
      cost: 'Slightly more visual framing than simple hairline dividers.',
      mock: () => mp4Stage(
        mp4UsageCard({ w: 376, layout: 'subcards', chrome: 'separated' }),
        { w: 436, h: 436 },
      ),
    },
    {
      key: 'D',
      name: 'Compact single-row meters grouped by pool',
      from: 'OpenUsage compact rows',
      desc: 'Keeps the tight 1-row-per-window compactness of today, but groups under pool headings (<code>Gemini Models</code>, <code>Claude &amp; GPT</code>) so labels drop to <code>50 px</code> (<code>5-hour</code>, <code>Weekly</code>) and bars expand to generous width, with <code>~5% spare</code> tucked cleanly beneath the bar.',
      good: 'Compact vertical height while completely fixing the <code>Ge…</code> / <code>Clau…</code> truncation bug.',
      cost: 'Still wider (<code>412 px</code>) and tighter to scan than full-width 2-line bars.',
      mock: () => mp4Stage(
        mp4UsageCard({ w: 412, layout: 'compact-1row', chrome: 'separated' }),
        { w: 456, h: 316 },
      ),
    },
    {
      key: 'E',
      name: 'Minimal thread-panel mirror',
      from: 'usage-panel thread sidebar',
      desc: 'A narrow <code>336 px</code> popover matching the thread panel’s exact quiet styling: soft pool pill badges, <code>5 px</code> full-width bars, compact values (<code>100%</code>, <code>18% · ~5% spare</code>, <code>Used up</code>) and short countdowns (<code>↻ 4h 36m</code>) on one header line above each bar.',
      good: 'Lightest footprint and 100% consistent with the right-hand thread panel.',
      cost: 'Shorter countdown format (<code>↻ 21h 25m</code>) is slightly less explicit than <code>resets in 21h 25m</code>.',
      mock: () => mp4Stage(
        mp4UsageCard({ w: 336, layout: 'panel-mirror', chrome: 'separated' }),
        { w: 412, h: 356 },
      ),
    },
  ],
});

TOPICS.push({
  id: 'usage-chrome',
  section: 'Usage Popover',
  title: 'Header, pace indicator & footer',
  size: 'medium',
  rec: 'A',
  now: 'Header shows the avatar and email with no divider separating it from the rows; <code>~5% spare</code> stacks below the reset time; footer puts <code>Read 23m ago</code> on the left and <code>↻ Refresh</code> on the right with no hairline separator.',
  nowImg: 'img/now-usage-popover.png',
  issues: [
    'Header, rows, and footer float together with no visual structure.',
    'Hover/button affordance on Refresh feels disconnected from Neutral Dark pill buttons.',
  ],
  options: [
    {
      key: 'A',
      name: 'Clean separated header & hairline footer',
      from: 'Neutral Dark (app-redesign)',
      desc: 'Avatar + <code>alexu3b@gmail.com</code> + subtle <code>AI Pro</code> pill separated from the body by a <code>rgba(255,255,255,.08)</code> hairline; pace note (<code>~5% spare</code>) right-aligned on the window’s meta line; dedicated <code>38 px</code> hairline footer with <code>Read 23m ago</code> and a soft pill <code>↻ Refresh</code> button.',
      good: 'Balanced, calm, unmistakably Neutral Dark, with an easy click target on Refresh.',
      cost: 'Keeps a dedicated 38 px footer strip.',
      mock: () => mp4Stage(
        mp4UsageCard({ w: 368, layout: 'grouped-2line', chrome: 'separated' }),
        { w: 432, h: 390 },
      ),
    },
    {
      key: 'B',
      name: 'Compact header with inline Refresh and no footer',
      from: 'Raycast / Codex popovers',
      desc: 'Drops the footer completely! The header shows <code>alexu3b@gmail.com</code> over a quiet subline (<code>AI Pro · Read 23m ago</code>) with a tidy <code>28 × 28 px</code> <code>↻</code> refresh icon button in the top-right corner.',
      good: 'Saves 38 px of vertical height and removes an entire chrome band.',
      cost: 'Icon-only Refresh button is slightly less self-explanatory than a labeled button.',
      mock: () => mp4Stage(
        mp4UsageCard({ w: 368, layout: 'grouped-2line', chrome: 'compact-no-footer' }),
        { w: 432, h: 356 },
      ),
    },
    {
      key: 'C',
      name: 'Pace as tinted pill beside %',
      from: 'Linear status badges',
      desc: 'Turns pace warnings and exhaustion into crisp tinted pills (<code>~5% spare</code> in soft amber, <code>Used up</code> in soft red) right beside the window’s percentage above the bar, leaving the reset countdown clean and solo underneath.',
      good: 'Warning and used-up states jump out in a split second while keeping the bottom line ultra-clean.',
      cost: 'Adds slightly more color accent inside the popover when multiple windows are tight.',
      mock: () => mp4Stage(
        mp4UsageCard({ w: 368, layout: 'grouped-2line', chrome: 'pace-pills' }),
        { w: 432, h: 390 },
      ),
    },
    {
      key: 'D',
      name: 'Header with inline Refresh + Open Usage Sheet footer link',
      from: 'macOS menu bar / OpenUsage',
      desc: 'Moves <code>Read 23m ago</code> and the <code>↻</code> icon button neatly into the header, and turns the bottom hairline footer into a full-width action row: <code>Open Usage &amp; Stats</code> with <code>⌘⇧U ↗</code>.',
      good: 'Makes the popover a true quick-glance launcher straight into the full Usage &amp; Stats sheet.',
      cost: 'Adds a navigation row if you already open Usage &amp; Stats from the sidebar.',
      mock: () => mp4Stage(
        mp4UsageCard({ w: 368, layout: 'grouped-2line', chrome: 'open-sheet-footer' }),
        { w: 432, h: 400 },
      ),
    },
  ],
});
