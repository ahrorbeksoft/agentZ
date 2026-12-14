//! Which agents there are and how one is started: the registry's and custom agents, the
//! command that runs an agent on an agentZ account, and the agent started only to log in.

use agent_client_protocol::v1::schema as acp;
use agent_thread::AgentThread;
use agentz_protocol::ConnectionId;
use agentz_protocol::accounts::AccountId;
use agentz_protocol::agents::{
    AgentId, AgentListing, InstallState, RegistryAgentMetadata, RegistrySnapshot,
};
use anyhow::{Context as _, Result};
use futures::FutureExt as _;
use gpui_shared_string::SharedString;
use registry::CommandFuture;
use util::ResultExt as _;

use crate::accounts::{self};
use crate::browser;

use super::{ClientId, Input, LoginSession, Server, custom_agents};

/// How long an agent waits for its synced account's source to answer before it starts on
/// the login it has.
const PULL_WAIT: std::time::Duration = std::time::Duration::from_secs(15);

impl Server {
    /// The registry's agents, then the custom ones, which count as installed. A custom agent
    /// with a registry agent's id replaces it, as it does when the agent is started
    /// ([`Self::agent_command`]): listed twice, lookups by id found the registry's copy first.
    pub(super) fn registry_snapshot(&self) -> RegistrySnapshot {
        let mut snapshot = self.registry.snapshot();
        snapshot
            .agents
            .retain(|listing| !self.custom_agents.contains_key(listing.id()));
        snapshot
            .agents
            .extend(self.custom_agents.iter().map(|(id, agent)| {
                let version: SharedString = custom_agents::custom_agent_version(agent).into();
                AgentListing {
                    metadata: RegistryAgentMetadata {
                        id: id.clone(),
                        name: agent.name.clone(),
                        description: "A custom agent".into(),
                        version: version.clone(),
                        repository: None,
                        website: None,
                        license_url: None,
                        icon: self.custom_agent_icon(agent),
                    },
                    supports_current_platform: true,
                    install_state: InstallState::Installed {
                        version,
                        update_available: false,
                    },
                    custom_command: Some(agent.command.clone()),
                    accounts: None,
                }
            }));
        for listing in &mut snapshot.agents {
            listing.accounts = self.account_support(&listing.metadata.id);
        }
        snapshot
    }

    pub(super) fn agent_name(&self, agent_id: &AgentId) -> SharedString {
        if let Some(agent) = self.custom_agents.get(agent_id) {
            return agent.name.clone();
        }
        self.registry
            .agent(agent_id)
            .map(|agent| agent.name().clone())
            .unwrap_or_else(|| agent_id.0.clone())
    }

    /// The command that starts the agent on an agentZ account, with its description's
    /// variables and the environment from the account's settings. The agent runs in the
    /// account's home, so each account is an agent process of its own. Never on the agent's
    /// own login ([`Self::runs_on`]). Threads opened right after launch wait for the registry
    /// to load.
    pub(super) fn agent_command(
        &mut self,
        agent_id: &AgentId,
        account: Option<AccountId>,
        when_loaded: bool,
    ) -> CommandFuture {
        let home = match self
            .runs_on(agent_id, account)
            .and_then(|account| self.account_home(agent_id, account))
        {
            Ok(home) => home,
            Err(error) => return futures::future::ready(Err(error)).boxed(),
        };
        let command = match self.custom_agents.get(agent_id) {
            Some(agent) => futures::future::ready(Ok(agent.command.clone())).boxed(),
            None if when_loaded => self.registry.command_when_loaded(agent_id),
            None => self.registry.command(agent_id),
        };
        let is_antigravity = self.is_antigravity(agent_id);
        let is_claude_agent =
            agent_id.0 == "claude-acp" && !self.custom_agents.contains_key(agent_id);
        let env = self.account_settings(agent_id, account).env;
        // Its Network exit's route, which its logins and usage reads run with too.
        let proxy = match self.account_proxy_url(agent_id, account) {
            Ok(proxy) => proxy,
            Err(error) => return futures::future::ready(Err(error)).boxed(),
        };
        let acp_v2 = self.acp_v2;
        let token_variable = self.synced_token_variable(agent_id, account);
        let pulled = account.and_then(|account| self.pull_before_start(agent_id, account));
        async move {
            // A synced account starts on the source's latest login, if it answers in time.
            if let Some(pulled) = pulled {
                tokio::time::timeout(PULL_WAIT, pulled).await.ok();
            }
            let mut command = command.await?;
            let (description, home) = home;
            std::fs::create_dir_all(&home)
                .with_context(|| format!("creating {}", home.display()))?;
            // Without them the agent still runs, but the tools it runs miss their config.
            description
                .link_shared_folders(&home)
                .context("linking the user's folders into the account's home")
                .log_err();
            let key = accounts::stored_key(&home)?;
            description.apply(&mut command, env, &home, key, acp_v2);
            if let Some(proxy) = &proxy {
                command
                    .env
                    .extend(crate::exit_route::proxy_variables(proxy));
            }
            // A synced Claude account runs on its source's long-lived token: the one login
            // variable not stripped for it.
            if let Some(variable) = token_variable
                && let Some(token) = accounts::synced_token(&home)?
            {
                command.env_remove.retain(|removed| *removed != variable);
                command.env.insert(variable, token);
            }
            if is_antigravity {
                accounts::prepare_antigravity(&mut command, &home);
            }
            if is_claude_agent {
                crate::claude_steering::steer_through_proxy(&mut command);
            }
            Ok(command)
        }
        .boxed()
    }

    /// Whether the agent is the registry's Antigravity, which `agy acp` runs.
    pub(super) fn is_antigravity(&self, agent_id: &AgentId) -> bool {
        agent_id.0 == "antigravity-acp" && !self.custom_agents.contains_key(agent_id)
    }

    /// Tells a thread of the agent how it logs in where it differs from what the agent says:
    /// with its key login's key, and Antigravity's Google login through its terminal login.
    pub(super) fn set_login_methods(
        &self,
        thread: &mut AgentThread,
        agent_id: &AgentId,
        account: Option<AccountId>,
    ) {
        if let Some(key_login) = self.key_login(agent_id, account) {
            thread.set_key_method(acp::AuthMethodId::new(key_login.method));
        }
        if self.is_antigravity(agent_id) {
            thread.set_terminal_login(
                acp::AuthMethodId::new(accounts::ANTIGRAVITY_GOOGLE_LOGIN),
                acp::AuthMethodId::new(accounts::ANTIGRAVITY_TERMINAL_LOGIN),
            );
        }
    }

    /// Why a thread of the agent on `account` is only kept to read, if it is: agentZ won't
    /// start its agent there ([`Self::runs_on`]), so it shows its conversation and takes no
    /// messages.
    pub(super) fn kept_to_read(
        &self,
        agent_id: &AgentId,
        account: Option<AccountId>,
        is_draft: bool,
    ) -> Option<String> {
        let error = self.runs_on(agent_id, account).err()?;
        Some(match account {
            None if !is_draft && self.account_description(agent_id).is_some() => format!(
                "This thread ran on {name}'s own login, which agentZ no longer uses, so it's \
                kept to read. Start a new thread to go on with {name}.",
                name = self.agent_name(agent_id)
            ),
            None if !is_draft => format!("{error:#} This thread is kept to read."),
            _ => format!("{error:#}"),
        })
    }

    /// The agentZ account the agent may run on. agentZ keeps every login itself (the user's
    /// word of December 8, 2026): it never runs an agent on its own login, which its CLI
    /// shares and agentZ can't tell apart from the user's, nor an agent it can't keep
    /// accounts for.
    pub(super) fn runs_on(
        &self,
        agent_id: &AgentId,
        account: Option<AccountId>,
    ) -> Result<AccountId> {
        let name = self.agent_name(agent_id);
        anyhow::ensure!(
            self.account_description(agent_id).is_some(),
            "agentZ can't keep {name}'s logins itself, so it doesn't run {name}."
        );
        account.with_context(|| {
            format!(
                "agentZ runs {name} only on accounts it keeps, not on {name}'s own login. \
                Add one in Settings › Agents › {name}."
            )
        })
    }

    /// Starts the agent on the account to log in or out, and opens an empty session to learn
    /// whether it's logged in.
    pub(super) fn open_login_session(
        &mut self,
        agent_id: AgentId,
        account: Option<AccountId>,
        owner: Option<ClientId>,
    ) -> u64 {
        let login_session_id = self.next_login_session_id;
        self.next_login_session_id += 1;
        let command = self.agent_command(&agent_id, account, false);
        let command =
            self.with_browser_programs(command, ConnectionId::LoginSession(login_session_id));
        let (mut thread, inbox) = AgentThread::start_for_login_session(
            self.runtime.clone(),
            self.agent_name(&agent_id),
            command,
            self.acp_v2,
        );
        self.set_login_methods(&mut thread, &agent_id, account);
        if matches!(
            self.login_check(&agent_id),
            crate::accounts::LoginCheck::Command(_)
        ) {
            thread.set_session_proves_login(false);
        }
        self.login_sessions.insert(
            login_session_id,
            LoginSession {
                agent_id,
                account,
                owner,
                thread,
            },
        );
        let connection = ConnectionId::LoginSession(login_session_id);
        self.forward(inbox, move |message| Input::Thread(connection, message));
        self.thread_changed(connection);
        login_session_id
    }

    /// Puts agentZ's `xdg-open` and the like first for the agent of `connection`, which ask the
    /// server before opening a page ([`AgentThread::open_login_page`]).
    pub(super) fn with_browser_programs(
        &self,
        command: CommandFuture,
        connection: ConnectionId,
    ) -> CommandFuture {
        let (Some(directory), Some(control)) = (&self.browser_programs, &self.agent_control) else {
            return command;
        };
        let directory = directory.clone();
        let socket = control.socket.clone();
        async move {
            let mut command = command.await?;
            // Read once the command is ready, which waits for the login shell's environment.
            let path = command
                .env
                .get("PATH")
                .cloned()
                .or_else(|| std::env::var("PATH").ok());
            command
                .env
                .extend(browser::agent_env(&directory, connection, path.as_deref()));
            command.env.insert(
                "AGENTZ_SOCKET".to_string(),
                socket.to_string_lossy().into_owned(),
            );
            Ok(command)
        }
        .boxed()
    }
}
