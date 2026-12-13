#![cfg(unix)]

//! Agent control end to end: the mock agent starts the real `agentz-server mcp-bridge` it's
//! given with its session and calls tools through it, and the CLI calls them as a thread.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use agentz_client::Connection;
use agentz_protocol::agents::AgentId;
use agentz_protocol::thread::{Entry, ThreadView};
use agentz_protocol::{ClientKind, ConnectionId, Event, Request, Response};
use agentz_server::{AgentControl, AgentDescription, CustomAgent, ServerConfig};
use futures::channel::mpsc;
use futures::{FutureExt as _, StreamExt as _};
use registry::AgentCommand;
use serde_json::{Value, json};

const TIMEOUT: Duration = Duration::from_secs(20);
const BRIDGE: &str = env!("CARGO_BIN_EXE_agentz-server");

fn mock_agent() -> Option<AgentCommand> {
    let path = std::env::var_os("PATH")?;
    let Some(python) = std::env::split_paths(&path)
        .map(|dir| dir.join("python3"))
        .find(|candidate| candidate.is_file())
    else {
        eprintln!("skipping: python3 not found");
        return None;
    };
    let script = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../agent_thread/test_support/mock_agent.py");
    Some(AgentCommand {
        path: python,
        args: vec![script.to_string_lossy().into_owned()],
        env: Default::default(),
        env_remove: Vec::new(),
    })
}

/// Sends the prompt and waits for the agent's answer, which the mock agent prefixes with
/// `MCP: `, and decodes the tool result in it.
async fn mcp_call(
    connection: &Connection,
    events: &mut mpsc::UnboundedReceiver<Event>,
    thread: ConnectionId,
    view: &mut ThreadView,
    text: &str,
) -> Value {
    let response = connection
        .request(Request::Prompt {
            connection: thread,
            prompt: agentz_protocol::PromptPart::text(text),
        })
        .await
        .expect("prompt");
    assert_eq!(response, Response::Ok);
    let answered = tokio::time::timeout(TIMEOUT, async {
        loop {
            let entries = view.entries();
            if !view.is_working()
                && let [.., Entry::UserMessage(prompt), Entry::AgentMessage(answer)] = entries
                && prompt == text
                && let Some(result) = answer.strip_prefix("MCP: ")
            {
                return result.to_string();
            }
            match events.next().await {
                Some(Event::Thread {
                    connection: updated,
                    update,
                }) if updated == thread => view.apply(update),
                Some(_) => {}
                None => panic!("the server closed the connection"),
            }
        }
    })
    .await
    .expect("timed out waiting for the agent's answer");
    serde_json::from_str(&answered).unwrap_or_else(|_| panic!("not a tool result: {answered}"))
}

#[tokio::test(flavor = "multi_thread")]
async fn agents_call_tools_through_the_mcp_bridge_and_the_cli() {
    let Some(command) = mock_agent() else {
        return;
    };
    let data_dir = tempfile::tempdir().expect("temp dir");
    let project_dir = tempfile::tempdir().expect("temp dir");
    let socket = data_dir.path().join("server.sock");
    // agentZ runs agents only on accounts it keeps.
    std::fs::create_dir_all(data_dir.path().join("agents")).expect("agents dir");
    std::fs::write(
        data_dir.path().join("agents/accounts.json"),
        json!({"mock": {"accounts": [{"id": 1}], "last_id": 1}}).to_string(),
    )
    .expect("the mock's account");
    let runtime = tokio::runtime::Handle::current();
    let server = agentz_server::start(
        runtime.clone(),
        ServerConfig {
            data_dir: data_dir.path().to_path_buf(),
            version: "0.0.0-test".into(),
            http_client: Arc::new(http_client::BlockedHttpClient),
            releases_url: "http://127.0.0.1:9".into(),
            shell_environment_ready: futures::future::ready(()).boxed().shared(),
            custom_agents: BTreeMap::from_iter([(
                AgentId::new("mock"),
                CustomAgent {
                    name: "Mock".into(),
                    command,
                    info: None,
                    accounts: Some(AgentDescription {
                        home_variables: BTreeMap::from([("MOCK_HOME".into(), String::new())]),
                        ..AgentDescription::default()
                    }),
                },
            )]),
            agent_control: Some(AgentControl {
                executable: PathBuf::from(BRIDGE),
                socket: socket.clone(),
            }),
            hands_pages_to_clients: false,
            terminal_shell: Some("/bin/sh".into()),
            agent_cli_home: None,
            title_generation_path: None,
            keep_awake: Vec::new(),
            restarts_to_update: false,
            listener: None,
            handed_over: None,
        },
    )
    .expect("server starts");
    let listener = tokio::net::UnixListener::bind(&socket).expect("listen");
    let accepting = server.clone();
    tokio::spawn(async move {
        while let Ok((stream, _)) = listener.accept().await {
            accepting.serve(stream);
        }
    });

    let (connection, mut client_events) =
        agentz_client::connect_local(&runtime, &socket, ClientKind::App, "0.0.0-test".into())
            .await
            .expect("connect");
    // Taking the events is what delivers the answers.
    let (event_sender, mut events) = mpsc::unbounded();
    tokio::spawn(async move {
        while let Some(event) = client_events.next().await {
            event_sender.unbounded_send(event).ok();
        }
    });
    let Response::ProjectAdded(project_id) = connection
        .request(Request::AddProject {
            path: project_dir.path().to_path_buf(),
        })
        .await
        .expect("add a project")
    else {
        panic!("expected a project");
    };
    let Response::ThreadCreated(thread_id) = connection
        .request(Request::CreateThread {
            project_id,
            agent_id: AgentId::new("mock"),
            workspace: Default::default(),
            account: Default::default(),

            config_options: Vec::new(),
        })
        .await
        .expect("create a thread")
    else {
        panic!("expected a thread");
    };
    let thread = ConnectionId::Thread(thread_id);
    let Response::Thread(mut view) = connection
        .request(Request::SubscribeThread(thread))
        .await
        .expect("subscribe")
    else {
        panic!("expected the thread");
    };

    // The agent's first tool, with the thread it was started for as the caller.
    let capabilities = mcp_call(&connection, &mut events, thread, &mut view, "mcp").await;
    assert_eq!(capabilities["currentThreadId"], json!(thread_id.0));

    let launched = mcp_call(
        &connection,
        &mut events,
        thread,
        &mut view,
        r#"mcp agentz_thread_launch {"prompt": "from the bridge"}"#,
    )
    .await;
    assert_eq!(launched["createdByThreadId"], json!(thread_id.0));
    let worker = launched["threadId"].as_u64().expect("a thread id");

    let delegated = mcp_call(
        &connection,
        &mut events,
        thread,
        &mut view,
        r#"mcp delegate_task {"task": "delegated"}"#,
    )
    .await;
    let task = delegated["taskId"].as_u64().expect("a task id");
    // It returns at once, and the CLI reads its result once it has ended.
    let status = tokio::time::timeout(TIMEOUT, async {
        loop {
            let output = child_process::output(
                tokio::process::Command::new(BRIDGE)
                    .args(["call", "task_status", &json!({"taskId": task}).to_string()])
                    .env("AGENTZ_SOCKET", &socket)
                    .env("AGENTZ_THREAD_ID", thread_id.0.to_string()),
            )
            .await
            .expect("run the CLI");
            let status: Value = serde_json::from_slice(&output.stdout).expect("JSON");
            if status["status"] == json!("completed") {
                return status;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    })
    .await
    .expect("the task ends");
    assert_eq!(status["summary"], json!("Echo: delegated"));

    // A thread's agent can run the CLI from its shell with the environment it was given.
    let output = child_process::output(
        tokio::process::Command::new(BRIDGE)
            .args([
                "call",
                "agentz_thread_wait",
                &json!({"threadId": worker}).to_string(),
            ])
            .env("AGENTZ_SOCKET", &socket)
            .env("AGENTZ_THREAD_ID", thread_id.0.to_string()),
    )
    .await
    .expect("run the CLI");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let waited: Value = serde_json::from_slice(&output.stdout).expect("JSON");
    assert_eq!(waited["lastAgentMessage"], json!("Echo: from the bridge"));

    // Failures come back as tool errors, with a non-zero exit from the CLI.
    let output = child_process::output(
        tokio::process::Command::new(BRIDGE)
            .args(["call", "agentz_thread_read", r#"{"threadId": 999}"#])
            .env("AGENTZ_SOCKET", &socket)
            .env("AGENTZ_THREAD_ID", thread_id.0.to_string()),
    )
    .await
    .expect("run the CLI");
    assert!(!output.status.success());
    let failure: Value = serde_json::from_slice(&output.stdout).expect("JSON");
    assert_eq!(failure["code"], json!("thread_not_found"));

    server.shut_down();
    tokio::time::timeout(TIMEOUT, server.stopped())
        .await
        .expect("the server stops");
}

#[path = "../src/tests/mcp_auth/fake.rs"]
#[allow(dead_code)]
mod fake;

use agentz_protocol::mcp_servers::{McpServer, McpTransport};
use agentz_protocol::mcp_sign_in::{McpSignInRequest, McpSignInState, McpSignInStatus};
use fake::{FakeOAuth, Registration};
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
use url::Url;

/// A bare GET over loopback (the fake's `/authorize` and the callback listener), with
/// `Connection: close` ending the read — status and headers back.
async fn raw_get(url: &Url) -> (u16, BTreeMap<String, String>) {
    let host = url.host_str().expect("a host").to_string();
    let port = url.port_or_known_default().expect("a port");
    let mut target = url.path().to_string();
    if let Some(query) = url.query() {
        target += &format!("?{query}");
    }
    let mut stream = tokio::net::TcpStream::connect((host.as_str(), port))
        .await
        .expect("connected");
    stream
        .write_all(
            format!("GET {target} HTTP/1.1\r\nHost: {host}:{port}\r\nConnection: close\r\n\r\n")
                .as_bytes(),
        )
        .await
        .expect("written");
    let mut raw = Vec::new();
    stream.read_to_end(&mut raw).await.expect("read");
    let text = String::from_utf8_lossy(&raw).into_owned();
    let head = text.split("\r\n\r\n").next().expect("a head");
    let mut lines = head.lines();
    let status = lines
        .next()
        .and_then(|line| line.split_whitespace().nth(1))
        .and_then(|word| word.parse().ok())
        .expect("a status");
    let headers = lines
        .filter_map(|line| line.split_once(':'))
        .map(|(name, value)| (name.trim().to_lowercase(), value.trim().to_string()))
        .collect();
    (status, headers)
}

/// Waits for `name`'s sign-in status on the session events.
async fn wait_for_sign_in(
    events: &mut mpsc::UnboundedReceiver<Event>,
    name: &str,
    want: McpSignInState,
) {
    tokio::time::timeout(TIMEOUT, async {
        loop {
            match events.next().await {
                Some(Event::McpServers(servers)) => {
                    let status: Option<&McpSignInStatus> = servers
                        .iter()
                        .find(|server| server.name == name)
                        .and_then(|server| server.sign_in.as_ref());
                    if status.is_some_and(|status| status.state == want) {
                        return;
                    }
                }
                Some(_) => {}
                None => panic!("the server closed the connection"),
            }
        }
    })
    .await
    .expect("the sign-in state");
}

/// Like `mcp_call`, but the answer stays a string — a relayed server's tool answers
/// aren't agentZ's JSON.
async fn mcp_text(
    connection: &Connection,
    events: &mut mpsc::UnboundedReceiver<Event>,
    thread: ConnectionId,
    view: &mut ThreadView,
    text: &str,
) -> String {
    let response = connection
        .request(Request::Prompt {
            connection: thread,
            prompt: agentz_protocol::PromptPart::text(text),
        })
        .await
        .expect("prompt");
    assert_eq!(response, Response::Ok);
    tokio::time::timeout(TIMEOUT, async {
        loop {
            let entries = view.entries();
            if !view.is_working()
                && let [.., Entry::UserMessage(prompt), Entry::AgentMessage(answer)] = entries
                && prompt == text
                && let Some(result) = answer.strip_prefix("MCP: ")
            {
                return result.to_string();
            }
            match events.next().await {
                Some(Event::Thread {
                    connection: updated,
                    update,
                }) if updated == thread => view.apply(update),
                Some(_) => {}
                None => panic!("the server closed the connection"),
            }
        }
    })
    .await
    .unwrap_or_else(|_| {
        panic!("timed out; entries: {:?}", view.entries());
    })
}

/// A server config with a real HTTP client and the relay's executable — the fake and
/// the pages relay are loopback traffic like the tests'. The temp dirs come back so the
/// caller's drops keep the server alive to its end.
fn relay_config(
    command: AgentCommand,
) -> (ServerConfig, PathBuf, tempfile::TempDir, tempfile::TempDir) {
    let data_dir = tempfile::tempdir().expect("temp dir");
    let project_dir = tempfile::tempdir().expect("temp dir");
    let socket = data_dir.path().join("server.sock");
    std::fs::create_dir_all(data_dir.path().join("agents")).expect("agents dir");
    std::fs::write(
        data_dir.path().join("agents/accounts.json"),
        json!({"mock": {"accounts": [{"id": 1}], "last_id": 1}}).to_string(),
    )
    .expect("the mock's account");
    let config = ServerConfig {
        data_dir: data_dir.path().to_path_buf(),
        version: "0.0.0-test".into(),
        http_client: Arc::new(reqwest_client::ReqwestClient::new()),
        releases_url: "http://127.0.0.1:9".into(),
        shell_environment_ready: futures::future::ready(()).boxed().shared(),
        custom_agents: BTreeMap::from_iter([(
            AgentId::new("mock"),
            CustomAgent {
                name: "Mock".into(),
                command,
                info: None,
                accounts: Some(AgentDescription {
                    home_variables: BTreeMap::from([("MOCK_HOME".into(), String::new())]),
                    ..AgentDescription::default()
                }),
            },
        )]),
        agent_control: Some(AgentControl {
            executable: PathBuf::from(BRIDGE),
            socket: socket.clone(),
        }),
        hands_pages_to_clients: false,
        terminal_shell: Some("/bin/sh".into()),
        agent_cli_home: None,
        title_generation_path: None,
        keep_awake: Vec::new(),
        restarts_to_update: false,
        listener: None,
        handed_over: None,
    };
    (config, socket, data_dir, project_dir)
}

/// Signs the fake's `name` in (Start → authorize → callback), then starts a thread.
async fn sign_in_and_thread(
    socket: &PathBuf,
    project_dir: &tempfile::TempDir,
    fake: &FakeOAuth,
    name: &str,
) -> (
    Connection,
    mpsc::UnboundedReceiver<Event>,
    ConnectionId,
    ThreadView,
) {
    let (connection, mut client_events) = agentz_client::connect_local(
        &tokio::runtime::Handle::current(),
        socket,
        ClientKind::App,
        "0.0.0-test".into(),
    )
    .await
    .expect("connect");
    let (event_sender, mut events) = mpsc::unbounded();
    tokio::spawn(async move {
        while let Some(event) = client_events.next().await {
            event_sender.unbounded_send(event).ok();
        }
    });
    assert!(matches!(
        connection
            .request(Request::SubscribeSession)
            .await
            .expect("subscribe"),
        Response::Session(_)
    ));
    assert_eq!(
        connection
            .request(Request::SaveMcpServer {
                replacing: None,
                server: McpServer {
                    name: name.into(),
                    enabled: true,
                    transport: McpTransport::Remote {
                        url: fake.mcp_url.clone(),
                        headers: Vec::new(),
                        oauth: None,
                    },
                    kept_off: Vec::new(),
                    sign_in: None,
                    missing_environment: Vec::new(),
                },
            })
            .await
            .expect("save"),
        Response::Ok
    );
    wait_for_sign_in(&mut events, name, McpSignInState::NeedsSignIn).await;
    let authorization_url = match connection
        .request(Request::McpSignIn(McpSignInRequest::Start {
            server: name.into(),
            client_secret: None,
        }))
        .await
        .expect("start")
    {
        Response::McpSignInStarted { authorization_url } => {
            Url::parse(&authorization_url).expect("an authorization URL")
        }
        response => panic!("expected McpSignInStarted, got {response:?}"),
    };
    let (status, headers) = raw_get(&authorization_url).await;
    assert_eq!(status, 302, "authorize redirects");
    let (status, _) = raw_get(
        &Url::parse(headers.get("location").expect("a Location")).expect("the redirect is a URL"),
    )
    .await;
    assert_eq!(status, 200, "the callback completed");
    wait_for_sign_in(&mut events, name, McpSignInState::SignedIn).await;

    let Response::ProjectAdded(project_id) = connection
        .request(Request::AddProject {
            path: project_dir.path().to_path_buf(),
        })
        .await
        .expect("add a project")
    else {
        panic!("expected a project");
    };
    let Response::ThreadCreated(thread_id) = connection
        .request(Request::CreateThread {
            project_id,
            agent_id: AgentId::new("mock"),
            workspace: Default::default(),
            account: Default::default(),
            config_options: Vec::new(),
        })
        .await
        .expect("create a thread")
    else {
        panic!("expected a thread");
    };
    let thread = ConnectionId::Thread(thread_id);
    let Response::Thread(view) = connection
        .request(Request::SubscribeThread(thread))
        .await
        .expect("subscribe")
    else {
        panic!("expected the thread");
    };
    (connection, events, thread, view)
}

#[tokio::test(flavor = "multi_thread")]
async fn mcp_remote_servers_relay_the_machine_sign_in_over_http() {
    let Some(mut command) = mock_agent() else {
        return;
    };
    command.env.insert("MOCK_MCP_HTTP".into(), "1".into());
    let (config, socket, _data_dir, project_dir) = relay_config(command);
    let server =
        agentz_server::start(tokio::runtime::Handle::current(), config).expect("server starts");
    let listener = tokio::net::UnixListener::bind(&socket).expect("listen");
    let accepting = server.clone();
    tokio::spawn(async move {
        while let Ok((stream, _)) = listener.accept().await {
            accepting.serve(stream);
        }
    });
    let fake = FakeOAuth::start(Registration::Dcr)
        .await
        .expect("the fake OAuth server");
    let (connection, mut events, thread, mut view) =
        sign_in_and_thread(&socket, &project_dir, &fake, "fake").await;

    // The agent was handed the relay's loopback route, with the session credential —
    // never the machine's token.
    let shown = mcp_text(&connection, &mut events, thread, &mut view, "mcp-show fake").await;
    let entry: Value = serde_json::from_str(&shown).expect("the mcpServers entry is JSON");
    let url = entry["url"].as_str().expect("a loopback url");
    assert!(
        url.starts_with("http://127.0.0.1:") && url.ends_with("/mcp/up/fake"),
        "the agent sees the relay: {url}"
    );
    let bearer = entry["headers"]
        .as_array()
        .expect("headers")
        .iter()
        .find(|header| header["name"].as_str() == Some("Authorization"))
        .and_then(|header| header["value"].as_str())
        .expect("a bearer header");
    let machine_token = fake.access_token().expect("a live access token");
    assert_ne!(bearer, format!("Bearer {machine_token}"));

    // Its calls reach the upstream — carrying the machine's grant, not the session's.
    let called = mcp_text(&connection, &mut events, thread, &mut view, "mcp-http fake").await;
    assert_eq!(called, "called");
    assert_eq!(
        fake.last_mcp_token().as_deref(),
        Some(machine_token.as_str())
    );

    server.shut_down();
    tokio::time::timeout(TIMEOUT, server.stopped())
        .await
        .expect("the server stops");
}

#[tokio::test(flavor = "multi_thread")]
async fn mcp_remote_servers_reach_the_relay_over_stdio() {
    let Some(command) = mock_agent() else {
        return;
    };
    let (config, socket, _data_dir, project_dir) = relay_config(command);
    let server =
        agentz_server::start(tokio::runtime::Handle::current(), config).expect("server starts");
    let listener = tokio::net::UnixListener::bind(&socket).expect("listen");
    let accepting = server.clone();
    tokio::spawn(async move {
        while let Ok((stream, _)) = listener.accept().await {
            accepting.serve(stream);
        }
    });
    let fake = FakeOAuth::start(Registration::Dcr)
        .await
        .expect("the fake OAuth server");
    let (connection, mut events, thread, mut view) =
        sign_in_and_thread(&socket, &project_dir, &fake, "fake").await;

    // The stdio-only agent got the `mcp-bridge --server` copy of the route instead.
    let shown = mcp_text(&connection, &mut events, thread, &mut view, "mcp-show fake").await;
    let entry: Value = serde_json::from_str(&shown).expect("the mcpServers entry is JSON");
    assert_eq!(entry["args"], json!(["mcp-bridge", "--server", "fake"]));

    // The real `agentz-server mcp-bridge --server fake` relays the call.
    let called = mcp_text(
        &connection,
        &mut events,
        thread,
        &mut view,
        "mcp-stdio fake",
    )
    .await;
    assert_eq!(called, "called");
    assert_eq!(
        fake.last_mcp_token().as_deref(),
        fake.access_token().as_deref()
    );

    server.shut_down();
    tokio::time::timeout(TIMEOUT, server.stopped())
        .await
        .expect("the server stops");
}

/// The stdio bridge's SSE reader: the fake answers `tools/call` as two `data:` lines
/// whose bytes split mid-character over two writes, on a stream that never closes —
/// the bridge still emits the assembled message once its own request's answer arrives.
#[tokio::test(flavor = "multi_thread")]
async fn mcp_stdio_decodes_split_sse_on_a_stream_that_stays_open() {
    let command = mock_agent().expect("python3 (the mock agent) on PATH");
    let (config, socket, _data_dir, project_dir) = relay_config(command);
    let server =
        agentz_server::start(tokio::runtime::Handle::current(), config).expect("server starts");
    let listener = tokio::net::UnixListener::bind(&socket).expect("listen");
    let accepting = server.clone();
    tokio::spawn(async move {
        while let Ok((stream, _)) = listener.accept().await {
            accepting.serve(stream);
        }
    });
    let fake = FakeOAuth::start(Registration::Dcr)
        .await
        .expect("the fake OAuth server");
    let (connection, mut events, thread, mut view) =
        sign_in_and_thread(&socket, &project_dir, &fake, "fake").await;

    fake.set_sse_split(true);
    fake.hold_sse_open(true);
    let called = mcp_text(
        &connection,
        &mut events,
        thread,
        &mut view,
        "mcp-stdio fake",
    )
    .await;
    assert_eq!(called, "calléd ✓");
    fake.hold_sse_open(false);

    server.shut_down();
    tokio::time::timeout(TIMEOUT, server.stopped())
        .await
        .expect("the server stops");
}
