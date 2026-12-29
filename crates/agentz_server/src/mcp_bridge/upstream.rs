//! `agentz-server mcp-bridge --server <name>`: the stdio copy of a routed remote MCP
//! server (design/mcp-auth §9), for agents that take only stdio servers. Each stdin line
//! is a JSON-RPC message POSTed to the session's route on the loopback relay
//! (`AGENTZ_MCP_PORT`, `AGENTZ_MCP_TOKEN` — put there by `mcp_servers::for_session`);
//! the relay's answer — a JSON body or an SSE stream's `data:` payloads — comes back out
//! as lines. Each message has a task of its own, so a call that waits holds up neither the
//! others nor what the agent answers a server that asks it something mid-call; only
//! `initialize` and `notifications/initialized` are finished before what follows them is sent.
//! The `Mcp-Session-Id` the upstream sets and the negotiated protocol version are carried on
//! every request after the one that set them, and a session that expired is opened again. A
//! 2026-07-28 request names its own version in `_meta` instead, and is cancelled by closing
//! its HTTP request; every request names its method (`Mcp-Method`) and, for a tool, prompt or
//! resource, its target (`Mcp-Name`), as that revision's transport requires. Failures come out
//! as JSON-RPC errors, so the agent's client never hangs waiting.

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use anyhow::{Context as _, Result};
use base64::Engine as _;
use futures::channel::mpsc;
use futures::future::{BoxFuture, Shared};
use futures::{AsyncBufReadExt as _, AsyncReadExt as _, FutureExt as _, StreamExt as _};
use http_client::{AsyncBody, HttpClient, HttpRequestExt as _, RedirectPolicy, Request, Response};
use parking_lot::Mutex;
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt as _, AsyncWriteExt as _, BufReader};
use tokio::task::AbortHandle;

use super::error_response;

/// Where a 2026-07-28 request names its protocol version, in place of `initialize`.
const PROTOCOL_VERSION_META: &str = "io.modelcontextprotocol/protocolVersion";

/// What the upstream's answers carried that later requests send back.
#[derive(Default)]
struct Session {
    id: Option<String>,
    protocol: Option<String>,
    /// The agent's `initialize`, sent again to open a new session once this one expired.
    initialize: Option<Value>,
}

/// The relay's route to the server, and what every message sent there shares.
struct Upstream {
    http_client: Arc<dyn HttpClient>,
    url: String,
    token: String,
    name: String,
    session: Mutex<Session>,
    /// Held while an expired session is opened again, so calls that find it expired at once
    /// open one between them.
    reopening: tokio::sync::Mutex<()>,
    outgoing: mpsc::UnboundedSender<Value>,
}

/// A request of the agent's on its way.
struct Call {
    task: AbortHandle,
    /// The agent stopped waiting for it: it gets no error of ours.
    cancelled: Arc<AtomicBool>,
    /// A 2026-07-28 request, cancelled by closing its HTTP request.
    cancelled_by_closing: bool,
}

/// Why a request got no answer: the error's code, and what the server did.
type Unanswered = (i64, String);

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
    let mut writer = tokio::spawn(async move {
        let mut stdout = tokio::io::stdout();
        while let Some(message) = outgoing_messages.next().await {
            stdout.write_all(format!("{message}\n").as_bytes()).await?;
            stdout.flush().await?;
        }
        anyhow::Ok(())
    });

    let upstream = Arc::new(Upstream {
        http_client,
        url,
        token,
        name: name.to_string(),
        session: Mutex::default(),
        reopening: tokio::sync::Mutex::default(),
        outgoing,
    });
    // The requests not answered yet, by their id.
    let mut calls: HashMap<String, Call> = HashMap::new();
    // Done once the last `initialize` or `notifications/initialized` is.
    let mut opened: Shared<BoxFuture<'static, ()>> = futures::future::ready(()).boxed().shared();
    let mut lines = BufReader::new(tokio::io::stdin()).lines();
    loop {
        let line = tokio::select! {
            line = lines.next_line() => line.context("reading stdin")?,
            // It only ends this early when stdout is gone.
            written = &mut writer => return written.context("the stdout writer")?,
        };
        let Some(line) = line else {
            break;
        };
        if line.trim().is_empty() {
            continue;
        }
        let message: Value = match serde_json::from_str(&line) {
            Ok(message) => message,
            Err(error) => {
                upstream.send(error_response(
                    Value::Null,
                    -32700,
                    &format!("parse error: {error}"),
                ));
                continue;
            }
        };
        calls.retain(|_, call| !call.task.is_finished());
        if let Some(id) = super::cancelled_request(&message).map(Value::to_string)
            && let Some(call) = calls.get(&id)
        {
            call.cancelled.store(true, Ordering::Relaxed);
            // 2026-07-28 servers ignore `notifications/cancelled`; the others are told, and
            // the call's stream is theirs to end.
            if call.cancelled_by_closing {
                call.task.abort();
                calls.remove(&id);
                continue;
            }
        }

        let method = message["method"].as_str();
        let opens = matches!(method, Some("initialize" | "notifications/initialized"));
        // The agent's answer to the server goes at once: what asked may be what's waited for.
        let after = (method.is_some() || message.is_array()).then(|| opened.clone());
        let request = request_id(&message).map(Value::to_string);
        let cancelled_by_closing = claimed_protocol(&message).is_some();
        let cancelled = Arc::new(AtomicBool::new(false));
        let task = tokio::spawn({
            let upstream = upstream.clone();
            let cancelled = cancelled.clone();
            async move {
                if let Some(after) = after {
                    after.await;
                }
                upstream.forward(&line, &message, &cancelled).await;
            }
        });
        if let Some(id) = request {
            calls.insert(
                id,
                Call {
                    task: task.abort_handle(),
                    cancelled,
                    cancelled_by_closing,
                },
            );
        }
        if opens {
            opened = task.map(|_| ()).boxed().shared();
        }
    }
    // Calls in flight still get their answers: the writer ends once the last of them has.
    // Nobody waits for the cancelled ones.
    for call in calls.values() {
        if call.cancelled.load(Ordering::Relaxed) {
            call.task.abort();
        }
    }
    drop(upstream);
    writer.await.context("the stdout writer")??;
    Ok(())
}

impl Upstream {
    /// POSTs one message to the relay and sends its answer out, or an error in its place.
    async fn forward(&self, line: &str, message: &Value, cancelled: &AtomicBool) {
        let Err((code, what)) = self.answer(line, message).await else {
            return;
        };
        if let Some(id) = request_id(message)
            && !cancelled.load(Ordering::Relaxed)
        {
            let text = format!("\"{}\" {what}", self.name);
            self.send(error_response(id.clone(), code, &text));
        }
    }

    async fn answer(&self, line: &str, message: &Value) -> Result<(), Unanswered> {
        let opens = message["method"] == "initialize";
        // A session starts with a request that names none.
        let mut session_id = if opens {
            None
        } else {
            self.session.lock().id.clone()
        };
        let mut response = self.post(line, message, session_id.as_deref()).await?;
        if response.status().as_u16() == 404
            && request_id(message).is_some()
            && let Some(expired) = &session_id
            && let Some(reopened) = self.reopen(expired).await
        {
            response = self.post(line, message, reopened.as_deref()).await?;
            session_id = reopened;
        }
        if response.status().is_success() {
            let issued = issued_session(&response);
            let mut session = self.session.lock();
            if opens {
                session.id = issued;
                session.initialize = Some(message.clone());
            } else if issued.is_some() && session.id == session_id {
                // Not when the session was opened again meanwhile: this names the old one.
                session.id = issued;
            }
        }
        self.read_answer(&mut response, request_id(message)).await
    }

    /// Sends `message`, which `line` is, in the session `session_id`.
    async fn post(
        &self,
        line: &str,
        message: &Value,
        session_id: Option<&str>,
    ) -> Result<Response<AsyncBody>, Unanswered> {
        let mut builder = Request::builder()
            .method("POST")
            .uri(self.url.as_str())
            .follow_redirects(RedirectPolicy::NoFollow)
            .header("Content-Type", "application/json")
            .header("Accept", "application/json, text/event-stream")
            .header("Authorization", format!("Bearer {}", self.token));
        if let Some(session_id) = session_id {
            builder = builder.header("Mcp-Session-Id", session_id);
        }
        // A request's own claim holds for it alone: a 2026-07-28 discovery that fails mustn't
        // label the `initialize` a client falls back to, which names the one it asks for.
        let protocol = claimed_protocol(message)
            .or_else(|| message["params"]["protocolVersion"].as_str())
            .map(str::to_string)
            .or_else(|| self.session.lock().protocol.clone());
        if let Some(protocol) = protocol {
            builder = builder.header("Mcp-Protocol-Version", protocol);
        }
        for (header, value) in routing_headers(message) {
            builder = builder.header(header, value);
        }
        let request = builder
            .body(AsyncBody::from(line.to_string()))
            .map_err(|error| (-32603_i64, format!("can't be sent this: {error}")))?;
        let response = self
            .http_client
            .send(request)
            .await
            .map_err(|error| (-32002_i64, format!("couldn't be reached: {error}")))?;
        Ok(response)
    }

    /// Opens a session in place of the `expired` one, as the agent opened its own, and returns
    /// what its requests name. The agent never hears of it. `None` when it can't be opened.
    async fn reopen(&self, expired: &str) -> Option<Option<String>> {
        let _reopening = self.reopening.lock().await;
        let initialize = {
            let session = self.session.lock();
            if session.id.as_deref() != Some(expired) {
                // Another call opened it meanwhile.
                return Some(session.id.clone());
            }
            session.initialize.clone()?
        };
        let id = request_id(&initialize)?;
        let mut response = self
            .post(&initialize.to_string(), &initialize, None)
            .await
            .ok()?;
        let session_id = issued_session(&response);
        let mut accepted = false;
        let answered = read_messages(&mut response, |answer| {
            if !answers(&answer, id) {
                return false;
            }
            accepted = answer.get("result").is_some();
            self.take_protocol(&answer);
            true
        })
        .await;
        if answered.is_err() || !accepted {
            return None;
        }
        let initialized = json!({"jsonrpc": "2.0", "method": "notifications/initialized"});
        self.post(
            &initialized.to_string(),
            &initialized,
            session_id.as_deref(),
        )
        .await
        .ok()?;
        // Only now, so no other call goes out before the session is open, and one that finds it
        // expired after a failure here tries again.
        self.session.lock().id = session_id.clone();
        Some(session_id)
    }

    /// Sends out what the relay answered the request `id`, or a message without one.
    async fn read_answer(
        &self,
        response: &mut Response<AsyncBody>,
        id: Option<&Value>,
    ) -> Result<(), Unanswered> {
        read_messages(response, |mut answer| {
            let Some(id) = id else {
                // An answer to a message that asked for none (a notification) is dropped: a
                // lenient upstream's `id: null` result mustn't shift the request/response
                // pairing. A request of the server's has a method, and goes through.
                if answer.get("id").is_none() || answer.get("method").is_some() {
                    self.send(answer);
                }
                return false;
            };
            // A server that refuses a request before reading it can't name its id.
            if answer["jsonrpc"] == "2.0"
                && answer.get("error").is_some()
                && answer.get("id").is_none_or(Value::is_null)
            {
                answer["id"] = id.clone();
            }
            let answered = answers(&answer, id);
            self.take_protocol(&answer);
            self.send(answer);
            answered
        })
        .await
    }

    /// The protocol version the server negotiated (its initialize `result`), carried on
    /// later requests.
    fn take_protocol(&self, answer: &Value) {
        if let Some(version) = answer["result"]["protocolVersion"].as_str() {
            self.session.lock().protocol = Some(version.to_string());
        }
    }

    fn send(&self, message: Value) {
        // Fails only once the writer has stopped, after stdout closed.
        self.outgoing.unbounded_send(message).ok();
    }
}

/// The session an answer names.
fn issued_session(response: &Response<AsyncBody>) -> Option<String> {
    response
        .headers()
        .get("mcp-session-id")
        .and_then(|value| value.to_str().ok())
        .map(str::to_string)
}

/// Gives `take` each message of a response, a JSON body or an event stream, until it says one
/// was the answer.
async fn read_messages(
    response: &mut Response<AsyncBody>,
    mut take: impl FnMut(Value) -> bool,
) -> Result<(), Unanswered> {
    let cut_off = || {
        (
            -32003,
            "closed the connection before it answered".to_string(),
        )
    };
    let status = response.status().as_u16();
    let is_sse = response
        .headers()
        .get("content-type")
        .and_then(|value| value.to_str().ok())
        .is_some_and(|value| value.starts_with("text/event-stream"));
    if !is_sse {
        // A JSON answer (or a bare error body's own words — the relay's terminal errors
        // are already JSON-RPC). Notifications answered 202 carry no body.
        let mut body = Vec::new();
        if let Err(error) = response.body_mut().read_to_end(&mut body).await {
            log::warn!("reading an MCP server's answer: {error:#}");
            return Err(cut_off());
        }
        if body.is_empty() {
            return Err((-32003, format!("answered {status} with nothing")));
        }
        if serde_json::from_slice::<Value>(&body).is_ok_and(take) {
            return Ok(());
        }
        return Err((-32004, format!("answered {status} (body not shown)")));
    }
    // Buffered line reads keep multi-byte UTF-8 whole across chunk edges; each complete
    // event's `data:` payloads join into one JSON message. A request is done once its own
    // answer arrives — the stream may stay open for server-initiated messages.
    let mut data = String::new();
    let mut lines = futures::io::BufReader::new(response.body_mut()).lines();
    while let Some(line) = lines.next().await {
        let line = match line {
            Ok(line) => line,
            Err(error) => {
                log::warn!("reading an MCP server's event stream: {error:#}");
                return Err(cut_off());
            }
        };
        if line.is_empty() {
            let event = std::mem::take(&mut data);
            if event.is_empty() {
                continue;
            }
            match serde_json::from_str::<Value>(&event) {
                Ok(message) => {
                    if take(message) {
                        return Ok(());
                    }
                }
                Err(_) => {
                    return Err((-32004, "sent a stream message that isn't JSON".to_string()));
                }
            }
        } else if let Some(payload) = line.strip_prefix("data:") {
            if !data.is_empty() {
                data.push('\n');
            }
            data.push_str(payload.trim_start());
        }
    }
    // A last event without its closing blank line counts when it's whole.
    if serde_json::from_str::<Value>(&data).is_ok_and(take) {
        return Ok(());
    }
    Err(cut_off())
}

/// The id of a request, which waits for an answer: a notification has none, and an answer to
/// the server names the server's own.
fn request_id(message: &Value) -> Option<&Value> {
    message
        .get("method")
        .and_then(|_| message.get("id"))
        .filter(|id| !id.is_null())
}

/// Whether `message` is the answer to the request `id`. The server numbers its own requests,
/// so one of those can have the same id.
fn answers(message: &Value, id: &Value) -> bool {
    message.get("id") == Some(id) && message.get("method").is_none()
}

/// The protocol version a 2026-07-28 request names for itself.
fn claimed_protocol(message: &Value) -> Option<&str> {
    message["params"]["_meta"][PROTOCOL_VERSION_META]
        .as_str()
        .filter(|version| !version.is_empty())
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
