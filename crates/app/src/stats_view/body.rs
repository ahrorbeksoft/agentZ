//! The Stats sheet's body, under its header (`design/usage-stats` topics 6 A, 16 C;
//! `design/composer-subthreads` topic 14 A): a row of tiles (`figures.rs`), the chart across
//! the whole width with the agents as its legend (`chart.rs`), the cost or tokens by type, the
//! Breakdown (`breakdown.rs`), and the note at the foot. It asks [`UsageStatsStore`] as the
//! sheet opens, as the range or "Include work outside agentZ" change, and on ↻, and adds up
//! its answers as the header's machines and the toolbar's agents pick. With no usage at all it
//! gives its place to `nothing_yet.rs`' message. Its boxes, text and
//! insets are the Limits tab's (`design/usage-3` topics 1 A, 2 B, 4 A).

use std::collections::BTreeSet;
use std::rc::Rc;
use std::time::SystemTime;

use agentz_protocol::agents::AgentId;
use chrono::{DateTime, Local};
use gpui::{AnyElement, App, Context, Entity, ScrollHandle, Window};
use ui::{WithScrollbar as _, prelude::*};

use super::StatsView;
use super::breakdown::{lines, render_breakdown};
use super::chart::render_chart;
use super::details::Details;
use super::external::external_agents;
use super::figures::{render_share, render_tiles, type_segments};
use super::filters::{StatsFilters, StatsMetric, StatsRange};
use super::format::Names;
use super::nothing_yet::LongestRange;
use crate::machines::{MachineId, Machines};
use crate::names::join_names;
use crate::settings_page::render_row_description;
use crate::sheet_header::{Reach, machine_filter, machine_reach};
use crate::usage_stats::{MachineState, MergedStats, StatsFilter, UsageStatsStore};

pub(crate) struct StatsBody {
    pub(super) store: Entity<UsageStatsStore>,
    /// The range and the agents whose own homes were last asked for, to ask again when they
    /// change.
    asked: Option<(StatsRange, BTreeSet<AgentId>)>,
    /// Asked once the range has no usage, to tell whether there's been any at all.
    pub(super) longest: Option<LongestRange>,
    pub(super) hovered_bar: Option<usize>,
    pub(super) details: Option<Details>,
    /// The answers added up as last drawn, until something they're made of changes: the sheet
    /// draws again with every scroll step and every bar the pointer crosses.
    merged: Option<Rc<MergedStats>>,
    scroll: ScrollHandle,
}

impl StatsBody {
    pub(crate) fn new(cx: &mut App) -> Self {
        Self {
            store: UsageStatsStore::new(cx),
            asked: None,
            longest: None,
            hovered_bar: None,
            details: None,
            merged: None,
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

    /// A machine connected, went away, or has other agents, accounts or projects.
    pub(crate) fn machines_changed(&mut self, filters: &StatsFilters, cx: &mut App) {
        self.forget_merged();
        self.sync(filters, cx);
        self.store
            .update(cx, |store, cx| store.machines_changed(cx));
    }

    /// ↻: every machine scans again now.
    pub(crate) fn refresh(&mut self, filters: &StatsFilters, cx: &mut App) {
        let (range, external) = (filters.range, external_agents(filters.include_external, cx));
        self.asked = Some((range, external.clone()));
        self.longest = None;
        self.store
            .update(cx, |store, cx| store.ask(range, external, true, cx));
    }

    /// Whether any shown machine is still scanning, which spins the toolbar's Refresh icon.
    pub(crate) fn is_refreshing(&self, cx: &App) -> bool {
        self.pending(cx)
    }

    /// The menus' picks as the merge takes them: the machines and agents left in.
    fn stats_filter(&self, filters: &StatsFilters, cx: &App) -> StatsFilter {
        let store = self.store.read(cx);
        let shown_machines = machine_filter(cx);
        let machines: BTreeSet<MachineId> = store
            .machines()
            .iter()
            .map(|stats| stats.machine)
            .filter(|machine| shown_machines.shows(machine))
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

    pub(super) fn merged(&mut self, filters: &StatsFilters, cx: &App) -> Rc<MergedStats> {
        if let Some(merged) = &self.merged {
            return merged.clone();
        }
        let merged = Rc::new(
            self.store
                .read(cx)
                .merged(&self.stats_filter(filters, cx), cx)
                .with_external(filters.include_external),
        );
        self.merged = Some(merged.clone());
        merged
    }

    /// Has the next draw add the answers up again.
    pub(super) fn forget_merged(&mut self) {
        self.merged = None;
    }

    /// A sentence for each reason a shown machine's figures aren't in the totals, or are only
    /// as last read (`design/usage-stats` topic 17 A's words, at the foot, where they don't
    /// move the page).
    fn left_out(&self, cx: &App) -> Vec<String> {
        let shown_machines = machine_filter(cx);
        let machines = Machines::global(cx).read(cx);
        let mut connecting = Vec::new();
        let mut unreachable = Vec::new();
        let mut out_of_date = Vec::new();
        let mut needs_update = Vec::new();
        let mut failed = Vec::new();
        for stats in self
            .store
            .read(cx)
            .partial()
            .filter(|stats| shown_machines.shows(&stats.machine))
        {
            let name = machines.label(stats.machine, cx);
            match &stats.state {
                MachineState::CantBeReached if stats.answer.is_some() => out_of_date.push(name),
                MachineState::CantBeReached
                    if machine_reach(stats.machine, cx) == Reach::Connecting =>
                {
                    connecting.push(name)
                }
                MachineState::CantBeReached => unreachable.push(name),
                MachineState::UpdateRequired => needs_update.push(name),
                MachineState::Failed(why) => failed.push(format!(
                    "{name} couldn't count its usage: {}.",
                    why.trim_end_matches('.')
                )),
                MachineState::Asking | MachineState::Scanning(_) | MachineState::Answered => {}
            }
        }
        let its = |names: &[SharedString]| if names.len() == 1 { "its" } else { "their" };
        let mut sentences = Vec::new();
        if !connecting.is_empty() {
            sentences.push(format!(
                "{} {} still connecting, so {} usage isn't counted yet.",
                join_names(&connecting),
                if connecting.len() == 1 { "is" } else { "are" },
                its(&connecting)
            ));
        }
        if !unreachable.is_empty() {
            sentences.push(format!(
                "{} can't be reached, so {} usage isn't counted.",
                join_names(&unreachable),
                its(&unreachable)
            ));
        }
        if !out_of_date.is_empty() {
            sentences.push(format!(
                "{} can't be reached, so {} usage may be out of date.",
                join_names(&out_of_date),
                its(&out_of_date)
            ));
        }
        if !needs_update.is_empty() {
            sentences.push(format!(
                "{} {} an update, so {} usage isn't counted.",
                join_names(&needs_update),
                if needs_update.len() == 1 {
                    "needs"
                } else {
                    "need"
                },
                its(&needs_update)
            ));
        }
        sentences.extend(failed);
        sentences
    }

    /// What the table says with no figures to show: that no machine answered, when none did.
    pub(super) fn empty_text(
        &self,
        filters: &StatsFilters,
        merged: &MergedStats,
        cx: &App,
    ) -> Option<String> {
        if self.pending(cx) || !merged.total.agentz.is_empty() {
            return None;
        }
        let shown_machines = machine_filter(cx);
        let answered = self
            .store
            .read(cx)
            .machines()
            .iter()
            .any(|stats| shown_machines.shows(&stats.machine) && stats.state.is_done());
        let left_out = self.left_out(cx);
        Some(if answered || left_out.is_empty() {
            format!("No usage in the {}.", filters.range.label().to_lowercase())
        } else {
            left_out.join(" ")
        })
    }

    /// Whether figures are still coming: a shown machine's, or those that tell whether there's
    /// been any usage at all.
    fn pending(&self, cx: &App) -> bool {
        let shown_machines = machine_filter(cx);
        self.store
            .read(cx)
            .partial()
            .any(|stats| shown_machines.shows(&stats.machine) && still_coming(&stats.state))
            || self.is_asking_longest(cx)
    }

    /// The note at the foot (topic 16 C), with the prices' date, the agents whose history isn't
    /// counted and the machines whose figures aren't in.
    fn render_foot(&self, merged: &MergedStats, names: &Names, cx: &App) -> AnyElement {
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
        for sentence in self.left_out(cx) {
            note.push(' ');
            note.push_str(&sentence);
        }
        div()
            .debug_selector(|| "stats-foot".into())
            .pt_2()
            // As a Settings section's note.
            .child(render_row_description(note))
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
        let pending = self.pending(cx);
        let metric = filters.metric;
        let empty = self.empty_text(filters, merged, cx);
        let is_phone = crate::responsive::is_phone(window);
        let agents = merged
            .agents
            .iter()
            .filter(|row| !row.figures.agentz.is_empty())
            .count();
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
            .px(px(24.))
            .py(px(20.))
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .child(
                v_flex()
                    .w_full()
                    .max_w(px(960.))
                    .mx_auto()
                    .gap(px(16.))
                    .child(div().flex_none().child(toolbar))
                    .child(dim(div(), 0.55).child(render_tiles(
                        &merged.total.agentz,
                        agents,
                        metric,
                        cx,
                    )))
                    .child(dim(div(), 0.7).child(render_chart(
                        merged,
                        metric,
                        filters.range,
                        &names,
                        self.hovered_bar,
                        is_phone,
                        cx,
                    )))
                    .child(dim(div(), 0.55).child(render_share(
                        by_type,
                        type_segments(metric, &merged.total.agentz, cx),
                        cx,
                    )))
                    .child(dim(div(), 0.7).child(render_breakdown(
                        filters.breakdown,
                        &lines,
                        merged,
                        metric,
                        empty,
                        is_phone,
                        cx,
                    )))
                    .child(self.render_foot(merged, &names, cx)),
            );
        v_flex()
            .size_full()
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

pub(super) fn still_coming(state: &MachineState) -> bool {
    matches!(state, MachineState::Asking | MachineState::Scanning(_))
}

/// "Dec 10".
fn day_of(time: SystemTime) -> String {
    DateTime::<Local>::from(time).format("%b %-d").to_string()
}
