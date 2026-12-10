//! How Stats writes its figures (t3code's `usageFormat.ts`: dollars, tokens in K, M and B,
//! shares) and names what they're about: days and hours, and each agent's name, icon and
//! color, the same in the lines, the chart and the breakdown.

use std::collections::HashMap;

use agentz_protocol::agents::AgentId;
use agentz_protocol::usage_stats::UsagePeriod;
use gpui::{App, Hsla, pattern_slash};
use ui::prelude::*;

use super::StatsView;
use super::filters::StatsMetric;
use crate::machines::{MachineId, Machines};
use crate::usage_stats::{Figures, MergedStats};

/// t3code's `formatUsd`: "$1,284.37".
pub(super) fn money(value: f64) -> String {
    let cents = (value * 100.).round().max(0.) as u64;
    format!("${}.{:02}", grouped(cents / 100), cents % 100)
}

fn grouped(value: u64) -> String {
    let digits = value.to_string();
    let mut out = String::new();
    for (index, digit) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index).is_multiple_of(3) {
            out.push(',');
        }
        out.push(digit);
    }
    out
}

/// t3code's `formatTokens`: "980", "98.4M", "1.41B", three digits at most.
pub(super) fn tokens(value: u64) -> String {
    if value < 1000 {
        return value.to_string();
    }
    let mut scaled = value as f64 / 1000.;
    let mut suffix = 0;
    const SUFFIXES: [&str; 4] = ["K", "M", "B", "T"];
    // The unit is picked after rounding, so 999,999 reads 1M rather than 1000K.
    while round_to_digits(scaled) >= 1000. && suffix < SUFFIXES.len() - 1 {
        scaled /= 1000.;
        suffix += 1;
    }
    let decimals = match round_to_digits(scaled) {
        value if value >= 100. => 0,
        value if value >= 10. => 1,
        _ => 2,
    };
    let text = format!("{scaled:.decimals$}");
    let text = if text.contains('.') {
        text.trim_end_matches('0').trim_end_matches('.')
    } else {
        &text
    };
    format!("{text}{}", SUFFIXES[suffix])
}

/// Three significant digits, as `tokens` writes them.
fn round_to_digits(value: f64) -> f64 {
    let decimals = if value >= 100. {
        0
    } else if value >= 10. {
        1
    } else {
        2
    };
    let factor = 10f64.powi(decimals);
    (value * factor).round() / factor
}

/// A share as a whole percent, as the mocks write it; a sliver isn't 0% and nearly all isn't
/// 100% (t3code's `formatPercent`).
pub(super) fn percent(share: f64) -> String {
    let percent = share * 100.;
    if percent > 0. && percent < 0.5 {
        "<1%".into()
    } else if percent < 100. && percent >= 99.5 {
        ">99%".into()
    } else {
        format!("{percent:.0}%")
    }
}

/// `part` of `whole`, as a share, 0 for nothing.
pub(super) fn share(part: f64, whole: f64) -> f64 {
    if whole > 0. { part / whole } else { 0. }
}

/// "Dec 9" for `2026-12-09`.
pub(super) fn day_label(day: &str) -> String {
    match day.parse::<jiff::civil::Date>() {
        Ok(date) => date.strftime("%b %-d").to_string(),
        Err(_) => day.to_string(),
    }
}

/// A chart period: its day, or its hour for the past 24 hours.
pub(super) fn period_label(period: &UsagePeriod) -> String {
    match period.hour {
        Some(hour) => format!("{hour:02}:00"),
        None => day_label(&period.day),
    }
}

/// What a figure leads with: its cost or its tokens.
pub(super) fn value(metric: StatsMetric, figures: &Figures) -> f64 {
    match metric {
        StatsMetric::Cost => figures.cost_usd,
        StatsMetric::Tokens => figures.tokens.total() as f64,
    }
}

pub(super) fn value_text(metric: StatsMetric, value: f64) -> String {
    match metric {
        StatsMetric::Cost => money(value),
        StatsMetric::Tokens => tokens(value.round() as u64),
    }
}

/// The figure the metric picks, and the other one, shown small under it (topic 8 A).
pub(super) fn lead(metric: StatsMetric, figures: &Figures) -> String {
    value_text(metric, value(metric, figures))
}

pub(super) fn other(metric: StatsMetric, figures: &Figures) -> String {
    match metric {
        StatsMetric::Cost => format!("{} tokens", tokens(figures.tokens.total())),
        StatsMetric::Tokens => money(figures.cost_usd),
    }
}

pub(super) fn sessions(count: u64) -> String {
    match count {
        1 => "1 session".into(),
        count => format!("{} sessions", grouped(count)),
    }
}

/// External drawn in its agent's color, hatched, so it never reads as agentZ's (topic 12 A).
pub(super) fn hatch(color: Hsla) -> gpui::Background {
    pattern_slash(color, 2., 2.)
}

/// The "External" tag beside External's figures.
pub(super) fn external_tag(cx: &App) -> impl IntoElement {
    div()
        .flex_none()
        .px_1()
        .rounded_sm()
        .border_1()
        .border_dashed()
        .border_color(cx.theme().colors().text_placeholder)
        .child(
            Label::new("External")
                .size(LabelSize::XSmall)
                .color(Color::Muted),
        )
}

/// A dot in an agent's color.
pub(super) fn dot(color: Hsla) -> impl IntoElement {
    div().size(px(8.)).flex_none().rounded_full().bg(color)
}

/// An agent as Stats shows it.
#[derive(Clone)]
pub(super) struct AgentLook {
    pub name: SharedString,
    pub icon: Icon,
    pub color: Hsla,
}

/// The names, icons and colors of the agents and machines the figures are about.
pub(super) struct Names {
    agents: HashMap<AgentId, AgentLook>,
    machines: HashMap<MachineId, (SharedString, IconName)>,
}

impl Names {
    /// Agents take the theme's accent colors in the agent menu's order (installed agents by
    /// name), then any other agent the figures name, so an agent keeps its color as the range
    /// changes.
    pub(super) fn new(merged: &MergedStats, cx: &App) -> Self {
        let accents = cx.theme().accents();
        let mut agents = HashMap::new();
        let mut looks: Vec<(AgentId, SharedString, Icon)> = StatsView::agent_items(cx)
            .into_iter()
            .filter_map(|item| Some((item.item, item.name, item.icon?)))
            .collect();
        for row in &merged.agents {
            if !looks.iter().any(|(agent, _, _)| *agent == row.key) {
                looks.push((
                    row.key.clone(),
                    row.key.to_string().into(),
                    Icon::new(IconName::Sparkle),
                ));
            }
        }
        for (index, (agent, name, icon)) in looks.into_iter().enumerate() {
            let color = accents.color_for_index(index as u32);
            agents.insert(agent, AgentLook { name, icon, color });
        }
        let machines = Machines::global(cx).read(cx);
        let machines = machines
            .clients()
            .iter()
            .map(|client| {
                let machine = client.read(cx).machine();
                (
                    machine,
                    (
                        client.read(cx).label().clone(),
                        machines.machine_icon(machine, cx),
                    ),
                )
            })
            .collect();
        Self { agents, machines }
    }

    pub(super) fn agent(&self, agent: &AgentId) -> AgentLook {
        self.agents
            .get(agent)
            .cloned()
            .unwrap_or_else(|| AgentLook {
                name: agent.to_string().into(),
                icon: Icon::new(IconName::Sparkle),
                color: gpui::hsla(0., 0., 0.5, 1.),
            })
    }

    pub(super) fn machine(&self, machine: MachineId) -> (SharedString, IconName) {
        self.machines
            .get(&machine)
            .cloned()
            .unwrap_or_else(|| ("Removed machine".into(), IconName::Server))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn figures_read_as_t3codes() {
        assert_eq!(money(1284.371), "$1,284.37");
        assert_eq!(money(0.), "$0.00");
        assert_eq!(tokens(980), "980");
        assert_eq!(tokens(98_400_000), "98.4M");
        assert_eq!(tokens(1_410_000_000), "1.41B");
        assert_eq!(tokens(112_000_000), "112M");
        assert_eq!(tokens(999_999), "1M");
        assert_eq!(percent(0.62), "62%");
        assert_eq!(percent(0.001), "<1%");
        assert_eq!(percent(0.999), ">99%");
        assert_eq!(day_label("2026-12-09"), "Dec 9");
    }
}
