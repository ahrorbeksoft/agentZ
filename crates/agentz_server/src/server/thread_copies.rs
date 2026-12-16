//! Clients' copies of threads, kept so a client picks up where it was
//! (`Request::ResumeThread`): from an internet cafe a window costs a round trip and tens of
//! kilobytes, and the connection drops often. Each copy (`Client::threads`) has an id and a
//! revision, raised by every update sent and every page or bodies answered, and the last
//! updates that raised it ([`CopyLog`]). When the client unsubscribes or its connection
//! drops, its copies are kept a while ([`KeptCopies`]); a client resuming one at its revision,
//! or a little behind it (updates sent into a connection that had already dropped), gets the
//! logged updates it missed and then what changed since, compared whole as a copy shown
//! again is. A copy still held by a connection the server hasn't noticed dropped is copied.

use std::collections::VecDeque;
use std::time::{Duration, Instant};

use agentz_protocol::thread::{HeldBodies, ThreadUpdate, ThreadView};
use agentz_protocol::{ConnectionId, Event, Response, ServerMessage};
use collections::HashMap;

use super::client_updates::send_to;
use super::{ClientId, Server};

/// How many of a copy's last updates are kept to send again: more than go into a connection
/// in the seconds before the server notices it dropped.
const LOGGED_UPDATES: usize = 32;
/// How long a copy is kept once its client let go of it.
const KEPT_FOR: Duration = Duration::from_secs(2 * 60 * 60);
/// The most copies kept for clients gone: each is a thread's window, tens of kilobytes.
const KEPT_COPIES: usize = 64;

/// A client's copy's id and revision, and the last updates that raised it.
#[derive(Clone, Debug)]
pub(super) struct CopyLog {
    pub(super) id: u64,
    pub(super) revision: u64,
    /// By the revision each brings the copy to; `None` for a page or bodies answered, which
    /// aren't sent again.
    log: VecDeque<(u64, Option<ThreadUpdate>)>,
}

impl CopyLog {
    pub(super) fn new() -> Self {
        Self {
            id: random_id(),
            revision: 0,
            log: VecDeque::new(),
        }
    }

    /// Raises the revision for `update`, about to go, and logs it.
    pub(super) fn note_update(&mut self, update: &mut ThreadUpdate) {
        self.revision += 1;
        update.revision = self.revision;
        self.push(Some(update.clone()));
    }

    /// Raises the revision for a page or bodies answered; the answer carries it.
    pub(super) fn note_answer(&mut self) -> u64 {
        self.revision += 1;
        self.push(None);
        self.revision
    }

    fn push(&mut self, update: Option<ThreadUpdate>) {
        self.log.push_back((self.revision, update));
        if self.log.len() > LOGGED_UPDATES {
            self.log.pop_front();
        }
    }

    /// The updates that bring a client's copy at `revision` to this one: none when it's at
    /// it; `None` when it can't be (an answer or an update no longer logged in between).
    fn updates_since(&self, revision: u64) -> Option<Vec<ThreadUpdate>> {
        if revision > self.revision {
            return None;
        }
        let missed = (self.revision - revision) as usize;
        if missed > self.log.len() {
            return None;
        }
        self.log
            .iter()
            .skip(self.log.len() - missed)
            .map(|(_, update)| update.clone())
            .collect()
    }
}

/// A copy whose client let go of it.
struct KeptCopy {
    connection: ConnectionId,
    view: ThreadView,
    bodies: HeldBodies,
    log: CopyLog,
    kept_at: Instant,
}

/// The copies kept for clients that let go of them, by id.
#[derive(Default)]
pub(super) struct KeptCopies(HashMap<u64, KeptCopy>);

impl KeptCopies {
    fn keep(
        &mut self,
        connection: ConnectionId,
        view: ThreadView,
        bodies: HeldBodies,
        log: CopyLog,
    ) {
        let now = Instant::now();
        self.0
            .retain(|_, kept| now.duration_since(kept.kept_at) < KEPT_FOR);
        while self.0.len() >= KEPT_COPIES {
            let Some(oldest) = self
                .0
                .iter()
                .min_by_key(|(_, kept)| kept.kept_at)
                .map(|(id, _)| *id)
            else {
                break;
            };
            self.0.remove(&oldest);
        }
        self.0.insert(
            log.id,
            KeptCopy {
                connection,
                view,
                bodies,
                log,
                kept_at: now,
            },
        );
    }
}

/// A random id, so a copy from before the server restarted is never taken for a new one.
pub(super) fn random_id() -> u64 {
    use ring::rand::SecureRandom as _;
    let mut bytes = [0u8; 8];
    if ring::rand::SystemRandom::new().fill(&mut bytes).is_err() {
        log::error!("no randomness for a copy's id");
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default();
        return now.as_nanos() as u64;
    }
    u64::from_le_bytes(bytes)
}

impl Server {
    /// Keeps the client's copy of `connection`, which it let go of, for it to resume.
    pub(super) fn keep_copy(&mut self, client: ClientId, connection: ConnectionId) {
        let Some(subscriber) = self.clients.get_mut(&client) else {
            return;
        };
        let view = subscriber.threads.remove(&connection);
        let bodies = subscriber.held_bodies.remove(&connection);
        let log = subscriber.copies.remove(&connection);
        // A copy still waiting for its window is nothing the client holds.
        if subscriber.subscribing.contains_key(&connection) {
            return;
        }
        if let (Some(view), Some(log)) = (view, log) {
            self.kept_copies
                .keep(connection, view, bodies.unwrap_or_default(), log);
        }
    }

    /// Keeps every copy of a client gone.
    pub(super) fn keep_copies(&mut self, client: ClientId) {
        let connections: Vec<ConnectionId> = self
            .clients
            .get(&client)
            .map(|subscriber| subscriber.copies.keys().copied().collect())
            .unwrap_or_default();
        for connection in connections {
            self.keep_copy(client, connection);
        }
    }

    /// Resumes the client's copy of `connection` when it's kept and can be brought up to
    /// date, else subscribes it anew.
    pub(super) fn resume_thread(
        &mut self,
        client: ClientId,
        id: u64,
        connection: ConnectionId,
        copy: u64,
        revision: u64,
    ) {
        let Some((view, bodies, log, updates)) =
            self.find_copy(connection, copy)
                .and_then(|(view, bodies, log)| {
                    let updates = log.updates_since(revision)?;
                    Some((view, bodies, log, updates))
                })
        else {
            return self.subscribe_thread(client, id, connection);
        };
        // As subscribing does: the thread opens, its agent starting if it isn't running.
        if let Err(error) = self.update_thread(connection, |_| ()) {
            return self.respond(client, id, Err(error));
        }
        let Some(subscriber) = self.clients.get_mut(&client) else {
            return;
        };
        if let Some(replaced) = subscriber.subscribing.remove(&connection) {
            send_to(
                &subscriber.outgoing,
                ServerMessage::Response {
                    id: replaced,
                    result: Err(agentz_protocol::ErrorResponse {
                        message: "subscribed to the thread again".to_string(),
                    }),
                },
            );
        }
        let copy = log.id;
        subscriber.threads.insert(connection, view);
        subscriber.held_bodies.insert(connection, bodies);
        subscriber.copies.insert(connection, log);
        subscriber.unwatched.remove(&connection);
        // What changed since can be anywhere in the conversation: it's compared whole with
        // the next changes, which go before the answer.
        subscriber.catching_up.insert(connection);
        for update in updates {
            send_to(
                &subscriber.outgoing,
                ServerMessage::Event(Event::Thread { connection, update }),
            );
        }
        self.sweep_drafts();
        self.respond(client, id, Ok(Response::ThreadResumed { copy }));
    }

    /// The copy `copy` of `connection`: a kept one, or one a client holds (its connection
    /// may have dropped without the server noticing yet), copied.
    fn find_copy(
        &mut self,
        connection: ConnectionId,
        copy: u64,
    ) -> Option<(ThreadView, HeldBodies, CopyLog)> {
        if let Some(kept) = self.kept_copies.0.remove(&copy) {
            return (kept.connection == connection).then_some((kept.view, kept.bodies, kept.log));
        }
        self.clients.values().find_map(|holder| {
            let log = holder.copies.get(&connection)?;
            if log.id != copy || holder.subscribing.contains_key(&connection) {
                return None;
            }
            let view = holder.threads.get(&connection)?.clone();
            let bodies = holder
                .held_bodies
                .get(&connection)
                .cloned()
                .unwrap_or_default();
            // Its own id: two clients' copies change apart.
            let mut log = log.clone();
            log.id = random_id();
            Some((view, bodies, log))
        })
    }
}
