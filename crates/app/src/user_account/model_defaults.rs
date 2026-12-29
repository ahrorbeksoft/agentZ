//! The account's model preferences (`design/user-account`, topic 4 D): the models the user hid
//! and their order. Each machine keeps its own, so the account's are given once to each
//! machine the app reaches that has none ([`UserAccountStore::give_model_preferences`]), and
//! never over a machine's own. What the account holds is this computer's own machine's, one
//! agent at a time: only what changed on it since it last went up, so a computer that has
//! none yet doesn't clear the account's. A machine's are known once its session has loaded, and
//! the account's once its vault was read: before that neither says that there are none.

use std::collections::{BTreeMap, BTreeSet};

use agentz_protocol::agents::AgentId;
use agentz_protocol::models::ModelPreferences;
use gpui::{App, Context, Entity, Subscription};
use serde::{Deserialize, Serialize};

use super::store::UserAccountStore;
use super::vault::{SyncedAgentDefaults, VaultPayload, newest_by};
use crate::machines::Machines;
use crate::server_client::ServerClient;

type AgentModels = BTreeMap<AgentId, ModelPreferences>;

/// What this device keeps of the account's model preferences, in its session's file.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub(super) struct ModelDefaults {
    /// The machines the app reached since signing in, by their server's id: each is given the
    /// account's once, as it's first reached. One emptied later is the user's doing.
    given: BTreeSet<String>,
    /// This computer's machine's, as they last went up.
    sent: Option<Sent>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct Sent {
    /// Whose they were, by its server's id: in a browser the first machine paired can become
    /// another, which has changed nothing by having others.
    machine: Option<String>,
    models: AgentModels,
}

impl ModelDefaults {
    /// What last went up of `client`'s.
    fn sent_by(&self, client: &ServerClient) -> Option<&AgentModels> {
        let sent = self.sent.as_ref()?;
        (sent.machine == client.machine_id()).then_some(&sent.models)
    }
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
            if std::mem::replace(&mut this.models_revision, revision) != revision {
                this.push_changed_models(cx);
            }
        }))
    }

    /// Sends what this computer's machine has that the account should and doesn't.
    pub(super) fn push_changed_models(&mut self, cx: &mut Context<Self>) {
        let (Some(vault), Some(kept)) = (&self.last_remote_vault, self.model_defaults()) else {
            return;
        };
        let Some(client) = source(cx).filter(|client| client.read(cx).is_session_loaded()) else {
            return;
        };
        let client = client.read(cx);
        let account = models_of(vault);
        if self.categories().agent_defaults
            && with_changes(
                account.clone(),
                kept.sent_by(client),
                client.model_preferences(),
            ) != account
        {
            self.schedule_push(cx);
        }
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
            .filter(|client| client.read(cx).is_session_loaded())
            .filter_map(|client| Some((client.read(cx).machine_id()?, client.clone())))
            .filter(|(id, _)| !kept.given.contains(id))
            .collect();
        if reached.is_empty() {
            return;
        }
        let preferences = models_of(vault);
        let source = source(cx);
        for (id, client) in reached {
            if client.read(cx).model_preferences().is_empty() && !preferences.is_empty() {
                client.update(cx, |client, cx| {
                    client.choose_model_preferences(preferences.clone(), cx)
                });
                if let Some(kept) = self.model_defaults_mut()
                    && source.as_ref() == Some(&client)
                {
                    kept.sent = Some(Sent {
                        machine: Some(id.clone()),
                        models: preferences.clone(),
                    });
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
        self.captured_models = None;
        if self.is_vault_unread() {
            return None;
        }
        let client = source(cx)?;
        let client = client.read(cx);
        if !client.is_session_loaded() {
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
        let sent = self.model_defaults().and_then(|kept| kept.sent_by(client));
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

    /// A sync ended with the account at `vault`: what was captured for it is sent once it's in
    /// there. A sync that found nothing to write left a change behind.
    pub(super) fn models_went_up(&mut self, vault: Option<&VaultPayload>, cx: &App) {
        let (Some(captured), Some(client)) = (self.captured_models.take(), source(cx)) else {
            return;
        };
        let client = client.read(cx);
        let account = vault
            .or(self.last_remote_vault.as_ref())
            .map(models_of)
            .unwrap_or_default();
        if let Some(kept) = self.model_defaults_mut()
            && with_changes(account.clone(), kept.sent_by(client), &captured) == account
        {
            kept.sent = Some(Sent {
                machine: client.machine_id(),
                models: captured,
            });
        }
    }

    /// Has all of this computer's machine's replace the account's as they next go up.
    pub(super) fn send_all_models(&mut self, cx: &App) {
        let machine = source(cx).and_then(|client| client.read(cx).machine_id());
        if let Some(kept) = self.model_defaults_mut() {
            kept.sent = Some(Sent {
                machine,
                models: AgentModels::new(),
            });
        }
    }
}

/// This computer's machine; in a browser, which has none, the first one paired.
fn source(cx: &App) -> Option<Entity<ServerClient>> {
    let machines = Machines::try_global(cx)?;
    machines.read(cx).clients().first().cloned()
}

/// The account's, in a vault of its.
fn models_of(vault: &VaultPayload) -> AgentModels {
    vault
        .agent_defaults
        .as_ref()
        .map(|defaults| defaults.model_preferences.clone())
        .unwrap_or_default()
}

/// The account's as another device left it meanwhile, with what changed here since `base`: one
/// agent's models changed on each keep both.
pub(super) fn merge_model_preferences(
    local: Option<&SyncedAgentDefaults>,
    remote: Option<&SyncedAgentDefaults>,
    base: Option<&VaultPayload>,
) -> Option<SyncedAgentDefaults> {
    let (Some(ours), Some(theirs), Some(base)) = (local, remote, base) else {
        return newest_by(local, remote, |defaults| defaults.updated_at);
    };
    let merged = with_changes(
        theirs.model_preferences.clone(),
        Some(&models_of(base)),
        &ours.model_preferences,
    );
    if merged == theirs.model_preferences {
        return Some(theirs.clone());
    }
    Some(SyncedAgentDefaults {
        updated_at: ours.updated_at.max(theirs.updated_at),
        model_preferences: merged,
    })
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

    /// Another device's change to one agent's models and this one's to another's both stay.
    #[test]
    fn two_devices_changes_to_the_accounts_both_stay() {
        let defaults = |updated_at, agents: &[(&str, &str)]| SyncedAgentDefaults {
            updated_at,
            model_preferences: models(agents),
        };
        let base = VaultPayload {
            agent_defaults: Some(defaults(1, &[("claude", "haiku"), ("codex", "mini")])),
            ..Default::default()
        };
        let merged = merge_model_preferences(
            Some(&defaults(3, &[("claude", "opus"), ("codex", "mini")])),
            Some(&defaults(2, &[("claude", "haiku"), ("codex", "nano")])),
            Some(&base),
        );
        assert_eq!(
            merged,
            Some(defaults(3, &[("claude", "opus"), ("codex", "nano")]))
        );
    }

    /// The account's go up from this computer's machine as they change there, also when a sync
    /// that writes nothing comes first, and a start of the app, before the vault is read, takes
    /// none away. A machine reached for the first time is given them once its session says that
    /// it has none, never over its own.
    #[gpui::test]
    async fn the_accounts_models_follow_this_computer_and_new_machines_get_them(
        cx: &mut gpui::TestAppContext,
    ) {
        use agentz_protocol::Request;

        use crate::machines::MachineId;
        use crate::user_account::{AccountApi, init_with_client};
        use crate::user_account_modal::tests::keeping_server;

        let (kept, http) = keeping_server();
        let clients = cx.update(|cx| {
            crate::init_for_test(cx);
            let clients = [
                (MachineId::Local, "mac"),
                (MachineId::Remote(1), "devbox"),
                (MachineId::Remote(2), "studio"),
            ]
            .map(|(id, name)| {
                let client = ServerClient::new_for_test(id, name.into(), cx);
                client.update(cx, |client, _| client.set_machine_id(Some(name.into())));
                client
            });
            crate::machines::init_for_test(clients.to_vec(), cx);
            init_with_client(AccountApi::new(http), cx);
            clients
        });
        let [mac, devbox, studio] = clients;
        let store = cx
            .read(UserAccountStore::try_global)
            .expect("the account store");
        store
            .update(cx, |store, cx| {
                store.register("alice".into(), "password".into(), "invite".into(), true, cx)
            })
            .await
            .expect("an account");
        cx.run_until_parked();
        let account = |cx: &gpui::TestAppContext| {
            store.read_with(cx, |store, _| {
                models_of(
                    store
                        .last_remote_vault
                        .as_ref()
                        .expect("the account's vault"),
                )
            })
        };
        let set = |client: &Entity<ServerClient>, models, cx: &mut gpui::TestAppContext| {
            client.update(cx, |client, cx| {
                client.set_model_preferences_for_test(models, cx);
                client.set_session_loaded_for_test(cx);
            });
            cx.run_until_parked();
        };
        let debounce = std::time::Duration::from_secs(3);
        let ours = models(&[("claude", "haiku")]);
        set(&mac, ours.clone(), cx);
        cx.executor().advance_clock(debounce);
        cx.run_until_parked();
        assert_eq!(account(cx), ours);

        let ours = models(&[("claude", "haiku"), ("codex", "mini")]);
        set(&mac, ours.clone(), cx);
        store.update(cx, |store, cx| store.sync_now(cx));
        cx.run_until_parked();
        cx.executor().advance_clock(debounce);
        cx.run_until_parked();
        assert_eq!(account(cx), ours);

        // Another device synced since, as this app wasn't running.
        store.update(cx, |store, _| store.last_remote_vault = None);
        kept.lock().expect("the account").revision += 1;
        store.update(cx, |store, cx| store.sync_now(cx));
        cx.run_until_parked();
        assert_eq!(account(cx), ours);

        let given = |client: &Entity<ServerClient>, cx: &gpui::TestAppContext| {
            client.read_with(cx, |client, _| {
                client
                    .sent_for_test()
                    .into_iter()
                    .filter_map(|request| match request {
                        Request::SetModelPreferences(models) => Some(models),
                        _ => None,
                    })
                    .collect::<Vec<_>>()
            })
        };
        devbox.update(cx, |client, cx| client.set_online_for_test(cx));
        cx.run_until_parked();
        set(&devbox, models(&[("claude", "opus")]), cx);
        assert_eq!(given(&devbox, cx), []);
        set(&studio, models(&[]), cx);
        assert_eq!(given(&studio, cx), [ours]);

        // In a browser another machine may come first: its models are no change to these.
        cx.update(|cx| crate::machines::init_for_test(vec![studio.clone()], cx));
        set(&studio, models(&[("devin", "swe")]), cx);
        store.update(cx, |store, cx| store.sync_now(cx));
        cx.run_until_parked();
        cx.executor().advance_clock(debounce);
        cx.run_until_parked();
        assert_eq!(
            account(cx),
            models(&[("claude", "haiku"), ("codex", "mini"), ("devin", "swe")])
        );
    }
}
