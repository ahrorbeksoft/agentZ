# 8. Tabs in the side panel (settles w3-1, w3-13, w3-23, w3-24, w3-16, w3-17, w3-32; with them 45-18, 43-6, w3-33, and w7-8's part in tab_line.rs)

Picture `img/08-tabs.png`, drawn by `r8.js` (`t8/lib.js`: `layout()` has the widths). Code, all in `crates/app/src`: `tab_line.rs` (the line and a tab),
`shell/tabbed_panel/render.rs` (menus, buttons, the group), `tabbed_panel.rs` and `shell/tabbed_panel.rs` (what closes), `followed_tab.rs`,
`shell/tabbed_panel/tab_drag.rs`, `main.rs` (keys), `shortcut_sheet.rs`. Sizes are at the default text size and go through rems, icon and × included
(w7-8: `CLOSE_SIZE` and `ICON_SIZE` are px today and cut names with large text).

## Both options

**Widths.** A tab, from left to right: 12 px, icon 14, `GAP` 10 (7 today), the name (13 px, measured as now, +1), 7, the × 16, 8, right border 1. `whole` always
counts the ×'s room, for every tab that closes, not only the selected one: 69 px + the name (Changes 120, cart.ts 107, Shell 99).
| | Least | Widest |
|---|---|---|
| A tab | `min(whole, 128)` | `min(whole, 220)` |
| The selected one | `min(whole, 220)`, but at most the strip less 32 px | the same |
| The thread's own (`PanelTab::Own`, no ×, 12 px at its end) | `min(whole, 240)` | `min(whole, 360)` (w3-17) |
The strip's width is the kept `ScrollHandle`'s bounds; before the first frame take 160 for the selected one's least. They still grow alike from the least until
each name fits (small-and-wide 5 B, "titles that shrink properly": kept, only the floor is higher than today's 52 and 71 px). What doesn't fit scrolls, as now.
- `FollowedTab::follow` keeps the selected tab in view with 30 px of the next (or the one before) beside it, unless it's the last (or first). `is_in_view` stays as it is,
  so a line the user scrolled away stays there.
- At an end with more tabs out of sight, a 28 px fade from `tab_bar_background` to transparent over the strip (`linear_gradient`, as `sidebar/thread_card.rs`), without
  handlers, 1 px short of the bottom rule. It's a sibling of the scrolled `tabs` element, not a child of it. Never over the selected tab's ×.

**A cut name** (its tab is narrower than `whole`) uses the ×'s room too: it ends 12 px before the edge with its "…". Pointed at, the last 52 px fade to the tab's own color
(transparent, full from 40%) with the × on them. Never a hard edge through a letter.

**Pointing at a tab.** The name goes from `text_muted` to `text` and the × shows: 12 px, `icon_muted`, 16 px box, 8 px from the edge, as the selected tab's. No fill (Zed has none; the
selected tab's is the editor's color, which a hover fill would outshine). The × has the usual hover fill. The tab never changes its width.

**The selected tab** keeps a bottom border in its own color (`tab_active_background`) where the others have the rule: today it has none, so its name drops half a pixel when you select it.

**Icons** (w3-32). Every tab's icon is 14 px in a 14 px slot, a subthread's too: `SubthreadMark` gets a small size (14 px icon, no 22 px box) with the same corner sign (11 px, 5 px
out, cut out by 1.5) and a stopped one's icon still at half strength. All names start at one place, 3.5 px after a sign. `MARK_SIZE` and `+ (icon_size - ICON_SIZE)` go.
`a_subthreads_tab_has_its_mark` must still find the mark.

**Dragging.** The raised tab keeps its width in the line, so its name shows; its look stays (dragging 3 B: selected colors, `border_1`). Its shadow is `held_thread.rs`'s (0.16 on a light
theme, 0.45 on a dark one; w3-33). Held within `DRAG_SCROLL_EDGE` of an end with more tabs, the line scrolls (43-6: `scroll_while_held`, as `sidebar/drag.rs` and as
`git show e379a140` had it). Needed now that lines scroll sooner.

**Right-click menu** of any tab: Split Right, Split Down, Zoom In/Out as now | Close Tab (with its key), Close Others, Close All. No icons, so all words start at one place.
- Close Others keeps this tab and the thread's own; off (`disabled`) when there's no other. Close All is `close_group`, what the group's × "Close Group" does already.
- Both act on this group only, through `update_panel`, so views let go and focus goes back as for one tab. A terminal's tab closing leaves the terminal running, as now.
- The thread's own tab (full screen): its title's items first as now, then Split and Zoom with icons (w3-29), then Close Others (icon Close). No Close Tab, no Close All.

**+ menu**: Changes (Ctrl-D), File… (Ctrl-Shift-E), New Terminal, New Subchat. File… goes to the group, then dispatches `BrowseFiles`; only where the thread has files, as
Details' Files row.

**Keys and mouse.** Zed's, from memory: its keymaps aren't on this machine, so check them before binding. New actions `CloseTab`, `NextTab`, `PreviousTab`, `ToggleFullScreen`.
| | Mac | Linux | Linux, in a terminal |
|---|---|---|---|
| Close Tab | `cmd-w` | `ctrl-w` | `ctrl-shift-w` |
| Next Tab | `cmd-}` | `ctrl-pagedown` | `ctrl-shift-pagedown` |
| Previous Tab | `cmd-{` | `ctrl-pageup` | `ctrl-shift-pageup` |
| Full Screen, and back | `shift-escape` | `shift-escape` | `shift-escape` |
- In a terminal the plain Linux keys are the shell's. With Shift nothing is lost, and you're never stuck in a terminal's tab (this Shift column is agentZ's, as Ctrl-Shift-W is already).
- They act on the focused group. After the last tab comes the first. Shown in the menus, the shortcut sheet and the command palette.
- Bind them in a context on the panel's root (say `SidePanel`), the plain Linux ones with `&& !Terminal`, as `Shell && !Terminal` in `sidebar/switching.rs`. Elsewhere Ctrl-W does nothing new.
  Close Tab on the thread's own tab does nothing and passes the key on.
- **Careful:** `TerminalThread` binds the same keys to Close Terminal, which ends the shell, and as the inner context it wins. A terminal thread open as a tab must pass the key on
  (`cx.propagate()` in `TerminalThreadView::close` while it's a panel tab that isn't the own one), so the tab closes and the shell runs on. In the thread's place and on its own tab it stays
  Close Terminal. Test both.
- A middle click closes a tab (`on_aux_click`, `is_middle_click`; the right button keeps opening the menu), never the own one.
- A browser keeps its own Ctrl-W and Ctrl-PageUp: the web app shows no key there.

**1 px** (w3-16): a group's blue outline becomes its last child: absolute, inset 0, `border_1`, no handlers, only while it shows (with w3-7's condition). The group itself has no border, so its
tabs line up with the headers beside it.

## A (my pick): with the list

A `chevron_down` icon button (14 px in 22, muted; while its menu is open the accent with the usual fill, as the +), tooltip "All Tabs", first among the line's buttons: before the +, in full screen after the thread's tools.
- It shows while the sum of the tabs' least widths is more than the strip would have without the button (its bounds, plus 24 px while the button shows). Compare that sum, not the drawn content,
  or the button flickers at the edge.
- Its menu opens under it, right edges aligned, one row per tab of the group in the line's order: `ContextMenu::custom_entry`, 24 px high, 12 px text, the tab's icon with its mark (as in the tab),
  10 px, the whole name, a file's folder (from the project) 6 px after it in `text_muted`, and a 14 px check in the accent at the end of the selected one's. A click selects the tab and brings it into view.
- 200 px wide at least, 360 at most (the folder gives way first, then the name). As tall as other menus, then it scrolls. The selected tab's row is marked as it opens; arrows and Enter work as in any menu.
- New: neither Zed's bar nor t3code's has it (Zed has a Tab Switcher on Ctrl-Tab, which goes through threads here). Browsers do. Say so in docs/architecture.md.

## B: without the list

The same, no button.

## Must not break

panels 8 A (36 px line, × on the selected and on hover, border on the rule), december-26 3 A (own tab first, no ×, tools at the end) and 17, tooltips with the whole name, drops on the bar and on edges.
`long_titles_give_way_before_short_ones` (`shell/tabbed_panel_tests.rs`): at 900 px as it is. At 460 and 360 the selected long one is 220, the other 128, Changes whole; the checks that the two titles are equally
long go. Its end (icon and × inside the tab, the tab clear of the +) stays, and holds for the list's button too. Add: hovering a short tab leaves its title clear of the ×; with seven tabs in a 588 px bar no cut title is
under 75 px; Close Others and Close All keep the own tab.
