//! The per-session MCP relay on the pages server's loopback address (design/mcp-auth
//! topics 8 and 9): agents reach a signed-in remote server as
//! `http://127.0.0.1:<pages port>/mcp/up/<name>` with `Authorization: Bearer <session
//! credential>`, or through `mcp-bridge` on stdio when their agent doesn't take HTTP.
//! The credential names a [`Session`] — its thread, its account and the routes it was
//! given — so a call stays inside what the account reaches (t3code's `gatewayStillAllows`)
//! and never holds the real token: [`serve`] trades the session credential for it through
//! the server actor, which also renews it (`server/mcp_renewal.rs`).

mod serve;

use std::collections::HashSet;

use agentz_protocol::accounts::AgentAccount;
use agentz_protocol::mcp_servers::{McpServer, McpTransport};
use collections::HashMap;
use projects::ThreadId;
use tokio::sync::watch;

pub(crate) use serve::{Access, Routed, serve};

/// The sessions' relay routes, by bearer token. Registered when a thread starts (its
/// session credential, independent of agentZ's tool credential), removed on every place
/// `tool_sessions` is cleaned so a dead session's routes stop answering.
#[derive(Default)]
pub(crate) struct Sessions {
    sessions: HashMap<String, Session>,
}

/// One agent session's routes: the remote servers the session was given, by name.
pub(crate) struct Session {
    pub thread_id: ThreadId,
    pub account: AgentAccount,
    pub routes: HashMap<String, Route>,
}

/// How the relay reaches one configured remote server for a session: its configured
/// address and headers (each `${NAME}` filled), the upstream-issued session ids it owns,
/// and the epoch ending the streams open on it.
pub(crate) struct Route {
    /// The URL the server was configured with when the session started; a route whose
    /// server moved is dead (`Sessions::server_changed` drops it).
    pub url: String,
    /// The configured headers minus `Authorization`, which the relay applies itself.
    pub headers: Vec<(String, String)>,
    /// A configured `Authorization` value, sent only on the last hop.
    pub authorization: Option<String>,
    /// `Mcp-Session-Id`s the upstream issued to this credential on this route.
    pub upstream_sessions: HashSet<String>,
    /// Bumped to end the route's open streams (a sign-in change, a rejected token,
    /// end of the sign-in); a dropped route drops the sender, ending them too.
    pub streams: watch::Sender<u64>,
}

impl Route {
    fn new(url: String, headers: Vec<(String, String)>, authorization: Option<String>) -> Self {
        Route {
            url,
            headers,
            authorization,
            upstream_sessions: HashSet::new(),
            streams: watch::channel(0).0,
        }
    }
}

impl Sessions {
    /// Opens `session`'s routes under `token` (replacing whatever the token held — a new
    /// session is issued a fresh token, but a reused one must not keep stale routes).
    pub(crate) fn register(&mut self, token: String, session: Session) {
        self.sessions.insert(token, session);
    }

    /// The session `token` names, if it's still live.
    pub(crate) fn session(&self, token: &str) -> Option<&Session> {
        self.sessions.get(token)
    }

    /// `session_id` joins the route's owned set (bounded — the upstream won't issue many).
    pub(crate) fn claim(&mut self, token: &str, name: &str, session_id: String) {
        if let Some(route) = self
            .sessions
            .get_mut(token)
            .and_then(|session| session.routes.get_mut(name))
            && route.upstream_sessions.len() < 16
        {
            route.upstream_sessions.insert(session_id);
        }
    }

    /// `session_id` leaves the route's owned set (a successful DELETE).
    pub(crate) fn unclaim(&mut self, token: &str, name: &str, session_id: &str) {
        if let Some(route) = self
            .sessions
            .get_mut(token)
            .and_then(|session| session.routes.get_mut(name))
        {
            route.upstream_sessions.remove(session_id);
        }
    }

    /// Drops a route from its session, ending its streams.
    pub(crate) fn drop_route(&mut self, token: &str, name: &str) {
        if let Some(session) = self.sessions.get_mut(token) {
            session.routes.remove(name);
        }
    }

    /// Sessions of threads that no longer exist are revoked along with them.
    pub(crate) fn retain_threads(&mut self, keep: impl Fn(ThreadId) -> bool) {
        self.sessions.retain(|_, session| keep(session.thread_id));
    }

    /// Everything of the thread's session, revoked: dropping the routes ends every
    /// stream open on them.
    pub(crate) fn remove_thread(&mut self, thread_id: ThreadId) {
        self.sessions
            .retain(|_, session| session.thread_id != thread_id);
    }

    /// The token a thread's session goes under, if it's registered.
    #[cfg(unix)]
    pub(crate) fn token_of(&self, thread_id: ThreadId) -> Option<String> {
        self.sessions
            .iter()
            .find(|(_, session)| session.thread_id == thread_id)
            .map(|(token, _)| token.clone())
    }

    /// The server's config changed: each session's route for it stays only while the
    /// address, headers and authorization it was registered with still match.
    pub(crate) fn server_changed(
        &mut self,
        name: &str,
        url: Option<&str>,
        headers: &[(String, String)],
        authorization: Option<&str>,
    ) {
        for session in self.sessions.values_mut() {
            let stale = session.routes.get(name).is_some_and(|route| {
                Some(route.url.as_str()) != url
                    || route.headers != headers
                    || route.authorization.as_deref() != authorization
            });
            if stale {
                session.routes.remove(name);
            }
        }
    }

    /// `name` stopped being given to sessions `kept` is false for — it was disabled,
    /// kept off their account, or deleted: their routes drop, ending open streams.
    pub(crate) fn server_unavailable(&mut self, name: &str, kept: impl Fn(&AgentAccount) -> bool) {
        for session in self.sessions.values_mut() {
            if !kept(&session.account) {
                session.routes.remove(name);
            }
        }
    }

    /// The server was removed from the config: no session's route for it survives.
    pub(crate) fn server_removed(&mut self, name: &str) {
        for session in self.sessions.values_mut() {
            session.routes.remove(name);
        }
    }

    /// Ends the streams `thread_id`'s session has open on `name` (a rejected token's
    /// streams die before the row says the sign-in ended; the route stays for the next
    /// request, which gets a fresh token or the sign-in-over answer).
    pub(crate) fn end_streams(&mut self, thread_id: ThreadId, name: &str) {
        if let Some(route) = self
            .sessions
            .values_mut()
            .find(|session| session.thread_id == thread_id)
            .and_then(|session| session.routes.get_mut(name))
        {
            let next = *route.streams.borrow() + 1;
            route.streams.send(next).ok();
        }
    }

    /// `name`'s credential rotated or died (a sign-in finished, a logout, a grant lost
    /// to a rejected refresh): every stream open on it dies with the old credential.
    pub(crate) fn credential_changed(&mut self, name: &str) {
        for session in self.sessions.values_mut() {
            if let Some(route) = session.routes.get_mut(name) {
                let next = *route.streams.borrow() + 1;
                route.streams.send(next).ok();
            }
        }
    }
}

/// The routes a new session on `account` gets: one per enabled remote server it reaches
/// whose `${NAME}`s the machine's environment fills (a server with a missing variable is
/// skipped entirely, as is one its `kept_off` excludes the account from).
pub(crate) fn plan_routes(servers: &[McpServer], account: &AgentAccount) -> HashMap<String, Route> {
    let environment = |name: &str| std::env::var(name).ok();
    servers
        .iter()
        .filter(|server| server.reaches(account))
        .filter(|server| server.missing_environment(environment).is_empty())
        .filter_map(|server| match &server.transport {
            McpTransport::Remote { url, headers, .. } => {
                let (headers, authorization) = crate::mcp_servers::expanded_headers(headers);
                Some((
                    server.name.clone(),
                    Route::new(url.clone(), headers, authorization),
                ))
            }
            _ => None,
        })
        .collect()
}
