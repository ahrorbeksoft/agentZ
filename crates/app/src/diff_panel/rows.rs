//! The panel's list: the rows a diff makes, a file's header, hunk and lines each, and how they
//! draw.

use std::hash::{DefaultHasher, Hash as _, Hasher as _};

use agentz_protocol::diff::{DiffFile, FileChange, ThreadDiff};
use agentz_protocol::editors::Editor;
use agentz_protocol::thread::DiffLineKind;
use collections::{HashMap, HashSet};
use gpui::{AnyElement, App, WeakEntity};
use ui::utils::{TOUCH_HEIGHT, has_touch_sizes};
use ui::{Checkbox, Disclosure, ToggleState, Tooltip, prelude::*};

use super::DiffPanel;
use crate::{open_in_editor, theme_colors};

const TAB: &str = "    ";
/// A longer line is cut: a rebuilt minified script or a drawing is one line of a million
/// characters, all of them laid out on each frame its row is in. The file's View File has the
/// rest.
const MAX_LINE_LENGTH: usize = 2_000;

/// One line of the panel's list.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Row {
    File(usize),
    Hunk {
        file: usize,
        hunk: usize,
    },
    Line {
        file: usize,
        hunk: usize,
        line: usize,
        old: Option<u32>,
        new: Option<u32>,
    },
    Binary(usize),
    Truncated,
}

pub(super) fn render_row(
    row: Row,
    diff: &ThreadDiff,
    viewed: &HashMap<String, u64>,
    collapsed: &HashSet<String>,
    current_file: &Option<String>,
    editor: Option<&'static Editor>,
    panel: &WeakEntity<DiffPanel>,
    cx: &App,
) -> AnyElement {
    let colors = cx.theme().colors();
    let is_touch = has_touch_sizes(cx);
    match row {
        Row::File(index) => {
            let file = &diff.files[index];
            let is_collapsed = collapsed.contains(&file.path);
            let is_viewed = viewed.contains_key(&file.path);
            let is_current = current_file.as_deref() == Some(file.path.as_str());
            let (directory, name) = match file.path.rsplit_once('/') {
                Some((directory, name)) => (format!("{directory}/"), name.to_string()),
                None => (String::new(), file.path.clone()),
            };
            let toggle_panel = panel.clone();
            let path_size = if is_touch {
                LabelSize::Default
            } else {
                LabelSize::Small
            };
            let toggle_path = file.path.clone();
            let viewed_panel = panel.clone();
            // t3code's change colors (#25251): a rename is a modification, in its muted blue.
            let diff_colors = theme_colors::diff_colors(cx);
            let (change, change_color) = match file.change {
                FileChange::Added => ("Added", Color::Custom(diff_colors.added)),
                FileChange::Deleted => ("Deleted", Color::Custom(diff_colors.deleted)),
                FileChange::Renamed => ("Renamed", Color::Custom(diff_colors.modified)),
                FileChange::Modified => ("", Color::Muted),
            };
            let header = h_flex()
                .id(("diff-file", index))
                .w_full()
                .px_2()
                .py_1()
                .when(is_touch, |header| header.min_h(TOUCH_HEIGHT))
                .gap_1p5()
                .border_y_1()
                .border_color(if is_current {
                    colors.border_focused.opacity(0.25)
                } else {
                    colors.border
                })
                .bg(if is_current {
                    colors.border_focused.opacity(0.11)
                } else {
                    colors.panel_background
                })
                .relative()
                .cursor_pointer()
                .on_click(move |_, _, cx| {
                    toggle_panel
                        .update(cx, |panel, cx| panel.toggle_collapsed(&toggle_path, cx))
                        .ok();
                })
                .when(is_current, |this| {
                    this.debug_selector(move || format!("diff-file-current-{index}"))
                })
                .when(is_current, |this| {
                    this.child(
                        div()
                            .absolute()
                            .left_0()
                            .top_0()
                            .bottom_0()
                            .w(px(2.))
                            .bg(colors.border_focused),
                    )
                })
                .child(Disclosure::new(
                    ("diff-file-disclosure", index),
                    !is_collapsed,
                ))
                .child(
                    h_flex()
                        .flex_1()
                        .min_w_0()
                        .overflow_hidden()
                        .when(!directory.is_empty(), |this| {
                            this.child(
                                Label::new(directory)
                                    .size(path_size)
                                    .color(Color::Muted)
                                    .truncate(),
                            )
                        })
                        .child(
                            Label::new(name)
                                .size(path_size)
                                .when(is_viewed, |name| name.color(Color::Muted))
                                .truncate(),
                        ),
                )
                .when_some(file.old_path.clone(), |this, old_path| {
                    this.tooltip(Tooltip::text(format!("Renamed from {old_path}")))
                })
                .when(!change.is_empty(), |this| {
                    this.child(
                        Label::new(change)
                            .size(LabelSize::XSmall)
                            .color(change_color),
                    )
                })
                .child(line_stat(file.additions, file.deletions))
                // A deleted file is no longer there to open.
                .when(file.change != FileChange::Deleted, |this| {
                    let view_panel = panel.clone();
                    this.child(
                        // Viewing the file must not also toggle it.
                        div()
                            .id(("diff-file-view-wrapper", index))
                            .debug_selector(move || format!("diff-file-view-{index}"))
                            .on_click(|_, _, cx| cx.stop_propagation())
                            .child(
                                IconButton::new(("diff-file-view", index), IconName::File)
                                    .icon_size(IconSize::XSmall)
                                    .tooltip(Tooltip::text("View File"))
                                    .on_click(move |_, _, cx| {
                                        view_panel
                                            .update(cx, |panel, cx| panel.view_file(index, cx))
                                            .ok();
                                    }),
                            ),
                    )
                })
                .when_some(
                    editor.filter(|_| file.change != FileChange::Deleted),
                    |this, editor| {
                        let open_panel = panel.clone();
                        this.child(
                            // Opening the file must not also toggle it.
                            div()
                                .id(("diff-file-open-wrapper", index))
                                .debug_selector(move || format!("diff-file-open-{index}"))
                                .on_click(|_, _, cx| cx.stop_propagation())
                                .child(
                                    IconButton::new(
                                        ("diff-file-open", index),
                                        open_in_editor::editor_icon(editor),
                                    )
                                    .icon_size(IconSize::XSmall)
                                    .tooltip(Tooltip::text(format!("Open in {}", editor.label)))
                                    .on_click(
                                        move |_, _, cx| {
                                            open_panel
                                                .update(cx, |panel, cx| {
                                                    panel.open_in_editor(index, editor, cx)
                                                })
                                                .ok();
                                        },
                                    ),
                                ),
                        )
                    },
                )
                .child(
                    // Ticking the box must not also toggle the file.
                    div()
                        .id(("diff-file-viewed-wrapper", index))
                        .on_click(|_, _, cx| cx.stop_propagation())
                        .child(
                            Checkbox::new(
                                ("diff-file-viewed", index),
                                if is_viewed {
                                    ToggleState::Selected
                                } else {
                                    ToggleState::Unselected
                                },
                            )
                            .label("Viewed")
                            .label_size(LabelSize::XSmall)
                            .on_click(move |state, _, cx| {
                                let viewed = *state == ToggleState::Selected;
                                viewed_panel
                                    .update(cx, |panel, cx| panel.set_viewed(index, viewed, cx))
                                    .ok();
                            }),
                        ),
                );
            // Room inside the row, as the list leaves out a row's margin: the next row lay over
            // the header's foot.
            div()
                .w_full()
                .when(index > 0, |row| row.pt(px(6.)))
                .child(header)
                .into_any_element()
        }
        Row::Hunk { file, hunk } => {
            let hunk = &diff.files[file].hunks[hunk];
            div()
                .w_full()
                .px_2()
                .py_0p5()
                .bg(colors.element_background)
                .font_buffer(cx)
                .text_size(rems_from_px(11_f32))
                .text_color(colors.text_muted)
                .child(hunk.header.clone())
                .into_any_element()
        }
        Row::Line {
            file,
            hunk,
            line,
            old,
            new,
        } => {
            let number_width = number_width(&diff.files[file]);
            let line = &diff.files[file].hunks[hunk].lines[line];
            let (marker, background) = match line.kind {
                DiffLineKind::Context => (" ", None),
                DiffLineKind::Removed => ("-", Some(colors.editor_diff_hunk_deleted_background)),
                DiffLineKind::Added => ("+", Some(colors.editor_diff_hunk_added_background)),
            };
            let number = |number: Option<u32>| {
                div()
                    .w(number_width)
                    .flex_none()
                    .whitespace_nowrap()
                    .text_right()
                    .text_color(colors.editor_line_number)
                    .child(number.map(|number| number.to_string()).unwrap_or_default())
            };
            h_flex()
                .w_full()
                .items_start()
                .font_buffer(cx)
                .text_size(rems_from_px(12_f32))
                .line_height(rems_from_px(18_f32))
                .when_some(background, |this, background| this.bg(background))
                // One column leaves a phone's narrow page to the code: a removed line's number is
                // the old file's.
                .when(!is_touch, |row| row.child(number(old)))
                .child(
                    number(if is_touch { new.or(old) } else { new })
                        .mr_1()
                        .debug_selector(move || format!("diff-number-{file}-{hunk}")),
                )
                .child(
                    div()
                        .w(rems_from_px(12_f32))
                        .flex_none()
                        .text_color(colors.text_muted)
                        .child(marker),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .pr_2()
                        .when(line.kind == DiffLineKind::Context, |this| {
                            this.text_color(colors.text_muted)
                        })
                        .child(shown_line(&line.text)),
                )
                .into_any_element()
        }
        Row::Binary(_) => div()
            .px_4()
            .py_1()
            .child(
                Label::new("Binary file not shown")
                    .size(LabelSize::Small)
                    .color(Color::Muted),
            )
            .into_any_element(),
        Row::Truncated => div()
            .px_2()
            .py_2()
            .child(
                Label::new("This diff is too large to show in full.")
                    .size(LabelSize::Small)
                    .color(Color::Warning),
            )
            .into_any_element(),
    }
}

/// A line as it's drawn: its tabs as spaces, and cut where it's too long.
fn shown_line(text: &str) -> String {
    match text.char_indices().nth(MAX_LINE_LENGTH) {
        Some((end, _)) => format!("{}…", text[..end].replace('\t', TAB)),
        None => text.replace('\t', TAB),
    }
}

/// How wide a file's column of line numbers is: room for four digits, and more once the file has
/// longer numbers, which would wrap and run into the next column. In rems, as the numbers' text
/// is, so it grows with the text size.
fn number_width(file: &DiffFile) -> Rems {
    const FOUR_DIGITS: f32 = 34.;
    const DIGIT: f32 = 7.5;
    // Hunks are in the file's order, so the last one's end is its longest number.
    let last_line = file.hunks.last().map_or(0, |hunk| {
        hunk.old_start.max(hunk.new_start) + hunk.lines.len() as u32
    });
    let digits = last_line.checked_ilog10().map_or(1, |log| log + 1);
    rems_from_px(FOUR_DIGITS + DIGIT * digits.saturating_sub(4) as f32)
}

pub(super) fn build_rows(diff: &ThreadDiff, collapsed: &HashSet<String>) -> Vec<Row> {
    let mut rows = Vec::new();
    for (file_index, file) in diff.files.iter().enumerate() {
        rows.push(Row::File(file_index));
        if collapsed.contains(&file.path) {
            continue;
        }
        if file.binary {
            rows.push(Row::Binary(file_index));
            continue;
        }
        for (hunk_index, hunk) in file.hunks.iter().enumerate() {
            rows.push(Row::Hunk {
                file: file_index,
                hunk: hunk_index,
            });
            let (mut old, mut new) = (hunk.old_start, hunk.new_start);
            for (line_index, line) in hunk.lines.iter().enumerate() {
                let (old_number, new_number) = match line.kind {
                    DiffLineKind::Context => {
                        old += 1;
                        new += 1;
                        (Some(old - 1), Some(new - 1))
                    }
                    DiffLineKind::Removed => {
                        old += 1;
                        (Some(old - 1), None)
                    }
                    DiffLineKind::Added => {
                        new += 1;
                        (None, Some(new - 1))
                    }
                };
                rows.push(Row::Line {
                    file: file_index,
                    hunk: hunk_index,
                    line: line_index,
                    old: old_number,
                    new: new_number,
                });
            }
        }
    }
    if diff.truncated {
        rows.push(Row::Truncated);
    }
    rows
}

pub(super) fn content_hash(file: &DiffFile) -> u64 {
    let mut hasher = DefaultHasher::new();
    for hunk in &file.hunks {
        hunk.header.hash(&mut hasher);
        for line in &hunk.lines {
            (line.kind as u8).hash(&mut hasher);
            line.text.hash(&mut hasher);
        }
    }
    file.binary.hash(&mut hasher);
    (file.change as u8).hash(&mut hasher);
    hasher.finish()
}

pub(super) fn line_stat(additions: u32, deletions: u32) -> impl IntoElement {
    crate::agent_view::diff_stat(additions as usize, deletions as usize)
}
