//! Importing the conversations agents keep (ACP's `session/list`) as threads, as Zed's thread
//! import does, and deleting them from the agent's history with their threads
//! (`session/delete`), as Zed's archive view does.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use agent_client_protocol::v1::schema as acp;
use agent_thread::{SessionDeletion, SessionListing};
use agentz_protocol::Response;
use agentz_protocol::accounts::AccountId;
use agentz_protocol::agents::{AgentId, AgentSession, AgentSessions};
use anyhow::{Context as _, Result};
use projects::{ImportedSession, Thread, ThreadId};
use util::ResultExt as _;

use super::{ClientId, Server, thread_title_from_prompt};

/// What an imported thread is called when its agent gave the session no title.
const UNTITLED_SESSION_TITLE: &str = "Imported thread";

impl Server {
    pub(super) fn list_agent_sessions(
        &mut self,
        client: ClientId,
        id: u64,
        agent_id: AgentId,
        account: Option<AccountId>,
    ) {
        let command = self.agent_command(&agent_id, account, true);
        let acp_v2 = self.acp_v2;
        self.spawn_then(
            async move {
                let listing = agent_thread::list_sessions(command, acp_v2).await?;
                // Projects' folders are canonical, and agents may report `/tmp` for
                // `/private/tmp`.
                Ok(match listing {
                    SessionListing::Listed(sessions) => {
                        let sessions = sessions
                            .into_iter()
                            .map(|session| (canonical(&session.cwd), session))
                            .collect::<Vec<_>>();
                        Listing::Listed(sessions)
                    }
                    SessionListing::Unsupported => Listing::Unsupported,
                    SessionListing::LoggedOut => Listing::LoggedOut,
                })
            },
            move |server, listing: Result<Listing>| {
                let sessions =
                    listing.map(|listing| server.agent_sessions(&agent_id, account, listing));
                server.respond(client, id, sessions.map(Response::AgentSessions));
            },
        );
    }

    fn agent_sessions(
        &self,
        agent_id: &AgentId,
        account: Option<AccountId>,
        listing: Listing,
    ) -> AgentSessions {
        let sessions = match listing {
            Listing::Listed(sessions) => sessions,
            Listing::Unsupported => return AgentSessions::Unsupported,
            Listing::LoggedOut => return AgentSessions::LoggedOut,
        };
        AgentSessions::Listed(
            sessions
                .into_iter()
                .map(|(folder, session)| {
                    let session_id = session.session_id.0.to_string();
                    let (project_id, workspace) = match self.projects.folder_owner(&folder) {
                        Some((project_id, workspace)) => (Some(project_id), workspace),
                        None => (None, None),
                    };
                    AgentSession {
                        project_id,
                        workspace,
                        thread_id: self.projects.thread_for_session(
                            &agent_id.0,
                            account,
                            &session_id,
                        ),
                        updated_at: session.updated_at.as_deref().and_then(parse_timestamp),
                        title: session.title.filter(|title| !title.trim().is_empty()),
                        cwd: session.cwd,
                        session_id,
                    }
                })
                .collect(),
        )
    }

    pub(super) fn import_agent_sessions(
        &mut self,
        agent_id: AgentId,
        account: Option<AccountId>,
        sessions: Vec<AgentSession>,
        archived: bool,
    ) -> Result<Response> {
        if let Some(id) = account {
            self.accounts
                .get(&agent_id)
                .account(id)
                .context("the account was removed")?;
        }
        let mut imported = Vec::new();
        for session in sessions {
            if self
                .projects
                .thread_for_session(&agent_id.0, account, &session.session_id)
                .is_some()
            {
                continue;
            }
            let Some((project_id, workspace)) =
                self.projects.folder_owner(&canonical(&session.cwd))
            else {
                continue;
            };
            let title = session
                .title
                .as_deref()
                .map(thread_title_from_prompt)
                .filter(|title| !title.is_empty())
                .unwrap_or_else(|| UNTITLED_SESSION_TITLE.to_string());
            if let Some(thread_id) = self.projects.add_imported_thread(ImportedSession {
                project_id,
                workspace,
                agent_id: agent_id.0.to_string(),
                account,
                session_id: session.session_id,
                title,
                updated_at: session.updated_at,
                archived,
            }) {
                imported.push(thread_id);
            }
        }
        Ok(Response::ThreadsImported(imported))
    }
}

impl Server {
    /// Asks the agents of threads about to be deleted to delete their sessions too, so they
    /// don't come back among the sessions to import: each session the thread made or loaded
    /// ([`Thread::session_id`], [`Thread::other_sessions`]), on the account it ran on. An
    /// agent's own subagent's session is the agent's, as Zed leaves it, and a session a thread
    /// that stays still has (a fork's source's) stays. Threads on an agent's own login are only
    /// kept to read, and agentZ doesn't run an agent on it.
    pub(super) fn delete_agent_sessions(&mut self, deleted: &[ThreadId]) {
        let deleted: BTreeSet<ThreadId> = deleted.iter().copied().collect();
        let kept: BTreeSet<(&str, AccountId, &str)> = self
            .projects
            .threads()
            .iter()
            .filter(|thread| !deleted.contains(&thread.id))
            .flat_map(thread_sessions)
            .collect();
        let mut sessions: BTreeMap<(String, AccountId), BTreeSet<String>> = BTreeMap::new();
        for thread in self.projects.threads() {
            if !deleted.contains(&thread.id)
                || thread
                    .task
                    .as_ref()
                    .is_some_and(|task| task.is_agents_own())
            {
                continue;
            }
            for session in thread_sessions(thread) {
                if !kept.contains(&session) {
                    let (agent_id, account, session_id) = session;
                    sessions
                        .entry((agent_id.to_string(), account))
                        .or_default()
                        .insert(session_id.to_string());
                }
            }
        }
        for ((agent_id, account), session_ids) in sessions {
            let agent_id = AgentId::new(agent_id);
            if self.runs_on(&agent_id, Some(account)).is_err() {
                continue;
            }
            let command = self.agent_command(&agent_id, Some(account), true);
            let session_ids = session_ids.into_iter().map(acp::SessionId::new).collect();
            let acp_v2 = self.acp_v2;
            self.runtime.spawn(async move {
                let deletion = agent_thread::delete_sessions(command, acp_v2, session_ids)
                    .await
                    .with_context(|| {
                        format!("deleting {}'s sessions of deleted threads", agent_id.0)
                    })
                    .log_err();
                if deletion == Some(SessionDeletion::Unsupported) {
                    log::debug!("{} doesn't delete sessions", agent_id.0);
                }
            });
        }
    }
}

/// The agents' sessions a thread made or loaded, on agentZ's accounts.
fn thread_sessions(thread: &Thread) -> impl Iterator<Item = (&str, AccountId, &str)> {
    let current = match (&thread.agent_id, thread.account, &thread.session_id) {
        (Some(agent_id), Some(account), Some(session_id)) => {
            Some((agent_id.as_str(), account, session_id.as_str()))
        }
        _ => None,
    };
    current
        .into_iter()
        .chain(thread.other_sessions.iter().filter_map(|session| {
            Some((
                session.agent_id.as_str(),
                session.account?,
                session.session_id.as_str(),
            ))
        }))
}

/// An agent's listing, with each session's folder made canonical.
enum Listing {
    Listed(Vec<(PathBuf, agent_client_protocol::v1::schema::SessionInfo)>),
    Unsupported,
    LoggedOut,
}

fn canonical(folder: &Path) -> PathBuf {
    std::fs::canonicalize(folder).unwrap_or_else(|_| folder.to_path_buf())
}

/// ACP's `updatedAt` is ISO 8601.
fn parse_timestamp(timestamp: &str) -> Option<SystemTime> {
    chrono::DateTime::parse_from_rfc3339(timestamp)
        .ok()
        .map(SystemTime::from)
}
