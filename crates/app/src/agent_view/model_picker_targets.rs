//! Who the cascading model picker offers, and what picking one of their models does in the
//! composer: a draft is made again with it; a sent thread goes on with that agent and account,
//! carrying the model and effort into its next session.

use std::time::SystemTime;

use agent_client_protocol::v1::schema as acp;
use agentz_protocol::accounts::{AccountChoice, AccountId};
use agentz_protocol::agents::{AgentId, InstallState};
use gpui::{App, Context, Window};

use crate::app_settings::AppSettingsStore;
use crate::model_picker::{
    FavoriteEntry, ModelChoices, PickerTarget, followed_preferences, model_and_effort,
    picker_models, resolve_favorite_entries, session_start_options,
};
use crate::settings_page::{account_entries, account_entry};
use crate::usage_limits::shown_window;

use super::agent_picker::PickerFor;
use super::subthreads::working_threads;
use super::{AgentView, PickFavorite};

impl AgentView {
    /// The agent and account the composer shows: the one picked for the next message while a
    /// turn runs, or the thread's.
    pub(super) fn shown_agent(&self, cx: &App) -> Option<(AgentId, Option<AccountId>)> {
        let thread = self.store.read(cx).thread(self.thread_id);
        if let Some(next) = thread.and_then(|thread| thread.next_agent.as_ref()) {
            return Some((AgentId::new(next.agent_id.clone()), next.account));
        }
        let agent_id = self.agent_id.clone()?;
        Some((agent_id, thread.and_then(|thread| thread.account)))
    }

    /// The agents and accounts the cascade's first menu lists. An agent with two or more
    /// accounts has one row for each; another has one row, on this thread's account when it's
    /// answering and otherwise on its account for new threads.
    pub(super) fn model_picker_targets(&self, picker: PickerFor, cx: &App) -> Vec<PickerTarget> {
        let installed: Vec<_> = {
            let registry = self.registry.read(cx);
            registry
                .agents()
                .iter()
                .filter(|agent| {
                    agent.supports_current_platform()
                        && matches!(
                            registry.install_state(agent.id()),
                            InstallState::Installed { .. }
                        )
                })
                .map(|agent| (agent.id().clone(), agent.name().clone()))
                .collect()
        };
        let shown = self.shown_agent(cx);
        let store = self.store.read(cx);
        let session_account = store
            .thread(self.thread_id)
            .and_then(|thread| thread.account);
        let session = self
            .agent_id
            .clone()
            .map(|agent_id| (agent_id, session_account));
        let which = AppSettingsStore::global(cx)
            .read(cx)
            .settings()
            .usage_window;
        let now = SystemTime::now();
        let offers_all = picker == PickerFor::NewThread || self.offers_agent_switch(cx);
        let mut targets = Vec::new();
        for (agent_id, agent_name) in installed {
            if !offers_all && self.agent_id.as_ref() != Some(&agent_id) {
                continue;
            }
            let accounts = self.client.read(cx).accounts(&agent_id);
            let entries = account_entries(&accounts);
            let multi_account = entries.len() >= 2;
            let account_rows: Vec<_> = if multi_account {
                entries
            } else {
                let account = if session
                    .as_ref()
                    .is_some_and(|(session_agent, _)| session_agent == &agent_id)
                {
                    session_account
                } else {
                    accounts.new_thread_account()
                };
                vec![account_entry(&accounts, account)]
            };
            for entry in account_rows {
                let account = entry.account;
                let working = if multi_account {
                    working_threads(store, &agent_id, Some(account))
                } else {
                    working_threads(store, &agent_id, None)
                };
                targets.push(PickerTarget {
                    agent_id: agent_id.clone(),
                    account,
                    agent_name: agent_name.clone(),
                    account_name: multi_account.then(|| entry.name.clone()),
                    color: entry.color.clone(),
                    usage: (!entry.is_logged_out)
                        .then(|| shown_window(&entry.windows, which, now).cloned())
                        .flatten(),
                    working,
                    is_current: shown.as_ref() == Some(&(agent_id.clone(), account)),
                    has_session: picker == PickerFor::SentThread
                        && session.as_ref() == Some(&(agent_id.clone(), account)),
                    multi_account,
                    is_new_thread_account: account == accounts.new_thread_account(),
                });
            }
        }
        targets
    }

    /// A target's config options: live when it's this thread's session, otherwise the account's
    /// last known ones, which is also what its next session starts from.
    fn target_options(&self, target: &PickerTarget, cx: &App) -> Vec<acp::SessionConfigOption> {
        if target.has_session {
            return self.thread.read(cx).config_options().to_vec();
        }
        session_start_options(
            &self
                .client
                .read(cx)
                .account_settings(&target.agent_id, target.account),
        )
    }

    fn target_models(
        &self,
        target: &PickerTarget,
        cx: &App,
    ) -> Vec<crate::model_picker::PickerModel> {
        let options = self.target_options(target, cx);
        let Some(model) = model_and_effort(&options).0 else {
            return Vec::new();
        };
        let acp::SessionConfigKind::Select(select) = &model.kind else {
            return Vec::new();
        };
        picker_models(
            &select.options,
            &followed_preferences(self.client.read(cx), &target.agent_id, target.account, cx),
            Some(&select.current_value),
        )
    }

    /// The global favorites resolved against the targets this composer can pick.
    pub(super) fn favorite_entries(&self, picker: PickerFor, cx: &App) -> Vec<FavoriteEntry> {
        let targets = self.model_picker_targets(picker, cx);
        let favorites = AppSettingsStore::global(cx)
            .read(cx)
            .settings()
            .favorite_models
            .clone();
        resolve_favorite_entries(&targets, favorites, |target_index| {
            targets
                .get(target_index)
                .map(|target| self.target_models(target, cx))
                .unwrap_or_default()
        })
    }

    /// Sends an explicit model/effort pick to the session that is already on its target.
    fn set_session_choices(&mut self, choices: ModelChoices, cx: &mut Context<Self>) {
        self.thread.update(cx, |thread, cx| {
            for (config_id, value) in choices {
                thread.set_config_option(
                    acp::SessionConfigId::new(config_id),
                    acp::SessionConfigOptionValue::value_id(value),
                    cx,
                );
            }
        });
    }

    /// A model picked for a target. The pick is only the model unless its effort row was
    /// picked too, so a click on a model keeps the effort it already has.
    pub(super) fn pick_model_target(
        &mut self,
        picker: PickerFor,
        target: PickerTarget,
        choices: ModelChoices,
        cx: &mut Context<Self>,
    ) {
        let thread = self.store.read(cx).thread(self.thread_id).cloned();
        let session_account = thread.as_ref().and_then(|thread| thread.account);
        let on_session =
            self.agent_id.as_ref() == Some(&target.agent_id) && session_account == target.account;
        if on_session && picker == PickerFor::SentThread {
            self.set_session_choices(choices, cx);
            // Picking the agent the turn already runs on cancels a switch that was waiting,
            // as picking that agent in the old picker did.
            let waiting_elsewhere =
                thread
                    .and_then(|thread| thread.next_agent)
                    .is_some_and(|next| {
                        next.agent_id != target.agent_id.0.as_ref()
                            || next.account != target.account
                    });
            if waiting_elsewhere {
                self.switch_agent(target.agent_id, AccountChoice::of(target.account), cx);
            }
            return;
        }
        match picker {
            // A draft's session may not exist yet, so even its own agent is made again with
            // the pick: the create request carries it into whichever session answers first.
            PickerFor::NewThread => {
                let Some(project) = self.current_project(cx) else {
                    return;
                };
                let workspace = self.current_workspace_choice(cx);
                self.replace_new_thread_with_options(
                    project,
                    target.agent_id,
                    workspace,
                    AccountChoice::of(target.account),
                    choices,
                    cx,
                );
            }
            PickerFor::SentThread => self.switch_agent_with_options(
                target.agent_id,
                AccountChoice::of(target.account),
                choices,
                cx,
            ),
        }
    }

    /// The favorite `index` picks, across agents; `None` cycles to the one after the current
    /// model, or the first when the current model isn't a favorite.
    pub(super) fn pick_favorite(
        &mut self,
        picker: PickerFor,
        index: Option<usize>,
        cx: &mut Context<Self>,
    ) {
        let targets = self.model_picker_targets(picker, cx);
        let entries = self.favorite_entries(picker, cx);
        if entries.is_empty() {
            cx.propagate();
            return;
        }
        let index = match index {
            Some(index) => index,
            None => {
                let current_target = self.shown_agent(cx).and_then(|shown| {
                    targets
                        .iter()
                        .position(|target| target.agent_id == shown.0 && target.account == shown.1)
                });
                let current_model = current_target
                    .and_then(|target_index| targets.get(target_index))
                    .and_then(|target| {
                        let options = self.target_options(target, cx);
                        let (model, _) = model_and_effort(&options);
                        model.and_then(|model| match &model.kind {
                            acp::SessionConfigKind::Select(select) => {
                                Some(select.current_value.clone())
                            }
                            _ => None,
                        })
                    });
                entries
                    .iter()
                    .position(|entry| {
                        Some(entry.target) == current_target
                            && current_model.as_ref() == Some(&entry.value)
                    })
                    .map_or(0, |index| (index + 1) % entries.len())
            }
        };
        let Some(entry) = entries.get(index) else {
            cx.propagate();
            return;
        };
        let Some(target) = targets.get(entry.target).cloned() else {
            return;
        };
        let Some(model_option) = self.target_options(&target, cx).into_iter().find(|option| {
            option.category == Some(acp::SessionConfigOptionCategory::Model)
                && matches!(option.kind, acp::SessionConfigKind::Select(_))
        }) else {
            return;
        };
        self.pick_model_target(
            picker,
            target,
            vec![(model_option.id.0.to_string(), entry.value.0.to_string())],
            cx,
        );
    }

    /// ⌘1–⌘9 picks the favorite with that number, without opening the menu.
    pub(super) fn pick_favorite_action(
        &mut self,
        action: &PickFavorite,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let picker = if self.thread.read(cx).entries().is_empty() && !self.is_fresh_fork(cx) {
            PickerFor::NewThread
        } else {
            PickerFor::SentThread
        };
        self.pick_favorite(picker, Some(action.0), cx);
    }
}
