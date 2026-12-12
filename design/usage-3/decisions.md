# Usage Sheet: Text Sizes, Density and Refresh: design decisions

Picked on the design board (`design/usage-3/`, see `design/README.md`). Each section is the spec for that part: build the picked option as described, with the comments applied. Generated from `choices.json`; don't edit by hand.

## 1. Text sizes: A. Settings’ new scale, figures a step down

*Text*

**Today:** The sheet takes Settings’ levels for its cards (agent names as section titles, 16 semibold; account names as row titles, 14 medium; details 12), then adds its own larger figures: pooled percentages at 20.3 semibold and “38% left” at 16 semibold, with each window’s name at 14 medium. The timeline under it drops to 10 px for its axis, “resets …” and idle lanes. The full audit, role by role with where each size comes from, is on How this works.

**A. Settings’ new scale, figures a step down** (from Settings round 3 topic 1 A (picked), agentZ sidebar): As Settings round 3’s pick, which the sheet shares through render_section_title and render_row_title: agent names 14 semibold, account names 14 regular, details 12. Figures a step down: pooled 16 semibold (`HeadlineSize::Small`), “38% left” 14 semibold. Window names 12 medium muted, as the panel and popover. Timeline: title 14 semibold, group rows 12 medium (as the sidebar’s shelf headings), lane names 14 regular, every 10 px text 11.

## 2. Size and density: B. Settings’ rows

*Size*

**Today:** Boxes from usage-stats-2’s “elevated soft cards”: the body 26 / 24 in, cards 20 apart, rounded 14. An agent’s header 20 / 16 in with a 28 px tile; account rows 20 / 16 in, a 242 px account column with a 32 px avatar; each window a boxed card 14 / 12 in, rounded 11, with a 12 px bar, cards 12 apart. The timeline: 56 px lanes, 26 px bars, a 20 px avatar, its lanes and axis 12 in and its legend 14 in. Drawn here with topic 1 A’s text so only the boxes differ.

**B. Settings’ rows** (from agentZ Settings (render_row: px_4 py_3, SETTINGS_CORNER_RADIUS 12)): Rows the size of Settings’ (16 / 12 in), so the sheet reads as one of its pages: headers 16 / 10 in with a 22 px tile, a 24 px avatar, window cards 10 / 8 in, rounded 8, with a 6 px bar, 8 apart. Timeline lanes 44 px with 22 px bars and an 18 px avatar (as the popover). Every inset in a card 16.

## 3. The per-agent ↻: B. Same place, a header-sized icon button

*Refresh*

**Today:** Since today each agent card has its own ↻ (the sheet header has none): the last thing in the header, after the pooled figures, a 28 px button (`ButtonSize::Medium`) with a 14 px muted icon, always shown. It reads the agent’s accounts again on every machine shown and spins until they come in (at most a minute). Account rows aren’t clickable; they keep their hover card.

**B. Same place, a header-sized icon button** (from Zed’s IconButton (ButtonSize::Default, 22 px)): Still last and always shown, but 22 px (Zed’s default icon button) with the 14 px icon, as the timeline’s and Settings’ section controls. Its tooltip says “Refresh Claude Agent’s usage · read 2m ago”.

## 4. Where text starts: A. One inset per card

*Alignment*

**Today:** Added for consistency: in the timeline card, the title starts 20 px in (as the agent cards’ text), but the axis, the agent group rows and the lanes start 12 px in (`px_3`) and the legend 14 px (`px_3p5`). The status line under the header starts 18 px in, the header’s title 22. The guides mark the cards’ 20 px inset.

**A. One inset per card** (from agentZ Settings (one inset per group)): Everything inside a card starts at the card’s inset: the timeline’s axis, group rows, lanes and legend at 20 (or topic 2’s 16), as its title and the agent cards. The status line starts at the header’s 22.

## 5. The sheet’s header: A. Settings’ header bar

*Alignment*

**Today:** Added for consistency: the Usage and Stats sheets open with a 56 px bar, “Usage” at 16 semibold, “› All machines ⌄” at 12 muted, the Limits | Activity & Cost switch at 12 and ×, 22 px in. Settings round 3 has just picked t3code’s header for Settings (its topic 3 A): a 48 px bar, 20 px in, with the breadcrumb “Settings › General” at 14 medium (“Settings” muted), its actions and ×. Its topic 1 A called the sheets’ 16 semibold title the top of the scale; with that header Settings no longer has one.

**A. Settings’ header bar** (from Settings round 3 topic 3 A (t3code’s SettingsBreadcrumb)): As Settings’ new header: 48 px, 20 px in, “Usage › All machines ⌄” at 14 medium, “Usage” muted as Settings’ first crumb, the switch at 12 and ×. Stats’ header the same.

**Comment on A:** then update stats with these changes, plus i don't want things to different in stats/activity tab, so think of something idk, header hould stay same for both
