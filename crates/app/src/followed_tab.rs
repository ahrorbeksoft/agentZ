//! A tab bar's selected tab stays in view: Zed scrolls its bar to the tab it activates
//! (`Pane::update_active_tab`), as t3code's right panel does. Here a bar also narrows under its
//! tabs, as its panel or the window does, which would slide the selected one under the bar's
//! buttons.

use gpui::{ScrollHandle, px};

/// The tab a bar was last drawn with selected.
pub(crate) struct FollowedTab<T> {
    /// It, and its place in the bar.
    drawn: Option<(T, usize)>,
}

impl<T> Default for FollowedTab<T> {
    fn default() -> Self {
        Self { drawn: None }
    }
}

impl<T: PartialEq> FollowedTab<T> {
    /// Before the bar is drawn with `tab` selected at `index`: one just selected scrolls into
    /// view and stays there, whatever then changes in the bar, until the user scrolls it away.
    pub(crate) fn follow(&mut self, scroll: &ScrollHandle, tab: T, index: usize) {
        let was_scrolled_away = self
            .drawn
            .as_ref()
            .is_some_and(|(drawn, place)| *drawn == tab && !is_in_view(scroll, *place));
        if !was_scrolled_away {
            scroll.scroll_to_item(index);
        }
        self.drawn = Some((tab, index));
    }
}

/// Whether the whole tab showed as the bar was last drawn, to within rounding.
fn is_in_view(scroll: &ScrollHandle, index: usize) -> bool {
    let bar = scroll.bounds();
    let offset = scroll.offset().x;
    scroll.bounds_for_item(index).is_none_or(|tab| {
        tab.left() + offset >= bar.left() - px(1.) && tab.right() + offset <= bar.right() + px(1.)
    })
}
