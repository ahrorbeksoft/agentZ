//! The conversation as the server keeps it ([`Transcript`]), so a thread opens with all of it
//! even when its agent replays only the end, or nothing. Apart from sessions: it's the server's
//! copy, not the agent's.

use std::time::SystemTime;

use agent_client_protocol::v1::schema as acp;
use agentz_protocol::mcp_sign_in::McpSignInCard;
use agentz_protocol::thread::{
    AgentUpdate, ConnectionStatus, ContextUsage, EditMark, Entry, FailedTurn, HandoffMark,
    KeyedPlan, PlanItem, ReplacedPart, SecretRequest, SessionDefaults, ThreadState, TurnOutcome,
    TurnTime, replaced_message_count,
};
use projects::TurnFailure;
use serde::{Deserialize, Serialize};

use crate::last_message::LastMessage;
use crate::message_parts::MessagePart;
use crate::{AgentThread, AgentThreadEvent, DeliveredInstructions};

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
    /// The secrets asked for (`agentz_secret_request`), with their outcomes and files, never values.
    pub secret_requests: Vec<SecretRequest>,
    /// The user's last message, while the agent hasn't got it or its turn failed: Retry sends
    /// it, also once the thread or its server started again.
    pub last_message: Option<LastMessage>,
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
    pub last_message: Option<LastMessage<&'a [MessagePart]>>,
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
            last_message: transcript.last_message.map(|message| LastMessage {
                parts: message.parts.to_vec(),
                reached_agent: message.reached_agent,
            }),
        }
    }
}

impl Transcript {
    /// The server stopped in the middle of the conversation's last turn, which nothing goes on
    /// with: the turn's record says so, or that it was `stopped` when the user had asked for
    /// that. Nothing says when the server stopped, so the turn took as long as its last step
    /// is known to.
    pub fn cut_last_turn(&mut self, stopped: bool) {
        let recorded = self
            .finished_turns
            .last()
            .map_or(0, |turn| turn.entries_end);
        let sent_at = |message: usize| {
            self.sent_times
                .iter()
                .find_map(|(index, time)| (*index == message).then_some(*time))
        };
        // The first message sent here since: those after it were sent into its turn, and an
        // agent's history, whose turns have no records, has no times either.
        let mut messages = (recorded..self.entries.len())
            .filter(|index| matches!(self.entries[*index], Entry::UserMessage(_)));
        let Some(message) = messages
            .clone()
            .find(|index| sent_at(*index).is_some())
            .or_else(|| messages.next_back())
        else {
            return;
        };
        let sent_at = sent_at(message);
        let last_step = self.entries[message..]
            .iter()
            .filter_map(|entry| match entry {
                Entry::ToolCall(tool_call) => {
                    Some(tool_call.started_at? + tool_call.duration.unwrap_or_default())
                }
                _ => None,
            })
            .max();
        let duration = sent_at
            .zip(last_step)
            .and_then(|(sent_at, last_step)| last_step.duration_since(sent_at).ok())
            .unwrap_or_default();
        self.finished_turns.push(TurnTime {
            entries_start: message + 1,
            entries_end: self.entries.len(),
            duration,
            agent: None,
            model: None,
            effort: None,
            model_changes: Vec::new(),
            ended_at: None,
            outcome: if stopped {
                TurnOutcome::Stopped
            } else {
                TurnOutcome::Failed
            },
            failure: (!stopped).then(|| FailedTurn {
                kind: TurnFailure::AgentStopped,
                message: "agentZ's server stopped.".to_string(),
                verification_url: None,
            }),
        });
    }
}

/// Puts what was kept before what came since.
fn put_before<T>(current: &mut Vec<T>, mut kept: Vec<T>) {
    kept.append(current);
    *current = kept;
}

/// Moves what the state says of the conversation's entries, by their index, to where `to` puts
/// them, dropping what's of an entry it gives no place. The running turn's own are among them.
pub(crate) fn move_entries(
    state: &mut ThreadState,
    is_working: bool,
    to: impl Fn(usize) -> Option<usize>,
) {
    fn keep_moved<T>(items: &mut Vec<T>, mut moved: impl FnMut(&mut T) -> Option<()>) {
        items.retain_mut(|item| moved(item).is_some());
    }
    let move_index = |index: &mut usize| {
        *index = to(*index)?;
        Some(())
    };
    keep_moved(&mut state.finished_turns, |turn| {
        move_index(&mut turn.entries_start)?;
        move_index(&mut turn.entries_end)?;
        keep_moved(&mut turn.model_changes, |change| {
            move_index(&mut change.entry)
        });
        Some(())
    });
    keep_moved(&mut state.prompts_from_agents, |(entry, _)| {
        move_index(entry)
    });
    keep_moved(&mut state.task_notices, move_index);
    keep_moved(&mut state.announced_tasks, |(entry, _)| move_index(entry));
    keep_moved(&mut state.sent_times, |(entry, _)| move_index(entry));
    keep_moved(&mut state.handoffs, |mark| move_index(&mut mark.entry));
    keep_moved(&mut state.agent_updates, |mark| move_index(&mut mark.entry));
    keep_moved(&mut state.mcp_sign_in_cards, |card| {
        move_index(&mut card.entry)
    });
    // One held for the agent has no entry yet.
    keep_moved(&mut state.message_marks, |mark| match &mut mark.entry {
        Some(entry) => move_index(entry),
        None => Some(()),
    });
    keep_moved(&mut state.turn_model_changes, |change| {
        move_index(&mut change.entry)
    });
    if is_working {
        state.turn_started_entries = to(state.turn_started_entries).unwrap_or_default();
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

    /// Whether the conversation is only in the agent's history still, which it replays as the
    /// session opens: an imported thread's, or one whose transcript is lost.
    pub(crate) fn awaits_history(&self) -> bool {
        !self.has_conversation && self.previous_session.is_some()
    }

    /// Puts in what the server read, and opens the session if the agent connected meanwhile.
    /// `None` is a thread with nothing kept, or nothing that could be read, which the server
    /// says in a notice ([`Self::add_notice`]).
    pub fn transcript_loaded(&mut self, transcript: Option<Transcript>) {
        if !self.transcript_pending {
            return;
        }
        self.transcript_pending = false;
        let has_earlier_message = match &transcript {
            Some(transcript) => transcript
                .entries
                .iter()
                .any(|entry| matches!(entry, Entry::UserMessage(_))),
            None => self.awaits_history(),
        };
        if let Some(title) = self.first_prompt.take()
            && !has_earlier_message
        {
            self.emit(AgentThreadEvent::FirstPrompt(title));
        }
        if let Some(transcript) = transcript {
            self.restore_transcript(transcript);
        }
        // With no session to load there's no history to come: a new thread's first message is
        // kept from now on, whether or not its agent starts.
        self.has_conversation |= self.previous_session.is_none();
        for update in std::mem::take(&mut self.pending_agent_updates) {
            self.mark_agent_updated(&update.agent_id, &update.name, &update.version);
        }
        if std::mem::take(&mut self.resends_kept_message) {
            self.resend_kept_message();
        }
        if self.view.state.status == ConnectionStatus::Connecting {
            self.open_session();
        }
    }

    /// Puts the conversation the server kept ([`Self::transcript`]) before what the thread has:
    /// the session doesn't open before the read, so that can only be prompts and server marks
    /// added while it was in flight. What still ran as it was kept ended with its agent.
    pub fn restore_transcript(&mut self, mut transcript: Transcript) {
        // An edit of the first message leaves no entries, only what it replaced.
        if transcript.entries.is_empty() && transcript.edits.is_empty() {
            return;
        }
        for entry in &mut transcript.entries {
            match entry {
                // A subagent's card ends with its subthread (`Self::end_subagent_card`).
                Entry::ToolCall(tool_call)
                    if tool_call.is_running() && tool_call.subthread.is_none() =>
                {
                    tool_call.stopped = true;
                }
                Entry::Compaction(compaction)
                    if compaction.status == acp::CompactionStatus::InProgress =>
                {
                    compaction.status = acp::CompactionStatus::Cancelled;
                }
                _ => {}
            }
        }
        // A card the file kept can no longer hold a call's wait — its waiter died with
        // the last server — so it comes back quiet, still offering the sign-in. The
        // cards the live thread made since keep their waiting.
        for card in &mut transcript.mcp_sign_in_cards {
            card.waiting = false;
        }
        self.restore_last_message(transcript.last_message);
        let offset = transcript.entries.len();
        let is_working = self.is_working();
        let state = &mut self.view.state;
        move_entries(state, is_working, |entry| Some(entry + offset));
        for part in &mut self.replaced {
            part.mark.entry += offset;
        }
        put_before(&mut self.view.entries, transcript.entries);
        if state.plan.is_empty() {
            state.plan = transcript.plan;
        }
        if state.plans.is_empty() {
            state.plans = transcript.plans;
        }
        put_before(&mut state.finished_turns, transcript.finished_turns);
        put_before(
            &mut state.prompts_from_agents,
            transcript.prompts_from_agents,
        );
        put_before(&mut state.task_notices, transcript.task_notices);
        put_before(&mut state.announced_tasks, transcript.announced_tasks);
        put_before(&mut state.sent_times, transcript.sent_times);
        put_before(&mut state.handoffs, transcript.handoffs);
        put_before(&mut state.agent_updates, transcript.agent_updates);
        put_before(&mut state.mcp_sign_in_cards, transcript.mcp_sign_in_cards);
        put_before(
            &mut state.secret_requests,
            crate::secret_requests::restored(transcript.secret_requests),
        );
        put_before(&mut self.replaced, transcript.edits);
        state.edits = self.replaced.iter().map(|part| part.mark).collect();
        state.usage = state.usage.take().or(transcript.usage);
        self.choices = self.choices.take().or(transcript.choices);
        self.show_opening_choices();
        self.instructions_delivered = self
            .instructions_delivered
            .take()
            .or(transcript.instructions);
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
            last_message: self.kept_last_message(),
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
    /// notice that holds nothing comes `waiting: false`. One still unanswered that holds
    /// nothing goes, rather than showing twice, and the message it owed the agent with it to
    /// a notice; a call hears of the sign-in itself.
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
        let mut owes_message = false;
        self.view.state.mcp_sign_in_cards.retain(|card| {
            let is_asked_again = card.server == server && !card.signed_in && !card.waiting;
            owes_message |= is_asked_again && card.notify_on_sign_in;
            !is_asked_again
        });
        self.view.state.mcp_sign_in_cards.push(McpSignInCard {
            entry,
            server: server.to_string(),
            url,
            requested_by,
            turn_started_at: self.view.state.turn_started_at,
            waiting,
            signed_in: false,
            notify_on_sign_in: owes_message && !waiting,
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
        if self.view.state.mcp_sign_in_cards.iter().any(|card| {
            card.server == server && (card.waiting || card.turn_started_at == Some(turn_started_at))
        }) {
            return false;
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
        // A plan made there goes with it. One made before stays as it is now.
        if entries.contains(&Entry::Plan) {
            state.plan.clear();
            state.plans.clear();
        }
        // The edited message goes in place of the last one, which may have waited for a Retry.
        state.failed_message = None;
        self.last_message = None;
        self.replaced.retain(|part| part.mark.entry < entry);
        self.replaced.push(ReplacedPart { mark, entries });
        self.entry_changed(entry);
        Some(mark)
    }

    /// The thread's next session is another agent's or account's: how full the last one's
    /// context was says nothing of it.
    pub fn forget_context_usage(&mut self) {
        if self.view.state.usage.take().is_some() {
            self.conversation_revision += 1;
        }
    }

    /// What the edit made at `made_at` replaced.
    pub fn replaced_entries(&self, made_at: SystemTime) -> Option<&[Entry]> {
        self.replaced
            .iter()
            .find(|part| part.mark.made_at == made_at)
            .map(|part| part.entries.as_slice())
    }
}
