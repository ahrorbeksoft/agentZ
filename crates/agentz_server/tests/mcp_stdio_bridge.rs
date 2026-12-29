//! The real `agentz-server mcp-bridge --server <name>` against a fake relay: the headers
//! it sends for MCP 2026-07-28 requests, how it cancels one, a server that asks the agent
//! something in the middle of a call, and what becomes of a call whose answer never comes or
//! whose session expired.

use std::collections::HashMap;
use std::process::Stdio;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt as _, AsyncReadExt as _, AsyncWriteExt as _, BufReader, Lines};
use tokio::net::{TcpListener, TcpStream};
use tokio::process::{Child, ChildStdin, ChildStdout};

const TIMEOUT: Duration = Duration::from_secs(20);
const EVENT_STREAM: &str =
    "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n";

/// A request the fake relay got: its headers (named in lowercase) and body.
#[derive(Clone, Debug)]
struct Received {
    headers: HashMap<String, String>,
    body: Value,
}

#[derive(Clone, Default)]
struct Fake {
    received: Arc<Mutex<Vec<Received>>>,
    /// The `tools/call` named `slow` closed by the bridge before the fake answered it.
    slow_closed: Arc<Mutex<bool>>,
    /// The session the last `initialize` opened; a request naming another is refused.
    session: Arc<Mutex<Option<String>>>,
}

impl Fake {
    fn received(&self) -> Vec<Received> {
        self.received
            .lock()
            .map(|received| received.clone())
            .unwrap_or_default()
    }

    fn slow_closed(&self) -> bool {
        self.slow_closed
            .lock()
            .map(|closed| *closed)
            .unwrap_or(false)
    }

    /// How many requests of `method` it got.
    fn count(&self, method: &str) -> usize {
        self.received()
            .iter()
            .filter(|got| got.body["method"] == method)
            .count()
    }

    /// Forgets the session it opened, as a server that restarted does.
    fn expire_session(&self) {
        if let Ok(mut session) = self.session.lock() {
            *session = None;
        }
    }
}

/// The real bridge, posting to a fake relay of its own.
struct Bridge {
    fake: Fake,
    child: Child,
    stdin: ChildStdin,
    lines: Lines<BufReader<ChildStdout>>,
}

impl Bridge {
    async fn start() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("listen");
        let port = listener.local_addr().expect("an address").port();
        let fake = Fake::default();
        tokio::spawn({
            let fake = fake.clone();
            async move {
                while let Ok((stream, _)) = listener.accept().await {
                    let fake = fake.clone();
                    tokio::spawn(async move {
                        if let Err(error) = serve(stream, fake).await {
                            eprintln!("the fake relay: {error:#}");
                        }
                    });
                }
            }
        });
        let mut child = tokio::process::Command::new(env!("CARGO_BIN_EXE_agentz-server"))
            .args(["mcp-bridge", "--server", "fake"])
            .env("AGENTZ_MCP_PORT", port.to_string())
            .env("AGENTZ_MCP_TOKEN", "session-credential")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .kill_on_drop(true)
            .spawn()
            .expect("the bridge starts");
        let stdin = child.stdin.take().expect("stdin");
        let stdout = child.stdout.take().expect("stdout");
        Self {
            fake,
            child,
            stdin,
            lines: BufReader::new(stdout).lines(),
        }
    }

    async fn send(&mut self, message: Value) {
        self.stdin
            .write_all(format!("{message}\n").as_bytes())
            .await
            .expect("writing");
    }

    /// The next message the agent gets.
    async fn next(&mut self) -> Value {
        let line = tokio::time::timeout(TIMEOUT, self.lines.next_line())
            .await
            .expect("the bridge answers")
            .expect("reading stdout")
            .expect("the bridge still runs");
        serde_json::from_str(&line).expect("a JSON line")
    }

    /// Closes stdin and returns what the bridge still said before it ended.
    async fn finish(mut self) -> Vec<Value> {
        drop(self.stdin);
        let mut rest = Vec::new();
        while let Some(line) = tokio::time::timeout(TIMEOUT, self.lines.next_line())
            .await
            .expect("the bridge ends")
            .expect("reading stdout")
        {
            rest.push(serde_json::from_str(&line).expect("a JSON line"));
        }
        let status = tokio::time::timeout(TIMEOUT, self.child.wait())
            .await
            .expect("the bridge exits")
            .expect("waiting");
        assert!(status.success(), "{status}");
        rest
    }
}

fn call(id: u64, tool: &str) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "method": "tools/call",
           "params": {"name": tool, "arguments": {}}})
}

async fn wait_until(what: &str, done: impl Fn() -> bool) {
    let deadline = tokio::time::Instant::now() + TIMEOUT;
    while !done() {
        assert!(tokio::time::Instant::now() < deadline, "timed out: {what}");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

fn event(message: Value) -> String {
    format!("event: message\ndata: {message}\n\n")
}

/// Answers each request with an empty result, or with nothing for a notification, except
/// a `tools/call` named `slow`, which it holds until the bridge closes it; `asks`, which
/// reports progress and asks the agent something, and answers once the agent has; and `cut`
/// and `broken`, whose event streams end before their answer, `broken`'s short of the length
/// it promised. An `initialize` opens a session, and a request naming another gets 404.
async fn serve(stream: TcpStream, fake: Fake) -> anyhow::Result<()> {
    let mut reader = BufReader::new(stream);
    let mut headers = HashMap::new();
    let mut request_line = String::new();
    reader.read_line(&mut request_line).await?;
    loop {
        let mut line = String::new();
        reader.read_line(&mut line).await?;
        let line = line.trim_end();
        if line.is_empty() {
            break;
        }
        if let Some((name, value)) = line.split_once(':') {
            headers.insert(name.trim().to_ascii_lowercase(), value.trim().to_string());
        }
    }
    let length: usize = headers
        .get("content-length")
        .and_then(|length| length.parse().ok())
        .unwrap_or(0);
    let mut body = vec![0; length];
    reader.read_exact(&mut body).await?;
    let body: Value = serde_json::from_slice(&body)?;
    if let Ok(mut received) = fake.received.lock() {
        received.push(Received {
            headers: headers.clone(),
            body: body.clone(),
        });
    }
    let mut session_header = String::new();
    if body["method"] == "initialize" {
        let opened = format!("session-{}", fake.count("initialize"));
        session_header = format!("Mcp-Session-Id: {opened}\r\n");
        if let Ok(mut session) = fake.session.lock() {
            *session = Some(opened);
        }
    } else if let Some(named) = headers.get("mcp-session-id") {
        let open = fake.session.lock().ok().and_then(|open| open.clone());
        if open.as_ref() != Some(named) {
            let refusal = "HTTP/1.1 404 Not Found\r\nContent-Type: text/plain\r\n\
                           Content-Length: 7\r\nConnection: close\r\n\r\nexpired";
            reader.get_mut().write_all(refusal.as_bytes()).await?;
            reader.get_mut().shutdown().await?;
            return Ok(());
        }
    }
    if body["method"] == "tools/call" && body["params"]["name"] == "slow" {
        let mut rest = Vec::new();
        reader.read_to_end(&mut rest).await?;
        if let Ok(mut closed) = fake.slow_closed.lock() {
            *closed = true;
        }
        return Ok(());
    }
    let progress = event(json!({"jsonrpc": "2.0", "method": "notifications/progress",
                                "params": {"progressToken": 1, "progress": 1}}));
    match body["params"]["name"].as_str() {
        Some("asks") => {
            let question = event(json!({"jsonrpc": "2.0", "id": "ask-1",
                                        "method": "elicitation/create", "params": {}}));
            reader
                .get_mut()
                .write_all(format!("{EVENT_STREAM}\r\n{progress}{question}").as_bytes())
                .await?;
            wait_until("the agent's answer reaches the relay", || {
                fake.received()
                    .iter()
                    .any(|got| got.body["id"] == "ask-1" && got.body.get("result").is_some())
            })
            .await;
            let answer = event(json!({"jsonrpc": "2.0", "id": body["id"],
                                      "result": {"asked": true}}));
            reader.get_mut().write_all(answer.as_bytes()).await?;
            reader.get_mut().shutdown().await?;
            return Ok(());
        }
        Some(name @ ("cut" | "broken")) => {
            let length = match name {
                "broken" => "Content-Length: 100000\r\n",
                _ => "",
            };
            reader
                .get_mut()
                .write_all(format!("{EVENT_STREAM}{length}\r\n{progress}").as_bytes())
                .await?;
            reader.get_mut().shutdown().await?;
            return Ok(());
        }
        _ => {}
    }
    // What the agent answers a server's request has an id too, and no method.
    let response = match body.get("method").and(body.get("id")) {
        Some(id) => {
            let answer = json!({"jsonrpc": "2.0", "id": id, "result": {}}).to_string();
            format!(
                "HTTP/1.1 200 OK\r\n{session_header}Content-Type: application/json\r\n\
                 Content-Length: {}\r\n\
                 Connection: close\r\n\r\n{answer}",
                answer.len()
            )
        }
        None => "HTTP/1.1 202 Accepted\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".into(),
    };
    reader.get_mut().write_all(response.as_bytes()).await?;
    reader.get_mut().shutdown().await?;
    Ok(())
}

/// A 2026-07-28 client's requests carry the version their `_meta` names and their method
/// (and target) in headers, the version holds for that request alone, and cancelling one
/// closes its HTTP request with no answer.
#[tokio::test(flavor = "multi_thread")]
async fn mcp_stdio_bridge_speaks_2026_07_28() {
    let mut bridge = Bridge::start().await;
    let fake = bridge.fake.clone();
    let meta = json!({
        "io.modelcontextprotocol/protocolVersion": "2026-07-28",
        "io.modelcontextprotocol/clientCapabilities": {},
        "io.modelcontextprotocol/clientInfo": {"name": "agent", "version": "1.0.0"},
    });
    let lines = [
        json!({"jsonrpc": "2.0", "id": 1, "method": "server/discover",
               "params": {"_meta": meta}}),
        json!({"jsonrpc": "2.0", "id": 2, "method": "tools/call",
               "params": {"name": "café", "arguments": {}, "_meta": meta}}),
        json!({"jsonrpc": "2.0", "id": 7, "method": "tools/call",
               "params": {"name": "slow", "arguments": {}, "_meta": meta}}),
    ];
    let [discover, call, slow] = lines;
    bridge.send(discover).await;
    assert_eq!(bridge.next().await["id"], 1);
    bridge.send(call).await;
    assert_eq!(bridge.next().await["id"], 2);
    bridge.send(slow).await;
    wait_until("the slow call reaches the relay", || {
        fake.received().len() == 3
    })
    .await;
    let cancel = json!({"jsonrpc": "2.0", "method": "notifications/cancelled",
                        "params": {"requestId": 7}});
    // A request without a claim of its own: the earlier ones' version isn't kept.
    let ping = json!({"jsonrpc": "2.0", "id": 8, "method": "ping"});
    bridge.send(cancel).await;
    bridge.send(ping).await;
    wait_until("the slow call is closed", || fake.slow_closed()).await;
    assert_eq!(bridge.next().await["id"], 8);
    let rest = bridge.finish().await;
    assert!(
        rest.is_empty(),
        "the cancelled call isn't answered: {rest:?}"
    );

    let received = fake.received();
    let header = |index: usize, name: &str| received[index].headers.get(name).cloned();
    let methods: Vec<Value> = received
        .iter()
        .map(|got| got.body["method"].clone())
        .collect();
    assert_eq!(
        methods,
        ["server/discover", "tools/call", "tools/call", "ping"],
        "the cancellation stays with the bridge"
    );
    for index in 0..3 {
        assert_eq!(
            header(index, "mcp-protocol-version").as_deref(),
            Some("2026-07-28")
        );
    }
    assert_eq!(header(3, "mcp-protocol-version"), None);
    assert_eq!(header(0, "mcp-method").as_deref(), Some("server/discover"));
    assert_eq!(header(0, "mcp-name"), None);
    assert_eq!(header(1, "mcp-method").as_deref(), Some("tools/call"));
    assert_eq!(
        header(1, "mcp-name").as_deref(),
        Some("=?base64?Y2Fmw6k=?=")
    );
    assert_eq!(header(2, "mcp-name").as_deref(), Some("slow"));
    assert_eq!(header(3, "mcp-method").as_deref(), Some("ping"));
}

/// A server that asks the agent something in the middle of a call hears the answer while the
/// call waits, other calls go on beside it, and a client of an older revision cancels a call
/// by telling the server.
#[tokio::test(flavor = "multi_thread")]
async fn a_waiting_call_holds_up_neither_the_agents_answer_nor_other_calls() {
    let mut bridge = Bridge::start().await;
    let fake = bridge.fake.clone();
    bridge.send(call(1, "asks")).await;
    assert_eq!(bridge.next().await["method"], "notifications/progress");
    let question = bridge.next().await;
    assert_eq!(question["method"], "elicitation/create");
    bridge.send(call(2, "echo")).await;
    assert_eq!(bridge.next().await["id"], 2, "answered beside the first");
    bridge
        .send(json!({"jsonrpc": "2.0", "id": question["id"],
                     "result": {"action": "decline"}}))
        .await;
    let answer = bridge.next().await;
    assert_eq!(answer["id"], 1);
    assert_eq!(answer["result"]["asked"], true, "{answer}");

    bridge.send(call(3, "slow")).await;
    wait_until("the slow call reaches the relay", || {
        fake.count("tools/call") == 3
    })
    .await;
    bridge
        .send(
            json!({"jsonrpc": "2.0", "method": "notifications/cancelled",
                     "params": {"requestId": 3}}),
        )
        .await;
    wait_until("the server is told of the cancel", || {
        fake.count("notifications/cancelled") == 1
    })
    .await;
    let rest = bridge.finish().await;
    assert!(
        rest.is_empty(),
        "the cancelled call isn't answered: {rest:?}"
    );
}

/// A call whose event stream ends, or breaks, before its answer gets an error, and the
/// server's other tools still work.
#[tokio::test(flavor = "multi_thread")]
async fn a_call_whose_stream_ends_early_gets_an_error() {
    let mut bridge = Bridge::start().await;
    for (id, tool) in [(1, "cut"), (2, "broken")] {
        bridge.send(call(id, tool)).await;
        assert_eq!(bridge.next().await["method"], "notifications/progress");
        let answer = bridge.next().await;
        assert_eq!(answer["id"], id, "{tool}: {answer}");
        assert_eq!(answer["error"]["code"], -32003, "{tool}: {answer}");
    }
    bridge.send(call(3, "echo")).await;
    let answer = bridge.next().await;
    assert_eq!(answer["id"], 3);
    assert!(answer.get("result").is_some(), "{answer}");
}

/// Once the server forgets the session, calls open one new session between them and go
/// through, and the agent hears nothing of it.
#[tokio::test(flavor = "multi_thread")]
async fn an_expired_session_is_opened_again() {
    let mut bridge = Bridge::start().await;
    let fake = bridge.fake.clone();
    bridge
        .send(json!({"jsonrpc": "2.0", "id": 1, "method": "initialize",
                     "params": {"protocolVersion": "2025-06-18", "capabilities": {}}}))
        .await;
    bridge
        .send(json!({"jsonrpc": "2.0", "method": "notifications/initialized"}))
        .await;
    bridge.send(call(2, "echo")).await;
    assert_eq!(bridge.next().await["id"], 1);
    assert_eq!(bridge.next().await["id"], 2);
    let methods: Vec<Value> = fake
        .received()
        .iter()
        .map(|got| got.body["method"].clone())
        .collect();
    assert_eq!(
        methods,
        ["initialize", "notifications/initialized", "tools/call"]
    );

    fake.expire_session();
    bridge.send(call(3, "echo")).await;
    bridge.send(call(4, "echo")).await;
    let mut answered = Vec::new();
    for _ in 0..2 {
        let answer = bridge.next().await;
        assert!(answer.get("result").is_some(), "{answer}");
        answered.push(answer["id"].as_u64());
    }
    answered.sort();
    assert_eq!(answered, [Some(3), Some(4)]);
    let rest = bridge.finish().await;
    assert!(rest.is_empty(), "nothing else reaches the agent: {rest:?}");
    assert_eq!(fake.count("initialize"), 2);
    assert_eq!(fake.count("notifications/initialized"), 2);
}
