//! The `/mcp/up/<name>` relay, against a real `TestServer` (a real `ReqwestClient`) and
//! [`fake`]'s loopback OAuth + MCP server: an agent session's credential trades for the
//! machine's grant on each hop, policy and bodies are bounded at the gate, session ids
//! are owned per route, streams end when the sign-in does, and a rejected or due token
//! is renewed single-flight and retried once. The session credential itself is what the
//! mock agent is given — `mcp-show` asks it for the entry it received (never the
//! machine's token).

use std::collections::BTreeMap;

use agentz_protocol::accounts::{AccountId, AgentAccount};
use agentz_protocol::agents::AgentId;
use agentz_protocol::mcp_servers::{McpServer, McpTransport};
use agentz_protocol::mcp_sign_in::{McpSignInRequest, McpSignInState, McpSignInStatus};
use agentz_protocol::thread::Entry;
use serde_json::json;
use url::Url;

use anyhow::Result;
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};

use super::mcp_auth::fake::{FakeOAuth, Registration};

use super::*;

/// A server with agent control on, so sessions get relay routes; the bridge binary is
/// never spawned (the mock takes HTTP when the test needs it).
pub(super) fn start_server_with(http_capable: bool) -> TestServer {
    let mut command = mock_agent().expect("python3 (the mock agent) on PATH");
    if http_capable {
        command.env.insert("MOCK_MCP_HTTP".into(), "1".into());
    }
    let data_dir = tempfile::tempdir().expect("data dir");
    let control = crate::AgentControl {
        executable: PathBuf::from("/bin/true"),
        socket: data_dir.path().join("server.sock"),
    };
    TestServer::start_with_config(
        data_dir,
        tempfile::tempdir().expect("project dir"),
        command,
        mock_accounts(),
        Some(control),
        |config| {
            config.http_client = Arc::new(reqwest_client::ReqwestClient::new());
        },
    )
    .expect("the test server to start")
}

pub(super) fn remote(name: &str, url: &str, headers: &[(&str, &str)]) -> McpServer {
    McpServer {
        name: name.into(),
        enabled: true,
        transport: McpTransport::Remote {
            url: url.into(),
            headers: headers
                .iter()
                .map(|(name, value)| (name.to_string(), value.to_string()))
                .collect(),
            oauth: None,
        },
        kept_off: Vec::new(),
        sign_in: None,
        missing_environment: Vec::new(),
    }
}

pub(super) async fn connect(server: &TestServer) -> TestClient {
    let mut client = server.connect().await;
    client.ok(Request::SubscribeSession).await;
    client
}

pub(super) async fn save(client: &mut TestClient, server: McpServer) {
    client
        .ok(Request::SaveMcpServer {
            replacing: None,
            server,
        })
        .await;
}

pub(super) fn sign_in(client: &TestClient, name: &str) -> Option<McpSignInStatus> {
    client.events.iter().rev().find_map(|event| match event {
        Event::McpServers(servers) => servers
            .iter()
            .find(|server| server.name == name)
            .and_then(|server| server.sign_in.clone()),
        _ => None,
    })
}

pub(super) async fn wait_for_sign_in(client: &mut TestClient, name: &str, state: McpSignInState) {
    client
        .wait_until(|client| sign_in(client, name).is_some_and(|status| status.state == state))
        .await;
}

/// The whole sign-in: save, probe's NeedsSignIn, Start, the browser steps, paste-back.
pub(super) async fn signed_in(client: &mut TestClient, fake: &FakeOAuth, name: &str) {
    save(client, remote(name, &fake.mcp_url, &[])).await;
    wait_for_sign_in(client, name, McpSignInState::NeedsSignIn).await;
    let authorization_url = match client
        .ok(Request::McpSignIn(McpSignInRequest::Start {
            server: name.into(),
            client_secret: None,
        }))
        .await
    {
        Response::McpSignInStarted { authorization_url } => {
            Url::parse(&authorization_url).expect("an authorization URL")
        }
        response => panic!("expected McpSignInStarted, got {response:?}"),
    };
    let authorize = raw_get(&authorization_url)
        .await
        .expect("authorize answered");
    assert_eq!(authorize.status, 302, "authorize redirects");
    let callback = raw_get(
        &Url::parse(authorize.headers.get("location").expect("a Location"))
            .expect("the redirect is a URL"),
    )
    .await
    .expect("the listener answered");
    assert_eq!(callback.status, 200, "the callback completed: {callback:?}");
    wait_for_sign_in(client, name, McpSignInState::SignedIn).await;
}

/// A thread's session on the mock agent, and the `mcpServers` entry it was handed for
/// `name` — its loopback `url` and `Bearer` session credential.
pub(super) async fn session_server_entry(
    client: &mut TestClient,
    server: &TestServer,
    name: &str,
) -> (serde_json::Value, ThreadId) {
    let thread_id = client.create_thread(server).await;
    let connection = ConnectionId::Thread(thread_id);
    client.subscribe_thread(connection).await;
    client
        .ok(Request::Prompt {
            connection,
            prompt: PromptPart::text(format!("mcp-show {name}")),
            message_id: None,
        })
        .await;
    client
        .wait_until(|client| {
            let thread = client.thread(connection);
            !thread.is_working() && matches!(thread.entries().last(), Some(Entry::AgentMessage(_)))
        })
        .await;
    let answer = client
        .thread(connection)
        .entries()
        .iter()
        .rev()
        .find_map(|entry| match entry {
            Entry::AgentMessage(text) => text.strip_prefix("MCP: ").map(str::to_string),
            _ => None,
        })
        .expect("an MCP answer");
    let entry: serde_json::Value =
        serde_json::from_str(&answer).expect("the server's session entry is JSON");
    (entry, thread_id)
}

/// The bearer the session's entry carries (`Authorization: Bearer <session>`).
pub(super) fn session_bearer(entry: &serde_json::Value) -> String {
    entry["headers"]
        .as_array()
        .expect("headers")
        .iter()
        .find(|header| header["name"].as_str() == Some("Authorization"))
        .and_then(|header| header["value"].as_str())
        .and_then(|value| value.strip_prefix("Bearer "))
        .expect("a session bearer")
        .to_string()
}

/// The pages port, where `/mcp/up/` is answered (the data dir's `artifacts/server.json`).
pub(super) fn pages_port(server: &TestServer) -> u16 {
    let text = std::fs::read_to_string(server.data_dir.path().join("artifacts/server.json"))
        .expect("the pages server file");
    serde_json::from_str::<serde_json::Value>(&text).expect("json")["port"]
        .as_u64()
        .expect("a port") as u16
}

pub(super) fn relay_url(server: &TestServer, name: &str) -> Url {
    Url::parse(&format!(
        "http://127.0.0.1:{}/mcp/up/{}",
        pages_port(server),
        crate::mcp_servers::relay_path_name(name)
    ))
    .expect("a relay URL")
}

pub(super) struct RawResponse {
    pub(super) status: u16,
    pub(super) headers: BTreeMap<String, String>,
    pub(super) body: String,
}

impl std::fmt::Debug for RawResponse {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RawResponse")
            .field("status", &self.status)
            .field("headers", &self.headers)
            .finish()
    }
}

/// A bare HTTP request to a loopback page — full control over method, headers and body,
/// since the checks under test are the wire's.
pub(super) async fn raw_request(
    method: &str,
    url: &Url,
    headers: &[(&str, String)],
    body: &[u8],
) -> Result<RawResponse> {
    let host = url.host_str().expect("a host").to_string();
    let port = url.port_or_known_default().expect("a port");
    let mut target = url.path().to_string();
    if let Some(query) = url.query() {
        target += &format!("?{query}");
    }
    let mut request = format!("{method} {target} HTTP/1.1\r\nHost: {host}:{port}\r\n");
    for (name, value) in headers {
        request += &format!("{name}: {value}\r\n");
    }
    request += &format!(
        "Content-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    );
    let mut stream = tokio::net::TcpStream::connect((host.as_str(), port)).await?;
    stream.write_all(request.as_bytes()).await?;
    stream.write_all(body).await?;
    let mut raw = Vec::new();
    stream.read_to_end(&mut raw).await?;
    let text = String::from_utf8_lossy(&raw).into_owned();
    let (head, body) = text.split_once("\r\n\r\n").expect("a response head");
    let mut lines = head.lines();
    let status: u16 = lines
        .next()
        .and_then(|line| line.split_whitespace().nth(1))
        .and_then(|word| word.parse().ok())
        .expect("a status line");
    let headers = lines
        .filter_map(|line| line.split_once(':'))
        .map(|(name, value)| (name.trim().to_lowercase(), value.trim().to_string()))
        .collect();
    Ok(RawResponse {
        status,
        headers,
        body: body.to_string(),
    })
}

pub(super) async fn raw_get(url: &Url) -> Result<RawResponse> {
    raw_request("GET", url, &[], &[]).await
}

/// A POST through the relay with the session credential.
pub(super) async fn relayed(url: &Url, bearer: &str, body: &[u8]) -> Result<RawResponse> {
    raw_request(
        "POST",
        url,
        &[
            ("Authorization", format!("Bearer {bearer}")),
            ("Content-Type", "application/json".to_string()),
            ("Accept", "application/json, text/event-stream".to_string()),
        ],
        body,
    )
    .await
}

/// An MCP request line's JSON-RPC payload.
pub(super) fn rpc(id: u64, method: &str) -> Vec<u8> {
    serde_json::to_vec(&json!({
        "jsonrpc": "2.0", "id": id, "method": method,
        "params": {"protocolVersion": "2025-06-18", "capabilities": {},
                   "clientInfo": {"name": "test", "version": "0"}}
    }))
    .expect("json")
}

#[tokio::test(flavor = "multi_thread")]
async fn relayed_calls_carry_the_grant_not_the_session() {
    let server = start_server_with(true);
    let fake = FakeOAuth::start(Registration::Dcr).await.expect("fake");
    let mut client = connect(&server).await;
    signed_in(&mut client, &fake, "fake").await;
    let (entry, _thread_id) = session_server_entry(&mut client, &server, "fake").await;
    let relayed_url = entry["url"].as_str().expect("the relayed url").to_string();
    assert!(
        relayed_url.starts_with("http://127.0.0.1:") && relayed_url.contains("/mcp/up/fake"),
        "the session's server is the relay, got {relayed_url}"
    );
    let bearer = session_bearer(&entry);
    let url = relay_url(&server, "fake");

    let before = fake.counts().4;
    let initialize = relayed(&url, &bearer, &rpc(1, "initialize"))
        .await
        .expect("initialize relayed");
    assert_eq!(initialize.status, 200, "relayed: {initialize:?}");
    assert!(initialize.headers.contains_key("mcp-session-id"));
    let call = relayed(&url, &bearer, &rpc(2, "tools/call"))
        .await
        .expect("tools/call relayed");
    assert_eq!(call.status, 200, "relayed: {call:?}");
    // The hop upstream carried the grant's access token, not the session credential.
    assert_eq!(fake.last_mcp_token(), fake.access_token());
    assert_eq!(fake.counts().4, before, "no unauthed call got through");
}

#[tokio::test(flavor = "multi_thread")]
async fn the_gate_checks_the_session_the_route_and_the_head() {
    let server = start_server_with(true);
    let fake = FakeOAuth::start(Registration::Dcr).await.expect("fake");
    let mut client = connect(&server).await;
    signed_in(&mut client, &fake, "fake").await;
    let (entry, _thread_id) = session_server_entry(&mut client, &server, "fake").await;
    let bearer = session_bearer(&entry);
    let url = relay_url(&server, "fake");

    // No bearer, a wrong bearer, and a name the session wasn't given.
    for (bearer, name, status) in [
        (None, "fake", 401),
        (Some("not-the-session"), "fake", 403),
        (Some(bearer.as_str()), "nosuch", 404),
    ] {
        let headers: Vec<(&str, String)> = bearer
            .map(|bearer| ("Authorization", format!("Bearer {bearer}")))
            .into_iter()
            .collect();
        let answer = raw_request(
            "POST",
            &relay_url(&server, name),
            &headers,
            &rpc(1, "initialize"),
        )
        .await
        .expect("answered");
        assert_eq!(answer.status, status, "{name}: {answer:?}");
    }
    // A browser's request carries Origin; the relay refuses it outright.
    let answer = raw_request(
        "POST",
        &url,
        &[
            ("Authorization", format!("Bearer {bearer}")),
            ("Origin", "http://127.0.0.1".to_string()),
        ],
        &rpc(1, "initialize"),
    )
    .await
    .expect("answered");
    assert_eq!(answer.status, 403);
    // Only MCP's methods; only one Mcp-Session-Id; only owned ids; only 8 MiB.
    let answer = raw_request(
        "PUT",
        &url,
        &[("Authorization", format!("Bearer {bearer}"))],
        &[],
    )
    .await
    .expect("answered");
    assert_eq!(answer.status, 405);
    let answer = raw_request(
        "POST",
        &url,
        &[
            ("Authorization", format!("Bearer {bearer}")),
            ("Mcp-Session-Id", "a".to_string()),
            ("Mcp-Session-Id", "b".to_string()),
        ],
        &rpc(1, "initialize"),
    )
    .await
    .expect("answered");
    assert_eq!(answer.status, 400);
    let answer = raw_request(
        "POST",
        &url,
        &[
            ("Authorization", format!("Bearer {bearer}")),
            ("Mcp-Session-Id", "not-issued-here".to_string()),
        ],
        &rpc(1, "initialize"),
    )
    .await
    .expect("answered");
    assert_eq!(answer.status, 404);
    let answer = raw_request(
        "POST",
        &url,
        &[("Authorization", format!("Bearer {bearer}"))],
        &vec![b'x'; 9 * 1024 * 1024],
    )
    .await
    .expect("answered");
    assert_eq!(answer.status, 413);
}

#[tokio::test(flavor = "multi_thread")]
async fn sessions_own_only_their_own_upstream_sessions() {
    let server = start_server_with(true);
    let fake = FakeOAuth::start(Registration::Dcr).await.expect("fake");
    let mut client = connect(&server).await;
    signed_in(&mut client, &fake, "fake").await;
    let url = relay_url(&server, "fake");

    // Two sessions: each gets its own bearer and its own upstream session id.
    let (entry_a, _a) = session_server_entry(&mut client, &server, "fake").await;
    let (entry_b, _b) = session_server_entry(&mut client, &server, "fake").await;
    let bearer_a = session_bearer(&entry_a);
    let bearer_b = session_bearer(&entry_b);
    assert_ne!(bearer_a, bearer_b);
    let own = relayed(&url, &bearer_a, &rpc(1, "initialize"))
        .await
        .expect("a's initialize");
    assert_eq!(own.status, 200);
    let session_b = relayed(&url, &bearer_b, &rpc(1, "initialize"))
        .await
        .expect("b's initialize")
        .headers
        .get("mcp-session-id")
        .expect("b's session id")
        .clone();
    // B's session id under A's credential is foreign: not found, not forwarded.
    let answer = raw_request(
        "POST",
        &url,
        &[
            ("Authorization", format!("Bearer {bearer_a}")),
            ("Mcp-Session-Id", session_b.clone()),
        ],
        &rpc(2, "tools/call"),
    )
    .await
    .expect("answered");
    assert_eq!(answer.status, 404);
    // B's own session id under B's credential passes.
    let answer = raw_request(
        "POST",
        &url,
        &[
            ("Authorization", format!("Bearer {bearer_b}")),
            ("Mcp-Session-Id", session_b),
        ],
        &rpc(2, "tools/call"),
    )
    .await
    .expect("answered");
    assert_eq!(answer.status, 200);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_due_token_is_renewed_before_the_hop() {
    let server = start_server_with(true);
    // One-second tokens are always inside the renewal window.
    let fake = FakeOAuth::start_with(Registration::Dcr, 1)
        .await
        .expect("fake");
    let mut client = connect(&server).await;
    signed_in(&mut client, &fake, "fake").await;
    let (entry, _thread_id) = session_server_entry(&mut client, &server, "fake").await;
    let bearer = session_bearer(&entry);
    let url = relay_url(&server, "fake");

    let answer = relayed(&url, &bearer, &rpc(1, "initialize"))
        .await
        .expect("relayed");
    assert_eq!(answer.status, 200, "relayed: {answer:?}");
    assert_eq!(fake.refresh_calls(), 1, "one renewal before the hop");
    client
        .wait_until(|client| {
            sign_in(client, "fake").is_some_and(|status| status.renewed_at.is_some())
        })
        .await;
    let status = sign_in(&client, "fake").expect("a status");
    assert_eq!(status.state, McpSignInState::SignedIn);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_rejected_token_renews_once_under_concurrency() {
    let server = start_server_with(true);
    let fake = FakeOAuth::start(Registration::Dcr).await.expect("fake");
    let mut client = connect(&server).await;
    signed_in(&mut client, &fake, "fake").await;
    let (entry, _thread_id) = session_server_entry(&mut client, &server, "fake").await;
    let bearer = session_bearer(&entry);
    let url = relay_url(&server, "fake");

    // The current token dies for both calls of the burst: they share the one renewal, or
    // one that comes after it finished takes the renewed token without another. Only that
    // token dies (not the next two calls, whatever they carry), or under load the first
    // call's retry could take the second 401 and end the sign-in under the other.
    fake.kill_access_tokens();
    let first_body = rpc(1, "tools/call");
    let second_body = rpc(2, "tools/call");
    let (first, second) = futures::join!(
        relayed(&url, &bearer, &first_body),
        relayed(&url, &bearer, &second_body),
    );
    assert_eq!(first.expect("first").status, 200);
    assert_eq!(second.expect("second").status, 200);
    assert_eq!(fake.refresh_calls(), 1, "the burst shared one renewal");
    // The rows still say SignedIn, with the renewal's stamp.
    let status = sign_in(&client, "fake").expect("a status");
    assert_eq!(status.state, McpSignInState::SignedIn);
}

/// A call whose sign-in ends while upstream is still answering it is answered, told to try
/// again, rather than left with its connection closed.
#[tokio::test(flavor = "multi_thread")]
async fn a_call_whose_sign_in_ends_on_its_way_is_answered() {
    let server = start_server_with(true);
    let fake = FakeOAuth::start(Registration::Dcr).await.expect("fake");
    let mut client = connect(&server).await;
    signed_in(&mut client, &fake, "fake").await;
    let (entry, _thread_id) = session_server_entry(&mut client, &server, "fake").await;
    let bearer = session_bearer(&entry);
    let url = relay_url(&server, "fake");

    fake.hold_mcp_answers(true);
    let calls = fake.mcp_calls();
    let call = tokio::spawn({
        let url = url.clone();
        async move { relayed(&url, &bearer, &rpc(1, "tools/call")).await }
    });
    let deadline = std::time::Instant::now() + TIMEOUT;
    while fake.mcp_calls() == calls {
        assert!(
            std::time::Instant::now() < deadline,
            "the call reached upstream"
        );
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
    client
        .ok(Request::McpSignIn(McpSignInRequest::LogOut {
            server: "fake".into(),
        }))
        .await;
    let answer = tokio::time::timeout(TIMEOUT, call)
        .await
        .expect("answered in time")
        .expect("the call's task")
        .expect("answered");
    fake.hold_mcp_answers(false);
    assert_eq!(answer.status, 503, "{answer:?}");
    assert!(answer.body.contains("try again"), "{}", answer.body);
}

/// An agent cancels a call by closing its request: the relay closes the one upstream too,
/// whether the server hasn't answered yet or its answer is still streaming.
#[tokio::test(flavor = "multi_thread")]
async fn a_call_the_agent_closes_is_closed_upstream() {
    let server = start_server_with(true);
    let fake = FakeOAuth::start(Registration::Dcr).await.expect("fake");
    let mut client = connect(&server).await;
    signed_in(&mut client, &fake, "fake").await;
    let (entry, _thread_id) = session_server_entry(&mut client, &server, "fake").await;
    let bearer = session_bearer(&entry);
    let port = pages_port(&server);
    let body = rpc(1, "tools/call");
    let head = format!(
        "POST /mcp/up/fake HTTP/1.1\r\nHost: 127.0.0.1\r\nAuthorization: Bearer {bearer}\r\nAccept: application/json, text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    );
    let start_call = async || {
        let mut stream = tokio::net::TcpStream::connect(("127.0.0.1", port))
            .await
            .expect("connected");
        stream.write_all(head.as_bytes()).await.expect("written");
        stream.write_all(&body).await.expect("body written");
        stream
    };

    fake.hold_mcp_answers(true);
    let calls = fake.mcp_calls();
    let unanswered = start_call().await;
    eventually("the call reaches upstream", || fake.mcp_calls() > calls).await;
    drop(unanswered);
    eventually("the unanswered call is closed", || {
        fake.mcp_calls_left() == 1
    })
    .await;

    fake.hold_mcp_answers(false);
    fake.hold_sse_open(true);
    let mut streaming = start_call().await;
    let mut seen = Vec::new();
    tokio::time::timeout(TIMEOUT, async {
        while !String::from_utf8_lossy(&seen).contains("data:") {
            let mut chunk = [0u8; 1024];
            let read = streaming.read(&mut chunk).await.expect("stream reads");
            assert!(read > 0, "the held-open stream stayed open");
            seen.extend_from_slice(&chunk[..read]);
        }
    })
    .await
    .expect("the answer starts");
    drop(streaming);
    eventually("the streaming call is closed", || {
        fake.mcp_calls_left() == 2
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn an_invalid_grant_ends_the_sign_in() {
    let server = start_server_with(true);
    let fake = FakeOAuth::start(Registration::Dcr).await.expect("fake");
    let mut client = connect(&server).await;
    signed_in(&mut client, &fake, "fake").await;
    let (entry, _thread_id) = session_server_entry(&mut client, &server, "fake").await;
    let bearer = session_bearer(&entry);
    let url = relay_url(&server, "fake");

    // The token dies, and its refresh is invalid_grant: the grant is gone, the agent is
    // told the sign-in ended, and the row says Expired.
    fake.fail_mcp(1);
    fake.set_refresh_error(Some("invalid_grant"));
    let answer = relayed(&url, &bearer, &rpc(1, "tools/call"))
        .await
        .expect("answered");
    assert_eq!(answer.status, 401, "{answer:?}");
    assert!(
        answer.body.contains("sign-in"),
        "the agent reads a sign-in error: {answer:?}"
    );
    wait_for_sign_in(&mut client, "fake", McpSignInState::Expired).await;
    assert_eq!(fake.refresh_calls(), 1);
}

/// A renewal that fails for now leaves the sign-in: the refused token isn't sent again, which
/// would end it, and the next call renews.
#[tokio::test(flavor = "multi_thread")]
async fn a_renewal_that_fails_for_now_keeps_the_sign_in() {
    let server = start_server_with(true);
    let fake = FakeOAuth::start(Registration::Dcr).await.expect("fake");
    let mut client = connect(&server).await;
    signed_in(&mut client, &fake, "fake").await;
    let (entry, _thread_id) = session_server_entry(&mut client, &server, "fake").await;
    let bearer = session_bearer(&entry);
    let url = relay_url(&server, "fake");

    fake.fail_mcp(1);
    fake.set_refresh_error(Some("server_error"));
    let answer = relayed(&url, &bearer, &rpc(1, "tools/call"))
        .await
        .expect("answered");
    assert_eq!(answer.status, 503, "{answer:?}");
    wait_for_sign_in(&mut client, "fake", McpSignInState::SignedIn).await;

    fake.fail_mcp(1);
    fake.set_refresh_error(None);
    let answer = relayed(&url, &bearer, &rpc(2, "tools/call"))
        .await
        .expect("answered");
    assert_eq!(answer.status, 200, "{answer:?}");
    assert_eq!(fake.refresh_calls(), 2);
}

#[tokio::test(flavor = "multi_thread")]
async fn signing_out_ends_the_open_stream() {
    let server = start_server_with(true);
    let fake = FakeOAuth::start(Registration::Dcr).await.expect("fake");
    let mut client = connect(&server).await;
    signed_in(&mut client, &fake, "fake").await;
    let (entry, _thread_id) = session_server_entry(&mut client, &server, "fake").await;
    let bearer = session_bearer(&entry);
    let url = relay_url(&server, "fake");

    // An SSE GET through the relay stays open with heartbeats — until Log Out ends the
    // credential's streams.
    let mut stream = tokio::net::TcpStream::connect((
        url.host_str().expect("host"),
        url.port_or_known_default().expect("port"),
    ))
    .await
    .expect("connected");
    stream
        .write_all(
            format!(
                "GET /mcp/up/fake HTTP/1.1\r\nHost: 127.0.0.1\r\nAuthorization: Bearer {bearer}\r\nAccept: text/event-stream\r\nConnection: close\r\n\r\n"
            )
            .as_bytes(),
        )
        .await
        .expect("written");
    let mut seen = Vec::new();
    tokio::time::timeout(std::time::Duration::from_secs(5), async {
        while !seen.windows(2).any(|window| window == b"\n\n") {
            let mut chunk = [0u8; 1024];
            let read = stream.read(&mut chunk).await.expect("stream reads");
            assert!(read > 0, "the stream stayed open");
            seen.extend_from_slice(&chunk[..read]);
        }
    })
    .await
    .expect("the stream answered events");
    assert!(String::from_utf8_lossy(&seen).contains("data:"));

    client
        .ok(Request::McpSignIn(McpSignInRequest::LogOut {
            server: "fake".into(),
        }))
        .await;
    wait_for_sign_in(&mut client, "fake", McpSignInState::NeedsSignIn).await;
    // The stream on the dead credential is closed from under the agent.
    let mut rest = Vec::new();
    let closed = tokio::time::timeout(std::time::Duration::from_secs(5), async {
        stream.read_to_end(&mut rest).await
    })
    .await;
    assert!(closed.is_ok(), "the stream ended after log out");
}

#[tokio::test(flavor = "multi_thread")]
async fn missing_environment_skips_the_server_and_says_so() {
    // A variable the environment is sure not to name — and one it does, for the fill.
    let missing = "AGENTZ_TEST_DEFINITELY_UNSET";
    if std::env::var_os(missing).is_some() {
        unsafe { std::env::remove_var(missing) };
    }
    unsafe { std::env::set_var("AGENTZ_TEST_MCP_FILL", "filled") };
    let server = start_server_with(true);
    let mut client = connect(&server).await;
    save(
        &mut client,
        remote(
            "needing",
            "https://example.com/mcp",
            &[("X-Key", "${AGENTZ_TEST_DEFINITELY_UNSET}")],
        ),
    )
    .await;
    save(
        &mut client,
        remote(
            "filled",
            "https://example.com/mcp",
            &[("X-Key", "${AGENTZ_TEST_MCP_FILL}-tail")],
        ),
    )
    .await;
    client
        .wait_until(|client| {
            client.events.iter().rev().find_map(|event| match event {
                Event::McpServers(servers) => {
                    let needing = servers.iter().find(|server| server.name == "needing")?;
                    let filled = servers.iter().find(|server| server.name == "filled")?;
                    Some(
                        needing.missing_environment == ["AGENTZ_TEST_DEFINITELY_UNSET"]
                            && filled.missing_environment.is_empty(),
                    )
                }
                _ => None,
            }) == Some(true)
        })
        .await;
    // The session gets `filled` (direct — no sign-in, nothing configured needing the
    // relay for it? no: it IS routed) — and `needing` is skipped entirely.
    let (filled_entry, _t) = session_server_entry(&mut client, &server, "filled").await;
    assert!(filled_entry["name"].as_str() == Some("filled"));
    let (missing_entry, _t) = session_server_entry(&mut client, &server, "needing").await;
    assert!(
        missing_entry.is_null(),
        "a missing variable skips the server"
    );
}

/// A session with `MOCK_MCP_HTTP` on gets the relayed Http entry (the bridge's stdio
/// copy is dropped by `servers_the_agent_takes`); without it only the bridge goes.
#[tokio::test(flavor = "multi_thread")]
async fn the_transport_shapes_match_the_agent() {
    for http_capable in [true, false] {
        let server = start_server_with(http_capable);
        let fake = FakeOAuth::start(Registration::Dcr).await.expect("fake");
        let mut client = connect(&server).await;
        save(&mut client, remote("fake", &fake.mcp_url, &[])).await;
        let (entry, _thread_id) = session_server_entry(&mut client, &server, "fake").await;
        if http_capable {
            assert_eq!(entry["type"].as_str(), Some("http"));
            assert!(
                entry["url"]
                    .as_str()
                    .is_some_and(|url| url.contains("/mcp/up/fake"))
            );
        } else {
            // Stdio-only: the mcp-bridge copy, carrying the session's credentials.
            assert!(entry["url"].is_null());
            let args: Vec<String> = entry["args"]
                .as_array()
                .expect("args")
                .iter()
                .filter_map(|arg| arg.as_str().map(str::to_string))
                .collect();
            assert_eq!(args, ["mcp-bridge", "--server", "fake"]);
            let env: BTreeMap<String, String> = entry["env"]
                .as_array()
                .expect("env")
                .iter()
                .filter_map(|variable| {
                    Some((
                        variable["name"].as_str()?.to_string(),
                        variable["value"].as_str()?.to_string(),
                    ))
                })
                .collect();
            assert!(env.contains_key("AGENTZ_MCP_TOKEN") && env.contains_key("AGENTZ_MCP_PORT"));
        }
    }
}

/// A configured `Authorization` goes upstream exactly as written — the relay applies it
/// itself on the last hop and must not `Bearer`-prefix it again — and configured headers
/// the transport owns (hop-by-hop, framing, the session id) are never sent as written.
#[tokio::test(flavor = "multi_thread")]
async fn a_configured_authorization_goes_upstream_verbatim() {
    // Stdio-only: the agent's entry is the bridge, and its env carries the session
    // credential this test relays with (an HTTP-capable agent would go direct).
    let server = start_server_with(false);
    let fake = FakeOAuth::start(Registration::Dcr).await.expect("fake");
    let mut client = connect(&server).await;
    // A real token makes the upstream's auth check meaningful: `Bearer Bearer x` would
    // not parse to it at all.
    signed_in(&mut client, &fake, "mint").await;
    let token = fake.access_token().expect("a live token");
    // The configured Authorization is a complete value — `Bearer Bearer x` would not
    // parse to the token at all, so a doubled prefix fails the upstream's auth.
    let configured = format!("Bearer {token}");
    save(
        &mut client,
        remote(
            "stately",
            &fake.mcp_url,
            &[
                ("Authorization", configured.as_str()),
                ("X-Team", "blue"),
                ("Content-Length", "999"),
                ("Transfer-Encoding", "chunked"),
                ("Host", "evil.example"),
                ("Mcp-Session-Id", "forged"),
            ],
        ),
    )
    .await;

    let (entry, _thread_id) = session_server_entry(&mut client, &server, "stately").await;
    let bearer = entry["env"]
        .as_array()
        .expect("the bridge entry's env")
        .iter()
        .find(|variable| variable["name"].as_str() == Some("AGENTZ_MCP_TOKEN"))
        .and_then(|variable| variable["value"].as_str())
        .expect("the session credential")
        .to_string();
    let answer = relayed(
        &relay_url(&server, "stately"),
        &bearer,
        &rpc(1, "initialize"),
    )
    .await
    .expect("relayed");
    assert_eq!(answer.status, 200, "relayed: {answer:?}");

    let sent = fake.last_mcp_headers();
    assert_eq!(
        sent.get("authorization").map(String::as_str),
        Some(configured.as_str()),
        "the configured Authorization verbatim — no second Bearer: {sent:?}"
    );
    assert_eq!(
        sent.get("x-team").map(String::as_str),
        Some("blue"),
        "a plain configured header goes upstream: {sent:?}"
    );
    for (name, forged) in [
        ("content-length", "999"),
        ("transfer-encoding", "chunked"),
        ("mcp-session-id", "forged"),
        ("host", "evil.example"),
    ] {
        assert_ne!(
            sent.get(name).map(String::as_str),
            Some(forged),
            "the transport's own {name} is never sent as configured: {sent:?}"
        );
    }
}

/// `kept_off` ends the server's existing routes and streams at once — a session whose
/// account lost it finds the route gone, its open SSE stream closed.
#[tokio::test(flavor = "multi_thread")]
async fn keeping_off_drops_the_route_and_its_streams() {
    let server = start_server_with(true);
    let fake = FakeOAuth::start(Registration::Dcr).await.expect("fake");
    let mut client = connect(&server).await;
    signed_in(&mut client, &fake, "fake").await;
    let (entry, _thread_id) = session_server_entry(&mut client, &server, "fake").await;
    let bearer = session_bearer(&entry);
    let url = relay_url(&server, "fake");

    let mut stream = tokio::net::TcpStream::connect((
        url.host_str().expect("host"),
        url.port_or_known_default().expect("port"),
    ))
    .await
    .expect("connected");
    stream
        .write_all(
            format!(
                "GET /mcp/up/fake HTTP/1.1\r\nHost: 127.0.0.1\r\nAuthorization: Bearer {bearer}\r\nAccept: text/event-stream\r\nConnection: close\r\n\r\n"
            )
            .as_bytes(),
        )
        .await
        .expect("written");
    tokio::time::timeout(std::time::Duration::from_secs(5), async {
        let mut seen = Vec::new();
        while !seen.windows(2).any(|window| window == b"\n\n") {
            let mut chunk = [0u8; 1024];
            let read = stream.read(&mut chunk).await.expect("stream reads");
            assert!(read > 0, "the stream stayed open");
            seen.extend_from_slice(&chunk[..read]);
        }
    })
    .await
    .expect("the stream answered events");

    client
        .ok(Request::SetMcpServerKeptOff {
            name: "fake".into(),
            kept_off: vec![AgentAccount {
                agent_id: AgentId::new("mock"),
                account: Some(AccountId(1)),
            }],
        })
        .await;

    let mut rest = Vec::new();
    let closed = tokio::time::timeout(std::time::Duration::from_secs(5), async {
        stream.read_to_end(&mut rest).await
    })
    .await;
    assert!(closed.is_ok(), "the stream ended when kept off");
    let answer = relayed(&url, &bearer, &rpc(1, "initialize"))
        .await
        .expect("answered");
    assert_eq!(answer.status, 404, "the route is gone: {answer:?}");
}

/// The retry's 401 — on the token the renewal just produced — ends the sign-in for
/// good: the grant goes, the row says Expired, the agent reads the sign-in error.
#[tokio::test(flavor = "multi_thread")]
async fn a_second_rejection_ends_the_sign_in() {
    let server = start_server_with(true);
    let fake = FakeOAuth::start(Registration::Dcr).await.expect("fake");
    let mut client = connect(&server).await;
    signed_in(&mut client, &fake, "fake").await;
    let (entry, _thread_id) = session_server_entry(&mut client, &server, "fake").await;
    let bearer = session_bearer(&entry);
    let url = relay_url(&server, "fake");

    fake.fail_mcp(2);
    let answer = relayed(&url, &bearer, &rpc(1, "tools/call"))
        .await
        .expect("answered");
    assert_eq!(answer.status, 401, "{answer:?}");
    assert!(
        answer.body.contains("sign-in"),
        "the agent reads a sign-in error: {answer:?}"
    );
    assert_eq!(fake.refresh_calls(), 1, "the renewal ran once");
    wait_for_sign_in(&mut client, "fake", McpSignInState::Expired).await;
}

/// An upstream SSE answer streams through the relay as it arrives — split `data:` lines
/// and a mid-character write boundary included — and an upstream that holds the stream
/// open holds the relay's too (the bytes the agent got are its own to close).
#[tokio::test(flavor = "multi_thread")]
async fn a_split_sse_answer_streams_through_verbatim() {
    let server = start_server_with(true);
    let fake = FakeOAuth::start(Registration::Dcr).await.expect("fake");
    fake.set_sse_split(true);
    fake.hold_sse_open(true);
    let mut client = connect(&server).await;
    signed_in(&mut client, &fake, "fake").await;
    let (entry, _thread_id) = session_server_entry(&mut client, &server, "fake").await;
    let bearer = session_bearer(&entry);
    let url = relay_url(&server, "fake");

    let mut stream = tokio::net::TcpStream::connect((
        url.host_str().expect("host"),
        url.port_or_known_default().expect("port"),
    ))
    .await
    .expect("connected");
    let body = rpc(1, "tools/call");
    stream
        .write_all(
            format!(
                "POST /mcp/up/fake HTTP/1.1\r\nHost: 127.0.0.1\r\nAuthorization: Bearer {bearer}\r\nAccept: application/json, text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            )
            .as_bytes(),
        )
        .await
        .expect("written");
    stream.write_all(&body).await.expect("body written");

    let mut seen = Vec::new();
    tokio::time::timeout(std::time::Duration::from_secs(5), async {
        while !seen.windows(2).any(|window| window == b"\n\n") {
            let mut chunk = [0u8; 1024];
            let read = stream.read(&mut chunk).await.expect("stream reads");
            assert!(read > 0, "the held-open stream stayed open");
            seen.extend_from_slice(&chunk[..read]);
        }
    })
    .await
    .expect("the first event arrived before the stream ended");
    let text = String::from_utf8_lossy(&seen).into_owned();
    assert!(text.contains("data:"), "an SSE event: {text}");
    assert!(text.contains("calléd ✓"), "the event's text intact: {text}");

    // While the fake holds, nothing more comes; releasing it ends the relay's stream.
    let mut probe = [0u8; 64];
    let extra = tokio::time::timeout(std::time::Duration::from_millis(300), async {
        stream.read(&mut probe).await
    })
    .await;
    assert!(extra.is_err(), "the open stream held: {extra:?}");
    fake.hold_sse_open(false);
    let ended = tokio::time::timeout(std::time::Duration::from_secs(5), async {
        stream.read_to_end(&mut Vec::new()).await
    })
    .await;
    assert!(ended.is_ok(), "the stream ended when the fake released it");
}
