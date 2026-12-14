//! The machine's OAuth sign-ins to MCP servers (design/mcp-auth): the OAuth port lives
//! in [`discovery`], [`registration`], [`flow`] and [`tokens`]; [`SignIns`] keeps the grants
//! in `mcp-sign-ins.json` (owner-only, written atomically like the other stores) and the
//! attempts under way, and answers each server's public [`McpSignInStatus`]. Tokens never
//! leave this module: no status, transcript or Shared carries one.

mod discovery;
mod flow;
mod registration;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_http;
mod tokens;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Instant, SystemTime};

use agentz_protocol::account_sync::PullAccess;
use agentz_protocol::mcp_servers::{McpServer, McpTransport, OAuthClient};
use agentz_protocol::mcp_sign_in::{McpSignInState, McpSignInStatus};
use anyhow::{Context as _, Result, anyhow, bail};
use collections::HashMap;
use futures::AsyncReadExt as _;
use http_client::{AsyncBody, HttpClient, HttpRequestExt as _, RedirectPolicy, Request};
use url::Url;
use util::ResultExt as _;

pub(crate) use discovery::{
    OAuthDiscovery, WwwAuthenticate, canonical_server_uri, discover, parse_www_authenticate,
    require_https_or_loopback,
};
pub(crate) use flow::{
    CallbackAnswer, CallbackRequest, OAuthCallback, PENDING_TTL, PkceChallenge,
    build_authorization_url, failure_page, generate_pkce_challenge, oauth_state,
    start_callback_listener, success_page,
};
pub(crate) use registration::RegistrationVia;
pub(crate) use registration::{
    OAuthClientRegistration, ResolvedClient, resolve_client_registration,
};
pub(crate) use tokens::{
    OAuthTokenError, OAuthTokens, exchange_code, refresh_tokens, revoke_token,
};

use crate::agent_settings::{read_json, write_json};

fn path(data_dir: &Path) -> PathBuf {
    data_dir.join("mcp-sign-ins.json")
}

/// A finished sign-in, kept on disk. Keyed by the server's name *and* URL: the grant is
/// for the address it was made on, so a changed URL (even its query) signs out.
#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub(crate) struct Grant {
    pub name: String,
    pub url: String,
    /// The authorization server the metadata named, for the status's "signed in with".
    pub issuer: Url,
    /// The endpoints the verified issuer's metadata named when the grant was made. Refresh
    /// uses only these, so a tampered store can't send the refresh token elsewhere.
    pub token_endpoint: Url,
    #[serde(default)]
    pub revocation_endpoint: Option<Url>,
    /// RFC 8707's `resource`, for refresh.
    pub resource: String,
    #[serde(default)]
    pub scopes: Vec<String>,
    pub registration: OAuthClientRegistration,
    pub tokens: OAuthTokens,
    pub signed_in_at: SystemTime,
    #[serde(default)]
    pub renewed_at: Option<SystemTime>,
    /// On a copy: the machine whose sign-in this is, and how to ask it for the next
    /// access token. `None` on the owner's grant — it alone holds the refresh token
    /// and renews.
    #[serde(default)]
    pub source: Option<GrantSource>,
    /// On an owner's grant: each target machine's pull token and name, by its machine
    /// id — a `SyncPull::McpSignIn` pull is honored only for the target its token
    /// names. Never on a copy: a copy shares nothing further.
    #[serde(default)]
    pub targets: BTreeMap<String, PullTarget>,
}

/// A copy's owner and how to reach it again (`Grant::source`, design/mcp-auth topic 10).
#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub(crate) struct GrantSource {
    /// `MachineInfo::id` of the owner's server.
    pub machine_id: String,
    /// Its host name ("Signed in through …").
    pub machine_name: String,
    /// How this machine pulls the next copy; `None` while the owner listens nowhere
    /// the app knows of — the row asks for a push instead.
    pub pull: Option<PullAccess>,
}

impl std::fmt::Debug for GrantSource {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("GrantSource")
            .field("machine_id", &self.machine_id)
            .field("machine_name", &self.machine_name)
            .field(
                "pull",
                &self
                    .pull
                    .as_ref()
                    .map(|pull| (pull.fingerprint.as_str(), pull.addresses.len())),
            )
            .finish()
    }
}

/// A target the owner mints copies for (`Grant::targets`).
#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub(crate) struct PullTarget {
    /// What the app called the target ("used by …").
    pub name: String,
    /// The token its server presents on a pull — the copy it answers is for this
    /// machine only.
    pub token: String,
}

impl std::fmt::Debug for PullTarget {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PullTarget")
            .field("name", &self.name)
            .field("token", &"[redacted]")
            .finish()
    }
}

/// A copy's revision, and its owner's: its last renewal, or its sign-in. Pushes and
/// pulls ask for newer than this.
pub(crate) fn revision(grant: &Grant) -> SystemTime {
    grant.renewed_at.unwrap_or(grant.signed_in_at)
}

impl std::fmt::Debug for Grant {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Grant")
            .field("name", &self.name)
            .field("url", &self.url)
            .field("issuer", &self.issuer)
            .field("token_endpoint", &self.token_endpoint)
            .field("resource", &self.resource)
            .field("scopes", &self.scopes)
            .field("registration", &self.registration)
            .field("tokens", &self.tokens)
            .field("signed_in_at", &self.signed_in_at)
            .field("renewed_at", &self.renewed_at)
            .field("source", &self.source)
            .field("targets", &self.targets)
            .finish_non_exhaustive()
    }
}

/// A sign-in under way: the listener is bound, the authorization URL is out, the browser
/// may bring the redirect back or the user may paste it. In memory only.
pub(crate) struct Pending {
    /// The server config generation the attempt was made for: a changed server makes it
    /// stale, so a late result can't replace newer state.
    pub generation: u64,
    pub redirect_uri: String,
    pub state: String,
    pub pkce: PkceChallenge,
    pub discovery: OAuthDiscovery,
    pub registration: OAuthClientRegistration,
    /// RFC 8707's `resource` the authorization URL and exchange used.
    pub resource: String,
    /// Stops the loopback listener.
    pub abort: tokio::task::AbortHandle,
    /// The attempt is over once this passes ([`PENDING_TTL`] from its start).
    pub deadline: Instant,
}

impl std::fmt::Debug for Pending {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Pending")
            .field("generation", &self.generation)
            .field("redirect_uri", &self.redirect_uri)
            .field("state", &"[redacted]")
            .field("pkce", &self.pkce)
            .field("deadline", &self.deadline)
            .finish_non_exhaustive()
    }
}

/// What the machine learned about a server's sign-in that isn't a grant or an attempt.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Note {
    /// Its probe answered 401: it asks for a sign-in.
    Needs,
    /// Discovery found no way to register and none was configured (the Client ID fields
    /// the form then shows).
    ClientNeeded,
    /// The grant died on the server side (a rejected refresh or access token with no
    /// refresh token to renew it): the sign-in has to be done again.
    Expired,
    /// The last attempt or probe failed.
    Error(String),
}

/// The machine's MCP sign-ins: kept grants, attempts under way, and what probes learned.
pub(crate) struct SignIns {
    grants: Vec<Grant>,
    /// By server name; one attempt per server, a new Start replacing the old.
    pending: HashMap<String, Pending>,
    notes: HashMap<String, Note>,
    /// Probed and not asked to sign in, so it isn't probed again every session.
    probed_fine: HashMap<String, ()>,
    /// Per server name, bumped on every config change so a late result can't apply to a
    /// newer configuration.
    generations: HashMap<String, u64>,
    /// Copies whose renewal wanted a push the app should make (no pull, or one that
    /// keeps failing): names the row's `renewal_requested`.
    copy_rejections: collections::HashSet<String>,
}

impl Default for SignIns {
    fn default() -> Self {
        Self {
            grants: Vec::new(),
            pending: HashMap::default(),
            notes: HashMap::default(),
            probed_fine: HashMap::default(),
            generations: HashMap::default(),
            copy_rejections: collections::HashSet::default(),
        }
    }
}

impl std::fmt::Debug for SignIns {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SignIns")
            .field("grants", &self.grants)
            .field("pending", &self.pending)
            .field("notes", &self.notes)
            .finish()
    }
}

impl SignIns {
    /// The kept grants from `mcp-sign-ins.json`, pruned to servers still configured for a
    /// sign-in (a grant for a renamed, deleted or re-addressed server is stale).
    pub(crate) fn load(data_dir: &Path, servers: &[McpServer]) -> Result<Self> {
        let grants: Vec<Grant> = read_json(&path(data_dir))?.unwrap_or_default();
        let mut sign_ins = SignIns {
            grants,
            ..SignIns::default()
        };
        sign_ins.grants.retain(|grant| {
            servers.iter().any(|server| {
                matches!(&server.transport, McpTransport::Remote { url, .. } if url == &grant.url)
                    && server.name == grant.name
                    && !server.has_static_authorization()
            })
        });
        Ok(sign_ins)
    }

    /// The server's public sign-in status (what goes in `McpServer.sign_in`), or `None`
    /// when it isn't one a sign-in applies to.
    pub(crate) fn status_for(&self, server: &McpServer) -> Option<McpSignInStatus> {
        if server.has_static_authorization() {
            return None;
        }
        let url = sign_in_url(server)?;
        if self.pending.contains_key(&server.name) {
            return Some(McpSignInStatus::new(McpSignInState::Authenticating));
        }
        if let Some(grant) = self.grant(&server.name, url) {
            let expired = grant
                .tokens
                .expires_at
                .is_some_and(|expires_at| expires_at <= SystemTime::now())
                && grant.tokens.refresh_token.is_none();
            let state = if expired {
                McpSignInState::Expired
            } else {
                McpSignInState::SignedIn
            };
            let mut status = McpSignInStatus::new(state);
            status.signed_in_at = Some(grant.signed_in_at);
            status.renewed_at = grant.renewed_at;
            status.expires_at = grant.tokens.expires_at;
            status.scopes = grant.scopes.clone();
            status.issuer = Some(grant.issuer.to_string());
            status.registration = Some(format!("{:?}", grant.registration.via));
            match &grant.source {
                // A copy: where the sign-in lives, and whether this machine's pull
                // can't renew it so the app should push a fresh one.
                Some(source) => {
                    status.via = Some(source.machine_name.clone());
                    status.via_id = Some(source.machine_id.clone());
                    // Only an actual refusal asks the app for a push — time alone
                    // must not spin the owner into refreshing short-lived tokens.
                    status.renewal_requested = self.copy_rejections.contains(&server.name);
                }
                // An owner's: the machines its copies went to.
                None => {
                    status.used_by = grant
                        .targets
                        .values()
                        .map(|target| target.name.clone())
                        .collect();
                    status.used_by_ids = grant.targets.keys().cloned().collect();
                }
            }
            return Some(status);
        }
        self.notes.get(&server.name).map(|note| {
            let state = match note {
                Note::Needs => McpSignInState::NeedsSignIn,
                Note::ClientNeeded => McpSignInState::ClientNeeded,
                Note::Expired => McpSignInState::Expired,
                Note::Error(error) => McpSignInState::Error(error.clone()),
            };
            McpSignInStatus::new(state)
        })
    }

    pub(crate) fn grant(&self, name: &str, url: &str) -> Option<&Grant> {
        self.grants
            .iter()
            .find(|grant| grant.name == name && grant.url == url)
    }

    /// Keeps `grant` in place of one for the same name and URL, and saves them. Called
    /// only once the exchange made it, so a failed attempt never loses the sign-in it
    /// would replace. Written before the memory changes: a failed write leaves the old
    /// grant standing rather than reporting a sign-in the disk doesn't have.
    pub(crate) fn keep_grant(&mut self, data_dir: &Path, grant: Grant) -> Result<()> {
        let mut grants: Vec<Grant> = self
            .grants
            .iter()
            .filter(|kept| !(kept.name == grant.name && kept.url == grant.url))
            .cloned()
            .collect();
        grants.push(grant.clone());
        save(data_dir, &grants)?;
        self.notes.remove(&grant.name);
        self.copy_rejections.remove(&grant.name);
        self.grants = grants;
        Ok(())
    }

    /// Drops the grant for `name` (any URL) and saves. Returns it, for Log Out's
    /// revocation call. On a failed write the grant stays — what's on disk is the truth,
    /// so it keeps showing as signed in.
    pub(crate) fn take_grant(&mut self, data_dir: &Path, name: &str) -> Result<Option<Grant>> {
        let Some(index) = self.grants.iter().position(|grant| grant.name == name) else {
            return Ok(None);
        };
        let mut grants = self.grants.clone();
        let grant = grants.remove(index);
        save(data_dir, &grants)?;
        self.grants = grants;
        Ok(Some(grant))
    }

    pub(crate) fn pending(&self, name: &str) -> Option<&Pending> {
        self.pending.get(name)
    }

    /// Takes the attempt for `name`, if it's the one `generation` names, and stops its
    /// listener. A `None` generation takes whatever attempt is there (Cancel).
    pub(crate) fn take_pending(&mut self, name: &str, generation: Option<u64>) -> Option<Pending> {
        let stale = match (self.pending.get(name), generation) {
            (Some(pending), Some(generation)) => pending.generation != generation,
            _ => false,
        };
        if stale {
            return None;
        }
        let pending = self.pending.remove(name)?;
        pending.abort.abort();
        Some(pending)
    }

    /// Starts the attempt, replacing and stopping one already under way for the server.
    pub(crate) fn start_pending(&mut self, name: &str, pending: Pending) {
        if let Some(replaced) = self.pending.insert(name.to_string(), pending) {
            replaced.abort.abort();
        }
    }

    /// The config generation an attempt started under has to still match when it ends.
    pub(crate) fn generation(&self, name: &str) -> u64 {
        *self.generations.get(name).unwrap_or(&0)
    }

    /// Ends the attempt under `name` (stopping its listener) and bumps its generation,
    /// returning the new one. Called on every Start, Cancel, Log Out and config change
    /// so an answer already on its way can't land on a newer state.
    pub(crate) fn invalidate_attempt(&mut self, name: &str) -> u64 {
        let generation = {
            let generation = self.generations.entry(name.to_string()).or_insert(0);
            *generation += 1;
            *generation
        };
        if let Some(pending) = self.pending.remove(name) {
            pending.abort.abort();
        }
        generation
    }

    /// The server's config changed (saved, deleted, switched). The attempt it had is
    /// stopped and its grant and learned state dropped where they no longer apply: a
    /// grant stays only while a server of its name still takes a sign-in at the URL the
    /// grant was made for (even a query change signs out).
    pub(crate) fn server_changed(&mut self, data_dir: &Path, name: &str, now: Option<&McpServer>) {
        self.invalidate_attempt(name);
        self.notes.remove(name);
        self.probed_fine.remove(name);
        self.copy_rejections.remove(name);
        let url = now
            .filter(|server| can_sign_in(server))
            .and_then(|server| sign_in_url(server).map(str::to_string));
        let grants: Vec<Grant> = self
            .grants
            .iter()
            .filter(|grant| grant.name != name || url.as_deref() == Some(grant.url.as_str()))
            .cloned()
            .collect();
        if grants.len() != self.grants.len() {
            save(data_dir, &grants).log_err();
            self.grants = grants;
        }
    }

    /// A request on the sign-in found it dead (`mcp_proxy`'s terminal 401): `Needs`,
    /// unless the grant's removal already said `Expired`. A grant still standing is left
    /// alone — the renewal path marks a dead grant `Expired` itself when it removes it.
    /// The sign-in `name` under `url` ended on a request: if `rejected` is the kept
    /// grant's own access token the grant is dead upstream — it's removed and the row
    /// says `Expired` (a rejection naming an older token leaves a newer grant alone).
    /// With no grant the row says `Needs` unless it already says `Expired`.
    pub(crate) fn sign_in_ended(
        &mut self,
        data_dir: &Path,
        name: &str,
        url: &str,
        rejected: Option<&str>,
    ) -> Result<()> {
        let grant_dead = rejected.is_some_and(|rejected| {
            self.grant(name, url)
                .is_some_and(|grant| grant.tokens.access_token == rejected)
        });
        if grant_dead {
            self.take_grant(data_dir, name)?;
            self.note(name, Note::Expired);
        } else if self.grant(name, url).is_none()
            && !matches!(self.notes.get(name), Some(Note::Expired))
        {
            self.notes.insert(name.to_string(), Note::Needs);
        }
        Ok(())
    }

    /// What a probe learned, for the row.
    pub(crate) fn note(&mut self, name: &str, note: Note) {
        self.notes.insert(name.to_string(), note);
    }

    /// Its probe showed no sign-in: remembered so sessions don't probe it again until its
    /// config changes.
    pub(crate) fn probed_fine(&mut self, name: &str) {
        self.probed_fine.insert(name.to_string(), ());
    }

    /// The copy under `name` can't renew itself — the row asks the app to push one.
    pub(crate) fn copy_rejected(&mut self, name: &str) {
        self.copy_rejections.insert(name.to_string());
    }

    /// The target `token` names: (server, url, its machine id) — a pull is honored only
    /// for the target its token was minted for, on the exact server and address.
    pub(crate) fn pull_target(&self, token: &str) -> Option<(String, String, String)> {
        self.grants.iter().find_map(|grant| {
            grant
                .targets
                .iter()
                .find(|(_, target)| crate::network::constant_time_eq(&target.token, token))
                .map(|(machine_id, _)| (grant.name.clone(), grant.url.clone(), machine_id.clone()))
        })
    }

    /// The copy a `SyncPull::McpSignIn` or an Export hands `target_id`: registers the
    /// target (a token it alone gets) when new, and answers the token. Written before
    /// the memory changes, as grants are kept.
    pub(crate) fn ensure_pull_target(
        &mut self,
        data_dir: &Path,
        name: &str,
        url: &str,
        target_id: &str,
        target_name: &str,
    ) -> Result<String> {
        let index = self
            .grants
            .iter()
            .position(|grant| grant.name == name && grant.url == url)
            .with_context(|| format!("no sign-in to \"{name}\" to share"))?;
        let mut grants = self.grants.clone();
        let grant = &mut grants[index];
        let target = match grant.targets.get_mut(target_id) {
            Some(target) => {
                target.name = target_name.to_string();
                target
            }
            None => {
                grant.targets.insert(
                    target_id.to_string(),
                    PullTarget {
                        name: target_name.to_string(),
                        token: crate::network::random_text(32)?,
                    },
                );
                grant.targets.get_mut(target_id).expect("just inserted")
            }
        };
        let token = target.token.clone();
        save(data_dir, &grants)?;
        self.grants = grants;
        Ok(token)
    }

    /// `target_id` uses `name`'s sign-in no longer: its pull token dies. Whether one
    /// was there.
    pub(crate) fn remove_pull_target(
        &mut self,
        data_dir: &Path,
        name: &str,
        url: &str,
        target_id: &str,
    ) -> Result<bool> {
        let Some(index) = self
            .grants
            .iter()
            .position(|grant| grant.name == name && grant.url == url)
        else {
            return Ok(false);
        };
        let mut grants = self.grants.clone();
        if grants[index].targets.remove(target_id).is_none() {
            return Ok(false);
        }
        save(data_dir, &grants)?;
        self.grants = grants;
        Ok(true)
    }

    /// The owner's copy under (`name`, `url`) goes — the source stopped sharing it.
    /// Only a copy from `machine_id` is dropped; this machine's own sign-in and
    /// another owner's copy stay. Whether one went.
    pub(crate) fn drop_copy(
        &mut self,
        data_dir: &Path,
        name: &str,
        url: &str,
        machine_id: &str,
    ) -> Result<bool> {
        let is_the_copy = self.grant(name, url).is_some_and(|grant| {
            grant
                .source
                .as_ref()
                .is_some_and(|source| source.machine_id == machine_id)
        });
        if !is_the_copy {
            return Ok(false);
        }
        let grants: Vec<Grant> = self
            .grants
            .iter()
            .filter(|grant| !(grant.name == name && grant.url == url))
            .cloned()
            .collect();
        save(data_dir, &grants)?;
        self.notes.remove(name);
        self.copy_rejections.remove(name);
        self.grants = grants;
        Ok(true)
    }

    /// Every grant, for the copy-pull sweep.
    pub(crate) fn grants(&self) -> &[Grant] {
        &self.grants
    }

    /// Whether the machine already knows this server's sign-in state (kept, under way, or
    /// learned) — if it does, nothing probes it again. A grant counts only for the URL it
    /// was made on, so a leftover from a failed removal doesn't suppress the probe.
    pub(crate) fn has_state(&self, name: &str, url: &str) -> bool {
        self.pending.contains_key(name)
            || self.notes.contains_key(name)
            || self.probed_fine.contains_key(name)
            || self
                .grants
                .iter()
                .any(|grant| grant.name == name && grant.url == url)
    }
}

fn save(data_dir: &Path, grants: &Vec<Grant>) -> Result<()> {
    write_json(&path(data_dir), grants)
}

/// The URL a sign-in applies to: a remote server's, `None` for local and agentZ's own.
pub(crate) fn sign_in_url(server: &McpServer) -> Option<&str> {
    match &server.transport {
        McpTransport::Remote { url, .. } => Some(url),
        _ => None,
    }
}

/// Whether the server can be signed in to: remote, without an Authorization header
/// of its own.
pub(crate) fn can_sign_in(server: &McpServer) -> bool {
    sign_in_url(server).is_some() && !server.has_static_authorization()
}

/// The configured OAuth client, for registration's last resort.
pub(crate) fn configured_client(server: &McpServer) -> Option<&OAuthClient> {
    match &server.transport {
        McpTransport::Remote { oauth, .. } => oauth.as_ref(),
        _ => None,
    }
}

/// What an unauthenticated `initialize` POST learned.
pub(crate) enum Probe {
    /// 401 — it asks for a sign-in. The `WWW-Authenticate` challenge, when the server
    /// sent one agentZ could parse, starts discovery (RFC 9728's `resource_metadata`).
    NeedsSignIn(Option<WwwAuthenticate>),
    /// Anything else: the probe doesn't show it needs a sign-in.
    NotAsked,
}

/// Probe the server as the design's "unauthenticated POST of initialize": a 401 whose
/// `WWW-Authenticate` starts discovery. Under cfg(test) nothing but loopback is ever
/// contacted, so tests can't reach a real server.
pub(crate) async fn probe(
    http_client: &Arc<dyn HttpClient>,
    url: &Url,
    headers: &[(String, String)],
) -> Result<Probe> {
    discovery::require_https_or_loopback(url)?;
    may_contact(url)?;
    let initialize = serde_json::json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "initialize",
        "params": {
            "protocolVersion": "2025-11-25",
            "capabilities": {},
            "clientInfo": {"name": "agentZ", "version": env!("CARGO_PKG_VERSION")},
        }
    });
    let mut builder = Request::builder()
        .method(http_client::http::Method::POST)
        .uri(url.as_str())
        .header("Content-Type", "application/json")
        // MCP's streamable HTTP wants both.
        .header("Accept", "application/json, text/event-stream")
        .follow_redirects(RedirectPolicy::NoFollow)
        .timeout(discovery::OAUTH_REQUEST_TIMEOUT);
    for (name, value) in headers {
        builder = builder.header(name.as_str(), value.as_str());
    }
    let request = builder.body(AsyncBody::from(serde_json::to_vec(&initialize)?))?;
    let mut response = http_client
        .send(request)
        .await
        .map_err(|_| anyhow!("the server couldn't be reached"))?;
    if response.status() == http_client::http::StatusCode::UNAUTHORIZED {
        let challenge = response
            .headers()
            .get("www-authenticate")
            .and_then(|value| value.to_str().ok())
            .and_then(|value| parse_www_authenticate(value).ok());
        return Ok(Probe::NeedsSignIn(challenge));
    }
    // Anything else answered: it isn't asking for a sign-in. Draining a little lets the
    // connection be reused; nobody reads the body.
    let mut sink = Vec::new();
    response
        .body_mut()
        .take(64 * 1024)
        .read_to_end(&mut sink)
        .await?;
    Ok(Probe::NotAsked)
}

/// OAuth traffic under cfg(test) stays on loopback, so no test can reach a real
/// authorization or MCP server (existing tests' example URLs included). Called before
/// every request this module makes.
pub(crate) fn may_contact(url: &Url) -> Result<()> {
    if cfg!(test) {
        let loopback = match url.host() {
            Some(url::Host::Ipv4(ip)) => ip.is_loopback(),
            Some(url::Host::Ipv6(ip)) => ip.is_loopback(),
            Some(url::Host::Domain(domain)) => domain.eq_ignore_ascii_case("localhost"),
            None => false,
        };
        if !loopback {
            bail!("tests never contact OAuth or MCP servers off loopback");
        }
    }
    Ok(())
}
