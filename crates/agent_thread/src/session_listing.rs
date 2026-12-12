//! Asking an agent about itself and its sessions outside any thread ([`agent_info`],
//! [`list_sessions`], [`delete_sessions`]), for importing threads and deleting them. Apart
//! because it starts an agent of its own just for the question.

use std::collections::VecDeque;
use std::time::Duration;

use agent_client_protocol::v1::schema as acp;
use anyhow::{Result, anyhow};
use futures::StreamExt as _;
use futures::channel::mpsc;
use registry::{AgentCommand, CommandFuture};
use tokio::task::JoinSet;

use crate::connection::connect;
use crate::logins::is_auth_required;
use crate::{MessageKind, MessageSender, STDERR_LINES_KEPT, error_message};

/// Pages of `session/list` read at most, in case an agent keeps handing out new cursors.
const MAX_SESSION_LIST_PAGES: usize = 100;

/// How long listing an agent's sessions may take, starting the agent included.
const LIST_SESSIONS_TIMEOUT: Duration = Duration::from_secs(60);

/// How long deleting a thread's sessions may take, starting the agent included.
const DELETE_SESSIONS_TIMEOUT: Duration = Duration::from_secs(60);

const AGENT_INFO_TIMEOUT: Duration = Duration::from_secs(30);

const STDERR_DRAIN: Duration = Duration::from_millis(200);

/// What an agent says about the sessions it keeps, from ACP's `session/list`.
#[derive(Debug)]
pub enum SessionListing {
    Listed(Vec<acp::SessionInfo>),
    /// The agent doesn't advertise `sessionCapabilities.list`.
    Unsupported,
    /// The agent wants a login first.
    LoggedOut,
}

/// Whether the agent deleted the sessions it was asked to ([`delete_sessions`]).
#[derive(Debug, PartialEq, Eq)]
pub enum SessionDeletion {
    Deleted,
    /// The agent doesn't advertise `sessionCapabilities.delete`.
    Unsupported,
}

/// Starts the agent only to initialize it, for what it says it is (ACP's `agentInfo`), and
/// stops it. An agent that doesn't start fails with the last lines it printed.
pub async fn agent_info(
    command: AgentCommand,
    acp_v2: bool,
) -> Result<Option<acp::Implementation>> {
    let (messages, mut inbox) = mpsc::unbounded();
    let sender = MessageSender {
        sender: messages,
        generation: 0,
    };
    // Stops the agent when dropped.
    let mut agent_tasks = JoinSet::new();
    let connecting = connect(
        command,
        std::env::temp_dir(),
        sender,
        None,
        None,
        &mut agent_tasks,
        acp_v2,
        false,
    );
    let deadline = tokio::time::sleep(AGENT_INFO_TIMEOUT);
    tokio::pin!(connecting, deadline);
    let mut stderr = VecDeque::new();
    let mut failure = None;
    loop {
        tokio::select! {
            connected = &mut connecting, if failure.is_none() => match connected {
                Ok(connected) => return Ok(connected.agent_info),
                Err(error) => {
                    failure = Some(error);
                    deadline.as_mut().reset(tokio::time::Instant::now() + STDERR_DRAIN);
                }
            },
            Some(message) = inbox.next() => match message.kind {
                MessageKind::Stderr(line) => {
                    if stderr.len() == STDERR_LINES_KEPT {
                        stderr.pop_front();
                    }
                    stderr.push_back(line);
                }
                // An agent that exits before it reads `initialize` leaves the request
                // unanswered. What it printed last may still be on its way.
                MessageKind::Exited(exited) if failure.is_none() => {
                    failure = Some(anyhow!(exited));
                    deadline.as_mut().reset(tokio::time::Instant::now() + STDERR_DRAIN);
                }
                _ => {}
            },
            () = &mut deadline => break,
        }
    }
    let error = failure.unwrap_or_else(|| anyhow!("the agent didn't answer `initialize` in time"));
    let printed = Vec::from(stderr).join("\n");
    if printed.trim().is_empty() {
        return Err(error);
    }
    Err(anyhow!("{error:#}\n\n{}", printed.trim()))
}

/// The agent's sessions, every page of them, as Zed's thread import collects them. The agent
/// starts only for this, in a scratch directory, and stops afterwards.
pub async fn list_sessions(command: CommandFuture, acp_v2: bool) -> Result<SessionListing> {
    tokio::time::timeout(LIST_SESSIONS_TIMEOUT, async {
        let command = command.await?;
        // Nothing listens: the agent has no session to report on, and a request it sends is
        // turned down.
        let (messages, _) = mpsc::unbounded();
        let sender = MessageSender {
            sender: messages,
            generation: 0,
        };
        // Stops the agent when dropped.
        let mut agent_tasks = JoinSet::new();
        let connected = connect(
            command,
            std::env::temp_dir(),
            sender,
            None,
            None,
            &mut agent_tasks,
            acp_v2,
            false,
        )
        .await?;
        if connected.capabilities.session_capabilities.list.is_none() {
            return Ok(SessionListing::Unsupported);
        }
        let mut sessions = Vec::new();
        let mut cursor: Option<String> = None;
        for _ in 0..MAX_SESSION_LIST_PAGES {
            let response = connected
                .connection
                .send_request(acp::ListSessionsRequest::new().cursor(cursor.clone()))
                .block_task()
                .await;
            let response = match response {
                Ok(response) => response,
                Err(error) if is_auth_required(&error) => return Ok(SessionListing::LoggedOut),
                Err(error) => return Err(anyhow!(error_message(&error))),
            };
            sessions.extend(response.sessions);
            match response.next_cursor {
                Some(next) if Some(&next) != cursor.as_ref() => cursor = Some(next),
                _ => break,
            }
        }
        Ok(SessionListing::Listed(sessions))
    })
    .await
    .map_err(|_| anyhow!("the agent didn't list its sessions in time"))?
}

/// Deletes sessions from the agent's own history (ACP's `session/delete`), as Zed does when
/// its thread is deleted, so they no longer show among the sessions to import. Only an agent
/// that advertises `sessionCapabilities.delete` is asked, and a session it no longer has counts
/// as deleted, as Zed takes it. The agent starts only for this, in a scratch directory, and
/// stops afterwards.
pub async fn delete_sessions(
    command: CommandFuture,
    acp_v2: bool,
    sessions: Vec<acp::SessionId>,
) -> Result<SessionDeletion> {
    tokio::time::timeout(DELETE_SESSIONS_TIMEOUT, async {
        let command = command.await?;
        let (messages, _) = mpsc::unbounded();
        let sender = MessageSender {
            sender: messages,
            generation: 0,
        };
        // Stops the agent when dropped.
        let mut agent_tasks = JoinSet::new();
        let connected = connect(
            command,
            std::env::temp_dir(),
            sender,
            None,
            None,
            &mut agent_tasks,
            acp_v2,
            false,
        )
        .await?;
        if connected.capabilities.session_capabilities.delete.is_none() {
            return Ok(SessionDeletion::Unsupported);
        }
        let mut failures = Vec::new();
        for session in sessions {
            let response = connected
                .connection
                .send_request(acp::DeleteSessionRequest::new(session.clone()))
                .block_task()
                .await;
            match response {
                Ok(_) => {}
                Err(error)
                    if error.code == agent_client_protocol::ErrorCode::RESOURCE_NOT_FOUND => {}
                Err(error) => failures.push(format!("{session}: {}", error_message(&error))),
            }
        }
        anyhow::ensure!(
            failures.is_empty(),
            "the agent didn't delete its sessions: {}",
            failures.join("; ")
        );
        Ok(SessionDeletion::Deleted)
    })
    .await
    .map_err(|_| anyhow!("the agent didn't delete its sessions in time"))?
}
