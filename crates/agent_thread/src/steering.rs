//! Messages sent into a running turn: as prompts of their own on ACP v2 and to agents that
//! steer with prompts, or otherwise held until the turn ends. Apart from turns because the
//! user's such message shows as steering until the agent takes it in.

use std::time::SystemTime;

use agent_client_protocol::v1::schema as acp;
use agentz_protocol::thread::{ConnectionStatus, Entry, QueuedMessage};

use crate::acp_v2::STEERED_PROMPT_META;
use crate::message_parts::{MessagePart, message_markdown, trim_message};
use crate::{AfterTurn, AgentThread, MessageKind, SteeredPrompt, TaskNotice, error_message};

/// How many of the agent's waits a message sent into its turn ends
/// ([`AgentThread::message_ends_wait`]).
const WAITS_ENDED: u8 = 3;

impl AgentThread {
    pub fn steer(&mut self, id: u64, text: String) {
        self.steer_message(id, vec![MessagePart::Text(text)]);
    }

    /// Sends a message an agent wrote into the running turn, marked as coming from it. It
    /// isn't the user's, so it doesn't show as steering: it shows once the agent takes it in.
    pub fn steer_from(&mut self, text: String, from: projects::ThreadCreator) {
        self.steer_into_turn(vec![MessagePart::Text(text)], None, Some(from), None);
    }

    /// Tells the agent its delegated tasks ended, in its running turn. The notice is marked as
    /// one once the agent takes it in, as one that starts a turn is, and shows only then; one
    /// the agent doesn't take in goes once the turn ends, as [`Self::send_task_notice`] sends
    /// it.
    pub fn steer_task_notice(
        &mut self,
        text: String,
        from: projects::ThreadCreator,
        tasks: Vec<projects::ThreadId>,
    ) {
        self.steer_into_turn(
            vec![MessagePart::Text(text)],
            None,
            None,
            Some(TaskNotice { from, tasks }),
        );
    }

    /// Shows a queued message sent into the turn as steering
    /// ([`ThreadState::steering_messages`]) until it shows in the thread, from before its
    /// mentions and images are read. [`Self::steer_message`] sends it, by its id.
    ///
    /// [`ThreadState::steering_messages`]: crate::ThreadState::steering_messages
    pub fn show_steering(&mut self, message: QueuedMessage) {
        let steering = &mut self.view.state.steering_messages;
        if !steering.iter().any(|shown| shown.id == message.id) {
            steering.push(message);
        }
    }

    /// The message shown as steering ([`Self::show_steering`]) goes back to its owner's queue
    /// before it was sent.
    pub fn stop_showing_steering(&mut self, id: u64) {
        self.steering_ended(id);
    }

    /// Whether a message sent into the turn waits for the agent to take it in, which it does
    /// only once the calls its step runs return.
    pub fn has_message_to_take(&self) -> bool {
        self.steered_prompts.iter().any(|prompt| !prompt.taken)
    }

    /// Whether a call in which the agent only waits ends now for a message sent into the turn.
    /// Each message ends only the first few such calls: more than one, as a step can wait for
    /// several things in turn, but not every one, as the agent can keep a message until the turn
    /// ends (Claude Code does a slash command). It'd then start each wait again only to have it
    /// end at once, a model request each time.
    pub fn message_ends_wait(&mut self) -> bool {
        let mut ends = false;
        for prompt in &mut self.steered_prompts {
            if !prompt.taken && prompt.waits_ended < WAITS_ENDED {
                prompt.waits_ended += 1;
                ends = true;
            }
        }
        ends
    }

    /// The steered message went, or it's gone.
    pub(crate) fn steering_ended(&mut self, id: u64) {
        self.view
            .state
            .steering_messages
            .retain(|message| message.id != id);
    }

    /// Sends the user's queued message `id` into the turn the agent is working on, on ACP v2
    /// or to an agent that steers with prompts on v1 ([`ThreadState::supports_steering`]), as
    /// an ordinary prompt the agent takes in when it's ready. It shows in the thread once the
    /// agent takes it, and as steering until then. Otherwise on v1 it goes once the turn ends,
    /// and one sent while the agent isn't working goes at once, as [`Self::send_message`]
    /// sends it.
    ///
    /// Claude Agent takes such a prompt in only between steps (its SDK queues it as `next`).
    /// The server's proxy in front of its Claude Code (`agentz_server::claude_steering`) moves
    /// a running command to the background as the message arrives, so it's taken in at once
    /// and the command goes on; the turn is never stopped for it.
    ///
    /// [`ThreadState::supports_steering`]: crate::ThreadState::supports_steering
    pub fn steer_message(&mut self, id: u64, parts: Vec<MessagePart>) {
        self.steer_into_turn(parts, Some(id), None, None);
    }

    fn steer_into_turn(
        &mut self,
        parts: Vec<MessagePart>,
        steering: Option<u64>,
        from: Option<projects::ThreadCreator>,
        notice: Option<TaskNotice>,
    ) {
        let parts = trim_message(parts);
        let message_id = self.steering_message_id(steering);
        if parts.is_empty() || self.runs_in_parent {
            if let Some(id) = steering {
                self.steering_ended(id);
            }
            return;
        }
        if !self.is_working() {
            if let Some(id) = steering {
                self.steering_ended(id);
            }
            let index = self.view.entries.len();
            self.send_message_as(parts, message_id);
            if self.view.entries.len() > index {
                if let Some(notice) = notice {
                    self.mark_task_notice(index, notice);
                } else if let Some(from) = from {
                    self.view.state.prompts_from_agents.push((index, from));
                }
            }
            return;
        }
        let is_v2 = self.is_v2();
        let message = AfterTurn {
            parts,
            steering,
            from,
            notice,
            message_id,
        };
        if self.session.is_none() || !(is_v2 || self.steers_with_prompts) {
            self.after_turn.push_back(message);
            return;
        }
        // The turn's own prompt goes first, and the agent works on it before it takes this one.
        if self.waiting_prompt.is_some() || !self.prompt_started {
            self.steers_before_prompt.push(message);
            return;
        }
        let AfterTurn {
            parts,
            steering,
            from,
            notice,
            ..
        } = message;
        let Some(session) = self.session.as_ref() else {
            return;
        };
        let mut request = acp::PromptRequest::new(
            session.session_id.clone(),
            self.content_blocks(parts.clone()),
        );
        self.next_steered_prompt += 1;
        let prompt_id = self.next_steered_prompt;
        // The mark is for agentZ's v2 translation, which takes it out; a v1 agent would get it.
        if is_v2 {
            request = request.meta(acp::Meta::from_iter([(
                STEERED_PROMPT_META.to_string(),
                prompt_id.into(),
            )]));
        }
        let response = session.connection.send_request(request).block_task();
        self.steered_prompts.push_back(SteeredPrompt {
            id: prompt_id,
            steering,
            parts,
            from,
            notice,
            taken: false,
            waits_ended: 0,
        });
        self.spawn(async move {
            MessageKind::SteeredPromptFinished {
                id: prompt_id,
                result: response.await,
            }
        });
    }

    /// The agent works on the turn's prompt (`update` is of its work): the messages sent into
    /// the turn before it did go now.
    pub(crate) fn note_prompt_activity(&mut self, update: &acp::SessionUpdate) {
        if self.prompt_started || !crate::updates::is_prompt_activity(update) {
            return;
        }
        self.prompt_started();
    }

    /// See [`Self::note_prompt_activity`].
    pub(crate) fn prompt_started(&mut self) {
        self.prompt_started = true;
        for message in std::mem::take(&mut self.steers_before_prompt) {
            self.steer_into_turn(
                message.parts,
                message.steering,
                message.from,
                message.notice,
            );
        }
    }

    /// The turn ended before the agent worked on its prompt: the messages sent into it go as
    /// those it didn't take do, first.
    pub(crate) fn steers_before_prompt_after_turn(&mut self) {
        self.prompt_started = true;
        for message in std::mem::take(&mut self.steers_before_prompt)
            .into_iter()
            .rev()
        {
            self.after_turn.push_front(message);
        }
    }

    /// The agent took in a message sent into its turn: it shows in the thread now, in the
    /// turn it joined, or as a turn of its own once the one before it ended. `prompt` is its
    /// [`SteeredPrompt::id`]; without one it's the oldest not taken in yet.
    pub(crate) fn steered_prompt_taken(&mut self, session: String, prompt: Option<u64>) {
        if !self.is_own_session(&session) {
            return;
        }
        let Some(index) = self
            .steered_prompts
            .iter()
            .position(|waiting| !waiting.taken && prompt.is_none_or(|id| waiting.id == id))
        else {
            return;
        };
        self.show_steered_prompt(index);
    }

    /// Shows the message sent into the turn that the agent took in.
    fn show_steered_prompt(&mut self, index: usize) {
        let Some(prompt) = self.steered_prompts.get_mut(index) else {
            return;
        };
        prompt.taken = true;
        let message = message_markdown(&prompt.parts);
        let steering = prompt.steering;
        let from = prompt.from;
        let notice = prompt.notice.take();
        let message_id = self.steering_message_id(steering);
        if let Some(id) = steering {
            self.steering_ended(id);
        }
        let entry_index = self.view.entries.len();
        self.view
            .state
            .sent_times
            .push((entry_index, SystemTime::now()));
        self.push_entry(Entry::UserMessage(message));
        self.mark_message(message_id, Some(entry_index), true);
        if let Some(notice) = notice {
            self.mark_task_notice(entry_index, notice);
        } else if let Some(from) = from {
            self.view
                .state
                .prompts_from_agents
                .push((entry_index, from));
        }
        // The reply to it is a message of its own.
        self.new_message_due = true;
        if !self.is_working() && self.view.state.status == ConnectionStatus::Ready {
            self.start_own_work();
        }
    }

    /// The agent on v2 answered a message sent into its turn. One it took in ends with the
    /// turn it's in, at the agent's `idle`. One it didn't (a stop ends it with `-32800`) goes
    /// once the turn ends, as on v1.
    pub(crate) fn steered_prompt_finished(
        &mut self,
        id: u64,
        result: std::result::Result<acp::PromptResponse, agent_client_protocol::Error>,
    ) {
        let Some(index) = self
            .steered_prompts
            .iter()
            .position(|prompt| prompt.id == id)
        else {
            return;
        };
        if self.steers_with_prompts {
            self.prompt_steered_finished(index, result);
            return;
        }
        let Some(prompt) = self.steered_prompts.remove(index) else {
            return;
        };
        if prompt.taken {
            if let Err(error) = result {
                log::warn!(
                    "the agent's turn with a message sent into it failed: {}",
                    error_message(&error)
                );
            }
            return;
        }
        self.steered_prompt_not_taken(prompt, result);
    }

    /// The agent that steers with prompts on v1 answered a message sent into its turn. It
    /// answers one that carried the turn on once the next message carries it on, or at the
    /// turn's end, which the last one's answer is.
    fn prompt_steered_finished(
        &mut self,
        index: usize,
        result: std::result::Result<acp::PromptResponse, agent_client_protocol::Error>,
    ) {
        let answered = result
            .as_ref()
            .is_ok_and(|response| response.stop_reason != acp::StopReason::Cancelled);
        // Answered before the prompt it was sent into, it was taken in all the same.
        if answered
            && self
                .steered_prompts
                .get(index)
                .is_some_and(|prompt| !prompt.taken)
        {
            self.show_steered_prompt(index);
        }
        let Some(prompt) = self.steered_prompts.remove(index) else {
            return;
        };
        if !prompt.taken {
            self.steered_prompt_not_taken(prompt, result);
            return;
        }
        match result {
            Ok(response) => self.note_stop_reason(response.stop_reason),
            Err(error) => {
                log::error!(
                    "the agent's turn with a message sent into it failed: {}",
                    error_message(&error)
                );
                self.view.state.turn_error = Some(error_message(&error).into());
                self.turn_fails(crate::failures::failed_turn(&error));
            }
        }
        if self.working_on_its_own && !self.own_work_ending && !self.goes_on_by_report() {
            self.end_own_work();
        }
    }

    /// A message sent into the turn that the agent didn't take in (a stop ends it with
    /// `-32800`) goes once the turn ends, as on v1.
    fn steered_prompt_not_taken(
        &mut self,
        prompt: SteeredPrompt,
        result: std::result::Result<acp::PromptResponse, agent_client_protocol::Error>,
    ) {
        if let Err(error) = &result {
            log::warn!(
                "the agent didn't take a message into its turn: {}",
                error_message(error)
            );
        }
        let was_working = self.is_working();
        self.send_after(AfterTurn {
            parts: prompt.parts,
            steering: prompt.steering,
            from: prompt.from,
            notice: prompt.notice,
            message_id: None,
        });
        if !was_working {
            return;
        }
        // The turn waited for this message only.
        if self.working_on_its_own && !self.own_work_ending && !self.goes_on_by_report() {
            self.end_own_work();
        }
    }
}
