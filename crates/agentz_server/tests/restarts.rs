#![cfg(unix)]

//! A crash of the real binary in the middle of a turn: the server started again continues it,
//! from what it noted as the turn started, since a crash saves nothing at that moment.

#![allow(
    clippy::disallowed_methods,
    reason = "starts the server as the app does, before anything else runs"
)]

use std::path::Path;
use std::time::{Duration, Instant};

use agentz_client::Connection;
use agentz_protocol::agents::AgentId;
use agentz_protocol::thread::{Entry, ThreadView};
use agentz_protocol::{ClientKind, ConnectionId, Event, PromptPart, Request, Response};
use futures::StreamExt as _;

const TIMEOUT: Duration = Duration::from_secs(30);
/// t3code's, which the server sends.
const CONTINUE_PROMPT: &str = "Continue where you left off. Your last turn was cut short, so a \
    command or other action it started may have finished or may still be running. Before you \
    repeat one that changes state, confirm it did not take effect and is not still running; if \
    you cannot tell, say so instead of repeating it.";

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

fn start_server(data_dir: &Path) {
    let status = std::process::Command::new(env!("CARGO_BIN_EXE_agentz-server"))
        .arg("start")
        .env("AGENTZ_DATA_DIR", data_dir)
        .status()
        .expect("start");
    assert!(status.success());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_turn_a_crash_cut_short_is_continued() {
    let path = std::env::var_os("PATH").unwrap_or_default();
    let Some(python) = std::env::split_paths(&path)
        .map(|dir| dir.join("python3"))
        .find(|candidate| candidate.is_file())
    else {
        eprintln!("skipping: python3 not found");
        return;
    };
    let script = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../agent_thread/test_support/mock_agent.py");
    // `server.sock`'s path must fit in `SUN_LEN`.
    let data_dir = tempfile::Builder::new()
        .prefix("az")
        .tempdir_in("/tmp")
        .expect("temp dir");
    let project_dir = tempfile::tempdir().expect("temp dir");
    std::fs::create_dir_all(data_dir.path().join("agents")).expect("agents dir");
    // With a history, the mock loads its session in the server started again.
    let history = data_dir.path().join("history.json");
    std::fs::write(
        data_dir.path().join("agents/custom.json"),
        serde_json::json!({"mock": {"name": "Mock", "command": {
            "path": python, "args": [script, history], "env": {}},
            "accounts": {"home_variables": {"MOCK_HOME": ""}}}})
        .to_string(),
    )
    .expect("custom agents");
    std::fs::write(
        data_dir.path().join("agents/accounts.json"),
        serde_json::json!({"mock": {"accounts": [{"id": 1}], "last_id": 1}}).to_string(),
    )
    .expect("the mock's account");
    let socket = data_dir.path().join("server.sock");
    start_server(data_dir.path());

    let (connection, mut events) = connect_app(&socket).await.expect("connects");
    let old_pid = connection.welcome().pid;
    let Response::ProjectAdded(project_id) = connection
        .request(Request::AddProject {
            path: project_dir.path().to_path_buf(),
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
    let Response::Thread(mut view) = connection
        .request(Request::SubscribeThread(thread))
        .await
        .expect("subscribes")
    else {
        panic!("expected the thread");
    };
    connection
        .request(Request::Prompt {
            connection: thread,
            prompt: PromptPart::text("running"),
        })
        .await
        .expect("prompts");
    wait_for_thread(&mut events, thread, &mut view, |view| {
        view.is_working()
            && view.entries().iter().any(
                |entry| matches!(entry, Entry::ToolCall(call) if call.id.0.as_ref() == "running-1"),
            )
    })
    .await;
    drop(connection);
    // The thread itself is saved once changes pause, as a turn that has run a while is.
    tokio::time::sleep(Duration::from_secs(1)).await;

    // A crash: nothing is saved as it goes.
    let status = std::process::Command::new("kill")
        .args(["-9", &old_pid.to_string()])
        .status()
        .expect("kill");
    assert!(status.success());
    let deadline = Instant::now() + TIMEOUT;
    while std::process::Command::new("kill")
        .args(["-0", &old_pid.to_string()])
        .stderr(std::process::Stdio::null())
        .status()
        .expect("kill")
        .success()
    {
        assert!(Instant::now() < deadline, "the server didn't die");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    start_server(data_dir.path());

    let (connection, mut events) = connect_app(&socket).await.expect("connects again");
    assert_ne!(connection.welcome().pid, old_pid);
    let Response::Thread(mut view) = connection
        .request(Request::SubscribeThread(thread))
        .await
        .expect("subscribes")
    else {
        panic!("expected the thread");
    };
    wait_for_thread(&mut events, thread, &mut view, |view| {
        !view.is_working()
            && view
                .entries()
                .iter()
                .any(|entry| matches!(entry, Entry::AgentMessage(text) if text.contains("Echo: Continue where you left off")))
    })
    .await;
    let continuation = view
        .entries()
        .iter()
        .position(|entry| matches!(entry, Entry::UserMessage(text) if text == CONTINUE_PROMPT))
        .expect("the continuation");
    assert_eq!(
        view.prompt_sender(continuation),
        Some(projects::ThreadCreator::Server)
    );

    drop(connection.request(Request::Shutdown));
    let deadline = Instant::now() + TIMEOUT;
    while socket.exists() {
        assert!(Instant::now() < deadline, "the server didn't stop");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}
