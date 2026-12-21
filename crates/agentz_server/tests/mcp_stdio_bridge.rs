//! The real `agentz-server mcp-bridge --server <name>` against a fake relay: the headers
//! it sends for MCP 2026-07-28 requests, and how it cancels one.

use std::collections::HashMap;
use std::process::Stdio;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt as _, AsyncReadExt as _, AsyncWriteExt as _, BufReader};
use tokio::net::{TcpListener, TcpStream};

const TIMEOUT: Duration = Duration::from_secs(20);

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
}

async fn wait_until(what: &str, done: impl Fn() -> bool) {
    let deadline = tokio::time::Instant::now() + TIMEOUT;
    while !done() {
        assert!(tokio::time::Instant::now() < deadline, "timed out: {what}");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

/// Answers each request with an empty result, or with nothing for a notification, except
/// a `tools/call` named `slow`, which it holds until the bridge closes it.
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
            headers,
            body: body.clone(),
        });
    }
    if body["method"] == "tools/call" && body["params"]["name"] == "slow" {
        let mut rest = Vec::new();
        reader.read_to_end(&mut rest).await?;
        if let Ok(mut closed) = fake.slow_closed.lock() {
            *closed = true;
        }
        return Ok(());
    }
    let response = match body.get("id") {
        Some(id) => {
            let answer = json!({"jsonrpc": "2.0", "id": id, "result": {}}).to_string();
            format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\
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

    let mut bridge = tokio::process::Command::new(env!("CARGO_BIN_EXE_agentz-server"))
        .args(["mcp-bridge", "--server", "fake"])
        .env("AGENTZ_MCP_PORT", port.to_string())
        .env("AGENTZ_MCP_TOKEN", "session-credential")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .expect("the bridge starts");
    let mut stdin = bridge.stdin.take().expect("stdin");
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
    for line in lines {
        stdin
            .write_all(format!("{line}\n").as_bytes())
            .await
            .expect("writing");
    }
    wait_until("the slow call reaches the relay", || {
        fake.received().len() == 3
    })
    .await;
    let cancel = json!({"jsonrpc": "2.0", "method": "notifications/cancelled",
                        "params": {"requestId": 7}});
    // A request without a claim of its own: the earlier ones' version isn't kept.
    let ping = json!({"jsonrpc": "2.0", "id": 8, "method": "ping"});
    stdin
        .write_all(format!("{cancel}\n{ping}\n").as_bytes())
        .await
        .expect("writing");
    wait_until("the slow call is closed", || fake.slow_closed()).await;
    drop(stdin);

    let mut stdout = bridge.stdout.take().expect("stdout");
    let mut output = String::new();
    tokio::time::timeout(TIMEOUT, stdout.read_to_string(&mut output))
        .await
        .expect("the bridge ends")
        .expect("reading stdout");
    let status = tokio::time::timeout(TIMEOUT, bridge.wait())
        .await
        .expect("the bridge exits")
        .expect("waiting");
    assert!(status.success(), "{status}");

    let answered: Vec<Value> = output
        .lines()
        .map(|line| serde_json::from_str::<Value>(line).expect("a JSON line")["id"].clone())
        .collect();
    assert_eq!(answered, [json!(1), json!(2), json!(8)], "{output}");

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
