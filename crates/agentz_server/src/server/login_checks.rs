//! Whether each account is logged in: from its threads and login sessions, or from the check
//! its agent's description names (an empty session, or the agent's own status command).

use agentz_protocol::ConnectionId;
use agentz_protocol::accounts::AccountId;
use agentz_protocol::agents::AgentId;
use agentz_protocol::thread::ConnectionStatus;
use anyhow::Context as _;
use projects::{ThreadId, TurnFailure};
use util::ResultExt as _;

use super::Server;
use crate::accounts::{LoginCheck, StatusCommand};

impl Server {
    /// Agents without a description have their sessions tell.
    pub(super) fn login_check(&self, agent_id: &AgentId) -> LoginCheck {
        self.account_description(agent_id)
            .map(|description| description.login_check)
            .unwrap_or_default()
    }

    /// Where sessions open logged out too, a login session's own session doesn't tell, so the
    /// status command runs as the login session opens or checks again.
    pub(super) fn check_login_session_with_command(&mut self, login_session_id: u64) {
        let Some(login_session) = self.login_sessions.get(&login_session_id) else {
            return;
        };
        let (agent_id, account) = (login_session.agent_id.clone(), login_session.account);
        if let LoginCheck::Command(status) = self.login_check(&agent_id) {
            self.run_status_command(&agent_id, account, status);
        }
    }

    /// Records what a thread or login session on the account found. A session that opened
    /// says it's logged in, unless the agent's sessions open logged out too: then only the
    /// agent's own report counts, and a login or logout is checked with its status command.
    pub(super) fn thread_login_changed(
        &mut self,
        agent_id: &AgentId,
        account: Option<AccountId>,
        logged_in: Option<bool>,
        logged_in_or_out: bool,
        reported_login: Option<bool>,
    ) {
        // This runs for every message an agent sends.
        let recorded = self
            .accounts
            .all()
            .get(agent_id)
            .and_then(|accounts| accounts.logged_in(account));
        if !logged_in_or_out
            && reported_login.is_none()
            && logged_in.is_none_or(|logged_in| recorded == Some(logged_in))
        {
            return;
        }
        let found = match self.login_check(agent_id) {
            LoginCheck::Session => logged_in,
            LoginCheck::Command(status) => {
                if logged_in_or_out {
                    self.run_status_command(agent_id, account, status);
                }
                reported_login
            }
        };
        if let Some(logged_in) = found {
            self.record_login(agent_id, account, logged_in);
        }
    }

    /// Keeps what a check found of the account's login.
    fn record_login(&mut self, agent_id: &AgentId, account: Option<AccountId>, logged_in: bool) {
        self.accounts.update(agent_id, |accounts| {
            accounts.set_logged_in(account, logged_in)
        });
        if !logged_in {
            self.synced_login_refused(agent_id, account);
        }
    }

    /// The account is logged in again, in `found_by`'s thread, in Settings or outside agentZ.
    /// Its open threads that wait for a login start their agent again, which sends the message
    /// that didn't go for want of it; the others stop saying that they need one.
    pub(super) fn account_logged_in(
        &mut self,
        agent_id: &AgentId,
        account: Option<AccountId>,
        found_by: Option<ConnectionId>,
    ) {
        let on_account: Vec<(ThreadId, bool)> = self
            .projects
            .threads()
            .iter()
            .filter(|thread| {
                thread.agent_id.as_deref() == Some(&*agent_id.0) && thread.account == account
            })
            .map(|thread| (thread.id, thread.failure == Some(TurnFailure::LoginNeeded)))
            .collect();
        for (thread_id, needed_login) in on_account {
            let connection = ConnectionId::Thread(thread_id);
            match self.threads.get(&thread_id).map(|thread| thread.status()) {
                Some(ConnectionStatus::AuthRequired) if found_by != Some(connection) => {
                    // Its agent still takes itself for logged out, and says so of the account
                    // though a session opens: a new one reads the login there is now.
                    let waits = self.threads.get(&thread_id).is_some_and(|thread| {
                        thread.state.logged_in == Some(false)
                            && !thread.is_authenticating()
                            && !thread.runs_in_parent()
                    });
                    if waits {
                        self.restart_agent_from_account(thread_id).log_err();
                    }
                }
                Some(ConnectionStatus::Ready) | None if needed_login => {
                    self.projects.set_thread_failure(thread_id, None);
                }
                // Starting, it tells itself what came of it.
                _ => {}
            }
        }
    }

    fn run_status_command(
        &mut self,
        agent_id: &AgentId,
        account: Option<AccountId>,
        status: StatusCommand,
    ) {
        let key = (agent_id.clone(), account);
        let generation = {
            let entry = self.login_check_generations.entry(key.clone()).or_insert(0);
            *entry += 1;
            *entry
        };
        let command = self.agent_command(agent_id, account, true);
        let checked = async move { status.run(command.await?).await };
        let agent_id = agent_id.clone();
        self.spawn_then(checked, move |server, logged_in| {
            if server.login_check_generations.get(&key).copied() != Some(generation) {
                return;
            }
            let Some(logged_in) = logged_in
                .with_context(|| format!("checking {agent_id}'s login"))
                .log_err()
            else {
                return;
            };
            let is_back =
                logged_in && server.accounts.get(&agent_id).logged_in(account) != Some(true);
            server.record_login(&agent_id, account, logged_in);
            if is_back {
                server.account_logged_in(&agent_id, account, None);
            }
            let connections: Vec<agentz_protocol::ConnectionId> = server
                .login_sessions
                .iter_mut()
                .filter(|(_, session)| session.agent_id == agent_id && session.account == account)
                .map(|(&id, session)| {
                    session.thread.set_logged_in_from_check(logged_in);
                    agentz_protocol::ConnectionId::LoginSession(id)
                })
                .collect();
            for connection in connections {
                server.thread_changed(connection);
            }
        });
    }
}
