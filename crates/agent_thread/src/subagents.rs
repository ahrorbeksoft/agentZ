//! The agent's own subagents ([`Subagent`], ACP's subagent sessions): their subthreads, the
//! cards that open them, and what the agent sends in their sessions. Apart because a subagent's
//! updates go to its subthread rather than into this conversation.

use std::path::PathBuf;
use std::time::SystemTime;

use agent_client_protocol::schema::MaybeUndefined;
use agent_client_protocol::v1::schema as acp;
use agentz_protocol::thread::{ConnectionStatus, Entry, ToolCall};
use gpui_shared_string::SharedString;

use crate::tool_calls::note_end;
use crate::{AgentThread, AgentThreadEvent};

/// What the ids of subagents' cards start with, before the subagent's session.
const CARD_PREFIX: &str = "subagent:";

/// One of the agent's own subagents, which it runs in a session under the thread's: ACP's
/// subagent sessions, or the earlier draft of them Claude Agent sends JetBrains AIR
/// (`nativeSubagentSessions`). The agent sends its steps to that session, and hears of its
/// end itself.
#[derive(Clone, Debug, PartialEq)]
pub struct Subagent {
    /// The subagent's session.
    pub session: String,
    /// The subagent that started it, by its session; `None` for the thread's own.
    pub parent_session: Option<String>,
    pub name: String,
    /// What it was asked, when the agent says so as it starts it (AIR's draft): its prompt,
    /// or else its description. Otherwise its prompt follows
    /// ([`AgentThreadEvent::SubagentPrompted`]).
    pub task: Option<String>,
    /// Its agent lets agentZ stop it ([`AgentThread::stop_subagent`]).
    pub stoppable: bool,
}

impl AgentThread {
    /// The subthread of one of the agent's own subagents ([`Subagent`]). It has no agent of its
    /// own: the parent's runs the subagent, and the owner passes on what that sends in the
    /// subagent's session ([`Self::apply_subagent_update`]).
    pub fn subagent(agent_name: SharedString, cwd: PathBuf) -> Self {
        let (mut this, _) = Self::new(None, agent_name, ConnectionStatus::Ready, cwd);
        this.has_conversation = true;
        this.runs_in_parent = true;
        this
    }

    /// The subagent works, from the agent that gave it `prompt`, if that's still to show.
    pub fn start_subagent(&mut self, prompt: Option<(String, projects::ThreadCreator)>) {
        if let Some((prompt, from)) = prompt {
            let index = self.view.entries.len();
            self.view.state.sent_times.push((index, SystemTime::now()));
            self.view.state.prompts_from_agents.push((index, from));
            self.push_entry(Entry::UserMessage(prompt));
        }
        self.set_working(true);
    }

    /// Whether it's a subagent's thread ([`Self::subagent`]).
    pub fn runs_in_parent(&self) -> bool {
        self.runs_in_parent
    }

    /// What the parent's agent sent in the subagent's session.
    pub fn apply_subagent_update(&mut self, update: acp::SessionUpdate) {
        self.apply_update(update);
        // Named by the parent's agent as it started it.
        self.pending_title = None;
    }

    /// The subagent ended, so its subthread is done.
    pub fn end_subagent(&mut self) {
        self.set_working(false);
    }

    /// Shows a subagent the agent started as a card in the conversation, which opens its
    /// subthread.
    pub fn add_subagent_card(&mut self, subagent: &Subagent, subthread: projects::ThreadId) {
        self.push_entry(Entry::ToolCall(ToolCall {
            started_at: Some(SystemTime::now()),
            subthread: Some(subthread),
            ..ToolCall::new(
                subagent_card_id(&subagent.session),
                subagent.name.clone(),
                acp::ToolKind::Other,
                acp::ToolCallStatus::InProgress,
            )
        }));
    }

    /// The card of the subagent working in `subthread` shows its end, and its report.
    pub fn end_subagent_card(
        &mut self,
        subthread: projects::ThreadId,
        end: projects::TaskEnd,
        report: Option<String>,
    ) {
        let Some(index) = self.view.entries.iter().rposition(|entry| {
            matches!(
                entry,
                Entry::ToolCall(tool_call)
                    if tool_call.subthread == Some(subthread) && tool_call.is_running()
            )
        }) else {
            return;
        };
        self.entry_changed(index);
        let Entry::ToolCall(tool_call) = &mut self.view.entries[index] else {
            return;
        };
        tool_call.status = match end {
            projects::TaskEnd::Completed => acp::ToolCallStatus::Completed,
            _ => acp::ToolCallStatus::Failed,
        };
        tool_call.text = report.into_iter().collect();
        note_end(tool_call);
    }

    /// ACP's report on one of the agent's subagents, in the session it runs under: its
    /// announcement, and how its work goes. A subagent that goes idle is done, until the agent
    /// sets it working again.
    pub(crate) fn subagent_update(&mut self, parent: &acp::SessionId, update: acp::SubagentUpdate) {
        let session = update.session_id.0.to_string();
        match update.capabilities {
            MaybeUndefined::Undefined => {}
            MaybeUndefined::Value(capabilities) if capabilities.cancel.is_some() => {
                self.stoppable_subagents.insert(session.clone());
            }
            _ => {
                self.stoppable_subagents.remove(&session);
            }
        }
        // Replayed as the session loads: the subthread is there already.
        if self.replays(parent) {
            self.subagent_sessions.entry(session).or_insert(false);
            return;
        }
        let running = self.subagent_sessions.get(&session) == Some(&true);
        match update.state {
            MaybeUndefined::Value(
                acp::StateUpdate::Running(_) | acp::StateUpdate::RequiresAction(_),
            ) if !running => {
                let parent_session = self
                    .subagent_sessions
                    .contains_key(&*parent.0)
                    .then(|| parent.0.to_string());
                let name = match update.title {
                    MaybeUndefined::Value(title) => Some(title),
                    _ => None,
                };
                self.start_subagent_session(session, parent_session, name, None);
            }
            MaybeUndefined::Value(acp::StateUpdate::Idle(idle)) if running => {
                self.subagent_sessions.insert(session.clone(), false);
                let end = match idle.stop_reason {
                    Some(acp::IdleStopReason::EndTurn) => projects::TaskEnd::Completed,
                    Some(acp::IdleStopReason::Cancelled) => projects::TaskEnd::Cancelled,
                    Some(
                        acp::IdleStopReason::Error(_)
                        | acp::IdleStopReason::MaxTokens
                        | acp::IdleStopReason::MaxTurnRequests
                        | acp::IdleStopReason::Refusal,
                    ) => projects::TaskEnd::Failed,
                    // It stopped with its agent, or for a reason ACP doesn't name yet.
                    _ => projects::TaskEnd::Interrupted,
                };
                self.emit(AgentThreadEvent::SubagentEnded { session, end });
            }
            // Announced with no work, as the subagents a resumed one runs under are.
            _ => {
                self.subagent_sessions.entry(session).or_insert(false);
            }
        }
    }

    /// A message to the subagent in `session` from the agent: a prompt for its subthread. One
    /// that was done works again.
    pub(crate) fn subagent_prompted(
        &mut self,
        session: String,
        message_id: acp::MessageId,
        prompt: String,
    ) {
        if self.replays(&acp::SessionId::new(session.as_str()))
            || self.subagent_messages.get(&session) == Some(&message_id)
        {
            return;
        }
        self.subagent_messages.insert(session.clone(), message_id);
        if self.subagent_sessions.get(&session) != Some(&true) {
            self.start_subagent_session(session.clone(), None, None, None);
        }
        self.emit(AgentThreadEvent::SubagentPrompted { session, prompt });
    }

    /// Whether what comes in `session` is its history as it loads: until the session opens, or
    /// on ACP v2 until the agent says its replay is over, as Zed reads `replay_complete`.
    pub(crate) fn replays(&self, session: &acp::SessionId) -> bool {
        self.opening_session && !self.replay_completed.contains(&*session.0)
    }

    /// The agent started one of its subagents in `session`, or set one that was done working
    /// again, which goes on in its subthread.
    fn start_subagent_session(
        &mut self,
        session: String,
        parent_session: Option<String>,
        name: Option<String>,
        task: Option<String>,
    ) {
        self.subagent_sessions.insert(session.clone(), true);
        // It has no history to replay: what comes in it is what it does now.
        self.replay_completed.insert(session.clone());
        self.emit(AgentThreadEvent::SubagentStarted(Subagent {
            name: name
                .filter(|name| !name.trim().is_empty())
                .unwrap_or_else(|| "Subagent".to_string()),
            stoppable: self.stoppable_subagents.contains(&session),
            session,
            parent_session,
            task,
        }));
    }

    /// Asks the agent to stop the work of the subagent in `session`, if it lets agentZ stop
    /// it. Its end comes as the agent reports it.
    pub fn stop_subagent(&mut self, session: &str) {
        if self.subagent_sessions.get(session) != Some(&true)
            || !self.stoppable_subagents.contains(session)
        {
            return;
        }
        let Some(open) = &self.session else {
            return;
        };
        if let Err(error) = open
            .connection
            .send_notification(acp::CancelNotification::new(acp::SessionId::new(
                session.to_string(),
            )))
        {
            log::error!("failed to stop the agent's subagent: {error:?}");
        }
    }

    /// The session is gone, and its subagents with it: another's are new.
    pub(crate) fn forget_subagents(&mut self) {
        self.end_subagents();
        self.subagent_sessions.clear();
        self.stoppable_subagents.clear();
        self.subagent_messages.clear();
        self.subagent_answers.clear();
    }

    /// The subagents still running stop with the agent, or with the session they run under.
    pub(crate) fn end_subagents(&mut self) {
        let mut ended = Vec::new();
        for (session, running) in &mut self.subagent_sessions {
            if std::mem::replace(running, false) {
                ended.push(session.clone());
            }
        }
        for session in ended {
            self.emit(AgentThreadEvent::SubagentEnded {
                session,
                end: projects::TaskEnd::Interrupted,
            });
        }
    }
}

/// The session of the agent's own subagent whose card is `card`.
pub fn subagent_card_session(card: &acp::ToolCallId) -> Option<&str> {
    card.0.strip_prefix(CARD_PREFIX)
}

/// The id of the card in the thread for the agent's own subagent running in `session`.
pub(crate) fn subagent_card_id(session: &str) -> acp::ToolCallId {
    acp::ToolCallId::new(format!("{CARD_PREFIX}{session}"))
}
