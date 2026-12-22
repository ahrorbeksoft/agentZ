//! Recent searches (`design/upstream-features` topic 4 A, t3code 07d005265): focusing the
//! empty search shows the last ten queries in the list's place, newest first, with Clear
//! search history under them. ↑ ↓ highlight one and Enter, or a click, fills it in; typing
//! shows results as before. A query is remembered as t3code remembers it: when a result is
//! opened, when the search is cleared (× or Escape), and on Enter with no results. They're
//! kept in the app's settings, this device's alone, as t3code keeps them in the browser.

use gpui::{AnyElement, App, Context, Focusable as _, Window};
use ui::prelude::*;

use super::Sidebar;
use crate::app_settings::AppSettingsStore;

/// t3code's `rememberSearchQuery` keeps ten.
const RECENT_SEARCH_LIMIT: usize = 10;

/// `history` with `query` first, trimmed, once, and no more than ten: t3code's
/// `rememberSearchQuery`. An empty query changes nothing.
fn remember(history: &[String], query: &str) -> Vec<String> {
    let query = query.trim();
    if query.is_empty() {
        return history.to_vec();
    }
    std::iter::once(query.to_string())
        .chain(
            history
                .iter()
                .filter(|previous| previous.as_str() != query)
                .cloned(),
        )
        .take(RECENT_SEARCH_LIMIT)
        .collect()
}

impl Sidebar {
    fn recent_searches(cx: &App) -> Vec<String> {
        AppSettingsStore::global(cx)
            .read(cx)
            .settings()
            .recent_searches
            .clone()
    }

    fn set_recent_searches(searches: Vec<String>, cx: &mut App) {
        AppSettingsStore::global(cx).update(cx, |settings, cx| {
            settings.update(|settings| settings.recent_searches = searches, cx)
        });
    }

    /// Remembers the query in the search field, before it's cleared or a result opens.
    pub(super) fn remember_search(&self, cx: &mut App) {
        let query = self.search.read(cx).text().to_string();
        let searches = remember(&Self::recent_searches(cx), &query);
        Self::set_recent_searches(searches, cx);
    }

    /// Whether the list shows the recent searches: the search has the keys, nothing typed,
    /// and there are some.
    pub(super) fn shows_recent_searches(&self, window: &Window, cx: &App) -> bool {
        self.search_query(cx).is_empty()
            && self.search.focus_handle(cx).is_focused(window)
            && !AppSettingsStore::global(cx)
                .read(cx)
                .settings()
                .recent_searches
                .is_empty()
    }

    /// ↑ or ↓ in the empty search: t3code's highlight, none until a key is pressed, going
    /// round past either end.
    pub(super) fn move_recent_highlight(&mut self, forward: bool, cx: &mut Context<Self>) {
        let count = Self::recent_searches(cx).len();
        if count == 0 {
            return;
        }
        self.recent_search_index = Some(match (self.recent_search_index, forward) {
            (None, true) => 0,
            (None, false) => count - 1,
            (Some(index), true) => (index + 1) % count,
            (Some(index), false) => index.checked_sub(1).unwrap_or(count - 1),
        });
        cx.notify();
    }

    /// Enter in the empty search: fills in the highlighted recent search, if one is.
    pub(super) fn pick_highlighted_recent_search(&mut self, cx: &mut Context<Self>) {
        if let Some(index) = self.recent_search_index {
            self.pick_recent_search(index, cx);
        }
    }

    fn pick_recent_search(&mut self, index: usize, cx: &mut Context<Self>) {
        if let Some(query) = Self::recent_searches(cx).get(index).cloned() {
            self.search
                .update(cx, |search, cx| search.set_text(query, cx));
        }
    }

    pub(super) fn render_recent_searches(&self, cx: &mut Context<Self>) -> AnyElement {
        let colors = cx.theme().colors();
        let selected_background = colors.ghost_element_selected;
        let hover_background = colors.ghost_element_hover;
        let rows = Self::recent_searches(cx)
            .into_iter()
            .enumerate()
            .map(|(index, query)| {
                let is_highlighted = self.recent_search_index == Some(index);
                h_flex()
                    .id(("recent-search", index))
                    .debug_selector(move || format!("recent-search-{index}"))
                    .h(px(30.))
                    .mx_0p5()
                    .px_2p5()
                    .gap_2()
                    .rounded_md()
                    .cursor_pointer()
                    .when(is_highlighted, |row| row.bg(selected_background))
                    .when(!is_highlighted, |row| {
                        row.hover(|row| row.bg(hover_background))
                    })
                    .child(div().flex_1().min_w_0().child(Label::new(query).truncate()))
                    .child(
                        Icon::new(IconName::ArrowUpLeft)
                            .size(IconSize::XSmall)
                            .color(if is_highlighted {
                                Color::Muted
                            } else {
                                Color::Placeholder
                            }),
                    )
                    .on_mouse_move(cx.listener(move |this, _, _, cx| {
                        if this.recent_search_index != Some(index) {
                            this.recent_search_index = Some(index);
                            cx.notify();
                        }
                    }))
                    // A plain row takes no focus, so the search keeps the keys.
                    .on_click(cx.listener(move |this, _, _, cx| this.pick_recent_search(index, cx)))
            });
        v_flex()
            .id("sidebar-recent-searches")
            .debug_selector(|| "sidebar-recent-searches".into())
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .px_1()
            .pt_1()
            .pb_2()
            .child(
                div().px_2p5().pt_1().pb_1().child(
                    Label::new("Recent searches")
                        .size(LabelSize::XSmall)
                        .color(Color::Placeholder),
                ),
            )
            .children(rows)
            .child(
                div()
                    .debug_selector(|| "clear-search-history".into())
                    .px_1p5()
                    .pt_2()
                    .child(
                        Button::new("clear-search-history", "Clear Search History")
                            .label_size(LabelSize::XSmall)
                            .color(Color::Muted)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.recent_search_index = None;
                                Self::set_recent_searches(Vec::new(), cx);
                                cx.notify();
                            })),
                    ),
            )
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::remember;

    #[test]
    fn a_query_is_remembered_first_once_and_ten_at_most() {
        let history: Vec<String> = ["redis", "promo"].map(String::from).to_vec();
        assert_eq!(remember(&history, "  promo "), ["promo", "redis"]);
        assert_eq!(remember(&history, "   "), history);
        let long: Vec<String> = (0..10).map(|index| index.to_string()).collect();
        let remembered = remember(&long, "new");
        assert_eq!(remembered.len(), 10);
        assert_eq!(remembered.first().map(String::as_str), Some("new"));
        assert_eq!(remembered.last().map(String::as_str), Some("8"));
    }
}
