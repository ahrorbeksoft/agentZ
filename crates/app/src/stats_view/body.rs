//! The Stats sheet's body, under its header (`design/usage-stats` topics 6 A, 16 C, 17 A;
//! `design/composer-subthreads` topic 14 A): the partial line, then a row of tiles
//! (`figures.rs`), the chart across the whole width with the agents as its legend
//! (`chart.rs`), the cost or tokens by type, the Breakdown (`breakdown.rs`), and the note at
//! the foot. It asks [`UsageStatsStore`] as the sheet opens, as the range or "Include work
//! outside agentZ" change, and on ↻, and adds up its answers as the header's menus pick.

use std::collections::BTreeSet;
use std::time::SystemTime;

use agentz_protocol::agents::AgentId;
use chrono::{DateTime, Local};
use gpui::{AnyElement, App, Context, Entity, ScrollHandle, Window};
use ui::{CommonAnimationExt as _, WithScrollbar as _, prelude::*};

use super::StatsView;
use super::breakdown::{lines, render_breakdown};
use super::chart::render_chart;
use super::details::Details;
use super::external::external_agents;
use super::figures::{render_share, render_tiles, type_segments};
use super::filters::{StatsFilters, StatsMetric, StatsRange};
use super::format::Names;
use crate::machines::{MachineId, Machines};
use crate::sheet_header::join_names;
use crate::usage_stats::{MachineState, MergedStats, StatsFilter, UsageStatsStore};

pub(crate) struct StatsBody {
    pub(super) store: Entity<UsageStatsStore>,
    /// The range and the agents whose own homes were last asked for, to ask again when they
    /// change.
    asked: Option<(StatsRange, BTreeSet<AgentId>)>,
    refreshing: bool,
    pub(super) hovered_bar: Option<usize>,
    pub(super) details: Option<Details>,
    scroll: ScrollHandle,
}

impl StatsBody {
    pub(crate) fn new(cx: &mut App) -> Self {
        Self {
            store: UsageStatsStore::new(cx),
            asked: None,
            refreshing: false,
            hovered_bar: None,
            details: None,
            scroll: ScrollHandle::new(),
        }
    }

    /// Asks every machine as the sheet opens, and again once the range or "Include work
    /// outside agentZ" change, which the store doesn't watch.
    pub(crate) fn sync(&mut self, filters: &StatsFilters, cx: &mut App) {
        let asking = (filters.range, external_agents(filters.include_external, cx));
        if self.asked.as_ref() == Some(&asking) {
            return;
        }
        self.asked = Some(asking.clone());
        let (range, external) = asking;
        self.store
            .update(cx, |store, cx| store.ask(range, external, false, cx));
    }

    /// ↻: every machine scans again now.
    pub(crate) fn refresh(&mut self, filters: &StatsFilters, cx: &mut App) {
        let (range, external) = (filters.range, external_agents(filters.include_external, cx));
        self.asked = Some((range, external.clone()));
        self.refreshing = true;
        self.store
            .update(cx, |store, cx| store.ask(range, external, true, cx));
    }

    /// Whether what ↻ asked for is still coming, which spins it.
    pub(crate) fn is_refreshing(&self, cx: &App) -> bool {
        self.refreshing
            && self
                .store
                .read(cx)
                .machines()
                .iter()
                .any(|stats| still_coming(&stats.state))
    }

    /// The menus' picks as the merge takes them: the machines and agents left in.
    fn stats_filter(&self, filters: &StatsFilters, cx: &App) -> StatsFilter {
        let store = self.store.read(cx);
        let machines: BTreeSet<MachineId> = store
            .machines()
            .iter()
            .map(|stats| stats.machine)
            .filter(|machine| filters.machines.shows(machine))
            .collect();
        let mut agents: BTreeSet<AgentId> = StatsView::agent_items(cx)
            .into_iter()
            .map(|item| item.item)
            .collect();
        for answer in store
            .machines()
            .iter()
            .filter_map(|stats| stats.answer.as_ref())
        {
            agents.extend(answer.buckets.iter().map(|bucket| bucket.agent.clone()));
            agents.extend(answer.sessions.iter().map(|session| session.agent.clone()));
            agents.extend(answer.sources.iter().map(|source| source.agent.clone()));
        }
        agents.retain(|agent| filters.agents.shows(agent));
        StatsFilter {
            machines: Some(machines),
            agents: Some(agents),
        }
    }

    pub(super) fn merged(&self, filters: &StatsFilters, cx: &App) -> MergedStats {
        self.store
            .read(cx)
            .merged(&self.stats_filter(filters, cx), cx)
            .with_external(filters.include_external)
    }

    /// The machines shown whose figures are still coming.
    fn pending(&self, filters: &StatsFilters, cx: &App) -> bool {
        self.store
            .read(cx)
            .partial()
            .any(|stats| filters.machines.shows(&stats.machine) && still_coming(&stats.state))
    }

    /// The partial line (topic 17 A): the machines still scanning, then those whose usage
    /// isn't counted, and why.
    fn render_partial_line(&self, filters: &StatsFilters, cx: &App) -> Option<AnyElement> {
        let store = self.store.read(cx);
        let machines = Machines::global(cx).read(cx);
        let mut scanning = Vec::new();
        let mut unreachable = Vec::new();
        let mut outdated = Vec::new();
        let mut failed = Vec::new();
        for stats in store
            .partial()
            .filter(|stats| filters.machines.shows(&stats.machine))
        {
            let name = machines.label(stats.machine, cx);
            match &stats.state {
                MachineState::Asking | MachineState::Scanning(_) => scanning.push(name),
                MachineState::CantBeReached => unreachable.push(name),
                MachineState::UpdateRequired => outdated.push(name),
                MachineState::Failed(why) => {
                    failed.push(format!("{name} couldn't count its usage: {why}"))
                }
                MachineState::Answered => {}
            }
        }
        let their = |names: &[SharedString]| if names.len() == 1 { "its" } else { "their" };
        let mut warnings = Vec::new();
        if !unreachable.is_empty() {
            warnings.push(format!(
                "{} can't be reached; {} usage isn't counted.",
                join_names(&unreachable),
                their(&unreachable)
            ));
        }
        if !outdated.is_empty() {
            warnings.push(format!(
                "{} {} a server update for Stats; {} usage isn't counted.",
                join_names(&outdated),
                if outdated.len() == 1 { "needs" } else { "need" },
                their(&outdated)
            ));
        }
        warnings.extend(failed);
        if scanning.is_empty() && warnings.is_empty() {
            return None;
        }
        let scanning = (!scanning.is_empty()).then(|| {
            h_flex()
                .gap_1p5()
                .child(
                    Icon::new(IconName::RotateCw)
                        .size(IconSize::XSmall)
                        .color(Color::Muted)
                        .with_rotate_animation(2),
                )
                .child(
                    Label::new(format!(
                        "Totals are partial while {} {}.",
                        join_names(&scanning),
                        if scanning.len() == 1 { "scans" } else { "scan" }
                    ))
                    .size(LabelSize::XSmall)
                    .color(Color::Muted),
                )
        });
        Some(
            h_flex()
                .debug_selector(|| "stats-partial".into())
                .flex_none()
                .flex_wrap()
                .gap_2()
                .px(px(18.))
                .py_2()
                .border_b_1()
                .border_color(cx.theme().colors().border)
                .children(scanning)
                .children(warnings.into_iter().map(|warning| {
                    Label::new(warning)
                        .size(LabelSize::XSmall)
                        .color(Color::Warning)
                }))
                .into_any_element(),
        )
    }

    /// The note at the foot (topic 16 C), with the prices' date and the agents whose
    /// history isn't counted.
    fn render_foot(merged: &MergedStats, names: &Names) -> AnyElement {
        let mut note =
            "Costs are API-equivalent estimates from published prices, not your bill.".to_string();
        if let Some(updated) = merged.prices_updated_at {
            note.push_str(&format!(
                " Prices from LiteLLM, updated {}.",
                day_of(updated)
            ));
        }
        let mut uncounted: Vec<SharedString> = Vec::new();
        for (_, agent) in &merged.not_counted {
            let name = names.agent(agent).name;
            if !uncounted.contains(&name) {
                uncounted.push(name);
            }
        }
        if !uncounted.is_empty() {
            note.push_str(&format!(
                " Usage of {} isn't counted yet.",
                join_names(&uncounted)
            ));
        }
        div()
            .debug_selector(|| "stats-foot".into())
            .pt_2()
            .child(
                Label::new(note)
                    .size(LabelSize::XSmall)
                    .color(Color::Placeholder),
            )
            .into_any_element()
    }

    pub(crate) fn render(
        &self,
        filters: &StatsFilters,
        merged: &MergedStats,
        toolbar: AnyElement,
        window: &mut Window,
        cx: &mut Context<StatsView>,
    ) -> AnyElement {
        let names = Names::new(merged, cx);
        let pending = self.pending(filters, cx);
        let metric = filters.metric;
        let empty = (!pending && merged.total.agentz.is_empty())
            .then(|| format!("No usage in the {}.", filters.range.label().to_lowercase()));
        let lines = lines(filters.breakdown, merged, &names, cx);
        let by_type = match metric {
            StatsMetric::Cost => "Cost by type",
            StatsMetric::Tokens => "Tokens by type",
        };
        // Figures still coming are dimmed (topic 17 A). Each section keeps its height, not
        // shrunk to fit the sheet: the page scrolls.
        let dim = |element: Div, opacity: f32| {
            let element = element.flex_none();
            if pending {
                element.opacity(opacity)
            } else {
                element
            }
        };
        let page = v_flex()
            .id("stats-body")
            .size_full()
            .px(px(26.))
            .py(px(22.))
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .child(
                v_flex()
                    .w_full()
                    .max_w(px(960.))
                    .mx_auto()
                    .gap(px(20.))
                    .child(div().flex_none().child(toolbar))
                    .child(dim(div(), 0.55).child(render_tiles(&merged.total.agentz, metric, cx)))
                    .child(dim(div(), 0.7).child(render_chart(
                        merged,
                        metric,
                        filters.range,
                        &names,
                        self.hovered_bar,
                        cx,
                    )))
                    .child(dim(div(), 0.55).child(render_share(
                        by_type,
                        type_segments(metric, &merged.total.agentz),
                        cx,
                    )))
                    .child(dim(div(), 0.7).child(render_breakdown(
                        filters.breakdown,
                        &lines,
                        merged,
                        metric,
                        empty,
                        cx,
                    )))
                    .child(Self::render_foot(merged, &names)),
            );
        v_flex()
            .size_full()
            .children(self.render_partial_line(filters, cx))
            .child(
                div()
                    .id("stats-body-scroll")
                    .flex_1()
                    .min_h_0()
                    .child(page)
                    .vertical_scrollbar_for(&self.scroll, window, cx),
            )
            .into_any_element()
    }
}

fn still_coming(state: &MachineState) -> bool {
    matches!(state, MachineState::Asking | MachineState::Scanning(_))
}

/// "Dec 10".
fn day_of(time: SystemTime) -> String {
    DateTime::<Local>::from(time).format("%b %-d").to_string()
}
