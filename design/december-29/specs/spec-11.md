# 11. Cards in the sidebar (settles w4-46, w4-19, w4-40; part of w4-20)

Picture `img/11-cards.png`, drawn by `r11.js`. Three parts, each picked by itself ("11 A" is A in all three; "11.1 today"
keeps that one). Sizes are at the default text size; in the code they are rems, as the ones beside them.

## 11.1 The last line of a card. `crates/app/src/sidebar/thread_card.rs` (render_thread_card, the `h_flex().mt_0p5()` line)

**A (pick): where the thread works.** The line's left side is one or two parts, each a 12 px icon (`IconSize::XSmall`,
`Color::Muted` at 0.7 opacity, as the machine's icon now), 4 px, then 12 px muted text (`LabelSize::Small`). 8 px (`gap_2`) between parts.
1. The machine, only when it isn't this computer (`machine != MachineId::Local`) and there is more than one
   (`machines.clients().len() > 1`), or while it `shows_offline` (then `IconName::Disconnected`; the card stays at 0.5 opacity, its title full as `emphasis.rs` has it).
   At most 96 px, cut at its end. No name means this computer. In the browser no machine is `Local`, so with several all are
   named and with one none is.
2. The branch, cut in the middle (`truncate_middle`), taking the rest of the width:
   - its mark: `GitWorktree` in a worktree (agentZ's, or a project folder that is a linked worktree), `Folders` in a pasture
     (`workspace_icon`), `GitBranch` in the project's own folder. The mark's tooltip is `describe_folder`'s ("Pasture · ~/…"),
     as `render_checkout_marker` has; none on `GitBranch`. Reuse that function, giving it the plain branch case.
   - the name as git has it, `agentz/` included: the agent panel's branch row shows the same mark and name.
   - from `Sidebar::thread_checkout` + `ThreadCheckout::branch`. A terminal running an agent CLI uses where it is now, exactly as
     `sidebar/shelves.rs` does for the rows under Shells (`folder_branch_label`; outside git its path with `IconName::Folder`).
3. Neither (a chat, a folder outside git, a branch not read yet): the machine as today, so the line is never empty.
The right side doesn't change: robot and count, started-by sparkle, agent icon, or the ⌘ key hint. Heights don't change (78 px,
about 58 with one project picked). The machine is still the second row of the details popover and of the agent panel.

Follow it in the same change: the rows under Shells (`shelves.rs`, `detail_line`) drop the bare machine icon at the right end and
begin with the machine's part by the same rule, which is what w4-20 waited for (the picture says so in one line). There the branch keeps
the repository before it ("api/email-receipts") and the command its place at the right. Build one function for both (say
`sidebar/place_line.rs`). The phone's rows ("storefront · devbox1", `phone_detail_line`) stay.
Must not break: `thread-card-machine-*` and `thread-card-offline-*` selectors and their tests, the raised copy of a dragged card
(`held_thread.rs`), renaming, no git call while drawing (`store.git_head` is a cache), a card redrawn when its head changes.
Tests worth having (`sidebar/view_tests.rs`): on one machine a card shows its branch and no machine; with two, only the other one's
card has `thread-card-machine-*`; a chat still names its machine; a worktree's card has the worktree mark.
Changes no pick of a round (edb73629 took the branch off with none). Correct docs/architecture.md:1002 (Thread cards): it already
describes the branch and marker, but the machine is named only when it's another one or offline, and drafts have the same line.

**Today (if kept).** Nothing to build but the document's sentence.

## 11.2 A draft's card. `render_draft_row` in the same file

**A (pick): the third line too.** The same place line and agent icon as a card's:
- `planned_workspace` set (New worktree / New pasture chosen): that kind's mark and the words "New worktree" / "New pasture"
  (`workspace_setup.rs:258`), as it has no branch yet. Else the branch of the folder it starts in, with its mark.
- the machine by 11.1's rule; `render_machine_tag` beside the project's name goes, as the line says it now. If 11.1 stays B the
  line is the machine's icon and name, as on the cards.
- at the right `thread_agent_icon(.., Color::Default, ..)` at `IconSize::Small`. No sparkle, no robot.
- its text's line gets `mt_1`, as a card's title (today `mt_0p5`, 2 px too high). Row height stays `CARD_HEIGHT`.
- With one project picked, cards leave their project line out; so does the draft (Draft badge and × move beside its text), and
  `estimated_row_height`'s `Draft` arm uses `card_height`, so it's as tall as they are.
**B: only as tall as its two lines.** 58 px in place of `CARD_HEIGHT` (`rems(3.625)`), text at `mt_1`, `Draft` arm the same + 4 px.
The machine tag stays beside the project.
Fix with either: the line under the drafts (`ThreadListRow::DraftDivider`, thread_list_rows.rs:659) is a list row whose own margins
the list doesn't count, so it takes 1 px and the next card begins 3 px above it (measured in the real app: the two project icons are
83 px apart, 78 + 4 + 1). Its hover background then runs over the line. Wrap it: `div().py_1p5().child(div().mx_2p5().h_px()…)`, 13 px as
`estimated_row_height` already says. The picture shows it right.
Both keep: the Draft badge, Discard Draft × on hover, 0.5 opacity offline, the divider under the drafts, draft-cards 3 B.

## 11.3 Search results. `render_search_result` in `sidebar/search.rs`

**A (pick): the status icon before the time.** `render_status_icon(status)` (14 px, the status's color), after "Archived" /
"Workspaces" and before the time, with the row's 10 px gap; both the icon and the time show. Status from the machine's
`ProjectStore::thread_status`, so Completed shows only until seen, like the card; a terminal with something running gets Working's
icon, as its row under Shells. No words, as the title needs the room; the icon's tooltip is `status.label()`. A thread at rest has
no icon. Row height, `uniform_list`, highlight, keys and the details popover don't change. The match is not lit up (not asked).
**Today (if kept).** Nothing to build.
