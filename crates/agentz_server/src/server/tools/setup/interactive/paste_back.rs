//! A login card's paste-back (topic 6 A): in the web app, a browser login's page sends the
//! browser back to `localhost` on the user's phone, where nothing listens, so the user pastes
//! the address it ended on and the server replays it against the loopback listener the
//! agent's login opened on its own machine
//! ([`agentz_protocol::Request::CompleteSetupLogin`]), with the checks
//! [`crate::login_callback`] makes.

use agentz_protocol::Response;
use agentz_protocol::thread::SetupKind;
use anyhow::{Context as _, bail};
use projects::ThreadId;

use super::{ClientId, Server};
use crate::login_callback::{callback_target, replay};

impl Server {
    /// Replays `address` to the card's login listener once it checks out, answering once the
    /// listener did; the login session then reports the login as any other does.
    pub(in crate::server) fn complete_setup_login(
        &mut self,
        client: ClientId,
        id: u64,
        thread_id: ThreadId,
        card_id: u64,
        address: String,
    ) {
        let checked = (|| {
            if !self.client_is_app(client) {
                bail!("only the app completes a login card");
            }
            let pending = self
                .setup
                .pending
                .get(&(thread_id, card_id))
                .with_context(|| format!("there's no open card {card_id}"))?;
            let (SetupKind::Login { .. }, Some(session)) = (&pending.kind, pending.login_session)
            else {
                bail!("that card isn't a login in progress");
            };
            let page = self
                .login_sessions
                .get(&session)
                .and_then(|login_session| login_session.thread.login_page().cloned())
                .context("this login has no page waiting for the browser to come back")?;
            callback_target(&page, &address)
        })();
        match checked {
            Ok((port, path)) => self.spawn_then(replay(port, path), move |server, result| {
                server.respond(client, id, result.map(|()| Response::Ok));
            }),
            Err(error) => self.respond(client, id, Err(error)),
        }
    }
}
