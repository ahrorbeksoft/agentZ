//! The user's messages as this app sends them, shown at once rather than a round trip later
//! (from an internet cafe, 300 ms or more): a message sent goes in the conversation where the
//! server's will be, and a queued one in the queue, each until the thread shows the server's
//! (`ThreadState::message_marks`, the queue's `message_id`s). A steer moves its message to
//! where the server will put it until the server has.
//!
//! What the server sends applies to the thread as it holds it, so these are taken out before
//! an update and put back after ([`AgentThread::strip_local`], [`AgentThread::place_local`]);
//! the server's copy of a message takes the place of this one at the same index, keeping its
//! revision, so the list neither jumps nor redraws it.
//!
//! Each has an id ([`new_message_id`]) the server remembers, so sending it again after the
//! connection dropped before the answer goes once. Its delivery shows only where it's needed
//! (the user's word of December 16, 2026): "Sending…" once a second has passed without the
//! server's answer, "Not read yet" while the server holds it but the agent hasn't taken it in,
//! and "Not sent · Retry" when it didn't get through. One the connection dropped goes again by
//! itself once the server is back. Until the server has it, it's kept on this device
//! (`unsent.rs`).

use std::time::{Duration, SystemTime};

use agentz_protocol::agents::AgentId;
use agentz_protocol::thread::{Entry, QueuedMessage};
use agentz_protocol::{ConnectionId, PromptPart, Request, Response};
use gpui::{Context, Task};

use super::AgentThread;
use super::unsent::UnsentMessage;

/// How long a message goes without the server's answer before it says "Sending…".
pub const SENDING_AFTER: Duration = Duration::from_secs(1);
/// The queue's ids from here up are this app's queued messages the server doesn't show yet:
/// the server counts its own from 0.
const LOCAL_QUEUE_IDS: u64 = u64::MAX - u32::MAX as u64;

/// What a message shows under it of its delivery, when anything.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Delivery {
    /// No answer from the server for [`SENDING_AFTER`].
    Sending,
    /// The server has it; the agent hasn't taken it in.
    NotRead,
    /// It didn't get through: Retry sends it again.
    NotSent,
}

/// A message this app sent that the thread doesn't show yet.
pub struct PendingMessage {
    pub id: u64,
    pub prompt: Vec<PromptPart>,
    /// As the conversation shows it.
    pub text: String,
    /// Sent to the queue rather than the conversation.
    pub queued: bool,
    pub(super) sent_at: SystemTime,
    /// Kept from before the thread was opened: the server may have it after all.
    restored: bool,
    state: PendingState,
    /// A second has passed without the server's answer.
    slow: bool,
    /// Its connection closed, or there was none, before the server answered.
    pub(super) cut_off: bool,
    _request: Task<()>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PendingState {
    Sending,
    /// The server answered: it has the message.
    Delivered,
    Failed,
}

/// A steer of a queued message the server hasn't answered yet.
pub(super) struct PendingSteer {
    id: u64,
    _request: Task<()>,
}

/// What's this app's own in the thread as it shows it, beyond the server's.
#[derive(Default)]
pub(super) struct Local {
    pub(super) messages: Vec<PendingMessage>,
    /// Those of them kept on this device, as last written.
    pub(super) saved_unsent: Vec<UnsentMessage>,
    pub(super) steers: Vec<PendingSteer>,
    /// The entries the server sent: those after them are this app's messages.
    pub(super) server_entries: usize,
    /// The queue as the server sent it, while a steer or a queued message changes it here.
    server_queue: Option<(Vec<QueuedMessage>, bool, Vec<QueuedMessage>)>,
    /// The entries taken out for an update, with their revisions, to keep them.
    stripped: Vec<(Entry, u64)>,
}

impl PendingMessage {
    /// One kept from before the thread was opened.
    pub(super) fn restored(message: UnsentMessage) -> Self {
        let UnsentMessage {
            id,
            prompt,
            text,
            queued,
            sent_at,
        } = message;
        Self {
            id,
            prompt,
            text,
            queued,
            sent_at,
            restored: true,
            state: PendingState::Failed,
            slow: false,
            cut_off: false,
            _request: Task::ready(()),
        }
    }

    /// The server isn't known to have it.
    pub(super) fn is_unsent(&self) -> bool {
        self.state != PendingState::Delivered
    }

    /// To keep on this device while the server doesn't have it.
    pub(super) fn unsent(&self) -> Option<UnsentMessage> {
        self.is_unsent().then(|| UnsentMessage {
            id: self.id,
            prompt: self.prompt.clone(),
            text: self.text.clone(),
            queued: self.queued,
            sent_at: self.sent_at,
        })
    }

    /// Its delivery, as the message shows it.
    pub fn delivery(&self) -> Option<Delivery> {
        match self.state {
            PendingState::Sending => self.slow.then_some(Delivery::Sending),
            PendingState::Delivered => Some(Delivery::NotRead),
            PendingState::Failed => Some(Delivery::NotSent),
        }
    }
}

impl AgentThread {
    /// Sends the user's message, showing it at once.
    pub fn send(&mut self, prompt: Vec<PromptPart>, cx: &mut Context<Self>) {
        self.send_pending(prompt, false, cx);
    }

    /// Adds the message to the queue the server keeps for the thread
    /// ([`agentz_protocol::thread::ThreadState::queued_messages`]), showing it there at once.
    pub fn queue_message(&mut self, prompt: Vec<PromptPart>, cx: &mut Context<Self>) {
        self.send_pending(prompt, true, cx);
    }

    fn send_pending(&mut self, prompt: Vec<PromptPart>, queued: bool, cx: &mut Context<Self>) {
        let Some(ConnectionId::Thread(thread_id)) = self.connection else {
            // A login session's message goes as it is.
            let message_id = None;
            return self.request(
                |connection| Request::Prompt {
                    connection,
                    prompt,
                    message_id,
                },
                cx,
            );
        };
        let projects = self.client.read(cx).projects().read(cx);
        if let Some(agent) = projects
            .thread(thread_id)
            .and_then(|thread| thread.agent_id.clone())
        {
            crate::telemetry::message_sent(&AgentId::new(agent), &self.client, cx);
        }
        let text = self.markdown_of(&prompt, cx);
        self.strip_local();
        self.local.messages.push(PendingMessage {
            id: new_message_id(),
            prompt,
            text,
            queued,
            sent_at: crate::clock::now(),
            restored: false,
            state: PendingState::Sending,
            slow: false,
            cut_off: false,
            _request: Task::ready(()),
        });
        self.save_unsent(cx);
        let index = self.local.messages.len() - 1;
        self.request_pending(index, cx);
        self.place_local();
        cx.notify();
    }

    /// Sends a message that didn't get through again, with the same id, so the server takes
    /// it once whatever became of the first try.
    pub fn retry_pending(&mut self, id: u64, cx: &mut Context<Self>) {
        let Some(index) = self
            .local
            .messages
            .iter()
            .position(|message| message.id == id)
        else {
            return;
        };
        self.request_pending(index, cx);
        cx.notify();
    }

    /// Sends the messages a dropped connection took again, now that the thread shows what the
    /// server got of them. One whose words it shows may be there already, from a server that
    /// restarted and no longer knows its id: that's for the user to tell, with Retry.
    pub(super) fn resend_cut_off(&mut self, cx: &mut Context<Self>) {
        for index in 0..self.local.messages.len() {
            let message = &self.local.messages[index];
            if message.cut_off && !self.shows_since(message) {
                self.request_pending(index, cx);
            }
        }
    }

    fn request_pending(&mut self, index: usize, cx: &mut Context<Self>) {
        let (Some(connection), Some(message)) = (self.connection, self.local.messages.get(index))
        else {
            return;
        };
        let id = message.id;
        let prompt = message.prompt.clone();
        let queued = message.queued;
        let message_id = Some(id);
        if let ConnectionId::Thread(thread_id) = connection {
            let store = self.client.read(cx).projects().clone();
            store.update(cx, |store, cx| store.sending_message(thread_id, cx));
        }
        let request = if queued {
            Request::QueueMessage {
                connection,
                prompt,
                message_id,
            }
        } else {
            Request::Prompt {
                connection,
                prompt,
                message_id,
            }
        };
        let client = self.client.read(cx);
        let sent_over = client.connection().cloned();
        let response = client.request(request);
        let timer = cx.background_executor().timer(SENDING_AFTER);
        let task = cx.spawn(async move |this, cx| {
            let slow = futures::FutureExt::fuse(timer);
            let response = futures::FutureExt::fuse(response);
            futures::pin_mut!(slow, response);
            let answer = futures::select_biased! {
                answer = response => answer,
                _ = slow => {
                    this.update(cx, |this, cx| {
                        if let Some(message) = this.pending_mut(id) {
                            message.slow = true;
                            cx.notify();
                        }
                        this.client.read(cx).answer_is_due();
                    })
                    .ok();
                    response.await
                }
            };
            this.update(cx, |this, cx| {
                let delivered = matches!(answer, Ok(Response::Ok));
                if let Err(error) = &answer {
                    log::info!("a message didn't get through: {error:#}");
                }
                if let Some(message) = this.pending_mut(id) {
                    message.state = if delivered {
                        PendingState::Delivered
                    } else {
                        PendingState::Failed
                    };
                    message.slow = false;
                    message.cut_off =
                        !delivered && sent_over.is_none_or(|connection| connection.is_closed());
                }
                this.settle_local(cx);
            })
            .ok();
        });
        if let Some(message) = self.local.messages.get_mut(index) {
            message.state = PendingState::Sending;
            message.slow = false;
            message.cut_off = false;
            message._request = task;
        }
    }

    fn pending_mut(&mut self, id: u64) -> Option<&mut PendingMessage> {
        self.local
            .messages
            .iter_mut()
            .find(|message| message.id == id)
    }

    /// Steers a queued message, showing it where the server will put it until it has.
    pub fn steer_queued_message(&mut self, id: u64, cx: &mut Context<Self>) {
        let Some(connection) = self.connection else {
            return;
        };
        let response = self
            .client
            .read(cx)
            .request(Request::SteerQueuedMessage { connection, id });
        let task = cx.spawn(async move |this, cx| {
            if let Err(error) = response.await {
                log::error!("steering a queued message: {error:#}");
            }
            this.update(cx, |this, cx| {
                this.strip_local();
                this.local.steers.retain(|steer| steer.id != id);
                this.place_local();
                cx.notify();
            })
            .ok();
        });
        self.strip_local();
        self.local.steers.push(PendingSteer { id, _request: task });
        self.place_local();
        cx.notify();
    }

    /// The user's messages this app sent that the queue doesn't show yet, oldest first.
    pub fn pending_queue(&self) -> impl Iterator<Item = &PendingMessage> {
        self.local.messages.iter().filter(|message| message.queued)
    }

    /// What the message at `index` shows of its delivery: this app's own copy's, or for the
    /// server's, "Not read yet" while the agent hasn't taken it in.
    pub fn delivery(&self, index: usize) -> Option<Delivery> {
        if index >= self.local.server_entries {
            return self
                .local
                .messages
                .iter()
                .filter(|message| !message.queued)
                .nth(index - self.local.server_entries)
                .and_then(PendingMessage::delivery);
        }
        self.view
            .state
            .message_marks
            .iter()
            .any(|mark| mark.entry == Some(index) && !mark.read)
            .then_some(Delivery::NotRead)
    }

    /// The id of this app's own copy of a message at `index`, which the server doesn't show
    /// yet.
    pub fn pending_at(&self, index: usize) -> Option<u64> {
        let local = index.checked_sub(self.local.server_entries)?;
        self.local
            .messages
            .iter()
            .filter(|message| !message.queued)
            .nth(local)
            .map(|message| message.id)
    }

    /// Takes this app's own out of the thread, leaving it as the server sent it.
    pub(super) fn strip_local(&mut self) {
        let server_entries = self.local.server_entries.min(self.view.entries.len());
        self.local.stripped = self
            .view
            .entries
            .drain(server_entries..)
            .enumerate()
            .map(|(offset, entry)| {
                let revision = self
                    .entry_revisions
                    .get(server_entries + offset)
                    .copied()
                    .unwrap_or_default();
                (entry, revision)
            })
            .collect();
        self.entry_revisions.truncate(server_entries);
        if let Some((queued, steering_queued, steering)) = self.local.server_queue.take() {
            let state = &mut self.view.state;
            state.queued_messages = queued;
            state.steering_queued = steering_queued;
            state.steering_messages = steering;
        }
    }

    /// The queue in `state` as the server sent it, without this app's own.
    pub(super) fn restore_server_queue(&self, state: &mut agentz_protocol::thread::ThreadState) {
        if let Some((queued, steering_queued, steering)) = &self.local.server_queue {
            state.queued_messages = queued.clone();
            state.steering_queued = *steering_queued;
            state.steering_messages = steering.clone();
        }
    }

    /// Puts this app's own back after what the server sent: the messages it doesn't show yet,
    /// and the steers it hasn't answered.
    pub(super) fn place_local(&mut self) {
        let server_entries = self.view.entries.len();
        let stripped_from = self.local.server_entries;
        let stripped = std::mem::take(&mut self.local.stripped);
        self.local.server_entries = server_entries;
        self.drop_landed();
        // A server entry where this app's copy was, the same, keeps its revision: it isn't
        // drawn again.
        for (offset, (entry, revision)) in stripped.iter().enumerate() {
            let index = stripped_from + offset;
            if index < server_entries
                && self.view.entries.get(index) == Some(entry)
                && let Some(kept) = self.entry_revisions.get_mut(index)
            {
                *kept = *revision;
            }
        }
        let texts: Vec<String> = self
            .local
            .messages
            .iter()
            .filter(|message| !message.queued)
            .map(|message| message.text.clone())
            .collect();
        for text in texts {
            let index = self.view.entries.len();
            let entry = Entry::UserMessage(text);
            let kept = stripped
                .get(index.wrapping_sub(stripped_from))
                .filter(|(stripped, _)| *stripped == entry)
                .map(|(_, revision)| *revision);
            self.view.entries.push(entry);
            match kept {
                Some(revision) => {
                    self.entry_revisions.resize(index, 0);
                    self.entry_revisions.push(revision);
                }
                None => self.note_changed(index..index + 1),
            }
        }
        self.place_local_queue();
    }

    /// The queue with this app's queued messages after the server's, and its steers made.
    fn place_local_queue(&mut self) {
        let queued: Vec<QueuedMessage> = self
            .local
            .messages
            .iter()
            .filter(|message| message.queued)
            .enumerate()
            .map(|(index, message)| QueuedMessage {
                // Never one of the server's: the queue's actions skip it.
                id: LOCAL_QUEUE_IDS + index as u64,
                prompt: message.prompt.clone(),
                message_id: Some(message.id),
            })
            .collect();
        if queued.is_empty() && self.local.steers.is_empty() {
            return;
        }
        let state = &mut self.view.state;
        self.local.server_queue = Some((
            state.queued_messages.clone(),
            state.steering_queued,
            state.steering_messages.clone(),
        ));
        for steer in &self.local.steers {
            let Some(index) = state
                .queued_messages
                .iter()
                .position(|message| message.id == steer.id)
            else {
                continue;
            };
            // As the server does: an agent that takes messages into its turn gets it now;
            // for any other it goes first, steering.
            let takes_steering = state.supports_steering
                && state.turn_started_at.is_some()
                && state.status == agentz_protocol::thread::ConnectionStatus::Ready;
            if takes_steering {
                let message = state.queued_messages.remove(index);
                if index == 0 {
                    state.steering_queued = false;
                }
                state.steering_messages.push(message);
            } else if index == 0 && state.steering_queued {
                state.steering_queued = false;
            } else {
                let message = state.queued_messages.remove(index);
                state.queued_messages.insert(0, message);
                state.steering_queued = true;
            }
        }
        state.queued_messages.extend(queued);
    }

    /// This app's queued message the queue shows as `id`, which the server doesn't show yet:
    /// none of the queue's actions are for it.
    pub fn pending_queued(&self, id: u64) -> Option<&PendingMessage> {
        let index = id.checked_sub(LOCAL_QUEUE_IDS)?;
        self.pending_queue().nth(index as usize)
    }

    /// Drops the messages the thread shows now, and marks as not sent those the server took
    /// but lost (its agent stopped before taking it in). One whose answer never came, which the
    /// server holds after all, waits to be read rather than to be sent again.
    fn drop_landed(&mut self) {
        let state = &self.view.state;
        // Until the thread's window is in, what it shows isn't the server's yet.
        let live = self.queued_updates.is_none();
        let shown = |id: u64| {
            state
                .message_marks
                .iter()
                .any(|mark| mark.id == id && mark.entry.is_some())
                || state
                    .queued_messages
                    .iter()
                    .chain(&state.steering_messages)
                    .any(|message| message.message_id == Some(id))
                || state
                    .workspace_setup
                    .as_ref()
                    .is_some_and(|setup| setup.message_id == Some(id))
        };
        let held = |id: u64| {
            state
                .message_marks
                .iter()
                .any(|mark| mark.id == id && mark.entry.is_none())
        };
        let mut settled = Vec::new();
        let mut messages = std::mem::take(&mut self.local.messages);
        messages.retain(|message| {
            if !live {
                return true;
            }
            if shown(message.id) || (message.restored && self.shows_since(message)) {
                return false;
            }
            match (message.state, held(message.id)) {
                (PendingState::Delivered, false) => {
                    settled.push((message.id, PendingState::Failed));
                }
                (PendingState::Failed, true) => {
                    settled.push((message.id, PendingState::Delivered));
                }
                _ => {}
            }
            true
        });
        self.local.messages = messages;
        for (id, state) in settled {
            if let Some(message) = self.pending_mut(id) {
                message.state = state;
            }
        }
    }

    /// Settles this app's messages with the thread as it is now: those it shows are dropped.
    pub(super) fn settle_local(&mut self, cx: &mut Context<Self>) {
        self.strip_local();
        self.place_local();
        self.save_unsent(cx);
        cx.notify();
    }

    /// A message's prompt as the conversation shows it: its mentions as links, as the server
    /// writes them.
    fn markdown_of(&self, prompt: &[PromptPart], cx: &gpui::App) -> String {
        let projects = self.client.read(cx).projects().read(cx);
        agentz_protocol::prompt_markdown(
            prompt,
            |thread_id| {
                projects
                    .thread(thread_id)
                    .map(|thread| thread.title.clone())
                    .unwrap_or_default()
            },
            // The machine's folders aren't this app's to look at.
            |_| false,
        )
    }
}

/// An id for a message, unique among every client's: random.
fn new_message_id() -> u64 {
    let mut bytes = [0u8; 8];
    fill_random(&mut bytes);
    // Never 0, and short enough to stay exact as a JavaScript number in a browser's tools.
    (u64::from_le_bytes(bytes) >> 11).max(1)
}

#[cfg(not(target_family = "wasm"))]
fn fill_random(bytes: &mut [u8]) {
    use ring::rand::SecureRandom as _;
    if ring::rand::SystemRandom::new().fill(bytes).is_err() {
        log::error!("no randomness for a message's id");
        let now = crate::clock::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos() as u64;
        bytes.copy_from_slice(&now.to_le_bytes()[..bytes.len().min(8)]);
    }
}

#[cfg(target_family = "wasm")]
fn fill_random(bytes: &mut [u8]) {
    for byte in bytes {
        *byte = (js_sys::Math::random() * 256.0) as u8;
    }
}
