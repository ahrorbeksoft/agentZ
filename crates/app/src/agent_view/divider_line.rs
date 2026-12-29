//! The line between messages: words between two thin lines, for what changed there (an edit, a
//! handoff, another model, a compaction, an agent's update). One look for all of them; what
//! space is above and below is each one's own.

use gpui::{App, ClickEvent, Stateful, Window};
use ui::prelude::*;

use crate::theme_colors::focus_ring;

/// The words between two lines, as wide as the conversation's column.
pub(super) fn divider_line(words: impl IntoElement, cx: &App) -> Div {
    bare_divider_line(words, cx).px_5()
}

/// The same without the column's own space at its sides, for a line inside a row that has it.
pub(super) fn bare_divider_line(words: impl IntoElement, cx: &App) -> Div {
    let border = cx.theme().colors().border;
    let line = || div().flex_1().min_w_4().h_px().bg(border);
    h_flex()
        .w_full()
        .gap_3()
        .child(line())
        .child(words)
        .child(line())
}

/// A line's words with its icon before them, both muted.
pub(super) fn divider_words(icon: IconName, words: impl Into<SharedString>) -> Div {
    h_flex()
        .flex_none()
        .gap_1p5()
        .child(divider_icon(icon))
        .child(divider_label(words))
}

pub(super) fn divider_icon(icon: IconName) -> Icon {
    Icon::new(icon).size(IconSize::XSmall).color(Color::Muted)
}

pub(super) fn divider_label(words: impl Into<SharedString>) -> Label {
    Label::new(words).size(LabelSize::Small).color(Color::Muted)
}

/// Makes a line that opens something: a click anywhere on it does, and the keyboard's Enter.
pub(super) fn opens_on_click(
    line: Div,
    id: impl Into<ElementId>,
    cx: &App,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    let focus_ring = focus_ring(cx);
    line.id(id)
        .cursor_pointer()
        .rounded_md()
        .tab_index(0)
        .focus_visible(move |line| line.shadow(focus_ring))
        .on_click(on_click)
}
