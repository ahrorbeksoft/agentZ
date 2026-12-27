//! "Show 12 more", the last row of a list that shows its first ones: a chevron and gray words,
//! the same in every list (`design/consistency`, topic 6), as + only adds something. How tall
//! the row is and what a click does stay each list's own.

use gpui::AnyElement;
use ui::prelude::*;

/// What the row says: how many more the next click shows, not how many are left.
pub(crate) fn show_more_words(hidden: usize, page: usize) -> SharedString {
    format!("Show {} more", hidden.min(page)).into()
}

/// The row's chevron and its words, for the list's own row.
pub(crate) fn show_more_parts(
    hidden: usize,
    page: usize,
    icon_size: IconSize,
    text_size: LabelSize,
) -> [AnyElement; 2] {
    [
        Icon::new(IconName::ChevronDown)
            .size(icon_size)
            .color(Color::Muted)
            .into_any_element(),
        Label::new(show_more_words(hidden, page))
            .size(text_size)
            .color(Color::Muted)
            .into_any_element(),
    ]
}
