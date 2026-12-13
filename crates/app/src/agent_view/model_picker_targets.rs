//! Who the cascading model picker offers, and what picking one of their models does in the
//! composer: a draft is made again with it; a sent thread goes on with that agent and account,
//! carrying the model and effort into its next session.

use agent_client_protocol::v1::schema as acp;
use agentz_protocol::accounts::{AccountChoice, AccountId, AgentAccounts};
use agentz_protocol::agents::{AgentId, InstallState};
use gpui::{App, Context, Window};

use crate::app_settings::AppSettingsStore;
use crate::model_picker::{
    FavoriteEntry, ModelChoices, PickerTarget, TargetData, TerminalAccount, TerminalTab, has_value,
    resolve_favorite_entries,
};
use crate::settings_page::{account_entries, account_entry};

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
        let offers_all = picker == PickerFor::NewThread || self.offers_agent_switch(cx);
        let session_live = self.session_takes_picks(picker, cx);
        let client = self.client.read(cx);
        let no_accounts = AgentAccounts::default();
        let mut targets = Vec::new();
        for (agent_id, agent_name) in installed {
            if !offers_all && self.agent_id.as_ref() != Some(&agent_id) {
                continue;
            }
            let accounts = client.agent_accounts(&agent_id).unwrap_or(&no_accounts);
            let entries = account_entries(accounts);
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
                vec![account_entry(accounts, account)]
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
                    color: entry.color,
                    working,
                    is_current: shown.as_ref() == Some(&(agent_id.clone(), account)),
                    has_session: session_live
                        && session.as_ref() == Some(&(agent_id.clone(), account)),
                    multi_account,
                    is_new_thread_account: account == accounts.new_thread_account(),
                });
            }
        }
        targets
    }

    /// The terminals the cascade's rail offers after the agents (design/skills-sharing
    /// topic 4 A): the plain terminal and each installed CLI agent's accounts. Only on a
    /// project draft — a chat's or a workspaces pane's draft, or a sent thread, can't become
    /// a terminal.
    pub(super) fn picker_terminals(&self, picker: PickerFor, cx: &App) -> Vec<TerminalTab> {
        if picker != PickerFor::NewThread || self.in_workspaces(cx) {
            return Vec::new();
        }
        if self
            .current_project(cx)
            .is_none_or(|project| project.project == projects::ProjectId::CHATS)
        {
            return Vec::new();
        }
        let client = self.client.read(cx);
        let registry = self.registry.read(cx);
        let mut tabs = vec![TerminalTab {
            agent_id: None,
            name: "Terminal".into(),
            accounts: Vec::new(),
        }];
        for agent in registry.agents() {
            if !agent.supports_current_platform()
                || !matches!(
                    registry.install_state(agent.id()),
                    InstallState::Installed { .. }
                )
            {
                continue;
            }
            if agent
                .accounts
                .as_ref()
                .and_then(|support| support.cli.as_ref())
                .is_none()
            {
                continue;
            }
            let Some(accounts) = client.agent_accounts(agent.id()) else {
                continue;
            };
            let accounts: Vec<TerminalAccount> = account_entries(accounts)
                .into_iter()
                .filter_map(|entry| {
                    Some(TerminalAccount {
                        account: entry.account?,
                        name: entry.name,
                        color: entry.color,
                    })
                })
                .collect();
            if accounts.is_empty() {
                continue;
            }
            tabs.push(TerminalTab {
                agent_id: Some(agent.id().clone()),
                // Claude's CLI is Claude Code; every other agent's is its own name.
                name: if agent.id().0 == "claude-acp" {
                    "Claude Code".into()
                } else {
                    agent.name().clone()
                },
                accounts,
            });
        }
        tabs
    }

    /// The open picker's targets, again: what's picked in it moves the thread to another
    /// agent or account, or a turn's end starts the one it waited for.
    pub(super) fn sync_open_model_picker(&mut self, cx: &mut Context<Self>) {
        let open = self.open_model_picker.borrow().clone();
        let Some((picker, menu)) = open else {
            return;
        };
        let Some(menu) = menu.upgrade() else {
            self.open_model_picker.borrow_mut().take();
            return;
        };
        let targets = self.model_picker_targets(picker, cx);
        menu.update(cx, |menu, cx| menu.set_targets(targets, cx));
    }

    /// The global favorites resolved against `targets`, reading the data only of the
    /// targets a favorite names the agent of, with that data by target.
    fn favorite_entries(
        &self,
        targets: &[PickerTarget],
        cx: &App,
    ) -> (Vec<FavoriteEntry>, Vec<Option<TargetData>>) {
        let favorites = &AppSettingsStore::global(cx)
            .read(cx)
            .settings()
            .favorite_models;
        let data: Vec<Option<TargetData>> = targets
            .iter()
            .map(|target| {
                favorites
                    .iter()
                    .any(|favorite| favorite.agent_id == target.agent_id)
                    .then(|| TargetData::read(target, &self.thread, &self.client, cx))
            })
            .collect();
        let entries = resolve_favorite_entries(targets, favorites, |target| {
            data.get(target)
                .and_then(Option::as_ref)
                .map(|data| data.models.as_slice())
        });
        (entries, data)
    }

    /// Sends an explicit model/effort pick to the session that is already on its target,
    /// leaving out what it has already: setting it again would only ask the agent again.
    fn set_session_choices(&mut self, choices: ModelChoices, cx: &mut Context<Self>) {
        self.thread.update(cx, |thread, cx| {
            for (config_id, value) in choices {
                let config_id = acp::SessionConfigId::new(config_id);
                let value = acp::SessionConfigOptionValue::value_id(value);
                if !has_value(thread.config_options(), &config_id, &value) {
                    thread.set_config_option(config_id, value, cx);
                }
            }
        });
    }

    /// Whether picks for the composer's own agent and account go to its session: a sent
    /// thread's always; a draft's once its session has opened, so a model of the draft's
    /// own agent is only a model, not the draft made again.
    fn session_takes_picks(&self, picker: PickerFor, cx: &App) -> bool {
        picker == PickerFor::SentThread || !self.thread.read(cx).config_options().is_empty()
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
        if on_session && self.session_takes_picks(picker, cx) {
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
            // Another agent or account, or the draft's own before its session opens: the
            // draft is made again with the pick, which the create request carries into
            // whichever session answers first.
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
        let (entries, data) = self.favorite_entries(&targets, cx);
        if entries.is_empty() {
            cx.propagate();
            return;
        }
        let target_data = |target: usize| data.get(target).and_then(Option::as_ref);
        let index = match index {
            Some(index) => index,
            None => {
                let current_target = self.shown_agent(cx).and_then(|shown| {
                    targets
                        .iter()
                        .position(|target| target.agent_id == shown.0 && target.account == shown.1)
                });
                let current_model = current_target
                    .and_then(target_data)
                    .and_then(|data| data.current_model.as_ref());
                entries
                    .iter()
                    .position(|entry| {
                        Some(entry.target) == current_target && current_model == Some(&entry.value)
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
        let Some(model_option) =
            target_data(entry.target).and_then(|data| data.model_option.clone())
        else {
            return;
        };
        self.pick_model_target(
            picker,
            target,
            vec![(model_option.0.to_string(), entry.value.0.to_string())],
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
