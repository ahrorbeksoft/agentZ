//! The relay's actor side (design/mcp-auth topic 9): [`Server::mcp_proxy_route`] answers
//! whether a session's request may pass and what it may carry, and [`Server::mcp_access`]
//! answers which credential the hop takes — the grant's access token, renewed
//! single-flight per server when it's near expiry or was just rejected (t3code's
//! refreshLock), so a burst of requests shares one renewal. The refresh uses only the
//! endpoints the verified issuer's metadata named when the grant was made, keeps a
//! refresh token and scopes the answer omitted, and can't undo a logout, a config change
//! or a newer sign-in: it's dropped if the grant it read has moved on.

use std::time::{Duration, SystemTime};

use agentz_protocol::mcp_servers::McpTransport;
use anyhow::Result;
use futures::channel::oneshot;
use url::Url;
use util::ResultExt as _;

use super::Server;
use crate::mcp_auth::{self, Note, OAuthTokens};
use crate::mcp_proxy::{Access, Routed};

/// A renewal's waiters: the requests that arrived while one refresh ran.
pub(super) type Renewals = collections::HashMap<String, Vec<Waiter>>;

/// A request waiting for a renewal, and the access token the server just refused it, if one:
/// the same token isn't an answer.
pub(super) struct Waiter {
    rejected: Option<String>,
    reply: oneshot::Sender<Access>,
}

/// What a grant lookup came to: the token for the hop, or a renewal to run.
enum Decision {
    Access(Access),
    Renew {
        token_endpoint: Url,
        refresh_token: String,
        client_id: String,
        client_secret: Option<String>,
        resource: String,
        /// The grant as it was read — the renewal is dropped if it moved.
        prior_token: String,
        prior_signed_in_at: SystemTime,
    },
}

impl Server {
    /// Whether the session `token`'s request for `name` may pass, and what it carries:
    /// the route the session was given, rechecked against the live config (the server
    /// must still be enabled for the session's account, at the address the route was
    /// registered for) — a changed server ends the route rather than relaying to where
    /// it now points — and ownership of any `Mcp-Session-Id` the request claims.
    pub(crate) fn mcp_proxy_route(
        &mut self,
        token: &str,
        name: &str,
        session_id: Option<&str>,
    ) -> Result<Routed, (u16, &'static str)> {
        let Some(session) = self.mcp_proxy.session(token) else {
            return Err((403, "The session credential is unknown."));
        };
        let Some(route) = session.routes.get(name) else {
            return Err((404, "This session doesn't have that MCP server."));
        };
        let thread_id = session.thread_id;
        let account = session.account.clone();
        let still = self
            .mcp_servers
            .iter()
            .find(|server| server.name == name && server.reaches(&account))
            .and_then(|server| match &server.transport {
                McpTransport::Remote { url, .. } if url == &route.url => Some(server),
                _ => None,
            })
            .is_some();
        if !still {
            self.mcp_proxy.drop_route(token, name);
            return Err((404, "That MCP server isn't given to this session anymore."));
        }
        match session_id {
            // A claimed session id must be one this route owns — a stale or foreign one
            // (or any, when the route never got one) is answered as expired.
            Some(session_id) if !route.upstream_sessions.contains(session_id) => {
                return Err((404, "That MCP session has expired."));
            }
            _ => {}
        }
        let takes_sign_in = self
            .mcp_servers
            .iter()
            .find(|server| server.name == name)
            .is_some_and(mcp_auth::can_sign_in);
        Ok(Routed {
            thread_id,
            url: route.url.clone(),
            headers: route.headers.clone(),
            authorization: route.authorization.clone(),
            takes_sign_in,
            http_client: self.http_client.clone(),
            streams: route.streams.subscribe(),
        })
    }

    /// The upstream issued `session_id` to this route on a good answer: the route owns
    /// it now.
    pub(crate) fn mcp_proxy_claim(&mut self, token: &str, name: &str, session_id: String) {
        // Claimed only while the route still exists — a dropped route forgets them all.
        self.mcp_proxy.claim(token, name, session_id);
    }

    /// The client ended `session_id` (a successful DELETE): the route forgets it.
    pub(crate) fn mcp_proxy_drop(&mut self, token: &str, name: &str, session_id: &str) {
        self.mcp_proxy.unclaim(token, name, session_id);
    }

    /// Which credential the hop for `name` takes. The answer is immediate unless the
    /// grant's access token is due (within `within` of expiring) or `rejected` names the
    /// current one — then one refresh per server runs and every caller shares it.
    pub(crate) fn mcp_access(
        &mut self,
        name: String,
        url: String,
        within: Duration,
        rejected: Option<String>,
        reply: oneshot::Sender<Access>,
    ) {
        match self.access_decision(&name, &url, within, rejected.as_deref()) {
            Decision::Access(access) => {
                if matches!(access, Access::Gone) {
                    // A rejected access token nothing can renew ends the sign-in: the
                    // grant goes, the row says Expired, the streams on it end.
                    self.mcp_auth.take_grant(&self.data_dir, &name).log_err();
                    self.mcp_auth.note(&name, Note::Expired);
                    self.mcp_proxy.credential_changed(&name);
                    self.refresh_sign_in_statuses();
                    self.send_changes();
                }
                if reply.send(access).is_err() {
                    // The relay gave up waiting; nothing to tell it.
                    log::debug!("an mcp access answer went nowhere");
                }
            }
            Decision::Renew {
                token_endpoint,
                refresh_token,
                client_id,
                client_secret,
                resource,
                prior_token,
                prior_signed_in_at,
            } => {
                let waiter = Waiter { rejected, reply };
                if let Some(waiters) = self.renewals.get_mut(&name) {
                    waiters.push(waiter);
                    return;
                }
                self.renewals.insert(name.clone(), vec![waiter]);
                let http_client = self.http_client.clone();
                self.spawn_then(
                    async move {
                        mcp_auth::refresh_tokens(
                            &http_client,
                            &token_endpoint,
                            &refresh_token,
                            &client_id,
                            &resource,
                            client_secret.as_deref(),
                        )
                        .await
                    },
                    move |server, result| {
                        server.finish_renewal(&name, &url, prior_token, prior_signed_in_at, result);
                    },
                );
            }
        }
    }

    /// The grant's access token if it's still good (not due, and not the rejected one),
    /// else a renewal — or `Gone` when a rejected token has no refresh token to renew it.
    /// No grant means the hop goes unsigned.
    fn access_decision(
        &self,
        name: &str,
        url: &str,
        within: Duration,
        rejected: Option<&str>,
    ) -> Decision {
        let Some(grant) = self.mcp_auth.grant(name, url) else {
            return Decision::Access(Access::Anonymous);
        };
        let due = match rejected {
            // The token that was rejected is only worth renewing if it's still the one —
            // another call may have rotated it already.
            Some(rejected) => rejected == grant.tokens.access_token,
            None => grant
                .tokens
                .expires_at
                .is_some_and(|expires_at| expires_at <= SystemTime::now() + within),
        };
        if !due {
            return Decision::Access(Access::Token(grant.tokens.access_token.clone()));
        }
        match grant.tokens.refresh_token.clone() {
            Some(refresh_token) => Decision::Renew {
                token_endpoint: grant.token_endpoint.clone(),
                refresh_token,
                client_id: grant.registration.client_id.clone(),
                client_secret: grant.registration.client_secret.clone(),
                resource: grant.resource.clone(),
                prior_token: grant.tokens.access_token.clone(),
                prior_signed_in_at: grant.signed_in_at,
            },
            None => match rejected {
                // The rejected token can't be renewed: the sign-in is over.
                Some(_) => Decision::Access(Access::Gone),
                // Already expired with nothing to renew it: the sign-in is over.
                None if grant
                    .tokens
                    .expires_at
                    .is_some_and(|expires_at| expires_at <= SystemTime::now()) =>
                {
                    Decision::Access(Access::Gone)
                }
                // Still valid but unrenewable: it goes until the upstream refuses it.
                None => Decision::Access(Access::Token(grant.tokens.access_token.clone())),
            },
        }
    }

    /// Applies a finished refresh, then answers everyone who waited on it with the state
    /// the grant is in *now* — the refresh is dropped (and the waiters get whatever
    /// stands) if the grant it read was replaced, removed or re-logged-in meanwhile.
    fn finish_renewal(
        &mut self,
        name: &str,
        url: &str,
        prior_token: String,
        prior_signed_in_at: SystemTime,
        result: Result<OAuthTokens>,
    ) {
        let waiters = self.renewals.remove(name).unwrap_or_default();
        // Whatever the refresh answered, it applies only to the grant it was started
        // from — a newer sign-in, a logout or a changed URL since then makes the result
        // (a rejection included) stale, and it must not touch what stands now.
        let grant = self
            .mcp_auth
            .grant(name, url)
            .filter(|grant| {
                grant.signed_in_at == prior_signed_in_at && grant.tokens.access_token == prior_token
            })
            .cloned();
        // The waiters' answer when the refresh killed the sign-in.
        let mut ended = false;
        match (result, grant) {
            (Ok(mut tokens), Some(grant)) => {
                let mut renewed = grant.clone();
                // What the answer omits is kept: a refresh token that isn't rotated
                // stays, and scopes it doesn't grant stay what they were.
                if tokens.refresh_token.is_none() {
                    tokens.refresh_token = grant.tokens.refresh_token.clone();
                }
                if tokens.scopes.is_empty() {
                    tokens.scopes = grant.scopes;
                }
                renewed.scopes = tokens.scopes.clone();
                renewed.tokens = tokens;
                renewed.renewed_at = Some(SystemTime::now());
                match self.mcp_auth.keep_grant(&self.data_dir, renewed) {
                    Ok(()) => {
                        self.refresh_sign_in_statuses();
                        self.send_changes();
                    }
                    Err(error) => {
                        log::error!("saving \"{name}\"'s renewed MCP sign-in: {error:#}");
                    }
                }
            }
            (Err(error), Some(_)) => {
                if error
                    .downcast_ref::<mcp_auth::OAuthTokenError>()
                    .is_some_and(|token_error| token_error.is_invalid_grant())
                {
                    // The grant is gone for good: out it goes, the row says Expired, and
                    // the streams on it end.
                    self.mcp_auth.take_grant(&self.data_dir, name).log_err();
                    self.mcp_auth.note(name, Note::Expired);
                    self.mcp_proxy.credential_changed(name);
                    self.refresh_sign_in_statuses();
                    self.send_changes();
                    ended = true;
                } else {
                    // Transient: the grant stays for the next try; nothing retries forever.
                    log::debug!("renewing \"{name}\"'s MCP sign-in: {error:#}");
                }
            }
            (Ok(_), None) | (Err(_), None) => {}
        }
        // Each waiter answers for what now stands; a second renewal is never cascaded —
        // a still-due or refused token gets Later (retryable) rather than another refresh.
        // Given the refused one again, the hop would be refused again, which ends the sign-in.
        for Waiter { rejected, reply } in waiters {
            let answer = if ended {
                Access::Gone
            } else {
                match self.access_decision(name, url, Duration::ZERO, rejected.as_deref()) {
                    Decision::Access(access) => access,
                    Decision::Renew { .. } => Access::Later,
                }
            };
            if reply.send(answer).is_err() {
                log::debug!("an mcp access answer went nowhere");
            }
        }
    }
}
