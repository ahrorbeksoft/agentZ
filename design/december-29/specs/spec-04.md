# 4. Readable everywhere (settles w6-3, w6-4, w6-5, w6-6, w6-7, w6-8, w6-9, w6-10, w6-14, w6-15, w6-16)

Picture: `img/04-readable.png`, drawn by `r4.js` from pictures in `r6/crop`. Both sides are the released 0.8.3 at 2x: "after" is a copy of it with
other theme colors written into it (`r6/patch.py`, `r6/mk4.py`), so words, statuses, code, buttons, bars and terminal colors are the app's own
drawing. Box and switch edges, radio circles, the sparkle and "Archived" can't come from the theme alone; they're put in from a second capture
(`r6/comp4.py`, `r6/small4.py`). Buttons that can't be used and the main button are topic 2's (w6-1, w6-2, w6-12); the charts' colors are 7c's (w6-13), so the bars here keep
today's. Paths under `crates/`, lines at 851e07b1.

One option, yes or no. Nothing is removed and no surface's background changes; the gray fills do (w6-10). A "no" keeps today's colors; w6-3's edges are then worth asking again.

## The rule

A word reads (4.5:1) on all five **grounds** of its surface; an edge or a mark that is not a word is seen (3:1) on the first three:
`panel_background`, `editor_background`, `elevated_surface_background`, a gray fill in the thread (`element_background` over it: your message on a light surface, a gray button), the
open card (`ghost_element_selected` over the sidebar). On a dark surface your message is `ghost_element_selected` over the thread (`messages.rs` 793) and holds only `text` and
`muted`, which read there. One function finds the shade: the color gets lighter on a dark surface, darker on a light one, in small
steps, **with its hue and strength kept**, until it passes. (The audit mixed toward the text, which made amber mud and red gray. `r6/ok.py`
`shade` does it in OKLCH; grays are mixed toward the text, `r6/colors.py` `toward`.)

## `assets/themes/src/curated.py` (then regenerate `curated/agentz.json`)

Write the finished colors below into `SURFACES` (new key `purple`; `bubble` goes, see gray fills). Add `shade` and `toward` (30 lines, copy them from `r6/ok.py` and `r6/colors.py`) and run
every surface through them as it's built: they change nothing in this table, and a color added later can't slip. One's syntax and terminal colors do need them.

| Surface | placeholder | ok | warn | err | info | purple (new) |
|---|---|---|---|---|---|---|
| Neutral Dark | #868d9c → **#8c93a1** | #6bc484 | #e5bc69 | #e66e77 | #6eb4f7 | **#b87ad3** |
| Warm Studio | #918d84 → **#9e9b92** | #7ec28b | #e4be73 | #e07272 → **#e97a79** | #74ade8 | **#c083dc** |
| Midnight Slate | #7f899e → **#8c95a9** | #72c88d | #e7c172 | #e87481 | #639bff | **#ba7dd5** |
| Pure Black | #888892 | #6bc484 | #e8bd68 | #ea6c75 | #6eb4f7 | #b477cf |
| Warm Paper | #7d786d → **#656158** | #257a4f → **#166f45** | #b47418 → **#974f00** | #c53030 → **#bc2528** | #2563eb → **#1956de** | **#953c9d** |
| Clean Light | #6b7280 → **#5e6574** | #16803c → **#007532** | #b45309 → **#a64a00** | #dc2626 → **#cc0515** | #2563eb → **#1d5ae1** | **#9940a1** |

`text`, `muted` and all backgrounds stay. Bold is changed. Warm Paper's amber also moves a little toward orange (hue 69° → 58°), or it turns olive brown.

- `placeholder` feeds `text.placeholder`, `text.disabled`, `icon.placeholder`, `icon.disabled` as today, and now also syntax `comment`, `comment.doc` and
  `editor.line_number` (w6-8).
- `purple` is `players[3]` (cursor, background, selection at 24%), which `Color::Player(2)` reads for Awaiting Input. Everything else that reads that
  player changes with it; that's fine.
- Syntax (w6-9): every color of the table through `shade` against the canvas. On the dark surfaces that only moves `punctuation.special` and
  the predictive text; on the light ones 36 of 46 get darker, hues stay.
- Terminal (w6-15), light surfaces only: every `terminal.ansi.*` but the `dim_*` ones and `background`, through `shade` against the canvas and
  `code`; `bright_white` = `muted`. The minimum contrast setting stays Zed's.
- Gray fills (w6-10): `element.background` = text at 8%, `element.hover` 11%, `element.active` and `element.selected` 14%, see-through (`t3-colors` 2 A). This
  is also your message's bubble on a light surface: on Warm Paper it goes from #efede6 to #e7e6e3. Look once at the pills that lie over other content
  (`sidebar/switching.rs` 175 the jump hint, `shell/dictation.rs` 56): put `panel_background` under them if anything shows through.

## `crates/app/src/theme_colors.rs`

- `with_accent` (w6-7): `text_accent` and `link_text_hover` = the accent through the same rule in Rust (step `Hsla.l` by 0.005, as topic 2's `main_fill`).
  `icon_accent`, borders, cursor, selection, `info_background`, `drop_target_background` keep the picked color. Blue comes to about #2357d7 on Warm Paper,
  #265bdb on Clean Light, #588fff on Neutral Dark, #6498ff on Warm Studio; Terracotta #a54321 on Warm Paper; Emerald #007041; Violet #6b48cb.
- **What fills or draws a line with `text_accent` today must take the picked color** (`border_focused`), or switches, bars and marks change color too. All of them:
  `theme_colors.rs` 256 (`action_colors`, and through it `control_accent`, checkboxes, sliders and topic 2's `main_fill`), `ui/src/components/control_accent.rs` 38; under `app/src/`
  `controls.rs` 202 (a field's ring) and 337 (the avatar), `touch_controls.rs` 42, 43 and 51 (gone with 2 A, B or C), `agent_view/send_button.rs` 164 (phone Send),
  `model_picker/render.rs` 203, 359 and 383, `model_picker/render/controls.rs` 429 (the picker's own switch), `diff_panel/rows.rs` 78, 83 and 106, `thread_inspector.rs` 354 (the Context bar),
  `usage_timeline.rs` 477, 555 and 884, `stats_view/figures.rs` 26 (the big card's frame) and `stats_view/breakdown.rs` 53 (its bars), `settings_page/agent_page.rs` 274 (the tab's underline),
  `shell/tabbed_panel/render.rs` 277, `shell/thread_places.rs` 445, `thread_place.rs` 27, `file_viewer/media.rs` 691, `privacy.rs` 292 and 294, `agent_view/message_edits.rs` 280, and
  `elicitation_card/phone.rs` 299 and 310 (its picked circle and box; its "Recommended", 356 to 358, stays a word). `stats_view/figures.rs`' label "Estimated cost" is `Color::Accent`, a word.
  Everything else is a word or a small icon and takes the new color by itself: `Color::Accent`, `Color::Selected`, links in Markdown, found letters, `agents_list.rs` 776,
  `tool_call_body.rs` 255, `phone_sheet.rs` 166, `agent_page.rs` 117, `artifacts_list.rs` 61, `--accent` for pages.
- "Recommended" on a question (`elicitation_card/fields.rs`) is accent on 15% of itself: run the rule against that tint.

## One color for the edge of a control (w6-3, w6-4)

`ui::ControlAccent` gets a fourth color, `edge`: the text see-through, at the smallest share that has 3:1 on the first three grounds (39% on the four dark
surfaces, 48% on the two light ones). `theme_colors::control_accent` computes it; `ui`'s own default is the text at 45%.

- `ui/src/components/toggle.rs` `Checkbox::border_color`: `Ghost` and `ElevationBased` use it. Disabled keeps `border_variant`; `Custom` stays.
- `toggle.rs` 307 `SwitchColor::get_colors`, off: the second color of the pair. Track and knob stay. The model picker draws a switch of its own (`model_picker/render/controls.rs` 459): off, a
  1 px line of `edge` around its track too (inside its 28 × 16).
- `ui/src/components/choice_card.rs` 161: the radio circle takes it whole (today it gets the card's `border` at 80%); the card's outline keeps its hairline, so split
  the one `border_color` in two. `invalid` stays red for both.
- Text fields keep their hairline: their fill already shows them.

## The rest

- What the sidebar draws in the muted text at 40% (w6-16), by what it is. **Marks** in `edge`: the "Started by" sparkle (`sidebar/thread_card.rs` 624) and a shell's worktree or pasture marker
  (`sidebar/shelves.rs` 171). It stays quiet that way (the audit's placeholder gray is as loud as a word). **Words** in `Color::Placeholder`: a shell's branch and command (`shelves.rs` 176,
  184) and "Archived" / "Workspaces" in the search (`sidebar/search.rs` 201; 1.8:1 today). The subthread robot (`thread_card.rs` 603) in `Color::Muted`, as its count, since it's a button.
  Also a background command's description (`agent_view/background_tasks_section.rs` 191, muted at 60%): `Color::Placeholder`.
- `diff_panel/rows.rs` 249: line numbers read `editor_line_number`, not muted at 70%, so code has one gray for them.
- `projects/src/monogram.rs` 43 (w6-14): a fourth value, Tailwind's 800, for the letters on light surfaces; the 14% tile and the swatches in the icon picker keep the 600. gray
  1f2937, red 991b1b, orange 9a3412, amber 92400e, yellow 854d0e, lime 3f6212, green 166534, emerald 065f46, teal 115e59, cyan 155e75, sky 075985, blue 1e40af, indigo
  3730a3, violet 5b21b6, purple 6b21a8, fuchsia 86198f, pink 9d174d, rose 9f1239. (In the picture the tile is a hair grayer than this gives.)
- On a selected row of a menu the quiet gray is still 3.4 to 3.8:1 on the dark surfaces: use `Color::Muted` there where the detail matters.

## Test, and what must not break

- One test over all surfaces and accents: text, muted, placeholder, the five status colors, purple and `text_accent` at 4.5:1 on the five grounds; `edge` and the chart
  colors (7c, once built) at 3:1 on the first three; every syntax color at 4.5:1 on the canvas. It fails for any color someone adds later.
- `curated_surfaces_and_accents_apply_cleanly` asserts `text_accent` equals the picked accent: assert it for `border_focused` instead.
- Hues of the statuses (december-26 topic 16), the surfaces and accents of app-redesign 2 B, and hairlines stay. The bubble's color changes as said (theme-colors 5 A
  picked the token, not the shade), and it's said in the picture.
- With 5 B the same step, test and `edge` run over all fifteen.
- The web app's loading skeleton takes its colors from the applied theme, so nothing to do there.
- docs/architecture.md, Themes: name the rule and the control edge; line 2904's reason for `rows::bar_track` ("where `element.background` can be the panel's own color") goes.
