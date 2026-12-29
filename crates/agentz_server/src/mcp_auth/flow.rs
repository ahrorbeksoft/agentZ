//! The browser step of the sign-in: the PKCE challenge and state, the authorization URL,
//! the loopback listener the browser's redirect lands on, and the page it answers.
//! Ported from Zed's `context_server::oauth` and `oauth_callback_server`
//! (`references/zed/crates/context_server/src/oauth.rs`,
//! `references/zed/crates/oauth_callback_server/src/oauth_callback_server.rs`), with
//! `ring` for randomness and a tokio listener instead of `tiny_http`.

use std::time::Duration;

use anyhow::{Context as _, Result, anyhow, bail};
use base64::Engine as _;
use futures::channel::{mpsc, oneshot};
use sha2::{Digest, Sha256};
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
use url::Url;

use super::discovery::AuthServerMetadata;
use super::tokens::safe_error_code;

/// A request the loopback listener accepted: the raw target (`/callback?…`) and the
/// reply its response is written from once the server has checked it and run the
/// exchange. The page only says the sign-in succeeded once it did.
pub(crate) struct CallbackRequest {
    /// The request line's target (`/callback?code=…&state=…`), whose secrets never
    /// go to the log.
    pub target: String,
    pub reply: oneshot::Sender<CallbackAnswer>,
}

/// What the listener writes back to the browser.
pub(crate) struct CallbackAnswer {
    pub status: u16,
    pub page: String,
}

/// How long a pending sign-in keeps its listener and stays completable.
pub(crate) const PENDING_TTL: Duration = Duration::from_secs(10 * 60);

/// The path the loopback listener takes the redirect on.
const CALLBACK_PATH: &str = "/callback";

/// The listener's limit on the request head; OAuth callbacks are small.
const MAX_HEAD: usize = 16 * 1024;

/// A connection waits this long for the server to check its callback and run the
/// exchange before getting a generic failure page.
const CALLBACK_REPLY_TIMEOUT: Duration = Duration::from_secs(60);

/// A connection gets this long to send its request head before it's dropped.
const HEAD_READ_TIMEOUT: Duration = Duration::from_secs(10);

/// A PKCE code verifier and its S256 challenge.
#[derive(Clone)]
pub struct PkceChallenge {
    pub verifier: String,
    pub challenge: String,
}

impl std::fmt::Debug for PkceChallenge {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PkceChallenge")
            .field("verifier", &"[redacted]")
            .field("challenge", &self.challenge)
            .finish()
    }
}

/// Generate a PKCE code verifier and S256 challenge per RFC 7636.
///
/// The verifier is 43 base64url characters derived from 32 random bytes.
/// The challenge is `BASE64URL(SHA256(verifier))`.
pub fn generate_pkce_challenge() -> Result<PkceChallenge> {
    let verifier = crate::network::random_text(32)?;
    let digest = Sha256::digest(verifier.as_bytes());
    let challenge = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(digest);
    Ok(PkceChallenge {
        verifier,
        challenge,
    })
}

/// The `state` parameter of the authorization URL, checked again on the callback.
pub fn oauth_state() -> Result<String> {
    crate::network::random_text(32)
}

/// Build the authorization URL for the OAuth Authorization Code + PKCE flow.
pub fn build_authorization_url(
    auth_server_metadata: &AuthServerMetadata,
    client_id: &str,
    redirect_uri: &str,
    scopes: &[String],
    resource: &str,
    pkce: &PkceChallenge,
    state: &str,
) -> Url {
    let mut url = auth_server_metadata.authorization_endpoint.clone();
    // Google issues a refresh token only when asked for offline access (t3code's
    // McpClientOAuth).
    let google = url
        .host_str()
        .is_some_and(|host| host == "google.com" || host.ends_with(".google.com"));
    {
        let mut query = url.query_pairs_mut();
        query.append_pair("response_type", "code");
        query.append_pair("client_id", client_id);
        query.append_pair("redirect_uri", redirect_uri);
        if !scopes.is_empty() {
            query.append_pair("scope", &scopes.join(" "));
        }
        query.append_pair("resource", resource);
        query.append_pair("code_challenge", &pkce.challenge);
        query.append_pair("code_challenge_method", "S256");
        query.append_pair("state", state);
        if google {
            query.append_pair("access_type", "offline");
            query.append_pair("prompt", "consent");
        }
    }
    url
}

/// An OAuth authorization callback: `code` and `state` from the redirect.
#[derive(Clone)]
pub struct OAuthCallback {
    pub code: String,
    pub state: String,
}

impl std::fmt::Debug for OAuthCallback {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("OAuthCallback")
            .field("code", &"[redacted]")
            .field("state", &"[redacted]")
            .finish()
    }
}

/// The authorization server's refusal of a sign-in (the user declined it, say), as the error
/// a callback carrying one parses to. It ends the attempt only when `state` is that
/// attempt's: any page on the computer can send the browser here.
pub struct OAuthRefusal {
    code: String,
    pub state: Option<String>,
}

impl std::fmt::Display for OAuthRefusal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // The code is reflected text: only a charset-checked token is ever shown
        // (`error_description` is dropped, never echoed).
        write!(
            f,
            "OAuth authorization failed: {}",
            safe_error_code(&self.code)
        )
    }
}

impl std::fmt::Debug for OAuthRefusal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("OAuthRefusal")
            .field("code", &safe_error_code(&self.code))
            .field("state", &"[redacted]")
            .finish()
    }
}

impl std::error::Error for OAuthRefusal {}

impl OAuthCallback {
    /// Parse the query string from a callback URL like
    /// `http://127.0.0.1:<port>/callback?code=...&state=...`. One that carries an error is an
    /// [`OAuthRefusal`].
    pub fn parse_query(query: &str) -> Result<Self> {
        let mut code: Option<String> = None;
        let mut state: Option<String> = None;
        let mut error: Option<String> = None;

        for (key, value) in url::form_urlencoded::parse(query.as_bytes()) {
            match key.as_ref() {
                "code" => {
                    if !value.is_empty() {
                        code = Some(value.into_owned());
                    }
                }
                "state" => {
                    if !value.is_empty() {
                        state = Some(value.into_owned());
                    }
                }
                "error" => {
                    if !value.is_empty() {
                        error = Some(value.into_owned());
                    }
                }
                _ => {}
            }
        }

        if let Some(code) = error {
            return Err(OAuthRefusal { code, state }.into());
        }

        let code = code.ok_or_else(|| anyhow!("missing 'code' parameter in OAuth callback"))?;
        let state = state.ok_or_else(|| anyhow!("missing 'state' parameter in OAuth callback"))?;

        Ok(Self { code, state })
    }

    /// Parse the address the browser landed on, pasted where nothing could listen: it
    /// must be the redirect this attempt registered, on the same origin and path
    /// (t3code's `McpClientOAuth.complete`).
    pub fn parse_pasted(callback_url: &str, redirect_uri: &str) -> Result<Self> {
        let callback = Url::parse(callback_url)
            .map_err(|_| anyhow!("That isn't an address. Paste the whole address."))?;
        let registered =
            Url::parse(redirect_uri).context("the attempt's redirect URI doesn't parse")?;
        if callback.origin() != registered.origin() || callback.path() != registered.path() {
            bail!(
                "That address isn't from this sign-in. Paste the address your browser went to after you approved."
            );
        }
        let query = callback
            .query()
            .ok_or_else(|| anyhow!("the pasted address has no query"))?;
        Self::parse_query(query)
    }
}

/// Start the loopback listener the browser's redirect lands on. Bound to an
/// ephemeral port before registration: the `redirect_uri` it returns goes
/// into DCR and the authorization URL. Every request becomes a [`CallbackRequest`] on
/// the channel; what answers it is up to the server, so a stray or wrong-path request
/// can't end the attempt, and the success page only goes out once the sign-in is kept.
///
/// The task ends when its [`tokio::task::AbortHandle`] is aborted (the attempt is
/// cancelled, replaced or done).
pub(crate) fn start_callback_listener() -> Result<(
    String,
    mpsc::UnboundedReceiver<CallbackRequest>,
    tokio::task::AbortHandle,
)> {
    let socket = std::net::TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0))
        .context("binding the sign-in callback listener")?;
    socket
        .set_nonblocking(true)
        .context("readying the sign-in callback listener")?;
    let port = socket
        .local_addr()
        .context("the sign-in callback listener's address")?
        .port();
    let redirect_uri = format!("http://127.0.0.1:{port}{CALLBACK_PATH}");
    let listener = tokio::net::TcpListener::from_std(socket)
        .context("readying the sign-in callback listener")?;
    let (requests, inbox) = mpsc::unbounded();
    let task = tokio::spawn(async move {
        loop {
            let (stream, _) = match listener.accept().await {
                Ok(accepted) => accepted,
                Err(error) => {
                    log::warn!("a sign-in callback connection failed: {error}");
                    // Out of descriptors, say: don't spin.
                    tokio::time::sleep(std::time::Duration::from_millis(100)).await;
                    continue;
                }
            };
            let requests = requests.clone();
            tokio::spawn(async move {
                if let Err(error) = serve_callback(stream, requests).await {
                    log::debug!("a sign-in callback request failed: {error:#}");
                }
            });
        }
    });
    Ok((redirect_uri, inbox, task.abort_handle()))
}

/// Reads one request and asks the server for its page. The request head is capped and
/// no body is read; OAuth callbacks carry everything in the target.
async fn serve_callback(
    stream: tokio::net::TcpStream,
    requests: mpsc::UnboundedSender<CallbackRequest>,
) -> Result<()> {
    let (mut reading, mut writing) = stream.into_split();
    let mut head = Vec::new();
    let end_of_head = match tokio::time::timeout(HEAD_READ_TIMEOUT, async {
        loop {
            let mut buffer = [0u8; 4096];
            let read = reading.read(&mut buffer).await?;
            if read == 0 {
                return Ok::<_, anyhow::Error>(None);
            }
            head.extend_from_slice(&buffer[..read]);
            if let Some(end) = find_head_end(&head) {
                return Ok(Some(end));
            }
            if head.len() > MAX_HEAD {
                write_reply(&mut writing, 431, "too large").await?;
                return Ok(None);
            }
        }
    })
    .await
    {
        Ok(Ok(Some(end))) => end,
        // Closed, answered as too large, or too slow to send its head.
        Ok(Ok(None)) | Err(_) => return Ok(()),
        Ok(Err(error)) => return Err(error),
    };
    let head = String::from_utf8_lossy(&head[..end_of_head]);
    let mut request_line = head.lines().next().unwrap_or_default().split_whitespace();
    let method = request_line.next().unwrap_or_default();
    let target = request_line.next().unwrap_or_default().to_string();
    if !method.eq_ignore_ascii_case("GET") {
        write_reply(&mut writing, 405, &failure_page()).await?;
        return Ok(());
    }
    let (reply, answer) = oneshot::channel();
    requests
        .unbounded_send(CallbackRequest { target, reply })
        .map_err(|_| anyhow!("the server is gone"))?;
    let answer = match tokio::time::timeout(CALLBACK_REPLY_TIMEOUT, answer).await {
        Ok(Ok(answer)) => answer,
        _ => CallbackAnswer {
            status: 400,
            page: failure_page(),
        },
    };
    write_reply(&mut writing, answer.status, &answer.page).await
}

fn find_head_end(head: &[u8]) -> Option<usize> {
    head.windows(4)
        .position(|window| window == b"\r\n\r\n")
        .map(|at| at + 4)
        .or_else(|| {
            head.windows(2)
                .position(|window| window == b"\n\n")
                .map(|at| at + 2)
        })
}

async fn write_reply(
    writing: &mut tokio::net::tcp::OwnedWriteHalf,
    status: u16,
    body: &str,
) -> Result<()> {
    let reason = match status {
        200 => "OK",
        400 => "Bad Request",
        404 => "Not Found",
        405 => "Method Not Allowed",
        431 => "Request Header Fields Too Large",
        _ => "Error",
    };
    let response = format!(
        "HTTP/1.1 {status} {reason}\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    writing.write_all(response.as_bytes()).await?;
    Ok(())
}

/// Generate a styled HTML page for OAuth callback responses — Zed's card, in agentZ's
/// name. When `is_error` is true, a red X icon is shown instead of the green checkmark.
pub fn oauth_callback_page(title: &str, message: &str, is_error: bool) -> String {
    let title = html_escape(title);
    let message = html_escape(message);
    let (icon_bg, icon_svg) = if is_error {
        (
            "#f38ba8",
            r#"<svg viewBox="0 0 24 24"><line x1="18" y1="6" x2="6" y2="18"/><line x1="6" y1="6" x2="18" y2="18"/></svg>"#,
        )
    } else {
        (
            "#a6e3a1",
            r#"<svg viewBox="0 0 24 24"><polyline points="20 6 9 17 4 12"/></svg>"#,
        )
    };
    format!(
        r#"<!DOCTYPE html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>{title} — agentZ</title>
<style>
  * {{ margin: 0; padding: 0; box-sizing: border-box; }}
  body {{
    font-family: -apple-system, BlinkMacSystemFont, 'Segoe UI', Roboto, Oxygen, Ubuntu, sans-serif;
    background: #1e1e2e;
    color: #cdd6f4;
    display: flex;
    align-items: center;
    justify-content: center;
    min-height: 100vh;
    padding: 1rem;
  }}
  .card {{
    background: #313244;
    border-radius: 12px;
    padding: 2.5rem;
    max-width: 420px;
    width: 100%;
    text-align: center;
    box-shadow: 0 4px 24px rgba(0, 0, 0, 0.3);
  }}
  .icon {{
    width: 48px;
    height: 48px;
    margin: 0 auto 1.5rem;
    background: {icon_bg};
    border-radius: 50%;
    display: flex;
    align-items: center;
    justify-content: center;
  }}
  .icon svg {{
    width: 24px;
    height: 24px;
    stroke: #1e1e2e;
    stroke-width: 3;
    fill: none;
  }}
  h1 {{
    font-size: 1.25rem;
    font-weight: 600;
    margin-bottom: 0.75rem;
    color: #cdd6f4;
  }}
  p {{
    font-size: 0.925rem;
    line-height: 1.5;
    color: #a6adc8;
  }}
  .brand {{
    margin-top: 1.5rem;
    font-size: 0.8rem;
    color: #585b70;
    letter-spacing: 0.05em;
  }}
</style>
</head>
<body>
<div class="card">
  <div class="icon">
    {icon_svg}
  </div>
  <h1>{title}</h1>
  <p>{message}</p>
  <div class="brand">agentZ</div>
</div>
</body>
</html>"#,
        title = title,
        message = message,
        icon_bg = icon_bg,
        icon_svg = icon_svg,
    )
}

fn html_escape(input: &str) -> String {
    let mut output = String::with_capacity(input.len());
    for ch in input.chars() {
        match ch {
            '&' => output.push_str("&amp;"),
            '<' => output.push_str("&lt;"),
            '>' => output.push_str("&gt;"),
            '"' => output.push_str("&quot;"),
            '\'' => output.push_str("&#x27;"),
            _ => output.push(ch),
        }
    }
    output
}

/// The success page Zed shows, in agentZ's name.
pub(crate) fn success_page() -> String {
    oauth_callback_page(
        "Authorization Successful",
        "You can close this tab and return to agentZ.",
        false,
    )
}

/// The failure page, for a callback that wasn't this sign-in's or whose exchange failed.
pub(crate) fn failure_page() -> String {
    oauth_callback_page(
        "Authorization Failed",
        "Something went wrong. Please try again from agentZ.",
        true,
    )
}
