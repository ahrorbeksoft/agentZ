//! The account's default fusion pairing on an agent's Defaults tab (design/devin-fusion,
//! 3 C): Lead and Sidekick dropdowns joined by a muted +, saved as `default_fusion` — a real
//! pair value — independent of the regular default model. Both show placeholders until
//! picked: the account's choice is only what it explicitly set.

use agent_client_protocol::v1::schema as acp;
use agentz_protocol::agents::{AgentId, AgentSettings, select_choices_of};
use agentz_protocol::models::devin::{DevinModel, Fusion, parse};
use gpui::{AnyElement, Context, Window};
use ui::{ContextMenu, DropdownMenu, IconPosition, prelude::*};

use crate::server_client::ServerClient;
use crate::settings_page::SettingsPage;
use crate::settings_page::agent_panel::AccountView;
use crate::settings_page::rows::{SettingsSelect as _, render_row};

/// "2 days ago" for a remembered sidekick's last use.
fn last_used(age: std::time::Duration) -> String {
    let seconds = age.as_secs();
    let (count, unit) = if seconds < 60 {
        return "just now".to_string();
    } else if seconds < 3_600 {
        (seconds / 60, "minute")
    } else if seconds < 86_400 {
        (seconds / 3_600, "hour")
    } else if seconds < 7 * 86_400 {
        (seconds / 86_400, "day")
    } else {
        (seconds / (7 * 86_400), "week")
    };
    format!("{count} {unit}{} ago", if count == 1 { "" } else { "s" })
}

impl SettingsPage {
    /// The "Fusion pairing" row, `None` when the model option offers no pairings.
    pub(super) fn render_fusion_row(
        &self,
        view: AccountView,
        agent_id: &AgentId,
        agent: &AgentSettings,
        model_option: &acp::SessionConfigOption,
        client: &gpui::Entity<ServerClient>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let acp::SessionConfigKind::Select(select) = &model_option.kind else {
            return None;
        };
        let fusion = Fusion::from_choices(&select_choices_of(select))?;
        let current = agent
            .default_fusion
            .as_deref()
            .and_then(|value| match parse(value) {
                DevinModel::Fusion { lead, sidekick, .. } => {
                    Some((lead.to_string(), sidekick.to_string()))
                }
                DevinModel::Plain { .. } => None,
            });

        // Lead's menu: each lead once. Picking one keeps the current sidekick when the pair
        // exists, else the lead's first sidekick in the agent's order.
        let lead_label: SharedString = current
            .as_ref()
            .and_then(|(lead, _)| {
                fusion
                    .leads
                    .iter()
                    .find(|model| model.id == *lead)
                    .map(|model| model.name.clone().into())
            })
            .unwrap_or_else(|| "Lead".into());
        let lead_menu = {
            let client = client.clone();
            let agent_id = agent_id.clone();
            let fusion = fusion.clone();
            let current = current.clone();
            ContextMenu::build(window, cx, move |mut menu, _, _| {
                for lead in &fusion.leads {
                    let is_current = current
                        .as_ref()
                        .is_some_and(|(current_lead, _)| *current_lead == lead.id);
                    let value = {
                        let kept = current
                            .as_ref()
                            .and_then(|(_, sidekick)| fusion.value(&lead.id, sidekick));
                        kept.or_else(|| {
                            fusion
                                .sidekicks_for(&lead.id)
                                .next()
                                .and_then(|sidekick| fusion.value(&lead.id, &sidekick.id))
                        })
                        .map(str::to_string)
                    };
                    let client = client.clone();
                    let agent_id = agent_id.clone();
                    menu = menu.toggleable_entry(
                        lead.name.clone(),
                        is_current,
                        IconPosition::End,
                        None,
                        move |_, cx| {
                            let Some(value) = value.clone() else { return };
                            client.update(cx, |client, cx| {
                                view.update_settings(
                                    client,
                                    &agent_id,
                                    |agent| agent.default_fusion = Some(value),
                                    cx,
                                )
                            });
                        },
                    );
                }
                menu
            })
        };

        // Sidekick's menu: every sidekick the agent offers, dimmed off where the current
        // lead can't pair with it; with no lead set, a pick uses the first lead that can.
        let sidekick_label: SharedString = current
            .as_ref()
            .and_then(|(_, sidekick)| {
                fusion
                    .sidekicks
                    .iter()
                    .find(|model| model.id == *sidekick)
                    .map(|model| model.name.clone().into())
            })
            .unwrap_or_else(|| "Sidekick".into());
        let sidekick_menu = {
            let client = client.clone();
            let agent_id = agent_id.clone();
            ContextMenu::build(window, cx, move |mut menu, _, _| {
                for sidekick in &fusion.sidekicks {
                    let is_current = current
                        .as_ref()
                        .is_some_and(|(_, current_sidekick)| *current_sidekick == sidekick.id);
                    let lead = current
                        .as_ref()
                        .and_then(|(lead, _)| {
                            fusion.value(lead, &sidekick.id).map(|_| lead.clone())
                        })
                        .or_else(|| {
                            fusion
                                .leads
                                .iter()
                                .find(|lead| fusion.value(&lead.id, &sidekick.id).is_some())
                                .map(|lead| lead.id.clone())
                        });
                    let value =
                        lead.and_then(|lead| fusion.value(&lead, &sidekick.id).map(str::to_string));
                    let disabled = current
                        .as_ref()
                        .is_some_and(|(lead, _)| fusion.value(lead, &sidekick.id).is_none());
                    let client = client.clone();
                    let agent_id = agent_id.clone();
                    menu = menu.toggleable_entry_disabled_when(
                        sidekick.name.clone(),
                        is_current,
                        disabled,
                        IconPosition::End,
                        None,
                        move |_, cx| {
                            let Some(value) = value.clone() else { return };
                            client.update(cx, |client, cx| {
                                view.update_settings(
                                    client,
                                    &agent_id,
                                    |agent| agent.default_fusion = Some(value),
                                    cx,
                                )
                            });
                        },
                    );
                }
                menu
            })
        };

        Some(render_row(
            "Fusion pairing",
            "A lead you've used keeps its last sidekick; this pairing is the start.",
            h_flex()
                .gap_1p5()
                .items_center()
                .child(
                    div().debug_selector(|| "fusion-default-lead".into()).child(
                        DropdownMenu::new("fusion-default-lead-menu", lead_label, lead_menu)
                            .settings_select(),
                    ),
                )
                .child(Label::new("+").color(Color::Muted))
                .child(
                    div()
                        .debug_selector(|| "fusion-default-sidekick".into())
                        .child(
                            DropdownMenu::new(
                                "fusion-default-sidekick-menu",
                                sidekick_label,
                                sidekick_menu,
                            )
                            .settings_select(),
                        ),
                )
                .into_any_element(),
            cx,
        ))
    }

    /// The account's remembered sidekicks (3 C): one line each — the lead, its muted
    /// "+ sidekick", "Last used …", and a blue Forget that drops the memory on the account
    /// itself, sharing defaults or not.
    pub(super) fn remembered_sidekick_rows(
        &self,
        view: AccountView,
        agent_id: &AgentId,
        agent: &AgentSettings,
        client: &gpui::Entity<ServerClient>,
    ) -> Vec<AnyElement> {
        if agent.fusion_sidekicks.is_empty() {
            return Vec::new();
        }
        let fusion = crate::model_picker::model_and_effort(&agent.known_config_options)
            .0
            .and_then(|option| match &option.kind {
                acp::SessionConfigKind::Select(select) => {
                    Fusion::from_choices(&select_choices_of(select))
                }
                _ => None,
            });
        let fusion = fusion.as_ref();
        let now = crate::clock::now();
        let mut rows = vec![
            div()
                .debug_selector(|| "remembered-sidekicks".into())
                .px_4()
                .pt(px(10.))
                .pb_1()
                .child(
                    Label::new("Remembered sidekicks")
                        .size(LabelSize::XSmall)
                        .color(Color::Placeholder),
                )
                .into_any_element(),
        ];
        for (lead, remembered) in &agent.fusion_sidekicks {
            let lead_name = fusion
                .and_then(|fusion| fusion.leads.iter().find(|model| model.id == *lead))
                .map(|model| model.name.clone())
                .unwrap_or_else(|| lead.clone());
            let sidekick_name = fusion
                .and_then(|fusion| {
                    fusion
                        .sidekicks
                        .iter()
                        .find(|model| model.id == remembered.sidekick)
                })
                .map(|model| model.name.clone())
                .unwrap_or_else(|| remembered.sidekick.clone());
            let age = now.duration_since(remembered.used_at).unwrap_or_default();
            let (row_id, button_id) = (lead.clone(), lead.clone());
            let client = client.clone();
            let agent_id = agent_id.clone();
            let selector = format!("forget-sidekick-{lead}");
            rows.push(
                h_flex()
                    .debug_selector(move || format!("remembered-sidekick-{row_id}"))
                    .h(px(38.))
                    .px_4()
                    .gap_1p5()
                    .items_center()
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .child(Label::new(lead_name).truncate())
                            .child(
                                Label::new(format!("Last used {}", last_used(age)))
                                    .size(LabelSize::Small)
                                    .color(Color::Muted)
                                    .truncate(),
                            ),
                    )
                    .child(
                        Label::new(format!("+ {sidekick_name}"))
                            .size(LabelSize::Small)
                            .color(Color::Muted),
                    )
                    .child(
                        div().debug_selector(move || selector).child(
                            Button::new(
                                SharedString::from(format!("forget-sidekick-{button_id}")),
                                "Forget",
                            )
                            .style(ButtonStyle::Subtle)
                            .label_size(LabelSize::Small)
                            .color(Color::Accent)
                            .on_click({
                                let lead = lead.clone();
                                move |_, _, cx| {
                                    let lead = lead.clone();
                                    client.update(cx, |client, cx| {
                                        view.update_settings(
                                            client,
                                            &agent_id,
                                            |agent| {
                                                agent.fusion_sidekicks.remove(&lead);
                                            },
                                            cx,
                                        )
                                    });
                                }
                            }),
                        ),
                    )
                    .into_any_element(),
            );
        }
        rows
    }
}
