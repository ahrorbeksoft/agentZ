//! What's picked in the settings of an agent or account without a session here: kept with the
//! picker as [`TabPicks`], and sent with the model picked there. And setting one, in the
//! session or for the next, for the picker and the phone's sheet alike.

use std::collections::HashMap;

use agent_client_protocol::v1::schema as acp;
use agentz_protocol::accounts::AccountId;
use agentz_protocol::agents::AgentId;
use gpui::{App, Entity};
use projects::ConfigValue;

use super::{
    ModeChoiceValue, ModelChoices, PickerTarget, has_value, session_start_options_with_overrides,
};
use crate::server_client::ServerClient;
use crate::thread_entity::AgentThread;

/// A pick as ACP's value for its setting; `None` for a session mode, which is no setting.
pub(crate) fn config_option_value(value: &ConfigValue) -> Option<acp::SessionConfigOptionValue> {
    match value {
        ConfigValue::Switch(is_on) => Some(acp::SessionConfigOptionValue::boolean(*is_on)),
        ConfigValue::Value(value) => Some(acp::SessionConfigOptionValue::value_id(value.clone())),
        ConfigValue::SessionMode { .. } => None,
    }
}

/// An ACP value as what a pick carries; `None` for a kind of value agentZ doesn't know.
fn picked_value(value: &acp::SessionConfigOptionValue) -> Option<ConfigValue> {
    match value {
        acp::SessionConfigOptionValue::ValueId { value } => {
            Some(ConfigValue::Value(value.0.to_string()))
        }
        acp::SessionConfigOptionValue::Boolean { value } => Some(ConfigValue::Switch(*value)),
        _ => None,
    }
}

/// Settings picked on the tabs of agents and accounts without a session here, by which: they
/// go with the model picked there, over Settings' defaults, as an explicit pick for the thread
/// being started.
#[derive(Clone, Debug, Default)]
pub(crate) struct TabPicks(HashMap<(AgentId, Option<AccountId>), ModelChoices>);

impl TabPicks {
    fn of(&self, target: &PickerTarget) -> &[(String, ConfigValue)] {
        self.0
            .get(&(target.agent_id.clone(), target.account))
            .map_or(&[], Vec::as_slice)
    }

    fn set(&mut self, target: &PickerTarget, id: String, value: ConfigValue) {
        let picks = self
            .0
            .entry((target.agent_id.clone(), target.account))
            .or_default();
        set_choice(picks, id, value);
    }

    pub(super) fn forget(&mut self, target: &PickerTarget) {
        self.0.remove(&(target.agent_id.clone(), target.account));
    }

    /// The target as its tab shows it: with what was picked there.
    pub(crate) fn over(&self, target: &PickerTarget) -> PickerTarget {
        let mut target = target.clone();
        if !target.has_session {
            for (id, value) in self.of(&target).to_vec() {
                set_choice(&mut target.pending_choices, id, value);
            }
        }
        target
    }

    /// `choices` with what was picked on the target's tab, which goes with them now, and on the
    /// composer's own agent with what its next session starts with already: a model picked
    /// after an effort keeps it. An effort the picked model doesn't offer stays behind.
    pub(crate) fn go_with(
        &mut self,
        target: &PickerTarget,
        mut choices: ModelChoices,
        client: &Entity<ServerClient>,
        cx: &App,
    ) -> ModelChoices {
        let picks = self.over(target).pending_choices;
        self.forget(target);
        if target.has_session {
            return choices;
        }
        let settings = client
            .read(cx)
            .account_settings(&target.agent_id, target.account);
        for (id, value) in picks {
            if choices.iter().any(|(chosen, _)| *chosen == id) {
                continue;
            }
            choices.push((id.clone(), value.clone()));
            let is_taken = config_option_value(&value).is_none_or(|value| {
                let options = session_start_options_with_overrides(&settings, &choices);
                has_value(&options, &acp::SessionConfigId::new(id), &value)
            });
            if !is_taken {
                choices.pop();
            }
        }
        choices
    }
}

fn set_choice(choices: &mut ModelChoices, id: String, value: ConfigValue) {
    choices.retain(|(chosen, _)| *chosen != id);
    choices.push((id, value));
}

/// [`super::ModelPicker::set_target_setting`], shared with the phone's thread settings sheet, which
/// has no picker of its own: the current target's setting changes its session; another
/// target's goes with the model picked there (`picks`), and its account remembers it as the
/// last pick, unless Settings has a default for it, which comes before those.
pub(crate) fn set_target_setting(
    thread: &Entity<AgentThread>,
    client: &Entity<ServerClient>,
    target: &PickerTarget,
    picks: &mut TabPicks,
    id: acp::SessionConfigId,
    value: acp::SessionConfigOptionValue,
    cx: &mut App,
) {
    if target.has_session {
        // A click on what's already set would only ask the agent to set it again.
        if !has_value(thread.read(cx).config_options(), &id, &value) {
            thread.update(cx, |thread, cx| thread.set_config_option(id, value, cx));
        }
    } else {
        if let Some(value) = picked_value(&value) {
            picks.set(target, id.0.to_string(), value);
        }
        client.update(cx, |client, cx| {
            client.update_account_settings(
                &target.agent_id,
                target.account,
                |settings| {
                    if !settings.default_config_options.contains_key(id.0.as_ref()) {
                        settings.last_config_options.insert(id.0.to_string(), value);
                    }
                },
                cx,
            )
        });
    }
}

/// [`super::ModelPicker::set_target_mode`], shared with the phone's sheet: the target's canonical
/// Mode, either via its ACP `mode` config option or its legacy session modes.
pub(crate) fn set_target_mode(
    thread: &Entity<AgentThread>,
    client: &Entity<ServerClient>,
    target: &PickerTarget,
    picks: &mut TabPicks,
    value: ModeChoiceValue,
    cx: &mut App,
) {
    match value {
        ModeChoiceValue::ConfigValue { config_id, value } => {
            set_target_setting(
                thread,
                client,
                target,
                picks,
                config_id,
                acp::SessionConfigOptionValue::value_id(value),
                cx,
            );
        }
        ModeChoiceValue::Legacy(mode_id) => {
            if target.has_session {
                let already_set = thread
                    .read(cx)
                    .modes()
                    .is_some_and(|modes| modes.current_mode_id == mode_id);
                if !already_set {
                    thread.update(cx, |thread, cx| thread.set_mode(mode_id, cx));
                }
            } else {
                picks.set(
                    target,
                    projects::SESSION_MODE.to_string(),
                    ConfigValue::SessionMode {
                        mode: mode_id.0.to_string(),
                    },
                );
                // The last pick, as in a session: the default is Settings' to change, for
                // every thread and task on the account.
                client.update(cx, |client, cx| {
                    client.update_account_settings(
                        &target.agent_id,
                        target.account,
                        |settings| {
                            if settings.default_mode.is_none() {
                                settings.last_mode = Some(mode_id);
                            }
                        },
                        cx,
                    )
                });
            }
        }
    }
}
