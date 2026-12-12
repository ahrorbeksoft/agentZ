// Topic 5 (added for consistency): the sheet's header bar, now that Settings round 3 picked a
// 48 px header with a 14 px breadcrumb (its topic 3 A). Drawn on 1 A + 2 B; the Stats tab
// shares this header.

const U3_HEADER_BASE = u3Spec(U3_TEXT.A, U3_BOX.B);
const u3HeaderMock = (head) => u3Sheet(u3Merge(U3_HEADER_BASE, { head }), { only: [1], h: 300 });

TOPICS.push({
  id: 'header', section: 'Alignment', title: 'The sheet’s header', size: 'wide', rec: 'A',
  now: 'Added for consistency: the Usage and Stats sheets open with a 56 px bar, “Usage” at 16 semibold, “› All machines ⌄” at 12 muted, the Limits | Activity &amp; Cost switch at 12 and ×, 22 px in. Settings round 3 has just picked t3code’s header for Settings (its topic 3 A): a 48 px bar, 20 px in, with the breadcrumb “Settings › General” at 14 medium (“Settings” muted), its actions and ×. Its topic 1 A called the sheets’ 16 semibold title the top of the scale; with that header Settings no longer has one.',
  nowImg: 'img/now-top.png',
  issues: [
    'Three sheets, two headers: Settings’ will be 48 px with a 14 medium breadcrumb, Usage’s and Stats’ 56 px with a 16 semibold title and a 12 px crumb.',
    'The crumb “All machines ⌄” is 12 while the title beside it is 16: two steps apart in one line.',
  ],
  options: [
    { key: 'A', name: 'Settings’ header bar', from: 'Settings round 3 topic 3 A (t3code’s SettingsBreadcrumb)',
      desc: 'As Settings’ new header: 48 px, 20 px in, “Usage › All machines ⌄” at 14 medium, “Usage” muted as Settings’ first crumb, the switch at 12 and ×. Stats’ header the same.',
      good: 'All three sheets open the same way; the menu reads as part of the breadcrumb.',
      cost: '“Usage” no longer reads as a title; the menu is the loudest text in the bar.',
      mock: () => u3HeaderMock({ h: 48, pl: 20, title: 14, titleW: 500, titleColor: 'var(--mu)', crumb: 14, crumbW: 500, crumbColor: 'var(--t)' }) },
    { key: 'B', name: '48 px, the title kept', from: 'Settings round 3 topic 3 A, the title as today',
      desc: '48 px and 20 px in, as Settings’ header, with “Usage” in full color at 14 semibold and the menu at 14 muted.',
      good: 'Same height and inset as Settings; the sheet’s name still leads.',
      cost: 'Not quite Settings’ breadcrumb (its first crumb is muted).',
      mock: () => u3HeaderMock({ h: 48, pl: 20, title: 14, titleW: 600, crumb: 14, crumbW: 400 }) },
    { key: 'C', name: 'Keep today’s', from: 'agentZ today',
      desc: '56 px, “Usage” 16 semibold, the menu 12.',
      good: 'No change.', cost: 'Differs from Settings’ header once that’s built.',
      mock: () => u3HeaderMock({}) },
  ],
});
