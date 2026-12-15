# UI audit: the shell's rounds and app-wide consistency

December 15, 2026. This audit lists what the fix tasks should build from. It covers these rounds:
app-redesign, appearance, theme-colors, t3-colors, icon, workspaces (with `progress.md`),
new-workspace, pane-threads, dragging, project-copies, archive-cleanup, open-in-editor,
jetbrains, notifications, sounds, sounds-2, planned-ui and next-ideas. It ends with an
app-wide consistency pass and a ranked list of the top 15 fixes.

**How it was checked.** The native Linux app was built from `70eaf6a1` on `devin-linux2` and
run under Xvfb at 1440×900 with a scratch data directory. It used the mock agent as a custom
agent with an account, two git projects (`storefront`, `api`), and the Neutral Dark surface
with the Blue accent unless a finding says otherwise. The mock's prompts (`demo`,
`permission`, `question`, `subagents`, `write`) scripted the thread states.

- **(seen)** findings were seen in the running app. Their screenshots are in `img/`.
- **(code)** findings were read in the code, with `file:line`.
- Each finding gives what was decided, what the app does now, and the fix, sized S (an hour
  or so), M (a day) or L (several days).

**Not seen, so code-only:**
- The macOS look. On macOS, `window.prompt` is a native NSAlert, so finding P1 is Linux and
  web only.
- The web app.
- Drag animations while moving.
- Sounds, by ear.
- Large text sizes.
- A pane thread's folder chip. Its split-menu click missed in the run.

Rounds the user decided later win over earlier ones on the same topic, for example
app-redesign §6 over planned-ui §1. Removed features are skipped: dictation, the notes pane,
the Needs-you strip and the agent-CLI scan.

---

## app-redesign (December 12, the newest foundation round)

Commit 413d0750 built §2 (curated surfaces with an accent) and §6 (the centered sheet). §3
and §4 aren't built, and §5 is partly built. This round is the gap the user notices most:
"they don't match at all".

### R1. §4 Window chrome: the full-width title bar is still there (seen, L)
- **Decided:** "Eliminates the full-width top title bar! The sidebar runs full-height with
  traffic lights + sidebar toggle + New Thread at the top … clear labeled items
  (`Workspaces`, `Usage & Stats`, `Settings`) at the bottom. The main pane gets ONE calm
  50 px header." The mock (`design/app-redesign/mock-app-redesign.js:211`, `:224-239`) has
  a 50 px header on the canvas color with a 15 px semibold title, and a stacked foot:
  Workspaces with a count, Usage & Stats with a percentage, and Settings.
- **Now** (`img/app-redesign-window.png`):
  - A 40 px title bar spans the window (`crates/app/src/shell/title_bar.rs:21`). It holds
    the sidebar toggle, All projects, the Agents | Workspaces switch, Sign in and the
    window buttons.
  - Under it is a second, 36 px header (`crates/app/src/agent_view.rs:185`) filled with
    `title_bar_background` (`crates/app/src/agent_view/header.rs:64`). Its title is 12 px
    (`header.rs:541`).
  - The sidebar starts with Search. It has no New Thread at the top.
  - The foot is one row with "Settings" and "Usage" (`crates/app/src/sidebar/parts.rs:48-67`),
    with no Workspaces item and no "Usage & Stats".
- **Fix:**
  - Move the title bar's contents into the sidebar head (toggle, New Thread, project
    switcher), the foot (Workspaces, Usage & Stats, Settings, stacked) and a single 50 px
    pane header on the canvas color with a 15 px title.
  - The sheets position themselves from `TITLE_BAR_HEIGHT` (`crates/app/src/shell/sheets.rs:110`,
    `:118`), so they move too.
  - Linux and the web still need somewhere for the window buttons and the account; the pane
    header's right end fits them.

### R2. §3 Typography: the 14 px UI / 15 px prose / 12.5 px floor scale isn't applied (seen + code, L)
- **Decided:** "Sets a hard floor of 12.5 px (never 10–11 px). Sidebar rows & controls at
  14 px, thread messages at 15 px (1.6 line-height) … 44–48 px row height."
- **Now:**
  - `LabelSize::Small` is 12 px and `XSmall` is 10 px (`crates/ui/src/styles/typography.rs:138-141`).
    The app uses Small 574 times and XSmall 105 times.
  - Reply prose is the UI size, 14 px. Its line height is the code size × 1.75 = 23.6 px,
    a ratio of 1.69 (`crates/markdown/src/markdown.rs:250-259`).
  - In the window, the card meta, the title-bar tabs, the header crumb, menus, the diff
    header and the Lineage headings are all 10–12 px (`img/app-redesign-window.png`,
    `img/next-ideas-diff-header-zoom.png`, `img/planned-ui-lineage.png`).
- **Fix:**
  - First agree the scale with the user. Then add it as named sizes: UI 14, meta 12.5–13,
    prose 15 at 1.6.
  - Remap `LabelSize::Small`/`XSmall` app-wide, or move call sites to the new sizes, instead
    of patching hundreds of calls one at a time.
  - See C1 for the hard-coded 10–11 px sites.

### R3. §2 Accent: a non-blue accent still fills with blue (seen, S)
- **Decided:** "an independent Accent picker (Blue, Terracotta, Emerald, Violet, Monochrome)".
- **Now:** `with_accent` sets `text_accent`, focus, selection and borders, but not
  `status.info*` (`crates/app/src/theme_colors.rs:445-463`). Primary buttons
  (`crates/app/src/controls.rs:87-91`) and the Agents | Workspaces switch's selected side
  still fill with the blue `info_background`.
  - With Terracotta, the selected "Agents" is terracotta text on a navy fill
    (`img/theme-colors-view-switch-terracotta.png`, `img/app-redesign-accent-terracotta.png`).
  - With Blue, the selected side's tinted text reads dimmer than the unselected
    "Workspaces" in full text color (`img/theme-colors-view-switch-blue.png`). The selected
    tab looks like the off one.
- **Fix:** Have `with_accent` set `info`, `info_background` (the accent at about 12–15%) and
  `info_border` from the accent. Check the switch's selected label reads brighter than the
  other side.
- **Fixed (December 15):** `with_accent` sets `info_background` (the accent at 16%) and
  `info_border`, so primary buttons and the switch's selected side tint with the accent; `info`
  itself stays the theme's. The switch's selected label is the full text color and the other
  side muted (`ui`'s `ToggleButtonGroup`).

### R4. §5 Thread: the bottom stack has three different widths (seen, S)
- **Decided:** "740 px reading column … generous 16 px-radius floating composer".
- **Now:** The composer is 736 px wide (`crates/app/src/agent_view/composer.rs:206`). The
  plan strip above it is 712 px (`MAX_CONTENT_WIDTH - 24`,
  `crates/app/src/agent_view/activity_bar.rs:541`). The conversation text and the
  permission and question cards are about 696 px.
  - Their left edges step in three times: 357, 369 and 377 px in
    `img/app-redesign-thread-widths.png` and `img/app-redesign-composer-zoom.png`.
- **Fix:** Give the strip, the cards and the composer one width and edge, the column's, and
  let the strip sit flush on the composer's top as one unit.

### R5. §5 Prose, bubble and tool rows don't match the mock (code, S)
- **Prose:** 14 px at a 1.69 ratio (see R2) instead of 15 px at 1.62. Reply text is also
  drawn at 90% opacity (`crates/app/src/agent_view/rendered_markdown.rs:297`).
- **Bubble:** `editor_background` blended with `ghost_element_selected` on dark
  (`crates/app/src/agent_view/messages.rs:691-700`). theme-colors §5 and the mock want
  `element_background`. The radius is 12 px and the padding 12/8 (`messages.rs:197-201`);
  the mock has 16/16/5/16 corners and 13/18 padding.
- **Composer:** inner padding is 8 px (`composer.rs:209`) against the mock's 13/15.
- **Fix:** Set the prose size and line height in `chat_style`, drop the 90% fade, and fill
  the bubble with `element_background` at the mock's padding.

### R6. §6 Sheets: built, but the title bar isn't dimmed and the empty Usage sheet is bare (seen, S)
- **Decided:** "a crisp 1,020 px centered window over a dimmed backdrop … combining Limits
  and Stats as tabs."
- **Now:** The sheet is 860–1020 × 580–820 px, 85% of the window, with the backdrop at 45%
  (`crates/app/src/shell/sheets.rs:21-25`, `:125`). Settings uses it too
  (`img/app-redesign-settings-sheet.png`).
  - The 40 px title bar stays undimmed above the backdrop. The sheet is placed under it, so
    the app's top edge stays bright behind a "modal".
  - The sidebar foot's tooltip ("Settings Ctrl-,", "Usage") stays drawn over the backdrop
    after the sheet opens (`img/app-redesign-settings-sheet.png`, `img/app-redesign-usage-empty.png`).
  - With no limits, the Usage sheet is one 14 px line at its top left, "No agent on these
    machines reports its accounts' limits." (`crates/app/src/usage_view.rs:515`), over
    600 px of nothing (`img/app-redesign-usage-empty.png`).
  - The header comment still says "at most 1280 × 860 and at least the 980 × 620"
    (`sheets.rs:4-6`), and so does `docs/architecture.md:958`.
  - Nits against the mock: the hero stat is 18 px (`crates/app/src/stats_view/figures.rs:117`)
    against 30–34 px, and the Stats bars are 6 px (`figures.rs:285`,
    `crates/app/src/stats_view/breakdown.rs:290`) against 10 px.
- **Fix:**
  - Dim the title bar with the rest. That goes away with R1.
  - Hide tooltips when a sheet opens.
  - Give the Usage empty state Zed's centered empty-state layout: an icon, a title and a
    line on what reports limits.
  - Fix the stale comment and docs.
- **Fixed in part (December 15):** the title bar dims with the sheet (the dim takes no mouse, so
  the bar still drags the window), and a tooltip waiting to show doesn't open once something
  covers its element (`Window::is_hovered_within`). Still open: the empty Usage sheet, the stale
  sizes in the comment and docs, and the Stats nits.

### R7. §2 Settings › Appearance: the Accent row's description is squeezed into a column (seen, S)
- **Now:** The five accent pills take the row's control slot, so "Personalize active
  indicators and buttons without changing surface contrast." wraps to five lines in a column
  about 100 px wide (`img/app-redesign-accent-row.png`;
  `crates/app/src/settings_page/appearance.rs:257-262`, `crates/app/src/settings_page/rows.rs:362-368`).
- **Also on this page:**
  - "Dark surface" and "Light surface" are 12 px medium labels with 14 px padding
    (`appearance.rs:235-255`), not `render_row_layout`'s 14 px title with 16 px padding.
  - The dark tiles are four across while the light ones are two double-width tiles
    (`img/app-redesign-appearance-page.png`).
  - The tile names are `text_size(px(13.))` (`appearance.rs:156`), which doesn't follow the
    text size.
- **Fix:** Put the pills on their own line under the title and description, as the surface
  tiles are. Use one header style for the three sub-blocks, and keep tiles one width (four
  columns, two of them empty on Light).
- **Fixed in part (December 15):** the pills are on their own line under the description
  (`render_stacked_row`), and dark and light tiles share one width. Still open: the sub-header
  style and the 13 px tile names.

### R8. §1 Neutral Dark values: met, with two small leftovers (code, S)
- The curated JSON has every decided value (`assets/themes/curated/agentz.json`; the
  hairline is `#f1f3f716` from `assets/themes/src/curated.py:158`).
- The composer's outline is white at 5% (`crates/app/src/theme_colors.rs:353`, `:365`),
  not the 8% hairline.
- The Settings swatch card is a hard-coded `#232730` (`theme_colors.rs:50`), not the theme's
  `#21242a`.
- **Fix:** Use `border` for the composer's outline and the theme token for the swatch.

### R9. §2 Dead themes still load (code, M)
- The Zed and t3code theme files, `quiet()` and `T3CODE_PALETTES` still load
  (`crates/theme_json/src/theme_json.rs:112`, `crates/app/src/theme_colors.rs`), but
  `apply_theme` resolves only curated names (`crates/app/src/app_settings.rs:580-593`). See
  t3-colors below.
- **Fix:** Remove them, or say in docs why they stay.

## appearance (October 12)

### A1. The window background (Solid / Frosted / Picture, slider, softened picture) was removed (code, ask the user)
- **Decided:** E + F (your picture, softened), D + A (a slider starting at 88%), and B (a
  Window section under Theme).
- **Now:** dc3c727b (December 14) deleted `window_background.rs` and `render_window_section`,
  calling them unused. Settings › Appearance has only Theme, Text and Motion
  (`crates/app/src/settings_page/appearance.rs:267-271`). Nothing in `git log` records the
  user dropping it.
  - Leftovers still describe it: the module doc (`appearance.rs:1-2`, "the window's
    background and picture"), `docs/architecture.md:1621-1645`, and the server's
    `window_pictures`.
- **Fix:** Ask the user whether it comes back (L). If not, remove the leftovers and docs (S).

## theme-colors (December 8)

- **T1. §1, §2, §6: met.** The thread is `editor_background` and the sidebar
  `panel_background`. The composer is `elevated_surface_background`
  (`crates/app/src/theme_colors.rs:269-277`). Tool cards are bordered with an unfilled
  header (`crates/app/src/agent_view.rs:1025-1031`). The thread header uses
  `title_bar_background` on the user's word of December 10 (`agent_view/header.rs:62-64`);
  app-redesign R1 replaces it.
- **T2. §3 Buttons: met, apart from the accent bug in R3** (Stop tinted red, the dialog's main
  button Tinted(Accent)). Send is now a circle in the text color
  (`crates/app/src/agent_view/send_button.rs:100-104`), from model-picker-3, which is later.
  `docs/architecture.md:1585` still says Send is in the accent.
- **T3. §5 Your message isn't `element_background` on dark** (code, S). See R5; the dark
  branch blends its own color (`messages.rs:691-700`).

## t3-colors (December 9)

- **TC1. The six t3code palettes can't be picked** (code). app-redesign §2's curated
  surfaces replaced theme choice, so the palettes are unreachable; that follows the later
  round. Clean up as in R9.
- **TC2. Quiet fills:** non-curated themes get them (`crates/app/src/theme_colors.rs:422-426`).
  Curated themes use the app-redesign preview's 5.5%/9.5% (`assets/themes/src/curated.py:160-161`),
  the later spec. OK.

## icon (October 6)

- **I1. Met** (code). `crates/app/resources/app-icon.svg` is the framed Z, and
  `tooling/bundle-mac.sh:83-92` builds the `.icns` from it. The Dock icon itself wasn't seen.

## jetbrains (October 5)

- **J1. §1 Diff colors: met** (code). They use `editor_diff_hunk_*_background`
  (`crates/app/src/diff_panel/rows.rs:220-221`).
- **J2. §2 Gray switch: replaced** by theme-colors §3, which tints the selected side with
  the accent (`crates/app/src/shell/title_bar.rs:143-166`). That is the later decision. Its
  selected label reads dimmer than the unselected one (R3), which is what this topic
  complained about.

---

## workspaces (October 4–7, with `progress.md`)

Almost everything here is built as decided or as later changed. What's left is wording,
one dead hint, menu consistency and a few raw values.

### W1. §13 The New Workspace picker still advertises "Ctrl-↩ Open Another" (seen, S)
- **Decided (changed after it was built):** "the Open marks (and Cmd-Enter) are gone."
- **Now:** The footer reads "↩ Open   Ctrl-↩ Open Another" (`img/workspaces-new-picker.png`;
  `crates/app/src/new_space_picker.rs:448-458`). Nothing binds that key.
- **Fix:** Remove the second hint.
- **Fixed (December 15):** the hint is gone.

### W2. Menus in the same view are built three ways (seen, S)
- The workspace row menu has icons on every entry (`img/workspaces-row-menu.png`;
  `crates/app/src/spaces_view/space_row.rs:484-564`). The split menu (Shell, New
  Thread…, `img/workspaces-split-menu.png`), the tab menu (`spaces_view/tabs.rs:548-552`)
  and the pane menu (`spaces_view/panes.rs:714-789`) have none.
- The pane menu's Split Right/Down split straight into a shell, while the header buttons
  ask Shell or New Thread… (`panes.rs:447-501`).
- **Fix:** Give every Workspaces menu icons (or none), and make the pane menu's Split entries
  the same submenus as the header buttons.

### W3. §16 The command palette doesn't look like its mock (seen, S)
- **Decided:** "mixes places … with actions (Split Right, New Worktree…, Rename Tab), each
  with its shortcut." The user later split it into Cmd-Shift-P for actions and Cmd-P for
  Go To.
- **Mock** (`design/workspaces/topics-nav.js:26`): Title Case actions with icons, "Actions"
  and "Places" groups, and 28 px rows at 13 px.
- **Now:** Every row is Zed's raw "agentz: check for updates", "agentz: go to", …, 33 px
  tall at 14 px, with no icons or groups (`img/workspaces-command-palette.png`;
  `crates/app/src/command_palette.rs:68-72`, `:296`). The "agentz:" prefix is on every
  entry, so it tells nothing.
- **Fix:** Drop the app's own namespace, title-case the names ("Check for Updates"), and add
  the action's icon where it has one.

### W4. Ctrl-P doesn't open Go To from a focused terminal on Linux (seen, S)
- **Now:** With a shell pane focused, Ctrl-P went to bash, which recalled its last command
  (the `echo "inherited-…"` line in the right pane), and Go To didn't open
  (`img/workspaces-ctrl-p-in-terminal.png`). On macOS it's Cmd-P, so there's no clash.
- **Fix:** On Linux, have Workspaces' Go To binding win over the terminal, as Zed's
  `workspace::ToggleFileFinder` does, or document Ctrl-Shift-P → Go To.

### W5. The two sidebars' empty states don't match (seen, S)
- **Agents sidebar:** "No threads yet" / "No projects yet", 12 px, top left, no action
  (`crates/app/src/sidebar/thread_list_rows.rs:605-614`; `img/app-redesign-light-welcome.png`).
- **Workspaces sidebar:** "No workspaces yet" with a New Workspace… button, centered
  vertically (`crates/app/src/spaces_view/sidebar.rs:165-182`; `img/workspaces-empty.png`),
  while the main area beside it repeats New Workspace… in its Get Started list.
- **Fix:** Pick one sidebar empty style (the Agents one, since the main area already has the
  call to action) and use it in both.

### W6. §6 The hover details mix two text colors (seen, S)
- The branch and "1 file changed" rows are full text color. The commit and path rows go
  through `details_row` at 75% (`crates/app/src/spaces_view/space_details.rs:37`, `:49`,
  `:78`; `crates/app/src/sidebar/details.rs:179-187`; `img/workspaces-hover-details.png`).
- **Fix:** Send every row through `details_row`.

### W7. §9 The focus outline uses `text_accent`, not the theme's pane token (code, S)
- `crates/app/src/spaces_view/panes.rs:633-637` uses `text_accent`; the theme has
  `pane_focused_border` for this. The outline itself is right
  (`img/workspaces-split-panes.png`).
- **Fix:** Use `pane_focused_border`. `with_accent` already sets it.

### W8. Raw values in the Workspaces code (code, S)
- The tab rename field is `w(px(120.))` (`spaces_view/tabs.rs:464`).
- The Save Layout dialog hand-builds a 28 px input (`crates/app/src/save_layout_modal.rs:187`)
  instead of `controls::field_frame`.
- The worktree dialog's project icon is 14 px (`crates/app/src/spaces_view/worktree_modal.rs:426`);
  the rest use 16 px.
- The 26 px second-line indent is written out in both `spaces_view/space_row.rs:226` and
  `spaces_view/shelves.rs:171`.
- In the New Worktree dialog, Pasture's explanation is in the warning color and Worktree's
  is muted (`img/workspaces-new-worktree.png`), so one choice looks like an error.
- **Fix:** Use `field_frame`, a shared constant and the same icon size. Keep both
  explanations muted, or move the warning to "slow, and as big as the project" only.

### W9. Met as decided or as later changed (code; panes seen)
- §1 rows, §2 worktree nesting with a connector and collapse, and §3 the two-line Agents
  list.
- §5 the fuller menu, with Delete Worktree Checkout… (`space_row.rs:484-564`, `:634-718`).
- §6 git at a glance, and §7 "Tab N" with Cmd-1…9 tooltips.
- §8 the pane header: title first, folder relative to the workspace, buttons on hover
  (`img/workspaces-split-panes.png`).
- §9 the accent outline.
- §10 drag targets: edges split, the middle swaps (`spaces_view/pane_drag.rs:166-184`).
- §11 the split buttons.
- §12, replaced by the empty-states round's Get Started.
- §14 Save Layout, and §15 the New Worktree dialog: base picker, one line per kind, where it
  lives, no Open with.
- §17 the badge, colored by the most urgent state (`crates/app/src/shell/attention.rs:155-176`).
- §18 find in the terminal, and §19E the shortcut sheet, by focus
  (`img/workspaces-shortcut-sheet.png`).

## new-workspace (October 10)

- **NW1. §10 B Settings › "Start from origin": not built** (code, ask the user). It's a
  default for a switch that only §4 A had. The user picked §4 B, a Fetch button, which is
  built (`crates/app/src/branch_picker.rs:257-298`). Ask whether §10 B is dropped. Otherwise
  it needs a switch first (M).
- **NW2. Met:**
  - §1 "From main" chip (`crates/app/src/agent_view/checkout_pickers.rs:67-122`).
  - §2 the default base.
  - §3 search, marks and remote branches (`branch_picker.rs:232-239`, `:306-313`).
  - §6 the branch renamed after the title (`crates/agentz_server/src/server/workspace_setup.rs:543`).
  - §8 steps on the first message, with Retry and Use Local
    (`crates/app/src/agent_view/workspace_setup.rs:85-118`, `:243-280`).
  - §11 the same list in the Workspaces dialog.
- **NW3. Raw sizes in the setup steps** (code, S): the steps are `h(px(22.))` and the card
  is `w(px(360.))` (`agent_view/workspace_setup.rs:71`, `:125`). Use the column width and
  `DynamicSpacing`.

## pane-threads (October 4)

### PT1. §4 The comment "make it consistent" isn't met: Linux and web confirms are GPUI's unthemed fallback (seen, M)
- **Decided:** "A macOS alert", with the comment: "idk, make it consistent, if all the
  alerts use macos alert then yes, if not use the common one".
- **Now:** The app has two kinds of confirms:
  - 29 files use its own themed `confirm_dialog.rs`.
  - 26 `window.prompt` calls in 14 files use the system prompt: Delete thread, Delete
    Worktree Checkout, Close pane, Revert, Restart Server and more
    (`crates/app/src/sidebar/thread_menu.rs`, `crates/app/src/spaces_view/space_row.rs`,
    `crates/app/src/settings_page/machines_page.rs`, `crates/app/src/updates/run.rs`, …).
  - The app never calls `set_prompt_builder`, so on Linux (and the web) those prompts are
    GPUI's `fallback_prompt_renderer` (`crates/gpui/src/window/prompts.rs:73`). That is a
    white box with black-outlined, full-width stacked buttons on the dark app
    (`img/pane-threads-linux-prompt.png`).
  - Escape didn't close it, and clicks went through to the app behind it: the worktree
    dialog opened under it.
  - Zed sets its own `ui_prompt` renderer on Linux
    (`references/zed/crates/ui_prompt/src/ui_prompt.rs:20-27`).
- **Fix:** Call `cx.set_prompt_builder` with a renderer that draws `confirm_dialog`'s frame,
  on Linux and the web at least, as Zed does. That makes every alert the "common one".
- **Fixed (December 15):** `crates/app/src/themed_prompt.rs` is the prompt builder off macOS:
  `confirm_dialog`'s frame over a dimmed window, Enter for the first answer, Escape for Cancel
  (or a lone OK), and nothing behind it takes clicks.

### PT2. §3/§4 Wording was changed without a decision (code, S)
- **Decided:** "Move to Agents"; the alert's line "Threads in the Agents list belong to a
  project."
- **Now:** "Move to Threads" (`crates/app/src/sidebar/thread_menu.rs:376`) and "Threads in the
  threads list belong to a project." (`thread_menu.rs:555`). c2ea1fdf renamed them; it
  wasn't the user's word. The switch still says "Agents"
  (`crates/app/src/shell/title_bar.rs:155`).
- **Fix:** Restore the decided wording, or ask the user if the list's name changed.
- **Settled (December 15):** the user's word is that the list is called Threads. The switch
  reads Threads | Workspaces, the menus "Move to Threads" and "Open in Threads", the alerts
  "Threads in the Threads list belong to a project." and "Its threads stay in the Threads
  list.", and the docs and comments say the Threads view.

### PT3. Met (code)
- §1/§2 rows like Archived, remembered and closed.
- §3 Rename, Move…, Delete, and no Archive.
- §5 the faint list name (`crates/app/src/sidebar/search.rs:198-239`).
- §6 the chip offers a worktree, a pasture or the checkout, per the comment
  (`crates/app/src/agent_view/checkout_pickers.rs:317-338`).
- §7 the folder in the title bar (`checkout_pickers.rs:615-648`).

## dragging (October 5)

### D1. §4 The dragged workspace row's place is hidden and the rows slide, which is option C (code, M)
- **Decided:** B, "its own place dims, and the row it's over is shaded as today", with the
  comment "a little less dimmed i guess".
- **Now:** The place is `.invisible()` and the other rows slide aside with `SlideDrag`
  (`crates/app/src/spaces_view/sidebar.rs:108-119`). That is option C's gap, which wasn't
  picked, and nothing is shaded. The lifted copy is right (`crates/app/src/slide_drag.rs:229-239`).
- **Fix:** Keep rows in place, draw the place at about 50% (the mock had 35%; the user asked
  for less dimming), and shade the row under the pointer. Or ask whether the slide, which
  the thread cards also use, is now wanted.

### D2. §2 "Jump" waits 250 ms first (code, S, probably intended)
- The layout changes only after the pointer rests 250 ms (`PANE_DROP_PREVIEW_DELAY`,
  `crates/app/src/spaces_view/pane_drag.rs:160`), then snaps. Confirm with the user before
  changing it.

### D3. Met (code)
- §1 the pane at 45% at its new size (`pane_drag.rs:152`).
- §3 the raised tab with a shadow (`crates/app/src/spaces_view/tabs.rs:315-338`).
- **Polish:** three hand-written shadows (`tabs.rs:321`, `pane_drag.rs:346`,
  `slide_drag.rs:232`) where `ElevationIndex` shadows exist. S.

## project-copies (October 10)

- **PC1. Met** (code), with §2/§4 replaced by subthreads-machines §9A:
  - §1 one name everywhere (`Machines::project_label`, `crates/app/src/sidebar/thread_card.rs:444`,
    `:711`).
  - The machine picker's per-copy line with differences in the warning color
    (`crates/app/src/project_copies.rs:51-72`, `:138-246`).
  - A 5 s refresh (`crates/agentz_server/src/server/startup.rs:49`).
  - With one machine in the run, none of this showed on screen.

---

## archive-cleanup (October 18)

### AC1. Met, with control inconsistencies on the page (seen, S)
- **Built** (`img/archive-cleanup-storage.png`; `crates/app/src/settings_page/storage.rs`,
  `crates/app/src/settings_page/storage/cleanup.rs`):
  - Cleaning up heads the page.
  - Every rule is off.
  - The 8-day inactive switch.
  - The after-archive menu: Never / Right away / After a day / After a week / After a month.
  - The kept reasons, Clean Up Now with Last run, and "No thread uses this worktree".
- **Polish:**
  - "Clean Now" is a small bordered 12 px button, while General's "Check Now" is plain text
    with no frame (`img/app-redesign-settings-sheet.png`). Two button looks on neighboring
    pages.
  - "Clean Now" stays enabled with "0 B now".
  - The storage bar's 4–6 px height doesn't match the 10 px bars app-redesign §3 asked for.
- **Fix:** One settings action-button style (`controls` Outline), disabled at 0 B.

## open-in-editor (October 18)

- **OE1. Moved into the thread panel by later rounds** (thread-panel and thread-panel-2):
  "Open In…" is a panel row now (`img/app-redesign-window.png`).
  - The menu is met: last-used first with ⌘⇧O, Show in Finder / Show in Files / Show in
    File Explorer, Copy Path, "No editor found" disabled, and "Opens over SSH. Needs your
    key on …" (`crates/app/src/open_in_editor.rs:126`, `:137-181`, `:254-357`).
  - The file-header button is built (`crates/app/src/diff_panel/rows.rs:140-160`); it's
    hidden on Linux with no editor, as decided.
- **OE2. Wording** (code, S): "Open In…" (`open_in_editor.rs:304`, `:319`) sits next to "Open
  in {editor}". Zed and the rest of the app use "Open in". Also, on a new thread the panel's
  "Local" row is centered while "This Computer" above it is left-aligned
  (`img/open-in-editor-panel-light.png`). Use one alignment.

## notifications (October 8), sounds (October 6), sounds-2 (December 9)

- **N1. Met** (seen, `img/notifications-page.png`):
  - Never / When in another thread / When in another app / Always.
  - Volume first, playing on release.
  - "System notifications" and "Shows a system notification…".
  - The Notifications page with a bell after Appearance.
  - Panes counted the same (`crates/app/src/shell/attention.rs:100-146`).
  - sounds-2's files: t3code's completion, t3code's input and the synthesized wooden tap
    (`crates/app/src/sound.rs:2-5`, `:35-37`).
- **N2. Stale description** (seen, S). "Sound when finished" still says "…and a soft click as
  it waits on background work." (`crates/app/src/settings_page/notifications.rs:69`), but
  sounds-2 §3 made it a soft wooden tap. Say "a soft tap".

## planned-ui (December 10)

### P1. §3 Lineage mixes queued subthreads into Running, and its type is tiny (seen + code, M)
- **Decided:** "Two groups under Lineage: Running … then Queued, in the order they'll start,
  with their place (Next, #2, …)."
- **Now:** One "Running" group. Queued rows sit in it, reading "Queued"
  (`crates/app/src/thread_inspector/lineage.rs:104-116`,
  `crates/app/src/thread_inspector/lineage_tree.rs:168`). The heading counts running rows
  only. A test asserts there is no Queued heading
  (`crates/app/src/agent_view/tests/subthreads_panel.rs:63-72`).
- **On screen** (`img/planned-ui-lineage.png`): "Lineage · 2 running" and "Running" are
  10 px muted. Each title truncates ("Find where the login v…") beside a 10 px "Subagent"
  tag and the time, in the 280 px panel.
- **Fix:** Add the Queued group with Next/#N, count queued in the heading, and update the
  test. Raise the headings to the app's group-header size (C2), and drop or shorten the
  "Subagent" tag so titles get the width.
- **Fixed in part (December 15):** Queued is its own group after Running, its rows marked Next,
  #2 and so on, and the heading counts both ("Lineage · 4 running · 2 queued"). Still open: the
  headings' size and the "Subagent" tag.

### P2. §15 Restart Server… asks twice on the background-update path (code, S)
- **Now:** The alert "Couldn't hand over to the new server" is right. Its Restart Server…
  then opens a second system prompt, "Restart the background server?" / "Agents that are
  working now will stop." (`crates/app/src/updates/run.rs:432-441`). On Linux that second
  prompt is the white fallback (PT1). The confirm dialog's icon tile is always red
  (`crates/app/src/confirm_dialog.rs:486`), even for this Warning.
- **Fix:** Drop the second prompt; the alert already says what stops. Tint the tile by
  severity.
- **Fixed in part (December 15):** Restart Server restarts directly on both paths
  (`updates/run.rs` and Settings › Machines), and the button lost its ellipsis. Still open: the
  icon tile's tint.

### P3. Met (code; §7 seen)
- §1/§2 the settings sheet with a 226 px list, "Search settings…", "No Results" and Reset
  to Default (`crates/app/src/settings_page.rs:114`, `:312`). Its size follows app-redesign
  §6.
- §4 the subthreads card in start order, with "Done · …" and "Failed · …"
  (`crates/app/src/agent_view/delegation.rs:38-89`, `:211-269`).
- §5 No limit (`crates/app/src/settings_page/general.rs:588-631`).
- §6 the Stop confirm with a ticked box.
- §7 time, pencil and Copy on hover (`img/planned-ui-edit-hover.png`).
- §8–§10 the editing chip, 80% dimming, Put back, and "Edited · N messages replaced".
- §11 "refused to respond" and "Stopped at the output limit"
  (`crates/app/src/agent_view/turn_marks.rs:22-46`).
- §12 the update divider.
- §13 and §14 the storage rules (`img/archive-cleanup-storage.png`).

### P4. Inconsistencies inside these features (code, S)
- A failed subthread row uses `IconName::Close` (`delegation.rs:238`); Lineage and the
  refusal row use `XCircle` (`lineage.rs:455`, `turn_marks.rs:30`).
- "Show more" is a Plus in the card but a chevron in Lineage (`delegation.rs:107-117`,
  `lineage.rs:201-203`).
- Conversation dividers are spaced two ways: `pt_3`/`gap_3`
  (`crates/app/src/agent_view/message_edits.rs:421-423`) and `py_2`/`gap_2`
  (`turn_marks.rs:85-86`).
- **Fix:** One failure icon, one show-more control and one divider helper.

## next-ideas (December 11)

### X1. §12 Code blocks are monochrome again (seen, L or ask)
- **Decided:** "The fence's language … picks a highlighter and the theme's syntax colors
  paint it."
- **Now:** f37b72d8 (December 14, "drop … tree-sitter", no body) left
  `crates/markdown/src/language.rs:43-55` a stub that returns no highlights. The `tsx`
  block in `img/app-redesign-window.png` is plain. Nothing records the user dropping it.
- **Fix:** Ask the user. If wanted, restore `language/` and the grammars from `f37b72d8^`,
  with the web build's grammars behind a feature if size was the reason.

### X2. §3 The Waiting list was removed from the title bar (code, ask)
- The same commit deleted `waiting_list.rs` and the title-bar button. Only the system
  notifications remain. Ask the user. Either restore it or fix the docs that still describe
  it (`docs/architecture.md:144`, `:1667`, `:3919`, `:4202`, `:5304`). With app-redesign R1
  it would sit in the sidebar head.
- **Fixed (December 15):** `docs/architecture.md` no longer describes the Waiting list or its
  title-bar button.

### X3. §6/§7 The diff panel header is 10–11 px throughout (seen, S)
- **Now:** "Alt-↓ next", "0/1 viewed", "Added +1 −0", "Viewed" and "Against main" are 10–11 px
  (`img/next-ideas-diff-panel.png`, `img/next-ideas-diff-header-zoom.png`; `crates/app/src/diff_panel/rows.rs:205`, `:235`).
  The shortcut is plain text rather than a `KeyBinding` (`crates/app/src/diff_panel/header.rs:322-327`).
- The skeleton shows only before the first load. Changing scope later shows plain
  "Loading…" (`crates/app/src/diff_panel.rs:231`, `:325`).
- **Fix:** Use the meta size (R2), draw the key with `KeyBinding`, and show the skeleton for
  every load with no diff.

### X4. §11 "Three lines" is approximated by 180 characters (code, S)
- `LONG_ERROR_CHARACTERS = 180` (`crates/app/src/agent_view/notices/error_text.rs:12`). A
  shorter error with no line breaks that wraps past three lines in a narrow column isn't cut.
- **Fix:** Measure the wrapped lines.

### X5. §5 The diff panel's Undo toast isn't the sidebar's toast (code, S)
- The spec says "the same toast as A". `crates/app/src/diff_panel/undo.rs:160-190` styles its
  own, with `bottom(px(22.))`, and writes ⌘Z as text (`undo.rs:221`). The sidebar's is
  `crates/app/src/sidebar/undo.rs:152-176`.
- **Fix:** Share one toast component.

### X6. Met (code)
- §1 messages in Go To with "You:"/"Agent:" and "Searching messages…".
- §2 a 200 ms hint delay (`crates/app/src/sidebar/switching.rs:32`), though the hint is 11 px
  text at 16 px tall (`switching.rs:157-166`) against the mock's 12/20.
- §4 multi-select counts.
- §6 the keys.
- §8 Copy and Open as Markdown (`img/shell-card-menu.png`).
- §9 150 ms slides.
- §10 200 ms height animation.
- §13 the 360 px cap.

---

## App-wide consistency (the sidebar, title bar, threads, Settings, dialogs, menus and Workspaces)

The app's own scale: the rem is 16 px at the default 14 px text size
(`crates/app/src/text_size.rs:19-23`). `LabelSize::Default` = 14, `Small` = 12,
`XSmall` = 10, `Large` = 16; `text_xs()` = 12 and `text_sm()` = 14.

### C1. Text under the floor and off the scale (code, S each, M together)
- **105 `LabelSize::XSmall` (10 px) uses.** The most visible:
  - the draft badge and the machine tag on draft cards (`crates/app/src/sidebar/thread_card.rs:810`,
    `:902`); the same machine label is 12 px on a thread card (`thread_card.rs:555`), so
    adjacent cards differ;
  - the Lineage headings (`crates/app/src/thread_inspector/lineage.rs:417`);
  - the mention-menu headers (`crates/app/src/mention_menu.rs:444`);
  - the Updates dialog's column heads (`crates/app/src/updates/dialog.rs:146`, `:153`);
  - "Not sent" (`crates/app/src/agent_view/notices.rs:193`);
  - the Welcome headings (below).
- **Hard-coded 10–11 px:**
  - key hints at 10.5 (`crates/app/src/controls.rs:475`) and status badges at 11
    (`controls.rs:535`);
  - the permission key hints at 10 (`crates/app/src/agent_view/permissions.rs:192`;
    "Alt-Shift-A" in `img/app-redesign-composer-zoom.png`);
  - the model picker's `secondary_size()` at 11, used 10 times
    (`crates/app/src/model_picker/render.rs:50-51`);
  - 11 px at `crates/app/src/usage_timeline.rs:41`, `crates/app/src/secret_card.rs:419`,
    `crates/app/src/agent_view/delegation.rs:871` and `crates/app/src/agent_view/subagents.rs:142`.
- **13 px, a step `LabelSize` doesn't have, in 37 places:**
  - 24 × `rems_from_px(13_f32)`, plus `CONTROL_TEXT_SIZE` and `ROW_TEXT_SIZE`;
  - in the tool calls, work groups, subthreads, permissions, `confirm_dialog.rs` and the
    agent page.
- **Fix:** Make the R2 scale named sizes and move these onto them.

### C2. Group and section headers are drawn nine ways (seen + code, M)

| Where | Style |
|---|---|
| Settings section (`crates/app/src/settings_page/rows.rs:59`) | 14 px semibold |
| Settings nav group (`crates/app/src/settings_page/nav.rs:349-351`) | 12 px medium, muted |
| Sidebar group (`crates/app/src/sidebar/shelves.rs:51-52`) | 12 px medium, colored |
| Workspaces "Agents" (`crates/app/src/spaces_view/agents.rs:108-110`) | 12 px medium, muted, with a rule |
| Context menu `ListSubHeader` | 12 px regular |
| Lineage (`thread_inspector/lineage.rs:417`) | 10 px |
| Mention menu (`mention_menu.rs:444`) | 10 px |
| Model picker (`model_picker/render.rs:58`) | 11 px |
| Welcome "GET STARTED" (`crates/app/src/welcome.rs:60-68`) | 10 px UPPERCASE in the code font, the only UI text in the code font, with a `BorderVariant` divider |

See `img/app-redesign-light-welcome.png` and `img/workspaces-empty.png`.

- The Settings nav groups also repeat their first item ("Threads › Threads", "Agents ›
  Agents", "Machines › Machines"), and the first group is the lowercase brand "agentZ"
  (`nav.rs:19`; `img/app-redesign-settings-sheet.png`).
- **Fix:** One `group_header()` (the Settings nav style) used everywhere. Welcome in the UI
  font, not uppercase.

### C3. Menus, pickers and palettes are three densities (seen, M)
- Context menus (the card menu, title menu, row menu and split menu) are 12 px text in 20 px
  rows with 12 px icons (`img/shell-card-menu.png`, `img/shell-title-menu.png`,
  `img/workspaces-row-menu.png`).
- The command palette and shortcut sheet are 14 px in 27–33 px rows
  (`img/workspaces-command-palette.png`, `img/workspaces-shortcut-sheet.png`).
- The model picker is 12 px in about 29 px rows (`img/shell-model-picker.png`).
- The thread card menu and the thread title menu hold different sets for the same thread:
  the card has Snooze and Project Settings, the title menu doesn't.
- **Fix:** One row height and text size for menus, and one for searchable pickers (Zed's
  `ListItem` at the R2 UI size). One menu builder for a thread, so both menus list the same
  actions.

### C4. Modals come in three frames (code, M)
- **`elevation_3` modals** (`machine_modal.rs:437`, `pair_modal.rs:358`,
  `user_account_modal.rs:371`, `save_layout_modal.rs:184`, `snooze.rs:428`, all in
  `crates/app/src`): 8 px radius, a `border_variant` frame
  (`crates/ui/src/traits/styled_ext.rs:6-11`), and a plain 14 px title.
- **`dialog_frame`:** 12 px radius, `border`, and `dialog_title` at a fixed `px(15.)` semibold
  that doesn't follow the text size (`crates/app/src/controls.rs:495-501`).
- **`confirm_dialog.rs:462-501` and `updates/dialog.rs:233-249`:** copies of
  `dialog_frame` with 14 px semibold titles and 13 px bodies.
- **The system prompt** on Linux and web (PT1).
- **Text fields:** five modals draw their own `rounded_md` box with no focus ring
  (`machine_modal.rs:325-333`, `pair_modal.rs:237-244`, `user_account_modal.rs:298-303`,
  `save_layout_modal.rs:188-195`, `snooze.rs:452-461`) instead of `controls::field_frame`.
- **Backdrops:** 0.45 behind sheets (`crates/app/src/shell/sheets.rs:125`), and 0.25 or 0.4
  behind modals (`crates/app/src/shell.rs:1008`, `crates/app/src/agent_login/login_dialog.rs:230`).
- **Fix:** One modal frame (`dialog_frame`, rem-sized title), `text_field()` everywhere, and
  one backdrop constant.

### C5. `border_variant` still reaches the screen (code, S)
- AGENTS.md: "Lines are `border`, never `border_variant`." `elevated()` draws every
  `elevation_1/2/3` popover and modal (about 30) in `border_variant`
  (`crates/ui/src/traits/styled_ext.rs:10`). `quiet()` equalizes it for Zed themes, but
  `with_accent` doesn't for the curated ones (`crates/app/src/theme_colors.rs:420-427`),
  where the two differ (`#…16` against `#…0f`).
- **Fix:** Set `border_variant = border` in `with_accent`.

### C6. Lines faded below `border` (code, S)
- Over an 8%-alpha `border`, these are nearly invisible:
  - `crates/app/src/thread_inspector/rows.rs:65-67` (0.65)
  - `crates/app/src/artifacts_list.rs:70` (0.55)
  - `crates/app/src/slider.rs:61` (0.55)
  - `crates/app/src/usage_timeline.rs:841` (0.45)
  - `crates/app/src/diff_panel/loading.rs:29` (0.4)
  - `crates/app/src/agent_view/find.rs:526` (0.6)
- **Fix:** Plain `border`.

### C7. Radii and cards (code, S)
- **Row hover:** 4 px in the arrange menu, 6 px on sidebar cards, 7 px in the model picker
  and the sidebar foot (`crates/app/src/sidebar/parts.rs:40`), and 8 px in the inspector and
  nav.
- **Cards in one thread:** tool cards 6 px, setup/elicitation/secret cards 8 px, and the
  permission card 12 px (`crates/app/src/agent_view/permissions.rs:132`, `:311`;
  `crates/app/src/setup_card.rs:243`).
- **Settings and Usage boxes:** 8 px (`settings_page/rows.rs:127`) against 12 px
  (`crates/app/src/usage_view/rows.rs:165`) in the same sheet family.
- **Fix:** Three radii: rows 6, cards 8, sheets and dialogs 12.

### C8. Ad-hoc grays and raw colors (code, M)
- 14 different `text_muted.opacity(x)` values (0.12–0.85) in 19 places, for example
  `sidebar/thread_card.rs:166`, `spaces_view/space_row.rs:155` and `diff_panel/rows.rs:228`.
- `on_fill_color` dark is a literal `hsla` (`crates/app/src/controls.rs:149`). The toggle
  knob is `gpui::white()` (`crates/app/src/model_picker/render/controls.rs:451`).
- **Fix:** A `faint_text` token, and theme colors for both.

### C9. Text that ignores the text size (code, S)
- `dialog_title` `px(15.)` (`controls.rs:499`), the theme tile names `px(13.)`
  (`settings_page/appearance.rs:156`), and the in-thread card headers' `px(14.)`/`py(px(10.))`
  padding (`setup_card.rs:250-251`, `crates/app/src/elicitation_card.rs:537-538`,
  `secret_card.rs:530-531`).
- The app has 40 `.px(px(` and 34 `.py(px(` in total.
- **Fix:** `rems_from_px` and `DynamicSpacing`.

### C10. In the thread (seen, S)
- **Native subagent cards:** each card ends in a full-width band holding only a centered
  expand icon (`img/shell-subagent-cards.png`), which reads as an empty row.
- **Code text in one thread is three sizes:** markdown code 13.5 px, tool output and diff
  lines 12 px, and line heights of 17, 18 or 20 (`crates/app/src/agent_view/tool_call.rs:623`,
  `:635`; `crates/app/src/agent_view/tool_call_details.rs:155`).
- **The question card** (`img/shell-question-card.png`): its option labels and descriptions
  are 12 px, under the 14 px body above them, and "Submit" is a tinted outline next to a
  plain "Decline".
- **Fix:** Fold the expand icon into the card header. Give code one size and line height.
  Use the UI size for the question options.

---

## Top 15 fixes across these rounds, ranked by what users see most

1. **Make every confirm the app's own dialog (PT1, M).** On Linux and the web, 26
   `window.prompt` confirms are GPUI's white fallback box: unthemed, Escape doesn't close it,
   and clicks reach the app behind it. Set a prompt builder that draws `confirm_dialog`'s
   frame, as Zed's `ui_prompt` does.
   **Fixed (December 15).**
2. **Build app-redesign §4's chrome (R1, L).** Remove the 40 px title bar and the second 36 px
   header. Make the sidebar full height with toggle and New Thread at the top and Workspaces /
   Usage & Stats / Settings at the foot, under one 50 px pane header.
3. **Apply app-redesign §3's type scale (R2, C1, L).** 14 px UI, 15 px prose at 1.6, nothing
   under 12.5 px, as named sizes. Remap `LabelSize::Small`/`XSmall` and the 10–11 px literals.
4. **Fix the accent (R3, S).** A non-blue accent gives navy fills under accent text, and the
   selected Agents | Workspaces side reads dimmer than the other. Derive `info*` from the
   accent.
   **Fixed (December 15).**
5. **One width for the thread's bottom stack (R4, S).** The composer (736), plan strip (712)
   and cards/text (696) step in three times.
6. **Restore code-block colors, or confirm they were dropped (X1, L).**
7. **One modal frame, title and field (C4, C5, M).** Three frame families, `border_variant`
   on elevated surfaces, a `px(15.)` title, and five hand-drawn inputs without a focus ring.
8. **One menu density (C3, M).** Context menus at 12 px/20 px rows, palettes at 14 px/33 px,
   the model picker at 12 px. The card menu and title menu also list different actions for
   the same thread.
9. **One group header (C2, M).** Nine header styles, including 10 px uppercase code-font
   "GET STARTED". Also drop the Settings nav's repeated group/item names.
10. **Reply prose and your bubble per §5 (R5, S).** 15 px at 1.62, no 90% fade, and an
    `element_background` bubble at the mock's padding.
11. **Lineage: Running, then Queued, at a readable size (P1, M).**
    **Fixed in part (December 15):** the Queued group; the size is still open.
12. **Settings › Appearance's Accent row (R7, S).** Put the pills on their own line, use the
    same sub-header style, and give the surface tiles equal widths.
    **Fixed in part (December 15):** the pills' own line and the tiles' widths; the sub-header
    style is still open.
13. **Empty states (R6, W5, S).** The bare one-line Usage sheet, and the two sidebars'
    different empty styles. Also dim the title bar and drop tooltips under the sheet's
    backdrop.
    **Fixed in part (December 15):** the title bar's dim and the tooltips; the empty states are
    still open.
14. **The workspace row drag as picked (D1, M).** The place dimmed (lighter than the mock)
    and the target shaded, instead of option C's hidden place and sliding rows.
15. **Small wording and dead hints (W1, PT2, N2, OE2, P2, S).** Drop "Ctrl-↩ Open Another".
    Restore "Move to Agents" and "Threads in the Agents list…". Change "a soft click" to
    "a soft tap". Use "Open in…". Drop the second Restart prompt.
    **Fixed in part (December 15):** "Ctrl-↩ Open Another" and the second Restart prompt are
    gone, and the list is Threads everywhere (the user's word); "a soft tap" and "Open in…" are
    still open.

Questions for the user before building: X1 (code colors), A1 (the window background), NW1
(the Start from origin default) and D2 (the drag delay). X2 (the Waiting list) and PT2 (Agents
or Threads) are answered: the docs no longer describe the list, and the list is Threads.
