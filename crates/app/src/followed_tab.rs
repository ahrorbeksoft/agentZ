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

/// Whether a bar keeps its selected tab in view.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Follow {
    /// The user scrolled it away.
    #[default]
    Not,
    /// It's in view, and stays there whatever changes in the bar.
    Kept,
    /// It was just selected.
    Anew,
}

impl<T: PartialEq> FollowedTab<T> {
    /// Before the bar is drawn with `tab` selected at `index`: one just selected comes into
    /// view and stays there, whatever then changes in the bar, until the user scrolls it away.
    pub(crate) fn follow(&mut self, scroll: &ScrollHandle, tab: T, index: usize) -> Follow {
        let follow = match &self.drawn {
            Some((drawn, place)) if *drawn == tab => {
                if is_in_view(scroll, *place) {
                    Follow::Kept
                } else {
                    Follow::Not
                }
            }
            _ => Follow::Anew,
        };
        self.drawn = Some((tab, index));
        follow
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
