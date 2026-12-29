//! The account's model preferences (`design/user-account`, topic 4 D): the models the user hid
//! and their order. Each machine keeps its own, so the account's are given once to each
//! machine the app reaches that has none ([`UserAccountStore::give_model_preferences`]), and
//! never over a machine's own. What the account holds is this computer's own machine's, one
//! agent at a time: the sync sends only what changed on it since it last did (`store/sync.rs`),
//! so a computer that has none yet doesn't clear the account's. A machine's are known once its
//! session has loaded, and the account's once its vault was read: before that neither says
//! that there are none.

use std::sync::Arc;

use gpui::{App, Context, Entity, EntityId, Subscription};

use super::super::vault::SyncedAgentDefaults;
use super::UserAccountStore;
use crate::machines::Machines;
use crate::server_client::ServerClient;

/// The machine the models were last read from, its settings' revision then, and whether its
/// session had loaded.
pub(super) type SeenModels = (EntityId, u64, bool);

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
            let id = client.entity_id();
            let client = client.read(cx);
            let seen = (id, client.settings_revision(), client.is_session_loaded());
            let before = this.seen_models.replace(seen);
            if before != Some(seen) {
                let was_read =
                    before.is_some_and(|(before, _, was_loaded)| before == id && was_loaded);
                this.on_models_changed(was_read, cx);
            }
        }))
    }

    /// Gives each machine reached for the first time the account's model preferences, if it has
    /// none.
    pub(super) fn give_model_preferences(&mut self, cx: &mut Context<Self>) {
        // A browser that only reads the account changes no machine either.
        let Some(session) = self
            .session
            .as_ref()
            .filter(|session| session.remembered && !session.asks_first_sync)
        else {
            return;
        };
        // Nothing is known of the account's until its vault is here.
        let (Some(held), Some(machines)) = (&self.held, Machines::try_global(cx)) else {
            return;
        };
        if !session.categories.agent_defaults {
            return;
        }
        let reached: Vec<(String, Entity<ServerClient>)> = machines
            .read(cx)
            .clients()
            .iter()
            .filter(|client| client.read(cx).is_session_loaded())
            .filter_map(|client| Some((client.read(cx).machine_id()?, client.clone())))
            .filter(|(id, _)| !session.given_models.contains(id))
            .collect();
        if reached.is_empty() {
            return;
        }
        let preferences = held
            .vault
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
                if source.as_ref() == Some(&client) {
                    // They came from the account, so having them isn't a change made here.
                    let (preferences, id) = (preferences.clone(), id.clone());
                    self.update_account(cx, |account| {
                        if let Some(base) = &mut account.base {
                            Arc::make_mut(base).agent_defaults = Some(SyncedAgentDefaults {
                                updated_at: 0,
                                model_preferences: preferences,
                            });
                            account.models_machine = Some(id);
                        }
                    });
                }
            }
            if let Some(session) = &mut self.session {
                session.given_models.insert(id);
            }
        }
        self.save_session(cx);
    }
}

/// This computer's machine; in a browser, which has none, the first one paired.
fn source(cx: &App) -> Option<Entity<ServerClient>> {
    let machines = Machines::try_global(cx)?;
    machines.read(cx).clients().first().cloned()
}

/// The machine [`capture_agent_defaults`] reads, by its server's id.
pub(super) fn models_machine(cx: &App) -> Option<String> {
    source(cx).and_then(|client| client.read(cx).machine_id())
}

/// `None` until the machine's own settings are in: before, they read as the defaults.
pub(super) fn capture_agent_defaults(cx: &App) -> Option<SyncedAgentDefaults> {
    let client = source(cx)?;
    let client = client.read(cx);
    client.is_session_loaded().then(|| SyncedAgentDefaults {
        updated_at: 0,
        model_preferences: client.model_preferences().clone(),
    })
}
