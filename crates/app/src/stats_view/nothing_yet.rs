//! Activity & Cost before there's been any usage (`design/december-29`, topic 7b): a message
//! and its buttons in place of a page of zeros. A range that's empty for now, or a pick of
//! agents or machines, keeps the page: only once the longest range has none either, for every
//! agent and machine, has there been none at all.

use std::collections::BTreeSet;

use agentz_protocol::agents::AgentId;
use gpui::{AnyElement, App, Context, Entity, Subscription, Window};
use ui::prelude::*;

use super::body::{StatsBody, still_coming};
use super::external::{external_agents, external_note};
use super::filters::{StatsFilters, StatsRange};
use super::{StatsView, StatsViewEvent};
use crate::controls::{EmptyPageButton, empty_page, focus_next_button};
use crate::sheet_header::machine_filter;
use crate::usage_stats::UsageStatsStore;

/// The answers for the longest range, asked for beside a shorter one's that has no usage.
pub(crate) struct LongestRange {
    /// The agents whose own homes it reads, as the range's.
    external: BTreeSet<AgentId>,
    store: Entity<UsageStatsStore>,
    _answers: Subscription,
}

const LONGEST: StatsRange = StatsRange::Quarter;

/// Whether the range has no usage on any machine, with every agent shown. A machine the menu
/// leaves out counts too, unless it can't answer: one that has some may be why it's empty.
fn is_range_empty(store: &UsageStatsStore, filters: &StatsFilters, cx: &App) -> bool {
    let shown = machine_filter(cx);
    store.has_no_usage(filters.include_external, |machine| shown.shows(machine))
        && StatsView::agent_items(cx)
            .iter()
            .all(|agent| filters.agents.shows(&agent.item))
}

impl StatsBody {
    /// Whether there's been no usage at all.
    pub(super) fn has_nothing_yet(&self, filters: &StatsFilters, cx: &App) -> bool {
        let shown = machine_filter(cx);
        is_range_empty(self.store.read(cx), filters, cx)
            && (filters.range == LONGEST
                || self.longest.as_ref().is_some_and(|longest| {
                    longest
                        .store
                        .read(cx)
                        .has_no_usage(filters.include_external, |machine| shown.shows(machine))
                }))
    }

    /// Whether the page waits for the longest range to tell that.
    pub(super) fn is_asking_longest(&self, cx: &App) -> bool {
        let filters = StatsView::filters(cx);
        filters.range != LONGEST
            && self.longest.as_ref().is_some_and(|longest| {
                longest
                    .store
                    .read(cx)
                    .partial()
                    .any(|machine| still_coming(&machine.state))
            })
            && is_range_empty(self.store.read(cx), &filters, cx)
    }
}

impl StatsView {
    /// Asks for the longest range, once, when the one shown turns out to have no usage.
    pub(super) fn ask_longest_range(&mut self, cx: &mut Context<Self>) {
        let filters = Self::filters(cx);
        if filters.range == LONGEST || !is_range_empty(self.body.store.read(cx), &filters, cx) {
            return;
        }
        let external = external_agents(filters.include_external, cx);
        let is_asked = self
            .body
            .longest
            .as_ref()
            .is_some_and(|longest| longest.external == external);
        if is_asked {
            return;
        }
        let store = UsageStatsStore::new(cx);
        store.update(cx, |store, cx| {
            store.ask(LONGEST, external.clone(), false, cx)
        });
        let answers = cx.observe(&store, |_, _, cx| cx.notify());
        self.body.longest = Some(LongestRange {
            external,
            store,
            _answers: answers,
        });
    }

    /// The message in place of the page. With work outside agentZ included the toolbar stays
    /// over it, or its switch couldn't be turned off again.
    pub(super) fn render_nothing_yet(
        &self,
        filters: &StatsFilters,
        toolbar: AnyElement,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let [new_thread_focus, include_focus] = &self.button_focus;
        let mut buttons = vec![EmptyPageButton::new(
            "stats-new-thread",
            "New Thread",
            new_thread_focus,
            cx.listener(|_, _, _, cx| cx.emit(StatsViewEvent::NewThread)),
        )];
        let words = if filters.include_external {
            "Costs and tokens show here once an agent has worked."
        } else {
            buttons.push(
                EmptyPageButton::new(
                    "stats-include-external",
                    "Include Work Outside agentZ",
                    include_focus,
                    cx.listener(|this, _, window, cx| {
                        // The button goes with the message, and Escape needs focus in the sheet.
                        window.focus(&this.focus_handle, cx);
                        Self::update_filters(|filters| filters.include_external = true, cx)
                    }),
                )
                .tooltip(external_note(self.body.store.read(cx))),
            );
            "Costs and tokens show here once an agent has worked. You can also count the work you \
             did outside agentZ, in Claude Code or Codex."
        };
        let message = empty_page(
            IconName::ChartNoAxesColumn,
            "No usage yet",
            words,
            buttons,
            cx,
        );
        v_flex()
            .size_full()
            .when(filters.include_external, |page| {
                page.child(
                    // Where the page has it.
                    div()
                        .flex_none()
                        .w_full()
                        .px(px(24.))
                        .pt(px(20.))
                        .child(div().w_full().max_w(px(960.)).mx_auto().child(toolbar)),
                )
            })
            .child(div().flex_1().min_h_0().child(message))
            .into_any_element()
    }

    /// Tab and Shift-Tab, between the message's buttons while it's shown.
    pub(super) fn focus_button(
        &mut self,
        forward: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let filters = Self::filters(cx);
        if self.body.details.is_some() || !self.body.has_nothing_yet(&filters, cx) {
            cx.propagate();
            return;
        }
        let shown = if filters.include_external { 1 } else { 2 };
        focus_next_button(&self.button_focus[..shown], forward, window, cx);
    }
}
