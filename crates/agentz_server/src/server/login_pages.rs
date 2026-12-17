//! Where a login's page goes, and the address pasted back from it. A page opens on this
//! machine only when the login was started here, by a client on this computer: one started
//! from another computer (a paired device, Tailscale, Cloud Relay, the web app, or the app
//! over SSH) hands its page to the clients, as every login does on a machine reached over SSH
//! ([`crate::browser::hands_pages_to_clients`]). Where the user's browser then can't reach the
//! agent's `localhost` (anything but SSH, whose app forwards the port), the address it ends on
//! is pasted back ([`Request::CompleteLoginPage`]) and replayed here
//! ([`crate::login_callback`]).
//!
//! [`Request::CompleteLoginPage`]: agentz_protocol::Request::CompleteLoginPage

use agentz_protocol::{ConnectionId, Response};
use anyhow::{Context as _, bail};

use super::{ClientId, Server};
use crate::login_callback::{callback_target, replay};

impl Server {
    /// Notes who started the connection's login: its page goes to the clients when it's a
    /// client on another computer. The server's own clients (agents' tool calls) are on this
    /// one.
    pub(super) fn note_login_start(&mut self, connection: ConnectionId, client: ClientId) {
        let remote = self
            .clients
            .get(&client)
            .and_then(|client| client.hello.as_ref())
            .is_some_and(|hello| hello.remote);
        // Those that ended, so the set doesn't grow with every login session.
        let threads = &self.threads;
        let login_sessions = &self.login_sessions;
        self.remote_logins.retain(|connection| match connection {
            ConnectionId::Thread(thread_id) => threads.contains_key(thread_id),
            ConnectionId::LoginSession(login_session_id) => {
                login_sessions.contains_key(login_session_id)
            }
        });
        if remote {
            self.remote_logins.insert(connection);
        } else {
            self.remote_logins.remove(&connection);
        }
    }

    /// Whether the connection's login hands its page to the clients rather than opening it in
    /// this machine's browser.
    pub(super) fn login_pages_to_clients(&self, connection: ConnectionId) -> bool {
        self.hands_pages_to_clients || self.remote_logins.contains(&connection)
    }

    /// Replays `address` to the connection's login listener once it checks out as its page's
    /// `redirect_uri`, answering once the listener did; the agent then reports the login as
    /// it would have had the browser reached it.
    pub(super) fn complete_login_page(
        &mut self,
        client: ClientId,
        id: u64,
        connection: ConnectionId,
        address: String,
    ) {
        let checked = (|| {
            if !self.client_is_app(client) {
                bail!("only the app completes a login");
            }
            let thread = self
                .connection_thread(connection)
                .context("the agent isn't running")?;
            if !thread.is_authenticating() && !self.terminal_login_runs(connection) {
                bail!("{} isn't logging in", thread.agent_name());
            }
            let page = thread
                .login_page()
                .context("this login has no page waiting for the browser to come back")?;
            callback_target(page, &address)
        })();
        match checked {
            Ok((port, path)) => self.spawn_then(replay(port, path), move |server, result| {
                server.respond(client, id, result.map(|()| Response::Ok));
            }),
            Err(error) => self.respond(client, id, Err(error)),
        }
    }
}
