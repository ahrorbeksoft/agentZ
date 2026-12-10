//! The Breakdown table (topics 6 A, 9 B, 12 A; t3code's breakdown, ccusage's columns): its
//! switch, t3code's Model and Day with agentZ's Agent, Account, Machine and Project, and a row
//! for each with its share bar, Cost, Share, Tokens and Cache hit. External's rows follow
//! agentZ's, tagged and hatched, so they're never in its figures ("Claude Agent External"
//! after the accounts). A row opens the details dialog (topic 10 A).

use std::collections::BTreeSet;

use agentz_protocol::agents::AgentId;
use gpui::{AnyElement, Context, Hsla};
use ui::{ToggleButtonGroup, ToggleButtonGroupStyle, ToggleButtonSimple, prelude::*};

use super::StatsView;
use super::filters::{StatsBreakdown, StatsMetric};
use super::format::{self, Names};
use crate::machines::MachineId;
use crate::usage_stats::{AccountKey, Figures, MergedStats, ModelKey, ProjectKey, Row, Split};

/// A row of the breakdown, and what its dialog shows.
#[derive(Clone)]
pub(super) struct Line {
    pub name: SharedString,
    pub icon: Option<Icon>,
    /// What it is, beside its share in its dialog: a model's or account's agent, "Machine".
    pub kind: SharedString,
    pub external: bool,
    pub figures: Figures,
    pub color: Hsla,
    /// A model's key, for Set price.
    pub model: Option<ModelKey>,
    pub machines: BTreeSet<MachineId>,
}

/// What a row is, before its figures are split into agentZ's and External's.
struct Look {
    name: SharedString,
    icon: Option<Icon>,
    kind: SharedString,
    color: Hsla,
    model: Option<ModelKey>,
}

/// Every row of `breakdown`: agentZ's in the merge's order, then External's.
pub(super) fn lines(
    breakdown: StatsBreakdown,
    merged: &MergedStats,
    names: &Names,
    cx: &App,
) -> Vec<Line> {
    let accent = cx.theme().colors().text_accent;
    let plain = |name: SharedString, icon: Option<IconName>, kind: &str| Look {
        name,
        icon: icon.map(Icon::new),
        kind: kind.to_string().into(),
        color: accent,
        model: None,
    };
    let of_agent = |agent: &AgentId, name: Option<SharedString>| {
        let look = names.agent(agent);
        Look {
            name: name.unwrap_or_else(|| look.name.clone()),
            icon: Some(look.icon),
            kind: look.name,
            color: look.color,
            model: None,
        }
    };
    match breakdown {
        StatsBreakdown::Model => split(&merged.models, |row| Look {
            model: Some(row.key.clone()),
            ..of_agent(&row.key.agent, Some(row.key.model.clone().into()))
        }),
        StatsBreakdown::Agent => split(&merged.agents, |row| Look {
            kind: "Agent".into(),
            ..of_agent(&row.key, None)
        }),
        StatsBreakdown::Account => split(&merged.accounts, |row| match &row.key {
            AccountKey::Login { agent, email, .. } => of_agent(
                agent,
                Some(row.label.clone().unwrap_or_else(|| email.clone().into())),
            ),
            AccountKey::Account { agent, account, .. } => of_agent(
                agent,
                Some(
                    row.label
                        .clone()
                        .unwrap_or_else(|| format!("Account {account}").into()),
                ),
            ),
            AccountKey::Removed { agent, .. } => of_agent(agent, Some("Removed account".into())),
            AccountKey::ThreadTitles(agent) => of_agent(agent, Some("Thread titles".into())),
            AccountKey::External(agent) => of_agent(agent, None),
        }),
        StatsBreakdown::Machine => split(&merged.machines, |row| {
            let (name, icon) = names.machine(row.key);
            plain(name, Some(icon), "Machine")
        }),
        StatsBreakdown::Project => split(&merged.projects, |row| {
            let (name, icon): (SharedString, _) = match &row.key {
                ProjectKey::Group(_) => (
                    row.label.clone().unwrap_or_else(|| "Project".into()),
                    IconName::Folder,
                ),
                ProjectKey::Gone { .. } => ("Removed project".into(), IconName::Folder),
                ProjectKey::Chats => ("Chats".into(), IconName::Chat),
                ProjectKey::Workspaces => ("Workspaces".into(), IconName::Screen),
                ProjectKey::ThreadTitles => ("Thread titles".into(), IconName::Hash),
                ProjectKey::NotInProject => ("Not in a project".into(), IconName::Folder),
            };
            plain(name, Some(icon), "Project")
        }),
        // t3code lists days newest first.
        StatsBreakdown::Day => {
            let days: Vec<Row<String>> = merged.days.iter().rev().cloned().collect();
            split(&days, |row| {
                plain(format::day_label(&row.key).into(), None, "Day")
            })
        }
    }
}

fn split<K>(rows: &[Row<K>], look: impl Fn(&Row<K>) -> Look) -> Vec<Line> {
    let mut agentz = Vec::new();
    let mut external = Vec::new();
    for row in rows {
        let Split {
            agentz: ours,
            external: theirs,
        } = &row.figures;
        for (is_external, figures, lines) in
            [(false, ours, &mut agentz), (true, theirs, &mut external)]
        {
            if figures.is_empty() && figures.tokens.total() == 0 {
                continue;
            }
            let look = look(row);
            lines.push(Line {
                name: look.name,
                icon: look.icon,
                kind: look.kind,
                external: is_external,
                figures: figures.clone(),
                color: look.color,
                model: look.model,
                machines: row.machines.clone(),
            });
        }
    }
    agentz.extend(external);
    agentz
}

/// A line's share of its side's whole: agentZ's of agentZ's, External's of External's.
pub(super) fn line_share(line: &Line, merged: &MergedStats, metric: StatsMetric) -> f64 {
    let whole = if line.external {
        &merged.total.external
    } else {
        &merged.total.agentz
    };
    format::share(
        format::value(metric, &line.figures),
        format::value(metric, whole),
    )
}

const SHARE_BAR_WIDTH: f32 = 180.;

pub(super) fn render_breakdown(
    breakdown: StatsBreakdown,
    lines: &[Line],
    merged: &MergedStats,
    metric: StatsMetric,
    empty: Option<String>,
    cx: &mut Context<StatsView>,
) -> AnyElement {
    let colors = cx.theme().colors().clone();
    let switch = ToggleButtonGroup::single_row(
        "stats-breakdown-switch",
        StatsBreakdown::ALL.map(|breakdown| {
            ToggleButtonSimple::new(breakdown.label(), move |_, _, cx| {
                StatsView::update_filters(|filters| filters.breakdown = breakdown, cx)
            })
        }),
    )
    .style(ToggleButtonGroupStyle::Outlined)
    .label_size(LabelSize::Small)
    .auto_width()
    .selected_index(
        StatsBreakdown::ALL
            .iter()
            .position(|each| *each == breakdown)
            .unwrap_or_default(),
    );
    let peak = lines
        .iter()
        .map(|line| format::value(metric, &line.figures))
        .fold(0., f64::max);
    let cell = |width: f32, text: SharedString, color: Color| {
        div()
            .w(px(width))
            .flex_none()
            .flex()
            .justify_end()
            .child(Label::new(text).size(LabelSize::Small).color(color))
    };
    let head = h_flex()
        .h(px(26.))
        .border_b_1()
        .border_color(colors.border)
        .child(
            div()
                .w(px(26.))
                .flex_none()
                .child(Label::new("#").size(LabelSize::XSmall).color(Color::Muted)),
        )
        .child(
            div().flex_1().child(
                Label::new(breakdown.label())
                    .size(LabelSize::XSmall)
                    .color(Color::Muted),
            ),
        )
        .children(
            [
                (90., "Cost"),
                (60., "Share"),
                (76., "Tokens"),
                (76., "Cache hit"),
            ]
            .map(|(width, label)| {
                div().w(px(width)).flex_none().flex().justify_end().child(
                    Label::new(label)
                        .size(LabelSize::XSmall)
                        .color(Color::Muted),
                )
            }),
        );
    let rows =
        lines.iter().enumerate().map(|(index, line)| {
            let value = format::value(metric, &line.figures);
            let share = line_share(line, merged, metric);
            let unpriced = line.figures.cost_usd == 0. && line.figures.unpriced_tokens > 0;
            let bar = div()
                .mt_1()
                .h(px(2.))
                .rounded_sm()
                .w(px((value / peak.max(f64::MIN_POSITIVE)) as f32 * SHARE_BAR_WIDTH).max(px(4.)));
            let bar = if line.external {
                bar.bg(format::hatch(line.color))
            } else {
                bar.bg(line.color)
            };
            let opened = line.clone();
            h_flex()
                .id(("stats-row", index))
                .debug_selector(move || format!("stats-row-{index}"))
                .h(px(40.))
                .border_b_1()
                .border_color(colors.border.opacity(0.5))
                .cursor_pointer()
                .hover(|row| row.bg(colors.element_hover))
                .on_click(cx.listener(move |view, _, window, cx| {
                    view.open_details(opened.clone(), window, cx)
                }))
                .child(
                    div().w(px(26.)).flex_none().child(
                        Label::new((index + 1).to_string())
                            .size(LabelSize::XSmall)
                            .color(Color::Muted),
                    ),
                )
                .child(
                    v_flex()
                        .flex_1()
                        .min_w_0()
                        .child(
                            h_flex()
                                .gap_2()
                                .children(
                                    line.icon
                                        .clone()
                                        .map(|icon| icon.size(IconSize::Small).color(Color::Muted)),
                                )
                                .child(
                                    Label::new(line.name.clone())
                                        .size(LabelSize::Small)
                                        .truncate(),
                                )
                                .when(line.external, |name| name.child(format::external_tag(cx)))
                                .when(
                                    matches!(
                                        breakdown,
                                        StatsBreakdown::Agent | StatsBreakdown::Machine
                                    ),
                                    |name| {
                                        name.child(
                                            Label::new(format::sessions(line.figures.sessions))
                                                .size(LabelSize::XSmall)
                                                .color(Color::Placeholder),
                                        )
                                    },
                                ),
                        )
                        .when(value > 0., |name| name.child(bar)),
                )
                .child(if unpriced {
                    cell(90., "Unpriced".into(), Color::Warning)
                } else {
                    cell(
                        90.,
                        format::money(line.figures.cost_usd).into(),
                        Color::Default,
                    )
                })
                .child(cell(
                    60.,
                    if value > 0. {
                        format::percent(share).into()
                    } else {
                        "—".into()
                    },
                    Color::Muted,
                ))
                .child(cell(
                    76.,
                    format::tokens(line.figures.tokens.total()).into(),
                    Color::Muted,
                ))
                .child(cell(
                    76.,
                    line.figures
                        .cache_hit_rate()
                        .map_or("—".to_string(), format::percent)
                        .into(),
                    Color::Muted,
                ))
        });
    v_flex()
        .debug_selector(|| "stats-breakdown".into())
        .child(
            h_flex()
                .mb_2()
                .child(Label::new("Breakdown").weight(gpui::FontWeight::MEDIUM))
                .child(div().flex_1())
                .child(
                    div()
                        .debug_selector(|| "stats-breakdown-switch".into())
                        .child(switch),
                ),
        )
        .child(head)
        .children(rows)
        .children(empty.map(|empty| {
            div()
                .debug_selector(|| "stats-empty".into())
                .py_6()
                .flex()
                .justify_center()
                .child(Label::new(empty).color(Color::Muted))
        }))
        .into_any_element()
}
