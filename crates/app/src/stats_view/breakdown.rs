//! The Breakdown table (`design/usage-stats` topics 6 A, 9 B; t3code's breakdown, ccusage's
//! columns): its switch, t3code's Model and Day with agentZ's Agent, Account, Machine and
//! Project, and a row for each with its share bar, Cost, Share, Tokens and Cache hit. With
//! work outside agentZ included, each agent's is an Account row of its own, "Outside agentZ",
//! after the accounts. A row opens the details dialog (topic 10 A).

use std::collections::BTreeSet;

use agentz_protocol::agents::AgentId;
use gpui::{AnyElement, Context, FontWeight, Hsla, relative};
use ui::{ToggleButtonGroup, ToggleButtonGroupStyle, ToggleButtonSimple, prelude::*};

use super::StatsView;
use super::filters::{StatsBreakdown, StatsMetric};
use super::format::{self, Names};
use crate::machines::MachineId;
use crate::theme_colors::{soft_card_bg, soft_card_shadow};
use crate::usage_stats::{AccountKey, Figures, MergedStats, ModelKey, ProjectKey, Row};

/// A row of the breakdown, and what its dialog shows.
#[derive(Clone)]
pub(super) struct Line {
    pub name: SharedString,
    pub icon: Option<Icon>,
    /// What it is, beside its share in its dialog: a model's or account's agent, "Machine".
    pub kind: SharedString,
    pub figures: Figures,
    pub color: Hsla,
    /// A model's key, for Set price.
    pub model: Option<ModelKey>,
    pub machines: BTreeSet<MachineId>,
}

/// What a row is, before its figures.
struct Look {
    name: SharedString,
    icon: Option<Icon>,
    kind: SharedString,
    color: Hsla,
    model: Option<ModelKey>,
}

/// Every row of `breakdown`, in the merge's order.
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
            AccountKey::External(agent) => of_agent(agent, Some("Outside agentZ".into())),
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
    rows.iter()
        .filter(|row| !row.figures.agentz.is_empty() || row.figures.agentz.tokens.total() > 0)
        .map(|row| {
            let look = look(row);
            Line {
                name: look.name,
                icon: look.icon,
                kind: look.kind,
                figures: row.figures.agentz.clone(),
                color: look.color,
                model: look.model,
                machines: row.machines.clone(),
            }
        })
        .collect()
}

/// A line's share of the whole.
pub(super) fn line_share(line: &Line, merged: &MergedStats, metric: StatsMetric) -> f64 {
    format::share(
        format::value(metric, &line.figures),
        format::value(metric, &merged.total.agentz),
    )
}

pub(super) fn render_breakdown(
    breakdown: StatsBreakdown,
    lines: &[Line],
    merged: &MergedStats,
    metric: StatsMetric,
    empty: Option<String>,
    cx: &mut Context<StatsView>,
) -> AnyElement {
    let colors = cx.theme().colors().clone();
    let status = cx.theme().status().clone();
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
    let cell = |width: f32, text: SharedString, color: Hsla, bold: bool| {
        div().w(px(width)).flex_none().flex().justify_end().child(
            div()
                .text_size(px(14.))
                .font_weight(if bold {
                    FontWeight::BOLD
                } else {
                    FontWeight::NORMAL
                })
                .text_color(color)
                .child(text),
        )
    };
    let head = h_flex()
        .h(px(38.))
        .px(px(20.))
        .border_b_1()
        .border_color(colors.border)
        .child(
            div()
                .w(px(32.))
                .flex_none()
                .text_size(px(12.5))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(colors.text_placeholder)
                .child("#"),
        )
        .child(
            div()
                .flex_1()
                .text_size(px(12.5))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(colors.text_placeholder)
                .child(breakdown.label()),
        )
        .child(
            div()
                .w(px(176.))
                .flex_none()
                .text_size(px(12.5))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(colors.text_placeholder)
                .child("Share"),
        )
        .children(
            [(98., "Cost"), (88., "Tokens"), (82., "Cache hit")].map(|(width, label)| {
                div().w(px(width)).flex_none().flex().justify_end().child(
                    div()
                        .text_size(px(12.5))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(colors.text_placeholder)
                        .child(label),
                )
            }),
        );
    let rows = lines.iter().enumerate().map(|(index, line)| {
        let value = format::value(metric, &line.figures);
        let share = line_share(line, merged, metric);
        let share_frac = (share / 100.).clamp(0., 1.) as f32;
        let unpriced = line.figures.cost_usd == 0. && line.figures.unpriced_tokens > 0;
        let opened = line.clone();
        let hit_rate = line.figures.cache_hit_rate();
        h_flex()
            .id(("stats-row", index))
            .debug_selector(move || format!("stats-row-{index}"))
            .h(px(52.))
            .px(px(20.))
            .when(index > 0, |row| {
                row.border_t_1().border_color(colors.border)
            })
            .cursor_pointer()
            .hover(|row| row.bg(colors.ghost_element_hover))
            .on_click(
                cx.listener(move |view, _, window, cx| {
                    view.open_details(opened.clone(), window, cx)
                }),
            )
            .child(
                div()
                    .w(px(32.))
                    .flex_none()
                    .text_size(px(13.))
                    .text_color(colors.text_placeholder)
                    .child((index + 1).to_string()),
            )
            .child(
                h_flex()
                    .flex_1()
                    .min_w_0()
                    .pr_3()
                    .gap_2p5()
                    .children(
                        line.icon
                            .clone()
                            .map(|icon| icon.size(IconSize::Small).color(Color::Muted)),
                    )
                    .child(
                        div()
                            .min_w_0()
                            .text_size(px(14.5))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(colors.text)
                            .overflow_hidden()
                            .text_ellipsis()
                            .whitespace_nowrap()
                            .child(line.name.clone()),
                    )
                    .when(
                        matches!(
                            breakdown,
                            StatsBreakdown::Model | StatsBreakdown::Agent | StatsBreakdown::Machine
                        ),
                        |name| {
                            name.child(
                                div()
                                    .flex_none()
                                    .text_size(px(12.5))
                                    .text_color(colors.text_placeholder)
                                    .child(format::sessions(line.figures.sessions)),
                            )
                        },
                    ),
            )
            .child(
                h_flex()
                    .w(px(176.))
                    .flex_none()
                    .pr_4()
                    .gap_2p5()
                    .child(
                        div()
                            .flex_1()
                            .h(px(9.))
                            .rounded_full()
                            .bg(colors.text.opacity(0.09))
                            .overflow_hidden()
                            .when(value > 0., |track| {
                                track.child(
                                    div()
                                        .h_full()
                                        .w(relative(share_frac.max(0.02)))
                                        .rounded_full()
                                        .bg(line.color),
                                )
                            }),
                    )
                    .child(
                        div()
                            .w(px(38.))
                            .flex_none()
                            .flex()
                            .justify_end()
                            .text_size(px(13.))
                            .text_color(colors.text_muted)
                            .child(if value > 0. {
                                format::percent(share)
                            } else {
                                "—".to_string()
                            }),
                    ),
            )
            .child(if unpriced {
                cell(98., "Unpriced".into(), status.warning, true)
            } else {
                cell(
                    98.,
                    format::money(line.figures.cost_usd).into(),
                    colors.text,
                    true,
                )
            })
            .child(cell(
                88.,
                format::tokens(line.figures.tokens.total()).into(),
                colors.text_muted,
                false,
            ))
            .child(cell(
                82.,
                hit_rate.map_or("—".to_string(), format::percent).into(),
                if hit_rate.is_some() {
                    status.success
                } else {
                    colors.text_placeholder
                },
                hit_rate.is_some(),
            ))
    });
    v_flex()
        .debug_selector(|| "stats-breakdown".into())
        .rounded(px(14.))
        .bg(soft_card_bg(cx))
        .border_1()
        .border_color(colors.border)
        .shadow(soft_card_shadow(cx))
        .overflow_hidden()
        .child(
            h_flex()
                .px(px(20.))
                .py(px(16.))
                .border_b_1()
                .border_color(colors.border)
                .child(
                    div()
                        .text_size(px(16.))
                        .font_weight(FontWeight::BOLD)
                        .text_color(colors.text)
                        .child("Breakdown"),
                )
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
