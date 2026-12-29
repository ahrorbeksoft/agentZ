# 10. Changes and lists. Three parts, each picked by itself ("10 A" is A in all three)

Picture `img/10-changes-lists.png`, drawn by `r10.js`.

## 10.1 Changes with nothing changed (settles w3-8). `crates/app/src/diff_panel.rs`, `diff_panel/header.rs`, `shell/changes_panel.rs`

**In both, needs no pick:**
- As t3code: while no turn has finished (`DiffStatus::NoTurns`: a new thread, a plain shell) and the user picked no scope, Changes shows `AgainstBase`, and the scope menu leaves out "Latest turn" and "Turn". "No finished turns yet." goes.
- "Changes vs main" is in the scope menu, first, ticked while it shows. Today only the Details row opens it, and then the menu has no tick at all. The name is `ThreadDiff::base_ref`; "Changes vs base" until it's known.
- A bug in 0.8.3: with Changes open at the empty Latest turn, a click on Details' "Changes vs main +4 −1" closes Changes instead of showing those lines (`thread_inspector/git.rs`, `render_changes_block`: with Changes open in any
  scope the row dispatches `ToggleDiff`, tooltip "Hide Changes"). The row hides Changes, and looks selected, only while Changes shows `AgainstBase`; in any other scope it emits `OpenChangesAgainstBase`. So the view needs the scope, not only `is_diff_open`.

**A (pick): it goes there by itself.** The scope is automatic until the user picks one in the menu or by the Details row (which is picking Changes vs main): the latest turn if it changed files, else `AgainstBase`.
- Decided when Changes loads and when a turn ends, never by the 5-second refresh, so a page doesn't change under its reader. The pick is kept per thread while the app runs, as the scope is now.
- While it's automatic and shows `AgainstBase` because the latest turn was empty, the right end of the summary line ("Against main", 12 px muted) says "The latest turn changed no files." With no finished turn it says "Against main".
- Keep the skeleton until the second answer is in: no flash of the empty page.
- Nothing against main either: the menu reads "Changes vs main" and the page "No changes against main.", as today. No base branch: it stays at Latest turn with today's line.
- Picking Latest turn shows the empty page as today, and stays.

**B: a button under the line.** Under "The latest turn changed no files." (14 px muted, centered), 12 px below: a gray outlined button as tall as the app's others (28 px, 13 px text, radius 6;
`ButtonLike`, `ButtonStyle::Outlined`, as `render_changes_button`'s): icon `Diff` 14 px muted, "Show Changes vs main", then +4 −1 (`diff_stat`). It sets `AgainstBase`. Only when there are some: the counts are the store's `keep_base_changes`, which the Details row reads. The same under "Turn 3 changed no files."

Must not break: Ctrl-D still closes Changes when it shows, `set_scope` keeps the finished turns, Revert only for turns, `diff_panel/tests.rs`.

## 10.2 Two lists of files (settles w3-28). `diff_panel/file_list.rs` only

The file tree stays as picked (panels 13 A). No pick is changed: these rows were made after the agent panel's, without one.

**A (pick): rows like the tree's**, as `file_explorer/render.rs`'s search results (`row_frame`, `render_result`): 24 px, edge to edge, no rounding, 10 px at the left, gap 6.
- Current file `ghost_element_selected`, pointed at `ghost_element_hover`. Icon 14 px and name 12 px in git's color by `DiffFile::change`: Added `Color::Created`, Deleted `Deleted`, Modified and Renamed `Modified`.
- Folder 12 px `Color::Muted`, giving way before the name. Counts at the right, 12 px, 10 px from the edge, a 0 muted, as now.
- "2 files changed" stays (`list_heading`: 10 px placeholder, `px_3`). `ROW_INSET` goes, `ROW_HEIGHT` is the tree's.
- Keep: a click goes to the file and unfolds it, the marked row is the review keys' file, the whole path's tooltip, the `changed-file-*` selectors, the scrollbar.
**B: as today.**

## 10.3 Go To, commands and New Thread (settles w3-35). `go_to_picker.rs`, `command_palette.rs`, `new_thread_modal.rs`

`DialogFrame::Picker` stays (consistency 12: the pickers keep their own frame). A leaves Zed's widths (34 and 38 rem), which the first two were copied from.

**A (pick): one window.** All three `rems(36.)`, their lists `max_h(rems(24.))`.
- One head for the three, a helper in `dialog_layout.rs` (Go To's as it is): `px_3 py_2 gap_2`, about 40 px, magnifier 14 px muted, the search field, rule `border` below.
- Placeholders: "Go to a thread…", "Execute a command…", "New thread in…". The last takes the place of the label "New thread in…" and "Search projects…". In a sheet New Thread keeps its header and "Search projects…".
- One row, Go To's: `ListItem` inset, `ListItemSpacing::Sparse` (about 30 px), name 14 px, detail 12 px muted 8 px after it, a 14 px icon in the start slot where there is one. The palette's `py_px` goes; the project tiles go from 16 to 14 px.
- Commands have no icons: their names start under the magnifier. Their keys stay at the right, muted, and hidden on touch.
- `shell/dialog_fit_tests.rs`: the palette's 38 becomes 36; Go To isn't checked there, add it. The words for no match are w4-21's, not this. The shortcut sheet, Add Project and the icon picker share the frame but do other jobs: leave them.
**B: as today**, at Zed's sizes.
