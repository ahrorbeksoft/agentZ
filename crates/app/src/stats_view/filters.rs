//! What the Stats sheet's toolbar picks (topics 6 A, 8 A, 15 A, 18 D): the range, Cost or
//! Tokens, the agents shown, whether work outside agentZ counts, and the breakdown, kept in
//! the app's settings so the sheet opens as it was left. One small struct, for the body to
//! read what to show from. The machines are the sheet header's
//! (`sheet_header::machine_filter`), which the Limits tab shares.

use agentz_protocol::agents::AgentId;
use chrono::{DateTime, Days, Local};
use serde::{Deserialize, Serialize};

use crate::sheet_header::Filter;
use crate::times::format_dated_moment;

/// t3code's periods: the past day by the hour, or days.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StatsRange {
    Day,
    Week,
    #[default]
    Month,
    Quarter,
}

impl StatsRange {
    pub const ALL: [Self; 4] = [Self::Day, Self::Week, Self::Month, Self::Quarter];

    /// Its segment's label, as the mock's.
    pub fn short_label(self) -> &'static str {
        match self {
            Self::Day => "24h",
            Self::Week => "7d",
            Self::Month => "30d",
            Self::Quarter => "90d",
        }
    }

    /// t3code's name for it, in its segment's tooltip.
    pub fn label(self) -> &'static str {
        match self {
            Self::Day => "Past 24 hours",
            Self::Week => "Past 7 days",
            Self::Month => "Past 30 days",
            Self::Quarter => "Past 90 days",
        }
    }

    pub fn days(self) -> u64 {
        match self {
            Self::Day => 1,
            Self::Week => 7,
            Self::Month => 30,
            Self::Quarter => 90,
        }
    }

    /// What it spans up to `now`: "Nov 11 – Dec 10", or the hours of the past day.
    pub fn span_label(self, now: DateTime<Local>) -> String {
        if self == Self::Day {
            let start = now - chrono::Duration::hours(24);
            return format!(
                "{} – {}",
                format_dated_moment(start.into()),
                format_dated_moment(now.into())
            );
        }
        let today = now.date_naive();
        let first = today
            .checked_sub_days(Days::new(self.days() - 1))
            .unwrap_or(today);
        format!("{} – {}", first.format("%b %-d"), today.format("%b %-d"))
    }
}

/// t3code's metric tabs, Cost first.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StatsMetric {
    #[default]
    Cost,
    Tokens,
}

impl StatsMetric {
    pub const ALL: [Self; 2] = [Self::Cost, Self::Tokens];

    pub fn label(self) -> &'static str {
        match self {
            Self::Cost => "Cost",
            Self::Tokens => "Tokens",
        }
    }
}

/// What the Breakdown table lists a row for (topic 6 A): t3code's Model and Day, with agentZ's
/// Agent, Account, Machine and Project, in the switch's order.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StatsBreakdown {
    #[default]
    Model,
    Agent,
    Account,
    Machine,
    Project,
    Day,
}

impl StatsBreakdown {
    pub const ALL: [Self; 6] = [
        Self::Model,
        Self::Agent,
        Self::Account,
        Self::Machine,
        Self::Project,
        Self::Day,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Model => "Model",
            Self::Agent => "Agent",
            Self::Account => "Account",
            Self::Machine => "Machine",
            Self::Project => "Project",
            Self::Day => "Day",
        }
    }
}

/// The Stats toolbar's state, and the breakdown picked under it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct StatsFilters {
    pub range: StatsRange,
    pub metric: StatsMetric,
    pub breakdown: StatsBreakdown,
    pub(crate) agents: Filter<AgentId>,
    /// "Include work outside agentZ" (`design/composer-subthreads` topic 14 A): the agents'
    /// own homes are read on every machine, their use outside agentZ and agentZ's threads
    /// from before it kept every login, and added into every figure. Off by default.
    pub include_external: bool,
}

#[cfg(test)]
mod tests {
    use chrono::TimeZone as _;

    use super::*;

    #[test]
    fn a_range_names_its_days() {
        let now = Local
            .with_ymd_and_hms(2026, 12, 10, 14, 30, 0)
            .single()
            .expect("a time");
        assert_eq!(StatsRange::Month.span_label(now), "Nov 11 – Dec 10");
        assert_eq!(StatsRange::Week.span_label(now), "Dec 4 – Dec 10");
        assert_eq!(
            StatsRange::Day.span_label(now),
            "Dec 9 14:30 – Dec 10 14:30"
        );
    }
}
