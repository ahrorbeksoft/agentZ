#![cfg(unix)]

//! `Request::HandOff` against the real binary: the server that takes over runs the same
//! terminal processes, with their screens, and the same agents, in the middle of their turns.

#![allow(
    clippy::disallowed_methods,
    reason = "starts the server as the app does, before anything else runs"
)]

use std::path::Path;
use std::time::{Duration, Instant};

use agent_client_protocol::v1::schema as acp;
use agentz_client::Connection;
use agentz_protocol::agents::AgentId;
use agentz_protocol::spaces::{PaneContent, PaneTerminal, SpaceRequest};
use agentz_protocol::terminal::{TerminalInput, TerminalKey};
use agentz_protocol::thread::{Entry, SecretAnswer, SecretValue, ThreadView};
use agentz_protocol::{CAPABILITY_HAND_OFF, ClientKind, ConnectionId, Event, Request, Response};
use futures::StreamExt as _;

#[cfg(target_os = "linux")]
#[path = "support/processes.rs"]
mod processes;

const TIMEOUT: Duration = Duration::from_secs(30);

async fn connect(socket: &Path) -> anyhow::Result<Connection> {
    let (connection, mut events) = agentz_client::connect_local(
        &tokio::runtime::Handle::current(),
        socket,
        ClientKind::Cli,
        "0.0.0-test".into(),
    )
    .await?;
    // Answers are delivered while the events are taken.
    tokio::spawn(async move { while events.next().await.is_some() {} });
    Ok(connection)
}

async fn screen(connection: &Connection, key: &TerminalKey) -> String {
    match connection
        .request(Request::SubscribeTerminal(key.clone()))
        .await
        .expect("subscribes")
    {
        Response::TerminalFrame(frame) => frame.text(),
        response => panic!("unexpected response: {response:?}"),
    }
}

/// The screen once a line starts with `prefix`, and the rest of that line.
async fn wait_for_line(connection: &Connection, key: &TerminalKey, prefix: &str) -> String {
    let deadline = Instant::now() + TIMEOUT;
    loop {
        let text = screen(connection, key).await;
        if let Some(rest) = text
            .lines()
            .find_map(|line| line.trim().strip_prefix(prefix))
        {
            return rest.trim().to_string();
        }
        assert!(
            Instant::now() < deadline,
            "no {prefix:?} on the screen:\n{text}"
        );
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

fn type_line(connection: &Connection, key: &TerminalKey, line: &str) {
    drop(connection.request(Request::TerminalInput {
        terminal: key.clone(),
        input: TerminalInput::Bytes(format!("{line}\r").into_bytes()),
    }));
}

#[tokio::test(flavor = "multi_thread")]
async fn hands_terminals_to_a_new_server() {
    // `server.sock`'s path must fit in `SUN_LEN`.
    let data_dir = tempfile::Builder::new()
        .prefix("az")
        .tempdir_in("/tmp")
        .expect("temp dir");
    let socket = data_dir.path().join("server.sock");
    let status = std::process::Command::new(env!("CARGO_BIN_EXE_agentz-server"))
        .arg("start")
        .env("AGENTZ_DATA_DIR", data_dir.path())
        .env(agentz_client::tailscale::TAILSCALE_ENV_VAR, "")
        .status()
        .expect("start");
    assert!(status.success());

    let connection = connect(&socket).await.expect("connects");
    let old_pid = connection.welcome().pid;
    assert!(
        connection
            .welcome()
            .capabilities
            .iter()
            .any(|capability| capability == CAPABILITY_HAND_OFF)
    );
    let folder = data_dir.path().to_path_buf();
    let location = match connection
        .request(Request::Spaces(SpaceRequest::CreateSpace {
            folder: folder.clone(),
            project_id: None,
            content: PaneContent::Terminal(PaneTerminal {
                folder,
                command: None,
            }),
        }))
        .await
        .expect("creates a space")
    {
        Response::SpacePane(location) => location,
        response => panic!("unexpected response: {response:?}"),
    };
    let key = TerminalKey::Pane(location.pane);
    type_line(&connection, &key, "echo before-$$");
    let shell = wait_for_line(&connection, &key, "before-").await;

    let response = connection
        .request(Request::HandOff {
            stop_running_turns: false,
            executable: None,
        })
        .await
        .expect("hands off");
    assert_eq!(response, Response::Ok);

    let deadline = Instant::now() + TIMEOUT;
    let connection = loop {
        if let Ok(connection) = connect(&socket).await
            && connection.welcome().pid != old_pid
        {
            break connection;
        }
        assert!(Instant::now() < deadline, "no new server");
        tokio::time::sleep(Duration::from_millis(50)).await;
    };
    assert_eq!(wait_for_line(&connection, &key, "before-").await, shell);
    type_line(&connection, &key, "echo after-$$");
    assert_eq!(wait_for_line(&connection, &key, "after-").await, shell);

    drop(connection.request(Request::Shutdown));
    let deadline = Instant::now() + TIMEOUT;
    while socket.exists() {
        assert!(Instant::now() < deadline, "the new server didn't stop");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

async fn open_terminal(connection: &Connection, folder: &Path) -> TerminalKey {
    match connection
        .request(Request::Spaces(SpaceRequest::CreateSpace {
            folder: folder.to_path_buf(),
            project_id: None,
            content: PaneContent::Terminal(PaneTerminal {
                folder: folder.to_path_buf(),
                command: None,
            }),
        }))
        .await
        .expect("creates a space")
    {
        Response::SpacePane(location) => TerminalKey::Pane(location.pane),
        response => panic!("unexpected response: {response:?}"),
    }
}

/// A server started from the shell of an account's agent (one that relaunched the app) doesn't
/// pass that account's folder on, to its terminals or to the server that takes over, or the
/// External account's agents run in that account's folder. Nor does it carry that agent's
/// mark, or it and its terminals would end with the agent, as what the agent left running.
#[tokio::test(flavor = "multi_thread")]
async fn leaves_out_an_account_folder_it_inherited() {
    let data_dir = tempfile::Builder::new()
        .prefix("az")
        .tempdir_in("/tmp")
        .expect("temp dir");
    let socket = data_dir.path().join("server.sock");
    let status = std::process::Command::new(env!("CARGO_BIN_EXE_agentz-server"))
        .arg("start")
        .env("AGENTZ_DATA_DIR", data_dir.path())
        .env(
            "CLAUDE_CONFIG_DIR",
            data_dir.path().join("accounts/claude-acp/3"),
        )
        .env(agentz_protocol::agents::LAUNCH_VARIABLE, "an-agents")
        .env("AGENTZ_TEST_KEPT", "kept")
        .status()
        .expect("start");
    assert!(status.success());
    let check = r#"echo "inherited-[$CLAUDE_CONFIG_DIR$AGENTZ_AGENT_LAUNCH]-$AGENTZ_TEST_KEPT""#;

    let connection = connect(&socket).await.expect("connects");
    let old_pid = connection.welcome().pid;
    #[cfg(target_os = "linux")]
    {
        let environment =
            std::fs::read(format!("/proc/{old_pid}/environ")).expect("its environment");
        assert!(!String::from_utf8_lossy(&environment).contains("an-agents"));
    }
    let key = open_terminal(&connection, data_dir.path()).await;
    type_line(&connection, &key, check);
    assert_eq!(
        wait_for_line(&connection, &key, "inherited-").await,
        "[]-kept"
    );

    let response = connection
        .request(Request::HandOff {
            stop_running_turns: false,
            executable: None,
        })
        .await
        .expect("hands off");
    assert_eq!(response, Response::Ok);
    let deadline = Instant::now() + TIMEOUT;
    let connection = loop {
        if let Ok(connection) = connect(&socket).await
            && connection.welcome().pid != old_pid
        {
            break connection;
        }
        assert!(Instant::now() < deadline, "no new server");
        tokio::time::sleep(Duration::from_millis(50)).await;
    };
    let key = open_terminal(&connection, data_dir.path()).await;
    type_line(&connection, &key, check);
    assert_eq!(
        wait_for_line(&connection, &key, "inherited-").await,
        "[]-kept"
    );

    drop(connection.request(Request::Shutdown));
    let deadline = Instant::now() + TIMEOUT;
    while socket.exists() {
        assert!(Instant::now() < deadline, "the new server didn't stop");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

/// A server an agent runs itself, not through `start`, isn't shown as what that agent left
/// running either, or it would end with the agent, and the user's terminals in it.
#[cfg(target_os = "linux")]
#[test]
fn a_server_an_agent_runs_shows_no_mark() {
    let data_dir = tempfile::Builder::new()
        .prefix("az")
        .tempdir_in("/tmp")
        .expect("temp dir");
    let socket = data_dir.path().join("server.sock");
    let mut server = std::process::Command::new(env!("CARGO_BIN_EXE_agentz-server"))
        .arg("run")
        .env("AGENTZ_DATA_DIR", data_dir.path())
        .env("AGENTZ_TAILSCALE", "")
        .env(agentz_protocol::agents::LAUNCH_VARIABLE, "an-agents")
        .env("AGENTZ_TEST_KEPT", "kept")
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .expect("runs");
    let deadline = Instant::now() + TIMEOUT;
    while !socket.exists() && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(50));
    }
    let listened = socket.exists();
    let environment = std::fs::read(format!("/proc/{}/environ", server.id()));
    server.kill().expect("ends it");
    server.wait().expect("waits for it");
    assert!(listened, "the server didn't start");
    let environment = environment.expect("its environment");
    let environment = String::from_utf8_lossy(&environment);
    assert!(!environment.contains("an-agents"));
    assert!(environment.contains("AGENTZ_TEST_KEPT=kept"));
}

/// Connects as the app does, with the events (and so the answers) passed on.
async fn connect_app(
    socket: &Path,
) -> anyhow::Result<(Connection, futures::channel::mpsc::UnboundedReceiver<Event>)> {
    let (connection, mut client_events) = agentz_client::connect_local(
        &tokio::runtime::Handle::current(),
        socket,
        ClientKind::App,
        "0.0.0-test".into(),
    )
    .await?;
    let (sender, events) = futures::channel::mpsc::unbounded();
    tokio::spawn(async move {
        while let Some(event) = client_events.next().await {
            sender.unbounded_send(event).ok();
        }
    });
    Ok((connection, events))
}

/// Applies the thread's updates until `done`.
async fn wait_for_thread(
    events: &mut futures::channel::mpsc::UnboundedReceiver<Event>,
    thread: ConnectionId,
    view: &mut ThreadView,
    done: impl Fn(&ThreadView) -> bool,
) {
    tokio::time::timeout(TIMEOUT, async {
        while !done(view) {
            match events.next().await {
                Some(Event::Thread { connection, update }) if connection == thread => {
                    view.apply(update)
                }
                Some(_) => {}
                None => panic!("the server closed the connection"),
            }
        }
    })
    .await
    .unwrap_or_else(|_| panic!("timed out; the thread shows {:?}", view.entries()));
}

fn agent_text(view: &ThreadView) -> String {
    view.entries()
        .iter()
        .filter_map(|entry| match entry {
            Entry::AgentMessage(text) => Some(text.as_str()),
            _ => None,
        })
        .collect()
}

/// A server running the mock agent, by its data directory. `env` is the mock's. `None` without
/// python3 to run it.
fn start_with_the_mock(env: serde_json::Value) -> Option<tempfile::TempDir> {
    let path = std::env::var_os("PATH").unwrap_or_default();
    let Some(python) = std::env::split_paths(&path)
        .map(|dir| dir.join("python3"))
        .find(|candidate| candidate.is_file())
    else {
        eprintln!("skipping: python3 not found");
        return None;
    };
    let script = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../agent_thread/test_support/mock_agent.py");
    let data_dir = tempfile::Builder::new()
        .prefix("az")
        .tempdir_in("/tmp")
        .expect("temp dir");
    std::fs::create_dir_all(data_dir.path().join("agents")).expect("agents dir");
    std::fs::write(
        data_dir.path().join("agents/custom.json"),
        serde_json::json!({"mock": {"name": "Mock", "command": {
            "path": python, "args": [script], "env": env},
            "accounts": {"home_variables": {"MOCK_HOME": ""}}}})
        .to_string(),
    )
    .expect("custom agents");
    // agentZ runs agents only on accounts it keeps.
    std::fs::write(
        data_dir.path().join("agents/accounts.json"),
        serde_json::json!({"mock": {"accounts": [{"id": 1}], "last_id": 1}}).to_string(),
    )
    .expect("the mock's account");
    let status = std::process::Command::new(env!("CARGO_BIN_EXE_agentz-server"))
        .arg("start")
        .env("AGENTZ_DATA_DIR", data_dir.path())
        .env(agentz_client::tailscale::TAILSCALE_ENV_VAR, "")
        .status()
        .expect("start");
    assert!(status.success());
    Some(data_dir)
}

/// A new thread with the mock agent, working in `folder`.
async fn open_thread(connection: &Connection, folder: &Path) -> (ConnectionId, ThreadView) {
    let Response::ProjectAdded(project_id) = connection
        .request(Request::AddProject {
            path: folder.to_path_buf(),
        })
        .await
        .expect("adds a project")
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
        .expect("creates a thread")
    else {
        panic!("expected a thread");
    };
    let thread = ConnectionId::Thread(thread_id);
    let Response::Thread(window) = connection
        .request(Request::SubscribeThread(thread))
        .await
        .expect("subscribes")
    else {
        panic!("expected the thread");
    };
    (thread, window.into_view())
}

async fn prompt(connection: &Connection, thread: ConnectionId, text: &str) {
    let response = connection
        .request(Request::Prompt {
            connection: thread,
            prompt: agentz_protocol::PromptPart::text(text),
            message_id: None,
        })
        .await
        .expect("prompts");
    assert_eq!(response, Response::Ok);
}

/// Hands the server off, and follows the thread on the new one.
async fn hand_off(
    connection: Connection,
    socket: &Path,
    thread: ConnectionId,
) -> (
    Connection,
    futures::channel::mpsc::UnboundedReceiver<Event>,
    ThreadView,
) {
    let old_pid = connection.welcome().pid;
    let response = connection
        .request(Request::HandOff {
            stop_running_turns: false,
            executable: None,
        })
        .await
        .expect("hands off");
    assert_eq!(response, Response::Ok);

    let deadline = Instant::now() + TIMEOUT;
    let (connection, events) = loop {
        if let Ok((connection, events)) = connect_app(socket).await
            && connection.welcome().pid != old_pid
        {
            break (connection, events);
        }
        assert!(Instant::now() < deadline, "no new server");
        tokio::time::sleep(Duration::from_millis(50)).await;
    };
    let Response::Thread(window) = connection
        .request(Request::SubscribeThread(thread))
        .await
        .expect("subscribes")
    else {
        panic!("expected the thread");
    };
    (connection, events, window.into_view())
}

/// Ends the server, and waits for it.
async fn shut_down(connection: Connection, socket: &Path) {
    drop(connection.request(Request::Shutdown));
    let deadline = Instant::now() + TIMEOUT;
    while socket.exists() {
        assert!(Instant::now() < deadline, "the new server didn't stop");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

/// What an agent left running goes on in the new server, which ends it as it stops.
#[cfg(target_os = "linux")]
#[tokio::test(flavor = "multi_thread")]
async fn what_an_agent_left_running_ends_with_the_last_server() {
    let Some(data_dir) = start_with_the_mock(serde_json::json!({})) else {
        return;
    };
    let project_dir = tempfile::tempdir().expect("temp dir");
    let socket = data_dir.path().join("server.sock");
    let (connection, mut events) = connect_app(&socket).await.expect("connects");
    let (thread, mut view) = open_thread(&connection, project_dir.path()).await;
    prompt(&connection, thread, "leave-running exec sleep 600").await;
    wait_for_thread(&mut events, thread, &mut view, |view| {
        !view.is_working() && agent_text(view).starts_with("Left running: ")
    })
    .await;
    let left = agent_text(&view)
        .trim_start_matches("Left running: ")
        .trim_end_matches('.')
        .to_string();
    assert!(processes::is_running(&left));

    let (connection, _events, _view) = hand_off(connection, &socket, thread).await;
    // The old server has gone by then, with what it does as it stops.
    tokio::time::sleep(Duration::from_secs(1)).await;
    assert!(processes::is_running(&left), "the agent goes on");

    drop(connection.request(Request::Shutdown));
    let deadline = Instant::now() + TIMEOUT;
    while processes::is_running(&left) {
        assert!(Instant::now() < deadline, "it outlived the server");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert!(!socket.exists());
}

/// An agent in the middle of a turn goes on with it in the new server: the same process, on
/// the same session, without starting again. So does a secret card it asked for.
#[tokio::test(flavor = "multi_thread")]
async fn hands_agents_to_a_new_server() {
    let Some(data_dir) = start_with_the_mock(serde_json::json!({})) else {
        return;
    };
    let project_dir = tempfile::tempdir().expect("temp dir");
    let socket = data_dir.path().join("server.sock");
    let (connection, mut events) = connect_app(&socket).await.expect("connects");
    let (thread, mut view) = open_thread(&connection, project_dir.path()).await;
    prompt(&connection, thread, "slow").await;
    wait_for_thread(&mut events, thread, &mut view, |view| {
        agent_text(view).starts_with("One")
    })
    .await;
    assert!(view.is_working());

    // The turn can be handed over, so the server doesn't ask to stop it.
    let (connection, mut events, mut view) = hand_off(connection, &socket, thread).await;
    wait_for_thread(&mut events, thread, &mut view, |view| !view.is_working()).await;
    assert_eq!(agent_text(&view), "One two three four five");
    assert_eq!(view.last_stop_reason(), Some(&acp::StopReason::EndTurn));

    // The same agent answers on: a new one couldn't load the session (the mock keeps no
    // history), and the earlier messages would be gone.
    prompt(&connection, thread, "hello").await;
    wait_for_thread(&mut events, thread, &mut view, |view| {
        !view.is_working() && agent_text(view).ends_with("Echo: hello")
    })
    .await;
    assert!(agent_text(&view).starts_with("One two three four five"));
    // A turn the handoff carried over isn't continued as if a restart had cut it short.
    assert!(!view.entries().iter().any(|entry| {
        matches!(entry, Entry::UserMessage(text) if text.starts_with("Continue where you left off"))
    }));

    // The call that waits on a card doesn't cross over, and the card does.
    prompt(
        &connection,
        thread,
        r#"secret {"label": "PIN", "reason": "Pairs the phone."}"#,
    )
    .await;
    wait_for_thread(
        &mut events,
        thread,
        &mut view,
        ThreadView::has_pending_secret_request,
    )
    .await;
    let (connection, mut events, mut view) = hand_off(connection, &socket, thread).await;
    wait_for_thread(&mut events, thread, &mut view, |view| {
        !view.is_working() && agent_text(view).ends_with("Secret: waiting_for_user")
    })
    .await;
    assert!(view.has_pending_secret_request());
    let response = connection
        .request(Request::AnswerSecretRequest {
            connection: thread,
            request: view.secret_requests()[0].id,
            answer: SecretAnswer::Save {
                values: [(String::new(), SecretValue::new("0451".into()))].into(),
            },
        })
        .await
        .expect("saves");
    assert_eq!(response, Response::Ok);
    wait_for_thread(&mut events, thread, &mut view, |view| {
        agent_text(view).contains("Secret: saved, 4 characters")
    })
    .await;

    shut_down(connection, &socket).await;
}

/// On the agent's ACP connection, as Claude Agent takes agentZ's tools, a `request_secret` that
/// waits crosses over with the turn: the new server gets the call again, and the user's answer
/// goes to it.
#[tokio::test(flavor = "multi_thread")]
async fn a_secret_call_on_the_acp_connection_waits_on_in_the_new_server() {
    let Some(data_dir) = start_with_the_mock(serde_json::json!({"MOCK_MCP_ACP": "1"})) else {
        return;
    };
    let project_dir = tempfile::tempdir().expect("temp dir");
    let socket = data_dir.path().join("server.sock");
    let (connection, mut events) = connect_app(&socket).await.expect("connects");
    let (thread, mut view) = open_thread(&connection, project_dir.path()).await;
    prompt(
        &connection,
        thread,
        r#"secret {"label": "PIN", "reason": "Pairs the phone."}"#,
    )
    .await;
    wait_for_thread(
        &mut events,
        thread,
        &mut view,
        ThreadView::has_pending_secret_request,
    )
    .await;

    let (connection, mut events, mut view) = hand_off(connection, &socket, thread).await;
    assert!(view.is_working(), "the turn goes on");
    assert!(view.has_pending_secret_request());
    let response = connection
        .request(Request::AnswerSecretRequest {
            connection: thread,
            request: view.secret_requests()[0].id,
            answer: SecretAnswer::Save {
                values: [(String::new(), SecretValue::new("0451".into()))].into(),
            },
        })
        .await
        .expect("saves");
    assert_eq!(response, Response::Ok);
    wait_for_thread(&mut events, thread, &mut view, |view| !view.is_working()).await;
    assert!(
        agent_text(&view).starts_with("Secret: saved, 4 characters"),
        "{:?}",
        view.entries()
    );
    assert_eq!(view.secret_requests().len(), 1);
    shut_down(connection, &socket).await;
}
