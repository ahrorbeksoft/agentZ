//! The conversation as the server keeps it ([`Transcript`]), so a thread opens with all of it
//! even when its agent replays only the end, or nothing. Apart from sessions: it's the server's
//! copy, not the agent's.

use std::time::SystemTime;

use agentz_protocol::thread::{
    AgentUpdate, ConnectionStatus, ContextUsage, EditMark, Entry, HandoffMark, KeyedPlan, PlanItem,
    ReplacedPart, SecretRequest, SessionDefaults, TurnTime, replaced_message_count,
};
use serde::{Deserialize, Serialize};

use crate::{AgentThread, DeliveredInstructions};

/// A thread's conversation as its server keeps it, as t3code keeps each thread's messages, so
/// the thread opens with all of it: an agent's `session/load` may replay only the end of a long
/// conversation, and some can't replay at all.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Transcript {
    pub entries: Vec<Entry>,
    pub plan: Vec<PlanItem>,
    pub plans: Vec<KeyedPlan>,
    pub finished_turns: Vec<TurnTime>,
    pub prompts_from_agents: Vec<(usize, projects::ThreadCreator)>,
    pub task_notices: Vec<usize>,
    pub announced_tasks: Vec<(usize, Vec<projects::ThreadId>)>,
    pub sent_times: Vec<(usize, SystemTime)>,
    pub handoffs: Vec<HandoffMark>,
    pub agent_updates: Vec<AgentUpdate>,
    /// The session's settings as the thread last had them, for its next session.
    pub choices: Option<SessionDefaults>,
    /// How full the agent's context was when it last said, shown until it says again.
    pub usage: Option<ContextUsage>,
    /// What the user's edits of earlier messages replaced, in order.
    pub edits: Vec<ReplacedPart>,
    /// The instructions the agent has in its session ([`AgentThread::set_instructions`]).
    pub instructions: Option<DeliveredInstructions>,
    /// The secrets asked for (`request_secret`), with their outcomes and files, never values.
    pub secret_requests: Vec<SecretRequest>,
}

/// A [`Transcript`] borrowed from its thread, which saves in the same form. The server saves
/// it every few seconds while the thread works, and copying a long conversation each time
/// left it holding many times the conversation's size in memory.
#[derive(Clone, Copy, Debug, Serialize)]
pub struct TranscriptRef<'a> {
    pub entries: &'a [Entry],
    pub plan: &'a [PlanItem],
    pub plans: &'a [KeyedPlan],
    pub finished_turns: &'a [TurnTime],
    pub prompts_from_agents: &'a [(usize, projects::ThreadCreator)],
    pub task_notices: &'a [usize],
    pub announced_tasks: &'a [(usize, Vec<projects::ThreadId>)],
    pub sent_times: &'a [(usize, SystemTime)],
    pub handoffs: &'a [HandoffMark],
    pub agent_updates: &'a [AgentUpdate],
    pub choices: Option<&'a SessionDefaults>,
    pub usage: Option<ContextUsage>,
    pub edits: &'a [ReplacedPart],
    pub instructions: Option<&'a DeliveredInstructions>,
    pub secret_requests: &'a [SecretRequest],
}

impl From<TranscriptRef<'_>> for Transcript {
    fn from(transcript: TranscriptRef<'_>) -> Self {
        Self {
            entries: transcript.entries.to_vec(),
            plan: transcript.plan.to_vec(),
            plans: transcript.plans.to_vec(),
            finished_turns: transcript.finished_turns.to_vec(),
            prompts_from_agents: transcript.prompts_from_agents.to_vec(),
            task_notices: transcript.task_notices.to_vec(),
            announced_tasks: transcript.announced_tasks.to_vec(),
            sent_times: transcript.sent_times.to_vec(),
            handoffs: transcript.handoffs.to_vec(),
            agent_updates: transcript.agent_updates.to_vec(),
            choices: transcript.choices.cloned(),
            usage: transcript.usage,
            edits: transcript.edits.to_vec(),
            instructions: transcript.instructions.cloned(),
            secret_requests: transcript.secret_requests.to_vec(),
        }
    }
}

impl AgentThread {
    /// The server is reading the transcript before the session opens ([`Self::transcript_loaded`]).
    /// Call it right after starting, before any of the agent's messages are handled.
    pub fn expect_transcript(&mut self) {
        self.transcript_pending = true;
    }

    /// Whether the server's read of the transcript is still awaited.
    pub fn is_transcript_pending(&self) -> bool {
        self.transcript_pending
    }

    /// Puts in what the server read, and opens the session if the agent connected meanwhile.
    /// `None` is a thread with nothing kept (or a read that failed, logged by the server).
    pub fn transcript_loaded(&mut self, transcript: Option<Transcript>) {
        if !self.transcript_pending {
            return;
        }
        self.transcript_pending = false;
        if let Some(transcript) = transcript {
            self.restore_transcript_over_new_entries(transcript);
        }
        for update in std::mem::take(&mut self.pending_agent_updates) {
            self.mark_agent_updated(&update.agent_id, &update.name, &update.version);
        }
        if self.view.state.status == ConnectionStatus::Connecting {
            self.open_session();
        }
    }

    /// [`Self::restore_transcript`], with what was added while the read was in flight kept as
    /// newer entries. The session doesn't open before the read, so those can only be prompts
    /// and server marks appended after the conversation the file holds.
    fn restore_transcript_over_new_entries(&mut self, transcript: Transcript) {
        if transcript.entries.is_empty() && transcript.edits.is_empty() {
            return;
        }
        let offset = transcript.entries.len();
        let current_entries = std::mem::take(&mut self.view.entries);
        let current_plan = std::mem::take(&mut self.view.state.plan);
        let current_plans = std::mem::take(&mut self.view.state.plans);
        let current_finished_turns = std::mem::take(&mut self.view.state.finished_turns);
        let current_prompts = std::mem::take(&mut self.view.state.prompts_from_agents);
        let current_notices = std::mem::take(&mut self.view.state.task_notices);
        let current_announced = std::mem::take(&mut self.view.state.announced_tasks);
        let current_sent_times = std::mem::take(&mut self.view.state.sent_times);
        let current_handoffs = std::mem::take(&mut self.view.state.handoffs);
        let current_updates = std::mem::take(&mut self.view.state.agent_updates);
        let current_usage = self.view.state.usage.take();
        let current_edits = std::mem::take(&mut self.replaced);
        let current_choices = self.choices.take();
        let current_instructions = self.instructions_delivered.take();

        self.view.entries = transcript.entries;
        self.view.entries.extend(current_entries);
        self.view.state.plan = if current_plan.is_empty() {
            transcript.plan
        } else {
            current_plan
        };
        self.view.state.plans = if current_plans.is_empty() {
            transcript.plans
        } else {
            current_plans
        };
        self.view.state.finished_turns = transcript.finished_turns;
        self.view
            .state
            .finished_turns
            .extend(current_finished_turns.into_iter().map(|mut turn| {
                turn.entries_start += offset;
                turn.entries_end += offset;
                turn
            }));
        self.view.state.prompts_from_agents = transcript.prompts_from_agents;
        self.view.state.prompts_from_agents.extend(
            current_prompts
                .into_iter()
                .map(|(index, creator)| (index + offset, creator)),
        );
        self.view.state.task_notices = transcript.task_notices;
        self.view
            .state
            .task_notices
            .extend(current_notices.into_iter().map(|index| index + offset));
        self.view.state.announced_tasks = transcript.announced_tasks;
        self.view.state.announced_tasks.extend(
            current_announced
                .into_iter()
                .map(|(index, tasks)| (index + offset, tasks)),
        );
        self.view.state.sent_times = transcript.sent_times;
        self.view.state.sent_times.extend(
            current_sent_times
                .into_iter()
                .map(|(index, time)| (index + offset, time)),
        );
        self.view.state.handoffs = transcript.handoffs;
        self.view
            .state
            .handoffs
            .extend(current_handoffs.into_iter().map(|mut mark| {
                mark.entry += offset;
                mark
            }));
        self.view.state.agent_updates = transcript.agent_updates;
        self.view
            .state
            .agent_updates
            .extend(current_updates.into_iter().map(|mut update| {
                update.entry += offset;
                update
            }));
        self.choices = current_choices.or(transcript.choices);
        self.view.state.usage = current_usage.or(transcript.usage);
        self.replaced = transcript.edits;
        self.replaced
            .extend(current_edits.into_iter().map(|mut part| {
                part.mark.entry += offset;
                part
            }));
        self.view.state.edits = self.replaced.iter().map(|part| part.mark).collect();
        self.instructions_delivered = current_instructions.or(transcript.instructions);
        let current_secrets = std::mem::take(&mut self.view.state.secret_requests);
        self.view.state.secret_requests =
            crate::secret_requests::restored(transcript.secret_requests);
        self.view.state.secret_requests.extend(current_secrets);
        self.entry_changed(0);
        self.has_conversation = true;
    }

    /// Starts with the conversation the server kept ([`Self::transcript`]). Set it right after
    /// starting: the session opens once the agent has connected.
    pub fn restore_transcript(&mut self, transcript: Transcript) {
        // An edit of the first message leaves no entries, only what it replaced.
        if transcript.entries.is_empty() && transcript.edits.is_empty() {
            return;
        }
        self.view.entries = transcript.entries;
        self.view.state.plan = transcript.plan;
        self.view.state.plans = transcript.plans;
        self.view.state.finished_turns = transcript.finished_turns;
        self.view.state.prompts_from_agents = transcript.prompts_from_agents;
        self.view.state.task_notices = transcript.task_notices;
        self.view.state.announced_tasks = transcript.announced_tasks;
        self.view.state.sent_times = transcript.sent_times;
        self.view.state.handoffs = transcript.handoffs;
        self.view.state.agent_updates = transcript.agent_updates;
        self.choices = transcript.choices;
        self.view.state.usage = transcript.usage;
        self.view.state.edits = transcript.edits.iter().map(|part| part.mark).collect();
        self.replaced = transcript.edits;
        self.instructions_delivered = transcript.instructions;
        self.view.state.secret_requests =
            crate::secret_requests::restored(transcript.secret_requests);
        self.entry_changed(0);
        self.has_conversation = true;
    }

    /// Changes whenever [`Self::transcript`] does, and is `None` while that is.
    pub fn conversation_revision(&self) -> Option<u64> {
        self.has_conversation.then_some(self.conversation_revision)
    }

    /// The conversation for the server to keep, once the thread has all of it: not while its
    /// session is still replaying it.
    pub fn transcript(&self) -> Option<TranscriptRef<'_>> {
        self.has_conversation.then(|| TranscriptRef {
            entries: &self.view.entries,
            plan: &self.view.state.plan,
            plans: &self.view.state.plans,
            finished_turns: &self.view.state.finished_turns,
            prompts_from_agents: &self.view.state.prompts_from_agents,
            task_notices: &self.view.state.task_notices,
            announced_tasks: &self.view.state.announced_tasks,
            sent_times: &self.view.state.sent_times,
            handoffs: &self.view.state.handoffs,
            agent_updates: &self.view.state.agent_updates,
            choices: self.choices.as_ref(),
            usage: self.view.state.usage,
            edits: &self.replaced,
            instructions: self.instructions_delivered.as_ref(),
            secret_requests: &self.view.state.secret_requests,
        })
    }

    /// Marks where the agent started again on a new version of itself, after what the
    /// conversation has so far, for its divider. A conversation with nothing in it has nowhere
    /// to show it.
    pub fn mark_agent_updated(&mut self, agent_id: &str, name: &str, version: &str) {
        if self.view.entries.is_empty() {
            if self.transcript_pending {
                self.pending_agent_updates.push(AgentUpdate {
                    entry: 0,
                    agent_id: agent_id.to_string(),
                    name: name.to_string(),
                    version: version.to_string(),
                });
            }
            return;
        }
        self.view.state.agent_updates.push(AgentUpdate {
            entry: self.view.entries.len(),
            agent_id: agent_id.to_string(),
            name: name.to_string(),
            version: version.to_string(),
        });
        self.conversation_revision += 1;
    }

    /// Cuts the conversation before the user message at `entry`, for an edit of it: what
    /// comes from there on is kept to show where it was ([`ThreadState::edits`]), and the
    /// records of the turns, marks and times there go. The server then starts the agent again
    /// in a new session ([`agentz_protocol::Request::EditMessage`]). `None` when `entry` isn't
    /// a user message.
    ///
    /// [`ThreadState::edits`]: crate::ThreadState::edits
    pub fn replace_from(&mut self, entry: usize) -> Option<EditMark> {
        if !matches!(self.view.entries.get(entry), Some(Entry::UserMessage(_))) {
            return None;
        }
        let entries = self.view.entries.split_off(entry);
        let mark = EditMark {
            entry,
            messages: replaced_message_count(&entries),
            made_at: SystemTime::now(),
        };
        let state = &mut self.view.state;
        state
            .finished_turns
            .retain(|turn| turn.entries_end <= entry);
        state
            .prompts_from_agents
            .retain(|(index, _)| *index < entry);
        state.task_notices.retain(|index| *index < entry);
        state.announced_tasks.retain(|(index, _)| *index < entry);
        state.sent_times.retain(|(index, _)| *index < entry);
        state.handoffs.retain(|mark| mark.entry < entry);
        // An update marked at `entry` came before the edited message, so it stays.
        state.agent_updates.retain(|mark| mark.entry <= entry);
        // Edits within what's replaced go with it.
        state.edits.retain(|mark| mark.entry < entry);
        state.edits.push(mark);
        // The new session's context holds none of it.
        state.usage = None;
        self.replaced.retain(|part| part.mark.entry < entry);
        self.replaced.push(ReplacedPart { mark, entries });
        self.entry_changed(entry);
        Some(mark)
    }

    /// What the edit made at `made_at` replaced.
    pub fn replaced_entries(&self, made_at: SystemTime) -> Option<&[Entry]> {
        self.replaced
            .iter()
            .find(|part| part.mark.made_at == made_at)
            .map(|part| part.entries.as_slice())
    }
}
