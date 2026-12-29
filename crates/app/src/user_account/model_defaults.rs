//! The account's model preferences (`design/user-account`, topic 4 D): the models the user hid
//! and their order. Each machine keeps its own, so the account's are given once to each
//! machine the app reaches that has none ([`UserAccountStore::give_model_preferences`]), and
//! never over a machine's own. What the account holds is this computer's own machine's, one
//! agent at a time: only what changed on it since it last went up, so a computer that has
//! none yet doesn't clear the account's.

use std::collections::{BTreeMap, BTreeSet};

use agentz_protocol::agents::AgentId;
use agentz_protocol::models::ModelPreferences;
use gpui::{App, Context, Entity, Subscription};
use serde::{Deserialize, Serialize};

use super::store::UserAccountStore;
use super::vault::SyncedAgentDefaults;
use crate::machines::Machines;
use crate::server_client::ServerClient;

type AgentModels = BTreeMap<AgentId, ModelPreferences>;

/// What this device keeps of the account's model preferences, in its session's file.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub(super) struct ModelDefaults {
    /// The machines the app reached since the account had any, by their server's id: each is
    /// given the account's once. One emptied later is the user's doing.
    given: BTreeSet<String>,
    /// This computer's machine's, as they last went up.
    pub(super) sent: Option<AgentModels>,
}

impl UserAccountStore {
    /// Gives a machine the account's as it's reached, and sends what changes on this
    /// computer's.
    pub(super) fn watch_models(cx: &mut Context<Self>) -> Option<Subscription> {
        let machines = Machines::try_global(cx)?;
        Some(cx.observe(&machines, |this, _, cx| {
            this.give_model_preferences(cx);
            let Some(client) = source(cx) else {
                return;
            };
            let revision = client.read(cx).settings_revision();
            if std::mem::replace(&mut this.models_revision, revision) == revision {
                return;
            }
            let has_changed = this
                .model_defaults()
                .and_then(|kept| kept.sent.as_ref())
                .is_some_and(|sent| sent != client.read(cx).model_preferences());
            if has_changed && this.categories().agent_defaults {
                this.schedule_push(cx);
            }
        }))
    }

    /// Gives each machine reached for the first time the account's model preferences, if it has
    /// none.
    pub(super) fn give_model_preferences(&mut self, cx: &mut Context<Self>) {
        if !self.categories().agent_defaults || self.has_pending_first_sync() {
            return;
        }
        // Nothing is known of the account's until its vault is here.
        let Some(vault) = &self.last_remote_vault else {
            return;
        };
        let (Some(kept), Some(machines)) = (self.model_defaults(), Machines::try_global(cx)) else {
            return;
        };
        let reached: Vec<(String, Entity<ServerClient>)> = machines
            .read(cx)
            .clients()
            .iter()
            .filter(|client| client.read(cx).is_online())
            .filter_map(|client| Some((client.read(cx).machine_id()?, client.clone())))
            .filter(|(id, _)| !kept.given.contains(id))
            .collect();
        if reached.is_empty() {
            return;
        }
        let preferences = vault
            .agent_defaults
            .as_ref()
            .map(|defaults| defaults.model_preferences.clone())
            .unwrap_or_default();
        let source = source(cx);
        for (id, client) in reached {
            if client.read(cx).model_preferences().is_empty() && !preferences.is_empty() {
                client.update(cx, |client, cx| {
                    client.choose_model_preferences(preferences.clone(), cx)
                });
                if let Some(kept) = self.model_defaults_mut()
                    && source.as_ref() == Some(&client)
                {
                    kept.sent = Some(preferences.clone());
                }
            }
            if let Some(kept) = self.model_defaults_mut() {
                kept.given.insert(id);
            }
        }
        self.persist_session();
    }

    /// The account's model preferences with what changed on this computer's machine since they
    /// last went up; `None` while that isn't known.
    pub(super) fn capture_model_preferences(
        &mut self,
        now: i64,
        cx: &App,
    ) -> Option<SyncedAgentDefaults> {
        let client = source(cx)?;
        let client = client.read(cx);
        if !client.is_online() {
            return None;
        }
        let ours = client.model_preferences().clone();
        let account = self
            .last_remote_vault
            .as_ref()
            .and_then(|vault| vault.agent_defaults.clone());
        let theirs = account
            .as_ref()
            .map(|account| account.model_preferences.clone())
            .unwrap_or_default();
        let sent = self.model_defaults().and_then(|kept| kept.sent.as_ref());
        let next = with_changes(theirs, sent, &ours);
        self.captured_models = Some(ours);
        match account {
            Some(account) if account.model_preferences == next => Some(account),
            _ => Some(SyncedAgentDefaults {
                updated_at: now,
                model_preferences: next,
            }),
        }
    }

    /// The vault that held what was captured is up.
    pub(super) fn models_went_up(&mut self) {
        let Some(captured) = self.captured_models.take() else {
            return;
        };
        if let Some(kept) = self.model_defaults_mut() {
            kept.sent = Some(captured);
        }
    }
}

/// This computer's machine; in a browser, which has none, the first one paired.
fn source(cx: &App) -> Option<Entity<ServerClient>> {
    let machines = Machines::try_global(cx)?;
    machines.read(cx).clients().first().cloned()
}

/// The account's `theirs` with what changed in `ours` since it was `sent`. Before anything
/// was, only the agents the account has nothing for: it isn't known which is the newer.
fn with_changes(
    theirs: AgentModels,
    sent: Option<&AgentModels>,
    ours: &AgentModels,
) -> AgentModels {
    let mut next = theirs;
    let Some(sent) = sent else {
        for (agent, preferences) in ours {
            next.entry(agent.clone())
                .or_insert_with(|| preferences.clone());
        }
        return next;
    };
    for agent in sent.keys().chain(ours.keys()) {
        match ours.get(agent) {
            preferences if preferences == sent.get(agent) => {}
            Some(preferences) => {
                next.insert(agent.clone(), preferences.clone());
            }
            None => {
                next.remove(agent);
            }
        }
    }
    next
}

#[cfg(test)]
mod tests {
    use super::*;

    fn models(agents: &[(&str, &str)]) -> AgentModels {
        agents
            .iter()
            .map(|(agent, hidden)| {
                let preferences = ModelPreferences {
                    hidden: BTreeSet::from([hidden.to_string()]),
                    ..Default::default()
                };
                (AgentId((*agent).into()), preferences)
            })
            .collect()
    }

    /// A computer that signs in with nothing hidden, or with its own for another agent, leaves
    /// what the account has; what changes on it after that goes up, an agent whose models are
    /// all shown again included.
    #[test]
    fn only_what_changed_here_changes_the_accounts() {
        let account = models(&[("claude", "haiku"), ("codex", "mini")]);
        assert_eq!(with_changes(account.clone(), None, &models(&[])), account);
        assert_eq!(
            with_changes(
                account.clone(),
                None,
                &models(&[("claude", "opus"), ("devin", "swe")])
            ),
            models(&[("claude", "haiku"), ("codex", "mini"), ("devin", "swe")])
        );

        let sent = models(&[("claude", "opus"), ("devin", "swe")]);
        assert_eq!(with_changes(account.clone(), Some(&sent), &sent), account);
        assert_eq!(
            with_changes(
                models(&[("claude", "haiku"), ("devin", "swe")]),
                Some(&sent),
                &models(&[("claude", "sonnet")])
            ),
            models(&[("claude", "sonnet")])
        );
    }
}
