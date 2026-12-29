# 2. Buttons (settles w1-23, w6-1, w6-2, w6-12, w7-22, w1-24, w1-44)

Picture: `img/02-buttons.png`, drawn by `r2.js` (colors computed in `parts23.js`). "Today" is the released 0.8.3 at 2x. The drawn Add Machine is
414 px wide, without its Name field and with its note cut short, to fit; the app keeps its 512 px, both fields and its words. Its title stays
"Add Machine" here: "Add machine" is topic 3's question about capitals.

Code: `crates/app/src/controls.rs` (`ActionButton`, `on_fill_color`), `dialog_layout.rs` (`dialog_footer`, `footer_button`, `footer_note`),
`touch_controls.rs` (`touch_button`, `wrapping_touch_button`), `confirm_dialog.rs`, `ui_prompt.rs`, `theme_colors.rs`.

## In every option

- **Sizes stay:** desktop 28 px high, 11 px side padding, radius 6, 13 px text, main one semibold. `ActionSize::Touch` 40 px and `Sheet` 44 px.
- **One you can't use yet:** fill `element_disabled`, 1 px `border`, label, icon and key in `text_disabled`; no `.opacity(0.45)`, no
  hover, no pointer. For all four styles. A main or a deleting one stays semibold, so it doesn't change width once it can be used.
  3.9 to 5.3:1 on the six surfaces.
- **Cancel, Back:** plain (`Ghost`) as today; in a sheet `Outline`: `element_background` with a 1 px `border`.
- **Phone:** one button. `touch_button` and `wrapping_touch_button` keep their size and wrapping, but draw with `ActionStyle::Primary` / `Outline`'s
  colors: 44 px, radius 10 (it was 12), 16 px text (`Sheet` was 15), main one semibold. `wrapping_touch_button` still grows with its label.
- **An error in a dialog** (w1-24): over the foot, on the dialog's own fill, the red × in a circle (12 px, `render_failed_icon`) and the words in
  `error`, 12 px, full width; the foot keeps its note. `machine_modal.rs` 495/505 and `user_account_modal.rs` 584 pass it into the foot today.
  A field's own mistake goes under that field with the same ×, so an invalid field and a focused one in Terracotta differ by more than the
  ring (w6-12). On Warm Studio `error` on a dialog is still 4.16:1: the theme's `error` has to go a little lighter (another topic's color).
- **The switch** (w1-44): one height, 28 px with its frame (today 26 with a double frame in the two dialogs, 34 in the registry, 24 in the sheets'
  headers): `ToggleButtonGroupSize::Custom(rems_from_px(26))` plus the group's 1 px border, `LabelSize::Small` (12 px), style `Outlined`: no fill but
  the picked one's pale accent (16%) with `text`, the others `text_muted`. Radius 6. The frame and the lines between in `border` at full strength
  (`toggle_button.rs` 383 draws them at 60%, which hardly shows in dark themes), and 12 px padding in each choice (`px_3`, line 349; `px_2` today).
  `.auto_width()`, so no name touches an edge as "Create Account" does; in a dialog `full_width`, without the extra bordered `div` around it
  (`machine_modal.rs` 361, `user_account_modal.rs` 499). In a sheet 44 px with 15 px text. Best as one helper in `controls.rs` (`choice_switch`) for its 12 uses:
  `usage_timeline.rs` 452, `project_icon_picker.rs` 339, `settings_page/agents_list.rs` 321 (32 px and 14 px today), `artifacts.rs` 229,
  `account_limits.rs` 223, `machine_modal.rs` 361, `stats_view.rs` 209 and 226, `sheet_header.rs` 295, `stats_view/breakdown.rs` 171,
  `artifacts_list.rs` 503, `user_account_modal.rs` 499 (gone if topic 1 A is picked). In the registry the search field beside it goes from 32 to 28 px.

## A. Solid (my pick)

New in `theme_colors.rs`:

- `main_fill(cx) -> ActionColors`. **Dark themes:** fill `text_accent` as it is, words `on_fill_color` (`#16181d`): 5.1 to 14:1. **Light themes:**
  white words; the accent's `Hsla.l` goes down in steps of 0.005 until white has 4.5:1. That gives Blue `#316cf5`, Terracotta `#be5836`, Emerald
  `#1c8652`; Violet `#7c5ce0` and Monochrome `#1c1b18` as they are. On other themes (Zed's, t3code's) the same function on `text_accent`, with
  whichever of white and `#16181d` needs the smaller change.
- **Pointed at:** the fill mixed 12% with white where the words are dark, with black where they're white, so words only get easier to read.
  Pressed: 20%.
- `danger_fill(cx)`: `status.error` with `l` lowered the same way until white has 4.5:1, and white words in every theme: `#dc3542` Neutral Dark,
  `#d54040` Warm Studio, `#dd3245` Midnight Slate, `#e12e3a` Pure Black, `#c53030` Warm Paper, `#dc2626` Clean Light. White words set it apart from a
  Terracotta main button, whose words are dark on dark themes (w6-12).
- `ActionStyle::Primary` / `Danger`: these fills, no border, icon and key in the words' color.

The foot: `dialog_footer` loses `.bg(dialog_footer_fill(cx))` and the rounded bottom that was there for it; the line on top stays (`border`).
`dialog_footer_fill` stays for `composer_outline`.

Red is only where something is deleted for good. `is_destructive` / `PromptLevel::Warning` do two jobs today, so give `ConfirmRequest` and the
prompts a plain main button for the rest:
- **Red stays:** every Delete (threads, artifacts, skills, storage), Clear storage, Remove account, Remove synced account, Remove project
  (its threads go), Remove worktree or pasture, Remove Anyway.
- **Becomes the accent:** Log Out, Sign Out, Use Reset, Stop, Close (a running terminal), Restart, Restart Server, Update, Restart and Update,
  Remove a machine (its server and threads stay), Uninstall and Remove an agent (`agent_page.rs` 772: threads stay), an MCP server's Log Out
  (`mcp_servers/sign_in.rs` 390). Their icon tile takes the accent too; the amber triangle stays amber.
- For `window.prompt`: `ui_prompt.rs` 126 stays as it is (`PromptLevel::Warning` is red). The prompts that delete nothing go from `Warning` to
  `PromptLevel::Info`: `settings_page/machines_page.rs` 31 (Restart), 82 (Update) and 520 (Remove a machine), `terminal_thread_view.rs` 208 and
  `thread_terminals.rs` 179 (Close), `updates/run.rs` 412 and 433. Not `Critical` for the others: that's the level of the failures that only say
  OK, and their OK must not turn red. The level draws nothing else.

One solid button in view at a time: a dialog's foot, a card that asks, the login's usual way. A button repeated in a list's row is gray
(`Outline`): `settings_page/agents_list.rs` 247, 452, 473 (Install, Update) and `agent_page.rs` 239 (Update) lose their pale accent.

Changes: theme-colors 3 A (Zed's pale buttons), consistency 12 (the foot's gray fill and "the main one tinted blue") and consistency 8 (the cards
that ask, same). Goes with mobile-view, whose mocks were solid.

## B. Pale, with plain words

`Primary` and `Danger` keep `info_background` / `error_background` (16%) and their 1 px border; label, icon and key in `colors.text`, semibold:
6.2 to 12.5:1. The foot keeps its gray. Which dialogs are red stays as today. On the phone, Allow, Answer and the others take this look.
It is Zed's own `Tinted` style, and what theme-colors 3 A named.

## C. Pale, with stronger words

As B, but the label is the accent (or `error`) mixed toward `text`, in steps of 1%, until it has 4.5:1 on its own tint over the foot. Blue:
`#8daff7` Neutral Dark, `#99b6f0` Warm Studio, `#8fb1f7` Midnight Slate, `#6f9bf7` Pure Black, `#3259b5` Warm Paper, `#2f59b9` Clean Light.
Terracotta on Warm Paper `#904c34`. Red `#ea9aa1` Neutral Dark, `#a82c2c` Warm Paper, `#ad2326` Clean Light. Compute it, never list it. The same
function can color "Recommended" and links (w6-7).

## Must not break

Enter and Escape in confirms and prompts; the arrow keys in a prompt (the answer Enter takes is the main one: in A it's the solid one, red only on
a deleting answer); `debug_selector`s of every foot button; the three `ButtonStyle`s of Zed's `ui::Button`, used elsewhere, are untouched.
Test: for the 6 surfaces and 5 accents, main, pointed at and red words have at least 4.5:1 on their fill (this can fail: today's do).
