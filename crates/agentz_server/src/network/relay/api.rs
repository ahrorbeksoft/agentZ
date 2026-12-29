//! Cloud Relay's calls to the account's Worker (`site/web/worker/relay.ts`): linking with
//! an app's session, then ensuring the tunnel, heartbeats and unlinking with the machine's
//! own relay credential. Each sends its credential as a bearer token.

use std::time::Duration;

use anyhow::{Context as _, Result, anyhow, bail};
use futures::AsyncReadExt as _;
use http_client::{AsyncBody, HttpClient as _, HttpRequestExt as _, Method, Request, StatusCode};
use reqwest_client::ReqwestClient;
use serde::Deserialize;

const HTTP_TIMEOUT: Duration = Duration::from_secs(25);

/// What ensuring a tunnel answers: the tunnel, and what the machine checks access with.
#[derive(Deserialize)]
pub(super) struct Ensured {
    pub(super) hostname: String,
    pub(super) tunnel_token: String,
    /// The machine's own relay credential, given when it's linked with a session.
    #[serde(default)]
    pub(super) relay_token: Option<String>,
    #[serde(default)]
    pub(super) account_id: Option<String>,
    /// The Worker's public key, which access credentials are checked with.
    #[serde(default)]
    pub(super) access_key: Option<String>,
}

/// What a heartbeat answers: the account and key access is checked with, current.
#[derive(Default, Deserialize)]
pub(super) struct Beat {
    #[serde(default)]
    pub(super) account_id: Option<String>,
    #[serde(default)]
    pub(super) access_key: Option<String>,
}

#[derive(Deserialize)]
struct ApiErrorBody {
    error: String,
    #[serde(default)]
    reclaimed: bool,
}

pub(super) enum RelayApiError {
    Unauthorized(String),
    Other(anyhow::Error),
}

impl From<anyhow::Error> for RelayApiError {
    fn from(error: anyhow::Error) -> Self {
        Self::Other(error)
    }
}

pub(super) enum HeartbeatError {
    Reclaimed,
    Unauthorized(String),
    Transient(anyhow::Error),
}

pub(super) fn relay_http_client() -> ReqwestClient {
    ReqwestClient::user_agent(concat!("agentZ-server/", env!("CARGO_PKG_VERSION")))
        .unwrap_or_else(|_| ReqwestClient::new())
}

/// `apps` is what the machine takes of connected apps ([`super::Network::apps_version`]), here
/// and in a heartbeat.
pub(super) async fn ensure_tunnel(
    base_url: &str,
    credential: &str,
    machine_id: &str,
    name: &str,
    port: u16,
    apps: u32,
) -> std::result::Result<Ensured, RelayApiError> {
    let client = relay_http_client();
    let url = format!("{base_url}/api/relay/tunnels/ensure");
    let body = serde_json::to_vec(&serde_json::json!({
        "machine_id": machine_id,
        "name": name,
        "port": port,
        "apps": apps,
    }))
    .context("encoding relay ensure request")?;
    let request = Request::builder()
        .method(Method::POST)
        .uri(&url)
        .header("Content-Type", "application/json")
        .header("Authorization", format!("Bearer {credential}"))
        .header("X-AgentZ-Client", "1")
        .timeout(HTTP_TIMEOUT)
        .body(AsyncBody::from(body))
        .context("building relay ensure request")?;
    let response = client
        .send(request)
        .await
        .with_context(|| format!("reaching {base_url}"))?;
    let status = response.status();
    let mut bytes = Vec::new();
    response
        .into_body()
        .read_to_end(&mut bytes)
        .await
        .context("reading relay ensure response")?;
    if status == StatusCode::UNAUTHORIZED {
        let msg = extract_error_message(&bytes, status);
        return Err(RelayApiError::Unauthorized(msg));
    }
    if !status.is_success() {
        return Err(RelayApiError::Other(anyhow!(
            "{}",
            extract_error_message(&bytes, status)
        )));
    }
    serde_json::from_slice(&bytes)
        .context("parsing relay ensure response")
        .map_err(RelayApiError::Other)
}

pub(super) async fn send_heartbeat(
    base_url: &str,
    credential: &str,
    machine_id: &str,
    name: &str,
    port: u16,
    apps: u32,
) -> std::result::Result<Beat, HeartbeatError> {
    let client = relay_http_client();
    let url = format!("{base_url}/api/relay/tunnels/{machine_id}/heartbeat");
    let body = serde_json::to_vec(&serde_json::json!({
        "name": name,
        "port": port,
        "apps": apps,
    }))
    .map_err(|e| HeartbeatError::Transient(e.into()))?;
    let request = Request::builder()
        .method(Method::POST)
        .uri(&url)
        .header("Content-Type", "application/json")
        .header("Authorization", format!("Bearer {credential}"))
        .header("X-AgentZ-Client", "1")
        .timeout(HTTP_TIMEOUT)
        .body(AsyncBody::from(body))
        .map_err(|e| HeartbeatError::Transient(e.into()))?;
    let response = client
        .send(request)
        .await
        .map_err(HeartbeatError::Transient)?;
    let status = response.status();
    let mut bytes = Vec::new();
    response
        .into_body()
        .read_to_end(&mut bytes)
        .await
        .map_err(|e| HeartbeatError::Transient(e.into()))?;
    if status.is_success() {
        return Ok(serde_json::from_slice(&bytes).unwrap_or_default());
    }
    if status == StatusCode::UNAUTHORIZED {
        return Err(HeartbeatError::Unauthorized(extract_error_message(
            &bytes, status,
        )));
    }
    if status == StatusCode::GONE
        || serde_json::from_slice::<ApiErrorBody>(&bytes).is_ok_and(|body| body.reclaimed)
    {
        return Err(HeartbeatError::Reclaimed);
    }
    Err(HeartbeatError::Transient(anyhow!(
        "{}",
        extract_error_message(&bytes, status)
    )))
}

pub(super) async fn delete_tunnel(
    base_url: &str,
    credential: &str,
    machine_id: &str,
) -> Result<()> {
    let client = relay_http_client();
    let url = format!("{base_url}/api/relay/tunnels/{machine_id}");
    let request = Request::builder()
        .method(Method::DELETE)
        .uri(&url)
        .header("Authorization", format!("Bearer {credential}"))
        .header("X-AgentZ-Client", "1")
        .timeout(HTTP_TIMEOUT)
        .body(AsyncBody::empty())
        .context("building relay delete request")?;
    let response = client
        .send(request)
        .await
        .with_context(|| format!("reaching {base_url}"))?;
    let status = response.status();
    if status.is_success() || status == StatusCode::NOT_FOUND {
        return Ok(());
    }
    let mut bytes = Vec::new();
    response.into_body().read_to_end(&mut bytes).await?;
    bail!("{}", extract_error_message(&bytes, status))
}

fn extract_error_message(bytes: &[u8], status: StatusCode) -> String {
    if let Ok(parsed) = serde_json::from_slice::<ApiErrorBody>(bytes)
        && !parsed.error.trim().is_empty()
    {
        return parsed.error;
    }
    // Cloudflare's own page, when the service itself didn't answer.
    log::warn!(
        "the account service answered HTTP {status}: {}",
        String::from_utf8_lossy(&bytes[..bytes.len().min(200)])
    );
    format!(
        "agentZ's servers have a problem (HTTP {}). Try again in a few minutes.",
        status.as_u16()
    )
}
