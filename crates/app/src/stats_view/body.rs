//! The Stats sheet's body, under its header: where the history's figures go (topics 6 to 13:
//! the total and each agent's line, the daily bars, Totals, cost by type and the Breakdown).
//! Until the servers keep that history, it says there's none. The header hands it its
//! [`StatsFilters`] each frame, and its ↻ calls [`StatsBody::refresh`].

use gpui::{AnyElement, App, Window};
use ui::prelude::*;

use super::filters::StatsFilters;

#[derive(Default)]
pub(crate) struct StatsBody {}

impl StatsBody {
    /// ↻: every machine is asked to read its history again. Nothing keeps one yet.
    pub(crate) fn refresh(&mut self, _filters: &StatsFilters, _cx: &mut App) {}

    /// Whether what ↻ asked for is still coming, which spins it.
    pub(crate) fn is_refreshing(&self) -> bool {
        false
    }

    pub(crate) fn render(
        &self,
        _filters: &StatsFilters,
        _window: &mut Window,
        _cx: &mut App,
    ) -> AnyElement {
        v_flex()
            .debug_selector(|| "stats-empty".into())
            .size_full()
            .items_center()
            .justify_center()
            .child(Label::new("No usage yet.").color(Color::Muted))
            .into_any_element()
    }
}
