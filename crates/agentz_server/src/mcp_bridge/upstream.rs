//! `agentz-server mcp-bridge --server <name>`: the stdio copy of a routed remote MCP
//! server (design/mcp-auth §9), for agents that take only stdio servers. Each stdin line
//! is a JSON-RPC message POSTed to the session's route on the loopback relay
//! (`AGENTZ_MCP_PORT`, `AGENTZ_MCP_TOKEN` — put there by `mcp_servers::for_session`);
//! the relay's answer — a JSON body or an SSE stream's `data:` payloads — comes back out
//! as lines. The `Mcp-Session-Id` the upstream sets and the negotiated protocol version
//! are carried on every request after the one that set them. A 2026-07-28 request names
//! its own version in `_meta` instead, and is cancelled by closing its HTTP request; every
//! request names its method (`Mcp-Method`) and, for a tool, prompt or resource, its target
//! (`Mcp-Name`), as that revision's transport requires. Failures come out as JSON-RPC
//! errors, so the agent's client never hangs waiting.

use std::collections::VecDeque;
use std::sync::Arc;

use anyhow::{Context as _, Result};
use base64::Engine as _;
use futures::channel::mpsc;
use futures::{AsyncBufReadExt as _, AsyncReadExt as _, StreamExt as _};
use http_client::{AsyncBody, HttpClient, HttpRequestExt as _, RedirectPolicy, Request};
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt as _, AsyncWriteExt as _, BufReader};

/// Where a 2026-07-28 request names its protocol version, in place of `initialize`.
const PROTOCOL_VERSION_META: &str = "io.modelcontextprotocol/protocolVersion";

/// What the upstream's answers carried that later requests send back.
#[derive(Default)]
struct Session {
    id: Option<String>,
    protocol: Option<String>,
}

/// Runs the upstream bridge: stdin lines to the relay, answers back as lines.
pub(crate) async fn run(name: &str) -> Result<()> {
    let token = std::env::var("AGENTZ_MCP_TOKEN").context("AGENTZ_MCP_TOKEN isn't set")?;
    let port = std::env::var("AGENTZ_MCP_PORT")
        .context("AGENTZ_MCP_PORT isn't set")?
        .parse::<u16>()
        .context("AGENTZ_MCP_PORT isn't a port")?;
    let url = format!(
        "http://127.0.0.1:{port}/mcp/up/{}",
        agentz_protocol::mcp_servers::relay_path_name(name)
    );
    let http_client: Arc<dyn HttpClient> = match reqwest_client::ReqwestClient::user_agent(
        &format!("agentZ/{}", env!("CARGO_PKG_VERSION")),
    ) {
        Ok(client) => Arc::new(client),
        Err(error) => {
            log::error!("failed to create the HTTP client: {error:#}");
            Arc::new(reqwest_client::ReqwestClient::new())
        }
    };

    // One writer, so a request cancelled mid-answer never leaves half a line on stdout.
    let (outgoing, mut outgoing_messages) = mpsc::unbounded::<Value>();
    let writer = tokio::spawn(async move {
        let mut stdout = tokio::io::stdout();
        while let Some(message) = outgoing_messages.next().await {
            stdout.write_all(format!("{message}\n").as_bytes()).await?;
            stdout.flush().await?;
        }
        anyhow::Ok(())
    });

    let mut session = Session::default();
    let mut lines = BufReader::new(tokio::io::stdin()).lines();
    // Lines read while a cancellable request was in flight, in their order.
    let mut read_ahead: VecDeque<String> = VecDeque::new();
    let mut stdin_open = true;
    loop {
        let line = match read_ahead.pop_front() {
            Some(line) => line,
            None if stdin_open => match lines.next_line().await.context("reading stdin")? {
                Some(line) => line,
                None => break,
            },
            None => break,
        };
        if line.trim().is_empty() {
            continue;
        }
        let message: Value = match serde_json::from_str(&line) {
            Ok(message) => message,
            Err(error) => {
                send(
                    &outgoing,
                    json!({"jsonrpc": "2.0", "id": Value::Null,
                           "error": {"code": -32700, "message": format!("parse error: {error}")}}),
                );
                continue;
            }
        };
        let forwarding = forward(
            &http_client,
            &url,
            &token,
            name,
            line,
            &message,
            &mut session,
            &outgoing,
        );
        // 2026-07-28 servers ignore `notifications/cancelled`: a request is cancelled by
        // closing its HTTP request, so stdin is read on while it runs.
        let cancellable = message
            .get("id")
            .filter(|_| claimed_protocol(&message).is_some());
        let Some(id) = cancellable else {
            forwarding.await?;
            continue;
        };
        let mut forwarding = std::pin::pin!(forwarding);
        loop {
            tokio::select! {
                forwarded = &mut forwarding => {
                    forwarded?;
                    break;
                }
                next = lines.next_line(), if stdin_open => match next.context("reading stdin")? {
                    // Dropping the request closes it; a cancelled request isn't answered.
                    Some(next) if cancels(&next, id) => break,
                    Some(next) => read_ahead.push_back(next),
                    None => stdin_open = false,
                },
            }
        }
    }
    drop(outgoing);
    writer.await.context("the stdout writer")??;
    Ok(())
}

/// POSTs one message to the relay and sends its answer out.
#[allow(clippy::too_many_arguments)]
async fn forward(
    http_client: &Arc<dyn HttpClient>,
    url: &str,
    token: &str,
    name: &str,
    line: String,
    message: &Value,
    session: &mut Session,
    outgoing: &mpsc::UnboundedSender<Value>,
) -> Result<()> {
    let id = message.get("id").cloned();
    if let Some(version) = message["params"]["protocolVersion"].as_str() {
        session.protocol = Some(version.to_string());
    }
    let mut builder = Request::builder()
        .method("POST")
        .uri(url)
        .follow_redirects(RedirectPolicy::NoFollow)
        .header("Content-Type", "application/json")
        .header("Accept", "application/json, text/event-stream")
        .header("Authorization", format!("Bearer {token}"));
    if let Some(session_id) = &session.id {
        builder = builder.header("Mcp-Session-Id", session_id.as_str());
    }
    // A request's own claim holds for it alone: a 2026-07-28 discovery that fails mustn't
    // label the `initialize` a client falls back to.
    if let Some(protocol) = claimed_protocol(message).or(session.protocol.as_deref()) {
        builder = builder.header("Mcp-Protocol-Version", protocol);
    }
    for (header, value) in routing_headers(message) {
        builder = builder.header(header, value);
    }
    let request = builder.body(AsyncBody::from(line.into_bytes()))?;
    let mut response = match http_client.send(request).await {
        Ok(response) => response,
        Err(error) => {
            send(
                outgoing,
                json!({"jsonrpc": "2.0", "id": id.unwrap_or(Value::Null),
                       "error": {"code": -32002,
                                 "message": format!("\"{name}\" couldn't be reached: {error}")}}),
            );
            return Ok(());
        }
    };
    if let Some(issued) = response
        .headers()
        .get("mcp-session-id")
        .and_then(|value| value.to_str().ok())
    {
        session.id = Some(issued.to_string());
    }
    let status = response.status().as_u16();
    let is_sse = response
        .headers()
        .get("content-type")
        .and_then(|value| value.to_str().ok())
        .is_some_and(|value| value.starts_with("text/event-stream"));
    if is_sse {
        // Buffered line reads keep multi-byte UTF-8 whole across chunk edges; each
        // complete event's `data:` payloads join into one JSON message per line
        // out. A request is done once its own answer arrives — the stream may stay
        // open for server-initiated messages, but the next stdin line waits for no
        // one.
        let mut data = String::new();
        let mut body = futures::io::BufReader::new(response.body_mut()).lines();
        while let Some(event_line) = body.next().await {
            let event_line = event_line.context("reading an event stream line")?;
            if event_line.is_empty() {
                if !data.is_empty()
                    && emit_sse_data(outgoing, &data, &id, name, &mut session.protocol)
                {
                    data.clear();
                    break;
                }
            } else if let Some(payload) = event_line.strip_prefix("data:") {
                if !data.is_empty() {
                    data.push('\n');
                }
                data.push_str(payload.trim_start());
            }
        }
        if !data.is_empty() {
            emit_sse_data(outgoing, &data, &id, name, &mut session.protocol);
        }
        return Ok(());
    }
    // A JSON answer (or a bare error body's own words — the relay's terminal errors
    // are already JSON-RPC). Notifications answered 202 carry no body.
    let mut body = Vec::new();
    response.body_mut().read_to_end(&mut body).await?;
    if body.is_empty() {
        if let Some(id) = id {
            send(
                outgoing,
                json!({"jsonrpc": "2.0", "id": id,
                       "error": {"code": -32003,
                                 "message": format!("\"{name}\" answered {status} with nothing")}}),
            );
        }
        return Ok(());
    }
    match serde_json::from_slice::<Value>(&body) {
        // Answers to an id-less message (a notification) are dropped: one carrying
        // `id` is a response to a request this agent never made — a lenient
        // upstream's `id: null` result mustn't shift the request/response pairing.
        Ok(answer) if id.is_none() && answer.get("id").is_some() => {}
        Ok(answer) => {
            take_protocol(&mut session.protocol, &answer);
            send(outgoing, answer);
        }
        Err(_) => {
            send(
                outgoing,
                json!({"jsonrpc": "2.0", "id": id.unwrap_or(Value::Null),
                       "error": {"code": -32004,
                                 "message": format!("\"{name}\" answered {status} (body not shown)")}}),
            );
        }
    }
    Ok(())
}

/// The protocol version a 2026-07-28 request names for itself.
fn claimed_protocol(message: &Value) -> Option<&str> {
    message["params"]["_meta"][PROTOCOL_VERSION_META]
        .as_str()
        .filter(|version| !version.is_empty())
}

/// Whether `line` cancels the request `id`.
fn cancels(line: &str, id: &Value) -> bool {
    serde_json::from_str::<Value>(line).is_ok_and(|message| {
        message["method"] == "notifications/cancelled" && message["params"]["requestId"] == *id
    })
}

/// `Mcp-Method` for every message, and `Mcp-Name` for the tool, prompt or resource a
/// request names, so the upstream can route it without reading the body.
fn routing_headers(message: &Value) -> Vec<(&'static str, String)> {
    let Some(method) = message["method"].as_str() else {
        return Vec::new();
    };
    // A method is plain ASCII; anything else would only fail the request's build.
    if !is_plain_header_value(method) {
        return Vec::new();
    }
    let mut headers = vec![("Mcp-Method", method.to_string())];
    let target = match method {
        "tools/call" | "prompts/get" => message["params"]["name"].as_str(),
        "resources/read" => message["params"]["uri"].as_str(),
        _ => None,
    };
    if let Some(target) = target {
        headers.push(("Mcp-Name", routing_header_value(target)));
    }
    headers
}

const BASE64_HEADER_PREFIX: &str = "=?base64?";
const BASE64_HEADER_SUFFIX: &str = "?=";

/// A name as a header value: as it is when it's printable ASCII without surrounding
/// spaces, else base64 between the markers MCP's transport gives
/// (modelcontextprotocol.io/specification/2026-07-28/basic/transports), as is a plain
/// value that would read as encoded.
fn routing_header_value(value: &str) -> String {
    let reads_as_encoded =
        value.starts_with(BASE64_HEADER_PREFIX) && value.ends_with(BASE64_HEADER_SUFFIX);
    if is_plain_header_value(value) && value.trim() == value && !reads_as_encoded {
        return value.to_string();
    }
    let encoded = base64::engine::general_purpose::STANDARD.encode(value);
    format!("{BASE64_HEADER_PREFIX}{encoded}{BASE64_HEADER_SUFFIX}")
}

fn is_plain_header_value(value: &str) -> bool {
    value.bytes().all(|byte| (0x20..=0x7e).contains(&byte))
}

/// Writes one assembled SSE `data:` payload as a compact JSON line — an answer carrying
/// `id` to a notification is dropped (a lenient upstream mustn't shift the pairing), a
/// payload that isn't JSON becomes a JSON-RPC error. True when the payload answers this
/// request's `id`, so the caller stops reading the stream and returns to stdin.
fn emit_sse_data(
    outgoing: &mpsc::UnboundedSender<Value>,
    data: &str,
    id: &Option<Value>,
    name: &str,
    protocol: &mut Option<String>,
) -> bool {
    match serde_json::from_str::<Value>(data) {
        Ok(answer) if id.is_none() && answer.get("id").is_some() => false,
        Ok(answer) => {
            let matched = id.is_some() && answer.get("id") == id.as_ref();
            take_protocol(protocol, &answer);
            send(outgoing, answer);
            matched
        }
        Err(_) => {
            send(
                outgoing,
                json!({"jsonrpc": "2.0", "id": id.clone().unwrap_or(Value::Null),
                       "error": {"code": -32004,
                                 "message": format!("\"{name}\" sent a stream message that isn't JSON")}}),
            );
            false
        }
    }
}

/// The protocol version the server negotiated (its initialize `result`), carried on
/// later requests.
fn take_protocol(protocol: &mut Option<String>, answer: &Value) {
    if let Some(version) = answer["result"]["protocolVersion"].as_str() {
        *protocol = Some(version.to_string());
    }
}

fn send(outgoing: &mpsc::UnboundedSender<Value>, message: Value) {
    // Fails only once the writer has stopped, after stdout closed.
    outgoing.unbounded_send(message).ok();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_a_request_s_target_in_a_header() {
        let call = json!({"method": "tools/call", "params": {"name": "search"}});
        assert_eq!(
            routing_headers(&call),
            vec![
                ("Mcp-Method", "tools/call".to_string()),
                ("Mcp-Name", "search".to_string())
            ]
        );
        let read = json!({"method": "resources/read", "params": {"uri": "file:///a"}});
        assert_eq!(routing_headers(&read)[1].1, "file:///a");
        let list = json!({"method": "tools/list", "params": {}});
        assert_eq!(
            routing_headers(&list),
            vec![("Mcp-Method", "tools/list".to_string())]
        );
        assert!(routing_headers(&json!({"id": 1, "result": {}})).is_empty());
    }

    #[test]
    fn encodes_names_a_header_cannot_carry_plainly() {
        assert_eq!(routing_header_value("café"), "=?base64?Y2Fmw6k=?=");
        assert_eq!(routing_header_value(" padded"), "=?base64?IHBhZGRlZA==?=");
        assert_eq!(
            routing_header_value("=?base64?abc?="),
            "=?base64?PT9iYXNlNjQ/YWJjPz0=?="
        );
    }
}
