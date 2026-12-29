//! Devin's model grammar in the picker (design/devin-fusion): `fusion-` pairings fold into
//! one row per lead — its sidekick a muted suffix, every offered sidekick in a flyout —
//! plain models group by maker in the agent's order, and whatever follows the last pairing
//! lists under "Older models". A choice's `_meta` image flag rides its row.

use std::collections::HashMap;

use agent_client_protocol::v1::schema as acp;
use agentz_protocol::agents::{AgentId, AgentSettings, choices};
use agentz_protocol::models::devin::{DevinModel, Fusion, pairing_names, parse};
use agentz_protocol::models::{ModelGrammar, ModelPreferences};
use gpui::{App, SharedString};

use crate::server_client::ServerClient;

use super::PickerModel;

/// How the account's model values read: Devin's folds `fusion-` pairings into leads and
/// sidekicks; every other agent's list stays plain.
pub(crate) fn model_grammar(client: &ServerClient, agent_id: &AgentId, cx: &App) -> ModelGrammar {
    client
        .registry()
        .read(cx)
        .agent(agent_id)
        .and_then(|agent| agent.accounts.as_ref())
        .map(|support| support.model_grammar)
        .unwrap_or_default()
}

/// A choice's `cognition.ai/supportsImages` flag, when the agent set one.
pub(crate) fn takes_images(meta: Option<&acp::Meta>) -> Option<bool> {
    meta?.get("cognition.ai/supportsImages")?.as_bool()
}

/// A plain model's section head by family name: Adaptive counts as SWE, and GLM (and
/// anything else) lands in Other, as the round called it.
fn maker_group(name: &str) -> &'static str {
    match name.split([' ', '-']).next().unwrap_or_default() {
        "SWE" | "Adaptive" => "SWE",
        "Claude" => "Claude",
        "GPT" => "GPT",
        "Gemini" => "Gemini",
        _ => "Other",
    }
}

/// What the right column's Sidekick flyout shows: the current pairing's sidekick, and every
/// sidekick the agent offers, each with its pair value when the current lead pairs with it
/// (`None` dims the row).
#[derive(Clone)]
pub(crate) struct SidekickSetting {
    pub current_name: SharedString,
    pub choices: Vec<(SharedString, Option<acp::SessionConfigValueId>)>,
}

/// The fold's output for one target.
#[derive(Default)]
pub(crate) struct DevinFold {
    /// The models tab's rows: maker sections, then fusion leads, then Older models.
    pub models: Vec<PickerModel>,
    /// The original pair values a favorite can name, displayed "Lead + Sidekick".
    pub favorite_models: Vec<PickerModel>,
    /// The current model's full name — a pairing's is "Lead + Sidekick".
    pub current_model_name: Option<SharedString>,
    /// The current pairing's sidekick flyout, when the current model is paired.
    pub sidekick: Option<SidekickSetting>,
    /// Every pair value each lead family makes in the catalog — what a lead's row stands
    /// for where one row covers them all (Settings' Models tab).
    pub members: HashMap<String, Vec<String>>,
}

/// Folds a Devin model select's raw choices into the picker's sections. `current` is the
/// value the fold keeps a row for even when hidden (the session's model, or the default a
/// menu sets), `config_id` the model setting's id, `settings` the account's remembered
/// sidekicks and pairing default.
pub(crate) fn fold(
    options: &acp::SessionConfigSelectOptions,
    preferences: &ModelPreferences,
    current: Option<&acp::SessionConfigValueId>,
    config_id: Option<&acp::SessionConfigId>,
    settings: Option<&AgentSettings>,
) -> DevinFold {
    let raw: Vec<&acp::SessionConfigSelectOption> =
        choices(options).map(|(_, choice)| choice).collect();
    let fusion = Fusion::from_choices(
        &raw.iter()
            .map(|choice| (choice.value.0.to_string(), choice.name.clone()))
            .collect::<Vec<(String, String)>>(),
    );
    // The pairings the user can still see: lead rows resolve inside it while favorites,
    // the sidekick flyout and `members` keep everything the agent offers.
    let mut visible = fusion.clone();
    if let Some(visible) = visible.as_mut() {
        visible.retain_values(|value| preferences.is_shown(value));
    }
    let mut fold = DevinFold::default();
    let shown = |value: &acp::SessionConfigValueId| preferences.is_shown(&value.0);
    let current_lead = current.and_then(|value| match parse(&value.0) {
        DevinModel::Fusion { lead, .. } => Some(lead.to_string()),
        _ => None,
    });
    // Everything after the last pairing is "Older models" (2 C).
    let older_from = raw
        .iter()
        .rposition(|choice| matches!(parse(&choice.value.0), DevinModel::Fusion { .. }))
        .map(|last| last + 1)
        .unwrap_or(usize::MAX);

    // Section ranks come first, in the agent's raw order — before visibility, so hiding
    // most of a catalog can't reorder it — the pairings' rank where the first one sits.
    let mut group_ranks: HashMap<SharedString, usize> = HashMap::new();
    for (index, choice) in raw.iter().enumerate() {
        let (value, name) = (&choice.value, &choice.name);
        match parse(&value.0) {
            DevinModel::Fusion { lead, .. } => {
                let rank = group_ranks.len();
                group_ranks.entry("Fusion".into()).or_insert(rank);
                fold.members
                    .entry(lead.to_string())
                    .or_default()
                    .push(value.0.to_string());
                // Pair values stay available for favorites with their full names.
                let is_hidden = !shown(value);
                if !is_hidden || current == Some(value) {
                    let (lead_name, sidekick_name) =
                        pairing_names(name).unwrap_or_else(|| (name.to_string(), String::new()));
                    fold.favorite_models.push(PickerModel {
                        group: None,
                        value: value.clone(),
                        name: if sidekick_name.is_empty() {
                            lead_name
                        } else {
                            format!("{lead_name} + {sidekick_name}")
                        }
                        .into(),
                        suffix: None,
                        takes_images: takes_images(choice.meta.as_ref()),
                        is_hidden,
                    });
                }
            }
            DevinModel::Plain { .. } => {
                let group: SharedString = if index >= older_from {
                    "Older models".into()
                } else {
                    maker_group(name).into()
                };
                let rank = group_ranks.len();
                group_ranks.entry(group.clone()).or_insert(rank);
                let is_hidden = !shown(value);
                if !is_hidden || current == Some(value) {
                    fold.models.push(PickerModel {
                        group: Some(group),
                        value: value.clone(),
                        name: agentz_protocol::models::devin::display_name(&value.0, name).into(),
                        suffix: None,
                        takes_images: takes_images(choice.meta.as_ref()),
                        is_hidden,
                    });
                }
            }
        }
    }

    // One row per lead — every lead in the agent's order — resolving only inside the
    // pairings still visible: the current pairing's value when it leads it (hidden or
    // not), else the remembered sidekick's pair, the default pairing's, or its first
    // visible pairing. A lead with no visible pair lists no row; the current pairing's
    // stays, tagged Hidden.
    let default_fusion = settings.and_then(|settings| {
        settings.default_fusion.as_deref().or_else(|| {
            config_id
                .and_then(|config_id| settings.default_config_options.get(config_id.0.as_ref()))
                .and_then(|value| value.as_value_id())
                .map(|value| value.0.as_ref())
                .filter(|value| matches!(parse(value), DevinModel::Fusion { .. }))
        })
    });
    if let Some(visible) = &visible {
        for lead in &visible.leads {
            let is_current = current_lead.as_deref() == Some(lead.id.as_str());
            let value = if is_current {
                current.cloned()
            } else {
                let remembered = settings.and_then(|settings| {
                    settings
                        .fusion_sidekicks
                        .get(&lead.id)
                        .map(|remembered| remembered.sidekick.as_str())
                });
                visible
                    .preferred_value(&lead.id, remembered, default_fusion)
                    .map(acp::SessionConfigValueId::new)
            };
            let Some(value) = value else { continue };
            // The sidekick the row's value pairs with, for its "+ sidekick" suffix.
            let suffix = match parse(&value.0) {
                DevinModel::Fusion { sidekick, .. } => fusion
                    .as_ref()
                    .and_then(|fusion| fusion.sidekicks.iter().find(|model| model.id == sidekick))
                    .map(|model| format!("+ {}", model.name).into()),
                _ => None,
            };
            let takes_images = raw
                .iter()
                .find(|choice| choice.value == value)
                .and_then(|choice| takes_images(choice.meta.as_ref()));
            fold.models.push(PickerModel {
                group: Some("Fusion".into()),
                // A lead shows or hides as a whole: with any pairing visible it's shown,
                // whichever sidekick it runs with now — a hidden pairing picked from the
                // Sidekick flyout doesn't hide its lead.
                is_hidden: visible.sidekicks_for(&lead.id).next().is_none(),
                value,
                name: lead.name.clone().into(),
                suffix,
                takes_images,
            });
        }
    }

    // The user's order within a section, the sections by the agent's first appearance. A
    // fusion lead keeps the best rank of any of its pairings so changing its sidekick
    // never jumps it in the list.
    let order_rank: HashMap<&str, usize> = preferences
        .order
        .iter()
        .enumerate()
        .map(|(index, model)| (model.as_str(), index))
        .collect();
    let members = &fold.members;
    fold.models.sort_by_key(|model| {
        let section = model
            .group
            .as_ref()
            .and_then(|group| group_ranks.get(group).copied())
            .unwrap_or_default();
        let rank = match parse(&model.value.0) {
            DevinModel::Fusion { lead, .. } => members
                .get(lead)
                .into_iter()
                .flatten()
                .filter_map(|member| order_rank.get(member.as_str()).copied())
                .min()
                .unwrap_or(usize::MAX),
            DevinModel::Plain { .. } => order_rank
                .get(model.value.0.as_ref())
                .copied()
                .unwrap_or(usize::MAX),
        };
        (section, rank)
    });

    // The current model's header name is its row's ("Claude Opus 5.5 + SWE-2 High"), and a
    // pairing's sidekick gets its flyout of every sidekick the agent offers.
    if let Some(current) = current {
        fold.current_model_name = Some(
            fold.models
                .iter()
                .find(|model| model.value == *current)
                .map(PickerModel::full_name)
                .unwrap_or_else(|| current.0.to_string().into()),
        );
        if let DevinModel::Fusion { lead, sidekick, .. } = parse(&current.0)
            && let Some(fusion) = &fusion
        {
            fold.sidekick = Some(SidekickSetting {
                current_name: fusion
                    .sidekicks
                    .iter()
                    .find(|model| model.id == sidekick)
                    .map(|model| model.name.clone().into())
                    .unwrap_or_else(|| sidekick.into()),
                choices: fusion
                    .sidekicks
                    .iter()
                    .map(|model| {
                        (
                            model.name.clone().into(),
                            fusion
                                .value(lead, &model.id)
                                .map(acp::SessionConfigValueId::new),
                        )
                    })
                    .collect(),
            });
        }
    }
    fold
}
