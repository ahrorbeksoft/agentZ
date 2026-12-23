//! The app's copies of what the server keeps for the machine: agents' settings and
//! accounts, skills, MCP servers, thread titles, storage, artifacts and the Workspaces
//! view's spaces, and the threads and terminals open on it.

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use agentz_protocol::accounts::{AccountId, AgentAccount, AgentAccounts, SharedAccountSection};
use agentz_protocol::agents::{AgentId, AgentSettings};
use agentz_protocol::artifacts::{ArtifactId, Artifacts, PageTheme};
use agentz_protocol::instructions::Instructions;
use agentz_protocol::layout::PaneId;
use agentz_protocol::mcp_servers::McpServer;
use agentz_protocol::models::ModelPreferences;
use agentz_protocol::skills::Skill;
use agentz_protocol::spaces::{Pane, PaneAgentState, PaneContent, SpacesSnapshot};
use agentz_protocol::storage::{CleanupRules, Storage, StorageCache};
use agentz_protocol::terminal::TerminalKey;
use agentz_protocol::title_generation::{TitleGeneration, TitleGenerationState};
use agentz_protocol::{
    AgentSettingsChange, ConnectionId, MachineIcon, MachineKind, Request, Response,
};
use anyhow::Result;
use gpui::{App, AppContext as _, Context, Entity, Task, WeakEntity};
use projects::ThreadId;
use util::ResultExt as _;

use crate::project_store::ThreadStatus;
use crate::terminal_entity::Terminal;
use crate::thread_entity::AgentThread;

use super::{ServerClient, ServerClientEvent};

impl ServerClient {
    pub fn agent_settings(&self, agent_id: &str) -> AgentSettings {
        self.agent_settings
            .get(&AgentId::new(agent_id.to_string()))
            .cloned()
            .unwrap_or_default()
    }

    /// What the account runs with: its settings, `None` being the External account, whose
    /// are the agent's, with Shared's Environment and defaults where it uses them.
    pub fn account_settings(
        &self,
        agent_id: &AgentId,
        account: Option<AccountId>,
    ) -> AgentSettings {
        let accounts = self.accounts.get(agent_id);
        let own = match account {
            None => self.agent_settings(&agent_id.0),
            Some(id) => accounts
                .and_then(|accounts| accounts.account(id))
                .map(|account| account.settings.clone())
                .unwrap_or_default(),
        };
        match accounts {
            Some(accounts) => accounts.with_shared(account, own),
            None => own,
        }
    }

    /// Asks the server to change what the agent's accounts share, as
    /// [`Self::update_account_settings`] changes an account's.
    pub fn update_shared_account_settings(
        &mut self,
        agent_id: &AgentId,
        change: impl FnOnce(&mut AgentSettings),
        cx: &mut Context<Self>,
    ) {
        let Some(shared) = self
            .accounts
            .get(agent_id)
            .and_then(|accounts| accounts.shared.as_ref())
        else {
            return;
        };
        let previous = shared.to_settings();
        let mut settings = previous.clone();
        change(&mut settings);
        for change in agent_settings_changes(&previous, &settings) {
            self.send(
                Request::UpdateSharedAccountSettings {
                    agent_id: agent_id.clone(),
                    change,
                },
                cx,
            );
        }
    }

    /// The account's "Use shared settings" on its Defaults or Environment tab.
    pub fn use_shared_account_settings(
        &self,
        agent_id: &AgentId,
        account: Option<AccountId>,
        section: SharedAccountSection,
        on: bool,
        cx: &App,
    ) {
        self.send(
            Request::UseSharedAccountSettings {
                agent_id: agent_id.clone(),
                account,
                section,
                on,
            },
            cx,
        );
    }

    /// Asks the server to change the account's settings (`None` being the External account's),
    /// Shared's Environment or defaults while it uses them. The copy here follows when the
    /// server says so. The options and modes an agent offers are the server's to remember, so
    /// changes to them are ignored.
    pub fn update_account_settings(
        &mut self,
        agent_id: &AgentId,
        account: Option<AccountId>,
        change: impl FnOnce(&mut AgentSettings),
        cx: &mut Context<Self>,
    ) {
        let previous = self.account_settings(agent_id, account);
        let mut settings = previous.clone();
        change(&mut settings);
        for change in agent_settings_changes(&previous, &settings) {
            self.send(
                Request::UpdateAgentSettings {
                    agent_id: agent_id.clone(),
                    account,
                    change,
                },
                cx,
            );
        }
    }

    pub(super) fn set_agent_settings(
        &mut self,
        agents: BTreeMap<AgentId, AgentSettings>,
        cx: &mut Context<Self>,
    ) {
        if agents != self.agent_settings {
            self.agent_settings = agents;
            self.settings_revision += 1;
            cx.notify();
        }
    }

    /// The agent's accounts. An agent with none of agentZ's has only the External one.
    pub fn accounts(&self, agent_id: &AgentId) -> AgentAccounts {
        self.accounts.get(agent_id).cloned().unwrap_or_default()
    }

    /// The agent's accounts, borrowed: [`Self::accounts`] without cloning every account's
    /// settings. `None` while it has none.
    pub fn agent_accounts(&self, agent_id: &AgentId) -> Option<&AgentAccounts> {
        self.accounts.get(agent_id)
    }

    /// The account's own model preferences, if it keeps its own
    /// ([`AgentSettings::models`]), borrowed.
    pub fn own_model_preferences(
        &self,
        agent_id: &AgentId,
        account: Option<AccountId>,
    ) -> Option<&ModelPreferences> {
        let settings = match account {
            None => self.agent_settings.get(agent_id),
            Some(id) => self
                .accounts
                .get(agent_id)
                .and_then(|accounts| accounts.account(id))
                .map(|account| &account.settings),
        };
        settings?.models.as_ref()
    }

    /// Raised whenever agents' settings or accounts change.
    pub fn settings_revision(&self) -> u64 {
        self.settings_revision
    }

    /// Every agent's accounts on the machine.
    pub fn all_accounts(&self) -> &BTreeMap<AgentId, AgentAccounts> {
        &self.accounts
    }

    /// [`AgentAccounts::thread_color`], as `#rrggbb`.
    pub fn thread_color(&self, agent_id: &AgentId, account: Option<AccountId>) -> Option<&str> {
        self.accounts.get(agent_id)?.thread_color(account)
    }

    pub(super) fn set_accounts(
        &mut self,
        accounts: BTreeMap<AgentId, AgentAccounts>,
        cx: &mut Context<Self>,
    ) {
        if accounts != self.accounts {
            self.accounts = accounts;
            self.settings_revision += 1;
            cx.notify();
        }
    }

    pub fn skills(&self) -> &[Skill] {
        &self.skills
    }

    pub(super) fn set_skills(&mut self, skills: Vec<Skill>, cx: &mut Context<Self>) {
        if skills != self.skills {
            self.skills = skills;
            cx.notify();
        }
    }

    #[cfg(test)]
    pub fn set_skills_for_test(&mut self, skills: Vec<Skill>, cx: &mut Context<Self>) {
        self.set_skills(skills, cx);
    }

    /// The machine's instructions (Settings › Instructions, design/skills-sharing topic
    /// 5 C).
    pub fn instructions(&self) -> &Instructions {
        &self.instructions
    }

    /// The accounts whose own instructions file isn't the server's to write, as
    /// [`Event::Instructions`] last named them.
    pub fn instructions_warnings(&self) -> &[AgentAccount] {
        &self.instructions_warnings
    }

    pub(super) fn set_instructions(
        &mut self,
        settings: Instructions,
        warnings: Vec<AgentAccount>,
        cx: &mut Context<Self>,
    ) {
        if settings != self.instructions || warnings != self.instructions_warnings {
            self.instructions = settings;
            self.instructions_warnings = warnings;
            cx.notify();
        }
    }

    /// Changes the machine's instructions. Shown at once; the server's answer follows.
    pub fn choose_instructions(&mut self, settings: Instructions, cx: &mut Context<Self>) {
        self.shared_instructions_sent = None;
        self.send(Request::SetInstructions(settings.clone()), cx);
        self.instructions = settings;
        cx.notify();
    }

    /// Gives a machine that follows Shared its instructions, when they differ.
    pub(crate) fn follow_shared_instructions(
        &mut self,
        settings: &Instructions,
        cx: &mut Context<Self>,
    ) {
        if self.instructions == *settings
            || self.shared_instructions_sent.as_ref() == Some(settings)
        {
            return;
        }
        self.choose_instructions(settings.clone(), cx);
        self.shared_instructions_sent = Some(settings.clone());
    }

    #[cfg(test)]
    pub fn set_instructions_for_test(
        &mut self,
        settings: Instructions,
        warnings: Vec<AgentAccount>,
        cx: &mut Context<Self>,
    ) {
        self.set_instructions(settings, warnings, cx);
    }

    pub fn mcp_servers(&self) -> &[McpServer] {
        &self.mcp_servers
    }

    pub(super) fn set_mcp_servers(&mut self, mcp_servers: Vec<McpServer>, cx: &mut Context<Self>) {
        if mcp_servers != self.mcp_servers {
            self.mcp_servers = mcp_servers;
            cx.notify();
        }
    }

    /// An accounts menu's change, shown before the server confirms it, so the open menu checks
    /// what was clicked.
    pub fn show_skill_kept_off(
        &mut self,
        name: &str,
        kept_off: Vec<AgentAccount>,
        cx: &mut Context<Self>,
    ) {
        if let Some(skill) = self.skills.iter_mut().find(|skill| skill.name == name) {
            skill.kept_off = kept_off;
            cx.notify();
        }
    }

    pub fn show_mcp_server_kept_off(
        &mut self,
        name: &str,
        kept_off: Vec<AgentAccount>,
        cx: &mut Context<Self>,
    ) {
        if let Some(server) = self
            .mcp_servers
            .iter_mut()
            .find(|server| server.name == name)
        {
            server.kept_off = kept_off;
            cx.notify();
        }
    }

    #[cfg(test)]
    pub fn set_mcp_servers_for_test(
        &mut self,
        mcp_servers: Vec<McpServer>,
        cx: &mut Context<Self>,
    ) {
        self.set_mcp_servers(mcp_servers, cx);
    }

    #[cfg(test)]
    pub fn set_agent_settings_for_test(
        &mut self,
        agents: BTreeMap<AgentId, AgentSettings>,
        cx: &mut Context<Self>,
    ) {
        self.set_agent_settings(agents, cx);
    }

    #[cfg(test)]
    pub fn set_accounts_for_test(
        &mut self,
        accounts: BTreeMap<AgentId, AgentAccounts>,
        cx: &mut Context<Self>,
    ) {
        self.set_accounts(accounts, cx);
    }

    pub fn machine_icon(&self) -> &MachineIcon {
        &self.machine_icon
    }

    pub(super) fn set_machine_icon_state(&mut self, icon: MachineIcon, cx: &mut Context<Self>) {
        if icon != self.machine_icon {
            self.machine_icon = icon;
            cx.notify();
        }
    }

    /// Whether the machine's Agent HTTPS exit listens, so accounts elsewhere can go through it.
    pub fn https_exit(&self) -> bool {
        self.https_exit
    }

    pub(super) fn set_https_exit(&mut self, on: bool, cx: &mut Context<Self>) {
        if on != self.https_exit {
            self.https_exit = on;
            cx.notify();
        }
    }

    #[cfg(test)]
    pub fn set_https_exit_for_test(&mut self, on: bool, cx: &mut Context<Self>) {
        self.set_https_exit(on, cx);
    }

    pub fn title_generation(&self) -> &TitleGenerationState {
        &self.title_generation
    }

    /// Titles the thread again from its conversation (`Request::RegenerateTitle`), as
    /// t3code's Regenerate title does; [`Self::is_regenerating_title`] till it's done.
    pub fn regenerate_title(&mut self, thread_id: ThreadId, cx: &mut Context<Self>) {
        if !self.regenerating_titles.insert(thread_id) {
            return;
        }
        cx.notify();
        let response = self.request(Request::RegenerateTitle(thread_id));
        cx.spawn(async move |this, cx| {
            response.await.log_err();
            this.update(cx, |this, cx| {
                this.regenerating_titles.remove(&thread_id);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    pub fn is_regenerating_title(&self, thread_id: ThreadId) -> bool {
        self.regenerating_titles.contains(&thread_id)
    }

    /// Whether the machine titles threads, so it can title one again.
    pub fn can_regenerate_titles(&self) -> bool {
        self.title_generation.settings.enabled
    }

    /// Changes how the machine titles threads. Shown at once; the server's answer, with the
    /// providers it found again, follows.
    pub fn choose_title_generation(&mut self, settings: TitleGeneration, cx: &mut Context<Self>) {
        self.shared_titles_sent = None;
        self.send(Request::SetTitleGeneration(settings.clone()), cx);
        self.title_generation.settings = settings;
        cx.notify();
    }

    /// Gives a machine that follows Shared its thread titles, when they differ.
    pub(crate) fn follow_shared_titles(
        &mut self,
        settings: &TitleGeneration,
        cx: &mut Context<Self>,
    ) {
        if self.title_generation.settings == *settings
            || self.shared_titles_sent.as_ref() == Some(settings)
        {
            return;
        }
        self.choose_title_generation(settings.clone(), cx);
        self.shared_titles_sent = Some(settings.clone());
    }

    pub(super) fn set_title_generation(
        &mut self,
        state: TitleGenerationState,
        cx: &mut Context<Self>,
    ) {
        if state != self.title_generation {
            self.title_generation = state;
            cx.notify();
        }
    }

    #[cfg(test)]
    pub fn set_title_generation_for_test(
        &mut self,
        state: TitleGenerationState,
        cx: &mut Context<Self>,
    ) {
        self.set_title_generation(state, cx);
    }

    pub fn storage(&self) -> &Storage {
        &self.storage
    }

    pub fn artifacts(&self) -> &Artifacts {
        &self.artifacts
    }

    pub(super) fn set_artifacts(&mut self, artifacts: Artifacts, cx: &mut Context<Self>) {
        if artifacts != self.artifacts {
            self.artifacts = artifacts;
            cx.notify();
        }
    }

    #[cfg(test)]
    pub fn set_artifacts_for_test(&mut self, artifacts: Artifacts, cx: &mut Context<Self>) {
        self.set_artifacts(artifacts, cx);
    }

    /// Deletes an artifact and its versions everywhere it shows.
    pub fn delete_artifact(&self, id: ArtifactId, cx: &App) -> Task<Result<()>> {
        let response = self.request(Request::DeleteArtifact(id));
        cx.background_spawn(async move { response.await.map(|_| ()) })
    }

    /// The app's look for this machine's pages server, when it's changed: the server writes
    /// it to disk, so it isn't sent again for every change of the machines.
    pub fn set_page_theme(&mut self, theme: &PageTheme, cx: &App) {
        if !self.is_online() || self.page_theme_sent.as_ref() == Some(theme) {
            return;
        }
        self.send(Request::SetPageTheme(theme.clone()), cx);
        self.page_theme_sent = Some(theme.clone());
    }

    /// Whether Settings › Storage shows this machine: its server measures what agentZ keeps
    /// only while it does.
    pub fn watch_storage(&mut self, watches: bool, cx: &App) {
        self.watches_storage = watches;
        self.send_storage_watch(cx);
    }

    /// Tells the server, when it's changed or the server has connected since.
    pub(super) fn send_storage_watch(&mut self, cx: &App) {
        if !self.is_online() || self.watches_storage_sent == self.watches_storage {
            return;
        }
        self.send(Request::WatchStorage(self.watches_storage), cx);
        self.watches_storage_sent = self.watches_storage;
    }

    pub(super) fn set_storage(&mut self, storage: Storage, cx: &mut Context<Self>) {
        if storage != self.storage {
            self.storage = storage;
            cx.notify();
        }
    }

    #[cfg(test)]
    pub fn set_storage_for_test(&mut self, storage: Storage, cx: &mut Context<Self>) {
        self.set_storage(storage, cx);
    }

    /// Settings › Storage's Delete or Clear for what isn't a thread or a checkout.
    pub fn clear_storage(&self, cache: StorageCache, cx: &App) -> Task<Result<()>> {
        let response = self.request(Request::ClearStorage(cache));
        cx.background_spawn(async move { response.await.map(|_| ()) })
    }

    /// Settings › Storage's cleanup rules, shown at once as the server will have them.
    pub fn set_cleanup_rules(&mut self, rules: CleanupRules, cx: &mut Context<Self>) {
        self.shared_cleanup_sent = None;
        self.storage.cleanup.rules = rules.clone();
        cx.notify();
        self.send(Request::SetCleanupRules(rules), cx);
    }

    /// Gives a machine that follows Shared its cleanup rules, when they differ.
    pub(crate) fn follow_shared_cleanup(&mut self, rules: &CleanupRules, cx: &mut Context<Self>) {
        if self.storage.cleanup.rules == *rules || self.shared_cleanup_sent.as_ref() == Some(rules)
        {
            return;
        }
        self.set_cleanup_rules(rules.clone(), cx);
        self.shared_cleanup_sent = Some(rules.clone());
    }

    /// Runs the cleanup rules now. Resolves once the run ends.
    pub fn clean_up_now(&self, cx: &App) -> Task<Result<()>> {
        let response = self.request(Request::CleanUpNow);
        cx.background_spawn(async move { response.await.map(|_| ()) })
    }

    /// Deletes the build output of the pasture at `path`, or of every pasture whose thread
    /// isn't working. Resolves to the bytes freed.
    pub fn clean_build_output(&self, path: Option<PathBuf>, cx: &App) -> Task<Result<u64>> {
        let response = self.request(Request::CleanBuildOutput(path));
        cx.background_spawn(async move {
            match response.await? {
                Response::BuildOutputCleaned(freed) => Ok(freed),
                other => Err(anyhow::anyhow!("unexpected response: {other:?}")),
            }
        })
    }

    /// Chooses the machine's icon, for every client of its server. Choosing what was
    /// detected clears the choice, as t3code's picker does, so detection keeps deciding.
    pub fn choose_machine_icon(&self, kind: MachineKind, cx: &App) {
        let detected = self
            .machine_icon
            .detected
            .clone()
            .unwrap_or(MachineKind::Server);
        let choice = (kind != detected).then_some(kind);
        self.send(Request::SetMachineIcon(choice), cx);
    }

    pub fn spaces(&self) -> &SpacesSnapshot {
        &self.spaces
    }

    pub(super) fn set_spaces(&mut self, spaces: SpacesSnapshot, cx: &mut Context<Self>) {
        if spaces == self.spaces {
            return;
        }
        let previous: BTreeMap<PaneId, Option<PaneAgentState>> = panes(&self.spaces)
            .map(|pane| (pane.id, pane_agent_state(pane)))
            .collect();
        let mut live = BTreeSet::new();
        for pane in panes(&spaces) {
            live.insert(pane.id);
            // Only a pane seen before can change, so the first spaces after connecting are
            // no news.
            let Some(&was) = previous.get(&pane.id) else {
                continue;
            };
            let state = pane_agent_state(pane);
            match state {
                Some(PaneAgentState::Idle) if was == Some(PaneAgentState::Working) => {
                    self.unseen_panes.insert(pane.id);
                    cx.emit(ServerClientEvent::PaneNeedsAttention(
                        pane.id,
                        ThreadStatus::Completed,
                    ));
                }
                Some(PaneAgentState::Idle) => {}
                _ => {
                    self.unseen_panes.remove(&pane.id);
                }
            }
            // herdr's request sound: every time it becomes blocked.
            if state == Some(PaneAgentState::Blocked) && was != state {
                cx.emit(ServerClientEvent::PaneNeedsAttention(
                    pane.id,
                    ThreadStatus::PendingApproval,
                ));
            }
        }
        self.unseen_panes.retain(|pane| live.contains(pane));
        self.spaces = spaces;
        cx.notify();
    }

    /// A terminal pane's agent's state, as a thread's: blocked, working, or finished and not yet
    /// shown.
    pub fn pane_agent_status(&self, pane: &Pane) -> Option<ThreadStatus> {
        match pane_agent_state(pane)? {
            PaneAgentState::Blocked => Some(ThreadStatus::PendingApproval),
            PaneAgentState::Working => Some(ThreadStatus::Working),
            PaneAgentState::Idle => self
                .unseen_panes
                .contains(&pane.id)
                .then_some(ThreadStatus::Completed),
            PaneAgentState::Unknown => None,
        }
    }

    /// A view showed the pane, so its agent's finish has been seen.
    pub fn mark_pane_seen(&mut self, pane: PaneId, cx: &mut Context<Self>) {
        if self.unseen_panes.remove(&pane) {
            cx.notify();
        }
    }

    /// The thread's copy, if a view still holds it.
    pub(crate) fn thread(&self, connection: ConnectionId) -> Option<Entity<AgentThread>> {
        self.threads.get(&connection)?.upgrade()
    }

    pub(crate) fn register_thread(
        &mut self,
        connection: ConnectionId,
        thread: WeakEntity<AgentThread>,
    ) {
        self.threads.retain(|_, thread| thread.upgrade().is_some());
        self.threads.insert(connection, thread);
        self.local_copy_opened(connection);
    }

    /// The terminal's copy, if a view still holds it.
    pub(crate) fn terminal(&self, key: &TerminalKey) -> Option<Entity<Terminal>> {
        self.terminals.get(key)?.upgrade()
    }

    pub(crate) fn register_terminal(&mut self, key: TerminalKey, terminal: WeakEntity<Terminal>) {
        self.terminals
            .retain(|_, terminal| terminal.upgrade().is_some());
        self.terminals.insert(key, terminal);
    }
}

fn agent_settings_changes(
    previous: &AgentSettings,
    settings: &AgentSettings,
) -> Vec<AgentSettingsChange> {
    let mut changes = Vec::new();
    if settings.env != previous.env {
        changes.push(AgentSettingsChange::SetEnv(settings.env.clone()));
    }
    if settings.login_method != previous.login_method {
        changes.push(AgentSettingsChange::SetLoginMethod(
            settings.login_method.clone(),
        ));
    }
    if settings.default_mode != previous.default_mode {
        changes.push(AgentSettingsChange::SetDefaultMode(
            settings.default_mode.clone(),
        ));
    }
    if settings.models != previous.models {
        changes.push(AgentSettingsChange::SetModels(settings.models.clone()));
    }
    if settings.default_fusion != previous.default_fusion {
        changes.push(AgentSettingsChange::SetDefaultFusion(
            settings.default_fusion.clone(),
        ));
    }
    // Remembered sidekicks are the server's own learning: the app only forgets them.
    for lead in previous.fusion_sidekicks.keys() {
        if !settings.fusion_sidekicks.contains_key(lead) {
            changes.push(AgentSettingsChange::ForgetFusionSidekick(lead.clone()));
        }
    }
    let config_ids: BTreeSet<&String> = previous
        .default_config_options
        .keys()
        .chain(settings.default_config_options.keys())
        .collect();
    for config_id in config_ids {
        let value = settings.default_config_options.get(config_id);
        if value != previous.default_config_options.get(config_id) {
            changes.push(AgentSettingsChange::SetDefaultConfigOption {
                config_id: config_id.clone(),
                value: value.cloned(),
            });
        }
    }
    let last_config_ids: BTreeSet<&String> = previous
        .last_config_options
        .keys()
        .chain(settings.last_config_options.keys())
        .collect();
    for config_id in last_config_ids {
        let value = settings.last_config_options.get(config_id);
        if value != previous.last_config_options.get(config_id) {
            changes.push(AgentSettingsChange::SetLastConfigOption {
                config_id: config_id.clone(),
                value: value.cloned(),
            });
        }
    }
    changes
}

pub(super) fn panes(spaces: &SpacesSnapshot) -> impl Iterator<Item = &Pane> {
    spaces
        .spaces
        .iter()
        .flat_map(|space| &space.tabs)
        .flat_map(|tab| &tab.panes)
}

/// The state of the agent CLI a terminal pane runs, if any.
fn pane_agent_state(pane: &Pane) -> Option<PaneAgentState> {
    match &pane.content {
        PaneContent::Terminal(_) => Some(pane.agent.as_ref()?.state),
        PaneContent::Thread(_)
        | PaneContent::RemoteThread(_)
        | PaneContent::File(_)
        | PaneContent::Changes(_)
        | PaneContent::DrawerTerminal(_)
        | PaneContent::Empty
        | PaneContent::Unknown(_) => None,
    }
}
