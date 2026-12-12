//! The Stats sheet (`design/usage-stats` topics 2 B, 6 A to 10, 15 to 18, and
//! `design/composer-subthreads` topic 14 A): its header, t3code's Usage page's, with the
//! name, "All machines ⌄" and "All agents ⌄", "Include work outside agentZ", the range,
//! Cost | Tokens and ↻, over its body, and a breakdown row's dialog over both. What the
//! header picks is [`StatsFilters`], kept in the app's settings.
//!
//! `filters.rs` has the header's state, `external.rs` its switch for work outside agentZ,
//! `body.rs` the page under the header, with `figures.rs`, `chart.rs` and `breakdown.rs` its
//! parts, `details.rs` the dialog, and `format.rs` how figures are written.

mod body;
mod breakdown;
mod chart;
mod details;
mod external;
mod figures;
mod filters;
mod format;
#[cfg(test)]
mod tests;

use std::collections::HashMap;
use std::rc::Rc;

use agentz_protocol::agents::AgentId;
use chrono::Local;
use gpui::{AnyElement, App, Context, EventEmitter, FocusHandle, Focusable, Subscription, Window};
use ui::{ToggleButtonGroup, ToggleButtonGroupStyle, ToggleButtonSimple, Tooltip, prelude::*};

use crate::agent_icons::agent_logo_or;
use crate::app_settings::AppSettingsStore;
use crate::machines::{MachineId, Machines};
use crate::settings_page::{SETTINGS_CORNER_RADIUS, counts_as_installed};
use crate::sheet_header::{
    self, CloseSheet, Filter, MenuItem, machine_items, machine_state, render_filter_menu,
    render_refresh_button, render_sheet_header, render_usage_stats_tabs,
};
use body::StatsBody;
pub use filters::{StatsFilters, StatsMetric, StatsRange};

pub fn init(cx: &mut App) {
    details::init(cx);
}

pub enum StatsViewEvent {
    Close,
    /// Switch to the Limits tab (`UsageView`) in the same sheet.
    OpenUsage,
}

pub struct StatsView {
    focus_handle: FocusHandle,
    body: StatsBody,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<StatsViewEvent> for StatsView {}

impl Focusable for StatsView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl StatsView {
    pub fn new(cx: &mut Context<Self>) -> Self {
        let mut body = StatsBody::new(cx);
        body.sync(&Self::filters(cx), cx);
        let subscriptions = vec![
            cx.observe(&Machines::global(cx), |_, _, cx| cx.notify()),
            cx.observe(&AppSettingsStore::global(cx), |view, _, cx| {
                view.body.sync(&Self::filters(cx), cx);
                cx.notify()
            }),
            cx.observe(&body.store, |_, _, cx| cx.notify()),
        ];
        Self {
            focus_handle: cx.focus_handle(),
            body,
            _subscriptions: subscriptions,
        }
    }

    pub(crate) fn filters(cx: &App) -> StatsFilters {
        AppSettingsStore::global(cx)
            .read(cx)
            .settings()
            .stats_filters
            .clone()
    }

    fn update_filters(change: impl FnOnce(&mut StatsFilters), cx: &mut App) {
        AppSettingsStore::global(cx).update(cx, |store, cx| {
            store.update(|settings| change(&mut settings.stats_filters), cx)
        });
    }

    /// Every agent installed on a machine, by name, as the first machine that has it names it.
    fn agent_items(cx: &App) -> Vec<MenuItem<AgentId>> {
        let mut agents: Vec<MenuItem<AgentId>> = Vec::new();
        for client in Machines::global(cx).read(cx).clients() {
            for agent in client.read(cx).registry().read(cx).agents() {
                if !counts_as_installed(&agent.install_state)
                    || agents.iter().any(|known| known.item == *agent.id())
                {
                    continue;
                }
                agents.push(MenuItem {
                    item: agent.id().clone(),
                    name: agent.name().clone(),
                    icon: Some(agent_logo_or(
                        agent.id(),
                        IconName::Sparkle,
                        Color::Muted,
                        cx,
                    )),
                    state: None,
                });
            }
        }
        agents.sort_by_key(|agent| agent.name.to_lowercase());
        agents
    }

    fn render_header(&self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let states: HashMap<MachineId, (SharedString, Color)> = Machines::global(cx)
            .read(cx)
            .clients()
            .iter()
            .filter_map(|client| {
                let machine = client.read(cx).machine();
                Some((machine, machine_state(machine, cx)?))
            })
            .collect();
        let machines = render_filter_menu(
            "stats-machines",
            "All machines",
            "machines",
            machine_items(cx, move |machine, _| states.get(&machine).cloned()),
            Rc::new(|cx| Self::filters(cx).machines),
            Rc::new(|machines, cx| Self::update_filters(|filters| filters.machines = machines, cx)),
            None,
            window,
            cx,
        );
        let agents = render_filter_menu(
            "stats-agents",
            "All agents",
            "agents",
            Self::agent_items(cx),
            Rc::new(|cx| Self::filters(cx).agents),
            Rc::new(|agents: Filter<AgentId>, cx| {
                Self::update_filters(|filters| filters.agents = agents, cx)
            }),
            None,
            window,
            cx,
        );
        let tabs = render_usage_stats_tabs(
            true,
            cx.listener(|_, _, _, cx| cx.emit(StatsViewEvent::OpenUsage)),
            |_, _, _| {},
        );
        let filters = Self::filters(cx);
        let refresh = render_refresh_button(
            "stats-refresh",
            "Refresh Stats",
            self.body.is_refreshing(&filters, cx),
            cx.listener(|this, _, _, cx| {
                let filters = Self::filters(cx);
                this.body.refresh(&filters, cx);
                cx.notify();
            }),
        );
        render_sheet_header(
            "Stats",
            vec![machines, agents],
            vec![tabs],
            refresh,
            cx.listener(|_, _, _, cx| cx.emit(StatsViewEvent::Close)),
            cx,
        )
    }

    pub(super) fn render_toolbar(&self, filters: &StatsFilters, cx: &App) -> AnyElement {
        let span = div()
            .text_size(px(12.5))
            .text_color(cx.theme().colors().text_placeholder)
            .child(filters.range.span_label(Local::now()))
            .into_any_element();
        let ranges = StatsRange::ALL.map(|range| {
            ToggleButtonSimple::new(range.short_label(), move |_, _, cx| {
                Self::update_filters(|filters| filters.range = range, cx)
            })
            .tooltip(Tooltip::text(range.label()))
        });
        let range_index = StatsRange::ALL
            .iter()
            .position(|range| *range == filters.range)
            .unwrap_or_default();
        let metrics = StatsMetric::ALL.map(|metric| {
            ToggleButtonSimple::new(metric.label(), move |_, _, cx| {
                Self::update_filters(|filters| filters.metric = metric, cx)
            })
        });
        let metric_index = StatsMetric::ALL
            .iter()
            .position(|metric| *metric == filters.metric)
            .unwrap_or_default();
        h_flex()
            .flex_wrap()
            .gap_3()
            .items_center()
            .child(
                div().debug_selector(|| "stats-range".into()).child(
                    ToggleButtonGroup::single_row("stats-range", ranges)
                        .style(ToggleButtonGroupStyle::Outlined)
                        .label_size(LabelSize::Small)
                        .auto_width()
                        .selected_index(range_index),
                ),
            )
            .child(span)
            .child(div().flex_1())
            .child(external::render_external_switch(
                &self.body.store,
                filters.include_external,
                cx,
            ))
            .child(
                div().debug_selector(|| "stats-metric".into()).child(
                    ToggleButtonGroup::single_row("stats-metric", metrics)
                        .style(ToggleButtonGroupStyle::Outlined)
                        .label_size(LabelSize::Small)
                        .auto_width()
                        .selected_index(metric_index),
                ),
            )
            .into_any_element()
    }
}

impl Render for StatsView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = cx.theme().colors().clone();
        let filters = Self::filters(cx);
        let header = self.render_header(window, cx);
        let toolbar = self.render_toolbar(&filters, cx);
        let merged = self.body.merged(&filters, cx);
        let body = self.body.render(&filters, &merged, toolbar, window, cx);
        let details = self
            .body
            .details
            .as_ref()
            .map(|details| self.render_details(details, &merged, &filters, window, cx));
        v_flex()
            .relative()
            .key_context(sheet_header::KEY_CONTEXT)
            .track_focus(&self.focus_handle)
            .on_action(cx.listener(|_, _: &CloseSheet, _, cx| cx.emit(StatsViewEvent::Close)))
            .size_full()
            .rounded(SETTINGS_CORNER_RADIUS)
            .border_1()
            .border_color(colors.border)
            .bg(colors.editor_background)
            .overflow_hidden()
            .child(header)
            .child(div().flex_1().min_h_0().child(body))
            .children(details)
    }
}
