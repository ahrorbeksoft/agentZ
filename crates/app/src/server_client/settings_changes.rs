//! Changes to an agent's accounts' settings, shown at once: until the server has answered one,
//! it stands over the server's copy of the accounts, so the next change is worked out from it
//! and not from what the server had before. One the server refuses goes again.

use std::collections::BTreeMap;
use std::sync::Arc;

use agentz_protocol::accounts::{
    AccountId, AccountsUpdate, AgentAccounts, SharedAccountSection, SharedAccountSettings,
};
use agentz_protocol::agents::AgentId;
use agentz_protocol::{AgentSettingsChange, Request};
use gpui::Context;
use util::ResultExt as _;

use super::{ServerClient, SharedAccounts};

#[derive(Default)]
pub(super) struct SettingsChanges {
    next_id: u64,
    /// Oldest first.
    unconfirmed: Vec<UnconfirmedChange>,
    /// The server's own copy of the accounts of the agents with one.
    confirmed: SharedAccounts,
}

struct UnconfirmedChange {
    id: u64,
    agent_id: AgentId,
    /// `None` for what the agent's accounts share.
    account: Option<AccountId>,
    change: AgentSettingsChange,
}

impl UnconfirmedChange {
    fn apply(&self, accounts: &mut AgentAccounts) {
        let section = match &self.change {
            AgentSettingsChange::SetEnv(_) => Some(SharedAccountSection::Environment),
            AgentSettingsChange::SetDefaultConfigOption { .. }
            | AgentSettingsChange::SetLastConfigOption { .. }
            | AgentSettingsChange::SetDefaultMode(_)
            | AgentSettingsChange::SetLastMode(_)
            | AgentSettingsChange::SetDefaultFusion(_) => Some(SharedAccountSection::Defaults),
            // Each account's own, never Shared's.
            AgentSettingsChange::SetLoginMethod(_)
            | AgentSettingsChange::SetModels(_)
            | AgentSettingsChange::ForgetFusionSidekick(_) => None,
        };
        let own = self
            .account
            .filter(|id| section.is_none_or(|section| accounts.sets_own(Some(*id), section)));
        if let Some(id) = own {
            if let Some(account) = accounts.account_mut(id) {
                self.change.clone().apply(&mut account.settings);
            }
        } else if let Some(shared) = &mut accounts.shared {
            let mut settings = shared.to_settings();
            self.change.clone().apply(&mut settings);
            *shared = SharedAccountSettings::of(&settings);
        }
    }
}

impl SettingsChanges {
    /// What the app shows: the server's copy with the changes to come over it.
    fn shown(&self, agent_id: &AgentId) -> Option<AgentAccounts> {
        let mut accounts = (**self.confirmed.get(agent_id)?).clone();
        for change in &self.unconfirmed {
            if change.agent_id == *agent_id {
                change.apply(&mut accounts);
            }
        }
        Some(accounts)
    }

    fn forget_confirmed(&mut self) {
        let unconfirmed = &self.unconfirmed;
        self.confirmed.retain(|agent_id, _| {
            unconfirmed
                .iter()
                .any(|change| change.agent_id == *agent_id)
        });
    }
}

impl ServerClient {
    /// Sends the change to `account`'s settings, or with `None` to what the agent's accounts
    /// share, and shows it at once.
    pub(super) fn change_settings(
        &mut self,
        agent_id: &AgentId,
        account: Option<AccountId>,
        change: AgentSettingsChange,
        cx: &mut Context<Self>,
    ) {
        let request = match account {
            Some(_) => Request::UpdateAgentSettings {
                agent_id: agent_id.clone(),
                account,
                change: change.clone(),
            },
            None => Request::UpdateSharedAccountSettings {
                agent_id: agent_id.clone(),
                change: change.clone(),
            },
        };
        let answer = self.request(request);
        let changes = &mut self.settings_changes;
        let id = changes.next_id;
        changes.next_id += 1;
        if let Some(accounts) = self.accounts.get(agent_id) {
            changes
                .confirmed
                .entry(agent_id.clone())
                .or_insert_with(|| accounts.clone());
        }
        changes.unconfirmed.push(UnconfirmedChange {
            id,
            agent_id: agent_id.clone(),
            account,
            change,
        });
        self.show_settings_changes(agent_id, cx);
        cx.spawn(async move |this, cx| {
            answer.await.log_err();
            this.update(cx, |this, cx| this.settings_change_answered(id, cx))
                .ok();
        })
        .detach();
    }

    /// The server's copy has the change now, if it made it: what it sends before an answer is
    /// taken before it. A later change's copy may even have come already, which this one, left
    /// to stand over it, would take back.
    fn settings_change_answered(&mut self, id: u64, cx: &mut Context<Self>) {
        let changes = &mut self.settings_changes;
        let Some(index) = changes
            .unconfirmed
            .iter()
            .position(|change| change.id == id)
        else {
            return;
        };
        let agent_id = changes.unconfirmed.remove(index).agent_id;
        self.show_settings_changes(&agent_id, cx);
        self.settings_changes.forget_confirmed();
    }

    fn show_settings_changes(&mut self, agent_id: &AgentId, cx: &mut Context<Self>) {
        let Some(shown) = self.settings_changes.shown(agent_id) else {
            return;
        };
        if self.agent_accounts(agent_id) != Some(&shown) {
            self.accounts.insert(agent_id.clone(), Arc::new(shown));
            self.settings_revision += 1;
            cx.notify();
        }
    }

    /// The server's accounts changed: what it sends changes its own copy, not what's shown.
    pub(super) fn update_accounts(&mut self, update: AccountsUpdate, cx: &mut Context<Self>) {
        let mut accounts = self.accounts_snapshot();
        for (agent_id, confirmed) in &self.settings_changes.confirmed {
            accounts.insert(agent_id.clone(), (**confirmed).clone());
        }
        update.apply(&mut accounts);
        self.set_accounts(accounts, cx);
    }

    pub(super) fn set_accounts(
        &mut self,
        mut accounts: BTreeMap<AgentId, AgentAccounts>,
        cx: &mut Context<Self>,
    ) {
        let changes = &mut self.settings_changes;
        changes.forget_confirmed();
        let changed: Vec<AgentId> = changes.confirmed.keys().cloned().collect();
        for agent_id in changed {
            let Some(confirmed) = accounts.get(&agent_id) else {
                changes.confirmed.remove(&agent_id);
                continue;
            };
            changes
                .confirmed
                .insert(agent_id.clone(), Arc::new(confirmed.clone()));
            if let Some(shown) = changes.shown(&agent_id) {
                accounts.insert(agent_id, shown);
            }
        }
        let known = self.accounts.iter().map(|(agent, known)| (agent, &**known));
        if !accounts.iter().eq(known) {
            self.accounts = accounts
                .into_iter()
                .map(|(agent_id, accounts)| (agent_id, Arc::new(accounts)))
                .collect();
            self.settings_revision += 1;
            cx.notify();
        }
    }
}

#[cfg(test)]
mod tests {
    use agentz_protocol::agents::AgentSettings;
    use agentz_protocol::models::ModelPreferences;
    use gpui::{Entity, TestAppContext};

    use super::*;
    use crate::machines::MachineId;

    /// A machine with one account that keeps its own models, whose server holds its answers.
    fn slow_machine(cx: &mut TestAppContext) -> (Entity<ServerClient>, AgentId, AccountId) {
        cx.update(|cx| {
            crate::init_for_test(cx);
            let client = ServerClient::new_for_test(MachineId::Remote(1), "devbox".into(), cx);
            let agent_id = AgentId::new("codex");
            let mut accounts = AgentAccounts::default();
            accounts.start_sharing(&[]);
            let id = accounts.add();
            if let Some(account) = accounts.account_mut(id) {
                account.settings.models = Some(ModelPreferences::default());
            }
            client.update(cx, |client, cx| {
                client.hold_unanswered_for_test();
                client.set_accounts(BTreeMap::from([(agent_id.clone(), accounts)]), cx);
            });
            (client, agent_id, id)
        })
    }

    fn hide(
        client: &Entity<ServerClient>,
        agent_id: &AgentId,
        id: AccountId,
        model: &str,
        cx: &mut TestAppContext,
    ) {
        client.update(cx, |client, cx| {
            let hide = |settings: &mut AgentSettings| {
                if let Some(models) = &mut settings.models {
                    models.hidden.insert(model.to_string());
                }
            };
            client.update_account_settings(agent_id, Some(id), hide, cx)
        });
    }

    fn hidden(client: &ServerClient, agent_id: &AgentId, id: AccountId) -> Vec<String> {
        let models = client.account_settings(agent_id, Some(id)).models;
        models
            .map(|models| models.hidden.into_iter().collect())
            .unwrap_or_default()
    }

    /// Two changes within one round trip: the second is worked out from the first, and a copy
    /// of the accounts the server sent before either doesn't take them back.
    #[gpui::test]
    fn a_change_builds_on_the_one_before_it(cx: &mut TestAppContext) {
        let (client, agent_id, id) = slow_machine(cx);
        let before = client.read_with(cx, |client, _| client.accounts_snapshot());
        hide(&client, &agent_id, id, "a", cx);
        hide(&client, &agent_id, id, "b", cx);
        client.read_with(cx, |client, _| {
            assert_eq!(hidden(client, &agent_id, id), ["a", "b"]);
            let sent = client.sent_for_test();
            let Some(Request::UpdateAgentSettings {
                change: AgentSettingsChange::SetModels(Some(models)),
                ..
            }) = sent.last()
            else {
                panic!("expected the models, got {:?}", sent.last());
            };
            assert_eq!(models.hidden.len(), 2);
        });

        client.update(cx, |client, cx| client.set_accounts(before, cx));
        client.read_with(cx, |client, _| {
            assert_eq!(hidden(client, &agent_id, id), ["a", "b"])
        });
    }

    /// A variable typed and deleted again before the server answered is deleted there too.
    #[gpui::test]
    fn a_change_taken_back_is_sent(cx: &mut TestAppContext) {
        let (client, agent_id, id) = slow_machine(cx);
        let set_env = |env: &[(&str, &str)], cx: &mut TestAppContext| {
            let env: BTreeMap<String, String> = env
                .iter()
                .map(|(key, value)| (key.to_string(), value.to_string()))
                .collect();
            client.update(cx, |client, cx| {
                client.update_account_settings(&agent_id, Some(id), |own| own.env = env, cx)
            });
        };
        set_env(&[("DEBUG", "1")], cx);
        set_env(&[], cx);
        client.read_with(cx, |client, _| {
            let envs: Vec<usize> = client
                .sent_for_test()
                .iter()
                .filter_map(|request| match request {
                    Request::UpdateAgentSettings {
                        change: AgentSettingsChange::SetEnv(env),
                        ..
                    } => Some(env.len()),
                    _ => None,
                })
                .collect();
            assert_eq!(envs, [1, 0]);
        });
    }

    /// Hides models as the server does, for its copy of the accounts.
    fn copy_hiding(
        client: &Entity<ServerClient>,
        agent_id: &AgentId,
        id: AccountId,
        models: &[&str],
        cx: &mut TestAppContext,
    ) -> BTreeMap<AgentId, AgentAccounts> {
        let mut copy = client.read_with(cx, |client, _| client.accounts_snapshot());
        if let Some(account) = copy.get_mut(agent_id).and_then(|all| all.account_mut(id)) {
            account.settings.models = Some(ModelPreferences {
                hidden: models.iter().map(ToString::to_string).collect(),
                ..ModelPreferences::default()
            });
        }
        copy
    }

    /// What the server refused goes, and what it made is in its copy by the time it answers.
    #[gpui::test]
    fn a_refused_change_goes(cx: &mut TestAppContext) {
        let (client, agent_id, id) = slow_machine(cx);
        hide(&client, &agent_id, id, "a", cx);
        hide(&client, &agent_id, id, "b", cx);
        let mut shown: Vec<Vec<String>> = Vec::new();
        client.update(cx, |client, cx| {
            // `b` was worked out with `a` in it, so it keeps it when only `a` is refused.
            client.settings_change_answered(0, cx);
            shown.push(hidden(client, &agent_id, id));
            client.settings_change_answered(1, cx);
            shown.push(hidden(client, &agent_id, id));
        });
        hide(&client, &agent_id, id, "c", cx);
        let made = copy_hiding(&client, &agent_id, id, &["c"], cx);
        client.update(cx, |client, cx| {
            client.set_accounts(made, cx);
            client.settings_change_answered(2, cx);
            shown.push(hidden(client, &agent_id, id));
            assert!(client.settings_changes.unconfirmed.is_empty());
        });
        assert_eq!(shown, [vec!["a", "b"], Vec::new(), vec!["c"]]);
    }

    /// On a slow connection the copies after both changes come together, before the first
    /// answer is seen to.
    #[gpui::test]
    fn an_answer_seen_late_takes_nothing_back(cx: &mut TestAppContext) {
        let (client, agent_id, id) = slow_machine(cx);
        hide(&client, &agent_id, id, "a", cx);
        hide(&client, &agent_id, id, "b", cx);
        let first = copy_hiding(&client, &agent_id, id, &["a"], cx);
        let second = copy_hiding(&client, &agent_id, id, &["a", "b"], cx);
        client.update(cx, |client, cx| {
            client.set_accounts(first, cx);
            client.set_accounts(second, cx);
            for answered in [0, 1] {
                client.settings_change_answered(answered, cx);
                assert_eq!(hidden(client, &agent_id, id), ["a", "b"]);
            }
        });
    }
}
