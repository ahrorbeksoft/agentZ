//! Each thread's queue (Zed's message queue): messages the user sends while its agent works,
//! sent one at a time as each turn ends. The server keeps them, so they outlive the app, and
//! saves them in `queues.json` in the data directory, so they outlive the server too. One taken
//! out to be sent stays there until the conversation shows it, and goes back to the queue when
//! it couldn't be sent or its agent went away first: nothing the user sent is lost on the way.

use std::path::PathBuf;
use std::time::{Duration, Instant, SystemTime};

use agent_client_protocol::v1::schema as acp;
use agent_thread::{AgentThread, QueuedMessage};
use agentz_protocol::agents::AgentId;
use agentz_protocol::thread::{ConnectionStatus, Entry, QueueRefusal};
use agentz_protocol::{ConnectionId, PromptPart, Request, Response};
use anyhow::{Context as _, Result, anyhow};
use collections::HashMap;
use projects::{Saver, ThreadCreator, ThreadId, load_state};
use serde::{Deserialize, Serialize};
use util::ResultExt as _;

use super::Server;

#[derive(Clone, Default, Serialize, Deserialize)]
struct Queue {
    messages: Vec<QueuedMessage>,
    /// The first message steers ([`agentz_protocol::thread::ThreadState::steering_queued`]).
    /// Queues written before this was kept here load as not steering.
    #[serde(default)]
    steering: bool,
    /// The running turn has already been asked to end for the steering message. The message
    /// still counts as steering until it is sent, so an agent picked for the next message
    /// doesn't take it. Not saved: a server taking over asks the turn to end again.
    #[serde(skip)]
    canceling_for_steer: bool,
    /// When each message joined the queue, by its id, for [`Queues::waited_too_long`].
    #[serde(default)]
    queued_at: HashMap<u64, SystemTime>,
    /// Messages taken out to be sent, or that never had to wait, which the conversation doesn't
    /// show yet: the agent has yet to take one into its turn, or what one mentions is read.
    /// Oldest first; a server that starts finds them queued. One that waits for the thread's
    /// workspace is with that (`workspace_setup/saved.rs`).
    #[serde(default)]
    sending: Vec<QueuedMessage>,
    /// The message that couldn't be sent when it was last tried, until the user does something
    /// with the queue.
    #[serde(skip)]
    refused: Option<Refused>,
    /// Kept by a test ([`Queues::push_for_test`]), as one behind a login or an agent that
    /// doesn't start is.
    #[cfg(test)]
    #[serde(skip)]
    held_for_test: bool,
}

/// A message that couldn't be sent.
#[derive(Clone)]
struct Refused {
    /// Why, for the queue to show under it.
    shown: QueueRefusal,
    /// When its turn came and it couldn't go: it's tried again after [`RETRY_REFUSED_AFTER`].
    /// `None` for one the user steered, whose turn is still to come.
    at: Option<Instant>,
}

/// How long a message that couldn't be sent waits before the server tries it again: what it
/// needs may be back (a drive, a folder being removed), and trying on every change would write
/// the queue each time.
const RETRY_REFUSED_AFTER: Duration = Duration::from_secs(60);

/// How long a queued message waits behind agents' messages steering the running turn before
/// they wait behind it instead (t3code's `QUEUED_TURN_STEER_WINDOW_MS`, #58381): each steer
/// keeps the turn going, so a steady stream of them kept the user's message waiting forever.
const QUEUED_MESSAGE_STEER_WINDOW: Duration = Duration::from_secs(5 * 60);

impl Queue {
    fn clear_steering(&mut self) {
        self.steering = false;
        self.canceling_for_steer = false;
    }

    /// The first message couldn't be sent a moment ago, and isn't tried again yet.
    fn is_held(&self) -> bool {
        self.refused.as_ref().is_some_and(|refused| {
            self.messages.first().map(|message| message.id) == Some(refused.shown.message)
                && refused
                    .at
                    .is_some_and(|at| at.elapsed() < RETRY_REFUSED_AFTER)
        })
    }

    fn steer_first(&mut self) {
        self.steering = true;
        self.canceling_for_steer = false;
    }

    /// Takes the message at `index` out to be sent.
    fn take(&mut self, index: usize) -> QueuedMessage {
        let message = self.messages.remove(index);
        if index == 0 {
            self.clear_steering();
        }
        self.sending.push(message.clone());
        message
    }

    /// Puts the messages being sent that `returns` picks back first, in the order they were
    /// taken. Whether there were any.
    fn put_back(&mut self, mut returns: impl FnMut(&QueuedMessage) -> bool) -> bool {
        let (back, sending): (Vec<_>, Vec<_>) = std::mem::take(&mut self.sending)
            .into_iter()
            .partition(|message| returns(message));
        self.sending = sending;
        if back.is_empty() {
            return false;
        }
        // The first message steers no more: another is.
        self.clear_steering();
        self.messages.splice(0..0, back);
        true
    }
}

/// The threads' queues.
pub(super) struct Queues {
    saver: Option<Saver<Vec<(ThreadId, Queue)>>>,
    queues: HashMap<ThreadId, Queue>,
    next_id: u64,
}

impl Queues {
    pub(super) fn load(path: PathBuf) -> Self {
        let mut queues: Vec<(ThreadId, Queue)> = load_state(&path).state;
        // A queue saved without the times its messages joined counts them from now.
        let now = SystemTime::now();
        for (_, queue) in &mut queues {
            // Those the server before was sending as it stopped.
            queue.put_back(|_| true);
            for message in &queue.messages {
                queue.queued_at.entry(message.id).or_insert(now);
            }
        }
        let next_id = queues
            .iter()
            .flat_map(|(_, queue)| &queue.messages)
            .map(|message| message.id + 1)
            .max()
            .unwrap_or(0);
        Self {
            saver: Some(Saver::new(path, "queues-saver")),
            queues: queues.into_iter().collect(),
            next_id,
        }
    }

    fn save(&self) {
        let mut queues: Vec<(ThreadId, Queue)> = self
            .queues
            .iter()
            .filter(|(_, queue)| !(queue.messages.is_empty() && queue.sending.is_empty()))
            .map(|(thread_id, queue)| (*thread_id, queue.clone()))
            .collect();
        queues.sort_by_key(|(thread_id, _)| *thread_id);
        if let Some(saver) = &self.saver {
            // At once: the app that sent a message keeps no copy once the queue shows it.
            saver.save_now(queues);
        }
    }

    /// Writes every queued change now, for the server taking over to read them all.
    pub(super) fn flush_saves(&self) {
        if let Some(saver) = &self.saver {
            saver.flush();
        }
    }

    /// Keeps the queue of a thread that comes from another machine, before the thread is there:
    /// what's returned waits until it's on disk. The ids it had there may be other messages'
    /// here, so it gets new ones.
    pub(super) fn adopt(
        &mut self,
        thread_id: ThreadId,
        messages: Vec<QueuedMessage>,
    ) -> impl FnOnce() -> bool + Send + use<> {
        if !messages.is_empty() {
            let mut queue = Queue::default();
            for message in messages {
                let id = self.alloc_id();
                queue.queued_at.insert(id, SystemTime::now());
                queue.messages.push(QueuedMessage { id, ..message });
            }
            self.queues.insert(thread_id, queue);
            self.save();
        }
        let written = self.saver.as_ref().map(Saver::flush_later);
        move || written.is_none_or(|written| written())
    }

    /// Stops writing, dropping what's pending: another server owns the file now.
    #[cfg(unix)]
    pub(super) fn stop_saving(&mut self) {
        if let Some(saver) = self.saver.take() {
            saver.discard();
        }
    }

    fn queue(&self, thread_id: ThreadId) -> Option<&Queue> {
        self.queues
            .get(&thread_id)
            .filter(|queue| !queue.messages.is_empty())
    }

    pub(super) fn has_messages(&self, thread_id: ThreadId) -> bool {
        self.queue(thread_id).is_some()
    }

    /// Whether the first queued message is a steer, and so still belongs to the running agent.
    pub(super) fn is_steering(&self, thread_id: ThreadId) -> bool {
        self.queue(thread_id).is_some_and(|queue| queue.steering)
    }

    /// Whether a message has waited in the thread's queue so long that agents' messages no
    /// longer steer its running turn ([`QUEUED_MESSAGE_STEER_WINDOW`]). A steering first
    /// message isn't waiting for the turn to end: it goes into it.
    pub(super) fn waited_too_long(&self, thread_id: ThreadId, now: SystemTime) -> bool {
        let Some(queue) = self.queue(thread_id) else {
            return false;
        };
        let waiting = if queue.steering {
            queue.messages.get(1..).unwrap_or_default()
        } else {
            &queue.messages
        };
        waiting.iter().any(|message| {
            queue.queued_at.get(&message.id).is_some_and(|queued_at| {
                now.duration_since(*queued_at)
                    .is_ok_and(|waited| waited >= QUEUED_MESSAGE_STEER_WINDOW)
            })
        })
    }

    pub(super) fn alloc_id(&mut self) -> u64 {
        let id = self.next_id;
        self.next_id += 1;
        id
    }

    /// Puts the queue in the thread's state, for its clients.
    pub(super) fn show_in(&self, thread_id: ThreadId, thread: &mut AgentThread) {
        let Some(queue) = self.queue(thread_id) else {
            return thread.set_queued_messages(Vec::new(), false, None);
        };
        let refusal = queue
            .refused
            .as_ref()
            .map(|refused| refused.shown.clone())
            .filter(|refusal| {
                let mut messages = queue.messages.iter();
                messages.any(|message| message.id == refusal.message)
            });
        thread.set_queued_messages(queue.messages.clone(), queue.steering, refusal);
    }

    /// Every message the thread's agent hasn't had, oldest first: those on their way to it,
    /// which a server that starts finds queued, then the queued ones.
    pub(super) fn waiting(&self, thread_id: ThreadId) -> Vec<QueuedMessage> {
        self.queues
            .get(&thread_id)
            .map(|queue| {
                queue
                    .sending
                    .iter()
                    .chain(&queue.messages)
                    .cloned()
                    .collect()
            })
            .unwrap_or_default()
    }

    /// The messages waiting for the thread's agent to be free, the next one first.
    pub(super) fn queued(&self, thread_id: ThreadId) -> &[QueuedMessage] {
        self.queues
            .get(&thread_id)
            .map_or(&[], |queue| &queue.messages)
    }

    /// Queues a message for a thread nobody sends it to yet (tests).
    #[cfg(test)]
    pub(super) fn push_for_test(&mut self, thread_id: ThreadId, prompt: Vec<PromptPart>) {
        let id = self.alloc_id();
        let queue = self.queues.entry(thread_id).or_default();
        queue.messages.push(QueuedMessage {
            id,
            prompt,
            message_id: None,
        });
        queue.queued_at.insert(id, SystemTime::now());
        queue.held_for_test = true;
        self.save();
    }

    /// Sends what [`Self::push_for_test`] kept (tests).
    #[cfg(test)]
    pub(super) fn let_go_for_test(&mut self, thread_id: ThreadId) {
        if let Some(queue) = self.queues.get_mut(&thread_id) {
            queue.held_for_test = false;
        }
    }

    fn threads(&self) -> Vec<ThreadId> {
        self.queues
            .iter()
            .filter(|(_, queue)| !queue.messages.is_empty())
            .map(|(thread_id, _)| *thread_id)
            .collect()
    }

    /// Forgets the queues of threads that are gone.
    pub(super) fn retain(&mut self, mut keep: impl FnMut(ThreadId) -> bool) {
        let before = self.queues.len();
        self.queues.retain(|thread_id, _| keep(*thread_id));
        if self.queues.len() != before {
            self.save();
        }
    }

    pub(super) fn remove(&mut self, thread_id: ThreadId) {
        if self.queues.remove(&thread_id).is_some() {
            self.save();
        }
    }
}

impl Server {
    pub(super) fn queue_request(&mut self, request: Request) -> Result<Response> {
        match request {
            Request::QueueMessage {
                connection,
                prompt,
                message_id,
            } => return self.user_prompt(connection, prompt, message_id, true),
            // Taken out or changed also while the thread takes no messages, as when its folder
            // is gone: an edit that's refused would be lost with it.
            Request::RemoveQueuedMessage { connection, id } => {
                let thread_id = thread_of(connection)?;
                let (queue, index) = self.queued_message(thread_id, id)?;
                queue.messages.remove(index);
                if index == 0 {
                    queue.clear_steering();
                    queue.refused = None;
                }
                self.queue_changed(thread_id);
            }
            Request::UpdateQueuedMessage {
                connection,
                id,
                prompt,
            } => {
                let thread_id = thread_of(connection)?;
                ensure_not_empty(&prompt)?;
                let (queue, index) = self.queued_message(thread_id, id)?;
                let message = queue
                    .messages
                    .get_mut(index)
                    .context("the message was already sent")?;
                message.prompt = prompt;
                queue.refused = None;
                self.queue_changed(thread_id);
                // Sent from the message box, as any message that brings an archived thread back.
                self.projects.unarchive_thread(thread_id);
            }
            Request::SteerQueuedMessage { connection, id } => {
                let thread_id = self.queue_thread(connection)?;
                self.steer_queued_message(thread_id, id)?;
                // To send it, as any message that brings an archived thread back.
                self.projects.unarchive_thread(thread_id);
            }
            Request::SendQueuedMessageNow { connection, id } => {
                let thread_id = self.queue_thread(connection)?;
                self.forget_failed_move(thread_id);
                let (queue, index) = self.queued_message(thread_id, id)?;
                let message = queue.messages.remove(index);
                queue.messages.insert(0, message);
                queue.clear_steering();
                queue.refused = None;
                self.queue_changed(thread_id);
                self.projects.unarchive_thread(thread_id);
                self.start_failed_agent(thread_id)?;
                // Once the turn has ended, the queue sends it.
                if self
                    .threads
                    .get(&thread_id)
                    .is_some_and(|thread| thread.is_working())
                {
                    self.update_thread(connection, AgentThread::cancel)?;
                }
            }
            Request::ClearQueue(connection) => {
                let thread_id = thread_of(connection)?;
                if let Some(queue) = self.queues.queues.get_mut(&thread_id) {
                    queue.messages.clear();
                    queue.clear_steering();
                }
                self.queue_changed(thread_id);
            }
            _ => return Err(anyhow!("not a queue request")),
        }
        Ok(Response::Ok)
    }

    /// The thread whose queue a request sends from: one the user messages.
    pub(super) fn queue_thread(&self, connection: ConnectionId) -> Result<ThreadId> {
        let thread_id = thread_of(connection)?;
        self.ensure_takes_messages(thread_id)?;
        Ok(thread_id)
    }

    /// Whether the user can message the thread. A subthread delegated here takes their
    /// messages as t3code's subagents do (`sideThreadComposer`); its parent isn't told of
    /// them, and an ended task keeps its result. The agent's own subagents, which only their
    /// agent runs, and a task running on another machine don't.
    pub(super) fn ensure_takes_messages(&self, thread_id: ThreadId) -> Result<()> {
        let thread = self.projects.thread(thread_id).context("no such thread")?;
        if let Some(reason) = self.shut_by_move(thread_id) {
            anyhow::bail!(reason);
        }
        if let Some(agent_id) = &thread.agent_id
            && thread.terminal.is_none()
            && thread.runs_on().is_none()
            && let Some(reason) = self.kept_to_read(
                &AgentId::new(agent_id.clone()),
                thread.account,
                thread.is_draft,
            )
        {
            anyhow::bail!(reason);
        }
        if let Some(reason) = self.folder_is_gone(thread_id) {
            anyhow::bail!(reason);
        }
        let Some(task) = &thread.task else {
            return Ok(());
        };
        anyhow::ensure!(
            !task.is_agents_own(),
            "the agent's own subagent only takes its agent's messages"
        );
        anyhow::ensure!(
            task.runs_on.is_none(),
            "the task runs on another machine; message it there"
        );
        Ok(())
    }

    fn queued_message(&mut self, thread_id: ThreadId, id: u64) -> Result<(&mut Queue, usize)> {
        let queue = self
            .queues
            .queues
            .get_mut(&thread_id)
            .context("the message was already sent")?;
        let index = queue
            .messages
            .iter()
            .position(|message| message.id == id)
            .context("the message was already sent")?;
        Ok((queue, index))
    }

    /// Adds a message to the end of the thread's queue.
    pub(super) fn queue_message(
        &mut self,
        connection: ConnectionId,
        thread_id: ThreadId,
        prompt: Vec<PromptPart>,
        message_id: Option<u64>,
    ) -> Result<()> {
        ensure_not_empty(&prompt)?;
        // The agent sends the queue once it's running, and the queue may be all it has to do.
        if !self.threads.contains_key(&thread_id) {
            self.update_thread(connection, |_| ())?;
        }
        let id = self.queues.alloc_id();
        let queue = self.queues.queues.entry(thread_id).or_default();
        queue.messages.push(QueuedMessage {
            id,
            prompt,
            message_id,
        });
        queue.queued_at.insert(id, SystemTime::now());
        // The user goes on, so what the first one couldn't be sent for may be over.
        queue.refused = None;
        self.queue_changed(thread_id);
        // It goes behind those already there, once the agent is back.
        self.start_failed_agent(thread_id)
    }

    /// Whether the thread's agent takes a message into the turn it's working on now.
    pub(in crate::server) fn takes_steering(&self, thread_id: ThreadId) -> bool {
        self.threads.get(&thread_id).is_some_and(|thread| {
            thread.state.supports_steering
                && thread.is_working()
                && *thread.status() == ConnectionStatus::Ready
        })
    }

    /// Zed's Steer: an agent that takes messages into its turn gets the message at once. For
    /// any other, the message goes first, to go once the agent's current step is done.
    /// Steering the steering message again stops it.
    fn steer_queued_message(&mut self, thread_id: ThreadId, id: u64) -> Result<()> {
        let takes_steering = self.takes_steering(thread_id);
        let (queue, index) = self.queued_message(thread_id, id)?;
        queue.refused = None;
        if takes_steering {
            let message = queue.take(index);
            self.queue_changed(thread_id);
            let sent = self.send_from_queue(thread_id, message, true);
            if sent.is_err() {
                // Where it was, rather than first: it goes in its turn.
                if let Some(queue) = self.queues.queues.get_mut(&thread_id)
                    && !queue.messages.is_empty()
                {
                    let message = queue.messages.remove(0);
                    let index = index.min(queue.messages.len());
                    queue.messages.insert(index, message);
                }
                self.queue_changed(thread_id);
            }
            return sent;
        }
        if index == 0 && queue.steering {
            queue.clear_steering();
        } else {
            let message = queue.messages.remove(index);
            queue.messages.insert(0, message);
            queue.steer_first();
        }
        self.queue_changed(thread_id);
        self.start_failed_agent(thread_id)?;
        self.steer_if_due(thread_id);
        Ok(())
    }

    /// For an agent that can't take a message into its turn, a steering message ends the turn
    /// at the next step: once no tool call is running (one waiting for approval is between
    /// steps). The queue then sends it, as at any turn's end.
    fn steer_if_due(&mut self, thread_id: ThreadId) {
        if !self
            .queues
            .queue(thread_id)
            .is_some_and(|queue| queue.steering && !queue.canceling_for_steer)
        {
            return;
        }
        let Some(thread) = self.threads.get(&thread_id) else {
            return;
        };
        if !thread.is_working() {
            return;
        }
        let entries = thread.entries();
        let turn_start = entries
            .iter()
            .rposition(|entry| matches!(entry, Entry::UserMessage(_)))
            .unwrap_or(0);
        let is_running = entries[turn_start..].iter().any(|entry| {
            matches!(entry, Entry::ToolCall(tool_call)
                if tool_call.status == acp::ToolCallStatus::InProgress)
        });
        if is_running && thread.state.permission_requests.is_empty() {
            return;
        }
        let canceled = self
            .update_thread(ConnectionId::Thread(thread_id), AgentThread::cancel)
            .log_err()
            .is_some();
        if canceled && let Some(queue) = self.queues.queues.get_mut(&thread_id) {
            queue.canceling_for_steer = true;
            self.queue_changed(thread_id);
        }
    }

    /// Sends the first queued message of each thread whose agent is free, and ends the turns
    /// that steering messages wait on.
    pub(super) fn send_queued_messages(&mut self) {
        for thread_id in self.queues.threads() {
            self.steer_if_due(thread_id);
            let Some(thread) = self.threads.get(&thread_id) else {
                continue;
            };
            // Archived threads take no messages until they're unarchived, and paused ones are
            // handed to the next server. One that lost its conversation sends its first message
            // only to fail it, for the user's Resend with Context. One moving to another machine
            // takes its queue along.
            let is_put_away = self.projects.thread(thread_id).is_some_and(|thread| {
                thread.archived_at.is_some()
                    || thread.is_moving()
                    || thread.has_moved()
                    // Written for the other machine, maybe: it waits for Try Again, or for the
                    // user to go on here.
                    || thread.could_not_move()
                    || thread.accepted_move().is_some()
            });
            if is_put_away
                || self.is_being_saved(thread_id)
                || thread.is_paused()
                || thread.is_working()
                || *thread.status() != ConnectionStatus::Ready
                || thread.waits_for_resend()
                || self.has_waiting_prompt(thread_id)
                // The turn a restart cut short goes on first.
                || self.has_pending_continuation(thread_id)
            {
                continue;
            }
            let Some(queue) = self.queues.queues.get_mut(&thread_id) else {
                continue;
            };
            #[cfg(test)]
            if queue.held_for_test {
                continue;
            }
            if queue.messages.is_empty() || queue.is_held() {
                continue;
            }
            let message = queue.take(0);
            self.queue_changed(thread_id);
            self.send_from_queue(thread_id, message, false)
                .with_context(|| format!("sending thread {}'s queued message", thread_id.0))
                .log_err();
        }
    }

    /// Sends a message taken out of the queue ([`Queue::take`]), into the running turn when it
    /// `steers`. One that can't be sent goes back first.
    fn send_from_queue(
        &mut self,
        thread_id: ThreadId,
        message: QueuedMessage,
        steers: bool,
    ) -> Result<()> {
        let id = message.id;
        let prompt = self.without_gone_threads(message.prompt);
        let sent = self.prompt(
            ConnectionId::Thread(thread_id),
            prompt,
            steers.then_some(id),
            message.message_id,
        );
        match sent {
            Ok(_) => {
                // Its workspace is made again first, which keeps the message meanwhile.
                if self.has_workspace_setup(thread_id)
                    && let Some(queue) = self.queues.queues.get_mut(&thread_id)
                {
                    queue.sending.retain(|sending| sending.id != id);
                    self.queue_changed(thread_id);
                }
                self.settle_sending(thread_id);
                Ok(())
            }
            Err(error) => {
                self.note_refusal(thread_id, id, steers, &error);
                self.return_to_queue(thread_id, |sending| sending.id == id);
                Err(error)
            }
        }
    }

    /// Sends a message that has no turn to wait for: the user's, or that of the agent `from`. The
    /// queue keeps it all the same while the conversation doesn't show it yet
    /// ([`Queue::sending`]).
    pub(super) fn send_message(
        &mut self,
        thread_id: ThreadId,
        prompt: Vec<PromptPart>,
        message_id: Option<u64>,
        from: Option<ThreadCreator>,
    ) -> Result<Response> {
        let connection = ConnectionId::Thread(thread_id);
        let response = self.prompt_from(connection, prompt.clone(), None, message_id, from)?;
        // One that waits for the thread's workspace is kept with that.
        if self.has_waiting_prompt(thread_id) && !self.has_workspace_setup(thread_id) {
            self.keep_while_sending(thread_id, prompt, message_id);
        }
        Ok(response)
    }

    /// Notes why the message couldn't be sent, for the queue to say so under it, and if its turn
    /// had come, not to try it again at once.
    fn note_refusal(&mut self, thread_id: ThreadId, id: u64, steers: bool, error: &anyhow::Error) {
        let reason = self.refusal_in_short(thread_id, error);
        let Some(queue) = self.queues.queues.get_mut(&thread_id) else {
            return;
        };
        let refused = Refused {
            shown: QueueRefusal {
                message: id,
                reason: reason.into(),
            },
            at: (!steers).then(Instant::now),
        };
        let is_known = queue
            .refused
            .replace(refused)
            .is_some_and(|before| before.shown.message == id);
        // It needs the user, also in a thread their messages left snoozed.
        if !is_known {
            self.projects.wake_thread(thread_id);
        }
    }

    /// Why a message can't go to the thread now, in as few words as fit under it in the queue.
    /// The error is told whole to who asked for it.
    fn refusal_in_short(&self, thread_id: ThreadId, error: &anyhow::Error) -> String {
        if self.folder_is_gone(thread_id).is_some() {
            return "Its folder is gone".to_string();
        }
        if let Some(workspace) = self.projects.thread_workspace(thread_id)
            && self.workspace_is_gone(thread_id)
        {
            let kind = workspace.kind.label().to_lowercase();
            return if workspace.path.exists() {
                format!("Its {kind} is being removed")
            } else {
                format!("Its {kind} isn't there")
            };
        }
        error.to_string()
    }

    fn keep_while_sending(
        &mut self,
        thread_id: ThreadId,
        prompt: Vec<PromptPart>,
        message_id: Option<u64>,
    ) {
        let id = self.queues.alloc_id();
        let queue = self.queues.queues.entry(thread_id).or_default();
        queue.sending.push(QueuedMessage {
            id,
            prompt,
            message_id,
        });
        self.queue_changed(thread_id);
    }

    /// Puts the thread's messages being sent that `returns` picks back in its queue, first: they
    /// didn't get to the agent.
    pub(super) fn return_to_queue(
        &mut self,
        thread_id: ThreadId,
        returns: impl FnMut(&QueuedMessage) -> bool,
    ) {
        if let Some(queue) = self.queues.queues.get_mut(&thread_id)
            && queue.put_back(returns)
        {
            let now = SystemTime::now();
            for message in &queue.messages {
                queue.queued_at.entry(message.id).or_insert(now);
            }
            self.queue_changed(thread_id);
        }
    }

    /// Forgets the messages being sent that the conversation shows by now, and queues those of a
    /// thread whose agent was stopped before it had them.
    pub(super) fn settle_sent_messages(&mut self) {
        let sending: Vec<ThreadId> = self
            .queues
            .queues
            .iter()
            .filter(|(_, queue)| !queue.sending.is_empty())
            .map(|(thread_id, _)| *thread_id)
            .collect();
        for thread_id in sending {
            self.settle_sending(thread_id);
        }
    }

    fn settle_sending(&mut self, thread_id: ThreadId) {
        // It's in none of the thread's state while what it mentions is read.
        if self.has_waiting_prompt(thread_id) {
            return;
        }
        let Some(thread) = self.threads.get(&thread_id) else {
            return self.return_to_queue(thread_id, |_| true);
        };
        let steering = &thread.state.steering_messages;
        let Some(queue) = self.queues.queues.get_mut(&thread_id) else {
            return;
        };
        let sending = queue.sending.len();
        queue
            .sending
            .retain(|message| steering.iter().any(|steering| steering.id == message.id));
        if queue.sending.len() != sending {
            self.queue_changed(thread_id);
        }
    }

    /// The message with a plain note in place of each thread it mentions that was deleted while
    /// it waited: the user can't take the mention out any more.
    pub(super) fn without_gone_threads(&self, prompt: Vec<PromptPart>) -> Vec<PromptPart> {
        prompt
            .into_iter()
            .map(|part| match part {
                PromptPart::Thread(thread_id) if self.projects.thread(thread_id).is_none() => {
                    PromptPart::Conversation {
                        uri: format!("agentz://thread/{}", thread_id.0),
                        title: "Deleted thread".to_string(),
                        text: "(This thread was deleted before the message was sent.)".to_string(),
                    }
                }
                part => part,
            })
            .collect()
    }

    /// Whether the thread has queued messages to send once its agent is free.
    pub(super) fn has_queued_messages(&self, thread_id: ThreadId) -> bool {
        self.queues.has_messages(thread_id)
            && self
                .projects
                .thread(thread_id)
                .is_some_and(|thread| thread.archived_at.is_none())
    }

    /// Has the thread work in `folder` (tests).
    #[cfg(test)]
    pub(crate) fn work_in(&mut self, thread_id: ThreadId, folder: PathBuf) {
        self.projects.set_thread_workspace(thread_id, Some(folder));
    }

    /// Whether the thread's first queued message couldn't be sent (tests).
    #[cfg(test)]
    pub(crate) fn has_refused_message(&self, thread_id: ThreadId) -> bool {
        self.queues.queue(thread_id).is_some_and(Queue::is_held)
    }

    /// Has the thread's queued messages wait as if they joined the queue `ago` (tests).
    #[cfg(test)]
    pub(crate) fn queued_ago(&mut self, thread_id: ThreadId, ago: Duration) {
        if let Some(queue) = self.queues.queues.get_mut(&thread_id) {
            let queued_at = SystemTime::now() - ago;
            for queued in queue.queued_at.values_mut() {
                *queued = queued_at;
            }
        }
    }

    /// Saves the queue, and shows it to the thread's clients.
    fn queue_changed(&mut self, thread_id: ThreadId) {
        if let Some(queue) = self.queues.queues.get_mut(&thread_id) {
            if queue.messages.is_empty() && queue.sending.is_empty() {
                self.queues.queues.remove(&thread_id);
            } else {
                let (messages, sending) = (&queue.messages, &queue.sending);
                queue.queued_at.retain(|id, _| {
                    messages
                        .iter()
                        .chain(sending)
                        .any(|message| message.id == *id)
                });
            }
        }
        self.queues.save();
        self.show_queue(thread_id);
    }

    /// Puts the queue in the thread's state, which its clients get.
    pub(super) fn show_queue(&mut self, thread_id: ThreadId) {
        if let Some(thread) = self.threads.get_mut(&thread_id) {
            self.queues.show_in(thread_id, thread);
            self.thread_changed(ConnectionId::Thread(thread_id));
        }
    }
}

fn thread_of(connection: ConnectionId) -> Result<ThreadId> {
    match connection {
        ConnectionId::Thread(thread_id) => Ok(thread_id),
        ConnectionId::LoginSession(_) => Err(anyhow!("only threads have queues")),
    }
}

fn ensure_not_empty(prompt: &[PromptPart]) -> Result<()> {
    anyhow::ensure!(
        prompt.iter().any(|part| match part {
            PromptPart::Text(text) => !text.trim().is_empty(),
            _ => true,
        }),
        "the message is empty"
    );
    Ok(())
}
