//! Sending each client what changed in the threads it watches, with what only streams (text
//! onto messages, a running tool's output, the context's usage) held back to go together at
//! most once per [`FRAME_INTERVAL`] per client, as terminals' frames are. An agent sends a
//! chunk every few milliseconds, and over a slow link each frame costs as much as its bytes.
//!
//! Anything else in a thread (an entry, a permission request, a question, the turn's end) goes
//! at once, and takes what the client's threads held back with it, so it's never seen before
//! the text that came first. What's held back is never computed ahead: a client's copy of the
//! thread stays as it was sent, and what goes is the difference from it then, so the chunks
//! held back merge by themselves.

use std::time::{Duration, Instant};

use agent_thread::AgentThread;
use agentz_protocol::thread::{HeldBodies, ThreadUpdate, hold_update};
use agentz_protocol::{ConnectionId, Event, ServerMessage};
use collections::HashMap;

use super::client_updates::send_to;
use super::key_logins::connection_thread;
use super::{Client, Input, Server};

/// How often a client is sent what only streams in its threads.
pub(super) const FRAME_INTERVAL: Duration = Duration::from_millis(75);

/// What a client was last sent of its threads, and what's held back from it.
#[derive(Default)]
pub(super) struct ThreadFrames {
    sent_at: Option<Instant>,
    /// The threads with changes held back, each with the first entry that may have changed
    /// since its copy was sent.
    held: HashMap<ConnectionId, usize>,
}

impl Server {
    /// Sends each client what changed in the threads it watches: the threads that changed
    /// now, and those whose changes it was held back.
    pub(super) fn send_thread_changes(&mut self) {
        // Entries before the first that changed are as every subscriber last got them.
        let changed: Vec<(ConnectionId, usize)> = std::mem::take(&mut self.changed_connections)
            .into_iter()
            .map(|connection| {
                let changed_from = self
                    .connection_thread_mut(connection)
                    .and_then(AgentThread::take_entries_changed_from);
                (connection, changed_from.unwrap_or(usize::MAX))
            })
            .collect();
        let now = Instant::now();
        let mut next_frame: Option<Instant> = None;
        for client in self.clients.values_mut() {
            let mut held = std::mem::take(&mut client.thread_frames.held);
            let due_at = client
                .thread_frames
                .sent_at
                .map(|sent_at| sent_at + FRAME_INTERVAL);
            let update_of = |client: &mut Client, connection, changed_from| {
                let thread = connection_thread(&self.threads, &self.login_sessions, connection);
                thread_update(client, connection, thread, changed_from)
            };
            let mut updates = Vec::new();
            let mut goes_now = due_at.is_none_or(|due_at| due_at <= now);
            for (connection, changed_from) in &changed {
                let changed_from = match held.remove(connection) {
                    Some(from) => from.min(*changed_from),
                    None => *changed_from,
                };
                if let Some((update, urgent)) = update_of(client, *connection, changed_from) {
                    goes_now |= urgent;
                    updates.push((*connection, changed_from, update));
                }
            }
            if !goes_now {
                // What only this pass's threads changed says nothing of the others: they're
                // worked out once something goes.
                held.extend(
                    updates
                        .into_iter()
                        .map(|(connection, changed_from, _)| (connection, changed_from)),
                );
                if !held.is_empty() {
                    next_frame = match (next_frame, due_at) {
                        (Some(next_frame), Some(due_at)) => Some(next_frame.min(due_at)),
                        (next_frame, due_at) => next_frame.or(due_at),
                    };
                }
                client.thread_frames.held = held;
                continue;
            }
            for (connection, changed_from) in held {
                if let Some((update, _)) = update_of(client, connection, changed_from) {
                    updates.push((connection, changed_from, update));
                }
            }
            if updates.is_empty() {
                continue;
            }
            client.thread_frames.sent_at = Some(now);
            for (connection, _, mut update) in updates {
                if let Some(copy) = client.copies.get_mut(&connection) {
                    copy.note_update(&mut update);
                }
                if let Some(sent) = client.threads.get_mut(&connection) {
                    hold_update(
                        sent,
                        client.held_bodies.entry(connection).or_default(),
                        &update,
                    );
                }
                send_to(
                    &client.outgoing,
                    ServerMessage::Event(Event::Thread { connection, update }),
                );
            }
        }
        if let Some(next_frame) = next_frame {
            self.schedule_thread_frame(next_frame.saturating_duration_since(now));
        }
    }

    /// Runs the server's loop again once `wait` is over, to send what was held back then.
    fn schedule_thread_frame(&mut self, wait: Duration) {
        if self.thread_frame_scheduled {
            return;
        }
        self.thread_frame_scheduled = true;
        let inputs = self.inputs.clone();
        self.runtime.spawn(async move {
            tokio::time::sleep(wait).await;
            inputs
                .unbounded_send(Input::Run(Box::new(|server| {
                    server.thread_frame_scheduled = false;
                })))
                .ok();
        });
    }
}

/// What changed in the thread `connection` since the client's copy, if it watches it, and
/// whether that has to go at once.
fn thread_update(
    client: &mut Client,
    connection: ConnectionId,
    view: Option<&AgentThread>,
    changed_from: usize,
) -> Option<(ThreadUpdate, bool)> {
    let view = view?;
    // Its window hasn't gone yet.
    if client.subscribing.contains_key(&connection) {
        return None;
    }
    let sent = client.threads.get(&connection)?;
    // A copy kept while the agent stopped is compared whole once the restarted thread has
    // read its transcript: before, the thread has no entries yet.
    let catching_up = client.catching_up.contains(&connection);
    if catching_up {
        if view.is_transcript_pending() {
            return None;
        }
        client.catching_up.remove(&connection);
    }
    let changed_from = if catching_up { 0 } else { changed_from };
    let bodies = client.held_bodies.get(&connection);
    let update = view.changes_for_held(sent, changed_from, bodies.unwrap_or(&HeldBodies::new()))?;
    let urgent = catching_up || !update.only_streams(sent.entries.len());
    Some((update, urgent))
}
