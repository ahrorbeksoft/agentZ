//! Token endpoint calls: the code exchange, refresh, and RFC 7009 revocation for
//! Log Out. Ported from Zed's `context_server::oauth`
//! (`references/zed/crates/context_server/src/oauth.rs`), with `invalid_grant`
//! distinguished (it means signed out) and errors that never carry response bodies.

use std::sync::Arc;
use std::time::{Duration, SystemTime};

use anyhow::{Context as _, Result, anyhow, bail};
use futures::AsyncReadExt as _;
use http_client::{AsyncBody, HttpClient, HttpRequestExt as _, RedirectPolicy, Request};
use serde::{Deserialize, Serialize};
use url::Url;

use super::discovery::{AuthServerMetadata, OAUTH_REQUEST_TIMEOUT, validate_oauth_url};

/// Access and refresh tokens obtained from the token endpoint.
#[derive(Clone, Serialize, Deserialize)]
pub struct OAuthTokens {
    pub access_token: String,
    pub refresh_token: Option<String>,
    pub expires_at: Option<SystemTime>,
    /// The scopes the token endpoint granted, when it named them (RFC 6749 §5.1's
    /// `scope`); the sign-in falls back to what it asked for when it's empty.
    #[serde(default)]
    pub scopes: Vec<String>,
}

impl std::fmt::Debug for OAuthTokens {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("OAuthTokens")
            .field("access_token", &"[redacted]")
            .field(
                "refresh_token",
                &self.refresh_token.as_ref().map(|_| "[redacted]"),
            )
            .field("expires_at", &self.expires_at)
            .field("scopes", &self.scopes)
            .finish()
    }
}

/// The JSON body returned by the token endpoint on success.
#[derive(Deserialize)]
pub struct TokenResponse {
    pub access_token: String,
    #[serde(default)]
    pub refresh_token: Option<String>,
    #[serde(default)]
    pub expires_in: Option<u64>,
    #[serde(default)]
    pub token_type: Option<String>,
    #[serde(default)]
    pub scope: Option<String>,
}

impl std::fmt::Debug for TokenResponse {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TokenResponse")
            .field("access_token", &"[redacted]")
            .field(
                "refresh_token",
                &self.refresh_token.as_ref().map(|_| "[redacted]"),
            )
            .field("expires_in", &self.expires_in)
            .field("token_type", &self.token_type)
            .field("scope", &self.scope)
            .finish()
    }
}

impl TokenResponse {
    /// Convert into `OAuthTokens`, computing `expires_at` from `expires_in` (an absurd
    /// `expires_in` overflows to no expiry, never a panic).
    pub fn into_tokens(self) -> OAuthTokens {
        let expires_at = self
            .expires_in
            .and_then(|secs| SystemTime::now().checked_add(Duration::from_secs(secs)));
        OAuthTokens {
            access_token: self.access_token,
            refresh_token: self.refresh_token,
            expires_at,
            scopes: self
                .scope
                .map(|scope| scope.split_whitespace().map(String::from).collect())
                .unwrap_or_default(),
        }
    }
}

/// An OAuth token error response (RFC 6749 Section 5.2). `error` is the only part that
/// can ever be shown, and only as a charset-checked code — `error_description` is
/// reflected text that stays in the struct, never in a message or log.
#[derive(Deserialize, PartialEq)]
pub struct OAuthTokenError {
    pub error: String,
    #[serde(default)]
    pub error_description: Option<String>,
}

/// The one string an OAuth error may show: the code when it's plain ASCII token
/// characters, `unknown` otherwise.
pub(crate) fn safe_error_code(code: &str) -> &str {
    let safe = !code.is_empty()
        && code.len() <= 128
        && code
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~'));
    if safe { code } else { "unknown" }
}

impl std::fmt::Debug for OAuthTokenError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("OAuthTokenError")
            .field("error", &safe_error_code(&self.error))
            .finish_non_exhaustive()
    }
}

impl OAuthTokenError {
    /// `invalid_grant` means the grant is gone: the sign-in is over, not retryable.
    #[cfg(test)]
    pub fn is_invalid_grant(&self) -> bool {
        self.error == "invalid_grant"
    }
}

impl std::fmt::Display for OAuthTokenError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "OAuth token error: {}", safe_error_code(&self.error))
    }
}

impl std::error::Error for OAuthTokenError {}

/// Build the form-encoded body for an authorization code token exchange.
pub fn token_exchange_params(
    code: &str,
    client_id: &str,
    redirect_uri: &str,
    code_verifier: &str,
    resource: &str,
    client_secret: Option<&str>,
) -> Vec<(&'static str, String)> {
    let mut params = vec![
        ("grant_type", "authorization_code".to_string()),
        ("code", code.to_string()),
        ("redirect_uri", redirect_uri.to_string()),
        ("client_id", client_id.to_string()),
        ("code_verifier", code_verifier.to_string()),
        ("resource", resource.to_string()),
    ];
    if let Some(secret) = client_secret {
        params.push(("client_secret", secret.to_string()));
    }
    params
}

/// Build the form-encoded body for a token refresh request.
/// Exercised by the tests; the refresh caller is a later change.
#[cfg(test)]
pub fn token_refresh_params(
    refresh_token: &str,
    client_id: &str,
    resource: &str,
    client_secret: Option<&str>,
) -> Vec<(&'static str, String)> {
    let mut params = vec![
        ("grant_type", "refresh_token".to_string()),
        ("refresh_token", refresh_token.to_string()),
        ("client_id", client_id.to_string()),
        ("resource", resource.to_string()),
    ];
    if let Some(secret) = client_secret {
        params.push(("client_secret", secret.to_string()));
    }
    params
}

/// Exchange an authorization code for tokens at the token endpoint.
pub async fn exchange_code(
    http_client: &Arc<dyn HttpClient>,
    auth_server_metadata: &AuthServerMetadata,
    code: &str,
    client_id: &str,
    redirect_uri: &str,
    code_verifier: &str,
    resource: &str,
    client_secret: Option<&str>,
) -> Result<OAuthTokens> {
    let params = token_exchange_params(
        code,
        client_id,
        redirect_uri,
        code_verifier,
        resource,
        client_secret,
    );
    post_token_request(http_client, &auth_server_metadata.token_endpoint, &params).await
}

/// Refresh tokens using a refresh token. `token_endpoint` is the endpoint the verified
/// issuer's metadata named when the grant was made: refresh never rediscovers it, so a
/// tampered store can't send the refresh token elsewhere (t3code's McpClientOAuth).
/// Exercised by the tests; the refresh caller is a later change.
#[cfg(test)]
pub async fn refresh_tokens(
    http_client: &Arc<dyn HttpClient>,
    token_endpoint: &Url,
    refresh_token: &str,
    client_id: &str,
    resource: &str,
    client_secret: Option<&str>,
) -> Result<OAuthTokens> {
    let params = token_refresh_params(refresh_token, client_id, resource, client_secret);
    post_token_request(http_client, token_endpoint, &params).await
}

/// Revoke a token at the issuer's RFC 7009 endpoint, for Log Out. Best-effort: the
/// sign-in is gone locally whatever the endpoint answers.
pub async fn revoke_token(
    http_client: &Arc<dyn HttpClient>,
    revocation_endpoint: &Url,
    token: &str,
    token_type_hint: &str,
    client_id: &str,
    client_secret: Option<&str>,
) -> Result<()> {
    validate_oauth_url(revocation_endpoint)?;
    let mut params = vec![
        ("token", token.to_string()),
        ("token_type_hint", token_type_hint.to_string()),
        ("client_id", client_id.to_string()),
    ];
    if let Some(secret) = client_secret {
        params.push(("client_secret", secret.to_string()));
    }
    let body = url::form_urlencoded::Serializer::new(String::new())
        .extend_pairs(params.iter().map(|(k, v)| (*k, v.as_str())))
        .finish();
    let request = Request::builder()
        .method(http_client::http::Method::POST)
        .uri(revocation_endpoint.as_str())
        .header("Content-Type", "application/x-www-form-urlencoded")
        .follow_redirects(RedirectPolicy::NoFollow)
        .timeout(OAUTH_REQUEST_TIMEOUT)
        .body(AsyncBody::from(body.into_bytes()))?;
    let mut response = http_client
        .send(request)
        .await
        .map_err(|_| anyhow!("the revocation request couldn't be sent"))?;
    if !response.status().is_success() {
        bail!("revocation failed with status {}", response.status());
    }
    // Drain a little so the connection can be reused; nothing reads the body.
    let mut sink = Vec::new();
    response
        .body_mut()
        .take(64 * 1024)
        .read_to_end(&mut sink)
        .await
        .map_err(|_| anyhow!("the revocation response couldn't be read"))?;
    Ok(())
}

/// POST form-encoded parameters to a token endpoint and parse the response.
async fn post_token_request(
    http_client: &Arc<dyn HttpClient>,
    token_endpoint: &Url,
    params: &[(&str, String)],
) -> Result<OAuthTokens> {
    validate_oauth_url(token_endpoint)?;

    let body = url::form_urlencoded::Serializer::new(String::new())
        .extend_pairs(params.iter().map(|(k, v)| (*k, v.as_str())))
        .finish();

    let request = Request::builder()
        .method(http_client::http::Method::POST)
        .uri(token_endpoint.as_str())
        .header("Content-Type", "application/x-www-form-urlencoded")
        .header("Accept", "application/json")
        .follow_redirects(RedirectPolicy::NoFollow)
        .timeout(OAUTH_REQUEST_TIMEOUT)
        .body(AsyncBody::from(body.into_bytes()))?;

    let mut response = http_client
        .send(request)
        .await
        .map_err(|_| anyhow!("the token request couldn't be sent"))?;

    if !response.status().is_success() {
        let status = response.status();
        let mut error_body = String::new();
        response
            .body_mut()
            .take(64 * 1024)
            .read_to_string(&mut error_body)
            .await
            .map_err(|_| anyhow!("the token response couldn't be read"))?;
        // Try to parse as an OAuth error response (RFC 6749 Section 5.2). Never the
        // raw body: it isn't logged or sent to a client.
        if let Ok(token_error) = serde_json::from_str::<OAuthTokenError>(&error_body) {
            return Err(token_error.into());
        }
        bail!("token request failed with status {status}");
    }

    let mut response_body = String::new();
    response
        .body_mut()
        .take(256 * 1024)
        .read_to_string(&mut response_body)
        .await
        .map_err(|_| anyhow!("the token response couldn't be read"))?;

    let token_response: TokenResponse =
        serde_json::from_str(&response_body).context("the token response isn't valid JSON")?;
    if token_response.access_token.is_empty() {
        bail!("the token response had no access token");
    }

    Ok(token_response.into_tokens())
}
