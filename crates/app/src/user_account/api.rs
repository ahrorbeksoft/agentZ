//! HTTP client for the `agent.1lc.uz` Cloudflare Worker + D1 accounts & vault API.
//!
//! Uses GPUI's `HttpClient` (`reqwest` on native, `fetch` on wasm32) so one implementation runs
//! identically on desktop and web.

use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context as _, Result};
use futures::AsyncReadExt as _;
use http_client::{AsyncBody, HttpClient, HttpRequestExt as _, Method, Request, StatusCode};
use serde::{Deserialize, Serialize, de::DeserializeOwned};

pub(crate) const DEFAULT_ACCOUNT_BASE_URL: &str = "https://agent.1lc.uz";
const REQUEST_TIMEOUT: Duration = Duration::from_secs(20);

pub(crate) fn account_base_url() -> String {
    #[cfg(not(target_family = "wasm"))]
    if let Ok(url) = std::env::var("AGENTZ_ACCOUNT_URL")
        && !url.trim().is_empty()
    {
        return url.trim_end_matches('/').to_string();
    }
    #[cfg(target_family = "wasm")]
    if let Some(origin) = web_sys::window().and_then(|window| window.location().origin().ok())
        && (origin.starts_with("https://") || origin.starts_with("http://"))
    {
        return origin.trim_end_matches('/').to_string();
    }
    DEFAULT_ACCOUNT_BASE_URL.to_string()
}

#[derive(Clone)]
pub(crate) struct AccountApi {
    http: Arc<dyn HttpClient>,
    base_url: String,
}

impl AccountApi {
    pub(crate) fn new(http: Arc<dyn HttpClient>) -> Self {
        Self {
            http,
            base_url: account_base_url(),
        }
    }

    #[cfg(test)]
    pub(crate) fn with_base_url(http: Arc<dyn HttpClient>, base_url: impl Into<String>) -> Self {
        Self {
            http,
            base_url: base_url.into().trim_end_matches('/').to_string(),
        }
    }

    pub(crate) fn base_url(&self) -> &str {
        &self.base_url
    }

    pub(crate) async fn prelogin(&self, username: &str) -> Result<PreloginResponse> {
        self.json_request(
            Method::POST,
            "/api/auth/prelogin",
            None,
            Some(&PreloginRequest { username }),
        )
        .await
    }

    pub(crate) async fn register(&self, body: &RegisterRequest<'_>) -> Result<AuthResponse> {
        self.json_request(Method::POST, "/api/auth/register", None, Some(body))
            .await
    }

    pub(crate) async fn login(&self, body: &LoginRequest<'_>) -> Result<AuthResponse> {
        self.json_request(Method::POST, "/api/auth/login", None, Some(body))
            .await
    }

    pub(crate) async fn logout(&self, token: &str) -> Result<()> {
        let _: OkResponse = self
            .json_request(Method::POST, "/api/auth/logout", Some(token), None::<&()>)
            .await?;
        Ok(())
    }

    pub(crate) async fn list_sessions(&self, token: &str) -> Result<Vec<DeviceSession>> {
        let response: SessionsResponse = self
            .json_request(Method::GET, "/api/auth/sessions", Some(token), None::<&()>)
            .await?;
        Ok(response.sessions)
    }

    pub(crate) async fn revoke_session(&self, token: &str, session_id: &str) -> Result<()> {
        let path = format!("/api/auth/sessions/{session_id}");
        let _: OkResponse = self
            .json_request(Method::DELETE, &path, Some(token), None::<&()>)
            .await?;
        Ok(())
    }

    /// The apps let in to the account, or `None` while its server lets none in.
    pub(crate) async fn list_connected_apps(&self, token: &str) -> Result<Option<ConnectedApps>> {
        match self
            .json_request(Method::GET, "/api/apps", Some(token), None::<&()>)
            .await
        {
            Ok(apps) => Ok(Some(apps)),
            Err(error)
                if error
                    .downcast_ref::<ApiError>()
                    .is_some_and(|error| error.status == StatusCode::NOT_FOUND) =>
            {
                Ok(None)
            }
            Err(error) => Err(error),
        }
    }

    pub(crate) async fn remove_connected_app(&self, token: &str, id: &str) -> Result<()> {
        let path = format!("/api/apps/{id}");
        let _: OkResponse = self
            .json_request(Method::DELETE, &path, Some(token), None::<&()>)
            .await?;
        Ok(())
    }

    pub(crate) async fn change_password(
        &self,
        token: &str,
        body: &ChangePasswordRequest<'_>,
    ) -> Result<ChangePasswordResponse> {
        self.json_request(Method::POST, "/api/auth/password", Some(token), Some(body))
            .await
    }

    pub(crate) async fn get_vault(&self, token: &str) -> Result<RemoteVault> {
        self.json_request(Method::GET, "/api/sync/vault", Some(token), None::<&()>)
            .await
    }

    pub(crate) async fn put_vault(
        &self,
        token: &str,
        expected_revision: u64,
        nonce: &str,
        ciphertext: &str,
    ) -> Result<PutVaultResult> {
        let url = format!("{}/api/sync/vault", self.base_url);
        let payload = serde_json::to_vec(&PutVaultRequest {
            expected_revision,
            nonce,
            ciphertext,
        })?;
        let request = Request::builder()
            .method(Method::PUT)
            .uri(&url)
            .header("Content-Type", "application/json")
            .header("Authorization", format!("Bearer {token}"))
            .header("X-AgentZ-Client", "1")
            .timeout(REQUEST_TIMEOUT)
            .body(AsyncBody::from(payload))
            .context("building PUT /api/sync/vault request")?;
        let response = self
            .http
            .send(request)
            .await
            .context("connecting to agent.1lc.uz")?;
        let status = response.status();
        let mut body = Vec::new();
        response.into_body().read_to_end(&mut body).await?;
        if status == StatusCode::CONFLICT {
            let remote: RemoteVault =
                serde_json::from_slice(&body).context("parsing vault conflict response")?;
            return Ok(PutVaultResult::Conflict(remote));
        }
        if !status.is_success() {
            return Err(api_error(status, &body));
        }
        let updated: PutVaultUpdated =
            serde_json::from_slice(&body).context("parsing vault update response")?;
        Ok(PutVaultResult::Updated {
            revision: updated.revision,
            updated_at: updated.updated_at,
        })
    }

    /// A short-lived credential for the account's machine at the relay `hostname`, which
    /// lets this device in over Cloud Relay for a few minutes, for as long as its session
    /// lasts.
    pub(crate) async fn relay_access(&self, token: &str, hostname: &str) -> Result<RelayAccess> {
        self.json_request(
            Method::POST,
            "/api/relay/access",
            Some(token),
            Some(&RelayAccessRequest { hostname }),
        )
        .await
    }

    async fn json_request<B: Serialize, R: DeserializeOwned>(
        &self,
        method: Method,
        path: &str,
        token: Option<&str>,
        body: Option<&B>,
    ) -> Result<R> {
        let url = format!("{}{}", self.base_url, path);
        let mut builder = Request::builder()
            .method(method)
            .uri(&url)
            .header("X-AgentZ-Client", "1")
            .timeout(REQUEST_TIMEOUT);
        if let Some(token) = token {
            builder = builder.header("Authorization", format!("Bearer {token}"));
        }
        let async_body = match body {
            Some(payload) => {
                builder = builder.header("Content-Type", "application/json");
                AsyncBody::from(serde_json::to_vec(payload)?)
            }
            None => AsyncBody::empty(),
        };
        let request = builder
            .body(async_body)
            .with_context(|| format!("building {path} request"))?;
        let response = self
            .http
            .send(request)
            .await
            .with_context(|| format!("reaching {}", self.base_url))?;
        let status = response.status();
        let mut bytes = Vec::new();
        response.into_body().read_to_end(&mut bytes).await?;
        if !status.is_success() {
            return Err(api_error(status, &bytes));
        }
        serde_json::from_slice(&bytes).with_context(|| format!("parsing {path} response"))
    }
}

#[derive(Debug)]
pub(crate) struct ApiError {
    pub status: StatusCode,
    pub message: String,
}

impl std::fmt::Display for ApiError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for ApiError {}

/// Returns true when the server rejected the request with HTTP 401 Unauthorized.
pub(crate) fn is_unauthorized(error: &anyhow::Error) -> bool {
    error
        .downcast_ref::<ApiError>()
        .is_some_and(|err| err.status == StatusCode::UNAUTHORIZED)
}

fn api_error(status: StatusCode, body: &[u8]) -> anyhow::Error {
    let message = if let Ok(err) = serde_json::from_slice::<ApiErrorBody>(body)
        && !err.error.is_empty()
    {
        err.error
    } else {
        let text = String::from_utf8_lossy(body);
        let trimmed = text.trim();
        if trimmed.is_empty() {
            format!("server returned HTTP {}", status.as_u16())
        } else {
            format!("HTTP {}: {trimmed}", status.as_u16())
        }
    };
    anyhow::Error::new(ApiError { status, message })
}

#[derive(Deserialize)]
struct ApiErrorBody {
    error: String,
}

#[derive(Deserialize)]
struct OkResponse {
    #[allow(dead_code)]
    ok: bool,
}

#[derive(Serialize)]
struct PreloginRequest<'a> {
    username: &'a str,
}

#[derive(Clone, Debug, Deserialize)]
pub(crate) struct PreloginResponse {
    pub client_salt: String,
    pub kdf_iterations: u32,
}

#[derive(Serialize)]
pub(crate) struct RegisterRequest<'a> {
    pub username: &'a str,
    pub invite_code: &'a str,
    pub client_salt: &'a str,
    pub kdf_iterations: u32,
    pub auth_key: &'a str,
    pub device_name: &'a str,
    pub device_kind: &'a str,
    /// Remember me: without it the Worker sets no cookie, so nothing of the session
    /// outlives the tab.
    pub remember: bool,
}

#[derive(Serialize)]
pub(crate) struct LoginRequest<'a> {
    pub username: &'a str,
    pub auth_key: &'a str,
    pub device_name: &'a str,
    pub device_kind: &'a str,
    /// Remember me: without it the Worker sets no cookie, so nothing of the session
    /// outlives the tab.
    pub remember: bool,
}

#[derive(Clone, Debug, Deserialize)]
pub(crate) struct UserInfo {
    pub id: String,
    pub username: String,
}

#[derive(Clone, Debug, Deserialize)]
pub(crate) struct AuthResponse {
    pub user: UserInfo,
    pub session_id: String,
    pub session_token: String,
    pub vault_revision: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub(crate) struct DeviceSession {
    pub id: String,
    pub device_name: String,
    pub device_kind: String,
    pub created_at: i64,
    pub last_seen_at: i64,
    pub current: bool,
}

/// The account's connected apps, and the address apps are given.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub(crate) struct ConnectedApps {
    pub address: String,
    /// How many machines an app could reach now or once they're awake.
    pub machines: usize,
    pub apps: Vec<ConnectedApp>,
}

/// An app the user let use agentZ through the account.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub(crate) struct ConnectedApp {
    pub id: String,
    /// The name it gave itself.
    pub name: String,
    /// The website access goes to, or `localhost` for an app on a computer.
    pub goes_to: String,
    /// What it may do, in words.
    pub access: String,
    /// The browser it was allowed from.
    pub allowed_on: String,
    pub created_at: i64,
    pub last_used_at: Option<i64>,
    pub last_machine: Option<String>,
}

#[derive(Deserialize)]
struct SessionsResponse {
    sessions: Vec<DeviceSession>,
}

#[derive(Serialize)]
pub(crate) struct ChangePasswordVault<'a> {
    pub expected_revision: u64,
    pub nonce: &'a str,
    pub ciphertext: &'a str,
}

#[derive(Serialize)]
pub(crate) struct ChangePasswordRequest<'a> {
    pub current_auth_key: &'a str,
    pub new_client_salt: &'a str,
    pub new_kdf_iterations: u32,
    pub new_auth_key: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub vault: Option<ChangePasswordVault<'a>>,
}

#[derive(Clone, Debug, Deserialize)]
pub(crate) struct ChangePasswordResponse {
    pub vault_revision: u64,
}

#[derive(Clone, Debug, Deserialize)]
pub(crate) struct RemoteVault {
    pub revision: u64,
    pub nonce: Option<String>,
    pub ciphertext: Option<String>,
    pub updated_at: Option<i64>,
}

#[derive(Serialize)]
struct RelayAccessRequest<'a> {
    hostname: &'a str,
}

#[derive(Deserialize)]
pub(crate) struct RelayAccess {
    pub credential: String,
    /// Seconds since the epoch.
    pub expires_at: i64,
}

#[derive(Serialize)]
struct PutVaultRequest<'a> {
    expected_revision: u64,
    nonce: &'a str,
    ciphertext: &'a str,
}

#[derive(Deserialize)]
struct PutVaultUpdated {
    revision: u64,
    updated_at: i64,
}

pub(crate) enum PutVaultResult {
    Updated { revision: u64, updated_at: i64 },
    Conflict(RemoteVault),
}
