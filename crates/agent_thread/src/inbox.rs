//! The thread's inbox: what background work, the agent's process and its requests report back
//! ([`ThreadMessage`]), handled one at a time by the thread's owner. Apart because every
//! feature's results arrive here, and it hands each to its feature.

use agent_client_protocol::schema::MaybeUndefined;
use agent_client_protocol::v1::schema as acp;
use agentz_protocol::thread::{
    AuthStatus, ConnectionStatus, Elicitation, FailedMessage, PermissionOption, PermissionRequest,
};
use futures::channel::oneshot;
use serde_json::Value;

use crate::hand_off::lock_slot;
use crate::modes::{antigravity_steers_with_prompt, chosen_mode};
use crate::permissions::{cancel_elicitation, cancel_permission, validate_elicitation};
use crate::prompt_answers::ADOPTED_PROMPT;
use crate::subagents::subagent_card_id;
use crate::updates::is_conversation_update;
use crate::wire::Wire;
use crate::{
    AgentThread, AgentThreadEvent, ElicitationResponder, Incoming, MessageKind, ThreadMessage,
    TurnPoint, error_message,
};

impl AgentThread {
    /// Applies the result of background work.
    pub fn handle(&mut self, message: ThreadMessage) {
        self.handle_message(message);
        self.end_quiet_work_once_shown();
        self.forget_answered_blocks();
    }

    fn handle_message(&mut self, message: ThreadMessage) {
        if message.generation != self.generation {
            match message.kind {
                MessageKind::Incoming(Incoming::Permission(_, responder)) => {
                    cancel_permission(responder)
                }
                MessageKind::Incoming(Incoming::Elicitation(_, responder)) => {
                    cancel_elicitation(responder)
                }
                _ => {}
            }
            return;
        }
        match message.kind {
            MessageKind::Connected(Ok((command, connected))) => {
                self.command = Some(command.clone());
                // The tool credential is the server's own: never in what clients see or the
                // transcript saves.
                let mut shown = command;
                shown.env.remove(agentz_protocol::TOOL_TOKEN_VARIABLE);
                self.view.state.command = Some(shown);
                // `agy acp` steers on v1: it carries the turn on under the next prompt.
                self.steers_with_prompts = !connected.wire.is_v2()
                    && antigravity_steers_with_prompt(connected.agent_info.as_ref());
                if self.steers_with_prompts {
                    connected.wire.steer_with_prompts();
                }
                self.view.state.supports_steering =
                    connected.wire.is_v2() || self.steers_with_prompts;
                self.wire = Some(connected.wire);
                self.process = Some(connected.process);
                #[cfg(unix)]
                {
                    self.first_prompt_at = None;
                }
                self.connection = Some(connected.connection);
                self.view.state.capabilities = connected.capabilities;
                self.agent_state = None;
                // What the agent before it left running ended with it.
                self.clear_background();
                for prompt in std::mem::take(&mut self.steered_prompts) {
                    if !prompt.taken
                        && let Some(id) = prompt.steering
                    {
                        self.steering_ended(id);
                    }
                }
                self.view.state.auth_methods = connected.auth_methods;
                self.mark_key_method();
                self.merge_terminal_login();
                self.view.state.agent_info = connected.agent_info;
                if let Some(status) = self.pending_auth_status.take().or(connected.auth_status) {
                    self.apply_auth_status(status);
                } else if let Some(logged_in) = self.checked_logged_in
                    && self.view.state.logged_in.is_none()
                {
                    self.view.state.logged_in = Some(logged_in);
                }
                if let Some(method_id) = self.authenticate_once_connected.take() {
                    self.view.state.status = ConnectionStatus::AuthRequired;
                    self.authenticate(method_id, None);
                    return;
                }
                // No session is opened for it, which could find it still logged in.
                if std::mem::take(&mut self.logout_once_connected) && self.supports_logout() {
                    self.view.state.status = ConnectionStatus::AuthRequired;
                    self.logout();
                    return;
                }
                if std::mem::take(&mut self.waits_for_login) {
                    self.view.state.status = ConnectionStatus::AuthRequired;
                    self.fail_queued_prompts(FailedMessage::NeedsLogin);
                    return;
                }
                // A login session opens an empty session too: it is how the login
                // status (and the agent's settings) can be learned over ACP.
                self.open_session();
            }
            MessageKind::Connected(Err(error)) => {
                log::error!("failed to start agent: {error:#}");
                self.logout_once_connected = false;
                self.cancel_pending_rewind("the agent failed to start");
                self.fail(format!("{error:#}"));
            }
            MessageKind::Incoming(incoming) => self.handle_incoming(incoming),
            MessageKind::Stderr(line) => self.record_stderr(line),
            MessageKind::Exited(message) => {
                if let Some(guard) = &self.adopted_process {
                    guard.exited();
                }
                self.cancel_pending_rewind("the agent exited");
                self.fail(message)
            }
            MessageKind::PauseMarker => {
                let parked = self
                    .pausing
                    .as_ref()
                    .and_then(|slot| lock_slot(slot).parked.take());
                if let (Some(parked), Some(wire)) = (parked, &mut self.wire) {
                    wire.park(parked);
                    self.emit(AgentThreadEvent::Paused);
                }
            }
            MessageKind::PauseCalledOff(parked) => {
                if let (Some(wire), Some(runtime)) = (&mut self.wire, &self.runtime) {
                    wire.park(parked);
                    wire.resume(runtime);
                }
            }
            #[cfg(unix)]
            MessageKind::Reconnected(connection) => self.reconnected(connection),
            MessageKind::AnswerMarker => {
                let Some(answer) = self.wire.as_ref().and_then(Wire::taken_answer) else {
                    return;
                };
                let response = prompt_answer(answer);
                // The adopted prompt's turn may have ended without it (`Self::cancel`).
                let hook = self
                    .turn_hook
                    .clone()
                    .filter(|_| self.prompt_in_flight == Some(ADOPTED_PROMPT));
                self.spawn(async move {
                    if let Some(hook) = hook {
                        hook(TurnPoint::Ended).await;
                    }
                    MessageKind::PromptFinished {
                        prompt: ADOPTED_PROMPT,
                        result: response,
                        antigravity_failure: None,
                    }
                });
            }
            MessageKind::SessionOpened { connection, result } => {
                self.session_opened(connection, result)
            }
            MessageKind::Authenticated {
                method_name,
                result,
            } => {
                self.view.state.authenticating = None;
                self.view.state.auth_links.clear();
                self.view.state.auth_code = None;
                self.view.state.login_page = None;
                // Whatever the login asked for is moot once it's over.
                self.cancel_elicitations(|elicitation| {
                    matches!(
                        elicitation.request.scope(),
                        acp::ElicitationScope::Request(_)
                    )
                });
                match result {
                    Ok(()) => {
                        self.auth_status_updated = true;
                        if let Some(method_name) = method_name {
                            self.emit(AgentThreadEvent::LoggedIn(method_name));
                        }
                        self.view.state.auth_description = None;
                        if !self.opens_session {
                            self.view.state.login_notice = Some("Logged in.".into());
                            self.session = None;
                        }
                        if self.session.is_some() && self.interrupted_session.is_none() {
                            // The session was open when a prompt asked for the login.
                            self.view.state.status = ConnectionStatus::Ready;
                            self.view.state.logged_in = Some(true);
                            self.send_message_that_needed_login();
                        } else {
                            if !self.session_proves_login
                                && !self
                                    .view
                                    .state
                                    .auth_status
                                    .as_ref()
                                    .is_some_and(AuthStatus::is_logged_in)
                            {
                                self.view.state.logged_in = None;
                                self.view.state.auth_status = None;
                                self.checked_logged_in = None;
                            }
                            self.open_session();
                        }
                    }
                    Err(error) => {
                        self.view.state.auth_error = Some(error_message(&error).into());
                    }
                }
            }
            MessageKind::ElicitationCompleted(elicitation_id) => {
                self.view.state.elicitations.retain(|elicitation| {
                    !(elicitation.opened
                        && matches!(&elicitation.request.mode,
                            acp::ElicitationMode::Url(url) if url.elicitation_id == elicitation_id))
                });
            }
            MessageKind::ElicitationCancelled(id) => {
                self.elicitation_responders
                    .retain(|responder| responder.id != id);
                self.view
                    .state
                    .elicitations
                    .retain(|elicitation| elicitation.id != id);
            }
            MessageKind::QuotaUpdated(pools) => self.quota_updated(pools),
            MessageKind::AuthStatus(status) => {
                self.auth_status_updated = true;
                if self.connection.is_some() {
                    self.apply_auth_status(status);
                } else {
                    self.pending_auth_status = Some(status);
                }
            }
            MessageKind::AuthStatusQuery(status) => {
                if !self.auth_status_updated {
                    if self.connection.is_some() {
                        self.apply_auth_status(status);
                    } else {
                        self.pending_auth_status = Some(status);
                    }
                }
            }
            MessageKind::LoggedOut(result) => match result {
                Ok(()) => {
                    self.auth_status_updated = true;
                    self.view.state.auth_error = None;
                    if self
                        .view
                        .state
                        .auth_status
                        .as_ref()
                        .is_some_and(AuthStatus::is_logged_in)
                    {
                        self.view.state.auth_status = None;
                    }
                    self.view.state.logged_in = Some(false);
                    self.checked_logged_in = Some(false);
                    self.emit(AgentThreadEvent::LoggedOut);
                    self.emit(AgentThreadEvent::LogoutDone);
                    if self.opens_session {
                        self.view.state.status = ConnectionStatus::AuthRequired;
                    } else {
                        self.view.state.login_notice = Some("Logged out.".into());
                        self.drop_session();
                    }
                }
                Err(error) => {
                    self.view.state.auth_error =
                        Some(format!("Couldn't log out: {}", error_message(&error)).into())
                }
            },
            MessageKind::ConfigOptionSet {
                change,
                model_change,
                previous,
                previous_synthetic_yolo,
                result,
            } => match result {
                // A later change was made since, which its own answer settles.
                _ if change != self.config_changes => match result {
                    Ok(response) => self.mode_confirmed(chosen_mode(&response.config_options)),
                    Err(error) => log::error!("failed to change an agent setting: {error:?}"),
                },
                Ok(response) => {
                    // An agent can decline the user's model and keep its own, answering
                    // with it (t3code's c0caa190c): the turn's divider shows what it kept.
                    // Not while settings are applied, which don't make the turn's dividers.
                    let before = self.current_model_choice();
                    self.view.state.config_options = response.config_options;
                    self.mode_confirmed(chosen_mode(&self.view.state.config_options));
                    if model_change
                        && self.choices_run.is_none()
                        && before.model != self.view.model_name()
                    {
                        self.note_turn_model_change(before);
                    }
                    self.model_reported();
                    self.mode_option_reported();
                    self.choice_answered();
                }
                Err(error) => {
                    log::error!("failed to change an agent setting: {error:?}");
                    // The change the turn's divider shows didn't happen.
                    let before = self.current_model_choice();
                    self.view.state.config_options = previous;
                    self.note_turn_model_change(before);
                    if self.synthesizes_yolo {
                        self.synthetic_yolo = previous_synthetic_yolo;
                        if let Some(mode) = chosen_mode(&self.view.state.config_options) {
                            self.show_mode(&mode);
                        }
                    }
                    self.choice_answered();
                }
            },
            MessageKind::ModeSet {
                mode,
                previous_mode,
                previous_synthetic_yolo,
                result,
            } => {
                if let Err(error) = result {
                    log::error!("failed to change the agent's mode: {error:?}");
                    if self.synthesizes_yolo {
                        self.synthetic_yolo = previous_synthetic_yolo;
                    } else if let Some(modes) = &mut self.view.state.modes {
                        modes.current_mode_id = previous_mode.clone();
                    }
                    self.show_mode(&previous_mode.0);
                } else {
                    self.mode_confirmed(Some(mode.0.to_string()));
                }
                self.remember_choices();
            }
            MessageKind::TitleSet(result) => match result {
                Ok(response) => {
                    let title = response.title.trim();
                    if !title.is_empty() {
                        self.emit(AgentThreadEvent::TitleChanged(title.to_string()));
                    }
                }
                Err(error) => {
                    log::warn!(
                        "the agent didn't take the session's new title: {}",
                        error_message(&error)
                    );
                }
            },
            MessageKind::PromptFinished {
                prompt,
                result,
                antigravity_failure,
            } => self.prompt_finished(prompt, result, antigravity_failure),
            MessageKind::StopOverdue { prompt } => self.stop_overdue(prompt),
            MessageKind::PromptAbandoned { prompt } => self.prompt_abandoned(prompt),
            MessageKind::ReplayComplete { session } => {
                // What follows of the thread's own is what the agent held back meanwhile.
                if self
                    .previous_session
                    .as_ref()
                    .is_some_and(|own| *own.0 == *session)
                {
                    self.dropping_replay = false;
                }
                self.replay_completed.insert(session);
            }
            MessageKind::ResumeFailed { session } => self.resume_failed(&session),
            MessageKind::WaitingRequestCancelled(id) => self.waiting_request_cancelled(id),
            MessageKind::AgentState {
                session,
                state,
                background,
            } => self.agent_state_reported(session, state, background),
            MessageKind::BackgroundResultOverdue(ending) => {
                if ending == self.background_endings {
                    self.background_result_due = false;
                }
            }
            MessageKind::SteeredTaken { session, prompt } => {
                self.steered_prompt_taken(session, prompt)
            }
            MessageKind::PromptMessageId {
                session,
                message_id,
            } => self.prompt_message_id(&session, message_id),
            MessageKind::CursorNoticed { session, notice } => self.cursor_noticed(&session, notice),
            MessageKind::RewindFinished { session, result } => {
                self.rewind_finished(session, result)
            }
            MessageKind::SteeredPromptFinished { id, result } => {
                self.steered_prompt_finished(id, result)
            }
            // Unless a turn took over meanwhile.
            MessageKind::OwnWorkEnded if self.own_work_ending => self.own_work_ended(),
            MessageKind::OwnWorkEnded => {}
        }
    }

    pub(crate) fn handle_incoming(&mut self, incoming: Incoming) {
        let Some(incoming) = self.hold_until_resumed(incoming) else {
            return;
        };
        match incoming {
            Incoming::Notification(notification) => {
                if let acp::SessionUpdate::SubagentUpdate(update) = &notification.update {
                    self.subagent_update(&notification.session_id, update.clone());
                    return;
                }
                if let Some(&running) = self.subagent_sessions.get(&*notification.session_id.0) {
                    // One that runs as its session is resumed has its history already.
                    let running = running && !self.replays(&notification.session_id);
                    let session = notification.session_id.0.to_string();
                    match notification.update {
                        acp::SessionUpdate::SessionMessage(message) => {
                            // What the subagent sends out of its own session is its answer,
                            // which its subthread shows already.
                            if matches!(
                                &message.sender_session_id,
                                MaybeUndefined::Value(sender) if *sender == notification.session_id
                            ) {
                                self.subagent_answers.insert(message.message_id);
                                return;
                            }
                            if let MaybeUndefined::Value(content) = message.content {
                                self.subagent_prompted(
                                    session,
                                    message.message_id,
                                    message_text(content),
                                );
                            }
                        }
                        acp::SessionUpdate::SessionMessageChunk(chunk) => {
                            if self.subagent_answers.contains(&chunk.message_id) {
                                return;
                            }
                            if self.subagent_messages.get(&session) == Some(&chunk.message_id) {
                                if running {
                                    self.emit(AgentThreadEvent::SubagentUpdate {
                                        session,
                                        update: acp::SessionUpdate::UserMessageChunk(
                                            acp::ContentChunk::new(chunk.content),
                                        ),
                                    });
                                }
                            } else {
                                self.subagent_prompted(
                                    session,
                                    chunk.message_id,
                                    message_text([chunk.content]),
                                );
                            }
                        }
                        // The subthread starts with the prompt, so what the agent sends as the
                        // user's there is only its tools' results.
                        acp::SessionUpdate::UserMessageChunk(_) => {}
                        update => {
                            self.note_subagents_blocked_action(&session, &update);
                            if running {
                                self.emit(AgentThreadEvent::SubagentUpdate { session, update });
                            }
                        }
                    }
                    return;
                }
                if self.dropping_replay && is_conversation_update(&notification.update) {
                    return;
                }
                self.note_unprompted_work(&notification.update);
                self.note_prompt_activity(&notification.update);
                self.apply_update(notification.update);
                if let Some(title) = self.pending_title.take() {
                    self.emit(AgentThreadEvent::TitleChanged(title));
                }
            }
            Incoming::Permission(request, responder) => {
                let tool_call_id = request.tool_call.tool_call_id.clone();
                // Permission requests can describe a tool call we haven't been told about yet.
                // A subagent's goes to its subthread, and the request is asked here, at its card.
                let is_subagents = self
                    .subagent_sessions
                    .get(&*request.session_id.0)
                    .is_some_and(|running| *running);
                let subagent_card = if is_subagents {
                    self.emit(AgentThreadEvent::SubagentUpdate {
                        session: request.session_id.0.to_string(),
                        update: acp::SessionUpdate::ToolCallUpdate(request.tool_call.clone()),
                    });
                    Some(subagent_card_id(&request.session_id.0))
                } else {
                    self.apply_tool_call_update(request.tool_call.clone());
                    None
                };
                let title = request.tool_call.fields.title.clone().unwrap_or_default();
                // Answer directly without recording a user answer, so the tool call doesn't
                // show "You allowed it once" or split the turn like an interactive prompt.
                if let Some(option_id) = self.approval_without_asking(&request) {
                    log::info!(
                        "allowed {}'s request for {} without asking",
                        self.view.state.agent_name,
                        tool_call_id.0
                    );
                    if let Err(error) = responder.respond(acp::RequestPermissionResponse::new(
                        acp::RequestPermissionOutcome::Selected(
                            acp::SelectedPermissionOutcome::new(option_id),
                        ),
                    )) {
                        log::error!(
                            "failed to auto-approve the agent's permission request: {error:?}"
                        );
                    }
                    return;
                }
                self.shown_requests.remove(&tool_call_id);
                self.permission_responders
                    .push((tool_call_id.clone(), responder));
                self.view.state.permission_requests.push(PermissionRequest {
                    tool_call_id,
                    title,
                    options: request
                        .options
                        .into_iter()
                        .map(|option| PermissionOption {
                            id: option.option_id,
                            name: option.name,
                            kind: option.kind,
                        })
                        .collect(),
                    subagent_card,
                });
            }
            Incoming::Elicitation(request, responder) => {
                if let Err(message) = validate_elicitation(&request) {
                    if let Err(error) = responder.respond_with_error(
                        agent_client_protocol::Error::invalid_params().data(message),
                    ) {
                        log::error!("failed to refuse the agent's elicitation: {error:?}");
                    }
                    return;
                }
                let id = self.next_elicitation_id;
                self.next_elicitation_id += 1;
                let (answered, answered_receiver) = oneshot::channel::<()>();
                let cancellation = responder.cancellation();
                let sender = self.sender();
                self.spawn_task(async move {
                    let cancelled = std::pin::pin!(cancellation.cancelled());
                    if let futures::future::Either::Left(_) =
                        futures::future::select(cancelled, answered_receiver).await
                    {
                        sender.send(MessageKind::ElicitationCancelled(id)).ok();
                    }
                });
                self.elicitation_responders.push(ElicitationResponder {
                    id,
                    responder,
                    _answered: answered,
                });
                self.view.state.elicitations.push(Elicitation {
                    id,
                    request,
                    opened: false,
                });
            }
        }
    }
}

/// The text of a message the agent sent one of its subagents.
fn message_text(content: impl IntoIterator<Item = acp::ContentBlock>) -> String {
    content
        .into_iter()
        .filter_map(|block| match block {
            acp::ContentBlock::Text(text) => Some(text.text),
            _ => None,
        })
        .collect()
}

/// The answer to a prompt, as the SDK would have parsed it.
fn prompt_answer(
    answer: Value,
) -> std::result::Result<acp::PromptResponse, agent_client_protocol::Error> {
    if let Some(error) = answer.get("error") {
        return Err(
            serde_json::from_value(error.clone()).unwrap_or_else(|error| {
                agent_client_protocol::Error::internal_error().data(error.to_string())
            }),
        );
    }
    serde_json::from_value(answer.get("result").cloned().unwrap_or(Value::Null))
        .map_err(|error| agent_client_protocol::Error::internal_error().data(error.to_string()))
}
