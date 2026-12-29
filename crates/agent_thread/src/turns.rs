//! Sending messages, the user's and other agents', as prompts, and the turns they start:
//! queued until the session opens, held until a turn ends, cancelled, failed and sent again.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::SystemTime;

use agent_client_protocol::v1::schema as acp;
use agentz_protocol::thread::{
    ConnectionStatus, Entry, FailedMessage, HandoffMark, ModelChoice, TurnOutcome, TurnTime,
    note_model_change,
};

use crate::antigravity_outcome::AntigravityOutcomeWatcher;
use crate::message_parts::{MessagePart, message_markdown, message_title, trim_message};
use crate::modes::is_antigravity;
use crate::{
    AfterTurn, AgentThread, AgentThreadEvent, MessageKind, SentMessage, TaskNotice, TurnPoint,
};

impl AgentThread {
    /// The user's last message didn't get through: it waits for their Retry
    /// ([`Self::retry_message`]).
    pub(crate) fn message_failed(&mut self, reason: FailedMessage) {
        if self.last_message.is_some() {
            self.view.state.failed_message = Some(reason);
            self.emit(AgentThreadEvent::MessageFailed);
        }
        // The thread shows why it didn't get through: it isn't waiting to be read.
        self.read_shown_messages();
    }

    /// The message waiting for the session can't go to it: the agent asked for a login before
    /// its session opened (and the message fails as one the agent asks for a login at does), or
    /// the session has lost the conversation. It's marked failed until the user logs in, and
    /// then goes ([`Self::send_message_that_needed_login`]), or until they retry it.
    pub(crate) fn fail_queued_prompts(&mut self, reason: FailedMessage) {
        // Only one waits: the thread works while it does, and takes no other.
        let Some(parts) = self.queued_prompts.pop() else {
            return;
        };
        self.queued_prompts.clear();
        // The handoffs it would have brought wait in `ThreadState::pending_handoffs` still.
        self.last_message = Some(SentMessage { parts });
        self.message_failed(reason);
    }

    /// Sends the message that didn't get through ([`ThreadState::failed_message`]) again, as it
    /// went, once the agent is ready for it. The thread shows it once. One that failed for the
    /// lost conversation goes to the new session, with the conversation when the server has
    /// added it ([`HandoffSource::NewSession`]), and so do the messages after it.
    ///
    /// [`ThreadState::failed_message`]: crate::ThreadState::failed_message
    /// [`HandoffSource::NewSession`]: crate::HandoffSource::NewSession
    pub fn retry_message(&mut self) {
        // Its agent stopped in the middle of the turn: a new one takes the message.
        let agent_stopped = matches!(self.view.state.status, ConnectionStatus::Failed(_));
        if self.view.state.failed_message.is_none()
            || !(agent_stopped || self.view.state.status == ConnectionStatus::Ready)
            || self.is_working()
        {
            return;
        }
        if agent_stopped {
            self.reload();
            if self.view.state.status != ConnectionStatus::Connecting {
                return;
            }
        }
        let Some(message) = self.last_message.take() else {
            return;
        };
        if self.view.state.failed_message == Some(FailedMessage::LostHistory) {
            self.view.state.lost_history = None;
        }
        self.view.state.failed_message = None;
        self.view.state.turn_error = None;
        self.view.state.verification_url = None;
        // The new reply isn't more of what the failed turn said.
        self.new_message_due = true;
        self.retrying = true;
        if agent_stopped {
            self.queued_prompts.push(message.parts);
            self.start_waiting_turn();
        } else {
            self.send_to_agent(message.parts);
        }
    }

    pub fn send(&mut self, text: String) {
        self.send_message(vec![MessagePart::Text(text)]);
    }

    /// Sends the user's message, which its client gave the id `message_id`
    /// ([`ThreadState::message_marks`]).
    ///
    /// [`ThreadState::message_marks`]: crate::ThreadState::message_marks
    pub fn send_as(&mut self, text: String, message_id: Option<u64>) {
        self.send_message_as(vec![MessagePart::Text(text)], message_id);
    }

    /// Sends a message of text and what's mentioned in it.
    pub fn send_message(&mut self, parts: Vec<MessagePart>) {
        self.send_message_as(parts, None);
    }

    /// [`Self::send_message`], of a message its client gave the id `message_id`.
    pub(crate) fn send_message_as(&mut self, parts: Vec<MessagePart>, message_id: Option<u64>) {
        let parts = trim_message(parts);
        if parts.is_empty() || self.is_working() || self.runs_in_parent {
            return;
        }
        if !self
            .view
            .entries
            .iter()
            .any(|entry| matches!(entry, Entry::UserMessage(_)))
        {
            self.emit(AgentThreadEvent::FirstPrompt(message_title(&parts)));
        }
        self.view
            .state
            .sent_times
            .push((self.view.entries.len(), SystemTime::now()));
        let index = self.view.entries.len();
        self.push_entry(Entry::UserMessage(message_markdown(&parts)));
        self.mark_message(message_id, Some(index), false);
        // The conversation shows where each handoff went, from the first message it goes with.
        for handoff in &self.view.state.pending_handoffs {
            if !self
                .view
                .state
                .handoffs
                .iter()
                .any(|mark| mark.made_at == handoff.made_at)
            {
                self.view.state.handoffs.push(HandoffMark {
                    entry: index,
                    source: handoff.source.clone(),
                    made_at: handoff.made_at,
                });
            }
        }
        self.send_shown_message(parts);
    }

    /// Sends a message the thread shows as its last already: the server's continuation, sent
    /// again as a restart cut its turn short before the agent answered it, which shows once.
    /// Sent as [`Self::send_from`] sends it when the thread doesn't show it last.
    pub fn send_again_from(&mut self, text: String, from: projects::ThreadCreator) {
        let shown = self.view.entries.len().checked_sub(1).is_some_and(|last| {
            matches!(&self.view.entries[last], Entry::UserMessage(shown) if *shown == text)
                && self.view.prompt_sender(last) == Some(from)
        });
        if !shown {
            self.send_from(text, from);
            return;
        }
        if self.is_working() || self.runs_in_parent {
            return;
        }
        self.send_shown_message(vec![MessagePart::Text(text)]);
    }

    /// Sends a message the conversation shows.
    fn send_shown_message(&mut self, parts: Vec<MessagePart>) {
        self.view.state.turn_error = None;
        self.view.state.verification_url = None;
        // A new message takes the place of one that didn't get through.
        self.view.state.failed_message = None;
        self.last_message = None;
        match self.view.state.status {
            ConnectionStatus::Ready if self.view.state.lost_history.is_some() => {
                self.last_message = Some(SentMessage { parts });
                self.message_failed(FailedMessage::LostHistory);
            }
            ConnectionStatus::Ready => self.send_to_agent(parts),
            ConnectionStatus::Connecting => {
                self.queued_prompts.push(parts);
                self.start_waiting_turn();
            }
            // As if the agent had asked for the login at it: the user retries it once logged in.
            ConnectionStatus::AuthRequired => {
                self.last_message = Some(SentMessage { parts });
                self.message_failed(FailedMessage::NeedsLogin);
            }
            ConnectionStatus::Failed(_) => self.read_shown_messages(),
        }
    }

    /// Sends a message once no turn is running.
    pub fn send_after_turn(&mut self, parts: Vec<MessagePart>) {
        self.send_after_turn_as(parts, None);
    }

    /// [`Self::send_after_turn`], of the user's message its client gave the id `message_id`.
    pub fn send_after_turn_as(&mut self, parts: Vec<MessagePart>, message_id: Option<u64>) {
        self.send_after(AfterTurn {
            parts,
            steering: None,
            from: None,
            notice: None,
            message_id,
        });
    }

    pub(crate) fn send_after(&mut self, mut message: AfterTurn) {
        // A steering message keeps its client's id while the queue shows it.
        message.message_id = message
            .message_id
            .or_else(|| self.steering_message_id(message.steering));
        if self.is_working() {
            self.mark_message(message.message_id, None, false);
            self.after_turn.push_back(message);
            return;
        }
        if let Some(id) = message.steering {
            self.steering_ended(id);
        }
        // A failed agent takes nothing: the server tells it again once it's back.
        if message.notice.is_some() && matches!(self.view.state.status, ConnectionStatus::Failed(_))
        {
            return;
        }
        let index = self.view.entries.len();
        self.send_message_as(message.parts, message.message_id);
        if self.view.entries.len() > index {
            if let Some(notice) = message.notice {
                self.mark_task_notice(index, notice);
            } else if let Some(from) = message.from {
                self.view.state.prompts_from_agents.push((index, from));
            }
        }
    }

    /// Sends the first message waiting for the turn to end, once it has.
    pub(crate) fn send_next_after_turn(&mut self) {
        if self.is_working() {
            return;
        }
        if let Some(message) = self.after_turn.pop_front() {
            self.send_after(message);
        }
    }

    /// Drops the messages waiting for the turn to end, with the agent they were for. Tasks'
    /// notices among them, and those sent into the turn, are the server's to tell again.
    pub(crate) fn clear_after_turn(&mut self) {
        self.steers_before_prompt_after_turn();
        for message in std::mem::take(&mut self.after_turn) {
            self.drop_held_message(message.message_id);
            if let Some(id) = message.steering {
                self.steering_ended(id);
            }
        }
    }

    /// Whether the thread has word of `task`'s end to tell the agent: waiting for the turn to
    /// end, or sent into it with no answer yet.
    pub fn holds_task_notice(&self, task: projects::ThreadId) -> bool {
        // A notice steered before the turn's prompt started waits with the steers held for
        // it; missing it there had the server announce the task again on every change.
        self.after_turn
            .iter()
            .chain(&self.steers_before_prompt)
            .any(|message| {
                message
                    .notice
                    .as_ref()
                    .is_some_and(|notice| notice.tasks.contains(&task))
            })
            || self.steered_prompts.iter().any(|prompt| {
                prompt
                    .notice
                    .as_ref()
                    .is_some_and(|notice| notice.tasks.contains(&task))
            })
    }

    /// Drops word of `task`'s end that hasn't reached the agent, as the agent read it with
    /// `task_status` or sent the task more work. A notice of other tasks too still goes. One
    /// already sent into the turn still goes as a message, but no longer counts as its notice.
    pub fn forget_task_notice(&mut self, task: projects::ThreadId) {
        for prompt in &mut self.steered_prompts {
            if let Some(notice) = &mut prompt.notice {
                notice.tasks.retain(|held| *held != task);
                if notice.tasks.is_empty() {
                    prompt.notice = None;
                }
            }
        }
        let forget = |message: &mut AfterTurn| {
            let Some(notice) = &mut message.notice else {
                return true;
            };
            notice.tasks.retain(|held| *held != task);
            !notice.tasks.is_empty()
        };
        self.after_turn.retain_mut(forget);
        self.steers_before_prompt.retain_mut(forget);
    }

    /// Sends a message an agent wrote, marked as coming from it.
    pub fn send_from(&mut self, text: String, from: projects::ThreadCreator) {
        let index = self.view.entries.len();
        self.send(text);
        if self.view.entries.len() > index {
            self.view.state.prompts_from_agents.push((index, from));
        }
    }

    /// Tells the agent its delegated tasks ended, in a message that isn't shown as the user's.
    pub fn send_task_notice(
        &mut self,
        text: String,
        from: projects::ThreadCreator,
        tasks: Vec<projects::ThreadId>,
    ) {
        self.send_after(AfterTurn {
            parts: vec![MessagePart::Text(text)],
            steering: None,
            from: None,
            notice: Some(TaskNotice { from, tasks }),
            message_id: None,
        });
    }

    /// Marks the message at `index` as a notice of ended tasks: not the user's, and shown as
    /// the tasks' results.
    pub(crate) fn mark_task_notice(&mut self, index: usize, notice: TaskNotice) {
        self.view
            .state
            .prompts_from_agents
            .push((index, notice.from));
        self.view.state.task_notices.push(index);
        self.view
            .state
            .announced_tasks
            .push((index, notice.tasks.clone()));
        self.emit(AgentThreadEvent::TaskNoticeSent(notice.tasks));
    }

    /// The message as the agent takes it.
    pub(crate) fn content_blocks(&self, parts: Vec<MessagePart>) -> Vec<acp::ContentBlock> {
        let capabilities = &self.view.state.capabilities.prompt_capabilities;
        parts
            .into_iter()
            .filter_map(|part| {
                let part = match part {
                    // Attached before the agent said it takes none, or for another agent: it
                    // gets the file the image is kept in.
                    MessagePart::Image { id, data } if !capabilities.image => {
                        match &self.attachments {
                            Some(attachments) => MessagePart::File {
                                path: attachments.path(&id),
                                contents: None,
                            },
                            None => MessagePart::Image { id, data },
                        }
                    }
                    part => part,
                };
                part.into_content_block(capabilities.embedded_context, capabilities.image)
            })
            .collect()
    }

    pub(crate) fn send_to_agent(&mut self, parts: Vec<MessagePart>) {
        // It goes once the session has the thread's settings, so its turn runs on them.
        if self.choices_run.is_some() {
            self.queued_prompts.push(parts);
            self.start_waiting_turn();
            return;
        }
        self.remember_session();
        if self.session.is_none() {
            return;
        }
        self.read_shown_messages();
        let mut prompt = self.content_blocks(parts.clone());
        let handoffs = std::mem::take(&mut self.view.state.pending_handoffs);
        let embedded = self
            .view
            .state
            .capabilities
            .prompt_capabilities
            .embedded_context;
        // Embedded, the agent tells them from the message: replays show only the message.
        let blocks = handoffs.iter().map(|handoff| {
            if embedded {
                acp::ContentBlock::Resource(acp::EmbeddedResource::new(
                    acp::EmbeddedResourceResource::TextResourceContents(
                        acp::TextResourceContents::new(handoff.text.clone(), "agentz://handoff")
                            .mime_type("text/markdown".to_string()),
                    ),
                ))
            } else {
                acp::ContentBlock::Text(acp::TextContent::new(handoff.text.clone()))
            }
        });
        prompt.splice(0..0, blocks);
        self.wrap_in_instructions(&parts, &mut prompt);
        self.handoff_in_flight = handoffs;
        self.last_message = Some(SentMessage { parts });
        let Some(session) = &self.session else {
            return;
        };
        let request = acp::PromptRequest::new(session.session_id.clone(), prompt);
        let connection = session.connection.clone();
        let antigravity_watcher = is_antigravity(self.view.state.agent_info.as_ref()).then(|| {
            AntigravityOutcomeWatcher::from_command(
                self.view.state.command.as_ref(),
                session.session_id.0.as_ref(),
            )
        });
        // The prompt's turn ends the work, if the agent was working on its own.
        self.working_on_its_own = false;
        self.own_work_ending = false;
        self.name_waiting_turn();
        self.set_working(true);
        #[cfg(unix)]
        self.note_first_prompt();
        self.prompts_sent += 1;
        let prompt_number = self.prompts_sent;
        self.prompt_in_flight = Some(prompt_number);
        self.prompt_started = false;
        let abandoned = Arc::new(AtomicBool::new(false));
        self.prompt_abandoned = Some(abandoned.clone());
        let Some(hook) = self.turn_hook.clone() else {
            self.spawn(async move {
                let watcher = capture_antigravity_baseline(antigravity_watcher).await;
                let result = connection.send_request(request).block_task().await;
                let antigravity_failure = check_antigravity_outcome(watcher, &result).await;
                MessageKind::PromptFinished {
                    prompt: prompt_number,
                    result,
                    antigravity_failure,
                }
            });
            return;
        };
        let cancelled = Arc::new(AtomicBool::new(false));
        self.turn_cancelled = Some(cancelled.clone());
        let message = self
            .view
            .entries
            .iter()
            .rposition(|entry| matches!(entry, Entry::UserMessage(_)));
        self.spawn(async move {
            hook(TurnPoint::Starting { message }).await;
            let watcher = capture_antigravity_baseline(antigravity_watcher).await;
            let response = if cancelled.load(Ordering::SeqCst) {
                Ok(acp::PromptResponse::new(acp::StopReason::Cancelled))
            } else {
                connection.send_request(request).block_task().await
            };
            let antigravity_failure = check_antigravity_outcome(watcher, &response).await;
            // A turn ended without this answer took its checkpoint as it ended.
            if !abandoned.load(Ordering::SeqCst) {
                hook(TurnPoint::Ended).await;
            }
            MessageKind::PromptFinished {
                prompt: prompt_number,
                result: response,
                antigravity_failure,
            }
        });
    }

    /// Stops the current turn and has it fail with `reason`, with Retry, as a turn the agent
    /// failed does: for what the server knows ends the turn while the agent would keep
    /// retrying (its account's Network exit can't be reached).
    pub fn fail_turn(&mut self, reason: String) {
        if !self.is_working() || self.runs_in_parent {
            return;
        }
        self.failing_turn = Some(reason);
        self.cancel();
    }

    /// Asks the agent to stop the current turn.
    pub fn cancel(&mut self) {
        if !self.is_working() || self.runs_in_parent {
            return;
        }
        log::info!("stopping {}'s turn", self.view.state.agent_name);
        if let Some(cancelled) = &self.turn_cancelled {
            cancelled.store(true, Ordering::SeqCst);
        }
        if let Some(session) = &self.session {
            if let Err(error) = session
                .connection
                .send_notification(acp::CancelNotification::new(session.session_id.clone()))
            {
                log::error!("failed to cancel the agent's turn: {error:?}");
            }
            if let Some(prompt) = self.prompt_in_flight {
                // An agent that doesn't answer (Claude Agent retrying a request while the
                // network is down) would keep the turn running for as long as it likes.
                self.spawn(async move {
                    tokio::time::sleep(crate::STOP_TIMEOUT).await;
                    MessageKind::StopOverdue { prompt }
                });
            } else if !self.queued_prompts.is_empty() {
                // Its prompt waits for the session's settings and hasn't gone: it never will.
                self.queued_prompts.clear();
                self.turn_outcome = TurnOutcome::Stopped;
                self.set_working(false);
                self.send_next_after_turn();
            }
        } else {
            self.queued_prompts.clear();
            self.set_working(false);
            self.send_next_after_turn();
        }
        self.cancel_permission_requests();
        self.cancel_compactions();
        // No prompt's answer will end it, so it ends now. The agent reports what it does next.
        if self.working_on_its_own {
            self.turn_outcome = TurnOutcome::Stopped;
            self.end_own_work();
        }
    }

    /// How the agent ended its prompt, for the turn's record: stopped, refused, or cut at its
    /// output limit. A stop or failure earlier in the turn holds; otherwise the last answer
    /// says how the turn ended.
    pub(crate) fn note_stop_reason(&mut self, stop_reason: acp::StopReason) {
        match stop_reason {
            acp::StopReason::Cancelled => {
                self.stop_running_tool_calls();
                self.turn_outcome = TurnOutcome::Stopped;
            }
            _ if matches!(
                self.turn_outcome,
                TurnOutcome::Stopped | TurnOutcome::Failed
            ) => {}
            acp::StopReason::Refusal => self.turn_outcome = TurnOutcome::Refused,
            acp::StopReason::MaxTokens => self.turn_outcome = TurnOutcome::OutputLimit,
            _ => self.turn_outcome = TurnOutcome::Completed,
        }
        self.view.state.last_stop_reason = Some(stop_reason);
    }

    pub(crate) fn set_working(&mut self, working: bool) {
        if working {
            // The agent went on, with the result it was due to bring or with a new prompt.
            self.background_result_due = false;
            // A prediction of the next prompt is about the turn that ended, as Claude Agent
            // withdraws its own once work starts.
            self.view.state.prompt_suggestion = None;
        }
        if !working {
            self.working_on_its_own = false;
            self.own_work_ending = false;
            self.turn_waits_for_session = false;
            self.steers_before_prompt_after_turn();
        }
        if working == self.is_working() {
            return;
        }
        let outcome = std::mem::take(&mut self.turn_outcome);
        if !working {
            self.end_pending_tool_calls(outcome);
        }
        // One that failed before it was stopped is a stopped one.
        let failure = self
            .turn_failure
            .take()
            .filter(|_| outcome == TurnOutcome::Failed);
        // Quiet work of the agent's own ends as if it never was: the turn it went on with is
        // put back, now with the compaction, and its owner hears of no turn.
        if !working && self.quiet_since.take().is_some() {
            if let Some(turn) = self.reopened_turn.take() {
                self.view.state.finished_turns.push(TurnTime {
                    entries_end: self.view.entries.len(),
                    ..turn
                });
                self.conversation_revision += 1;
            }
            self.view.state.turn_started_at = None;
            self.view.state.turn_started_on = None;
            self.view.state.turn_model_changes.clear();
            return;
        }
        self.reopened_turn = None;
        // Named by what it started on (`design/composer-subthreads`, topic 5 A); a turn from
        // before that was kept is named by what it has now.
        let started_on = self
            .view
            .state
            .turn_started_on
            .take()
            .unwrap_or_else(|| self.current_model_choice());
        if !working
            && let Some(duration) = self
                .view
                .state
                .turn_started_at
                .and_then(|started| started.elapsed().ok())
        {
            self.view.state.finished_turns.push(TurnTime {
                entries_start: self
                    .view
                    .state
                    .turn_started_entries
                    .min(self.view.entries.len()),
                entries_end: self.view.entries.len(),
                duration,
                agent: self.agent.clone(),
                model: started_on.model,
                effort: started_on.effort,
                model_changes: std::mem::take(&mut self.view.state.turn_model_changes),
                outcome,
                ended_at: Some(SystemTime::now()),
                failure,
            });
            if std::mem::take(&mut self.retrying)
                && !matches!(outcome, TurnOutcome::Failed | TurnOutcome::Stopped)
            {
                self.forget_retried_failures();
            }
            self.conversation_revision += 1;
        }
        self.view.state.turn_model_changes.clear();
        self.view.state.turn_started_on = working.then(|| self.current_model_choice());
        if working {
            self.view.state.turn_started_entries = self.view.entries.len();
        }
        self.view.state.turn_started_at = working.then(SystemTime::now);
        if !working {
            self.warn_of_standing_blocks();
        }
        if !self.is_quiet_work() {
            self.emit(AgentThreadEvent::WorkingChanged(working));
        }
    }

    /// The model and effort the session has chosen now.
    pub(crate) fn current_model_choice(&self) -> ModelChoice {
        ModelChoice {
            model: self.view.model_name(),
            effort: self.view.effort_name(),
        }
    }

    /// A message sent while the session opened, or while it was given the thread's settings
    /// again (a session loaded after a restart opens on the agent's defaults), started its turn
    /// before the session had them, so the turn would be named by nothing or by the agent's
    /// defaults. It runs on what the session has as its prompt goes, unless the user changed it
    /// in the meantime.
    fn name_waiting_turn(&mut self) {
        if std::mem::take(&mut self.turn_waits_for_session)
            && self.view.state.turn_model_changes.is_empty()
        {
            self.view.state.turn_started_on = Some(self.current_model_choice());
        }
    }

    /// Starts the turn of a prompt that waits for the session ([`Self::name_waiting_turn`]).
    fn start_waiting_turn(&mut self) {
        if !self.is_working() {
            self.turn_waits_for_session = true;
        }
        self.set_working(true);
    }

    /// Notes the user's change of the model or effort from `before` while a turn runs, where
    /// the conversation is now, for its divider in the turn.
    pub(crate) fn note_turn_model_change(&mut self, before: ModelChoice) {
        if !self.is_working() || self.is_quiet_work() {
            return;
        }
        let after = self.current_model_choice();
        let entry = self.view.entries.len();
        note_model_change(
            &mut self.view.state.turn_model_changes,
            entry,
            before,
            after,
        );
    }
}

async fn capture_antigravity_baseline(
    watcher: Option<AntigravityOutcomeWatcher>,
) -> Option<AntigravityOutcomeWatcher> {
    let mut watcher = watcher?;
    tokio::task::spawn_blocking(move || {
        watcher.capture_baseline();
        watcher
    })
    .await
    .ok()
}

async fn check_antigravity_outcome(
    watcher: Option<AntigravityOutcomeWatcher>,
    result: &Result<acp::PromptResponse, agent_client_protocol::Error>,
) -> Option<crate::antigravity_outcome::AntigravityTurnFailure> {
    let watcher = watcher?;
    let Ok(response) = result else {
        return None;
    };
    let stop_reason = response.stop_reason;
    tokio::task::spawn_blocking(move || watcher.check(stop_reason))
        .await
        .ok()
        .flatten()
}
