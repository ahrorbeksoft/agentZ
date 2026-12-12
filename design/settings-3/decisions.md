# Settings: Text Sizes, Selection and Page Headers: design decisions

Picked on the design board (`design/settings-3/`, see `design/README.md`). Each section is the spec for that part: build the picked option as described, with the comments applied. Generated from `choices.json`; don't edit by hand.

## 1. Text sizes: A. The app’s scale, one step per level

*Settings*

**Today:** Settings keeps t3code’s three levels (16 semibold sections, 14 medium row titles, 12 descriptions), with 14 px nav rows and a 16 px regular page title. The rest of the app reads smaller: its secondary text (projects, times, headings, breadcrumbs, the title bar, the thread panel) is 12 or less, and its only 16 px semibold text is the Usage and Stats sheets’ title in their header bar. In Settings: the nav’s “Settings” 14 semibold, group headings 12 regular, nav rows 14 in 28 px rows, the page title 16 regular, section titles 16 semibold, row titles 14 medium, descriptions 12, controls 14. The full audit, role by role with where each size comes from, is on How this works.

**A. The app’s scale, one step per level** (from agentZ’s Usage sheet header and sidebar): Each level a step apart on the app’s own scale. The page title 16 semibold, as the Usage and Stats sheets’ titles. Section titles 14 semibold. Row titles 14 regular, as the sidebar’s card titles at rest. Descriptions 12 muted. Nav rows stay 14 (the open one medium), headings 12 medium, as the sidebar’s shelves. Controls 14, as menus.

## 2. The nav’s selected row: A. t3code’s rows: 32 px, medium labels

*Settings*

**Today:** The nav (226 px) lists pages in 28 px rows, 8 px in from a 4 px margin, with a 14 px icon and 14 px text in the muted color. The open page gets the theme’s selected fill (in Neutral Dark the text color at 9%, #28292c on the #131417 nav, 6 px corners) and full text; hovering gives the hover fill (5%, #202124) and full text. Rows are 1 px apart. Each option’s mock shows two navs: Left: General open, Notifications hovered. Right: a project’s page open, Storage hovered.

**A. t3code’s rows: 32 px, medium labels** (from t3code (SidebarMenuButton, SettingsSidebarNav)): As t3code’s settings nav: 32 px rows (`h-8`), 10 px in, 16 px icons, labels 14 medium in the muted color, 4 px between groups’ rows. The open one gets the selected fill and full text and icon; hover gives the hover fill and full text. Corners 8 px (t3code’s control radius).

## 3. A header for each page: A. t3code’s header bar

*Settings*

**Today:** The page’s name is a 16 px regular headline at the top of the scrolling page, 24 px down, with nothing around it; it scrolls away with the page. × floats 10 px from the sheet’s top right corner, above the content, not lined up with the title or with the nav’s “Settings”. A sub-page (an agent’s) puts “← Agents” over its own heading, and pages with a machine picker (Thread titles, Storage, Agents) put it at the title’s right. The Usage and Stats sheets, by contrast, open with a 56 px header bar. The image: General, then Agents, whose “+ Add Agent” sits on its first section’s line.

**A. t3code’s header bar** (from t3code (_chat.settings.tsx, SettingsBreadcrumb)): As t3code’s settings: a 48 px bar over the content with a line under it, holding the breadcrumb “Settings › General” (14 medium, “Settings” muted), the page’s actions at the right (a machine picker, Add Custom Agent) and ×. It stays put while the page scrolls. The nav loses its “Settings” title; its search sits in a 48 px band whose line meets the header’s. A sub-page adds its crumb: Settings › Agents › Claude Agent, each a link back.
