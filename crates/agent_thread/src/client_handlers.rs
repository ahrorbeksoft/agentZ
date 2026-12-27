//! The client side of the ACP connection: the SDK's handlers for what the agent sends and asks
//! (updates, permissions, elicitations, terminals, MCP), each passed on to the thread as a
//! message. Apart from connecting: they run for as long as the connection does.

use std::sync::Arc;

use agent_client_protocol::v1::schema as acp;
use agent_client_protocol::v1::{ConnectionTo, Responder};
use agent_client_protocol::{Agent, Client};
use anyhow::Result;
use futures::FutureExt as _;
use futures::channel::oneshot;
use futures::future::BoxFuture;
use serde_json::Value;

use crate::acp_v2::{
    PROMPT_MESSAGE_ID_NOTIFICATION, PROMPT_TAKEN_NOTIFICATION, RESUME_FAILED_NOTIFICATION,
};
use crate::connection::Transport;
use crate::cursors::cursor_notice;
use crate::logins::auth_status;
use crate::permissions::cancel_elicitation;
use crate::wire::{ANSWER_MARKER_SESSION, PAUSE_MARKER_SESSION};
use crate::{
    AgentState, Incoming, McpHost, MessageKind, MessageSender, TerminalHost, TerminalRequest,
};

/// Answers a terminal request from an agent that wasn't offered terminals.
fn refuse_terminal_request(request: TerminalRequest) {
    let message = "agentZ doesn't run terminals for this agent";
    let result = match request {
        TerminalRequest::Create(_, responder) => responder.respond_with_internal_error(message),
        TerminalRequest::Output(_, responder) => responder.respond_with_internal_error(message),
        TerminalRequest::WaitForExit(_, responder) => {
            responder.respond_with_internal_error(message)
        }
        TerminalRequest::Kill(_, responder) => responder.respond_with_internal_error(message),
        TerminalRequest::Release(_, responder) => responder.respond_with_internal_error(message),
    };
    if let Err(error) = result {
        log::error!("failed to refuse a terminal request: {error:?}");
    }
}

/// The notification's v2 `state_update`, with the session it came in, if it's one. The
/// translation passes it on as the agent sent it ([`crate::acp_v2`]); v1 has none.
fn agent_state_update(
    notification: &agent_client_protocol::UntypedMessage,
) -> Option<(String, AgentState, Option<Vec<Value>>)> {
    if notification.method != "session/update" {
        return None;
    }
    let update = notification.params.get("update")?;
    if update.get("sessionUpdate")?.as_str()? != "state_update" {
        return None;
    }
    let session = notification.params.get("sessionId")?.as_str()?.to_string();
    // A state v1 can't name yet goes unread.
    let state = serde_json::from_value(update.get("state")?.clone()).ok()?;
    let background = update.get("background").and_then(Value::as_array).cloned();
    Some((session, state, background))
}

/// The session whose history replay is over, from v2's `replay_complete`, which the
/// translation passes on as the agent sent it ([`crate::acp_v2`]); v1 has none.
fn replay_complete(notification: &agent_client_protocol::UntypedMessage) -> Option<String> {
    if notification.method != "session/update" {
        return None;
    }
    let update = notification.params.get("update")?;
    if update.get("sessionUpdate")?.as_str()? != "replay_complete" {
        return None;
    }
    Some(notification.params.get("sessionId")?.as_str()?.to_string())
}

/// The client side of an ACP connection on `transport`. Run the future for as long as the
/// connection lasts; the connection itself arrives once it's set up.
pub(crate) fn client_connection(
    transport: Transport,
    sender: MessageSender,
    terminal_host: Option<TerminalHost>,
    mcp_host: Option<McpHost>,
) -> (
    BoxFuture<'static, ()>,
    oneshot::Receiver<ConnectionTo<Agent>>,
) {
    let (connection_sender, connection_receiver) = oneshot::channel();
    let host = move |request: TerminalRequest| match &terminal_host {
        Some(host) => host(request),
        None => refuse_terminal_request(request),
    };
    let host = Arc::new(host);
    let notification_sender = sender.clone();
    let elicitation_sender = sender.clone();
    let completion_sender = sender.clone();
    let auth_status_sender = sender.clone();
    let quota_sender = sender.clone();
    let state_sender = sender.clone();
    let permission_sender = sender;
    let (create_host, output_host, wait_host, kill_host, release_host) = (
        host.clone(),
        host.clone(),
        host.clone(),
        host.clone(),
        host.clone(),
    );
    let connection_future = Client
        .v1()
        .name("agentZ")
        // Before the typed updates, which can't read these and would drop them.
        .on_receive_notification(
            async move |notification: agent_client_protocol::UntypedMessage, connection| {
                if let Some(session) = replay_complete(&notification) {
                    state_sender
                        .send(MessageKind::ReplayComplete { session })
                        .ok();
                    return Ok(agent_client_protocol::Handled::Yes);
                }
                if let Some((session, state, background)) = agent_state_update(&notification) {
                    state_sender
                        .send(MessageKind::AgentState {
                            session,
                            state,
                            background,
                        })
                        .ok();
                    return Ok(agent_client_protocol::Handled::Yes);
                }
                if let Some((session, notice)) = cursor_notice(&notification) {
                    state_sender
                        .send(MessageKind::CursorNoticed { session, notice })
                        .ok();
                    return Ok(agent_client_protocol::Handled::Yes);
                }
                if notification.method == PROMPT_TAKEN_NOTIFICATION {
                    if let Some(session) =
                        notification.params.get("sessionId").and_then(Value::as_str)
                    {
                        state_sender
                            .send(MessageKind::SteeredTaken {
                                session: session.to_string(),
                                prompt: notification.params.get("prompt").and_then(Value::as_u64),
                            })
                            .ok();
                    }
                    return Ok(agent_client_protocol::Handled::Yes);
                }
                if notification.method == RESUME_FAILED_NOTIFICATION {
                    if let Some(session) =
                        notification.params.get("sessionId").and_then(Value::as_str)
                    {
                        state_sender
                            .send(MessageKind::ResumeFailed {
                                session: session.to_string(),
                            })
                            .ok();
                    }
                    return Ok(agent_client_protocol::Handled::Yes);
                }
                if notification.method == PROMPT_MESSAGE_ID_NOTIFICATION {
                    if let (Some(session), Some(message_id)) = (
                        notification.params.get("sessionId").and_then(Value::as_str),
                        notification.params.get("messageId").and_then(Value::as_str),
                    ) {
                        state_sender
                            .send(MessageKind::PromptMessageId {
                                session: session.to_string(),
                                message_id: message_id.to_string(),
                            })
                            .ok();
                    }
                    return Ok(agent_client_protocol::Handled::Yes);
                }
                Ok(agent_client_protocol::Handled::No {
                    message: (notification, connection),
                    retry: false,
                })
            },
            agent_client_protocol::on_receive_notification!(),
        )
        .on_receive_notification(
            async move |notification: acp::SessionNotification, _connection| {
                let message = match &*notification.session_id.0 {
                    PAUSE_MARKER_SESSION => MessageKind::PauseMarker,
                    ANSWER_MARKER_SESSION => MessageKind::AnswerMarker,
                    _ => MessageKind::Incoming(Incoming::Notification(notification)),
                };
                notification_sender.send(message).ok();
                Ok(())
            },
            agent_client_protocol::on_receive_notification!(),
        )
        .on_receive_notification(
            async move |notification: acp::CompleteElicitationNotification, _connection| {
                completion_sender
                    .send(MessageKind::ElicitationCompleted(
                        notification.elicitation_id,
                    ))
                    .ok();
                Ok(())
            },
            agent_client_protocol::on_receive_notification!(),
        )
        .on_receive_notification(
            async move |notification: acp::AuthStatusUpdateNotification, _connection| {
                if let Some(status) = auth_status(notification.state, notification.accounts) {
                    auth_status_sender
                        .send(MessageKind::AuthStatus(status))
                        .ok();
                }
                Ok(())
            },
            agent_client_protocol::on_receive_notification!(),
        )
        .on_receive_notification(
            async move |notification: acp::QuotaStatusUpdateNotification, _connection| {
                quota_sender
                    .send(MessageKind::QuotaUpdated(notification.pools))
                    .ok();
                Ok(())
            },
            agent_client_protocol::on_receive_notification!(),
        )
        // Extension notifications no handler above takes, which ACP lets a client ignore.
        .on_receive_notification(
            async move |_notification: agent_client_protocol::UntypedMessage, _connection| Ok(()),
            agent_client_protocol::on_receive_notification!(),
        )
        .on_receive_request(
            async move |request: acp::CreateElicitationRequest,
                        responder: Responder<acp::CreateElicitationResponse>,
                        _connection| {
                if let Err(message) = elicitation_sender.send(MessageKind::Incoming(
                    Incoming::Elicitation(request, responder),
                )) && let MessageKind::Incoming(Incoming::Elicitation(_, responder)) = *message
                {
                    cancel_elicitation(responder);
                }
                Ok(())
            },
            agent_client_protocol::on_receive_request!(),
        )
        .on_receive_request(
            async move |request: acp::RequestPermissionRequest,
                        responder: Responder<acp::RequestPermissionResponse>,
                        _connection| {
                if let Err(message) = permission_sender.send(MessageKind::Incoming(
                    Incoming::Permission(request, responder),
                )) && let MessageKind::Incoming(Incoming::Permission(_, responder)) = *message
                {
                    responder.respond(acp::RequestPermissionResponse::new(
                        acp::RequestPermissionOutcome::Cancelled,
                    ))?;
                }
                Ok(())
            },
            agent_client_protocol::on_receive_request!(),
        )
        .on_receive_request(
            async move |request: acp::CreateTerminalRequest, responder, _connection| {
                create_host(TerminalRequest::Create(request, responder));
                Ok(())
            },
            agent_client_protocol::on_receive_request!(),
        )
        .on_receive_request(
            async move |request: acp::TerminalOutputRequest, responder, _connection| {
                output_host(TerminalRequest::Output(request, responder));
                Ok(())
            },
            agent_client_protocol::on_receive_request!(),
        )
        .on_receive_request(
            async move |request: acp::WaitForTerminalExitRequest, responder, _connection| {
                wait_host(TerminalRequest::WaitForExit(request, responder));
                Ok(())
            },
            agent_client_protocol::on_receive_request!(),
        )
        .on_receive_request(
            async move |request: acp::KillTerminalRequest, responder, _connection| {
                kill_host(TerminalRequest::Kill(request, responder));
                Ok(())
            },
            agent_client_protocol::on_receive_request!(),
        )
        .on_receive_request(
            async move |request: acp::ReleaseTerminalRequest, responder, _connection| {
                release_host(TerminalRequest::Release(request, responder));
                Ok(())
            },
            agent_client_protocol::on_receive_request!(),
        )
        .on_receive_request(
            async move |request: acp::MessageMcpRequest,
                        responder: Responder<acp::MessageMcpResponse>,
                        connection| {
                match &mcp_host {
                    Some(host) => host(request, responder, connection),
                    None => responder.respond_with_error(agent_client_protocol::Error::new(
                        agent_client_protocol::ErrorCode::RESOURCE_NOT_FOUND,
                        "agentZ declared no MCP servers on this connection",
                    ))?,
                }
                Ok(())
            },
            agent_client_protocol::on_receive_request!(),
        )
        .connect_with(
            transport,
            move |connection: ConnectionTo<Agent>| async move {
                connection_sender.send(connection).ok();
                // Keep the connection open until the transport closes.
                futures::future::pending::<Result<(), agent_client_protocol::Error>>().await
            },
        );
    let connection_future = async move {
        if let Err(error) = connection_future.await {
            log::error!("ACP connection error: {error:?}");
        }
    }
    .boxed();
    (connection_future, connection_receiver)
}

/// Keeps the agent's last stderr lines for errors, and logs them.
pub(crate) fn stderr_reporter(sender: MessageSender) -> Arc<dyn Fn(String) + Send + Sync> {
    Arc::new(move |line: String| {
        let line = without_terminal_escapes(&line);
        log::warn!("agent stderr: {line}");
        sender.send(MessageKind::Stderr(line)).ok();
    })
}

/// Agents color their stderr for a terminal even through a pipe (OpenCode's errors start with
/// a red bold "Error:"), and the codes would show as text in an error.
pub fn without_terminal_escapes(line: &str) -> String {
    let mut plain = String::with_capacity(line.len());
    let mut characters = line.chars().peekable();
    while let Some(character) = characters.next() {
        if character != '\x1b' {
            plain.push(character);
            continue;
        }
        match characters.next() {
            // A control sequence, such as a color: parameters up to a final byte.
            Some('[') => {
                for character in characters.by_ref() {
                    if ('\x40'..='\x7e').contains(&character) {
                        break;
                    }
                }
            }
            // An operating system command, such as a hyperlink: up to BEL or ESC \.
            Some(']') => {
                while let Some(character) = characters.next() {
                    if character == '\x07' {
                        break;
                    }
                    if character == '\x1b' && characters.peek() == Some(&'\\') {
                        characters.next();
                        break;
                    }
                }
            }
            // Character set selections and the like: intermediates, then a final byte.
            Some(character) if ('\x20'..='\x2f').contains(&character) => {
                for character in characters.by_ref() {
                    if !('\x20'..='\x2f').contains(&character) {
                        break;
                    }
                }
            }
            _ => {}
        }
    }
    plain
}
