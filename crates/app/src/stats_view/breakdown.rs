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
use crate::settings_page::{
    SETTINGS_CORNER_RADIUS, render_row_description, render_row_title, render_section_title,
};
use crate::theme_colors::soft_card_shadow;
use crate::usage_stats::{AccountKey, Figures, MergedStats, ModelKey, ProjectKey, Row};

/// A row of the breakdown, and what its dialog shows.
#[derive(Clone)]
pub(super) struct Line {
    /// Tells it from every other row of its breakdown: names repeat ("Removed account").
    pub key: String,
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

fn split<K: std::fmt::Debug>(rows: &[Row<K>], look: impl Fn(&Row<K>) -> Look) -> Vec<Line> {
    rows.iter()
        .filter(|row| !row.figures.agentz.is_empty() || row.figures.agentz.tokens.total() > 0)
        .map(|row| {
            let look = look(row);
            Line {
                key: format!("{:?}", row.key),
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

/// How much of its track a share's bar fills: the share itself, a fraction as `line_share`
/// gives it, with a sliver for one too small to see.
pub(super) fn share_bar_width(share: f64) -> f32 {
    (share.clamp(0., 1.) as f32).max(0.02)
}

/// A line's share of the whole, as a fraction.
pub(super) fn line_share(line: &Line, merged: &MergedStats, metric: StatsMetric) -> f64 {
    format::share(
        format::value(metric, &line.figures),
        format::value(metric, &merged.total.agentz),
    )
}

/// Where everything in the card starts (`design/usage-3` topic 4 A).
const CARD_INSET: Pixels = px(16.);
/// A row the height of the Limits tab's timeline lanes, a Settings row's size (topic 2 B).
const ROW_HEIGHT: Pixels = px(44.);

pub(super) fn render_breakdown(
    breakdown: StatsBreakdown,
    lines: &[Line],
    merged: &MergedStats,
    metric: StatsMetric,
    empty: Option<String>,
    // On a phone the name, Cost and Tokens fit; the dialog has the rest.
    is_phone: bool,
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
    let cell = |width: f32, text: SharedString, color: Color, bold: bool| {
        div().w(px(width)).flex_none().flex().justify_end().child(
            Label::new(text)
                .when(bold, |label| label.weight(FontWeight::SEMIBOLD))
                .color(color)
                .single_line(),
        )
    };
    // The columns' names, as Settings' descriptions, in its headings' weight.
    let column = |label: &'static str| {
        Label::new(label)
            .size(LabelSize::Small)
            .weight(FontWeight::SEMIBOLD)
            .color(Color::Muted)
    };
    // A phone's columns are as wide as their figures, for the names to have the rest.
    let (cost_width, tokens_width) = if is_phone { (76., 60.) } else { (98., 88.) };
    let head = h_flex()
        .h(px(38.))
        .px(CARD_INSET)
        .border_b_1()
        .border_color(colors.border)
        .when(!is_phone, |head| {
            head.child(div().w(px(32.)).flex_none().child(column("#")))
        })
        .child(div().flex_1().child(column(breakdown.label())))
        .when(!is_phone, |head| {
            head.child(div().w(px(176.)).flex_none().child(column("Share")))
        })
        .children(
            [
                (cost_width, "Cost"),
                (tokens_width, "Tokens"),
                (82., "Cache hit"),
            ]
            .into_iter()
            .take(if is_phone { 2 } else { 3 })
            .map(|(width, label)| {
                div()
                    .w(px(width))
                    .flex_none()
                    .flex()
                    .justify_end()
                    .child(column(label))
            }),
        );
    let rows = lines.iter().enumerate().map(|(index, line)| {
        let value = format::value(metric, &line.figures);
        let share = line_share(line, merged, metric);
        let bar_width = share_bar_width(share);
        let unpriced = line.figures.cost_usd == 0. && line.figures.unpriced_tokens > 0;
        let opened = line.clone();
        let hit_rate = line.figures.cache_hit_rate();
        h_flex()
            .id(("stats-row", index))
            .debug_selector(move || format!("stats-row-{index}"))
            .h(ROW_HEIGHT)
            .px(CARD_INSET)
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
            .when(!is_phone, |row| {
                row.child(
                    div().w(px(32.)).flex_none().child(
                        Label::new((index + 1).to_string())
                            .size(LabelSize::Small)
                            .color(Color::Muted),
                    ),
                )
            })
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
                            .debug_selector(move || format!("stats-row-{index}-name"))
                            .min_w_0()
                            .child(crate::privacy::blur_if_email(
                                format!("stats-row-{index}-{}", line.name),
                                &line.name,
                                render_row_title(line.name.clone()).truncate(),
                                cx,
                            )),
                    )
                    .when(
                        !is_phone
                            && matches!(
                                breakdown,
                                StatsBreakdown::Model
                                    | StatsBreakdown::Agent
                                    | StatsBreakdown::Machine
                            ),
                        |name| {
                            name.child(
                                div().flex_none().child(
                                    render_row_description(format::sessions(line.figures.sessions))
                                        .single_line(),
                                ),
                            )
                        },
                    ),
            )
            .when(!is_phone, |row| {
                row.child(
                    h_flex()
                        .w(px(176.))
                        .flex_none()
                        .pr_4()
                        .gap_2p5()
                        .child(
                            div()
                                .flex_1()
                                .h(px(6.))
                                .rounded_full()
                                // The meters' track, as the thread panel's.
                                .bg(colors.element_background)
                                .overflow_hidden()
                                .when(value > 0., |track| {
                                    track.child(
                                        div()
                                            .h_full()
                                            .w(relative(bar_width))
                                            .rounded_full()
                                            .bg(line.color),
                                    )
                                }),
                        )
                        .child(
                            div().w(px(38.)).flex_none().flex().justify_end().child(
                                Label::new(if value > 0. {
                                    format::percent(share)
                                } else {
                                    "—".to_string()
                                })
                                .size(LabelSize::Small)
                                .color(Color::Muted),
                            ),
                        ),
                )
            })
            .child(if unpriced {
                cell(cost_width, "Unpriced".into(), Color::Warning, true)
            } else {
                cell(
                    cost_width,
                    format::money(line.figures.cost_usd).into(),
                    Color::Default,
                    true,
                )
            })
            .child(
                cell(
                    tokens_width,
                    format::tokens(line.figures.tokens.total()).into(),
                    Color::Muted,
                    false,
                )
                .debug_selector(move || format!("stats-row-{index}-tokens")),
            )
            .when(!is_phone, |row| {
                row.child(cell(
                    82.,
                    hit_rate.map_or("—".to_string(), format::percent).into(),
                    if hit_rate.is_some() {
                        Color::Success
                    } else {
                        Color::Muted
                    },
                    hit_rate.is_some(),
                ))
            })
    });
    v_flex()
        .debug_selector(|| "stats-breakdown".into())
        .rounded(SETTINGS_CORNER_RADIUS)
        // As Settings' groups of rows.
        .bg(colors.panel_background)
        .border_1()
        .border_color(colors.border)
        .shadow(soft_card_shadow(cx))
        .overflow_hidden()
        .child(
            h_flex()
                .px(CARD_INSET)
                .py(px(10.))
                // The switch goes under the title where they don't fit side by side, and
                // scrolls where even it is too wide.
                .flex_wrap()
                .gap_2()
                .border_b_1()
                .border_color(colors.border)
                .child(render_section_title("Breakdown"))
                .child(div().flex_1())
                .child(
                    div()
                        .id("stats-breakdown-switch-scroll")
                        .debug_selector(|| "stats-breakdown-switch".into())
                        .min_w_0()
                        .max_w_full()
                        .overflow_x_scroll()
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
