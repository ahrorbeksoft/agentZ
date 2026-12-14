//! `agentz-server mcp-bridge --server <name>`: the stdio copy of a routed remote MCP
//! server (design/mcp-auth §9), for agents that take only stdio servers. Each stdin line
//! is a JSON-RPC message POSTed to the session's route on the loopback relay
//! (`AGENTZ_MCP_PORT`, `AGENTZ_MCP_TOKEN` — put there by `mcp_servers::for_session`);
//! the relay's answer — a JSON body or an SSE stream's `data:` payloads — comes back out
//! as lines. The `Mcp-Session-Id` the upstream sets and the negotiated protocol version
//! are carried on every request after the one that set them. Failures come out as
//! JSON-RPC errors, so the agent's client never hangs waiting.

use anyhow::{Context as _, Result};
use futures::{AsyncBufReadExt as _, AsyncReadExt as _, StreamExt as _};
use http_client::{AsyncBody, HttpClient, HttpRequestExt as _, RedirectPolicy, Request};
use serde_json::{Value, json};
use std::sync::Arc;
use tokio::io::{AsyncBufReadExt as _, AsyncWriteExt as _, BufReader};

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

    let mut stdout = tokio::io::stdout();
    let mut session_id: Option<String> = None;
    let mut protocol: Option<String> = None;
    let mut lines = BufReader::new(tokio::io::stdin()).lines();
    while let Some(line) = lines.next_line().await.context("reading stdin")? {
        if line.trim().is_empty() {
            continue;
        }
        let message: Value = match serde_json::from_str(&line) {
            Ok(message) => message,
            Err(error) => {
                write_line(
                    &mut stdout,
                    json!({"jsonrpc": "2.0", "id": Value::Null,
                           "error": {"code": -32700, "message": format!("parse error: {error}")}}),
                )
                .await?;
                continue;
            }
        };
        let id = message.get("id").cloned();
        if let Some(version) = message["params"]["protocolVersion"].as_str() {
            protocol = Some(version.to_string());
        }
        let mut builder = Request::builder()
            .method("POST")
            .uri(url.as_str())
            .follow_redirects(RedirectPolicy::NoFollow)
            .header("Content-Type", "application/json")
            .header("Accept", "application/json, text/event-stream")
            .header("Authorization", format!("Bearer {token}"));
        if let Some(session_id) = &session_id {
            builder = builder.header("Mcp-Session-Id", session_id.as_str());
        }
        if let Some(protocol) = &protocol {
            builder = builder.header("Mcp-Protocol-Version", protocol.as_str());
        }
        let request = builder.body(AsyncBody::from(line.clone().into_bytes()))?;
        let mut response = match http_client.send(request).await {
            Ok(response) => response,
            Err(error) => {
                write_line(
                    &mut stdout,
                    json!({"jsonrpc": "2.0", "id": id.unwrap_or(Value::Null),
                           "error": {"code": -32002,
                                     "message": format!("\"{name}\" couldn't be reached: {error}")}}),
                )
                .await?;
                continue;
            }
        };
        if let Some(issued) = response
            .headers()
            .get("mcp-session-id")
            .and_then(|value| value.to_str().ok())
        {
            session_id = Some(issued.to_string());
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
                        && emit_sse_data(&mut stdout, &data, &id, name, &mut protocol).await?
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
                emit_sse_data(&mut stdout, &data, &id, name, &mut protocol).await?;
            }
            continue;
        }
        // A JSON answer (or a bare error body's own words — the relay's terminal errors
        // are already JSON-RPC). Notifications answered 202 carry no body.
        let mut body = Vec::new();
        response.body_mut().read_to_end(&mut body).await?;
        if body.is_empty() {
            if let Some(id) = id {
                write_line(
                    &mut stdout,
                    json!({"jsonrpc": "2.0", "id": id,
                           "error": {"code": -32003,
                                     "message": format!("\"{name}\" answered {status} with nothing")}}),
                )
                .await?;
            }
            continue;
        }
        match serde_json::from_slice::<Value>(&body) {
            // Answers to an id-less message (a notification) are dropped: one carrying
            // `id` is a response to a request this agent never made — a lenient
            // upstream's `id: null` result mustn't shift the request/response pairing.
            Ok(answer) if id.is_none() && answer.get("id").is_some() => {}
            Ok(answer) => {
                take_protocol(&mut protocol, &answer);
                write_line(&mut stdout, answer).await?
            }
            Err(_) => {
                write_line(
                    &mut stdout,
                    json!({"jsonrpc": "2.0", "id": id.unwrap_or(Value::Null),
                           "error": {"code": -32004,
                                     "message": format!("\"{name}\" answered {status} (body not shown)")}}),
                )
                .await?;
            }
        }
    }
    Ok(())
}

/// Writes one assembled SSE `data:` payload as a compact JSON line — an answer carrying
/// `id` to a notification is dropped (a lenient upstream mustn't shift the pairing), a
/// payload that isn't JSON becomes a JSON-RPC error. True when the payload answers this
/// request's `id`, so the caller stops reading the stream and returns to stdin.
async fn emit_sse_data(
    stdout: &mut tokio::io::Stdout,
    data: &str,
    id: &Option<Value>,
    name: &str,
    protocol: &mut Option<String>,
) -> Result<bool> {
    match serde_json::from_str::<Value>(data) {
        Ok(answer) if id.is_none() && answer.get("id").is_some() => Ok(false),
        Ok(answer) => {
            let matched = id.is_some() && answer.get("id") == id.as_ref();
            take_protocol(protocol, &answer);
            write_line(stdout, answer).await?;
            Ok(matched)
        }
        Err(_) => {
            write_line(
                stdout,
                json!({"jsonrpc": "2.0", "id": id.clone().unwrap_or(Value::Null),
                       "error": {"code": -32004,
                                 "message": format!("\"{name}\" sent a stream message that isn't JSON")}}),
            )
            .await?;
            Ok(false)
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

async fn write_line(stdout: &mut tokio::io::Stdout, message: Value) -> Result<()> {
    stdout.write_all(format!("{message}\n").as_bytes()).await?;
    stdout.flush().await?;
    Ok(())
}
