//! How agentZ introduces itself to an authorization server:
//! first its client metadata document (CIMD), then dynamic registration (RFC 7591),
//! then a client the user registered by hand. Ported from Zed's
//! `context_server::oauth` (`references/zed/crates/context_server/src/oauth.rs`),
//! with agentZ's document and name, and errors that never carry response bodies.

use std::sync::Arc;

use anyhow::{Result, anyhow, bail};
use futures::AsyncReadExt as _;
use http_client::{AsyncBody, HttpClient, HttpRequestExt as _, RedirectPolicy, Request};
use serde::{Deserialize, Serialize};
use url::Url;

use super::discovery::{OAUTH_REQUEST_TIMEOUT, OAuthDiscovery, validate_oauth_url};

/// The CIMD URL where agentZ's OAuth client metadata document is hosted
/// (`site/web/oauth/client-metadata.json`, published with the web app).
pub const CIMD_URL: &str = "https://agent.1lc.uz/oauth/client-metadata.json";

/// The result of client registration — CIMD, DCR, or a client the user added.
#[derive(Clone, Serialize, Deserialize)]
pub struct OAuthClientRegistration {
    pub client_id: String,
    /// Present for DCR-minted registrations and a secret the user submitted on Start.
    pub client_secret: Option<String>,
    /// How agentZ introduced itself, for the row's "registered with" line.
    #[serde(default)]
    pub via: RegistrationVia,
}

/// What the status names as `registration` (how agentZ registered).
#[derive(Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum RegistrationVia {
    /// agentZ's client metadata document (`CIMD_URL`) was the client ID.
    #[default]
    ClientMetadata,
    /// The authorization server issued the client (RFC 7591).
    Dcr,
    /// The user registered a client with the issuer and added its ID to the server.
    Configured,
}

impl std::fmt::Debug for OAuthClientRegistration {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("OAuthClientRegistration")
            .field("client_id", &self.client_id)
            .field(
                "client_secret",
                &self.client_secret.as_ref().map(|_| "[redacted]"),
            )
            .field("via", &self.via)
            .finish()
    }
}

impl std::fmt::Debug for RegistrationVia {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            RegistrationVia::ClientMetadata => "client-metadata",
            RegistrationVia::Dcr => "dcr",
            RegistrationVia::Configured => "configured",
        })
    }
}

/// The registration approach to use, determined from auth server metadata.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ClientRegistrationStrategy {
    /// The auth server supports CIMD. Use the CIMD URL as client_id directly.
    Cimd { client_id: String },
    /// The auth server has a registration endpoint. Caller must POST to it.
    Dcr { registration_endpoint: Url },
    /// No supported registration mechanism.
    Unavailable,
}

/// Determine how to register with the authorization server, following the
/// spec's recommended priority: CIMD first, DCR fallback.
pub fn determine_registration_strategy(
    auth_server_metadata: &super::discovery::AuthServerMetadata,
) -> ClientRegistrationStrategy {
    if auth_server_metadata.client_id_metadata_document_supported {
        ClientRegistrationStrategy::Cimd {
            client_id: CIMD_URL.to_string(),
        }
    } else if let Some(ref endpoint) = auth_server_metadata.registration_endpoint {
        ClientRegistrationStrategy::Dcr {
            registration_endpoint: endpoint.clone(),
        }
    } else {
        ClientRegistrationStrategy::Unavailable
    }
}

/// What resolving a client for the flow came to.
pub enum ResolvedClient {
    Registration(OAuthClientRegistration),
    /// agentZ's document and DCR were both missing or refused and there's no configured
    /// client: the sign-in's state is `ClientNeeded`.
    Needed,
}

/// Resolve the OAuth client registration for an authorization flow: agentZ's CIMD
/// document, then DCR, then the client the user added, then `Needed` so the form's
/// Client ID fields appear. For DCR, a fresh registration is performed each time
/// because the loopback redirect URI includes an ephemeral port that changes every flow.
pub async fn resolve_client_registration(
    http_client: &Arc<dyn HttpClient>,
    discovery: &OAuthDiscovery,
    redirect_uri: &str,
    configured: Option<&agentz_protocol::mcp_servers::OAuthClient>,
    submitted_secret: Option<String>,
) -> Result<ResolvedClient> {
    let configured = configured.map(|configured| OAuthClientRegistration {
        client_id: configured.client_id.clone(),
        client_secret: submitted_secret,
        via: RegistrationVia::Configured,
    });
    match determine_registration_strategy(&discovery.auth_server_metadata) {
        ClientRegistrationStrategy::Cimd { client_id } => {
            Ok(ResolvedClient::Registration(OAuthClientRegistration {
                client_id,
                client_secret: None,
                via: RegistrationVia::ClientMetadata,
            }))
        }
        ClientRegistrationStrategy::Dcr {
            registration_endpoint,
        } => match perform_dcr(
            http_client,
            &registration_endpoint,
            redirect_uri,
            discovery
                .auth_server_metadata
                .grant_types_supported
                .as_deref(),
            &discovery.scopes,
        )
        .await
        {
            Ok(registration) => Ok(ResolvedClient::Registration(registration)),
            Err(error) => match configured {
                Some(configured) => {
                    log::info!("DCR failed; using the configured OAuth client: {error:#}");
                    Ok(ResolvedClient::Registration(configured))
                }
                None => {
                    log::info!("DCR failed and no client is configured: {error:#}");
                    Ok(ResolvedClient::Needed)
                }
            },
        },
        ClientRegistrationStrategy::Unavailable => Ok(match configured {
            Some(configured) => ResolvedClient::Registration(configured),
            None => ResolvedClient::Needed,
        }),
    }
}

/// The grant types agentZ can use. Intersected with the server's
/// `grant_types_supported` to build the DCR request.
const SUPPORTED_GRANT_TYPES: &[&str] = &["authorization_code", "refresh_token"];

/// Build the JSON body for a Dynamic Client Registration request.
///
/// The `redirect_uri` should be the actual loopback URI with the ephemeral
/// port (e.g. `http://127.0.0.1:12345/callback`). Some auth servers do strict
/// redirect URI matching even for loopback addresses, so we register the
/// exact URI we intend to use.
pub fn dcr_registration_body(
    redirect_uri: &str,
    server_grant_types: Option<&[String]>,
    scopes: &[String],
) -> serde_json::Value {
    // Use the intersection of what we support and what the server advertises.
    // When the server doesn't advertise grant_types_supported, send all of
    // ours — the server will reject what it doesn't like.
    let grant_types: Vec<&str> = match server_grant_types {
        Some(server) => SUPPORTED_GRANT_TYPES
            .iter()
            .copied()
            .filter(|gt| server.iter().any(|s| s == *gt))
            .collect(),
        None => SUPPORTED_GRANT_TYPES.to_vec(),
    };

    let mut body = serde_json::json!({
        "client_name": "agentZ",
        "redirect_uris": [redirect_uri],
        "grant_types": grant_types,
        "response_types": ["code"],
        "token_endpoint_auth_method": "none"
    });

    // Use the scopes the server requests or advertises for this registration.
    // When the server doesn't request/advertise any scopes on the initial challenge,
    // leave the field out so the server selects a default set of scopes to include.
    if !scopes.is_empty() {
        body["scope"] = serde_json::Value::String(scopes.join(" "));
    }

    body
}

/// Perform Dynamic Client Registration with the authorization server.
pub(crate) async fn perform_dcr(
    http_client: &Arc<dyn HttpClient>,
    registration_endpoint: &Url,
    redirect_uri: &str,
    server_grant_types: Option<&[String]>,
    scopes: &[String],
) -> Result<OAuthClientRegistration> {
    validate_oauth_url(registration_endpoint)?;

    let body = dcr_registration_body(redirect_uri, server_grant_types, scopes);
    let body_bytes = serde_json::to_vec(&body)?;

    let request = Request::builder()
        .method(http_client::http::Method::POST)
        .uri(registration_endpoint.as_str())
        .header("Content-Type", "application/json")
        .header("Accept", "application/json")
        .follow_redirects(RedirectPolicy::NoFollow)
        .timeout(OAUTH_REQUEST_TIMEOUT)
        .body(AsyncBody::from(body_bytes))?;

    // Errors name nothing the endpoint or the network said (as in discovery::fetch_json).
    let mut response = http_client
        .send(request)
        .await
        .map_err(|_| anyhow!("the registration request couldn't be sent"))?;

    if !response.status().is_success() {
        // The body could hold anything; the status is what matters.
        bail!("DCR failed with status {}", response.status());
    }

    let mut response_body = String::new();
    response
        .body_mut()
        .take(256 * 1024)
        .read_to_string(&mut response_body)
        .await
        .map_err(|_| anyhow!("the registration response couldn't be read"))?;

    // Without serde's own words, which could quote the client's secret.
    let dcr_response: DcrResponse = serde_json::from_str(&response_body)
        .map_err(|_| anyhow!("the registration response isn't valid JSON"))?;

    Ok(OAuthClientRegistration {
        client_id: dcr_response.client_id,
        client_secret: dcr_response.client_secret,
        via: RegistrationVia::Dcr,
    })
}

#[derive(Deserialize)]
struct DcrResponse {
    client_id: String,
    #[serde(default)]
    client_secret: Option<String>,
}
