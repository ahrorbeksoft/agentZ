//! Opening a thread for a client (`Request::SubscribeThread`): the window of its newest
//! entries, answered once the thread has its conversation, so a thread whose agent wasn't
//! running isn't sent empty and then whole; and the older entries and tool calls' bodies the
//! client asks for as the user scrolls up or opens a call. The client's copy
//! (`Client::threads`) is kept as it holds the thread (`agentz_protocol::thread::HeldBodies`),
//! so what changes after is sent as edits of what it has.

use agentz_protocol::thread::{ThreadView, ThreadWindow, hold_calls, hold_page, hold_window};
use agentz_protocol::{ConnectionId, Response, ServerMessage};
use anyhow::{Context as _, Result};

use super::client_updates::send_to;
use super::thread_copies::CopyLog;
use super::{ClientId, Server};

impl Server {
    /// Subscribes the client to the connection and answers with its window, now or, while
    /// its thread reads the transcript it kept, once that's in.
    pub(super) fn subscribe_thread(&mut self, client: ClientId, id: u64, connection: ConnectionId) {
        match self.start_subscription(client, id, connection) {
            Ok(Some(window)) => self.respond(client, id, Ok(Response::Thread(window))),
            Ok(None) => {}
            Err(error) => self.respond(client, id, Err(error)),
        }
    }

    /// The thread's window, when it can go now; `None` when it waits for the transcript.
    fn start_subscription(
        &mut self,
        client: ClientId,
        id: u64,
        connection: ConnectionId,
    ) -> Result<Option<ThreadWindow>> {
        self.client(client)?;
        let (mut window, pending) = self.update_thread(connection, |thread| {
            let pending = thread.is_transcript_pending();
            ((!pending).then(|| thread.window()), pending)
        })?;
        let subscriber = self.client(client)?;
        // Updates are diffed against what the client has; until the answer goes, it has
        // nothing, and none are sent.
        let (held, bodies) = window.as_ref().map(hold_window).unwrap_or_default();
        subscriber.threads.insert(connection, held);
        subscriber.held_bodies.insert(connection, bodies);
        match &mut window {
            Some(window) => {
                let copy = CopyLog::new();
                window.copy = copy.id;
                subscriber.copies.insert(connection, copy);
            }
            None => {
                subscriber.copies.remove(&connection);
            }
        }
        subscriber.unwatched.remove(&connection);
        subscriber.catching_up.remove(&connection);
        let replaced = if pending {
            subscriber.subscribing.insert(connection, id)
        } else {
            subscriber.subscribing.remove(&connection)
        };
        if let Some(replaced) = replaced {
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
        self.sweep_drafts();
        Ok(window)
    }

    /// Answers the subscriptions waiting for their thread's transcript, now that it's in,
    /// before the changes after it are sent.
    pub(super) fn answer_waiting_subscriptions(&mut self) {
        if self
            .clients
            .values()
            .all(|client| client.subscribing.is_empty())
        {
            return;
        }
        let mut answers = Vec::new();
        for (client_id, client) in &self.clients {
            for (&connection, &id) in &client.subscribing {
                let view = match connection {
                    ConnectionId::Thread(thread_id) => self
                        .threads
                        .get(&thread_id)
                        .map(|thread| (thread.is_transcript_pending(), &**thread)),
                    ConnectionId::LoginSession(login_session_id) => self
                        .login_sessions
                        .get(&login_session_id)
                        .map(|session| (false, &*session.thread)),
                };
                match view {
                    Some((true, _)) => {}
                    Some((false, view)) => {
                        answers.push((*client_id, connection, id, Some(view.window())))
                    }
                    None => answers.push((*client_id, connection, id, None)),
                }
            }
        }
        for (client_id, connection, id, view) in answers {
            let Some(client) = self.clients.get_mut(&client_id) else {
                continue;
            };
            client.subscribing.remove(&connection);
            let result = match view {
                Some(mut window) => {
                    let (held, bodies) = hold_window(&window);
                    client.threads.insert(connection, held);
                    client.held_bodies.insert(connection, bodies);
                    let copy = CopyLog::new();
                    window.copy = copy.id;
                    client.copies.insert(connection, copy);
                    Ok(Response::Thread(window))
                }
                None => {
                    client.threads.remove(&connection);
                    client.held_bodies.remove(&connection);
                    client.copies.remove(&connection);
                    Err(agentz_protocol::ErrorResponse {
                        message: "the thread closed".to_string(),
                    })
                }
            };
            send_to(&client.outgoing, ServerMessage::Response { id, result });
        }
    }

    /// Ends a subscription's wait for its window, as the client unsubscribes.
    pub(super) fn end_waiting_subscription(&mut self, client: ClientId, connection: ConnectionId) {
        let Some(subscriber) = self.clients.get_mut(&client) else {
            return;
        };
        if let Some(id) = subscriber.subscribing.remove(&connection) {
            send_to(
                &subscriber.outgoing,
                ServerMessage::Response {
                    id,
                    result: Err(agentz_protocol::ErrorResponse {
                        message: "unsubscribed from the thread".to_string(),
                    }),
                },
            );
        }
    }

    /// Entries before `before`, as previews, for a client scrolling up. Its copy holds them
    /// from now on.
    pub(super) fn thread_entries(
        &mut self,
        client: ClientId,
        connection: ConnectionId,
        before: usize,
        from: Option<usize>,
    ) -> Result<Response> {
        let view = self.open_view(connection)?;
        let mut page = view.page_before(before, from);
        let held_turns = self
            .clients
            .get(&client)
            .and_then(|subscriber| subscriber.threads.get(&connection))
            .map(|held| view.turns_before_held(held, page.start));
        page.turns = held_turns.unwrap_or_default();
        let subscriber = self.client(client)?;
        if let Some(held) = subscriber.threads.get_mut(&connection) {
            hold_page(
                held,
                subscriber.held_bodies.entry(connection).or_default(),
                &page,
            );
        }
        if let Some(copy) = subscriber.copies.get_mut(&connection) {
            page.revision = copy.note_answer();
        }
        Ok(Response::ThreadEntries(page))
    }

    /// Tool calls whole, for a client opening them. Its copy holds them whole from now on.
    pub(super) fn tool_call_bodies(
        &mut self,
        client: ClientId,
        connection: ConnectionId,
        entries: &[usize],
    ) -> Result<Response> {
        let calls = self.open_view(connection)?.tool_call_bodies(entries);
        let subscriber = self.client(client)?;
        if let Some(held) = subscriber.threads.get_mut(&connection) {
            hold_calls(
                held,
                subscriber.held_bodies.entry(connection).or_default(),
                &calls,
            );
        }
        let revision = subscriber
            .copies
            .get_mut(&connection)
            .map(CopyLog::note_answer)
            .unwrap_or_default();
        Ok(Response::ToolCallBodies { calls, revision })
    }

    /// A running thread's or login session's view, with its conversation in. None
    /// of the requests start an agent: a client asks only for what it has subscribed to.
    pub(super) fn open_view(&self, connection: ConnectionId) -> Result<&ThreadView> {
        let view: &ThreadView = match connection {
            ConnectionId::Thread(thread_id) => {
                let thread = self
                    .threads
                    .get(&thread_id)
                    .context("the thread isn't open")?;
                anyhow::ensure!(
                    !thread.is_transcript_pending(),
                    "the thread is still reading its conversation"
                );
                thread
            }
            ConnectionId::LoginSession(login_session_id) => {
                &self
                    .login_sessions
                    .get(&login_session_id)
                    .context("no such login session")?
                    .thread
            }
        };
        Ok(view)
    }
}
