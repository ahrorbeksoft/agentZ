//! Threads a client keeps without showing them (`Request::UnwatchThread`), as the app keeps
//! the threads opened lately so going back to one is instant: they get every change, but
//! don't count as open, so their agents stop once idle and their empty drafts are removed.

use agentz_protocol::{ConnectionId, Response};
use anyhow::{Context as _, Result};

use super::{ClientId, Server};

impl Server {
    pub(super) fn unwatch_thread(
        &mut self,
        client: ClientId,
        connection: ConnectionId,
    ) -> Result<Response> {
        let subscriber = self.client(client)?;
        anyhow::ensure!(
            subscriber.threads.contains_key(&connection),
            "not subscribed to the thread"
        );
        subscriber.unwatched.insert(connection);
        self.sweep_drafts();
        Ok(Response::Ok)
    }

    /// Shows the thread again: its agent starts if it was stopped meanwhile, and the client's
    /// copy is brought up to date as a whole with the next changes sent.
    pub(super) fn watch_thread(
        &mut self,
        client: ClientId,
        connection: ConnectionId,
    ) -> Result<Response> {
        let subscriber = self.client(client)?;
        anyhow::ensure!(
            subscriber.threads.contains_key(&connection),
            "not subscribed to the thread"
        );
        subscriber.unwatched.remove(&connection);
        // What it missed while its agent was stopped can be anywhere in the conversation.
        subscriber.catching_up.insert(connection);
        self.update_thread(connection, |_| ())
            .context("opening the thread")?;
        Ok(Response::Ok)
    }

    /// Every client's copy of the connection is compared whole at its next change: a thread
    /// just started has nothing in common with what they were sent before.
    pub(super) fn catch_up_subscribers(&mut self, connection: ConnectionId) {
        for client in self.clients.values_mut() {
            if client.threads.contains_key(&connection) {
                client.catching_up.insert(connection);
            }
        }
    }
}
