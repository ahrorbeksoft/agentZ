//! The per-session MCP relay on the pages server's loopback address (design/mcp-auth
//! topics 8 and 9): agents reach a signed-in remote server as
//! `http://127.0.0.1:<pages port>/mcp/up/<name>` with `Authorization: Bearer <session
//! credential>`, or through `mcp-bridge` on stdio when their agent doesn't take HTTP.
//! The credential names a [`Session`] — its thread, its account and the routes it was
//! given — so a call stays inside what the account reaches (t3code's `gatewayStillAllows`)
//! and never holds the real token: [`serve`] trades the session credential for it through
//! the server actor, which also renews it (`server/mcp_renewal.rs`).

mod serve;

use std::collections::VecDeque;

use agentz_protocol::accounts::AgentAccount;
use agentz_protocol::mcp_servers::{McpServer, McpTransport};
use collections::HashMap;
use projects::ThreadId;
use tokio::sync::watch;

pub(crate) use serve::{Access, Routed, serve};

/// How many `Mcp-Session-Id`s a route keeps. An agent whose sessions expire opens another each
/// time and never says which ended.
const MAX_UPSTREAM_SESSIONS: usize = 16;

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
    /// `Mcp-Session-Id`s the upstream issued to this credential on this route, the least
    /// recently used first.
    upstream_sessions: VecDeque<String>,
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
            upstream_sessions: VecDeque::new(),
            streams: watch::channel(0).0,
        }
    }

    /// `session_id` was just issued or used. The one unused the longest makes room for it, not
    /// the oldest: an upstream may name a new one on every answer while its client keeps to the
    /// first.
    fn keep_upstream_session(&mut self, session_id: String) {
        self.upstream_sessions.retain(|kept| *kept != session_id);
        self.upstream_sessions.push_back(session_id);
        while self.upstream_sessions.len() > MAX_UPSTREAM_SESSIONS {
            self.upstream_sessions.pop_front();
        }
    }
}

/// The upstream sessions of a route handed to a new server with its agent, which goes on
/// using them.
#[cfg(unix)]
#[derive(serde::Serialize, serde::Deserialize)]
pub(crate) struct HandedOffRoute {
    pub server: String,
    pub url: String,
    pub upstream_sessions: Vec<String>,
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

    /// `session_id` joins the route's owned set.
    pub(crate) fn claim(&mut self, token: &str, name: &str, session_id: String) {
        if let Some(route) = self
            .sessions
            .get_mut(token)
            .and_then(|session| session.routes.get_mut(name))
        {
            route.keep_upstream_session(session_id);
        }
    }

    /// Whether the route owns `session_id`, which a request on it uses.
    pub(crate) fn uses(&mut self, token: &str, name: &str, session_id: &str) -> bool {
        let Some(route) = self
            .sessions
            .get_mut(token)
            .and_then(|session| session.routes.get_mut(name))
            .filter(|route| {
                route
                    .upstream_sessions
                    .iter()
                    .any(|kept| kept == session_id)
            })
        else {
            return false;
        };
        route.keep_upstream_session(session_id.to_string());
        true
    }

    /// `session_id` leaves the route's owned set (a successful DELETE).
    pub(crate) fn unclaim(&mut self, token: &str, name: &str, session_id: &str) {
        if let Some(route) = self
            .sessions
            .get_mut(token)
            .and_then(|session| session.routes.get_mut(name))
        {
            route.upstream_sessions.retain(|kept| kept != session_id);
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

    /// The upstream sessions of `token`'s routes, for the server that takes its agent over.
    #[cfg(unix)]
    pub(crate) fn hand_off_routes(&self, token: &str) -> Vec<HandedOffRoute> {
        self.session(token)
            .into_iter()
            .flat_map(|session| &session.routes)
            .filter(|(_, route)| !route.upstream_sessions.is_empty())
            .map(|(name, route)| HandedOffRoute {
                server: name.clone(),
                url: route.url.clone(),
                upstream_sessions: route.upstream_sessions.iter().cloned().collect(),
            })
            .collect()
    }

    /// Gives `token`'s routes back the upstream sessions they had in the server before, those
    /// that still go to the same address.
    #[cfg(unix)]
    pub(crate) fn adopt_routes(&mut self, token: &str, routes: Vec<HandedOffRoute>) {
        let Some(session) = self.sessions.get_mut(token) else {
            return;
        };
        for handed in routes {
            if let Some(route) = session
                .routes
                .get_mut(&handed.server)
                .filter(|route| route.url == handed.url)
            {
                for session_id in handed.upstream_sessions {
                    route.keep_upstream_session(session_id);
                }
            }
        }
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

#[cfg(test)]
mod tests {
    use agentz_protocol::accounts::AccountId;
    use agentz_protocol::agents::AgentId;

    use super::*;

    /// A session of thread 1 with one route, `fake`, to `url`.
    fn sessions(url: &str) -> Sessions {
        let mut sessions = Sessions::default();
        let route = Route::new(url.into(), Vec::new(), None);
        sessions.register(
            "token".into(),
            Session {
                thread_id: ThreadId(1),
                account: AgentAccount {
                    agent_id: AgentId::new("mock"),
                    account: Some(AccountId(1)),
                },
                routes: [("fake".to_string(), route)].into_iter().collect(),
            },
        );
        sessions
    }

    #[test]
    fn a_route_forgets_the_session_unused_the_longest() {
        let mut sessions = sessions("https://fake.test/mcp");
        for id in ["used", "left"] {
            sessions.claim("token", "fake", id.into());
        }
        // An upstream that names a new session on every answer, to a client that keeps to one.
        for answer in 0..MAX_UPSTREAM_SESSIONS {
            assert!(sessions.uses("token", "fake", "used"));
            sessions.claim("token", "fake", format!("session-{answer}"));
        }
        assert!(sessions.uses("token", "fake", "used"));
        let newest = format!("session-{}", MAX_UPSTREAM_SESSIONS - 1);
        assert!(sessions.uses("token", "fake", &newest));
        assert!(!sessions.uses("token", "fake", "left"));
    }

    #[cfg(unix)]
    #[test]
    fn a_route_handed_off_keeps_its_sessions_at_the_same_address_only() {
        let mut before = sessions("https://fake.test/mcp");
        before.claim("token", "fake", "open".into());
        for (url, kept) in [
            ("https://fake.test/mcp", true),
            ("https://moved.test/mcp", false),
        ] {
            let mut after = sessions(url);
            after.adopt_routes("token", before.hand_off_routes("token"));
            assert_eq!(after.uses("token", "fake", "open"), kept, "{url}");
        }
    }
}
