//! An MCP sign-in shared across the user's machines (design/mcp-auth topics 10-12).
//!
//! On the **owner**, where the browser step ran: [`McpSyncRequest::Export`] mints a
//! target's copy (the access token and how it pulls the next one — never the refresh
//! token, a client secret or an endpoint), renewing first when the copy the target
//! named as refused is still the grant here; the pull over the network listener is the
//! same answer ([`Self::answer_synced_mcp_sign_in`]), honored only for the target its
//! token names, on the exact server and address. The owner alone renews.
//!
//! On a **target**: [`McpSyncRequest::Store`] keeps the copy — it acts as the grant
//! here, but can never be refreshed, revoked or exported itself — and a copy that
//! needs a fresh token asks the owner by pull ([`pull`]), or is marked
//! `renewal_requested` for the app to push.

mod pull;

pub(in crate::server) use pull::McpPullFlight;

use std::collections::BTreeMap;
use std::time::{Duration, SystemTime};

use agentz_protocol::Response;
use agentz_protocol::mcp_sync::{McpCopy, McpSyncRequest};
use anyhow::{Context as _, Result, anyhow};
use futures::channel::oneshot;
use url::Url;

use super::{ClientId, Server};
use crate::mcp_auth::{self, Grant, GrantSource, OAuthClientRegistration, RegistrationVia};
use crate::mcp_proxy::Access;

/// The owner's refresh runs ahead for an export or pull when the token ends within
/// this: a copy shouldn't arrive already due.
const OWNER_RENEW_WITHIN: Duration = Duration::from_secs(10 * 60);

impl Server {
    /// [`Request::McpSync`](agentz_protocol::Request::McpSync).
    pub(super) fn mcp_sync_request(&mut self, client: ClientId, id: u64, request: McpSyncRequest) {
        match request {
            McpSyncRequest::Export {
                server,
                url,
                target_id,
                target_name,
                rejected_revision,
            } => self.mcp_sync_export(
                client,
                id,
                server,
                url,
                target_id,
                target_name,
                rejected_revision,
            ),
            McpSyncRequest::Store(copy) => {
                let result = self.store_mcp_copy(*copy).map(|_| Response::Ok);
                self.respond(client, id, result);
            }
            McpSyncRequest::SourceStopped {
                server,
                url,
                machine_id,
            } => {
                self.mcp_source_stopped(&server, &url, &machine_id);
                self.respond(client, id, Ok(Response::Ok));
            }
            McpSyncRequest::RemoveTarget {
                server,
                url,
                target_id,
            } => {
                let result = self
                    .mcp_auth
                    .remove_pull_target(&self.data_dir, &server, &url, &target_id)
                    .map(|_| Response::Ok);
                self.refresh_sign_in_statuses();
                self.send_changes();
                self.respond(client, id, result);
            }
        }
    }

    /// The copy for `target_id` (`Export`): the grant must be this machine's own — a
    /// copy is never shared on — and the server must still take a sign-in at the
    /// address the copy is for. The target's pull token is registered first so a
    /// granted copy can always ask again. When `rejected_revision` still is the
    /// grant's revision, the copy's token died upstream — the owner renews first; an
    /// older revision asks only for the usual within-ten-minutes renewal.
    fn mcp_sync_export(
        &mut self,
        client: ClientId,
        id: u64,
        name: String,
        url: String,
        target_id: String,
        target_name: String,
        rejected_revision: Option<SystemTime>,
    ) {
        let name = name.as_str();
        let url = url.as_str();
        let prepared = (|| -> Result<(String, String, String, String, Option<String>)> {
            anyhow::ensure!(
                target_id != self.machine.id,
                "A sign-in doesn't sync to the machine it's on."
            );
            let server = self
                .mcp_servers
                .iter()
                .find(|server| server.name == name && mcp_auth::sign_in_url(server) == Some(url))
                .with_context(|| format!("There's no MCP server \"{name}\" at that address."))?;
            anyhow::ensure!(
                mcp_auth::can_sign_in(server),
                "\"{name}\" doesn't take a sign-in."
            );
            let grant = self
                .mcp_auth
                .grant(name, url)
                .with_context(|| format!("\"{name}\" isn't signed in here."))?;
            anyhow::ensure!(
                grant.source.is_none(),
                "\"{name}\"'s sign-in comes from another machine; sync it from there."
            );
            let rejected = (rejected_revision == Some(mcp_auth::revision(grant)))
                .then(|| grant.tokens.access_token.clone());
            let token = self.mcp_auth.ensure_pull_target(
                &self.data_dir,
                name,
                url,
                &target_id,
                &target_name,
            )?;
            Ok((
                name.to_string(),
                url.to_string(),
                target_id,
                token,
                rejected,
            ))
        })();
        let (name, url, target_id, token, rejected) = match prepared {
            Ok(prepared) => prepared,
            Err(error) => {
                self.respond(client, id, Err(error));
                return;
            }
        };
        // A push doesn't renew a token that's still good — only a refused one does
        // (`rejected`), or one that already expired (`Duration::ZERO`).
        let (access, answered) = oneshot::channel();
        self.mcp_access(name.clone(), url.clone(), Duration::ZERO, rejected, access);
        self.spawn_then(async move { answered.await }, move |server, access| {
            let answer = server.mcp_copy_for(&name, &url, &target_id, &token, access);
            server.refresh_sign_in_statuses();
            server.send_changes();
            server.respond(
                client,
                id,
                answer.map(|copy| Response::McpCopy(Box::new(copy))),
            );
        });
    }

    /// The copy for a granted `Access` — shared by `Export` and the network pull,
    /// both of which hand the target the same `pull` its token names so the next
    /// copy is pulled the same way. `Access` other than a token ends it: `Gone`
    /// already ended the grant on the actor.
    fn mcp_copy_for(
        &mut self,
        name: &str,
        url: &str,
        target_id: &str,
        pull_token: &str,
        access: Result<Access, oneshot::Canceled>,
    ) -> Result<McpCopy> {
        let access = match access {
            Ok(Access::Token(token)) => token,
            Ok(Access::Gone) => {
                return Err(anyhow!("\"{name}\"'s sign-in just ended."));
            }
            Ok(Access::Anonymous) => {
                return Err(anyhow!("\"{name}\" isn't signed in here."));
            }
            Ok(Access::Later) => {
                return Err(anyhow!(
                    "renewing \"{name}\"'s sign-in didn't work this time."
                ));
            }
            Err(_) => return Err(anyhow!("the request went away")),
        };
        // The grant the copy is for must still stand, owned and bound to the target —
        // a logout or a RemoveTarget since the renewal started ends it here.
        let grant = self
            .mcp_auth
            .grant(name, url)
            .filter(|grant| {
                grant.source.is_none()
                    && grant.targets.get(target_id).is_some_and(|target| {
                        crate::network::constant_time_eq(&target.token, pull_token)
                    })
            })
            .context("the sign-in ended or no longer syncs there")?;
        Ok(McpCopy {
            server: name.to_string(),
            url: url.to_string(),
            machine_id: self.machine.id.clone(),
            machine_name: self.machine.hostname.clone(),
            target_id: target_id.to_string(),
            signed_in_at: grant.signed_in_at,
            renewed_at: grant.renewed_at,
            expires_at: grant.tokens.expires_at,
            scopes: grant.scopes.clone(),
            issuer: grant.issuer.to_string(),
            registration: format!("{:?}", grant.registration.via),
            access_token: access,
            pull: self.network.fingerprint().map(|fingerprint| {
                agentz_protocol::account_sync::PullAccess {
                    token: pull_token.to_string(),
                    fingerprint,
                    addresses: self.network.pull_addresses(),
                }
            }),
        })
    }

    /// Keeps a copy the app pushed (`Store`). The copy must be for this machine, from
    /// another; the server must still take a sign-in at the address it was made on;
    /// nothing here may stand in its way — this machine's own sign-in or attempt —
    /// and it must be newer than the copy it replaces.
    pub(super) fn store_mcp_copy(&mut self, copy: McpCopy) -> Result<()> {
        anyhow::ensure!(
            copy.target_id == self.machine.id,
            "The copy isn't for this machine."
        );
        anyhow::ensure!(
            copy.machine_id != self.machine.id,
            "This machine's own sign-in isn't a copy."
        );
        let server = self
            .mcp_servers
            .iter()
            .find(|server| server.name == copy.server)
            .with_context(|| format!("There's no MCP server \"{}\" here.", copy.server))?;
        anyhow::ensure!(
            mcp_auth::can_sign_in(server)
                && mcp_auth::sign_in_url(server) == Some(copy.url.as_str()),
            "\"{}\"'s sign-in doesn't apply to its address.",
            copy.server
        );
        // A renewal of the same owner's copy is *not* a new credential: the hop whose
        // refused token started the pull is mid-flight, and ending its stream would
        // tear down the very request that asked.
        let mut same_owner_copy = false;
        anyhow::ensure!(
            self.mcp_auth.pending(&copy.server).is_none(),
            "\"{}\" is being signed in here — the copy would overwrite the attempt.",
            copy.server
        );
        if let Some(held) = self.mcp_auth.grant(&copy.server, &copy.url) {
            let Some(held_source) = &held.source else {
                return Err(anyhow!(
                    "\"{}\" is signed in on this machine itself.",
                    copy.server
                ));
            };
            anyhow::ensure!(
                held_source.machine_id == copy.machine_id,
                "\"{}\"'s copy comes from another machine already.",
                copy.server
            );
            anyhow::ensure!(
                copy.revision() > mcp_auth::revision(held),
                "\"{}\"'s copy is already as new.",
                copy.server
            );
            same_owner_copy = true;
        }
        let grant = Grant {
            name: copy.server.clone(),
            url: copy.url.clone(),
            issuer: Url::parse(&copy.issuer).context("the copy's issuer isn't a URL")?,
            // A copy never refreshes: nothing it keeps is a usable endpoint.
            token_endpoint: Url::parse("urn:agentz-mcp-copy").context("a fixed URN parses")?,
            revocation_endpoint: None,
            resource: copy.url.clone(),
            scopes: copy.scopes.clone(),
            registration: OAuthClientRegistration {
                client_id: String::new(),
                client_secret: None,
                via: match copy.registration.as_str() {
                    "dcr" => RegistrationVia::Dcr,
                    "configured" => RegistrationVia::Configured,
                    _ => RegistrationVia::ClientMetadata,
                },
            },
            tokens: mcp_auth::OAuthTokens {
                access_token: copy.access_token,
                refresh_token: None,
                expires_at: copy.expires_at,
                scopes: copy.scopes.clone(),
            },
            signed_in_at: copy.signed_in_at,
            renewed_at: copy.renewed_at,
            source: Some(GrantSource {
                machine_id: copy.machine_id,
                machine_name: copy.machine_name,
                pull: copy.pull,
            }),
            targets: BTreeMap::new(),
        };
        let name = grant.name.clone();
        let url = grant.url.clone();
        self.mcp_auth.keep_grant(&self.data_dir, grant)?;
        self.mcp_copy_landed(&name, &url, same_owner_copy);
        Ok(())
    }

    /// A fresh copy is in: every hop waiting for it gets its token, and the row
    /// settles the sign-in. `same_owner_copy` — a renewal of the copy already held —
    /// leaves the streams alone: the hop that asked is mid-flight on the old
    /// credential, and tearing it down would kill the request that started the pull.
    pub(super) fn mcp_copy_landed(&mut self, name: &str, url: &str, same_owner_copy: bool) {
        if !same_owner_copy {
            self.mcp_proxy.credential_changed(name);
        }
        let waiters = self
            .mcp_pulls
            .remove(name)
            .map(|flight| flight.waiters)
            .unwrap_or_default();
        for reply in waiters {
            if reply
                .send(self.copy_access_answer(name, url, None))
                .is_err()
            {
                log::debug!("an mcp access answer went nowhere");
            }
        }
        self.refresh_sign_in_statuses();
        self.send_changes();
    }

    /// What a hop gets after a copy's pull or store: the token that now stands.
    fn copy_access_answer(&self, name: &str, url: &str, rejected: Option<&str>) -> Access {
        let Some(grant) = self.mcp_auth.grant(name, url) else {
            return Access::Anonymous;
        };
        let still_dead = rejected.is_some_and(|rejected| rejected == grant.tokens.access_token);
        if still_dead {
            return Access::Later;
        }
        match grant.tokens.expires_at {
            Some(expires_at) if expires_at <= SystemTime::now() => Access::Later,
            _ => Access::Token(grant.tokens.access_token.clone()),
        }
    }

    /// The owner stopped sharing `name`'s sign-in (`SourceStopped`, or a pull's
    /// `SyncStopped`): its copy goes — only ever a copy from that machine — and the
    /// row asks for a sign-in of this machine's own again.
    pub(super) fn mcp_source_stopped(&mut self, name: &str, url: &str, machine_id: &str) {
        match self
            .mcp_auth
            .drop_copy(&self.data_dir, name, url, machine_id)
        {
            Ok(true) => {
                self.mcp_auth.note(name, mcp_auth::Note::Needs);
                self.mcp_proxy.credential_changed(name);
                let waiters = self
                    .mcp_pulls
                    .remove(name)
                    .map(|flight| flight.waiters)
                    .unwrap_or_default();
                for reply in waiters {
                    if reply.send(Access::Gone).is_err() {
                        log::debug!("an mcp access answer went nowhere");
                    }
                }
            }
            Ok(false) => {}
            Err(error) => log::error!("dropping \"{name}\"'s copy: {error:#}"),
        }
        self.refresh_sign_in_statuses();
        self.send_changes();
    }

    /// A target's pull over the network listener: the token names which target asks —
    /// and only that target — on the exact server and address; anything else is told
    /// it no longer syncs. Renewed first like an export (the refused revision forcing
    /// it only while it still is the grant's).
    pub(crate) fn answer_synced_mcp_sign_in(
        &mut self,
        token: String,
        server: String,
        url: String,
        rejected_revision: Option<SystemTime>,
        answer: oneshot::Sender<agentz_protocol::network::NetworkWelcome>,
    ) {
        use agentz_protocol::network::NetworkWelcome;
        let Some((name, url, target_id)) = self
            .mcp_auth
            .pull_target(&token)
            .filter(|(name, found_url, _)| name == &server && found_url == &url)
        else {
            answer.send(NetworkWelcome::SyncStopped).ok();
            return;
        };
        let rejected = self
            .mcp_auth
            .grant(&name, &url)
            .filter(|grant| rejected_revision == Some(mcp_auth::revision(grant)))
            .map(|grant| grant.tokens.access_token.clone());
        let (access, answered) = oneshot::channel();
        self.mcp_access(
            name.clone(),
            url.clone(),
            OWNER_RENEW_WITHIN,
            rejected,
            access,
        );
        self.spawn_then(async move { answered.await }, move |server, access| {
            let welcome = match server.mcp_copy_for(&name, &url, &target_id, &token, access) {
                Ok(copy) => NetworkWelcome::McpSignIn(Box::new(copy)),
                Err(error) => {
                    // The grant's end stops the sync; a renewal hiccup only refuses.
                    if server.mcp_auth.grant(&name, &url).is_none() {
                        NetworkWelcome::SyncStopped
                    } else {
                        NetworkWelcome::Refused(format!("{error:#}"))
                    }
                }
            };
            server.send_changes();
            answer.send(welcome).ok();
        });
    }

    /// The machine `name`'s grant is a copy of, when it is one — Log Out on a copy is
    /// refused: the sign-in lives there; end it there or stop sharing it from here.
    pub(super) fn mcp_copy_owner_name(&self, name: &str) -> Option<String> {
        let url = self
            .mcp_servers
            .iter()
            .find(|server| server.name == name)
            .and_then(mcp_auth::sign_in_url)?;
        self.mcp_auth
            .grant(name, url)
            .and_then(|grant| grant.source.as_ref())
            .map(|source| source.machine_name.clone())
    }
}
