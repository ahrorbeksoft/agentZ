//! The lines of an edit's diff, of which only those in view are made: laying each out on every
//! frame held up scrolling past a long file, and every other animation while it was in view.
//! They're worked out once and kept with their call (`described_calls.rs`).

use std::rc::Rc;

use agentz_protocol::thread::{DiffLineKind, HunkLine};
use gpui::{AnyElement, App};
use ui::prelude::*;
use unicode_width::UnicodeWidthStr as _;

use super::described_calls::ShownDiff;
use super::tool_call_details::{GUTTER_PADDING, gutter_width};
use crate::fixed_rows::fixed_rows;

enum DiffRow {
    Line(HunkLine),
    /// The lines left out between two changes, by how many such rows are above it.
    LeftOut(usize),
}

pub(super) struct DiffLines {
    rows: Vec<DiffRow>,
    pub(super) added: usize,
    pub(super) removed: usize,
    /// How many digits the longest line number has, when they're known.
    number_length: Option<usize>,
    /// The row that sets how far they scroll sideways.
    widest: Option<usize>,
}

impl DiffLines {
    pub(super) fn new(hunks: Vec<Vec<HunkLine>>) -> Self {
        let mut rows = Vec::new();
        for (index, hunk) in hunks.into_iter().enumerate() {
            if index > 0 {
                rows.push(DiffRow::LeftOut(index - 1));
            }
            rows.extend(hunk.into_iter().map(DiffRow::Line));
        }
        let lines = || {
            rows.iter().filter_map(|row| match row {
                DiffRow::Line(line) => Some(line),
                DiffRow::LeftOut(_) => None,
            })
        };
        let count = |kind| lines().filter(|line| line.kind == kind).count();
        Self {
            added: count(DiffLineKind::Added),
            removed: count(DiffLineKind::Removed),
            number_length: lines()
                .filter_map(|line| line.number)
                .max()
                .map(|number| number.to_string().len()),
            widest: widest_line(rows.iter().map(|row| match row {
                DiffRow::Line(line) => line.text.as_ref(),
                DiffRow::LeftOut(_) => "",
            })),
            rows,
        }
    }

    fn render_row(&self, index: usize, (entry, part): (usize, usize), cx: &App) -> AnyElement {
        match self.rows.get(index) {
            Some(DiffRow::Line(line)) => self.render_line(
                line,
                (index == 0).then(|| format!("tool-diff-line-{entry}-{part}")),
                cx,
            ),
            // On the Changes panel's hunk headers' background.
            Some(DiffRow::LeftOut(gap)) => {
                let gap = *gap;
                let colors = cx.theme().colors();
                div()
                    .debug_selector(move || format!("tool-diff-gap-{entry}-{part}-{gap}"))
                    .size_full()
                    .pl(px(6.))
                    .bg(colors.element_background)
                    .text_color(colors.text_muted)
                    .child("…")
                    .into_any_element()
            }
            None => gpui::Empty.into_any_element(),
        }
    }

    fn render_line(&self, line: &HunkLine, selector: Option<String>, cx: &App) -> AnyElement {
        let colors = cx.theme().colors();
        let (marker, background) = match line.kind {
            DiffLineKind::Context => ("", None),
            DiffLineKind::Removed => ("−", Some(colors.editor_diff_hunk_deleted_background)),
            DiffLineKind::Added => ("+", Some(colors.editor_diff_hunk_added_background)),
        };
        h_flex()
            .size_full()
            .pl_1()
            .whitespace_nowrap()
            .when_some(background, |this, background| this.bg(background))
            .when(line.kind == DiffLineKind::Context, |this| {
                this.text_color(colors.text_muted)
            })
            .when_some(self.number_length, |this, length| {
                this.child(
                    div()
                        .w(gutter_width(length))
                        .flex_none()
                        .pr(GUTTER_PADDING)
                        .text_right()
                        .text_color(colors.editor_line_number)
                        .child(
                            line.number
                                .map(|number| number.to_string())
                                .unwrap_or_default(),
                        ),
                )
            })
            .child(
                div()
                    .w(px(14.))
                    .flex_none()
                    .text_center()
                    .text_color(colors.text_muted)
                    .child(marker),
            )
            .child(
                div()
                    .when_some(selector, |this, selector| {
                        this.debug_selector(move || selector)
                    })
                    .pr(px(10.))
                    .child(line.text.clone()),
            )
            .into_any_element()
    }
}

/// The line that takes the most columns of a monospaced font. The one with the most bytes, as a
/// Cyrillic or a Chinese one, can be half as wide as another.
pub(super) fn widest_line<'a>(lines: impl Iterator<Item = &'a str>) -> Option<usize> {
    lines
        .enumerate()
        .max_by_key(|(_, line)| line.width())
        .map(|(index, _)| index)
}

/// The diff's lines, each `line_height` tall and as wide as the widest, with a "…" for those
/// left out between two changes.
pub(super) fn render_diff_lines(
    shown: &Rc<ShownDiff>,
    (entry, part): (usize, usize),
    line_height: Pixels,
    cx: &App,
) -> AnyElement {
    let lines = &shown.lines;
    let count = lines.rows.len();
    let widest = lines.widest.and_then(|index| match lines.rows.get(index)? {
        DiffRow::Line(line) => Some(lines.render_line(line, None, cx)),
        DiffRow::LeftOut(_) => None,
    });
    let shown = shown.clone();
    v_flex()
        .debug_selector(move || format!("tool-diff-lines-{entry}-{part}"))
        .flex_none()
        .min_w_full()
        // Not seen, it makes the column as wide as its widest line, for the rest to be made
        // only in view.
        .children(widest.map(|line| div().h_0().overflow_hidden().child(line)))
        .child(fixed_rows(count, line_height, move |index, _, cx| {
            shown.lines.render_row(index, (entry, part), cx)
        }))
        .into_any_element()
}
