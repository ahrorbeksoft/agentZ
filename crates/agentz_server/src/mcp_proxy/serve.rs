//! `/mcp/up/<name>` on the pages server: the agent's request is checked against its
//! session (credential, route, session-id ownership — [`Server::mcp_proxy_route`]), then
//! forwarded verbatim to the upstream server with the machine's own credential traded in
//! through [`Server::mcp_access`]. Bodies stream both ways (`Connection: close`), so an
//! SSE `GET` stays open until the upstream ends it or the route does. Nothing of what
//! passes through — bodies, headers, tokens — is ever logged.

use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context as _, Result};
use futures::AsyncReadExt as _;
use futures::channel::{mpsc, oneshot};
use http_client::{AsyncBody, HttpClient, HttpRequestExt as _, RedirectPolicy, Request};
use tokio::io::{AsyncBufReadExt as _, AsyncReadExt as _, AsyncWriteExt as _, BufReader};
use tokio::net::tcp::{OwnedReadHalf, OwnedWriteHalf};
use tokio::sync::watch;

use crate::server::{Input, Server};

/// MCP bodies are capped well above what a tool call carries.
const MAX_BODY: usize = 8 * 1024 * 1024;
/// A chunk line bigger than this is no chunk line.
const MAX_CHUNK_LINE: usize = 32;
/// A grant's access token is renewed this far ahead of its expiry, so a request never
/// leaves on a token that's about to die.
const RENEW_WITHIN: Duration = Duration::from_secs(60);

/// Request headers the agent may send upstream (`Mcp-Session-Id` reaches it only once
/// the route owns it — it's checked, then put back).
fn forwarded(name: &str) -> bool {
    name.eq_ignore_ascii_case("accept")
        || name.eq_ignore_ascii_case("content-type")
        || name.eq_ignore_ascii_case("last-event-id")
        || (name
            .get(..4)
            .is_some_and(|prefix| prefix.eq_ignore_ascii_case("mcp-"))
            && !name.eq_ignore_ascii_case("mcp-session-id"))
}

/// Response headers the upstream may send the agent.
fn kept(name: &str) -> bool {
    name.eq_ignore_ascii_case("content-type")
        || name
            .get(..4)
            .is_some_and(|prefix| prefix.eq_ignore_ascii_case("mcp-"))
}

/// Runs `work` on the server actor and awaits its answer. Every auth and policy check
/// happens there, where `mcp_servers`, the grants and the sessions live.
async fn ask<T: Send + 'static>(
    inputs: &mpsc::UnboundedSender<Input>,
    work: impl FnOnce(&mut Server) -> T + Send + 'static,
) -> Result<T> {
    let (answer, receive) = oneshot::channel();
    inputs
        .unbounded_send(Input::Run(Box::new(move |server| {
            if answer.send(work(server)).is_err() {
                // The request's task went away mid-check; nothing to tell it.
                log::debug!("an mcp relay answer went nowhere");
            }
        })))
        .map_err(|_| anyhow::anyhow!("the server is down"))?;
    receive.await.context("the server is down")
}

pub(crate) async fn serve(
    mut reader: BufReader<OwnedReadHalf>,
    mut writing: OwnedWriteHalf,
    head: &str,
    inputs: &mpsc::UnboundedSender<Input>,
) -> Result<()> {
    let mut lines = head.lines();
    let request_line = lines.next().context("an empty request")?;
    let mut parts = request_line.split_whitespace();
    let method = parts.next().context("a request without a method")?;
    let target = parts.next().context("a request without a path")?;
    let headers: Vec<(String, String)> = lines
        .filter_map(|line| {
            line.split_once(':')
                .map(|(name, value)| (name.trim().to_string(), value.trim().to_string()))
        })
        .collect();
    let header = |wanted: &str| {
        headers
            .iter()
            .filter(|(name, _)| name.eq_ignore_ascii_case(wanted))
            .map(|(_, value)| value.as_str())
            .collect::<Vec<_>>()
    };
    // What the client may still owe the socket — a refusal before the body is read has
    // to drink it, or the client's own write turns the answer into a reset.
    let content_lengths = header("content-length");
    if content_lengths.len() > 1 {
        return refuse(
            &mut reader,
            &mut writing,
            400,
            "Ambiguous Content-Length.",
            Pending::None,
        )
        .await;
    }
    let chunked = header("transfer-encoding")
        .iter()
        .any(|value| value.eq_ignore_ascii_case("chunked"));
    if chunked && !content_lengths.is_empty() {
        return refuse(
            &mut reader,
            &mut writing,
            400,
            "A chunked body takes no Content-Length.",
            Pending::None,
        )
        .await;
    }
    let length = match content_lengths.first() {
        Some(value) => match value.parse::<usize>() {
            Ok(length) => length,
            Err(_) => {
                return refuse(
                    &mut reader,
                    &mut writing,
                    400,
                    "A bad Content-Length.",
                    Pending::None,
                )
                .await;
            }
        },
        None => 0,
    };
    let mut pending = if chunked {
        Pending::Chunked
    } else {
        Pending::Length(length)
    };

    // A page's script mustn't speak here: browsers set Origin on fetches, agents don't.
    if !header("origin").is_empty() {
        return refuse(
            &mut reader,
            &mut writing,
            403,
            "Origins don't reach the relay.",
            pending,
        )
        .await;
    }
    if !matches!(method, "POST" | "GET" | "DELETE") {
        return refuse(
            &mut reader,
            &mut writing,
            405,
            "Method Not Allowed",
            pending,
        )
        .await;
    }
    let path = target.split('?').next().unwrap_or(target);
    let name = decode(path.trim_start_matches("/mcp/up/").trim_end_matches('/'));
    if name.is_empty() || name.contains('/') {
        return refuse(
            &mut reader,
            &mut writing,
            404,
            "No such MCP server.",
            pending,
        )
        .await;
    }
    let bearer = match header("authorization").as_slice() {
        [value] => value
            .strip_prefix("Bearer ")
            .filter(|token| !token.is_empty())
            .map(str::to_string),
        _ => None,
    };
    let Some(bearer) = bearer else {
        return refuse(
            &mut reader,
            &mut writing,
            401,
            "The session credential is missing.",
            pending,
        )
        .await;
    };
    let session_ids = header("mcp-session-id");
    if session_ids.len() > 1 {
        return refuse(
            &mut reader,
            &mut writing,
            400,
            "One Mcp-Session-Id only.",
            pending,
        )
        .await;
    }
    let session_id = session_ids.first().map(|value| (*value).to_string());

    let routed = match ask(inputs, {
        let name = name.clone();
        let bearer = bearer.clone();
        let session_id = session_id.clone();
        move |server| server.mcp_proxy_route(&bearer, &name, session_id.as_deref())
    })
    .await?
    {
        Ok(routed) => routed,
        Err((status, message)) => {
            return refuse(&mut reader, &mut writing, status, message, pending).await;
        }
    };

    // The body, capped: chunked or a declared length.
    let body = match read_body(&mut reader, length, chunked).await {
        Ok(body) => body,
        Err((status, message)) => {
            return refuse(&mut reader, &mut writing, status, message, pending).await;
        }
    };
    pending = Pending::None;
    if method != "POST" && !body.is_empty() {
        return refuse(
            &mut reader,
            &mut writing,
            400,
            "Only POSTs carry a body.",
            pending,
        )
        .await;
    }
    let request_id = serde_json::from_slice::<serde_json::Value>(&body)
        .ok()
        .and_then(|message| message.get("id").cloned());

    // The route was taken before the body read; make sure it still stands.
    if !still_routed(inputs, &bearer, &name, session_id.as_deref(), &routed).await? {
        return route_gone(&mut reader, &mut writing).await;
    }

    // The machine's credential for the hop upstream: a signed-in server takes its grant's
    // access token (renewed by the actor when it's due), a configured Authorization goes as
    // configured, and a public server takes none.
    let mut token = if routed.takes_sign_in {
        match access(inputs, &name, &routed.url, None).await? {
            Access::Token(token) => Some(token),
            Access::Anonymous => None,
            Access::Later => {
                return mcp_error(
                    &mut writing,
                    503,
                    &request_id,
                    &name,
                    "its sign-in is being renewed; try again",
                )
                .await;
            }
            Access::Gone => {
                return sign_in_ended(
                    inputs,
                    &mut writing,
                    routed.thread_id,
                    &request_id,
                    &name,
                    None,
                )
                .await;
            }
        }
    } else {
        routed.authorization.clone()
    };

    // The token fetch can outlive the route; make sure it still stands before sending.
    if !still_routed(inputs, &bearer, &name, session_id.as_deref(), &routed).await? {
        return route_gone(&mut reader, &mut writing).await;
    }
    let mut ended = routed.streams.clone();
    for attempt in 0..2 {
        let mut builder = Request::builder()
            .method(method)
            .uri(routed.url.as_str())
            .follow_redirects(RedirectPolicy::NoFollow)
            .header("Connection", "close");
        for (header_name, value) in &headers {
            if forwarded(header_name) {
                builder = builder.header(header_name.as_str(), value.as_str());
            }
        }
        for (header_name, value) in &routed.headers {
            builder = builder.header(header_name.as_str(), value.as_str());
        }
        if let Some(session_id) = &session_id {
            builder = builder.header("Mcp-Session-Id", session_id.as_str());
        }
        if let Some(token) = &token {
            // The grant's token goes as `Bearer`; a configured Authorization is already
            // a complete header value.
            let value = if routed.takes_sign_in {
                format!("Bearer {token}")
            } else {
                token.clone()
            };
            builder = builder.header("Authorization", value);
        }
        let request = builder.body(AsyncBody::from(body.clone()))?;
        let sent = tokio::select! {
            sent = routed.http_client.send(request) => sent,
            _ = ended.changed() => {
                // The sign-in changed or ended (another call's token was refused, say)
                // before upstream answered: the agent is told to try again, which meets
                // whatever stands now, rather than finding its connection closed with no
                // answer at all.
                return mcp_error(
                    &mut writing,
                    503,
                    &request_id,
                    &name,
                    "its sign-in changed while the call was on its way; try again",
                )
                .await;
            }
            // Dropping the request upstream is how the call is cancelled there.
            () = hung_up(&mut reader) => return Ok(()),
        };
        let mut response = match sent {
            Ok(response) => response,
            Err(_) => {
                return refuse(
                    &mut reader,
                    &mut writing,
                    502,
                    "The server couldn't be reached.",
                    pending,
                )
                .await;
            }
        };
        let status = response.status().as_u16();
        // A signed-in server answering 401 renews and retries once; the dead sign-in ends
        // (the row is marked through `mcp_sign_in_ended`) with an error naming the server,
        // never upstream's body. A configured-header server just passes the 401 through.
        if status == 401 && routed.takes_sign_in {
            if attempt == 0
                && let Some(rejected) = token.take()
            {
                match access(inputs, &name, &routed.url, Some(rejected)).await? {
                    Access::Token(new) => {
                        token = Some(new);
                        if !still_routed(inputs, &bearer, &name, session_id.as_deref(), &routed)
                            .await?
                        {
                            return route_gone(&mut reader, &mut writing).await;
                        }
                        continue;
                    }
                    Access::Later => {
                        return mcp_error(
                            &mut writing,
                            503,
                            &request_id,
                            &name,
                            "its sign-in is being renewed; try again",
                        )
                        .await;
                    }
                    Access::Anonymous | Access::Gone => {
                        return sign_in_ended(
                            inputs,
                            &mut writing,
                            routed.thread_id,
                            &request_id,
                            &name,
                            None,
                        )
                        .await;
                    }
                }
            }
            return sign_in_ended(
                inputs,
                &mut writing,
                routed.thread_id,
                &request_id,
                &name,
                token.clone(),
            )
            .await;
        }
        if (300..400).contains(&status) {
            return refuse(
                &mut reader,
                &mut writing,
                502,
                "The server tried to redirect.",
                pending,
            )
            .await;
        }
        // A session id issued on a good answer is this route's to hand back, claimed on the
        // actor before the head goes out so a fast follow-up already owns it.
        if status < 300
            && let Some(issued) = response
                .headers()
                .get("mcp-session-id")
                .and_then(|value| value.to_str().ok())
                .map(str::to_string)
        {
            let claim_bearer = bearer.clone();
            let claim_name = name.clone();
            ask(inputs, move |server| {
                server.mcp_proxy_claim(&claim_bearer, &claim_name, issued)
            })
            .await?;
        }
        // The head, then the body as it comes — an SSE GET can stay open indefinitely, and
        // `ended` (the route dropping or its streams ending) closes it.
        let mut reply = format!(
            "HTTP/1.1 {status} {}\r\nCache-Control: no-store, no-transform\r\nConnection: close\r\n",
            response.status().canonical_reason().unwrap_or("OK")
        );
        for (header_name, value) in response.headers() {
            if kept(header_name.as_str())
                && let Ok(value) = value.to_str()
            {
                reply.push_str(&format!("{header_name}: {value}\r\n"));
            }
        }
        reply.push_str("\r\n");
        writing.write_all(reply.as_bytes()).await?;
        let mut chunk = vec![0u8; 64 * 1024];
        loop {
            let read = tokio::select! {
                read = response.body_mut().read(&mut chunk) => read?,
                _ = ended.changed() => return Ok(()),
                () = hung_up(&mut reader) => return Ok(()),
            };
            if read == 0 {
                break;
            }
            writing.write_all(&chunk[..read]).await?;
        }
        if method == "DELETE"
            && status < 300
            && let Some(session_id) = session_id
        {
            let drop_bearer = bearer.clone();
            let drop_name = name.clone();
            ask(inputs, move |server| {
                server.mcp_proxy_drop(&drop_bearer, &drop_name, &session_id)
            })
            .await?;
        }
        return Ok(());
    }
    unreachable!("a retried 401 answers before looping again")
}

/// Waits for the agent to close its request, which is how it cancels one. Bytes it sends after
/// the request mean it's still there: they're left unread, and nothing more is watched for.
async fn hung_up(reader: &mut BufReader<OwnedReadHalf>) {
    if let Ok(more) = reader.fill_buf().await
        && !more.is_empty()
    {
        std::future::pending::<()>().await;
    }
}

/// The route changed under a request whose body was read: it's answered, never left
/// with its connection closed.
async fn route_gone(
    reader: &mut BufReader<OwnedReadHalf>,
    writing: &mut OwnedWriteHalf,
) -> Result<()> {
    refuse(
        reader,
        writing,
        404,
        "That MCP server isn't given to this session anymore.",
        Pending::None,
    )
    .await
}

/// Asks the actor whether `bearer`'s route for `name` still resolves to the same
/// upstream the request was routed to — the config, the sign-in, or the session itself
/// may have changed while the body was read or a token was fetched.
async fn still_routed(
    inputs: &mpsc::UnboundedSender<Input>,
    bearer: &str,
    name: &str,
    session_id: Option<&str>,
    routed: &Routed,
) -> Result<bool> {
    let bearer = bearer.to_string();
    let name = name.to_string();
    let session_id = session_id.map(str::to_string);
    let url = routed.url.clone();
    let headers = routed.headers.clone();
    let authorization = routed.authorization.clone();
    ask(inputs, move |server| {
        server
            .mcp_proxy_route(&bearer, &name, session_id.as_deref())
            .ok()
            .is_some_and(|current| {
                current.url == url
                    && current.headers == headers
                    && current.authorization == authorization
            })
    })
    .await
}

/// The access decision for a hop: the actor holds the grant and its renewal, so this is
/// an `Input` like `ask`, except the answer can come after an async refresh.
async fn access(
    inputs: &mpsc::UnboundedSender<Input>,
    name: &str,
    url: &str,
    rejected: Option<String>,
) -> Result<Access> {
    let name = name.to_string();
    let url = url.to_string();
    let (answer, receive) = oneshot::channel();
    inputs
        .unbounded_send(Input::Run(Box::new(move |server| {
            server.mcp_access(name, url, RENEW_WITHIN, rejected, answer);
        })))
        .map_err(|_| anyhow::anyhow!("the server is down"))?;
    receive.await.context("the server is down")
}

/// A sign-in is over: the row goes Needs/Expired (and the route's streams end) through
/// the actor, and the agent gets an MCP error naming the server, not upstream's body.
async fn sign_in_ended(
    inputs: &mpsc::UnboundedSender<Input>,
    writing: &mut OwnedWriteHalf,
    thread_id: projects::ThreadId,
    request_id: &Option<serde_json::Value>,
    name: &str,
    rejected: Option<String>,
) -> Result<()> {
    let ended_name = name.to_string();
    ask(inputs, move |server| {
        server.mcp_sign_in_ended(thread_id, &ended_name, rejected.as_deref())
    })
    .await?;
    mcp_error(
        writing,
        401,
        request_id,
        name,
        "agentZ's sign-in to it has ended — sign in again, then try again",
    )
    .await
}

/// How the refused request's body still stands: what the socket hasn't given us yet.
#[derive(Clone, Copy)]
enum Pending {
    /// Nothing (or nothing known) is owed.
    None,
    /// This many declared bytes.
    Length(usize),
    /// A chunk stream, still mid-body.
    Chunked,
}

/// A plain HTTP answer for rejections before a request even reaches the server. The
/// body the client may still be writing is drunk afterwards — closing over its write
/// turns the refusal into a reset before it can be read — bounded and timed so a lying
/// `Content-Length` can't pin the connection.
async fn refuse(
    reader: &mut BufReader<OwnedReadHalf>,
    writing: &mut OwnedWriteHalf,
    status: u16,
    message: &str,
    pending: Pending,
) -> Result<()> {
    /// The most a refusal waits to drink.
    const DRAIN_TIME: Duration = Duration::from_secs(5);
    let reason = match status {
        400 => "Bad Request",
        401 => "Unauthorized",
        403 => "Forbidden",
        404 => "Not Found",
        405 => "Method Not Allowed",
        413 => "Content Too Large",
        _ => "Error",
    };
    let reply = format!(
        "HTTP/1.1 {status} {reason}\r\nContent-Type: text/plain\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{message}",
        message.len()
    );
    writing.write_all(reply.as_bytes()).await?;
    writing.shutdown().await.ok();
    tokio::time::timeout(DRAIN_TIME, drain(reader, pending))
        .await
        .ok();
    Ok(())
}

/// Whatever the request still owes the socket, discarded — chunked stream or declared
/// length — so the refusal's close isn't answered with a reset.
async fn drain(reader: &mut BufReader<OwnedReadHalf>, pending: Pending) {
    /// The most a refusal drinks.
    const DRAIN_LIMIT: usize = 64 * 1024 * 1024;
    match pending {
        Pending::None => {}
        Pending::Length(length) => {
            let mut owed = reader.take(length.min(DRAIN_LIMIT) as u64);
            tokio::io::copy(&mut owed, &mut tokio::io::sink())
                .await
                .ok();
        }
        Pending::Chunked => {
            let mut left = DRAIN_LIMIT;
            while left > 0 {
                let Ok(Some(line)) = read_bounded_line(reader, MAX_CHUNK_LINE).await else {
                    return;
                };
                let size = usize::from_str_radix(
                    line.trim_end().split(';').next().unwrap_or("").trim(),
                    16,
                )
                .unwrap_or(0);
                if size == 0 {
                    // Trailers to the blank line, if the client sent them.
                    while matches!(
                        read_bounded_line(reader, MAX_CHUNK_LINE).await,
                        Ok(Some(trailer)) if !trailer.trim_end().is_empty()
                    ) {}
                    return;
                }
                let take = size.saturating_add(2).min(left);
                let mut owed = reader.take(take as u64);
                if tokio::io::copy(&mut owed, &mut tokio::io::sink())
                    .await
                    .is_err()
                {
                    return;
                }
                left -= take;
            }
        }
    }
}

/// A terminal MCP error the agent can read and repeat: JSON-RPC with the request's id
/// and the server's name, over HTTP, never an upstream body or a credential.
async fn mcp_error(
    writing: &mut OwnedWriteHalf,
    status: u16,
    request_id: &Option<serde_json::Value>,
    name: &str,
    because: &str,
) -> Result<()> {
    let body = serde_json::json!({
        "jsonrpc": "2.0",
        "id": request_id.clone().unwrap_or(serde_json::Value::Null),
        "error": {
            "code": -32001,
            "message": format!("\"{name}\": {because}."),
        }
    });
    let body = serde_json::to_vec(&body)?;
    let reason = if status == 503 {
        "Service Unavailable"
    } else {
        "Unauthorized"
    };
    let reply = format!(
        "HTTP/1.1 {status} {reason}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    );
    writing.write_all(reply.as_bytes()).await?;
    writing.write_all(&body).await?;
    Ok(())
}

/// The request body, bounded: a declared length, or chunked decoded as it arrives.
async fn read_body(
    reader: &mut BufReader<OwnedReadHalf>,
    length: usize,
    chunked: bool,
) -> std::result::Result<Vec<u8>, (u16, &'static str)> {
    if chunked {
        let mut body = Vec::new();
        loop {
            let line = read_bounded_line(reader, MAX_CHUNK_LINE)
                .await
                .map_err(|_| (400, "The body couldn't be read."))?
                .ok_or((400, "The body ended early."))?;
            let size = line.trim_end().split(';').next().unwrap_or("").trim();
            let size = usize::from_str_radix(size, 16).map_err(|_| (400, "A bad chunk size."))?;
            if size == 0 {
                // Trailers end the body; they're not looked at.
                loop {
                    match read_bounded_line(reader, MAX_CHUNK_LINE).await {
                        Ok(Some(trailer)) if !trailer.trim_end().is_empty() => continue,
                        Ok(Some(_)) | Ok(None) => return Ok(body),
                        Err(()) => return Err((400, "The body couldn't be read.")),
                    }
                }
            }
            if body.len() + size > MAX_BODY {
                return Err((413, "The body is too large."));
            }
            let start = body.len();
            body.resize(start + size + 2, 0);
            reader
                .read_exact(&mut body[start..start + size + 2])
                .await
                .map_err(|_| (400, "The body ended early."))?;
            body.truncate(start + size);
        }
    } else {
        if length > MAX_BODY {
            return Err((413, "The body is too large."));
        }
        let mut body = vec![0u8; length];
        reader
            .read_exact(&mut body)
            .await
            .map_err(|_| (400, "The body ended early."))?;
        Ok(body)
    }
}

/// One CRLF-terminated line, capped: past `limit` it's no chunk header.
async fn read_bounded_line(
    reader: &mut BufReader<OwnedReadHalf>,
    limit: usize,
) -> std::result::Result<Option<String>, ()> {
    let mut line = Vec::new();
    loop {
        let available = reader.fill_buf().await.map_err(|_| ())?;
        if available.is_empty() {
            return if line.is_empty() { Ok(None) } else { Err(()) };
        }
        if let Some(at) = available.iter().position(|byte| *byte == b'\n') {
            line.extend_from_slice(&available[..=at]);
            reader.consume(at + 1);
            return Ok(Some(String::from_utf8_lossy(&line).into_owned()));
        }
        line.extend_from_slice(available);
        let taken = available.len();
        reader.consume(taken);
        if line.len() > limit {
            return Err(());
        }
    }
}

/// Undoes the percent-encoding `mcp_servers::for_session` writes into the route's path.
fn decode(segment: &str) -> String {
    let bytes = segment.as_bytes();
    let mut decoded = Vec::with_capacity(bytes.len());
    let mut at = 0;
    while at < bytes.len() {
        if bytes[at] == b'%'
            && at + 2 < bytes.len()
            && let (Some(high), Some(low)) = (
                (bytes[at + 1] as char).to_digit(16),
                (bytes[at + 2] as char).to_digit(16),
            )
        {
            decoded.push((high * 16 + low) as u8);
            at += 3;
        } else {
            decoded.push(bytes[at]);
            at += 1;
        }
    }
    String::from_utf8_lossy(&decoded).into_owned()
}

/// What the actor answers about which credential a hop takes.
pub(crate) enum Access {
    /// `Bearer <this>` is sent upstream.
    Token(String),
    /// No `Authorization` is added — the server is public or not signed in to yet.
    Anonymous,
    /// The sign-in is over for good; the request fails and the row is marked.
    Gone,
    /// Renewal is failing transiently; the request fails retryably, the grant stays.
    Later,
}

/// What the actor hands a routed request: the upstream address, its configured headers,
/// whether a sign-in applies, the HTTP client, and the epoch ending its streams.
pub(crate) struct Routed {
    pub thread_id: projects::ThreadId,
    pub url: String,
    pub headers: Vec<(String, String)>,
    pub authorization: Option<String>,
    /// The server takes a machine sign-in, so the hop's `Authorization` is the grant's
    /// (a configured `Authorization` means it doesn't take one — [`Self::authorization`]).
    pub takes_sign_in: bool,
    pub http_client: Arc<dyn HttpClient>,
    pub streams: watch::Receiver<u64>,
}
