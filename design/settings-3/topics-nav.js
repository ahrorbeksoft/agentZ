// Topic 2: the open page's row in the nav, and the hovered one.

// The nav alone at its real size, the open page and a hovered one, beside a crop of the page.
const s3NavMock = (spec, { on = 'General', hover = 'Notifications' } = {}) => `<div style="display:flex;gap:14px;align-items:flex-start">
  <div class="m" style="width:${spec.nav.width}px;height:880px;border:1px solid var(--b);border-radius:12px 0 0 12px;overflow:hidden">${s3Nav(spec, { on, hover })}</div>
  <div class="m" style="width:${spec.nav.width}px;height:880px;border:1px solid var(--b);border-radius:12px 0 0 12px;overflow:hidden">${s3Nav(spec, { on: 'agentZ', hover: 'Storage' })}</div>
</div>`;
const S3_NAV_CAPTION = 'Left: General open, Notifications hovered. Right: a project’s page open, Storage hovered.';

TOPICS.push({
  id: 'nav', section: 'Settings', title: 'The nav’s selected row', size: 'medium', rec: 'A',
  now: `The nav (226 px) lists pages in 28 px rows, 8 px in from a 4 px margin, with a 14 px icon and 14 px text in the muted color. The open page gets the theme’s selected fill (in Neutral Dark the text color at 9%, #28292c on the #131417 nav, 6 px corners) and full text; hovering gives the hover fill (5%, #202124) and full text. Rows are 1 px apart. Each option’s mock shows two navs: ${S3_NAV_CAPTION}`,
  nowImg: 'img/now-nav.png',
  issues: [
    'At 28 px the selected fill is a thin strip around 14 px text: it reads small, as you said, and tighter than the sidebar’s 32 px rows.',
    'The open row differs from the others only by its fill and a lighter text color; its weight and icon stay the same.',
    'The hover fill (#202124) and the selected one (#28292c) are a few shades apart on the #131417 nav, so hover and selection are hard to tell apart at a glance.',
  ],
  options: [
    { key: 'A', name: 't3code’s rows: 32 px, medium labels', from: 't3code (SidebarMenuButton, SettingsSidebarNav)',
      desc: 'As t3code’s settings nav: 32 px rows (<code>h-8</code>), 10 px in, 16 px icons, labels 14 medium in the muted color, 4 px between groups’ rows. The open one gets the selected fill and full text and icon; hover gives the hover fill and full text. Corners 8 px (t3code’s control radius).',
      good: 'Bigger targets and a fill that frames the label instead of hugging it; the same 32 px as the sidebar’s one-line rows.',
      cost: 'The nav gets about 70 px longer; with a few projects it scrolls sooner.',
      mock: () => s3NavMock(s3Spec({ nav: { gap: 2, listPad: 6, row: { h: 32, px: 10, icon: 16, radius: 8, weight: 500, onWeight: 500, project: 16 } } })) },
    { key: 'B', name: 'Fill with an accent bar', from: 'new',
      desc: 'A’s 32 px rows, and the open one gets a 3 px accent bar inside its fill’s left end, with its label medium. Hover is the fill alone.',
      good: 'The open page is plain from across the window, and hover can’t be mistaken for it.',
      cost: 'An accent nothing else in the sidebar uses; one more color in the nav.',
      mock: () => s3NavMock(s3Spec({ nav: { gap: 2, listPad: 6, row: { h: 32, px: 12, icon: 16, radius: 8, onWeight: 500, project: 16 }, sel: 'fill-bar' } })) },
    { key: 'C', name: 'Zed’s outlined selection, at 32 px', from: 'Zed (TreeViewItem in its settings nav)',
      desc: 'Zed’s settings nav: the open row gets the active color at half opacity and a faint border around it; hover is the hover fill. Here at 32 px with 14 px labels and 14 px icons, as Zed’s rows, which are 28 px.',
      good: 'Zed’s look, quiet and clearly framed; the border separates selected from hover without a new color.',
      cost: 'A bordered row is busier than a fill; on light themes the border is faint.',
      mock: () => s3NavMock(s3Spec({ nav: { gap: 2, listPad: 6, row: { h: 32, px: 10, radius: 6 }, sel: 'zed' } })) },
    { key: 'D', name: 'Accent tint', from: 'new (as macOS System Settings marks its page)',
      desc: 'The open row is tinted with the accent (15%), its icon in the accent and its label medium in full text. 34 px rows, 16 px icons, 8 px corners. Hover is the plain hover fill.',
      good: 'The strongest mark: you see which page is open without reading.',
      cost: 'Strong for a nav that doesn’t change while you’re on a page; nowhere else in agentZ selects with the accent.',
      mock: () => s3NavMock(s3Spec({ nav: { gap: 2, listPad: 6, row: { h: 34, px: 10, icon: 16, radius: 8, onWeight: 500, project: 16 }, sel: 'tint' } })) },
    { key: 'E', name: 'An edge bar, no fill', from: 'new',
      desc: 'No fill on the open row: a 3 px accent bar at the nav’s left edge beside it, and its label medium in full text. 32 px rows; hover keeps the hover fill.',
      good: 'The lightest; leaves the fill for hover only, so the two never look alike.',
      cost: 'With no fill the open row is the smallest change from the rest; the bar is easy to miss on a wide nav.',
      mock: () => s3NavMock(s3Spec({ nav: { gap: 2, listPad: 6, row: { h: 32, px: 10, icon: 16, radius: 8, onWeight: 500, project: 16 }, sel: 'edge' } })) },
  ],
});
