//! Devin's fusion support in the agent-control tools (`design/devin-fusion`, plan §§3 and
//! 5): how `orchestrator_capabilities` lists a Devin-grammar agent's models with its `fusion`
//! section (decisions 4 B and 5 B), and how a launch or delegated task resolves `model`,
//! `sidekick` and an `effort` meant for the model the session switches to.

use agent_client_protocol::v1::schema as acp;
use agentz_protocol::agents::{AgentSettings, select_choices};
use agentz_protocol::models::devin::{self, DevinModel, Fusion};
use agentz_protocol::models::{ModelGrammar, ModelPreferences};
use serde_json::{Value, json};

use super::{Failure, failure, model_choices};

/// What a fusion pairing is, as `orchestrator_capabilities` says it (decision 5 B).
const FUSION_ABOUT: &str = "Fusion: the lead plans, reviews and answers; the sidekick, which costs a fraction of the \
     lead, reads, edits and runs.";

/// What an agent (or one account of it) offers a launch: its models, efforts and modes, and
/// for Devin's grammar the `fusion` section (decision 4 B). An account offering the same as
/// the agent's entry gets `sameAsAgent` in place of it.
pub(super) fn advertised(
    settings: &AgentSettings,
    preferences: &ModelPreferences,
    grammar: ModelGrammar,
) -> Value {
    let mut advertised = json!({
        "models": super::advertised_models(settings, preferences, grammar),
        "efforts": super::advertised_efforts(settings),
        "modes": super::advertised_modes(settings),
    });
    // An effort for another model than the current one is checked against the model's own
    // list.
    if efforts_depend_on_model(settings) {
        advertised["effortsDependOnModel"] = json!(true);
    }
    if grammar == ModelGrammar::Devin
        && let Some(fusion) = fusion_offered(settings, preferences)
    {
        advertised["fusion"] = fusion;
    }
    advertised
}

/// A Devin agent's `fusion` section (decision 4 B): the shown leads and sidekicks, the pairs
/// left out (`unpaired`, as lead/sidekick id pairs), and the default pairing — a set
/// `default_fusion`, else a default model that's a pairing — while the pairs still offer it.
fn fusion_offered(settings: &AgentSettings, preferences: &ModelPreferences) -> Option<Value> {
    let (config_id, choices, _) = model_choices(&settings.known_config_options)?;
    let shown: Vec<(String, String)> = choices
        .into_iter()
        .filter(|(id, _)| preferences.is_shown(id))
        .collect();
    let fusion = Fusion::from_choices(&shown)?;
    let unpaired: Vec<Value> = fusion
        .leads
        .iter()
        .flat_map(|lead| {
            fusion
                .sidekicks
                .iter()
                .map(move |sidekick| (lead, sidekick))
        })
        .filter(|(lead, sidekick)| {
            fusion
                .value(lead.id.as_str(), sidekick.id.as_str())
                .is_none()
        })
        .map(|(lead, sidekick)| json!([lead.id, sidekick.id]))
        .collect();
    let default = default_pairing(settings, &config_id).and_then(|value| {
        let DevinModel::Fusion { lead, sidekick, .. } = devin::parse(value) else {
            return None;
        };
        fusion
            .value(lead, sidekick)
            .map(|_| json!({"lead": lead, "sidekick": sidekick}))
    });
    Some(json!({
        "about": FUSION_ABOUT,
        "leads": fusion.leads,
        "sidekicks": fusion.sidekicks,
        "unpaired": unpaired,
        "default": default,
    }))
}

/// Whether the models the account has seen offer different efforts, so `efforts` — the
/// current model's — isn't every model's.
fn efforts_depend_on_model(settings: &AgentSettings) -> bool {
    let mut efforts = settings.model_efforts.values();
    let Some(first) = efforts.next() else {
        return false;
    };
    efforts.any(|other| other != first)
}

/// The default fusion pairing's value: the set `default_fusion`, else the default model when
/// it's a pairing itself.
fn default_pairing<'a>(
    settings: &'a AgentSettings,
    model_config: &acp::SessionConfigId,
) -> Option<&'a str> {
    settings.default_fusion.as_deref().or_else(|| {
        settings
            .default_config_options
            .get(model_config.0.as_ref())
            .and_then(|value| match value {
                acp::SessionConfigOptionValue::ValueId { value } => Some(value.0.as_ref()),
                _ => None,
            })
            .filter(|value| matches!(devin::parse(value), DevinModel::Fusion { .. }))
    })
}

/// The model value a launch's `model` argument resolves to, with `sidekick` for a Devin
/// pairing (decision 4 B's rules): `"fusion"` is the default pairing; a lead's id or name
/// pairs with `sidekick`, or without one with the remembered, default or first *shown*
/// sidekick — hidden pairs launch only when asked for by full id or `sidekick`; an exact
/// value is what it is — a real pairing or an ordinary model — and only a pairing's takes a
/// `sidekick`. A value that merely reads as a pairing but isn't offered is no model, not
/// another pairing. Matching is case-insensitive.
pub(super) fn launch_model(
    settings: &AgentSettings,
    preferences: &ModelPreferences,
    known_options: &[acp::SessionConfigOption],
    requested: &str,
    sidekick: Option<&str>,
    offered_by: &str,
    grammar: ModelGrammar,
) -> Result<(acp::SessionConfigId, String), Failure> {
    let Some((config_id, choices, _)) = model_choices(known_options) else {
        return Err(failure(
            "model_unavailable",
            format!(
                "{offered_by} hasn't reported its models yet. Leave model out to use its \
                 default."
            ),
        ));
    };
    let fusion = match grammar {
        ModelGrammar::Devin => Fusion::from_choices(&choices),
        ModelGrammar::Plain => None,
    };
    if sidekick.is_some() && fusion.is_none() {
        return Err(failure(
            "model_unavailable",
            format!("{offered_by} has no fusion pairings."),
        ));
    }

    // An exact id or name stays what it is: an ordinary model ordinary, a pairing's full id
    // a real pairing — `sidekick` only swaps which sidekick it's with. An ordinary model
    // named with `sidekick` still resolves as a lead below: a lead's name is its model's.
    if let Some((value, _)) = choices.iter().find(|(id, name)| {
        id.eq_ignore_ascii_case(requested) || name.eq_ignore_ascii_case(requested)
    }) {
        match (sidekick, devin::parse(value)) {
            (None, _) => return Ok((config_id, value.clone())),
            (Some(sidekick), DevinModel::Fusion { lead, .. }) => match &fusion {
                Some(fusion) => {
                    return pairing(
                        fusion,
                        lead,
                        Some(sidekick),
                        settings,
                        &config_id,
                        offered_by,
                    );
                }
                None => {
                    return Err(failure(
                        "model_unavailable",
                        format!("{offered_by} has no fusion pairings."),
                    ));
                }
            },
            (Some(_), _) => {}
        }
    }

    // "fusion" is the default pairing, `sidekick` overriding its sidekick.
    if let Some(fusion) = &fusion
        && requested.eq_ignore_ascii_case("fusion")
    {
        let Some(DevinModel::Fusion {
            lead,
            sidekick: default_sidekick,
            ..
        }) = default_pairing(settings, &config_id).map(devin::parse)
        else {
            return Err(failure(
                "model_unavailable",
                format!("{offered_by} has no default fusion pairing. Name a lead and a sidekick."),
            ));
        };
        let sidekick = match sidekick {
            Some(requested) => sidekick_id(fusion, requested, offered_by)?,
            None => default_sidekick.to_string(),
        };
        return fusion
            .value(lead, sidekick.as_str())
            .map(|value| (config_id, value.to_string()))
            .ok_or_else(|| no_pairing(fusion, lead, sidekick.as_str(), offered_by));
    }

    if let Some(fusion) = &fusion {
        // A lead's id or name pairs — with `sidekick`, or the remembered, the default's or
        // its first sidekick. An implicit pick resolves only over the pairings still shown
        // (a user who hid all but one gets that one); an explicit `sidekick`, and a lead
        // left with none, keep every pair the agent offers.
        if let Some(lead) = lead_id(fusion, requested) {
            if sidekick.is_none() {
                let mut shown = fusion.clone();
                shown.retain_values(|id| preferences.is_shown(id));
                if shown.sidekicks_for(&lead).next().is_some() {
                    return pairing(&shown, &lead, None, settings, &config_id, offered_by);
                }
            }
            return pairing(fusion, &lead, sidekick, settings, &config_id, offered_by);
        }
        if sidekick.is_some() {
            return Err(failure(
                "model_unavailable",
                format!(
                    "{offered_by} has no fusion lead {requested}. Its leads: {}.",
                    fusion
                        .leads
                        .iter()
                        .map(|lead| lead.id.as_str())
                        .collect::<Vec<_>>()
                        .join(", ")
                ),
            ));
        }
    }
    if grammar == ModelGrammar::Devin {
        // A display name the picker strips its effort words from names the plain model.
        if let Some((value, _)) = choices
            .iter()
            .find(|(id, name)| devin::display_name(id, name).eq_ignore_ascii_case(requested))
        {
            return Ok((config_id, value.clone()));
        }
    }
    Err(no_model(
        &choices,
        requested,
        offered_by,
        grammar,
        fusion.as_ref(),
    ))
}

/// A pairing's value: `sidekick` names its sidekick by id or name, else the lead's remembered
/// or the default pairing's sidekick, else its first pairing in the agent's order.
fn pairing(
    fusion: &Fusion,
    lead: &str,
    sidekick: Option<&str>,
    settings: &AgentSettings,
    config_id: &acp::SessionConfigId,
    offered_by: &str,
) -> Result<(acp::SessionConfigId, String), Failure> {
    if let Some(requested) = sidekick {
        let sidekick = sidekick_id(fusion, requested, offered_by)?;
        return fusion
            .value(lead, sidekick.as_str())
            .map(|value| (config_id.clone(), value.to_string()))
            .ok_or_else(|| no_pairing(fusion, lead, sidekick.as_str(), offered_by));
    }
    let remembered = settings
        .fusion_sidekicks
        .get(lead)
        .map(|remembered| remembered.sidekick.as_str());
    let default = default_pairing(settings, config_id);
    fusion
        .preferred_value(lead, remembered, default)
        .map(|value| (config_id.clone(), value.to_string()))
        .ok_or_else(|| {
            // A lead has at least one pairing, so only a lead not offered gets here.
            failure(
                "model_unavailable",
                format!("{offered_by} has no fusion lead {lead}."),
            )
        })
}

/// A lead's id by its id or name, case-insensitively.
fn lead_id(fusion: &Fusion, requested: &str) -> Option<String> {
    fusion
        .leads
        .iter()
        .find(|lead| {
            lead.id.eq_ignore_ascii_case(requested) || lead.name.eq_ignore_ascii_case(requested)
        })
        .map(|lead| lead.id.clone())
}

/// A sidekick's id by its id or name, case-insensitively.
fn sidekick_id(fusion: &Fusion, requested: &str, offered_by: &str) -> Result<String, Failure> {
    fusion
        .sidekicks
        .iter()
        .find(|sidekick| {
            sidekick.id.eq_ignore_ascii_case(requested)
                || sidekick.name.eq_ignore_ascii_case(requested)
        })
        .map(|sidekick| sidekick.id.clone())
        .ok_or_else(|| {
            failure(
                "model_unavailable",
                format!(
                    "{offered_by} has no fusion sidekick {requested}. Its sidekicks: {}.",
                    fusion
                        .sidekicks
                        .iter()
                        .map(|sidekick| sidekick.id.as_str())
                        .collect::<Vec<_>>()
                        .join(", ")
                ),
            )
        })
}

fn no_pairing(fusion: &Fusion, lead: &str, sidekick: &str, offered_by: &str) -> Failure {
    let pairings: Vec<String> = fusion
        .sidekicks_for(lead)
        .map(|sidekick| sidekick.id.clone())
        .collect();
    failure(
        "model_unavailable",
        format!(
            "{offered_by} has no pairing of {lead} with {sidekick}. Its sidekicks for {lead}: \
             {}.",
            pairings.join(", ")
        ),
    )
}

/// The unknown-model error's list: a Plain agent's ids; for Devin's grammar the plain
/// models' display names — a pairing's full id is noise — and its leads under `Fusion:`.
fn no_model(
    choices: &[(String, String)],
    requested: &str,
    offered_by: &str,
    grammar: ModelGrammar,
    fusion: Option<&Fusion>,
) -> Failure {
    let names: Vec<String> = match grammar {
        ModelGrammar::Devin => {
            let mut names: Vec<String> = choices
                .iter()
                .filter(|(id, _)| !matches!(devin::parse(id), DevinModel::Fusion { .. }))
                .map(|(id, name)| devin::display_name(id, name))
                .collect();
            if let Some(fusion) = fusion {
                names.push(format!(
                    "Fusion: {}",
                    fusion
                        .leads
                        .iter()
                        .map(|lead| lead.name.as_str())
                        .collect::<Vec<_>>()
                        .join(", ")
                ));
            }
            names
        }
        ModelGrammar::Plain => choices.iter().map(|(id, _)| id.clone()).collect(),
    };
    failure(
        "model_unavailable",
        format!(
            "{offered_by} has no model {requested}. Its models: {}.",
            names.join(", ")
        ),
    )
}

/// The effort a launch asks for, checked against what the model it will run on was actually
/// seen offering (`AgentSettings::model_efforts`) — never the reported thought-level
/// choices, which are the current model's, optimistically new while a switch is unconfirmed —
/// or those choices for an agent without a model. A target whose efforts aren't learned yet
/// goes through as written: the session checks it against the real model's choices once it
/// reports them (`AgentThread::require_launch_effort`) and fails `effort_unavailable` rather
/// than running at another.
pub(super) fn launch_effort(
    settings: &AgentSettings,
    known_options: &[acp::SessionConfigOption],
    model: Option<&(acp::SessionConfigId, String)>,
    requested: &str,
    offered_by: &str,
) -> Result<(acp::SessionConfigId, String), Failure> {
    let model_select = model_choices(known_options);
    let thoughts = select_choices(
        known_options,
        acp::SessionConfigOptionCategory::ThoughtLevel,
    );
    // The model the session will run on: the launch's own, else the account's effective one
    // (a default or the last), else the one the agent last reported as current.
    let target = model.map(|(_, value)| value.clone()).or_else(|| {
        model_select.as_ref().and_then(|(config_id, _, current)| {
            settings
                .session_defaults()
                .config_options
                .iter()
                .find(|(id, _)| id == config_id)
                .and_then(|(_, value)| match value {
                    acp::SessionConfigOptionValue::ValueId { value } => Some(value.0.to_string()),
                    _ => None,
                })
                .or_else(|| Some(current.clone()))
        })
    });
    if let Some(target) = target {
        // The real thought-level id when one was reported; the placeholder never goes out
        // as-is — the session finds the setting by category.
        let config_id = thoughts
            .as_ref()
            .map(|(config_id, _, _)| config_id.clone())
            .unwrap_or_else(|| acp::SessionConfigId::new("thought_level"));
        let value = match settings.model_efforts.get(&target) {
            Some(choices) => effort_value(choices, requested, offered_by)?,
            None => requested.to_string(),
        };
        return Ok((config_id, value));
    }
    let Some((config_id, choices, _)) = thoughts else {
        return Err(failure(
            "effort_unavailable",
            if known_options.is_empty() {
                format!(
                    "{offered_by} hasn't reported its settings yet. Leave effort out to use \
                     its default."
                )
            } else {
                format!("{offered_by} has no effort setting. Leave effort out.")
            },
        ));
    };
    effort_value(&choices, requested, offered_by).map(|value| (config_id, value))
}

/// Whether a `SetConfigOption` picks another sidekick for the same fusion lead: a
/// Devin-grammar agent's model select going from one pairing to another of its lead's, so
/// the session's effort is kept across the switch (`AgentThread::set_fusion_sidekick`).
pub(crate) fn fusion_sidekick_pick(
    grammar: ModelGrammar,
    options: &[acp::SessionConfigOption],
    config_id: &acp::SessionConfigId,
    value: &acp::SessionConfigOptionValue,
) -> bool {
    if grammar != ModelGrammar::Devin {
        return false;
    }
    let acp::SessionConfigOptionValue::ValueId { value } = value else {
        return false;
    };
    let DevinModel::Fusion {
        lead: new_lead,
        sidekick: new_sidekick,
        ..
    } = devin::parse(&value.0)
    else {
        return false;
    };
    let Some(option) = options.iter().find(|option| option.id == *config_id) else {
        return false;
    };
    if option.category.as_ref() != Some(&acp::SessionConfigOptionCategory::Model) {
        return false;
    }
    let acp::SessionConfigKind::Select(select) = &option.kind else {
        return false;
    };
    let DevinModel::Fusion { lead, sidekick, .. } = devin::parse(&select.current_value.0) else {
        return false;
    };
    lead == new_lead && sidekick != new_sidekick
}

/// The effort's value id among the choices, by id or name, case-insensitively.
fn effort_value(
    choices: &[(String, String)],
    requested: &str,
    offered_by: &str,
) -> Result<String, Failure> {
    choices
        .iter()
        .find(|(id, name)| {
            id.eq_ignore_ascii_case(requested) || name.eq_ignore_ascii_case(requested)
        })
        .map(|(id, _)| id.clone())
        .ok_or_else(|| {
            let names: Vec<&str> = choices.iter().map(|(id, _)| id.as_str()).collect();
            failure(
                "effort_unavailable",
                format!(
                    "{offered_by} has no effort {requested}. Its efforts: {}.",
                    names.join(", ")
                ),
            )
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A `model` select with no `thought_level` beside it: a source that hasn't reported
    /// its effort setting yet.
    fn model_option_only() -> Vec<acp::SessionConfigOption> {
        vec![
            serde_json::from_value(json!({
                "id": "model",
                "name": "Model",
                "category": "model",
                "type": "select",
                "currentValue": "opus",
                "options": [
                    {"value": "opus", "name": "Opus"},
                    {"value": "sonnet", "name": "Sonnet"},
                ],
            }))
            .expect("a config option"),
        ]
    }

    /// A launch's effort for a model the account hasn't learned is deferred — the session
    /// checks it when the real one reports — even when the known settings have no
    /// thought-level option at all. The placeholder id is never sent as such.
    #[test]
    fn an_effort_without_a_reported_thought_level_defers() {
        let settings = AgentSettings::default();
        let known = model_option_only();
        let (config_id, value) =
            launch_effort(&settings, &known, None, "Max", "mock").expect("deferred");
        assert_eq!(config_id, acp::SessionConfigId::new("thought_level"));
        assert_eq!(value, "Max");

        // And one for a named target defers the same way.
        let model = (acp::SessionConfigId::new("model"), "sonnet".to_string());
        let (config_id, value) =
            launch_effort(&settings, &known, Some(&model), "Max", "mock").expect("deferred");
        assert_eq!(config_id, acp::SessionConfigId::new("thought_level"));
        assert_eq!(value, "Max");
    }

    /// Once learned, the target's own effort list decides — the reported settings having no
    /// thought-level option neither fails it nor checks it against another model's.
    #[test]
    fn an_effort_checks_the_learned_list_without_thought_level() {
        let mut settings = AgentSettings::default();
        settings.model_efforts.insert(
            "opus".to_string(),
            vec![
                ("low".to_string(), "Low".to_string()),
                ("high".to_string(), "High".to_string()),
            ],
        );
        let known = model_option_only();
        let (config_id, value) =
            launch_effort(&settings, &known, None, "HIGH", "mock").expect("checked");
        assert_eq!(config_id, acp::SessionConfigId::new("thought_level"));
        assert_eq!(value, "high");

        let failure = launch_effort(&settings, &known, None, "max", "mock")
            .expect_err("the learned list has no max");
        assert_eq!(failure.code, "effort_unavailable");
        assert_eq!(
            failure.message,
            "mock has no effort max. Its efforts: low, high."
        );

        // A different target's list stays unknown: deferred, not checked against opus's.
        let model = (acp::SessionConfigId::new("model"), "sonnet".to_string());
        let (_, value) =
            launch_effort(&settings, &known, Some(&model), "max", "mock").expect("deferred");
        assert_eq!(value, "max");
    }
}
