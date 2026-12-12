// Topic 3: a header for each settings page, so its title isn't a lone word at the top.

const s3Crumbs = (crumbs, page, { size = 14, weight = 500, first = 'Settings' } = {}) => {
  const all = [first, ...crumbs].filter(Boolean);
  const sep = `<span style="color:var(--ph);display:inline-flex">${ic('chev-right', 'xs')}</span>`;
  return `<span class="row" style="gap:8px;font-size:${size}px;font-weight:${weight};min-width:0">${all.map((crumb) => `<span style="color:var(--mu);flex:none">${crumb}</span>${sep}`).join('')}<span class="trunc" style="color:var(--t)">${page}</span></span>`;
};
const s3Desc = (page) => S3_DESCRIPTIONS[page] || '';

// A: t3code's header: a 48 px bar over the content with the breadcrumb, the page's actions and
// ×; the nav's top is a 48 px band with the search, so both lines meet.
const s3HeaderT3 = (spec, { page, crumbs, actions }) => ({
  bar: `<div class="row" style="height:48px;flex:none;border-bottom:1px solid var(--b);padding:0 8px 0 20px;gap:12px">${s3Crumbs(crumbs, page)}<span class="grow"></span>${actions}${s3Close()}</div>`,
  close: '',
  navTop: `<div class="row" style="height:48px;flex:none;padding:0 8px;border-bottom:1px solid var(--b)">${s3Search(spec, 'margin:0;flex:1')}</div><div style="height:4px;flex:none"></div>`,
});

// B: the Usage and Stats sheets' header (sheet_header.rs) across the whole sheet.
const s3HeaderSheet = (spec, { page, crumbs, actions }) => ({
  band: `<div class="row" style="height:56px;flex:none;background:var(--panel);border-bottom:1px solid var(--b);padding:0 14px 0 22px;gap:6px"><span style="font-size:16px;font-weight:600;margin-right:4px">Settings</span>${[...crumbs, page].map((crumb, index, all) => `<span style="color:var(--ph)">›</span><span style="font-size:14px;color:${index === all.length - 1 ? 'var(--t)' : 'var(--mu)'}">${crumb}</span>`).join('')}<span class="grow"></span>${actions}${s3Close()}</div>`,
  close: '',
  navTop: s3Search(spec),
});

// C: a title block at the top of the page, scrolling with it: the title, a line under it, a rule.
const s3HeaderBlock = (spec, { page, crumbs, actions }) => ({
  title: `<div class="col" style="gap:4px;padding-bottom:20px;border-bottom:1px solid var(--b);margin-bottom:-4px">${crumbs.length ? `<span class="row g15" style="font-size:12px;color:var(--mu);margin-bottom:4px">${ic('arrow-left', 'xs')}${crumbs[crumbs.length - 1]}</span>` : ''}<div class="row" style="justify-content:space-between;gap:12px"><span style="font-size:20px;font-weight:600;line-height:28px">${page}</span>${actions}</div><span style="font-size:13px;color:var(--mu)">${s3Desc(page)}</span></div>`,
  top: 32,
});

// D: a sticky 64 px bar over the content, the title over its line, actions and × beside; the
// nav's top is a band of the same height with "Settings".
const s3BarColumn = (inner) => `<div class="row" style="width:100%;max-width:720px;margin:0 auto;padding:0 32px;gap:12px;min-width:0">${inner}</div>`;
const s3HeaderSticky = (spec, { page, crumbs, actions, scrolled }) => ({
  bar: `<div class="row" style="height:64px;flex:none;position:relative;${scrolled ? 'border-bottom:1px solid var(--b);box-shadow:0 4px 12px rgba(0,0,0,.25);z-index:2' : 'border-bottom:1px solid transparent'}">${s3BarColumn(`<div class="col grow" style="gap:2px;min-width:0">${crumbs.length ? s3Crumbs(crumbs, page, { size: 16, weight: 600, first: '' }) : `<span style="font-size:16px;font-weight:600">${page}</span>`}<span class="trunc" style="font-size:12px;color:var(--mu)">${s3Desc(page)}</span></div>${actions}`)}${s3Close('position:absolute;right:12px;top:20px')}</div>`,
  close: '',
  navTop: `<div class="row" style="height:64px;flex:none;align-items:flex-start;padding:9px 16px 0;font-size:16px;font-weight:600">Settings</div>${s3Search(spec, 'margin:0 8px 8px')}`,
  top: 8,
});

// E: C's title in the page, and a slim bar that takes the title once it scrolls away.
const s3HeaderCollapse = (spec, { page, crumbs, actions, scrolled }) => {
  const block = s3HeaderBlock(spec, { page, crumbs, actions });
  return {
    ...block,
    bar: `<div class="row" style="height:40px;flex:none;border-bottom:1px solid ${scrolled ? 'var(--b)' : 'transparent'};position:relative;z-index:2">${s3BarColumn(`<span style="font-size:14px;font-weight:600;opacity:${scrolled ? 1 : 0}">${page}</span><span class="grow"></span>${scrolled ? actions : ''}`)}${s3Close('position:absolute;right:8px;top:8px')}</div>`,
    close: '',
    top: 0,
  };
};

const S3_AGENT_SECTIONS = (spec) => [
  s3Section('Account', [
    s3Row('Personal', 'alex@hey.com · Max 5x · 62% of the 5-hour window left', s3Btn('Log Out'), spec),
    s3Row('Work', 'alex@acme.co · Team · used up, resets in 1h 52m', s3Btn('Log Out'), spec),
  ], spec),
];
const s3MachineDd = () => s3Dd('This Mac', 13, ic('laptop', 'xs mu'));

// Each option: General, then Agents › Claude Agent with its machine picker (a sub-page with an
// action), and for the sticky ones General scrolled.
const s3HeaderMock = (header, { scrolledFrame = false } = {}) => {
  const spec = s3Spec({ header });
  const frames = [
    ['General', s3Sheet(spec, { w: 1040, h: 560 })],
    ['A sub-page with an action: Agents › Claude Agent', s3Sheet(spec, { w: 1040, h: 300, page: 'Claude Agent', crumbs: ['Agents'], navOn: 'Agents', actions: s3MachineDd(), sections: S3_AGENT_SECTIONS(spec) })],
  ];
  if (scrolledFrame) frames.push(['General, scrolled down', s3Sheet(spec, { w: 1040, h: 360, scrolled: 150 })]);
  return `<div style="display:flex;flex-direction:column;gap:10px">${frames.map(([cap, frame]) => `<div style="font:12px sans-serif;color:#9aa">${cap}</div>${frame}`).join('')}</div>`;
};

TOPICS.push({
  id: 'header', section: 'Settings', title: 'A header for each page', size: 'wide', rec: 'A',
  now: 'The page’s name is a 16 px regular headline at the top of the scrolling page, 24 px down, with nothing around it; it scrolls away with the page. × floats 10 px from the sheet’s top right corner, above the content, not lined up with the title or with the nav’s “Settings”. A sub-page (an agent’s) puts “← Agents” over its own heading, and pages with a machine picker (Thread titles, Storage, Agents) put it at the title’s right. The Usage and Stats sheets, by contrast, open with a 56 px header bar. The image: General, then Agents, whose “+ Add Agent” sits on its first section’s line.',
  nowImg: 'img/now-header.png',
  issues: [
    'The title floats: no bar, rule or description, and lighter than the section titles below it (topic 1).',
    '× isn’t aligned with anything, and the nav’s “Settings” (12 px down) and the page’s title (24 px down) sit at different heights.',
    'Settings is the only sheet without a header, so it looks unfinished next to Usage and Stats.',
    'Once you scroll, nothing says which page you’re on except the nav.',
  ],
  options: [
    { key: 'A', name: 't3code’s header bar', from: 't3code (_chat.settings.tsx, SettingsBreadcrumb)',
      desc: 'As t3code’s settings: a 48 px bar over the content with a line under it, holding the breadcrumb “Settings › General” (14 medium, “Settings” muted), the page’s actions at the right (a machine picker, Add Custom Agent) and ×. It stays put while the page scrolls. The nav loses its “Settings” title; its search sits in a 48 px band whose line meets the header’s. A sub-page adds its crumb: Settings › Agents › Claude Agent, each a link back.',
      good: 'One line ties the nav and the page together, × lines up with the title, and the page you’re on stays in view. Every page, sub-pages included, gets the same header.',
      cost: 'No description line. The page’s title is 14 px, so the sections under it are the biggest text (see topic 1).',
      mock: () => s3HeaderMock(s3HeaderT3) },
    { key: 'B', name: 'The Usage sheet’s header, across the sheet', from: 'agentZ’s sheet_header.rs (design/app-redesign 6 B)',
      desc: 'The header the Usage and Stats sheets have: 56 px across the whole sheet, nav included, in the panel color with a line under it. “Settings” 16 semibold, then › and the page (and › and a sub-page), the page’s actions, and ×. The nav starts with its search under it.',
      good: 'All three sheets open the same way; you can tell Settings from Usage and Stats by the same header.',
      cost: 'Takes the most height (56 px across the full width). The page’s name sits far from its content, at the left over the nav.',
      mock: () => s3HeaderMock(s3HeaderSheet) },
    { key: 'C', name: 'A title block in the page', from: 'Zed’s settings page title, with a description (new copy)',
      desc: 'The page opens with its title at 20 semibold, a one-line description in the muted color under it (“Projects across machines, the server, and features still being tried.”) and a rule, all scrolling with the page. Actions sit at the title’s right; × stays in the corner. A sub-page has “← Agents” over its title.',
      good: 'The page introduces itself; reads like a document. No bar takes height while you scroll.',
      cost: 'Nothing stays on screen once you scroll. Each page needs a description written and kept up. × is still on its own.',
      mock: () => s3HeaderMock(s3HeaderBlock) },
    { key: 'D', name: 'A sticky title bar with a description', from: 'new, from t3code’s header and the Usage sheet’s',
      desc: 'A 64 px bar over the content that stays while the page scrolls: the title at 16 semibold over its description at 12 muted, the actions and × at its right, centered on it. The line under it shows once the page has scrolled under. The nav’s top is a band of the same height with “Settings” at 16 semibold, so the two titles sit on one line. A sub-page’s title is its breadcrumb, Agents › Claude Agent.',
      good: 'The page always says what it is, with a line of context; “Settings” and the page’s title line up, and so does ×.',
      cost: 'The tallest bar over the content; each page needs a description written.',
      mock: () => s3HeaderMock(s3HeaderSticky, { scrolledFrame: true }) },
    { key: 'E', name: 'A title that moves into a bar as you scroll', from: 'new (macOS and iOS large titles)',
      desc: 'C’s title block at the top of the page, under a slim 40 px strip that holds only × at first. Once the title scrolls away, the strip shows the page’s name (14 semibold), its actions and a line under it.',
      good: 'The big title when you arrive, and the page’s name still there when you scroll, without a tall bar.',
      cost: 'Two headers to build and keep in step, and a change as you scroll that nothing else in agentZ does.',
      mock: () => s3HeaderMock(s3HeaderCollapse, { scrolledFrame: true }) },
  ],
});
