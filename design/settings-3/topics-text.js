// Topic 1: Settings' text sizes against the rest of the app.

// The audit, at the default text size (14 px text, 16 px rem): what each role uses in code.
const S3_AUDIT = [
  ['Settings', 'Nav title “Settings”', '14 semibold', '<code>Label</code> default, nav.rs'],
  ['Settings', 'Nav group headings (agentZ, Threads…)', '12 regular, muted', '<code>LabelSize::Small</code>, render_nav_heading'],
  ['Settings', 'Nav rows', '14 regular, muted; open one full text; 28 px rows', '<code>text_ui</code>, render_nav_item'],
  ['Settings', 'Search field', '14, 28 px tall', 'render_search_box'],
  ['Settings', 'Page title (“General”)', '16 <b>regular</b>', '<code>HeadlineSize::Small</code> (1 rem), render_page'],
  ['Settings', 'Section titles (Projects, Server…)', '16 semibold', '<code>LabelSize::Large</code>, render_section_title'],
  ['Settings', 'Row titles', '14 medium', 'render_row_title'],
  ['Settings', 'Descriptions, notes', '12 muted', 'render_row_description'],
  ['Settings', 'Dropdowns, stepper values', '14', '<code>DropdownMenu</code>, <code>Label</code> default'],
  ['Settings', 'Sub-page crumb (“← Agents”)', '12 muted', 'agents_list.rs'],
  ['App', 'Usage and Stats sheet title', '16 semibold in a 56 px bar', 'sheet_header.rs'],
  ['App', 'Sidebar card title', '14 (medium or regular by emphasis)', 'thread_card.rs, emphasis.rs'],
  ['App', 'Sidebar card project, time, status', '12 (status medium)', 'thread_card.rs'],
  ['App', 'Sidebar shelf headings (Pinned, Working…)', '12 medium, 32 px rows', 'shelves.rs'],
  ['App', 'Sidebar foot buttons (Settings, Usage)', '14 muted, 32 px', 'parts.rs'],
  ['App', 'Thread header breadcrumb and title chip', '12', 'agent_view/header.rs'],
  ['App', 'Title bar labels', '12', 'shell/title_bar.rs'],
  ['App', 'Chat messages', '14 (replies at 90% color)', 'rendered_markdown.rs, ui font size'],
  ['App', 'Tool prose, artifacts, permissions, subthreads', '13, some 12', '<code>rems_from_px(13.)</code>, agent_view'],
  ['App', 'Composer text; its chips', '14; 12', 'agent_view/composer.rs'],
  ['App', 'Thread panel block headings; rows', '10 muted; 12', 'thread_panel.rs, machine_load.rs'],
  ['App', 'Menus and pickers', '14', 'ui <code>ContextMenu</code> items'],
];
const s3AuditTable = () => `<table style="border-collapse:collapse;font-size:12px;margin:8px 0"><tr style="text-align:left;color:#888"><th style="padding:2px 8px 2px 0">Where</th><th style="padding:2px 8px">Role</th><th style="padding:2px 8px">Size (px) and weight</th><th style="padding:2px 8px">From</th></tr>${S3_AUDIT.map(([where, role, size, from]) => `<tr><td style="padding:2px 8px 2px 0;color:#888">${where}</td><td style="padding:2px 8px">${role}</td><td style="padding:2px 8px">${size}</td><td style="padding:2px 8px;color:#888">${from}</td></tr>`).join('')}</table>`;

// The audit goes on the round's first page, where a table reads (decisions.md keeps text only).
if (typeof window !== 'undefined') window.ROUND_INTRO = (window.ROUND_INTRO || '') + `<h3 style="margin-top:18px">The text-size audit</h3><p>Every text role in Settings beside the same roles elsewhere in the app, at the default text size (14 px text, 16 px rem), from the code.</p>${s3AuditTable()}`;

const s3TextMock = (spec, opts = {}) => `<div style="display:flex;gap:16px;align-items:flex-start">${s3Sheet(spec, { w: 1040, h: 700, ...opts })}<div class="col" style="gap:8px;display:flex;flex-direction:column"><div style="font:11px sans-serif;color:#9aa">The app beside it, as drawn today</div>${s3AppRef()}</div></div>`;

TOPICS.push({
  id: 'text', section: 'Settings', title: 'Text sizes', size: 'wide', rec: 'A',
  now: `Settings keeps t3code’s three levels (16 semibold sections, 14 medium row titles, 12 descriptions), with 14 px nav rows and a 16 px regular page title. The rest of the app reads smaller: its secondary text (projects, times, headings, breadcrumbs, the title bar, the thread panel) is 12 or less, and its only 16 px semibold text is the Usage and Stats sheets’ title in their header bar. In Settings: the nav’s “Settings” 14 semibold, group headings 12 regular, nav rows 14 in 28 px rows, the page title 16 regular, section titles 16 semibold, row titles 14 medium, descriptions 12, controls 14. The full audit, role by role with where each size comes from, is on How this works.`,
  nowImg: 'img/now-general.png',
  issues: [
    'The page title (16 regular) is weaker than the section titles under it (16 semibold): the page’s name reads as a fourth, lighter heading, not the top one.',
    'Section titles at 16 semibold are the largest, heaviest text in the app outside the Usage and Stats sheet titles. Everywhere else a group’s heading is 12 (sidebar shelves 12 medium, the thread panel’s 10 muted).',
    'Every row title is 14 medium. Next to the sidebar’s 14 card titles, which are medium only when they need attention, a page of them reads bold and large.',
    'Nav group headings are 12 regular while the sidebar’s shelf headings are 12 medium (and t3code’s settings headings xs medium).',
    '14 px nav rows sit in 28 px rows; the app’s other one-line 14 px rows (sidebar shelves and foot buttons) are 32 px.',
    'The nav’s “Settings” (14 semibold) is smaller than the Usage and Stats sheets’ title (16 semibold), so the three sheets name themselves differently.',
    'The Usage sheet draws its accounts with Settings’ section and row title functions, so whatever is picked here changes it too.',
  ],
  options: [
    { key: 'A', name: 'The app’s scale, one step per level', from: 'agentZ’s Usage sheet header and sidebar',
      desc: 'Each level a step apart on the app’s own scale. The page title 16 semibold, as the Usage and Stats sheets’ titles. Section titles 14 semibold. Row titles 14 regular, as the sidebar’s card titles at rest. Descriptions 12 muted. Nav rows stay 14 (the open one medium), headings 12 medium, as the sidebar’s shelves. Controls 14, as menus.',
      good: 'Matches what the rest of the app already uses for the same roles, with the page title at the top of the hierarchy. Rows read lighter without getting smaller.',
      cost: 'Section titles lose their 16 px t3code size. The Usage sheet’s account names and section titles step down with them.',
      mock: () => s3TextMock(s3Spec({ page: { size: 16, weight: 600 }, section: { size: 14, weight: 600 }, rowTitle: { size: 14, weight: 400 }, nav: { heading: { weight: 500 }, row: { onWeight: 500 }, title: { size: 16 } } })) },
    { key: 'B', name: 'A step smaller: 13 px', from: 'agentZ’s thread view (13 px tool prose and cards)',
      desc: 'Settings’ body text at 13, as the thread view’s tool prose, artifacts, permissions and subthread cards. The page title 16 semibold, section titles 13 semibold, row titles 13 medium, descriptions 12, nav rows 13 (open one medium), headings 12 medium, controls 13. Sized as <code>rems_from_px(13.)</code>, as agent_view does, so it still follows the text size.',
      good: 'The densest: Settings reads as a utility next to the conversation, and long pages (Agents, Storage) show more at once.',
      cost: '13 isn’t a <code>LabelSize</code>, so Settings needs its own size. Row titles and descriptions get closer (13 and 12).',
      mock: () => s3TextMock(s3Spec({ page: { size: 16, weight: 600 }, section: { size: 13, weight: 600 }, rowTitle: { size: 13, weight: 500 }, control: { size: 13 }, nav: { heading: { weight: 500 }, row: { size: 13, onWeight: 500 }, search: { size: 13 } } })) },
    { key: 'C', name: 'Zed’s settings window', from: 'Zed (settings_ui, SettingsSectionHeader)',
      desc: 'As Zed’s settings window: the page title 16 (<code>LabelSize::Large</code>), section headers 12 muted in the code font with a rule under them, rows without cards, titles 14 regular and descriptions 12 muted. Nav rows 14, headings 12.',
      good: 'Section headers turn into quiet labels, so the rows carry the page. Zed’s look, where the ui crate comes from.',
      cost: 'Drops t3code’s bordered groups, which the Usage sheet and the account cards share. The code font for headings appears nowhere else in agentZ’s chrome.',
      mock: () => s3TextMock(s3Spec({ page: { size: 16, weight: 400 }, section: { size: 12, weight: 400, color: 'var(--mu)', style: 'zed', gap: 4 }, rowTitle: { size: 14, weight: 400 } })) },
    { key: 'D', name: 't3code’s levels, the title in a header', from: 't3code (settingsLayout.tsx, _chat.settings.tsx)',
      desc: 'Keep t3code’s 16 / 14 / 12 for sections, rows and descriptions, and do what t3code does with the page title: no title in the page, only the header’s breadcrumb “Settings › General” at 14 medium (topic 3 A). Nav rows 14 medium in the muted color, the open one full, headings 12 medium, as t3code’s nav.',
      good: 'The smallest change: what’s there is t3code’s, and the clash between the page title and section titles goes away with the title.',
      cost: 'Sections stay the heaviest text in the app; only the title moves. Needs topic 3 A’s header.',
      mock: () => s3TextMock(s3Spec({ nav: { heading: { weight: 500 }, row: { weight: 500, onWeight: 500 } } }), { header: s3HeaderT3 }) },
    { key: 'E', name: 'Section titles as the app’s group labels', from: 'agentZ’s sidebar shelves and thread panel',
      desc: 'Section titles drop to 12 medium in the muted color, as the sidebar’s shelf headings, over their cards. The page title 16 semibold, row titles 14 regular, descriptions 12 muted. Nav as A.',
      good: 'Headings look like every other group heading in agentZ; the page title is clearly the top. Rows keep their 14 px size.',
      cost: 'Sections are easier to miss on a long page (Agents, Storage). Furthest from t3code’s look.',
      mock: () => s3TextMock(s3Spec({ page: { size: 16, weight: 600 }, section: { size: 12, weight: 500, color: 'var(--mu)', gap: 8 }, rowTitle: { size: 14, weight: 400 }, nav: { heading: { weight: 500 }, row: { onWeight: 500 }, title: { size: 16 } } })) },
  ],
});
