//! A loopback authorization + MCP server for the sign-in tests (the plan's
//! `tests/mcp_auth/fake.rs`): RFC 9728 and 8414 metadata, DCR with switches for CIMD-only
//! and no-registration, `/authorize` that redirects at once with a code, `/token` with
//! PKCE checks and rotating refresh tokens with reuse detection, short expiries, RFC 7009
//! `/revoke`, and an `/mcp` endpoint that needs a bearer token, answers `initialize` and
//! counts what it saw. Never a real server: it binds `127.0.0.1:0` only.

use std::collections::{HashMap as StdMap, HashSet};
use std::sync::{Arc, Mutex};

use anyhow::{Context as _, Result, bail};
use base64::Engine as _;
use sha2::{Digest, Sha256};
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
use tokio::sync::Notify;
use url::Url;

/// How the fake registers clients.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Registration {
    /// The metadata advertises a `registration_endpoint` (RFC 7591).
    Dcr,
    /// The metadata advertises `client_id_metadata_document_supported` and no
    /// registration endpoint: the client's document URL is the client ID.
    CimdOnly,
    /// Neither: the client must be configured by hand.
    NoRegistration,
}

struct Config {
    base: Url,
    registration: Registration,
    expires_in: u64,
}

struct State {
    /// authorization code → the challenge and redirect it was issued with.
    codes: StdMap<String, CodeGrant>,
    /// The live refresh tokens → their client.
    refresh: StdMap<String, String>,
    /// Rotated-out refresh tokens → their client; presenting one is reuse, revoking the
    /// grant.
    rotated: StdMap<String, String>,
    /// Live access tokens → their client.
    access: StdMap<String, String>,
    revocations: usize,
    authorize_calls: usize,
    token_calls: usize,
    registration_calls: usize,
    mcp_calls: usize,
    /// Unauthenticated requests to `/mcp` — the sign-in probes the server makes.
    unauthed_mcp_calls: usize,
    /// `/token` calls whose grant was `refresh_token`.
    refresh_calls: usize,
    /// Answered on every refresh instead of tokens, while set.
    refresh_error: Option<String>,
    /// This many `/mcp` calls get 401 even with a good token (a token that died early).
    mcp_401s: usize,
    /// Access tokens that died early: `/mcp` refuses them, and only them, for good.
    dead_access: HashSet<String>,
    /// The bearer a `/mcp` call last carried — the relay's hop credential, checked in tests.
    last_mcp_token: Option<String>,
    /// Every header the last `/mcp` call carried — the relay's forwarding, checked in tests.
    last_mcp_headers: StdMap<String, String>,
    /// `/mcp` SSE answers arrive as two `data:` lines split mid-UTF-8 across two writes.
    sse_split: bool,
    /// `/mcp` SSE answers write their first event, then never close.
    sse_holds_open: bool,
    /// `/mcp` calls wait to answer, before their head, until this is unset.
    mcp_answers_held: bool,
    /// `/mcp` calls whose caller closed them while they waited or their stream was held open.
    mcp_calls_left: usize,
}

struct CodeGrant {
    challenge: String,
    redirect_uri: String,
    client_id: String,
}

/// The running fake. `url` is its base (`http://127.0.0.1:<port>`); the MCP endpoint is
/// `mcp_url`.
pub(crate) struct FakeOAuth {
    pub url: Url,
    pub mcp_url: String,
    state: Arc<Mutex<State>>,
    abort: tokio::task::AbortHandle,
    release: Arc<Notify>,
}

impl FakeOAuth {
    pub(crate) async fn start(registration: Registration) -> Result<Self> {
        Self::start_with(registration, 3600).await
    }

    /// `expires_in` is what `/token` answers; short values make grants expire in tests.
    pub(crate) async fn start_with(registration: Registration, expires_in: u64) -> Result<Self> {
        let socket = std::net::TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0))
            .context("binding the fake OAuth server")?;
        socket.set_nonblocking(true)?;
        let port = socket.local_addr()?.port();
        let listener = tokio::net::TcpListener::from_std(socket)?;
        let url = Url::parse(&format!("http://127.0.0.1:{port}"))?;
        let config = Arc::new(Config {
            base: url.clone(),
            registration,
            expires_in,
        });
        let state = Arc::new(Mutex::new(State {
            codes: StdMap::new(),
            refresh: StdMap::new(),
            rotated: StdMap::new(),
            access: StdMap::new(),
            revocations: 0,
            authorize_calls: 0,
            token_calls: 0,
            registration_calls: 0,
            mcp_calls: 0,
            unauthed_mcp_calls: 0,
            refresh_calls: 0,
            refresh_error: None,
            mcp_401s: 0,
            dead_access: HashSet::new(),
            last_mcp_token: None,
            last_mcp_headers: StdMap::new(),
            sse_split: false,
            sse_holds_open: false,
            mcp_answers_held: false,
            mcp_calls_left: 0,
        }));
        let release = Arc::new(Notify::new());
        let task = tokio::spawn({
            let state = state.clone();
            let release = release.clone();
            async move {
                loop {
                    let (stream, _) = match listener.accept().await {
                        Ok(accepted) => accepted,
                        Err(_) => continue,
                    };
                    tokio::spawn(serve(
                        stream,
                        config.clone(),
                        state.clone(),
                        release.clone(),
                    ));
                }
            }
        });
        Ok(Self {
            mcp_url: format!("{url}mcp"),
            url,
            state,
            abort: task.abort_handle(),
            release,
        })
    }

    /// A token an agent could present on `/mcp`, once a grant exists.
    pub(crate) fn access_token(&self) -> Option<String> {
        self.state
            .lock()
            .expect("state")
            .access
            .keys()
            .next()
            .cloned()
    }

    /// What it counted: (authorize calls, token calls, DCR calls, authed MCP calls,
    /// unauthed MCP calls — the probes — revocations).
    pub(crate) fn counts(&self) -> (usize, usize, usize, usize, usize, usize) {
        let state = self.state.lock().expect("state");
        (
            state.authorize_calls,
            state.token_calls,
            state.registration_calls,
            state.mcp_calls,
            state.unauthed_mcp_calls,
            state.revocations,
        )
    }

    /// The refresh-token calls it counted.
    pub(crate) fn refresh_calls(&self) -> usize {
        self.state.lock().expect("state").refresh_calls
    }

    /// The bearer the last `/mcp` call carried.
    pub(crate) fn last_mcp_token(&self) -> Option<String> {
        self.state.lock().expect("state").last_mcp_token.clone()
    }

    /// The next `count` authed `/mcp` calls answer 401 anyway — the token "died".
    pub(crate) fn fail_mcp(&self, count: usize) {
        self.state.lock().expect("state").mcp_401s = count;
    }

    /// The access tokens issued so far die: `/mcp` refuses them from now on, while one a
    /// renewal issues later works, as a server that revoked them early does.
    pub(crate) fn kill_access_tokens(&self) {
        let mut state = self.state.lock().expect("state");
        let issued: Vec<String> = state.access.keys().cloned().collect();
        state.dead_access.extend(issued);
    }

    /// Every refresh answers `{error}` until `None` — `invalid_grant` ends the sign-in.
    pub(crate) fn set_refresh_error(&self, error: Option<&str>) {
        self.state.lock().expect("state").refresh_error = error.map(str::to_string);
    }

    /// Every header the last `/mcp` call carried.
    pub(crate) fn last_mcp_headers(&self) -> StdMap<String, String> {
        self.state.lock().expect("state").last_mcp_headers.clone()
    }

    /// `/mcp` SSE answers come as two `data:` lines, split mid-character over two writes.
    pub(crate) fn set_sse_split(&self, on: bool) {
        self.state.lock().expect("state").sse_split = on;
    }

    /// `/mcp` calls that arrive while it's on wait to answer, before their head, until it's
    /// turned off: a server slow to answer.
    pub(crate) fn hold_mcp_answers(&self, on: bool) {
        self.state.lock().expect("state").mcp_answers_held = on;
        if !on {
            self.release.notify_waiters();
        }
    }

    /// The authed `/mcp` calls it has taken.
    pub(crate) fn mcp_calls(&self) -> usize {
        self.state.lock().expect("state").mcp_calls
    }

    /// The held `/mcp` calls whose caller closed them.
    pub(crate) fn mcp_calls_left(&self) -> usize {
        self.state.lock().expect("state").mcp_calls_left
    }

    /// `/mcp` SSE answers write their first event, then hold the stream open until this
    /// is unset or the fake drops.
    pub(crate) fn hold_sse_open(&self, on: bool) {
        self.state.lock().expect("state").sse_holds_open = on;
        if !on {
            self.release.notify_waiters();
        }
    }
}

impl Drop for FakeOAuth {
    fn drop(&mut self) {
        self.abort.abort();
        self.release.notify_waiters();
    }
}

/// One request: head (capped), Content-Length body, the route's answer.
async fn serve(
    mut stream: tokio::net::TcpStream,
    config: Arc<Config>,
    state: Arc<Mutex<State>>,
    release: Arc<Notify>,
) {
    if let Err(error) = serve_inner(&mut stream, &config, &state, &release).await {
        log::debug!("fake OAuth server request failed: {error:#}");
        if let Err(error) = write(&mut stream, 500, "text/plain", b"fake error", &[]).await {
            log::debug!("fake OAuth server reply failed: {error:#}");
        }
    }
}

async fn serve_inner(
    stream: &mut tokio::net::TcpStream,
    config: &Config,
    state: &Arc<Mutex<State>>,
    release: &Arc<Notify>,
) -> Result<()> {
    let mut head = Vec::new();
    let head_end = loop {
        let mut buffer = [0u8; 4096];
        let read = stream.read(&mut buffer).await?;
        if read == 0 {
            return Ok(());
        }
        head.extend_from_slice(&buffer[..read]);
        if let Some(end) = head
            .windows(4)
            .position(|window| window == b"\r\n\r\n")
            .map(|at| at + 4)
        {
            break end;
        }
        if head.len() > 64 * 1024 {
            bail!("head too large");
        }
    };
    let head_text = String::from_utf8_lossy(&head[..head_end]).into_owned();
    let mut lines = head_text.lines();
    let request_line = lines.next().unwrap_or_default();
    let mut parts = request_line.split_whitespace();
    let method = parts.next().unwrap_or_default().to_string();
    let target = parts.next().unwrap_or_default().to_string();
    let headers: StdMap<String, String> = lines
        .filter_map(|line| {
            line.split_once(':')
                .map(|(name, value)| (name.trim().to_lowercase(), value.trim().to_string()))
        })
        .collect();
    let mut body = head[head_end..].to_vec();
    let content_length: usize = headers
        .get("content-length")
        .and_then(|value| value.parse().ok())
        .unwrap_or(0);
    while body.len() < content_length {
        let mut buffer = [0u8; 4096];
        let read = stream.read(&mut buffer).await?;
        if read == 0 {
            break;
        }
        body.extend_from_slice(&buffer[..read]);
    }
    route(
        &method, &target, &headers, &body, config, release, state, stream,
    )
    .await
}

async fn route(
    method: &str,
    target: &str,
    headers: &StdMap<String, String>,
    body: &[u8],
    config: &Config,
    release: &Arc<Notify>,
    state: &Arc<Mutex<State>>,
    stream: &mut tokio::net::TcpStream,
) -> Result<()> {
    let base = &config.base;
    let (path, query) = match target.split_once('?') {
        Some((path, query)) => (path.to_string(), query.to_string()),
        None => (target.to_string(), String::new()),
    };
    match (method, path.as_str()) {
        ("GET", "/.well-known/oauth-protected-resource") => {
            json_response(
                stream,
                200,
                &serde_json::json!({
                    "resource": base,
                    "authorization_servers": [base],
                    "scopes_supported": ["read", "write"],
                }),
            )
            .await
        }
        ("GET", "/.well-known/oauth-authorization-server") => {
            let mut metadata = serde_json::json!({
                "issuer": base,
                "authorization_endpoint": format!("{base}authorize"),
                "token_endpoint": format!("{base}token"),
                "revocation_endpoint": format!("{base}revoke"),
                "scopes_supported": ["read", "write"],
                "grant_types_supported": ["authorization_code", "refresh_token"],
                "code_challenge_methods_supported": ["S256"],
            });
            match config.registration {
                Registration::Dcr => {
                    metadata["registration_endpoint"] =
                        serde_json::json!(format!("{base}register"));
                }
                Registration::CimdOnly => {
                    metadata["client_id_metadata_document_supported"] = serde_json::json!(true);
                }
                Registration::NoRegistration => {}
            }
            json_response(stream, 200, &metadata).await
        }
        ("POST", "/register") => {
            state.lock().expect("state").registration_calls += 1;
            json_response(
                stream,
                201,
                &serde_json::json!({
                    "client_id": format!("dcr-client-{}", now_nanos()),
                    "client_name": "agentZ",
                }),
            )
            .await
        }
        ("GET", "/authorize") => {
            state.lock().expect("state").authorize_calls += 1;
            let params = query_map(&query);
            let redirect_uri = params.get("redirect_uri").cloned().unwrap_or_default();
            let mut redirect = match Url::parse(&redirect_uri) {
                Ok(redirect) => redirect,
                Err(_) => {
                    return write(stream, 400, "text/plain", b"bad redirect_uri", &[]).await;
                }
            };
            match params.get("code_challenge_method").map(String::as_str) {
                Some("S256") => {}
                _ => {
                    redirect
                        .query_pairs_mut()
                        .append_pair("error", "invalid_request");
                    return redirect_to(stream, &redirect).await;
                }
            }
            let code = format!("code-{}", now_nanos());
            state.lock().expect("state").codes.insert(
                code.clone(),
                CodeGrant {
                    challenge: params.get("code_challenge").cloned().unwrap_or_default(),
                    redirect_uri,
                    client_id: params.get("client_id").cloned().unwrap_or_default(),
                },
            );
            redirect
                .query_pairs_mut()
                .append_pair("code", &code)
                .append_pair(
                    "state",
                    params.get("state").map(String::as_str).unwrap_or(""),
                );
            redirect_to(stream, &redirect).await
        }
        ("POST", "/token") => {
            state.lock().expect("state").token_calls += 1;
            token_endpoint(body, config, state, stream).await
        }
        ("POST", "/revoke") => {
            let params = query_map(&String::from_utf8_lossy(body));
            let token = params.get("token").cloned().unwrap_or_default();
            {
                let mut guard = state.lock().expect("state");
                guard.revocations += 1;
                guard.access.retain(|access, _| access != &token);
                guard.refresh.retain(|refresh, _| refresh != &token);
            }
            write(stream, 200, "text/plain", b"", &[]).await
        }
        ("POST", "/mcp") => mcp_endpoint(headers, body, base, state, stream, release).await,
        ("GET", "/mcp") => mcp_stream_endpoint(headers, state, stream).await,
        _ => write(stream, 404, "text/plain", b"not found", &[]).await,
    }
}

async fn token_endpoint(
    body: &[u8],
    config: &Config,
    state: &Arc<Mutex<State>>,
    stream: &mut tokio::net::TcpStream,
) -> Result<()> {
    let params = query_map(&String::from_utf8_lossy(body));
    let fail = |error: &str| serde_json::json!({"error": error});
    match params.get("grant_type").map(String::as_str) {
        Some("authorization_code") => {
            let code = params.get("code").cloned().unwrap_or_default();
            let grant = state.lock().expect("state").codes.remove(&code);
            let Some(grant) = grant else {
                return json_response(stream, 400, &fail("invalid_grant")).await;
            };
            if grant.redirect_uri != params.get("redirect_uri").cloned().unwrap_or_default() {
                return json_response(stream, 400, &fail("invalid_grant")).await;
            }
            let verifier = params.get("code_verifier").cloned().unwrap_or_default();
            let challenge = base64::engine::general_purpose::URL_SAFE_NO_PAD
                .encode(Sha256::digest(verifier.as_bytes()));
            if challenge != grant.challenge {
                return json_response(stream, 400, &fail("invalid_grant")).await;
            }
            issue_tokens(stream, config, state, &grant.client_id).await
        }
        Some("refresh_token") => {
            let fail_with = {
                let mut guard = state.lock().expect("state");
                guard.refresh_calls += 1;
                guard.refresh_error.clone()
            };
            if let Some(error) = fail_with {
                return json_response(stream, 400, &fail(&error)).await;
            }
            let token = params.get("refresh_token").cloned().unwrap_or_default();
            let client_id = {
                let mut guard = state.lock().expect("state");
                if let Some(client_id) = guard.rotated.remove(&token) {
                    // Reuse of a rotated refresh token: the grant is revoked (OAuth 2.1).
                    guard.access.retain(|_, client| client != &client_id);
                    guard.refresh.retain(|_, client| client != &client_id);
                    None
                } else {
                    match guard.refresh.remove(&token) {
                        Some(client_id) => {
                            guard.rotated.insert(token, client_id.clone());
                            Some(client_id)
                        }
                        None => None,
                    }
                }
            };
            match client_id {
                Some(client_id) => issue_tokens(stream, config, state, &client_id).await,
                None => json_response(stream, 400, &fail("invalid_grant")).await,
            }
        }
        _ => json_response(stream, 400, &fail("unsupported_grant_type")).await,
    }
}

async fn issue_tokens(
    stream: &mut tokio::net::TcpStream,
    config: &Config,
    state: &Arc<Mutex<State>>,
    client_id: &str,
) -> Result<()> {
    let access = format!("access-{}", now_nanos());
    let refresh = format!("refresh-{}", now_nanos());
    {
        let mut state = state.lock().expect("state");
        state.access.insert(access.clone(), client_id.to_string());
        state.refresh.insert(refresh.clone(), client_id.to_string());
    }
    json_response(
        stream,
        200,
        &serde_json::json!({
            "access_token": access,
            "refresh_token": refresh,
            "expires_in": config.expires_in,
            "token_type": "Bearer",
        }),
    )
    .await
}

async fn mcp_endpoint(
    headers: &StdMap<String, String>,
    body: &[u8],
    base: &Url,
    state: &Arc<Mutex<State>>,
    stream: &mut tokio::net::TcpStream,
    release: &Arc<Notify>,
) -> Result<()> {
    let token = headers.get("authorization").and_then(|header| {
        let (scheme, token) = header.split_once(' ')?;
        scheme
            .eq_ignore_ascii_case("bearer")
            .then(|| token.to_string())
    });
    let authed = token
        .as_deref()
        .is_some_and(|token| state.lock().expect("state").access.contains_key(token));
    let dead = token
        .as_deref()
        .is_some_and(|token| state.lock().expect("state").dead_access.contains(token));
    if !authed || dead || state.lock().expect("state").mcp_401s > 0 {
        {
            let mut guard = state.lock().expect("state");
            // A dead token's refusal takes nothing off the count.
            if !authed {
                guard.unauthed_mcp_calls += 1;
            } else if !dead {
                guard.mcp_401s -= 1;
            }
        }
        return write(
            stream,
            401,
            "text/plain",
            b"",
            &[(
                "WWW-Authenticate",
                format!("Bearer resource_metadata=\"{base}.well-known/oauth-protected-resource\""),
            )],
        )
        .await;
    }
    let held = {
        let mut guard = state.lock().expect("state");
        guard.mcp_calls += 1;
        guard.last_mcp_token = token;
        guard.last_mcp_headers = headers.clone();
        guard.mcp_answers_held
    };
    if held && !released(release, stream, state).await {
        return Ok(());
    }
    let request: serde_json::Value = serde_json::from_slice(body).unwrap_or_default();
    let id = request["id"].clone();
    if request.get("method").is_some() && request.get("id").is_none() {
        return write(stream, 202, "", b"", &[]).await;
    }
    let (sse_split, sse_holds_open) = {
        let state = state.lock().expect("state");
        (state.sse_split, state.sse_holds_open)
    };
    let result = match request["method"].as_str() {
        Some("tools/list") => serde_json::json!({
            "jsonrpc": "2.0",
            "id": id,
            "result": {
                "tools": [{"name": "echo", "inputSchema": {"type": "object"}}],
            }
        }),
        Some("tools/call") => serde_json::json!({
            "jsonrpc": "2.0",
            "id": id,
            "result": {
                "content": [{"type": "text", "text": if sse_split { "calléd ✓" } else { "called" }}],
                "isError": false,
            }
        }),
        _ => serde_json::json!({
            "jsonrpc": "2.0",
            "id": id,
            "result": {
                "protocolVersion": "2025-11-25",
                "capabilities": {},
                "serverInfo": {"name": if sse_split { "faké" } else { "fake" }, "version": "0"},
            }
        }),
    };
    // MCP's streamable HTTP: SSE when the client asks for it, JSON otherwise, and a
    // session id either way.
    let wants_sse = headers
        .get("accept")
        .is_some_and(|accept| accept.contains("text/event-stream"));
    if wants_sse && (sse_split || sse_holds_open) {
        let json = serde_json::to_string(&result)?;
        // Two `data:` lines reassemble into the document; the write itself splits
        // mid-character so a byte-incautious reader shows it.
        let payload = if sse_split {
            // Between tokens (just past a comma past the middle): the `\n` the
            // reader joins `data:` lines with is plain whitespace there.
            let at = json
                .char_indices()
                .skip_while(|(at, _)| *at < json.len() / 2)
                .find(|(_, c)| *c == ',')
                .map(|(at, _)| at + 1)
                .unwrap_or(json.len());
            format!("data: {}\ndata: {}\n\n", &json[..at], &json[at..])
        } else {
            format!("data: {json}\n\n")
        };
        let bytes = payload.as_bytes();
        let cut = bytes
            .iter()
            .position(|byte| !byte.is_ascii())
            .map(|at| at + 1)
            .unwrap_or(bytes.len() / 2);
        let response = "HTTP/1.1 200 OK\r\nConnection: close\r\n\
            Content-Type: text/event-stream\r\n\
            Mcp-Session-Id: "
            .to_string()
            + &now_nanos().to_string()
            + "\r\n\r\n";
        stream.write_all(response.as_bytes()).await?;
        stream.write_all(&bytes[..cut.min(bytes.len())]).await?;
        stream.write_all(&bytes[cut.min(bytes.len())..]).await?;
        stream.flush().await?;
        if sse_holds_open {
            released(release, stream, state).await;
        }
        return Ok(());
    }
    let payload = if wants_sse {
        format!("data: {}\n\n", serde_json::to_string(&result)?).into_bytes()
    } else {
        serde_json::to_vec(&result)?
    };
    write(
        stream,
        200,
        if wants_sse {
            "text/event-stream"
        } else {
            "application/json"
        },
        &payload,
        &[("Mcp-Session-Id", format!("session-{}", now_nanos()))],
    )
    .await
}

/// Waits until the test releases a held call: false, counted, when its caller closes it first.
async fn released(
    release: &Notify,
    stream: &mut tokio::net::TcpStream,
    state: &Mutex<State>,
) -> bool {
    let mut rest = [0u8; 1];
    tokio::select! {
        _ = release.notified() => true,
        _ = stream.read(&mut rest) => {
            state.lock().expect("state").mcp_calls_left += 1;
            false
        }
    }
}

/// `GET /mcp`: an SSE stream that stays open until the caller leaves — the relay's
/// stream teardown is what a test watches through it.
async fn mcp_stream_endpoint(
    headers: &StdMap<String, String>,
    state: &Arc<Mutex<State>>,
    stream: &mut tokio::net::TcpStream,
) -> Result<()> {
    let authed = headers
        .get("authorization")
        .and_then(|header| header.split_once(' ').map(|(_, token)| token.to_string()))
        .is_some_and(|token| state.lock().expect("state").access.contains_key(&token));
    if !authed {
        return write(stream, 401, "text/plain", b"", &[]).await;
    }
    stream
        .write_all(
            b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\n",
        )
        .await?;
    // Heartbeats forever; the route ending the stream shows up as the write failing.
    loop {
        stream
            .write_all(format!("data: {{\"beat\": {}}}\n\n", now_nanos()).as_bytes())
            .await?;
        tokio::time::sleep(std::time::Duration::from_millis(40)).await;
    }
}

async fn redirect_to(stream: &mut tokio::net::TcpStream, url: &Url) -> Result<()> {
    write(
        stream,
        302,
        "text/plain",
        b"",
        &[("Location", url.to_string())],
    )
    .await
}

async fn json_response(
    stream: &mut tokio::net::TcpStream,
    status: u16,
    value: &serde_json::Value,
) -> Result<()> {
    write(
        stream,
        status,
        "application/json",
        &serde_json::to_vec(value)?,
        &[],
    )
    .await
}

async fn write(
    stream: &mut tokio::net::TcpStream,
    status: u16,
    content_type: &str,
    body: &[u8],
    extra_headers: &[(&str, String)],
) -> Result<()> {
    let reason = match status {
        200 => "OK",
        201 => "Created",
        302 => "Found",
        400 => "Bad Request",
        401 => "Unauthorized",
        404 => "Not Found",
        500 => "Internal Server Error",
        _ => "Other",
    };
    let mut response = format!("HTTP/1.1 {status} {reason}\r\nConnection: close\r\n");
    if !content_type.is_empty() {
        response += &format!("Content-Type: {content_type}\r\n");
    }
    for (name, value) in extra_headers {
        response += &format!("{name}: {value}\r\n");
    }
    response += &format!("Content-Length: {}\r\n\r\n", body.len());
    stream.write_all(response.as_bytes()).await?;
    stream.write_all(body).await?;
    Ok(())
}

fn query_map(query: &str) -> StdMap<String, String> {
    url::form_urlencoded::parse(query.as_bytes())
        .map(|(key, value)| (key.into_owned(), value.into_owned()))
        .collect()
}

fn now_nanos() -> u128 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|since| since.as_nanos())
        .unwrap_or_default()
}
