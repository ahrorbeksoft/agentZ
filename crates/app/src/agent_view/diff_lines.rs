//! The lines of an edit's diff, worked out once and kept while its card is drawn, of which only
//! those in view are made: comparing a long file's lines and laying each out on every frame
//! held up scrolling past it, and every other animation while it was in view.

use std::ops::Range;
use std::rc::Rc;

use agentz_protocol::thread::{DiffLineKind, FileDiff};
use gpui::{AnyElement, App, Window};
use ui::prelude::*;
use unicode_width::UnicodeWidthStr as _;

use super::tool_call_details::{GUTTER_PADDING, gutter_width};
use crate::fixed_rows::fixed_rows;

/// Unchanged lines shown around an edit, like a diff editor's context.
const DIFF_CONTEXT_LINES: usize = 3;

struct DiffLine {
    kind: DiffLineKind,
    number: Option<u32>,
    /// Where it is in the diff's new text, or a removed one in the old.
    text: Range<usize>,
}

pub(super) struct DiffLines {
    diff: FileDiff,
    lines: Vec<DiffLine>,
    pub(super) added: usize,
    pub(super) removed: usize,
    /// How many digits the longest line number has, when they're known.
    number_length: Option<usize>,
    /// The line that sets how far they scroll sideways.
    widest: Option<usize>,
}

impl DiffLines {
    fn new(diff: &FileDiff) -> Self {
        let lines: Vec<DiffLine> = diff
            .numbered_hunk(DIFF_CONTEXT_LINES)
            .into_iter()
            .map(|(kind, number, line)| {
                let source = diff_text(diff, kind);
                // It's a part of the text itself.
                let start = line.as_ptr() as usize - source.as_ptr() as usize;
                DiffLine {
                    kind,
                    number,
                    text: start..start + line.len(),
                }
            })
            .collect();
        let count = |kind| lines.iter().filter(|line| line.kind == kind).count();
        Self {
            added: count(DiffLineKind::Added),
            removed: count(DiffLineKind::Removed),
            number_length: lines
                .iter()
                .filter_map(|line| line.number)
                .max()
                .map(|number| number.to_string().len()),
            widest: widest_line(lines.iter().map(|line| line_text(diff, line))),
            lines,
            diff: diff.clone(),
        }
    }

    /// The diff's lines, kept under `key` while something draws them.
    pub(super) fn kept(
        key: String,
        diff: &FileDiff,
        window: &mut Window,
        cx: &mut App,
    ) -> Rc<Self> {
        let kept = window.use_keyed_state(ElementId::Name(key.into()), cx, |_, _| {
            Rc::new(Self::new(diff))
        });
        if kept.read(cx).diff != *diff {
            // Read again below, so nothing needs to be told of it.
            kept.update(cx, |kept, _| *kept = Rc::new(Self::new(diff)));
        }
        kept.read(cx).clone()
    }

    fn render_line(&self, index: usize, selector: Option<String>, cx: &App) -> AnyElement {
        let Some(line) = self.lines.get(index) else {
            return gpui::Empty.into_any_element();
        };
        let colors = cx.theme().colors();
        let (marker, background) = match line.kind {
            DiffLineKind::Context => ("", None),
            DiffLineKind::Removed => ("−", Some(colors.editor_diff_hunk_deleted_background)),
            DiffLineKind::Added => ("+", Some(colors.editor_diff_hunk_added_background)),
        };
        let text = line_text(&self.diff, line);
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
                    .child(text.to_string()),
            )
            .into_any_element()
    }
}

fn diff_text(diff: &FileDiff, kind: DiffLineKind) -> &str {
    match kind {
        DiffLineKind::Removed => diff.old_text.as_deref().unwrap_or_default(),
        DiffLineKind::Context | DiffLineKind::Added => &diff.new_text,
    }
}

fn line_text<'a>(diff: &'a FileDiff, line: &DiffLine) -> &'a str {
    diff_text(diff, line.kind)
        .get(line.text.clone())
        .unwrap_or_default()
}

/// The line that takes the most columns of a monospaced font. The one with the most bytes, as a
/// Cyrillic or a Chinese one, can be half as wide as another.
pub(super) fn widest_line<'a>(lines: impl Iterator<Item = &'a str>) -> Option<usize> {
    lines
        .enumerate()
        .max_by_key(|(_, line)| line.width())
        .map(|(index, _)| index)
}

/// The lines, each `line_height` tall and as wide as the widest.
pub(super) fn render_diff_lines(
    lines: &Rc<DiffLines>,
    (entry, part): (usize, usize),
    line_height: Pixels,
    cx: &App,
) -> AnyElement {
    let count = lines.lines.len();
    let widest = lines.widest.map(|index| lines.render_line(index, None, cx));
    let lines = lines.clone();
    v_flex()
        .debug_selector(move || format!("tool-diff-lines-{entry}-{part}"))
        .flex_none()
        .min_w_full()
        // Not seen, it makes the column as wide as its widest line, for the rest to be made
        // only in view.
        .children(widest.map(|line| div().h_0().overflow_hidden().child(line)))
        .child(fixed_rows(count, line_height, move |index, _, cx| {
            let selector = (index == 0).then(|| format!("tool-diff-line-{entry}-{part}"));
            lines.render_line(index, selector, cx)
        }))
        .into_any_element()
}
