//! External usage's switches (topic 11 A, t3code's Usage access switch): after the agents in
//! "All agents ⌄", under a line, a switch per agent with the folder it reads ("~/.claude · on
//! every machine"). The choice is the app's (`AppSettings::external_usage`), for every
//! machine; a machine reads an agent's own home only while it's on.

use std::collections::BTreeSet;
use std::rc::Rc;

use agentz_protocol::agents::AgentId;
use gpui::{App, Entity};
use ui::{ContextMenu, Switch, ToggleState, prelude::*};

use super::StatsView;
use crate::app_settings::AppSettingsStore;
use crate::sheet_header::MenuRows;
use crate::usage_stats::UsageStatsStore;

/// An agent whose own home some machine can read.
struct ExternalSwitch {
    agent: AgentId,
    name: SharedString,
    icon: Icon,
    folder: SharedString,
}

/// The agent menu's External switches, for every installed agent whose own home a machine
/// said it can read, in the menu's order.
fn external_switches(store: &UsageStatsStore, cx: &App) -> Vec<ExternalSwitch> {
    StatsView::agent_items(cx)
        .into_iter()
        .filter_map(|item| {
            let mut folders: Vec<&str> = Vec::new();
            for answer in store
                .machines()
                .iter()
                .filter_map(|stats| stats.answer.as_ref())
            {
                if let Some(folder) = answer.external_homes.get(&item.item)
                    && !folders.contains(&folder.as_str())
                {
                    folders.push(folder);
                }
            }
            if folders.is_empty() {
                return None;
            }
            Some(ExternalSwitch {
                folder: format!("{} · on every machine", folders.join(", ")).into(),
                agent: item.item,
                name: item.name,
                icon: item.icon.unwrap_or_else(|| Icon::new(IconName::Sparkle)),
            })
        })
        .collect()
}

fn external_usage(cx: &App) -> BTreeSet<AgentId> {
    AppSettingsStore::global(cx)
        .read(cx)
        .settings()
        .external_usage
        .clone()
}

pub(super) fn set_external_usage(agent: &AgentId, on: bool, cx: &mut App) {
    let agent = agent.clone();
    AppSettingsStore::global(cx).update(cx, |store, cx| {
        store.update(
            |settings| {
                if on {
                    settings.external_usage.insert(agent);
                } else {
                    settings.external_usage.remove(&agent);
                }
            },
            cx,
        )
    });
}

/// The rows the agent menu adds: a line, a heading and each switch, read anew as the menu is
/// rebuilt after each change.
pub(super) fn external_rows(store: Entity<UsageStatsStore>) -> MenuRows {
    Rc::new(move |mut menu: ContextMenu, cx: &mut App| {
        let switches = external_switches(store.read(cx), cx);
        if switches.is_empty() {
            return menu;
        }
        let on = external_usage(cx);
        menu = menu
            .separator()
            .header("External usage · their own logins, read for numbers only");
        for (index, switch) in switches.into_iter().enumerate() {
            let shown = on.contains(&switch.agent);
            let selector = format!("stats-external-{index}");
            let ExternalSwitch {
                agent,
                name,
                icon,
                folder,
            } = switch;
            menu = menu.custom_entry(
                move |_, _| {
                    h_flex()
                        .debug_selector({
                            let selector = selector.clone();
                            move || selector
                        })
                        .w_full()
                        .min_w(px(300.))
                        .gap_2()
                        .child(icon.clone().size(IconSize::Small).color(Color::Muted))
                        .child(
                            v_flex()
                                .flex_1()
                                .min_w_0()
                                .child(Label::new(name.clone()))
                                .child(
                                    Label::new(folder.clone())
                                        .size(LabelSize::XSmall)
                                        .color(Color::Placeholder)
                                        .truncate(),
                                ),
                        )
                        .child(Switch::new(
                            SharedString::from(format!("{selector}-switch")),
                            ToggleState::from(shown),
                        ))
                        .into_any_element()
                },
                move |_, cx| set_external_usage(&agent, !shown, cx),
            );
        }
        menu
    })
}
