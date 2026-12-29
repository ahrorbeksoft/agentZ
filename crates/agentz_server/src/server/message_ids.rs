//! The user's messages as clients send them (`Request::Prompt`, `Request::QueueMessage`), each
//! with an id the client gave it: one sent again, as a client does after the connection
//! dropped before the answer came, goes once. A message that comes while the agent works
//! joins the queue, as the client would have queued it had it known. One to an archived thread
//! brings it back.

use agentz_protocol::{ConnectionId, PromptPart, Response};
use anyhow::Result;
use collections::{HashMap, VecDeque};
use projects::ThreadId;

use super::Server;

/// How many of a thread's message ids are remembered: far more than a client resends.
const REMEMBERED_IDS: usize = 64;

/// The ids of the messages each thread took, newest last.
#[derive(Default)]
pub(super) struct MessageIds(HashMap<ThreadId, VecDeque<u64>>);

impl MessageIds {
    fn knows(&self, thread_id: ThreadId, id: u64) -> bool {
        self.0.get(&thread_id).is_some_and(|ids| ids.contains(&id))
    }

    pub(super) fn remember(&mut self, thread_id: ThreadId, id: u64) {
        let ids = self.0.entry(thread_id).or_default();
        ids.push_back(id);
        if ids.len() > REMEMBERED_IDS {
            ids.pop_front();
        }
    }

    pub(super) fn forget_thread(&mut self, thread_id: ThreadId) {
        self.0.remove(&thread_id);
    }
}

impl Server {
    /// A user's message from a client: sent, or queued while the agent works or others wait.
    pub(super) fn user_prompt(
        &mut self,
        connection: ConnectionId,
        prompt: Vec<PromptPart>,
        message_id: Option<u64>,
        queue: bool,
    ) -> Result<Response> {
        let ConnectionId::Thread(thread_id) = connection else {
            return self.prompt(connection, prompt, None, message_id);
        };
        if let Some(id) = message_id
            && self.message_ids.knows(thread_id, id)
        {
            return Ok(Response::Ok);
        }
        self.ensure_takes_messages(thread_id)?;
        self.forget_failed_move(thread_id);
        let response = if queue || self.message_waits(thread_id) {
            self.queue_thread(connection)?;
            self.queue_message(connection, thread_id, prompt, message_id)?;
            Response::Ok
        } else {
            self.send_message(thread_id, prompt, message_id, None)?
        };
        // Only once it's taken: a message refused leaves the thread archived.
        self.projects.unarchive_thread(thread_id);
        // While what it mentions is still read too, the conversation showing nothing of it: a
        // draft goes as the user leaves it, and this message with it.
        self.projects.set_draft(thread_id, false);
        self.draft_due.remove(&thread_id);
        if let Some(id) = message_id {
            self.message_ids.remember(thread_id, id);
        }
        Ok(response)
    }

    /// Whether a message sent to the thread now would wait: its agent works or others wait
    /// before it, one whose mentions are still read or whose workspace is made among them.
    fn message_waits(&self, thread_id: ThreadId) -> bool {
        // One in the moment between the turn's end and the move would start another turn.
        let is_accepted = self
            .projects
            .thread(thread_id)
            .is_some_and(|thread| thread.accepted_move().is_some());
        is_accepted
            || self.queues.has_messages(thread_id)
            || self.has_waiting_prompt(thread_id)
            || self.threads.get(&thread_id).is_some_and(|thread| {
                thread.is_working() || !thread.state.steering_messages.is_empty()
            })
    }
}
