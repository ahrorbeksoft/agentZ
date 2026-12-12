// Topic 1: the Usage sheet's text sizes against the rest of the app. Only text changes here
// (today's boxes); topic 2 changes only boxes.

// The audit, at the default text size (14 px text, 16 px rem), from the code.
const U3_AUDIT = [
  ['Header', 'Sheet title “Usage”', '16 semibold', '<code>LabelSize::Large</code>, sheet_header.rs'],
  ['Header', '“All machines ⌄”, Limits | Activity &amp; Cost', '12', '<code>LabelSize::Small</code>, sheet_header.rs'],
  ['Status line', '“Usage is partial while …”', '12 muted / warning', 'render_status_line'],
  ['Agent card', 'Agent name', '16 semibold', 'render_section_title (Settings’ section title)'],
  ['Agent card', '“2 accounts”', '12 muted', 'render_row_description'],
  ['Agent card', 'Pooled figures “28%”', '<b>20.3 semibold</b>', '<code>HeadlineSize::Large</code> (1.27 rem), render_figure_text'],
  ['Agent card', 'Pool labels “Weekly”', '12 muted', 'render_row_description'],
  ['Agent card', 'Logo; ↻', '14 in a 28 tile; 14 in a 28 button', 'rows.rs, render_refresh_button'],
  ['Account row', 'Account name', '14 medium', 'render_row_title (Settings’ row title)'],
  ['Account row', 'Plan · email, machine tags', '12 muted (12 icons)', 'render_row_description, machine_tags'],
  ['Account row', 'Avatar', '32 (letter 13)', 'render_entry_avatar'],
  ['Window card', 'Window name “Session”', '<b>14 medium</b> muted', '<code>Label</code> default'],
  ['Window card', '“38% left”', '<b>16 semibold</b>', '<code>HeadlineSize::Small</code>'],
  ['Window card', '“Used up” (same slot)', '12 semibold pill', '<code>LabelSize::Small</code>'],
  ['Window card', 'Pace “Runs out in 1h 38m”, “resets in 2h 20m”', '12 (pace semibold when off)', '<code>LabelSize::Small</code>'],
  ['Timeline', '“Limit windows”; range; Weekly | 5-hour', '16 semibold; 12; 12', 'render_head'],
  ['Timeline', '“Account”, weekdays, dates', '<b>10</b>', '<code>LabelSize::XSmall</code>, render_axis'],
  ['Timeline', 'Agent group rows', '12 muted, 12 icon', 'render_group'],
  ['Timeline', 'Lane: account name; plan · window', '14 medium, 20 avatar; 12', 'render_lane'],
  ['Timeline', 'Bar label “28% left · resets in 2d 4h”', '12 semibold', 'render_lane'],
  ['Timeline', '“resets Fri 10:40”; idle lane', '<b>10</b>; <b>10</b> italic', '<code>LabelSize::XSmall</code>'],
  ['Timeline', 'Legend and its sentence', '12 muted', 'render_legend'],
  ['App', 'Settings section titles; row titles; descriptions', '16 semibold; 14 medium; 12 (picked in settings-3 1 A: 14 semibold; 14 regular; 12)', 'settings_page/rows.rs'],
  ['App', 'Sidebar card title; project, time, status', '14; 12', 'thread_card.rs'],
  ['App', 'Sidebar shelf headings', '12 medium', 'shelves.rs'],
  ['App', 'Thread panel usage: heading; window name; value', '12; 12; 12 (headings 10)', 'thread panel usage section'],
  ['App', 'Usage popover: account; rows; small text; avatar', '13; 12; 11; 18', 'usage_limits/popover.rs'],
  ['App', 'Model picker (round 6, recommended B)', '12 rows, 11 secondary', 'design/model-picker-6'],
  ['App', 'Menus; composer; composer chips', '14; 14; 12', 'ui ContextMenu, composer.rs'],
];
const u3AuditTable = () => `<table style="border-collapse:collapse;font-size:12px;margin:8px 0"><tr style="text-align:left;color:#888"><th style="padding:2px 8px 2px 0">Where</th><th style="padding:2px 8px">Role</th><th style="padding:2px 8px">Size (px) and weight</th><th style="padding:2px 8px">From</th></tr>${U3_AUDIT.map(([where, role, size, from]) => `<tr><td style="padding:2px 8px 2px 0;color:#888">${where}</td><td style="padding:2px 8px">${role}</td><td style="padding:2px 8px">${size}</td><td style="padding:2px 8px;color:#888">${from}</td></tr>`).join('')}</table>`;

if (typeof window !== 'undefined') window.ROUND_INTRO += `<h3 style="margin-top:18px">The text-size audit</h3><p>Every text role in the Usage sheet beside the same roles elsewhere in the app, at the default text size (14 px text, 16 px rem), from the code. Bold sizes are the outliers.</p>${u3AuditTable()}`;

// Text sizes per option (topic 2 uses A's as its base).
const U3_TEXT = {
  A: {
    agent: { name: 14, nameW: 600, fig: 16 },
    row: { name: 14, nameW: 400 },
    meter: { label: 12, labelW: 500, value: 14 },
    tl: { title: 14, axis: 11, group: 12, groupW: 500, name: 14, nameW: 400, next: 11 },
  },
  B: {
    agent: { name: 14, nameW: 600, count: 12, fig: 14, figLabel: 11 },
    row: { name: 13, nameW: 500, detail: 11 },
    meter: { label: 12, labelW: 500, value: 13, foot: 11, usedUp: 11 },
    tl: { title: 14, range: 11, axis: 11, group: 12, groupW: 500, name: 13, nameW: 500, detail: 11, barLabel: 11, next: 11, legend: 11 },
    status: { size: 12 },
  },
  C: {
    agent: { fig: 16 },
    meter: { label: 12, labelW: 500, value: 14 },
    tl: { axis: 11, next: 11 },
  },
  D: {
    agent: { name: 13, nameW: 600, fig: 13, figLabel: 11, count: 11 },
    row: { name: 12, nameW: 500, detail: 11 },
    meter: { label: 11, labelW: 500, value: 12, foot: 11, usedUp: 11 },
    tl: { title: 13, range: 11, toggle: 12, axis: 11, group: 11, groupW: 500, name: 12, nameW: 500, detail: 11, barLabel: 11, next: 11, legend: 11 },
  },
};

const u3TextMock = (key) => u3Sheet(u3Spec(U3_TEXT[key]), { only: [0, 1, 'timeline'] });

TOPICS.push({
  id: 'text', section: 'Text', title: 'Text sizes', size: 'wide', rec: 'A',
  now: 'The sheet takes Settings’ levels for its cards (agent names as section titles, 16 semibold; account names as row titles, 14 medium; details 12), then adds its own larger figures: pooled percentages at 20.3 semibold and “38% left” at 16 semibold, with each window’s name at 14 medium. The timeline under it drops to 10 px for its axis, “resets …” and idle lanes. The full audit, role by role with where each size comes from, is on How this works.',
  nowImg: 'img/now-sheet.png',
  issues: [
    '<b>Agent names at 16 semibold</b> are as loud as the sheet’s own title (“Usage”, 16 semibold), so every card competes with the sheet’s name. Settings round 3 picked 14 semibold for that function (its topic 1 A), which the sheet shares, so building it brings agent names to 14 here too.',
    '<b>Pooled figures at 20.3 semibold</b> are the largest text in the app outside the Stats tab’s figures; the thread panel and the usage popover show the same numbers at 12.',
    '<b>Window names at 14 medium</b> are the same size and weight as the account names beside them, so “Session” reads as a row title. Everywhere else a window’s name is 12 (thread panel, usage popover, the timeline’s own detail line).',
    '<b>“38% left” at 16 semibold</b> is larger than the account’s name, and “Used up” in the same slot is 12: one slot, two sizes.',
    '<b>10 px text that has to be read</b> in the timeline: weekdays, dates, “Account”, “resets Fri 10:40” and the idle lane. The app keeps 10 px for counts and badges; the usage popover and model picker round 6 use 11.',
    'The same agent is headed two ways: 16 semibold with a 28 px tile in its card, 12 muted with a 12 px icon in the timeline’s group row. The same account has a 32 px avatar in its card and 20 px in its lane (22 in its hover card, 18 in the popover, 16 in menus).',
  ],
  options: [
    { key: 'A', name: 'Settings’ new scale, figures a step down', from: 'Settings round 3 topic 1 A (picked), agentZ sidebar',
      desc: 'As Settings round 3’s pick, which the sheet shares through render_section_title and render_row_title: agent names 14 semibold, account names 14 regular, details 12. Figures a step down: pooled 16 semibold (<code>HeadlineSize::Small</code>), “38% left” 14 semibold. Window names 12 medium muted, as the panel and popover. Timeline: title 14 semibold, group rows 12 medium (as the sidebar’s shelf headings), lane names 14 regular, every 10 px text 11.',
      good: 'The sheet’s title is the only 16 px heading again; every role matches Settings and the sidebar. No 10 px text left.',
      cost: 'Pooled figures lose their weight as the card’s headline.',
      mock: () => u3TextMock('A') },
    { key: 'B', name: 'The usage popover’s scale: 13 / 12 / 11', from: 'agentZ usage popover (usage_limits/popover.rs), model picker round 6 B',
      desc: 'As the composer’s usage popover, the sheet’s nearest sibling: account names 13 medium, window names and the window’s figures 12–13, pace, reset, plan and machines 11, pooled figures 14 semibold over 11 labels. Agent names 14 semibold. Timeline lanes 13 with 11 details, bar labels 11 semibold, axis 11.',
      good: 'The sheet and the popover say the same numbers at the same sizes; reads clearly denser.',
      cost: 'Sizes that aren’t <code>LabelSize</code>s (13, 11), set as the popover does with <code>rems_from_px</code>; the sheet stops sharing Settings’ title functions. 11 px descriptions differ from Settings’ 12.',
      mock: () => u3TextMock('B') },
    { key: 'C', name: 'Only the outliers', from: 'agentZ today',
      desc: 'Keep Settings’ levels as they are today (agent 16 semibold, account 14 medium, details 12) and fix only what’s out of line: pooled figures 20.3 → 16, “38% left” 16 → 14, window names 14 → 12, and the timeline’s 10 px text → 11.',
      good: 'The smallest change; the card hierarchy stays as built from usage-stats-2.',
      cost: 'Agent names stay as loud as the sheet’s title, and since Settings round 3 changes the shared title functions, the sheet would need title functions of its own to keep them.',
      mock: () => u3TextMock('C') },
    { key: 'D', name: 'The thread panel’s scale: 12 throughout', from: 'agentZ thread panel (usage section, machine load)',
      desc: 'Like the panel’s usage section: everything under the card heading is 12 or 11. Agent names 13 semibold, account names 12 medium, window names 11 medium, values 12 semibold, pooled figures 13 semibold, pace, reset and details 11. Timeline 12 names, 11 everything else.',
      good: 'The densest; the sheet reads as a utility panel and holds more on screen.',
      cost: 'At the sheet’s 960 px width, 11–12 px text leaves a lot of air; the furthest from Settings, whose rows the sheet’s rows were made to match.',
      mock: () => u3TextMock('D') },
  ],
});
