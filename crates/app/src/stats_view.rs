//! The Stats sheet (`design/usage-stats` topics 2 B, 6 A to 10, 15 to 18, and
//! `design/composer-subthreads` topic 14 A), the Usage sheet's Activity & Cost tab: the
//! Usage sheet's header, the same on both tabs (`design/usage-3` topic 5 A and its comment),
//! over its body, which opens with t3code's Usage page's toolbar (the range, "All agents ⌄",
//! "Include work outside agentZ", Cost | Tokens and ↻), and a breakdown row's dialog over
//! both. What the toolbar picks is [`StatsFilters`], kept in the app's settings; the machines
//! are the header's, which both tabs share.
//!
//! `filters.rs` has the toolbar's state, `external.rs` its switch for work outside agentZ,
//! `nothing_yet.rs` what stands in the page's place before there's been any usage, `body.rs`
//! the page under the header, with `figures.rs`, `chart.rs` and `breakdown.rs` its
//! parts, `details.rs` the dialog, and `format.rs` how figures are written.

mod body;
mod breakdown;
mod chart;
mod details;
mod external;
mod figures;
mod filters;
mod format;
mod nothing_yet;
#[cfg(test)]
mod tests;

use std::collections::HashMap;
use std::rc::Rc;

use agentz_protocol::agents::AgentId;
use chrono::Local;
use gpui::{AnyElement, App, Context, EventEmitter, FocusHandle, Focusable, Subscription, Window};
use ui::{ToggleButtonSimple, Tooltip, prelude::*};

use crate::agent_icons::agent_logo_or;
use crate::app_settings::AppSettingsStore;
use crate::controls::choice_switch;
use crate::form_fields::{FocusNextField, FocusPreviousField};
use crate::machines::{MachineId, Machines};
use crate::quick_loading::ask_again_button;
use crate::settings_page::{SETTINGS_CORNER_RADIUS, counts_as_installed, render_row_description};
use crate::sheet_header::{
    self, CloseSheet, Filter, MenuItem, MenuPlace, machine_state, render_filter_menu,
    render_sheet_header,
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
    /// Close the sheet and start a thread.
    NewThread,
}

pub struct StatsView {
    focus_handle: FocusHandle,
    /// The buttons of the message shown before there's been any usage: New Thread, then
    /// Include Work Outside agentZ.
    button_focus: [FocusHandle; 2],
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
            cx.observe(&Machines::global(cx), |view, _, cx| {
                view.body.machines_changed(&Self::filters(cx), cx);
                view.ask_longest_range(cx);
                cx.notify()
            }),
            cx.observe(&AppSettingsStore::global(cx), |view, _, cx| {
                view.body.forget_merged();
                view.body.sync(&Self::filters(cx), cx);
                view.ask_longest_range(cx);
                cx.notify()
            }),
            cx.observe(&body.store, |view, _, cx| {
                view.body.forget_merged();
                view.ask_longest_range(cx);
                cx.notify()
            }),
        ];
        Self {
            focus_handle: cx.focus_handle(),
            button_focus: [cx.focus_handle(), cx.focus_handle()],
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
        render_sheet_header(
            true,
            states,
            cx.listener(|_, _, _, cx| cx.emit(StatsViewEvent::OpenUsage)),
            |_, _, _| {},
            cx.listener(|_, _, _, cx| cx.emit(StatsViewEvent::Close)),
            window,
            cx,
        )
    }

    /// The range, its span, "All agents ⌄", "Include work outside agentZ", Cost | Tokens and
    /// ↻: what only this tab has, kept out of the header both tabs share.
    pub(super) fn render_toolbar(
        &self,
        filters: &StatsFilters,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let agents = render_filter_menu(
            "stats-agents",
            MenuPlace::Toolbar,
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
        let refresh = ask_again_button(
            "stats-refresh",
            "Refresh Stats",
            self.body.is_refreshing(cx),
            cx.listener(|this, _, _, cx| {
                let filters = Self::filters(cx);
                this.body.refresh(&filters, cx);
                cx.notify();
            }),
        );
        let span =
            render_row_description(filters.range.span_label(Local::now())).into_any_element();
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
            .debug_selector(|| "stats-toolbar".into())
            .flex_wrap()
            .gap_3()
            .items_center()
            .child(
                div()
                    .debug_selector(|| "stats-range".into())
                    .child(choice_switch("stats-range", ranges, range_index)),
            )
            .child(span)
            .child(div().flex_1())
            .child(agents)
            .child(external::render_external_switch(
                &self.body.store,
                filters.include_external,
                cx,
            ))
            .child(
                div()
                    .debug_selector(|| "stats-metric".into())
                    .child(choice_switch("stats-metric", metrics, metric_index)),
            )
            .child(refresh)
            .into_any_element()
    }
}

impl Render for StatsView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = cx.theme().colors().clone();
        let filters = Self::filters(cx);
        let header = self.render_header(window, cx);
        let toolbar = self.render_toolbar(&filters, window, cx);
        let merged = self.body.merged(&filters, cx);
        let body = if self.body.has_nothing_yet(&filters, cx) {
            self.render_nothing_yet(&filters, toolbar, cx)
        } else {
            // The message went as usage came in, and with it what had the keys.
            if self
                .button_focus
                .iter()
                .any(|button| button.is_focused(window))
            {
                cx.defer_in(window, |this, window, cx| {
                    window.focus(&this.focus_handle, cx)
                });
            }
            self.body.render(&filters, &merged, toolbar, window, cx)
        };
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
            .on_action(cx.listener(|this, _: &FocusNextField, window, cx| {
                this.focus_button(true, window, cx)
            }))
            .on_action(cx.listener(|this, _: &FocusPreviousField, window, cx| {
                this.focus_button(false, window, cx)
            }))
            .size_full()
            // A narrow window is all the sheet's, as Settings fills it.
            .when(!crate::responsive::is_phone(window), |sheet| {
                sheet
                    .rounded(SETTINGS_CORNER_RADIUS)
                    .border_1()
                    .border_color(colors.border)
            })
            .bg(colors.editor_background)
            .overflow_hidden()
            .child(header)
            .child(div().flex_1().min_h_0().child(body))
            .children(details)
    }
}
