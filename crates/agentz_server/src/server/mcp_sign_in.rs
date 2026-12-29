//! The `Request::McpSignIn` side of MCP sign-ins (design/mcp-auth):
//! Start binds the loopback listener *before* discovery and registration so DCR registers
//! the real redirect URI; the browser's redirect and a pasted address then go through the
//! same checks and exchange ([`Server::finish_sign_in`]), and only a kept grant shows the
//! success page. Nothing here runs on the server's actor: the work is `spawn_then`'d, and
//! the listener's requests arrive on the inbox like everything else's.

use std::time::Instant;

use agentz_protocol::mcp_servers::{McpServer, McpTransport};
use agentz_protocol::mcp_sign_in::{McpSignInRequest, McpSignInState, display_url};
use agentz_protocol::{ConnectionId, Response};
use anyhow::{Result, anyhow};
use futures::channel::oneshot;
use projects::ThreadId;
use url::Url;
use util::ResultExt as _;

use super::mcp_cards::url_fingerprint;
use super::{ClientId, Input, Server};
use crate::mcp_auth::{self, Grant, Note, Probe};
use crate::mcp_servers;

impl Server {
    pub(super) fn mcp_sign_in_request(
        &mut self,
        client: ClientId,
        id: u64,
        request: McpSignInRequest,
    ) {
        match request {
            McpSignInRequest::Start {
                server,
                client_secret,
            } => self.start_sign_in(client, id, &server, client_secret),
            McpSignInRequest::Complete {
                server,
                callback_url,
            } => self.complete_sign_in(client, id, &server, &callback_url),
            McpSignInRequest::Cancel { server } => {
                self.mcp_auth.invalidate_attempt(&server);
                self.refresh_sign_in_statuses();
                self.respond(client, id, Ok(Response::Ok));
            }
            McpSignInRequest::LogOut { server } => self.log_out_sign_in(client, id, &server),
            McpSignInRequest::NotNow {
                thread_id,
                server,
                tool_call_id,
            } => {
                self.mcp_sign_in_not_now(thread_id, &server, &tool_call_id);
                self.respond(client, id, Ok(Response::Ok));
            }
        }
    }

    /// Start: bind the listener, then discover and register off the actor. Answered
    /// `McpSignInStarted` with the page to open; `ClientNeeded` answers `Ok` and the
    /// server's status says the rest.
    fn start_sign_in(
        &mut self,
        client: ClientId,
        id: u64,
        name: &str,
        client_secret: Option<String>,
    ) {
        if let Err(error) = self.start_sign_in_inner(name, client_secret, client, id) {
            self.respond(client, id, Err(error));
        }
    }

    fn start_sign_in_inner(
        &mut self,
        name: &str,
        client_secret: Option<String>,
        client: ClientId,
        id: u64,
    ) -> Result<()> {
        let server = self
            .mcp_servers
            .iter()
            .find(|server| server.name == name)
            .ok_or_else(|| anyhow!("There's no MCP server named \"{name}\"."))?;
        if !mcp_auth::can_sign_in(server) {
            return Err(anyhow!(
                "\"{name}\" doesn't take a sign-in{}.",
                if server.has_static_authorization() {
                    " Its Authorization header is used instead"
                } else {
                    ""
                }
            ));
        }
        let missing = mcp_servers::missing_environment(server);
        if !missing.is_empty() {
            return Err(anyhow!(
                "\"{name}\" names environment this machine doesn't set: {}.",
                missing.join(", ")
            ));
        }
        let url = Url::parse(mcp_auth::sign_in_url(server).unwrap_or_default())
            .map_err(|_| anyhow!("\"{name}\"'s address isn't a URL."))?;
        mcp_auth::require_https_or_loopback(&url)?;
        mcp_auth::may_contact(&url)?;
        let configured = mcp_auth::configured_client(server).cloned();
        let probe_headers = match &server.transport {
            McpTransport::Remote { headers, .. } => mcp_servers::expanded_headers_all(headers),
            _ => Vec::new(),
        };
        // A second Start replaces the attempt under way, and invalidating bumps the
        // generation so an answer still in flight can't land on the newer attempt.
        let generation = self.mcp_auth.invalidate_attempt(name);
        let (redirect_uri, inbox, abort) = mcp_auth::start_callback_listener()?;
        let http_client = self.http_client.clone();
        let callback_name = name.to_string();
        self.forward(inbox, move |request| {
            let name = callback_name.clone();
            Input::Run(Box::new(move |server| {
                server.mcp_sign_in_callback(&name, generation, request)
            }))
        });
        let server_name = name.to_string();
        self.spawn_then(
            async move {
                let challenge = match mcp_auth::probe(&http_client, &url, &probe_headers).await? {
                    Probe::NeedsSignIn(challenge) => challenge.unwrap_or_default(),
                    Probe::NotAsked => return Ok(StartOutcome::NotAsked),
                };
                let discovery = mcp_auth::discover(&http_client, &url, &challenge).await?;
                let registration = match mcp_auth::resolve_client_registration(
                    &http_client,
                    &discovery,
                    &redirect_uri,
                    configured.as_ref(),
                    client_secret,
                )
                .await?
                {
                    mcp_auth::ResolvedClient::Registration(registration) => registration,
                    mcp_auth::ResolvedClient::Needed => return Ok(StartOutcome::ClientNeeded),
                };
                let resource =
                    mcp_auth::canonical_server_uri(&discovery.resource_metadata.resource);
                let pkce = mcp_auth::generate_pkce_challenge()?;
                let state = mcp_auth::oauth_state()?;
                let authorization_url = mcp_auth::build_authorization_url(
                    &discovery.auth_server_metadata,
                    &registration.client_id,
                    &redirect_uri,
                    &discovery.scopes,
                    &resource,
                    &pkce,
                    &state,
                );
                Ok(StartOutcome::Started {
                    authorization_url: authorization_url.to_string(),
                    discovery,
                    registration,
                    pkce,
                    state,
                    resource,
                    redirect_uri,
                })
            },
            move |server, outcome| {
                if server.mcp_auth.generation(&server_name) != generation {
                    // The server changed under the attempt: no outcome of it holds,
                    // whether it started, failed or found nothing.
                    abort.abort();
                    server.respond(
                        client,
                        id,
                        Err(anyhow!("The server changed while the sign-in started.")),
                    );
                    return;
                }
                match outcome {
                    Ok(StartOutcome::Started {
                        authorization_url,
                        discovery,
                        registration,
                        pkce,
                        state,
                        resource,
                        redirect_uri,
                    }) => {
                        let deadline = Instant::now() + mcp_auth::PENDING_TTL;
                        server.mcp_auth.start_pending(
                            &server_name,
                            mcp_auth::Pending {
                                generation,
                                redirect_uri,
                                state,
                                pkce,
                                discovery,
                                registration,
                                resource,
                                abort,
                                deadline,
                            },
                        );
                        server.expire_sign_in_later(&server_name, generation, deadline);
                        server.refresh_sign_in_statuses();
                        server.respond(
                            client,
                            id,
                            Ok(Response::McpSignInStarted { authorization_url }),
                        );
                    }
                    Ok(StartOutcome::NotAsked) => {
                        abort.abort();
                        server.mcp_auth.probed_fine(&server_name);
                        server.refresh_sign_in_statuses();
                        server.respond(
                            client,
                            id,
                            Err(anyhow!("\"{server_name}\" didn't ask for a sign-in.")),
                        );
                    }
                    Ok(StartOutcome::ClientNeeded) => {
                        abort.abort();
                        server.mcp_auth.note(&server_name, Note::ClientNeeded);
                        server.refresh_sign_in_statuses();
                        server.respond(client, id, Ok(Response::Ok));
                    }
                    Err(error) => {
                        abort.abort();
                        server
                            .mcp_auth
                            .note(&server_name, Note::Error(format!("{error:#}")));
                        server.refresh_sign_in_statuses();
                        server.respond(client, id, Err(error));
                    }
                }
            },
        );
        Ok(())
    }

    /// A pasted redirect address: the same checks and exchange the listener's request
    /// gets, so either way in is the same sign-in.
    fn complete_sign_in(&mut self, client: ClientId, id: u64, name: &str, callback_url: &str) {
        let Some(pending) = self.mcp_auth.pending(name) else {
            self.respond(
                client,
                id,
                Err(anyhow!("There's no sign-in under way for \"{name}\".")),
            );
            return;
        };
        let generation = pending.generation;
        let redirect_uri = pending.redirect_uri.clone();
        match mcp_auth::OAuthCallback::parse_pasted(callback_url, &redirect_uri)
            .and_then(|callback| self.check_callback(name, callback))
        {
            Ok((pending, callback)) => {
                self.finish_sign_in(
                    name,
                    generation,
                    pending,
                    callback,
                    None,
                    Some((client, id)),
                );
            }
            Err(error) => {
                self.end_refused_sign_in(name, &error);
                self.respond(client, id, Err(error));
            }
        }
    }

    /// Ends the attempt under way for `name` when `error` is the authorization server's
    /// refusal of it, by its `state`; anything else a callback brought leaves it waiting.
    fn end_refused_sign_in(&mut self, name: &str, error: &anyhow::Error) {
        let Some(refusal) = error.downcast_ref::<mcp_auth::OAuthRefusal>() else {
            return;
        };
        let refused = self.mcp_auth.pending(name).is_some_and(|pending| {
            Instant::now() < pending.deadline
                && refusal.state.as_deref() == Some(pending.state.as_str())
        });
        if refused {
            self.mcp_auth.take_pending(name, None);
            self.mcp_auth.note(name, Note::Error(refusal.to_string()));
            self.refresh_sign_in_statuses();
        }
    }

    /// A request reached the loopback listener: a stray path or a callback that isn't
    /// this attempt's gets a failure page and the attempt goes on; a refusal of this one
    /// gets it too and ends the attempt; the right `state` consumes the attempt (one exchange per sign-in) and only a kept grant answers
    /// success.
    fn mcp_sign_in_callback(
        &mut self,
        name: &str,
        generation: u64,
        request: mcp_auth::CallbackRequest,
    ) {
        let reply = request.reply;
        let (path, query) = request
            .target
            .split_once('?')
            .map(|(path, query)| (path, Some(query)))
            .unwrap_or((request.target.as_str(), None));
        if path != "/callback" {
            answer_callback(reply, 404);
            return;
        }
        if self.mcp_auth.generation(name) != generation || self.mcp_auth.pending(name).is_none() {
            answer_callback(reply, 400);
            return;
        }
        let checked = query
            .ok_or_else(|| anyhow!("the callback has no query"))
            .and_then(mcp_auth::OAuthCallback::parse_query)
            .and_then(|callback| self.check_callback(name, callback));
        match checked {
            Ok((pending, callback)) => {
                self.finish_sign_in(name, generation, pending, callback, Some(reply), None);
            }
            Err(error) => {
                self.end_refused_sign_in(name, &error);
                answer_callback(reply, 400);
            }
        }
    }

    /// The checks the listener and the pasted address share: the attempt is still this
    /// one's, and the `state` it sent out is the one that came back. On success the
    /// attempt is taken out (a second callback can't exchange again).
    fn check_callback(
        &mut self,
        name: &str,
        callback: mcp_auth::OAuthCallback,
    ) -> Result<(mcp_auth::Pending, mcp_auth::OAuthCallback)> {
        let Some(pending) = self.mcp_auth.pending(name) else {
            return Err(anyhow!("There's no sign-in under way for \"{name}\"."));
        };
        if Instant::now() >= pending.deadline {
            let generation = pending.generation;
            self.mcp_auth.take_pending(name, Some(generation));
            self.mcp_auth.note(name, Note::Needs);
            return Err(anyhow!("The sign-in expired. Start it again."));
        }
        if callback.state != pending.state {
            return Err(anyhow!("The sign-in's state doesn't match."));
        }
        let generation = pending.generation;
        self.mcp_auth
            .take_pending(name, Some(generation))
            .map(|pending| (pending, callback))
            .ok_or_else(|| anyhow!("There's no sign-in under way for \"{name}\"."))
    }

    /// The exchange off the actor: `browser_reply` answers the listener's page (success
    /// only once the grant is kept), `requester` answers a pasted Complete.
    fn finish_sign_in(
        &mut self,
        name: &str,
        generation: u64,
        pending: mcp_auth::Pending,
        callback: mcp_auth::OAuthCallback,
        browser_reply: Option<oneshot::Sender<mcp_auth::CallbackAnswer>>,
        requester: Option<(ClientId, u64)>,
    ) {
        let http_client = self.http_client.clone();
        let data_dir = self.data_dir.clone();
        let name = name.to_string();
        self.spawn_then(
            async move {
                let tokens = mcp_auth::exchange_code(
                    &http_client,
                    &pending.discovery.auth_server_metadata,
                    &callback.code,
                    &pending.registration.client_id,
                    &pending.redirect_uri,
                    &pending.pkce.verifier,
                    &pending.resource,
                    pending.registration.client_secret.as_deref(),
                )
                .await?;
                Ok::<_, anyhow::Error>((pending, tokens))
            },
            move |server, result| {
                if server.mcp_auth.generation(&name) != generation {
                    // The server changed under the exchange: no outcome of it holds,
                    // tokens or error alike.
                    if let Some(reply) = browser_reply {
                        answer_callback(reply, 400);
                    }
                    if let Some((client, id)) = requester {
                        server.respond(
                            client,
                            id,
                            Err(anyhow!("The server changed while signing in.")),
                        );
                    }
                    return;
                }
                let outcome = result.and_then(|(pending, tokens)| {
                    let Some(url) = server
                        .mcp_servers
                        .iter()
                        .find(|server| server.name == name)
                        .and_then(|server| mcp_auth::sign_in_url(server).map(str::to_string))
                    else {
                        return Err(anyhow!("\"{name}\" is gone."));
                    };
                    // The granted scopes when the endpoint named them, else what was asked.
                    let scopes = if tokens.scopes.is_empty() {
                        pending.discovery.scopes
                    } else {
                        tokens.scopes.clone()
                    };
                    server
                        .mcp_auth
                        .keep_grant(
                            &data_dir,
                            Grant {
                                name: name.clone(),
                                url,
                                issuer: pending.discovery.auth_server_metadata.issuer.clone(),
                                token_endpoint: pending
                                    .discovery
                                    .auth_server_metadata
                                    .token_endpoint
                                    .clone(),
                                revocation_endpoint: pending
                                    .discovery
                                    .auth_server_metadata
                                    .revocation_endpoint
                                    .clone(),
                                resource: pending.resource,
                                scopes,
                                registration: pending.registration,
                                tokens,
                                signed_in_at: std::time::SystemTime::now(),
                                renewed_at: None,
                            },
                        )
                        .map_err(|error| anyhow!("keeping the sign-in: {error:#}"))
                });
                match outcome {
                    Ok(()) => {
                        if let Some(reply) = browser_reply {
                            answer_callback(reply, 200);
                        }
                        server.mcp_proxy.credential_changed(&name);
                        server.refresh_sign_in_statuses();
                        if let Some((client, id)) = requester {
                            server.respond(client, id, Ok(Response::Ok));
                        }
                    }
                    Err(error) => {
                        if let Some(reply) = browser_reply {
                            answer_callback(reply, 400);
                        }
                        server
                            .mcp_auth
                            .note(&name, Note::Error(format!("{error:#}")));
                        server.refresh_sign_in_statuses();
                        if let Some((client, id)) = requester {
                            server.respond(client, id, Err(error));
                        }
                    }
                }
            },
        );
    }

    /// Log Out: the grant comes off the machine at once; the issuer's RFC 7009 endpoint,
    /// when it has one, is told off the actor and whatever it answers stands.
    fn log_out_sign_in(&mut self, client: ClientId, id: u64, name: &str) {
        let data_dir = self.data_dir.clone();
        self.mcp_auth.invalidate_attempt(name);
        match self.mcp_auth.take_grant(&data_dir, name) {
            Ok(Some(grant)) => {
                self.mcp_auth.note(name, Note::Needs);
                self.mcp_proxy.credential_changed(name);
                self.refresh_sign_in_statuses();
                if let Some(endpoint) = grant.revocation_endpoint.clone() {
                    let http_client = self.http_client.clone();
                    let (token, hint) = match grant.tokens.refresh_token.clone() {
                        Some(token) => (token, "refresh_token"),
                        None => (grant.tokens.access_token.clone(), "access_token"),
                    };
                    let client_id = grant.registration.client_id.clone();
                    let client_secret = grant.registration.client_secret;
                    self.spawn_then(
                        async move {
                            mcp_auth::revoke_token(
                                &http_client,
                                &endpoint,
                                &token,
                                hint,
                                &client_id,
                                client_secret.as_deref(),
                            )
                            .await
                        },
                        |_server, result| {
                            if let Err(error) = result {
                                log::info!("revoking an MCP sign-in failed: {error:#}");
                            }
                        },
                    );
                }
                self.respond(client, id, Ok(Response::Ok));
            }
            Ok(None) => self.respond(
                client,
                id,
                Err(anyhow!("There's no sign-in to \"{name}\" to end.")),
            ),
            Err(error) => self.respond(client, id, Err(error)),
        }
    }

    /// After `PENDING_TTL` an attempt that never completed is over.
    fn expire_sign_in_later(&mut self, name: &str, generation: u64, deadline: Instant) {
        let name = name.to_string();
        self.spawn_then(
            async move {
                tokio::time::sleep_until(tokio::time::Instant::from_std(deadline)).await;
            },
            move |server, ()| {
                let still_pending = server.mcp_auth.pending(&name).is_some_and(|pending| {
                    pending.generation == generation && pending.deadline == deadline
                });
                if still_pending {
                    server.mcp_auth.take_pending(&name, Some(generation));
                    server.mcp_auth.note(&name, Note::Needs);
                    server.refresh_sign_in_statuses();
                }
            },
        );
    }

    /// The sign-in statuses on `self.mcp_servers`, republished through `send_changes`.
    /// A server crossing into `SignedIn` resolves its waits and cards (`mcp_cards`);
    /// a refresh that changes nothing notifies nothing.
    pub(super) fn refresh_sign_in_statuses(&mut self) {
        let mut signed_in = Vec::new();
        for index in 0..self.mcp_servers.len() {
            let status = self.mcp_auth.status_for(&self.mcp_servers[index]);
            let was_signed_in = self.mcp_servers[index]
                .sign_in
                .as_ref()
                .is_some_and(|status| status.state == McpSignInState::SignedIn);
            if status
                .as_ref()
                .is_some_and(|status| status.state == McpSignInState::SignedIn)
                && !was_signed_in
            {
                signed_in.push(self.mcp_servers[index].name.clone());
            }
            self.mcp_servers[index].sign_in = status;
            self.mcp_servers[index].missing_environment =
                mcp_servers::missing_environment(&self.mcp_servers[index]);
        }
        for name in signed_in {
            self.mcp_signed_in(&name);
        }
    }

    /// Probe the servers whose sign-in state the machine doesn't know yet — saved ones
    /// (`mcp_servers_changed` calls this for the saved server) and, on session start, all
    /// of them (`agent_threads` calls it once per session). Nothing is probed twice for
    /// the same configuration, and under cfg(test) [`mcp_auth::may_contact`] keeps every
    /// probe on loopback.
    pub(super) fn probe_sign_ins(&mut self) {
        for server in self.mcp_servers.clone() {
            self.probe_sign_in_server(&server);
        }
    }

    fn probe_sign_in_server(&mut self, server: &McpServer) {
        let Some(url) = mcp_auth::sign_in_url(server) else {
            return;
        };
        // A server whose `${NAME}`s this machine can't fill isn't probed — its
        // headers would go upstream with the references still written literally.
        if !mcp_auth::can_sign_in(server)
            || !mcp_servers::missing_environment(server).is_empty()
            || self.mcp_auth.has_state(&server.name, url)
        {
            return;
        }
        let Some(url) = Url::parse(url).log_err() else {
            return;
        };
        let generation = self.mcp_auth.generation(&server.name);
        let name = server.name.clone();
        let headers = match &server.transport {
            McpTransport::Remote { headers, .. } => mcp_servers::expanded_headers_all(headers),
            _ => Vec::new(),
        };
        let http_client = self.http_client.clone();
        self.spawn_then(
            async move { mcp_auth::probe(&http_client, &url, &headers).await },
            move |server, result| {
                if server.mcp_auth.generation(&name) != generation {
                    // A config change made the probe's answer mean nothing.
                    return;
                }
                match result {
                    Ok(Probe::NeedsSignIn(_)) => server.mcp_auth.note(&name, Note::Needs),
                    Ok(Probe::NotAsked) => server.mcp_auth.probed_fine(&name),
                    Err(error) => log::debug!("probing \"{name}\" for a sign-in: {error:#}"),
                }
                server.refresh_sign_in_statuses();
            },
        );
    }

    /// What `mcp_server_request` calls after a save: the replaced name's sign-in is gone,
    /// the saved server's stale attempts and grants drop, statuses are republished, and
    /// it is probed.
    pub(super) fn mcp_servers_changed(&mut self, replaced: Option<&str>, saved: Option<String>) {
        let data_dir = self.data_dir.clone();
        if let Some(replaced) = replaced
            && Some(replaced) != saved.as_deref()
        {
            self.mcp_auth.server_changed(&data_dir, replaced, None);
            self.mcp_proxy.server_removed(replaced);
            self.mcp_sign_in_server_gone(replaced, None);
        }
        if let Some(saved) = saved {
            let server = self
                .mcp_servers
                .iter()
                .find(|server| server.name == saved)
                .cloned();
            self.mcp_auth
                .server_changed(&data_dir, &saved, server.as_ref());
            // A session's route for the server only survives while it still names the
            // address, headers and authorization it was registered for.
            let (url, headers, authorization) = server
                .as_ref()
                .map(|server| match &server.transport {
                    McpTransport::Remote { url, headers, .. } => {
                        let (headers, authorization) = mcp_servers::expanded_headers(headers);
                        (Some(url.clone()), headers, authorization)
                    }
                    _ => (None, Vec::new(), None),
                })
                .unwrap_or_default();
            self.mcp_proxy.server_changed(
                &saved,
                url.as_deref(),
                &headers,
                authorization.as_deref(),
            );
            let reaches = server.clone();
            self.mcp_proxy.server_unavailable(&saved, |account| {
                reaches
                    .as_ref()
                    .is_some_and(|server| server.reaches(account))
            });
            // A wait or card only holds while the sign-in it names is still this
            // server's — a save that kept the address keeps them, one that gave the
            // server a static Authorization leaves nothing to wait on.
            let keep_url = server
                .as_ref()
                .filter(|server| mcp_auth::can_sign_in(server))
                .and_then(mcp_auth::sign_in_url);
            self.mcp_sign_in_server_gone(&saved, keep_url);
            self.refresh_sign_in_statuses();
            if let Some(server) = server {
                self.probe_sign_in_server(&server);
            }
        } else {
            self.refresh_sign_in_statuses();
        }
    }

    /// An enable or kept-off change (a `Save` goes through `mcp_servers_changed`
    /// instead): sessions the live server no longer reaches lose the route and its
    /// open streams now, not on their next request.
    pub(super) fn mcp_server_toggled(&mut self, name: &str) {
        let server = self
            .mcp_servers
            .iter()
            .find(|server| server.name == name)
            .cloned();
        self.mcp_proxy.server_unavailable(name, |account| {
            server
                .as_ref()
                .is_some_and(|server| server.reaches(account))
        });
        // A disabled server can't be signed into — its waits end; its cards stay.
        let keep_url = server
            .as_ref()
            .filter(|server| server.enabled)
            .and_then(mcp_auth::sign_in_url);
        self.mcp_sign_in_release_waits(name, keep_url);
    }

    /// After a delete: the grant and any attempt under the name are gone.
    pub(super) fn mcp_server_removed(&mut self, name: &str) {
        let data_dir = self.data_dir.clone();
        self.mcp_auth.server_changed(&data_dir, name, None);
        self.mcp_proxy.server_removed(name);
        self.mcp_sign_in_server_gone(name, None);
        self.refresh_sign_in_statuses();
    }

    /// The relay's terminal-auth-failure hook (`mcp_proxy::serve`): a request on the
    /// session's route found the sign-in dead — its open streams end and the row marks
    /// the sign-in `Needs` or `Expired`. `rejected` is the token the failed hop carried:
    /// when it's the grant's own the grant is dead server-side and goes (a newer grant
    /// under the name is left alone). The thread notice a later round adds hangs off
    /// the same place.
    pub(crate) fn mcp_sign_in_ended(
        &mut self,
        thread_id: ThreadId,
        name: &str,
        rejected: Option<&str>,
    ) {
        self.mcp_proxy.end_streams(thread_id, name);
        let Some(mcp_server) = self
            .mcp_servers
            .iter()
            .find(|server| server.name == name)
            .cloned()
        else {
            return;
        };
        let Some(url) = mcp_auth::sign_in_url(&mcp_server).map(str::to_string) else {
            return;
        };
        self.mcp_auth
            .sign_in_ended(&self.data_dir, name, &url, rejected)
            .log_err();
        // The mid-thread card (topic 4): the thread's own, once per turn (an
        // earlier turn's, still unanswered, moves down to this one) — and only
        // while a turn runs: a session's handshake asking has none, and a notice
        // holds no call (`requested_by: None`, never `waiting`). A 401 on a token a
        // newer grant has already replaced shows none either — the sign-in it
        // mourns never ended.
        let still_signed_in = self
            .mcp_auth
            .status_for(&mcp_server)
            .is_some_and(|status| status.state == McpSignInState::SignedIn);
        if !still_signed_in
            && let Some(thread) = self.threads.get_mut(&thread_id)
            && let Some(turn_started_at) = thread.turn_started_at()
            && thread.show_mcp_sign_in_notice(
                name,
                display_url(&url),
                url_fingerprint(&url),
                turn_started_at,
            )
        {
            self.thread_changed(ConnectionId::Thread(thread_id));
        }
        self.refresh_sign_in_statuses();
        self.send_changes();
    }
}

/// What a Start's background work came to.
enum StartOutcome {
    Started {
        authorization_url: String,
        discovery: mcp_auth::OAuthDiscovery,
        registration: mcp_auth::OAuthClientRegistration,
        pkce: mcp_auth::PkceChallenge,
        state: String,
        resource: String,
        redirect_uri: String,
    },
    NotAsked,
    ClientNeeded,
}

/// Writes the attempt's answer to the browser: `200` for a kept grant, anything else the
/// failure page (the design's "only show success on success").
fn answer_callback(reply: oneshot::Sender<mcp_auth::CallbackAnswer>, status: u16) {
    let page = if status == 200 {
        mcp_auth::success_page()
    } else {
        mcp_auth::failure_page()
    };
    if reply
        .send(mcp_auth::CallbackAnswer { status, page })
        .is_err()
    {
        log::debug!("a sign-in callback's browser went away unanswered");
    }
}
