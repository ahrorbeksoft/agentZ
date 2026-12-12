# Settings: Text Sizes, Selection and Page Headers: design decisions

Picked on the design board (`design/settings-3/`, see `design/README.md`). Each section is the spec for that part: build the picked option as described, with the comments applied. Generated from `choices.json`; don't edit by hand.

## 1. Text sizes: Not decided yet

*Settings*

**Today:** Settings keeps t3code’s three levels (16 semibold sections, 14 medium row titles, 12 descriptions), with 14 px nav rows and a 16 px regular page title. The rest of the app reads smaller: its secondary text (projects, times, headings, breadcrumbs, the title bar, the thread panel) is 12 or less, and its only 16 px semibold text is the Usage and Stats sheets’ title in their header bar. In Settings: the nav’s “Settings” 14 semibold, group headings 12 regular, nav rows 14 in 28 px rows, the page title 16 regular, section titles 16 semibold, row titles 14 medium, descriptions 12, controls 14. The full audit, role by role with where each size comes from, is on How this works.

## 2. The nav’s selected row: Not decided yet

*Settings*

**Today:** The nav (226 px) lists pages in 28 px rows, 8 px in from a 4 px margin, with a 14 px icon and 14 px text in the muted color. The open page gets the theme’s selected fill (in Neutral Dark the text color at 9%, #28292c on the #131417 nav, 6 px corners) and full text; hovering gives the hover fill (5%, #202124) and full text. Rows are 1 px apart. Each option’s mock shows two navs: Left: General open, Notifications hovered. Right: a project’s page open, Storage hovered.

## 3. A header for each page: Not decided yet

*Settings*

**Today:** The page’s name is a 16 px regular headline at the top of the scrolling page, 24 px down, with nothing around it; it scrolls away with the page. × floats 10 px from the sheet’s top right corner, above the content, not lined up with the title or with the nav’s “Settings”. A sub-page (an agent’s) puts “← Agents” over its own heading, and pages with a machine picker (Thread titles, Storage, Agents) put it at the title’s right. The Usage and Stats sheets, by contrast, open with a 56 px header bar. The image: General, then Agents, whose “+ Add Agent” sits on its first section’s line.
