//! The changed files, one row each, beside the changes in the thread's place
//! (`shell/full_place.rs`;
//! `design/small-and-wide`, topic 13): the file's icon, name and dim folder, and its lines
//! added and removed. A click goes to the file in the changes. The file marked is the one the
//! review keys act on.

use std::ops::Range;
use std::path::Path;

use gpui::{AnyElement, Context, uniform_list};
use ui::{Tooltip, WithScrollbar as _, prelude::*};

use super::DiffPanel;
use super::rows::line_stat;
use crate::thread_inspector::rows as panel_rows;

/// A row's height, as drawn.
pub(crate) const ROW_HEIGHT: Pixels = px(30.);
/// What a row keeps from the column's edges, and what's in it from the row's.
pub(crate) const ROW_INSET: Pixels = px(6.);

/// The small dim words over a list in the column beside what has the thread's place.
pub(crate) fn list_heading(text: impl Into<SharedString>) -> Div {
    div().flex_none().px_3().pt_2p5().pb_1().child(
        Label::new(text)
            .size(LabelSize::XSmall)
            .color(Color::Placeholder),
    )
}

impl DiffPanel {
    /// "5 files changed" over the files, or nothing while there are none to list: the changes
    /// themselves say why.
    pub(crate) fn render_file_list(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let count = self.diff.as_ref()?.files.len();
        if count == 0 {
            return None;
        }
        let heading = if count == 1 {
            "1 file changed".to_string()
        } else {
            format!("{count} files changed")
        };
        let rows = cx.processor(|this, range: Range<usize>, _, cx| {
            let current = this.review_file_index();
            range
                .filter_map(|index| this.render_file_row(index, current == Some(index), cx))
                .collect::<Vec<_>>()
        });
        Some(
            v_flex()
                .debug_selector(|| "changed-files".into())
                .size_full()
                .min_h_0()
                .child(list_heading(heading))
                .child(
                    div()
                        .id("changed-files-scroll")
                        .flex_1()
                        .min_h_0()
                        .child(
                            uniform_list("changed-files-rows", count, rows)
                                .size_full()
                                .track_scroll(&self.file_list_scroll),
                        )
                        .vertical_scrollbar_for(&self.file_list_scroll, window, cx),
                )
                .into_any_element(),
        )
    }

    fn render_file_row(
        &self,
        index: usize,
        is_current: bool,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let file = self.diff.as_ref()?.files.get(index)?;
        let (folder, name) = file
            .path
            .rsplit_once('/')
            .unwrap_or(("", file.path.as_str()));
        let icon = match crate::tool_calls::file_icon(Path::new(&file.path), cx) {
            Some(icon) => Icon::from_path(icon),
            None => Icon::new(IconName::File),
        };
        let hover = panel_rows::row_hover(cx);
        let selected = cx.theme().colors().ghost_element_selected;
        Some(
            div()
                .w_full()
                .px(ROW_INSET)
                .child(
                    h_flex()
                        .id(("changed-file", index))
                        .debug_selector(move || {
                            if is_current {
                                format!("changed-file-current-{index}")
                            } else {
                                format!("changed-file-{index}")
                            }
                        })
                        .h(ROW_HEIGHT)
                        .px(ROW_INSET)
                        .gap(panel_rows::ROW_PADDING)
                        .rounded_md()
                        .cursor_pointer()
                        .map(|row| {
                            if is_current {
                                row.bg(selected)
                            } else {
                                row.hover(move |style| style.bg(hover))
                            }
                        })
                        .child(icon.size(IconSize::Small).color(Color::Muted))
                        .child(
                            h_flex()
                                .flex_1()
                                .min_w_0()
                                .gap_1p5()
                                .overflow_hidden()
                                .child(
                                    div().min_w_0().child(
                                        panel_rows::row_label(name.to_string(), cx).truncate(),
                                    ),
                                )
                                // The folder gives way before the name does.
                                .when(!folder.is_empty(), |this| {
                                    this.child(
                                        div().flex_1().min_w_0().child(
                                            Label::new(folder.to_string())
                                                .size(LabelSize::Small)
                                                .color(Color::Placeholder)
                                                .truncate(),
                                        ),
                                    )
                                }),
                        )
                        .child(
                            div()
                                .flex_none()
                                .child(line_stat(file.additions, file.deletions)),
                        )
                        .tooltip(Tooltip::text(file.path.clone()))
                        .on_click(cx.listener(move |this, _, _, cx| this.show_file(index, cx))),
                )
                .into_any_element(),
        )
    }

    /// Goes to a file picked in the list, unfolded.
    fn show_file(&mut self, index: usize, cx: &mut Context<Self>) {
        let path = self
            .diff
            .as_ref()
            .and_then(|diff| diff.files.get(index))
            .map(|file| file.path.clone());
        let Some(path) = path else {
            return;
        };
        if self.collapsed.contains(&path) {
            self.toggle_collapsed(&path, cx);
        }
        self.set_review_file(index, cx);
    }
}
