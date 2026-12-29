//! The answer to the prompt in flight, which ends its turn, and the end of a turn whose agent
//! doesn't answer once asked to stop: after [`STOP_TIMEOUT`](crate::STOP_TIMEOUT) the turn
//! ends as stopped without it, as Zed ends a stopped turn at once, and the answer, if it comes
//! later, no longer counts.

use std::sync::atomic::Ordering;

use agent_client_protocol::v1::schema as acp;
use agentz_protocol::thread::{ConnectionStatus, Entry, FailedMessage, FailedTurn};
use projects::TurnFailure;

use crate::antigravity_outcome::{AntigravityTurnFailure, is_antigravity_verification_stub};
use crate::failures::{failed_turn, failure_in_words};
use crate::logins::{auth_description, is_auth_required};
use crate::{AgentThread, AgentThreadEvent, MessageKind, QuotaExceeded, TurnPoint, error_message};

/// The number of a prompt an adopted agent had in flight: those this thread sends count from 1.
pub(crate) const ADOPTED_PROMPT: u64 = 0;

impl AgentThread {
    /// The agent answered the prompt numbered `prompt`. An answer to a prompt whose turn
    /// already ended without it is dropped.
    pub(crate) fn prompt_finished(
        &mut self,
        prompt: u64,
        result: Result<acp::PromptResponse, agent_client_protocol::Error>,
        antigravity_failure: Option<AntigravityTurnFailure>,
    ) {
        if self.prompt_in_flight != Some(prompt) {
            log::info!(
                "{} answered a prompt after its turn ended: {:?}",
                self.view.state.agent_name,
                result.as_ref().map(|response| response.stop_reason)
            );
            return;
        }
        self.prompt_in_flight = None;
        self.prompt_abandoned = None;
        self.end_prompt_turn(result, antigravity_failure, false);
    }

    /// The agent hasn't answered the prompt it was asked to stop: its turn ends without the
    /// answer, once the checkpoint a turn's end takes is in.
    pub(crate) fn stop_overdue(&mut self, prompt: u64) {
        if self.prompt_in_flight != Some(prompt) {
            return;
        }
        let Some(abandoned) = &self.prompt_abandoned else {
            return;
        };
        // Stopped more than once: the first stop's end is already on its way.
        if abandoned.swap(true, Ordering::SeqCst) {
            return;
        }
        log::warn!(
            "{} didn't stop its turn within {:?} of being asked to; ending it",
            self.view.state.agent_name,
            crate::STOP_TIMEOUT
        );
        let hook = self.turn_hook.clone();
        self.spawn(async move {
            if let Some(hook) = hook {
                hook(TurnPoint::Ended).await;
            }
            MessageKind::PromptAbandoned { prompt }
        });
    }

    /// Ends the turn of the prompt the agent didn't answer when asked to stop, unless its
    /// answer came meanwhile.
    pub(crate) fn prompt_abandoned(&mut self, prompt: u64) {
        if self.prompt_in_flight != Some(prompt) {
            return;
        }
        self.prompt_in_flight = None;
        self.prompt_abandoned = None;
        // Its own subagents stop with the turn, and an agent that doesn't answer won't say so.
        let running: Vec<String> = self
            .subagent_sessions
            .iter()
            .filter(|(_, running)| **running)
            .map(|(session, _)| session.clone())
            .collect();
        for session in running {
            self.stop_subagent(&session);
        }
        self.end_subagents();
        self.end_prompt_turn(
            Ok(acp::PromptResponse::new(acp::StopReason::Cancelled)),
            None,
            true,
        );
    }

    /// Ends the turn with its prompt's answer, unless the agent goes on with it by itself. A
    /// turn ended without the answer (`abandoned`) ends whatever the agent reports.
    fn end_prompt_turn(
        &mut self,
        result: Result<acp::PromptResponse, agent_client_protocol::Error>,
        antigravity_failure: Option<AntigravityTurnFailure>,
        abandoned: bool,
    ) {
        self.turn_cancelled = None;
        // A turn the server stopped to fail it ([`Self::fail_turn`]) fails with its reason,
        // however the agent ended it.
        let result = match self.failing_turn.take() {
            Some(reason) => Err(agent_client_protocol::Error::new(-32603, reason)),
            None => result,
        };
        self.quota_exceeded = result.as_ref().err().and_then(QuotaExceeded::of);
        match (result, antigravity_failure) {
            (Ok(_), Some(failure)) => {
                if self.view.entries.len() > self.view.state.turn_started_entries
                    && matches!(
                        self.view.entries.last(),
                        Some(Entry::AgentMessage(text)) if is_antigravity_verification_stub(text)
                    )
                {
                    self.view.entries.pop();
                    self.entry_changed(self.view.entries.len());
                }
                self.view.state.turn_error = Some(failure.message.clone().into());
                self.view.state.verification_url = failure.verification_url.clone().map(Into::into);
                self.turn_fails(FailedTurn {
                    kind: if failure.verification_url.is_some() {
                        TurnFailure::VerificationNeeded
                    } else {
                        failure_in_words(&failure.message)
                    },
                    message: failure.message,
                    verification_url: failure.verification_url,
                });
                self.message_failed(FailedMessage::TurnFailed);
                self.return_handoff();
                self.forget_instructions();
            }
            (Ok(response), None) => {
                self.note_stop_reason(response.stop_reason);
                self.last_message = None;
                // A stopped turn took the message too.
                if !std::mem::take(&mut self.handoff_in_flight).is_empty() {
                    self.emit(AgentThreadEvent::HandoffSent);
                }
            }
            // Some agents (Claude Agent, OpenCode) open sessions logged out and ask at the
            // first prompt.
            (Err(error), _) if is_auth_required(&error) => {
                self.view.state.status = ConnectionStatus::AuthRequired;
                self.found_logged_out();
                self.view.state.auth_description = auth_description(&error);
                self.turn_fails(FailedTurn {
                    kind: TurnFailure::LoginNeeded,
                    ..failed_turn(&error)
                });
                self.message_failed(FailedMessage::NeedsLogin);
                self.return_handoff();
                self.forget_instructions();
            }
            (Err(error), _) => {
                log::error!("agent prompt failed: {error:?}");
                self.view.state.turn_error = Some(error_message(&error).into());
                self.view.state.verification_url = None;
                self.turn_fails(failed_turn(&error));
                self.message_failed(FailedMessage::TurnFailed);
                self.return_handoff();
                self.forget_instructions();
            }
        }
        // A finished turn can't still be waiting on a permission answer. One carried on under
        // a message sent into it can: what the agent asks there may come first.
        if abandoned || !(self.steers_with_prompts && !self.steered_prompts.is_empty()) {
            self.cancel_turn_requests();
        }
        if !abandoned && self.turn_goes_on() {
            // The agent is done with the prompt: what's sent now comes after it.
            self.prompt_started();
            self.go_on_past_prompt();
        } else {
            self.set_working(false);
            if let Some(message) = self.after_turn.pop_front() {
                self.send_after(message);
            }
        }
    }
}
