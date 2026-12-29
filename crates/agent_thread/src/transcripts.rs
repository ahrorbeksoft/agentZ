//! The conversation as the server keeps it ([`Transcript`]), so a thread opens with all of it
//! even when its agent replays only the end, or nothing. Apart from sessions: it's the server's
//! copy, not the agent's.

use std::time::SystemTime;

use agentz_protocol::mcp_sign_in::McpSignInCard;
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
    #[serde(default)]
    pub mcp_sign_in_cards: Vec<McpSignInCard>,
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
    pub mcp_sign_in_cards: &'a [McpSignInCard],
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
            mcp_sign_in_cards: transcript.mcp_sign_in_cards.to_vec(),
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
    /// `None` is a thread with nothing kept, or nothing that could be read, which the server
    /// says in a notice ([`Self::add_notice`]).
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
        let current_cards = std::mem::take(&mut self.view.state.mcp_sign_in_cards);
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
        // A message sent meanwhile has started its turn already.
        if self.view.is_working() {
            self.view.state.turn_started_entries += offset;
        }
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
        // A card the file kept can no longer hold a call's wait — its waiter died with
        // the last server — so it comes back quiet, still offering the sign-in. The
        // cards the live thread made since keep their waiting.
        self.view.state.mcp_sign_in_cards = transcript.mcp_sign_in_cards;
        for card in &mut self.view.state.mcp_sign_in_cards {
            card.waiting = false;
        }
        self.view
            .state
            .mcp_sign_in_cards
            .extend(current_cards.into_iter().map(|mut card| {
                card.entry += offset;
                card
            }));
        self.choices = current_choices.or(transcript.choices);
        self.show_opening_choices();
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
        self.view.state.mcp_sign_in_cards = transcript.mcp_sign_in_cards;
        // No wait survives a restart — the cards come back quiet, still actionable.
        for card in &mut self.view.state.mcp_sign_in_cards {
            card.waiting = false;
        }
        self.choices = transcript.choices;
        self.show_opening_choices();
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

    /// Whether something changed since `saved`, a [`Self::conversation_revision`], that can't
    /// wait for a turn's work to pile up: a message of the user's, or the turn's end.
    pub fn saves_soon(&self, saved: Option<u64>) -> bool {
        !self.is_working() || saved.is_none_or(|saved| saved < self.user_message_revision)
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
            mcp_sign_in_cards: &self.view.state.mcp_sign_in_cards,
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

    /// A card asking the user to sign `server` in, shown after `tool_call_id`'s entry —
    /// or the conversation's end when the call isn't an entry of it (`requested_by`
    /// still names it). `waiting` while the call holds on the answer; a mid-thread
    /// notice that holds nothing comes `waiting: false`.
    pub fn add_mcp_sign_in_card(
        &mut self,
        server: &str,
        url: String,
        url_fingerprint: String,
        requested_by: Option<String>,
        waiting: bool,
    ) {
        let entry = requested_by
            .as_deref()
            .and_then(|tool_call_id| {
                self.view.entries.iter().position(|entry| {
                    matches!(entry, Entry::ToolCall(tool_call) if tool_call.id.0.as_ref() == tool_call_id)
                })
            })
            .map_or(self.view.entries.len(), |position| position + 1);
        self.view.state.mcp_sign_in_cards.push(McpSignInCard {
            entry,
            server: server.to_string(),
            url,
            requested_by,
            turn_started_at: self.view.state.turn_started_at,
            waiting,
            signed_in: false,
            notify_on_sign_in: false,
            url_fingerprint,
        });
        self.conversation_revision += 1;
    }

    /// A mid-thread notice that `server` needs a sign-in, in the turn started at
    /// `turn_started_at`: once per turn, and a notice still unanswered from an earlier
    /// turn moves down to the conversation's end rather than a second, identical card
    /// showing under it. Whether the conversation changed.
    pub fn show_mcp_sign_in_notice(
        &mut self,
        server: &str,
        url: String,
        url_fingerprint: String,
        turn_started_at: SystemTime,
    ) -> bool {
        let end = self.view.entries.len();
        let cards = &mut self.view.state.mcp_sign_in_cards;
        if cards
            .iter()
            .any(|card| card.server == server && card.turn_started_at == Some(turn_started_at))
        {
            return false;
        }
        if let Some(card) = cards
            .iter_mut()
            .rev()
            .find(|card| card.server == server && card.requested_by.is_none() && !card.signed_in)
        {
            card.entry = end;
            card.turn_started_at = Some(turn_started_at);
            card.url = url;
            card.url_fingerprint = url_fingerprint;
            self.conversation_revision += 1;
            return true;
        }
        self.add_mcp_sign_in_card(server, url, url_fingerprint, None, false);
        true
    }

    /// The wait's end without a sign-in (Not Now, or its time out): `tool_call_id`'s
    /// card stops holding the call — still shown, still offering the sign-in.
    /// `notify` when the call was told the sign-in lands a message with it. Whether
    /// a card changed.
    pub fn mcp_sign_in_wait_ended(&mut self, tool_call_id: &str, notify: bool) -> bool {
        let mut changed = false;
        for card in &mut self.view.state.mcp_sign_in_cards {
            if card.requested_by.as_deref() == Some(tool_call_id) && card.waiting {
                card.waiting = false;
                card.notify_on_sign_in |= notify;
                changed = true;
            }
        }
        if changed {
            self.conversation_revision += 1;
        }
        changed
    }

    /// `server`'s sign-in finished: its cards settle, once each — an already-settled
    /// card isn't touched again. (Whether any changed, whether one owed the agent the
    /// sign-in message its wait was promised.)
    pub fn settle_mcp_sign_in_cards(&mut self, server: &str) -> (bool, bool) {
        let mut changed = false;
        let mut notify = false;
        for card in &mut self.view.state.mcp_sign_in_cards {
            if card.server == server && !card.signed_in {
                card.waiting = false;
                card.signed_in = true;
                notify |= std::mem::take(&mut card.notify_on_sign_in);
                changed = true;
            }
        }
        if changed {
            self.conversation_revision += 1;
        }
        (changed, notify)
    }

    /// `server`'s cards go with the server, when it's removed or its configuration
    /// replaced (`keep_fingerprint` is the fingerprint of the address it still answers
    /// at — a card made on exactly it survives). Whether any went.
    pub fn remove_mcp_sign_in_cards(
        &mut self,
        server: &str,
        keep_fingerprint: Option<&str>,
    ) -> bool {
        let had = self.view.state.mcp_sign_in_cards.len();
        self.view.state.mcp_sign_in_cards.retain(|card| {
            card.server != server || keep_fingerprint == Some(card.url_fingerprint.as_str())
        });
        let changed = self.view.state.mcp_sign_in_cards.len() != had;
        if changed {
            self.conversation_revision += 1;
        }
        changed
    }

    /// The cards a transcript brought back meet the machine's sign-ins
    /// (`is_signed_in` gets the server and the card's fingerprint: `Some` whether
    /// signed in, `None` when the server is gone or can't take one): a sign-in that
    /// finished settles its card — a wait's promise still goes out once — and a
    /// server's end takes its cards with it. (Whether any changed, the servers the
    /// agent is owed a message about.)
    pub fn reconcile_mcp_sign_in_cards(
        &mut self,
        mut is_signed_in: impl FnMut(&str, &str) -> Option<bool>,
    ) -> (bool, Vec<String>) {
        let mut changed = false;
        let mut notify = Vec::new();
        let mut cards = std::mem::take(&mut self.view.state.mcp_sign_in_cards);
        cards.retain_mut(|card| {
            if card.signed_in {
                return true;
            }
            match is_signed_in(&card.server, &card.url_fingerprint) {
                Some(true) => {
                    card.waiting = false;
                    card.signed_in = true;
                    if std::mem::take(&mut card.notify_on_sign_in) {
                        notify.push(card.server.clone());
                    }
                    changed = true;
                    true
                }
                Some(false) => true,
                None => {
                    changed = true;
                    false
                }
            }
        });
        self.view.state.mcp_sign_in_cards = cards;
        if changed {
            self.conversation_revision += 1;
        }
        (changed, notify)
    }

    /// Notes that the edit just made at `entry` is an agent's, so the user can still edit the
    /// message it leaves there.
    pub fn mark_edited_by_agent(&mut self, entry: usize) {
        let kept = self.replaced.iter_mut().map(|part| &mut part.mark);
        for mark in self.view.state.edits.iter_mut().chain(kept) {
            if mark.entry == entry {
                mark.by_agent = true;
            }
        }
        self.entry_changed(entry);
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
        self.cursors.truncate(entry);
        // The new session never asked for the secrets asked for since: nobody waits for them.
        let sent_at = self
            .view
            .state
            .sent_times
            .iter()
            .find_map(|(index, time)| (*index == entry).then_some(*time));
        self.close_secret_requests(|request| {
            sent_at.is_some_and(|sent_at| request.asked_at >= sent_at)
        });
        let mark = EditMark {
            entry,
            messages: replaced_message_count(&entries),
            made_at: SystemTime::now(),
            by_agent: false,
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
        state.mcp_sign_in_cards.retain(|card| card.entry <= entry);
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
