# 5. Themes (settles w6-21; w6-11 and w6-19 with B)

Picture: `img/05-themes.png`, drawn by `r5.js`. Every app picture is the released app drawing with that theme's adjusted colors (`r6/patch.py`, `r6/mk5.py`,
`r6/run5.sh`); the "Restart the background server?" card is the app's own question (`machines_page.rs` 31) drawn over it, narrower than its 380 px, with topic 2 A's main button. B's
picker is a mock at its real 656 px. The charts' colors (w6-13) are asked once, in 7c: see the end. All colors come out of `r6/cand.py` + `r6/colors.py`; `r6/candidates.json` has every one, the ones left out too.

Goes on top of topic 4: B needs its contrast step in `curated.py`. If 4 is a no, B still needs the step for the nine.

## In A and B: delete what nobody can pick

- `assets/themes/{zed,jetbrains,t3code}` (23 themes), `assets/themes/src/{t3code.py,t3code-palettes.json}`, `crates/app/src/theme_colors/t3code_colors.json`.
- `one/one.json` is only what `curated.py` builds on and what tests read, so move it with its LICENSE to `assets/themes/src/one/`, which the assets leave out. **B needs this:** the registry
  goes by name and loads `one/` after `curated/`, so Zed's unadjusted "One Dark" would silently replace the new one. Change with it: `curated.py` `ONE_PATH`, `syntax_theme/src/syntax_theme.rs`
  229 (`include_str!`), the web's `themes/one/*` in `assets/src/assets.rs`, and `app_settings.rs` 598 to 614, whose second name (`DEFAULT_DARK_THEME`, "One Light") goes. `theme.rs`'
  `DEFAULT_DARK_THEME` stays "One Dark": it's the fallback written in code (`fallback_themes.rs`), there before any file is read, and a bundled theme of that name replaces it. In A it stays
  registered but can't be picked (`is_curated_theme` decides).
- `assets/themes/LICENSES`: keep the parts of what the colors come from: One Dark and One Light (MIT, GitHub, and Zed's `one/LICENSE`); in B also JetBrains (Apache 2.0, Artem Evsevev, with
  `jetbrains/LICENSE` moved beside it and a line that the colors were changed) and t3code (MIT, T3 Tools). The `zed/` part goes.
- Tests that name deleted themes: `app_settings.rs` 858 `bundled_themes_load` (list the curated ones), `theme_json.rs` 390 and 391 (31 → 6 or 15), `theme_colors.rs` 527 to 566 and 619,
  `agent_view/tests/chat_markdown.rs` 13 to 45.
- In `theme_colors.rs`: `T3CODE_PALETTES`, `is_t3code_palette`, `PaletteColors` / `PaletteHex` / `ActionHex`, `quiet`, `quiet_fills` and their tests, and the branches for them in
  `action_colors`, `composer_background`, `composer_outline`, `composer_highlight`, `apply_surface_and_accent`. `chat_markdown.rs` uses `quiet_fills`: give it curated themes. The see-through fills of `quiet` come back for the curated ones in topic 4 (w6-10), so do that first.
- A name in `settings.json` that no longer exists keeps falling back to Neutral Dark or Warm Paper. In B an old "One Dark" or "JetBrains Dark" there shows again, which is what it says.

## A. Keep the six

Only the deletion. Settings › Appearance looks as today.

## B. Nine more (my pick)

Why: the user asked for any theme; they picked T3 Code's palettes before (t3-colors 1); JetBrains Dark and One Dark are the themes of the editors they come from, and once the contrast step exists a theme is one entry in a list.
The nine were picked by distance: every one is at least 3.8 (CIEDE2000, the mean of sidebar, thread and raised) from the four dark ones, the light ones differ in the sidebar's hue.

New entries in `SURFACES`, in this order after the six (`bubble` goes: topic 4 makes it the text at 8%). These are the finished colors; put
them in as they are, topic 4's step then changes nothing and only guards them:

| | One Dark | JetBrains Dark | Ocean | Grove | Iris | Ember | Ocean Light | Grove Light | Iris Light |
|---|---|---|---|---|---|---|---|---|---|
| sidebar | #21252b | #26282b | #1b2733 | #1f2f27 | #211d30 | #31241c | #e4ecf2 | #e2ede7 | #edeaf4 |
| canvas | #282c34 | #1e1f22 | #17212b | #1b2821 | #1d1929 | #291e1a | #f5f7f8 | #f3f7f4 | #f8f7f9 |
| surface | #2c313a | #242528 | #1d2731 | #212e27 | #231f2f | #2f2420 | #ecf2f5 | #eaf2ee | #f2f0f6 |
| raised | #31353d | #2f3134 | #27333f | #2b3b33 | #2d293c | #3d3028 | #ffffff | #ffffff | #ffffff |
| code | #21252b | #191a1d | #121c26 | #16231c | #181424 | #241915 | #e9eff4 | #e7f0eb | #f0eef6 |
| text | #dce0e5 | #dfe1e5 | #fffaff | #fffaff | #fffaff | #fffaff | #241523 | #241523 | #241523 |
| muted | #b7bcc7 | #babcbe | #bcbec6 | #c2c5c5 | #bcb6c3 | #c5bcbc | #534955 | #534a53 | #554956 |
| placeholder | #a0a3ae | #a0a3a9 | #a4a4ac | #a9abab | #a29ea8 | #aba3a5 | #655c66 | #655c65 | #675c67 |
| accent | #74ade8 | #3474f0 | #70b9ee | #69d69a | #9d7df2 | #f09a64 | #2672af | #1b7d50 | #7253b9 |
| ok | #a1c181 | #72b277 | #6bc484 | #6bc484 | #6bc484 | #6bc484 | #006e2f | #006e2f | #006f2f |
| warn | #dec184 | #f2c55c | #e5bc69 | #e5bc69 | #e5bc69 | #e5bc69 | #9d4600 | #9c4500 | #9d4600 |
| err | #e8888c | #ff7984 | #f87e86 | #ff858d | #f0777f | #f97f87 | #c20011 | #c10011 | #c20011 |
| info | #74ade8 | #52acdf | #6eb4f7 | #6eb4f7 | #6eb4f7 | #6eb4f7 | #1753db | #1753db | #1753db |
| purple | #c98be4 | #c98be4 | #c98be5 | #d092ec | #c284dd | #ca8ce5 | #93399b | #92399a | #933a9b |

What was changed of the originals: **One Dark** takes Atom's order (dark sidebar #21252b, thread #282c34) with Zed's texts and statuses, since on Zed's lighter sidebar the red has
to go pink. **Ocean, Grove, Iris, Ember**: thread as T3 Code's, sidebar 2% darker and a fifth less colorful than its (#1e2d3b, #21362b, #272139, #39281f), statuses are the six's
own, not T3 Code's neon ones. `raised` is ours in all of them. `muted` stays at least 1.32 times as strong as `placeholder`. Syntax: JetBrains Dark its own table (copy it into
`assets/themes/src/jetbrains-syntax.json` before `jetbrains-dark.json` goes), the rest One Dark / One Light, all through topic 4's step. On One Dark and JetBrains Dark the control edge needs about 43% of the text for 3:1.

Main button (2 A) with the theme's own accent: dark words on it as it is in One Dark, Ocean, Grove, Iris and Ember; white words in the three light ones; **JetBrains Dark** takes white words on
#2d6fef, since neither white nor dark reads on its #3474f0 (4.3 and 4.2:1). That is 2 A's rule for "other themes" (the smaller change), so `main_fill` needs it for dark themes too.

**Accent: "Theme's own".** `AccentColor::Theme`, first in `ALL`, label "Theme's own": `accent_hsla` is then the surface's `accent` from `curated.py` (`border.focused` of the source theme), so
`with_accent` is given the theme, not only the appearance. The six have one already (Blue, Terracotta on Warm Studio and Warm Paper, #639bff on Midnight Slate). The default stays Blue
and nobody's setting changes; picking a theme doesn't change the accent, so Ocean comes with blue buttons until "Theme's own" is picked (the picture says so). Its dot is a wheel of five of the accents (`canvas`, or a small SVG); its pill's ring and pale fill, when
picked, take the accent of the theme on screen. Reset and search as the row has.

**The picker** (`settings_page/appearance.rs`):
- Dark surface: ten cards, Light surface: five, five to a row, 8 px apart (`min_w` 140 → 112 px, `gap_2p5` → `gap_2`, `p_3` → 10 px, name 13 → 12.5 px semibold on one line); the placeholders that fill a row up stay.
  Fewer to a row as it gets narrower, so two or three on a phone.
- The card as today: sidebar, raised and accent as 14 px squares, the name, a ring and a check in the card's own accent (w6-11: the check in `accent_hsla(appearance)`, which is
  right on the card with every accent). With "Theme's own" each card shows its own accent.
- Take the squares and texts from the themes themselves (`ThemeRegistry`) instead of `CURATED_SURFACES`' second copy of the colors, which has drifted (Neutral Dark's card is #232730 there
  and #272b33 in the theme). The lists of names stay.
- w6-19: both rows through `render_stacked_row` with `reset_app_setting!(dark_theme / light_theme)`, so the title is 14 px like "Accent color" and lines up with it. Descriptions: "What the app
  looks like when it's dark." and "… when it's light." The search has to find a card by its name: give `render_stacked_row` an optional text only the search reads and pass the names (`searchable`
  takes the description beside the title). Pointed at, a card's border goes to topic 4's `edge`; the card's fill stays.

Left out, with the reason in the picture: JetBrains Islands (2.6 from Neutral Dark; the theme they used on December 8, so they may ask for it), Claude Onyx (3.9 from Warm Studio, 2.7 from
Islands), T3 Code (1.3 from Pure Black), T3 Chat (5.0 from Iris; they had picked it in t3-colors 1 F. Its accent #a3004c is 2:1 on the thread, and lightened until it reads it is #f5608e,
beside the error's #e76f78), Claude Warm (its own amber, but a second brown beside Ember), One Light (Clean Light with a gray sidebar). Not drawn: JetBrains Light, T3 Code Light, Claude Vellum
(0.2 to 0.7 from Clean Light or Warm Paper), Ember Light, Claude Warm Light, T3 Chat Light, Claude Code Inspired, One Dark Pro Night Flat. If the user names one, its colors are in
`r6/candidates.json` (the drawn ones and most of the rest).

Changes app-redesign 2 B from six surfaces to fifteen; the rest of that pick stays. Test: topic 4's test runs over every entry, so a theme that isn't readable can't be added.
docs/architecture.md, Themes: the fifteen, "Theme's own", and that the old files are gone.

## The charts' colors: 7c, not here

An earlier version of this picture asked them too, with other values; 7c asks them with the thin gap between a bar's parts, so its eight are the ones to build. Checked on all fifteen
sidebars (the cards' color): they have 3:1 but for two that miss by a hair on B's themes. If 7c and 5 B are both picked, use for every surface: dark pink `#c14a70` → `#c24b71` (3.00 on Grove), light
indigo `#7f80da` → `#7c7dd7` (2.92 on Ocean Light, Grove Light and Iris Light). 7c's test then runs over all fifteen.
