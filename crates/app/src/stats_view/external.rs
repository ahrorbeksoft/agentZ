//! "Include work outside agentZ" (`design/composer-subthreads` topic 14 A), one switch in the
//! Stats header in place of a switch per agent and a second line under every figure: on,
//! every machine reads the agents' own homes it knows (their use outside agentZ, and
//! agentZ's threads from before it kept every login) for numbers only, and their figures are
//! added into every tile, bar and row ([`crate::usage_stats::MergedStats::with_external`]).
//! The choice is the app's, for every machine (`StatsFilters::include_external`); its tooltip
//! names the folders the machines said they can read.

use std::collections::BTreeSet;

use agentz_protocol::agents::AgentId;
use gpui::{AnyElement, App, Entity};
use ui::{Switch, SwitchLabelPosition, ToggleState, Tooltip, prelude::*};

use super::StatsView;
use crate::usage_stats::UsageStatsStore;

/// The agents whose own homes the machines are asked to read: every installed one while the
/// switch is on, none while it's off. A machine also reads every built-in agent's existing
/// home then, since work outside agentZ needn't be on an agent agentZ installed.
pub(super) fn external_agents(include: bool, cx: &App) -> BTreeSet<AgentId> {
    if !include {
        return BTreeSet::new();
    }
    StatsView::agent_items(cx)
        .into_iter()
        .map(|item| item.item)
        .collect()
}

/// "Reads ~/.claude and ~/.codex on every machine, for numbers only.", from what the machines
/// said they can read.
fn folders_note(store: &UsageStatsStore) -> String {
    let mut folders: Vec<&str> = Vec::new();
    for answer in store
        .machines()
        .iter()
        .filter_map(|stats| stats.answer.as_ref())
    {
        for folder in answer.external_homes.values() {
            if !folders.contains(&folder.as_str()) {
                folders.push(folder);
            }
        }
    }
    if folders.is_empty() {
        return "Reads the agents' own folders on every machine, for numbers only.".to_string();
    }
    let names: Vec<SharedString> = folders
        .into_iter()
        .map(|folder| SharedString::from(folder.to_string()))
        .collect();
    format!(
        "Reads {} on every machine, for numbers only.",
        crate::names::join_names(&names)
    )
}

/// What the switch includes, in its tooltip and that of the empty page's button for it.
pub(super) fn external_note(store: &UsageStatsStore) -> SharedString {
    format!(
        "Your agents' use outside agentZ, and threads from before agentZ kept their logins. {}",
        folders_note(store)
    )
    .into()
}

pub(super) fn render_external_switch(
    store: &Entity<UsageStatsStore>,
    include: bool,
    cx: &App,
) -> AnyElement {
    let note = external_note(store.read(cx));
    div()
        .id("stats-external")
        .debug_selector(|| "stats-external".into())
        .child(
            Switch::new("stats-external-switch", ToggleState::from(include))
                .label("Include work outside agentZ")
                .label_position(SwitchLabelPosition::Start)
                .label_size(LabelSize::Small)
                .label_color(Color::Muted)
                .on_click(|state, _, cx| {
                    let include = *state == ToggleState::Selected;
                    StatsView::update_filters(|filters| filters.include_external = include, cx)
                }),
        )
        .tooltip(Tooltip::text(note))
        .into_any_element()
}
