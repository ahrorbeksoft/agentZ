#![cfg(unix)]

//! `Request::HandOff` against the real binary: the server that takes over runs the same
//! terminal processes, with their screens, and the same agents, in the middle of their turns,
//! and the shells of a server that still had Workspace mode.

#![allow(
    clippy::disallowed_methods,
    reason = "starts the server as the app does, before anything else runs"
)]

use std::io::{Read as _, Write as _};
use std::os::fd::{AsFd as _, AsRawFd as _, BorrowedFd, FromRawFd as _, OwnedFd};
use std::os::unix::net::UnixStream;
use std::path::Path;
use std::time::{Duration, Instant};

use agent_client_protocol::v1::schema as acp;
use agentz_client::Connection;
use agentz_protocol::agents::AgentId;
use agentz_protocol::mcp_servers::{McpServer, McpTransport};
use agentz_protocol::terminal::{TerminalCommand, TerminalInput, TerminalKey};
use agentz_protocol::thread::{ConnectionStatus, Entry, SecretAnswer, SecretValue, ThreadView};
use agentz_protocol::{
    CAPABILITY_HAND_OFF, ClientKind, ConnectionId, Event, Request, Response, ToolCaller,
};

#[path = "support/client.rs"]
mod client;
use client::{connect_app, wait_for_thread};

#[path = "support/server_dir.rs"]
mod server_dir;
use server_dir::{ServerDir, server_command};

#[cfg(target_os = "linux")]
#[path = "support/processes.rs"]
mod processes;

#[path = "handoff/failed.rs"]
mod failed;
#[path = "handoff/mcp_sessions.rs"]
mod mcp_sessions;
#[path = "handoff/messages.rs"]
mod messages;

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

/// Connects to the server that took over from `old_pid`.
async fn wait_for_new_server(socket: &Path, old_pid: u32) -> Connection {
    let deadline = Instant::now() + TIMEOUT;
    loop {
        if let Ok(connection) = connect(socket).await
            && connection.welcome().pid != old_pid
        {
            return connection;
        }
        assert!(Instant::now() < deadline, "no new server");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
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
    let data_dir = ServerDir::new();
    let socket = data_dir.path().join("server.sock");
    let status = server_command(data_dir.path(), "start")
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
    let key = open_terminal(&connection, data_dir.path()).await;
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

    let connection = wait_for_new_server(&socket, old_pid).await;
    assert_eq!(wait_for_line(&connection, &key, "before-").await, shell);
    type_line(&connection, &key, "echo after-$$");
    assert_eq!(wait_for_line(&connection, &key, "after-").await, shell);
}

async fn open_terminal(connection: &Connection, folder: &Path) -> TerminalKey {
    let Response::ProjectAdded(project_id) = connection
        .request(Request::AddProject {
            path: folder.to_path_buf(),
        })
        .await
        .expect("adds a project")
    else {
        panic!("expected a project");
    };
    match connection
        .request(Request::CreateTerminalThread {
            project_id,
            command: TerminalCommand { command: None },
            workspace: Default::default(),
        })
        .await
        .expect("creates a terminal thread")
    {
        Response::ThreadCreated(thread_id) => TerminalKey::Thread(thread_id),
        response => panic!("unexpected response: {response:?}"),
    }
}

/// A shell on a terminal of its own, as the server before ran one in a workspace's pane.
struct PaneShell {
    pty: OwnedFd,
    process: std::process::Child,
}

impl PaneShell {
    fn start(folder: &Path) -> Self {
        use std::os::unix::process::CommandExt as _;

        let (mut pty, mut tty) = (-1, -1);
        // SAFETY: fills in the two descriptors, and reads nothing else.
        let opened = unsafe {
            libc::openpty(
                &mut pty,
                &mut tty,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
            )
        };
        assert_eq!(opened, 0, "{}", std::io::Error::last_os_error());
        // SAFETY: just opened, and nothing else holds them.
        let (pty, tty) = unsafe { (OwnedFd::from_raw_fd(pty), OwnedFd::from_raw_fd(tty)) };
        let mut shell = std::process::Command::new("/bin/sh");
        shell
            .current_dir(folder)
            .env("PS1", "$ ")
            .stdin(tty.try_clone().expect("the terminal"))
            .stdout(tty.try_clone().expect("the terminal"))
            .stderr(tty);
        // SAFETY: both calls are safe between a fork and an exec.
        unsafe {
            shell.pre_exec(|| {
                if libc::setsid() < 0 || libc::ioctl(0, libc::TIOCSCTTY as _, 0) < 0 {
                    return Err(std::io::Error::last_os_error());
                }
                Ok(())
            });
        }
        let process = shell.spawn().expect("a shell");
        Self { pty, process }
    }

    fn type_line(&self, line: &str) {
        let mut pty = std::fs::File::from(self.pty.try_clone().expect("the terminal"));
        std::io::Write::write_all(&mut pty, format!("{line}\r").as_bytes()).expect("types");
    }

    /// As agentZ 0.8 hands over the terminal of the pane `pane`.
    fn manifest(&self, pane: u64, folder: &Path) -> serde_json::Value {
        serde_json::json!({
            "key": {"Pane": pane},
            "terminal": {
                "spawn": {"program": null, "cwd": folder, "env": {}, "env_remove": []},
                "size": {"columns": 80, "screen_lines": 24, "cell_width": 8, "cell_height": 16},
                "title": null,
                "palette": null,
                "child_pid": self.process.id(),
                "screen": format!("screen-of-{pane}\r\n"),
            },
            "output_byte_limit": null,
            "released": false,
            "folder": folder,
        })
    }
}

fn send_fd(connection: &UnixStream, fd: BorrowedFd<'_>) {
    nix::sys::socket::sendmsg::<()>(
        connection.as_raw_fd(),
        &[std::io::IoSlice::new(&[0])],
        &[nix::sys::socket::ControlMessage::ScmRights(&[
            fd.as_raw_fd()
        ])],
        nix::sys::socket::MsgFlags::empty(),
        None,
    )
    .expect("sends a descriptor");
}

/// The server before had Workspace mode: the shells in its panes, and the agent CLI in one of
/// them, go on as the terminal threads of a server without it. This test is that server.
#[tokio::test(flavor = "multi_thread")]
async fn a_workspaces_shells_run_on_as_terminal_threads() {
    let data_dir = ServerDir::new();
    let folder = data_dir.path().canonicalize().expect("canonical path");
    let work = folder.join("work");
    std::fs::create_dir(&work).expect("folder");
    let codex = work.join("codex");
    std::fs::write(&codex, "#!/bin/sh\nwhile read line; do :; done\n").expect("script");
    std::fs::set_permissions(&codex, std::os::unix::fs::PermissionsExt::from_mode(0o755))
        .expect("permissions");
    let shell =
        |pane: u64| serde_json::json!({"id": pane, "content": {"Terminal": {"folder": folder}}});
    let spaces_file = data_dir.path().join("spaces.json");
    std::fs::write(
        &spaces_file,
        serde_json::json!({"next_id": 9, "spaces": [{"id": 1, "folder": folder, "tabs": [
            {"id": 2, "name": "Build", "root": {"Pane": 3}, "panes": [shell(3)]},
            {"id": 4, "root": {"Pane": 5}, "panes": [shell(5)]},
        ]}]})
        .to_string(),
    )
    .expect("spaces.json");

    let build = PaneShell::start(&work);
    build.type_line("kept=yes");
    let agent = PaneShell::start(&work);
    agent.type_line("./codex");
    // One in a pane opened as the file was last saved.
    let unsaved = PaneShell::start(&work);
    let socket = data_dir.path().join("server.sock");
    let listener = std::os::unix::net::UnixListener::bind(&socket).expect("listens");
    let (connection, theirs) = UnixStream::pair().expect("a socket pair");
    let mut server = std::process::Command::new(env!("CARGO_BIN_EXE_agentz-server"))
        .args(["run", "--handoff"])
        .env("AGENTZ_DATA_DIR", data_dir.path())
        .env(agentz_client::tailscale::TAILSCALE_ENV_VAR, "")
        .stdin(OwnedFd::from(theirs))
        .spawn()
        .expect("starts");
    let manifest = serde_json::json!({"terminals": [
        build.manifest(3, &work),
        agent.manifest(5, &work),
        unsaved.manifest(7, &work),
    ]})
    .to_string();
    let mut stream = &connection;
    stream
        .write_all(&(manifest.len() as u64).to_be_bytes())
        .and_then(|()| stream.write_all(manifest.as_bytes()))
        .expect("sends the manifest");
    send_fd(&connection, listener.as_fd());
    for shell in [&build, &agent, &unsaved] {
        send_fd(&connection, shell.pty.as_fd());
    }
    let mut ready = [0u8];
    connection
        .set_read_timeout(Some(TIMEOUT))
        .expect("a timeout");
    stream.read_exact(&mut ready).expect("the server is ready");
    // Until this server lets the shells go, the workspaces are its own.
    assert!(spaces_file.exists());
    stream.write_all(b"C").expect("commits");

    let connection = connect(&socket).await.expect("connects");
    let deadline = Instant::now() + TIMEOUT;
    let projects = loop {
        let Response::Session(session) = connection
            .request(Request::SubscribeSession)
            .await
            .expect("subscribes")
        else {
            panic!("expected a session snapshot");
        };
        // An agent's found and a folder's read a moment after the start.
        if session.projects.terminal_agents.len() == 1
            && session.projects.terminal_folders.len() == 3
            && !spaces_file.exists()
        {
            break session.projects;
        }
        assert!(Instant::now() < deadline, "{:?}", session.projects);
        tokio::time::sleep(Duration::from_millis(50)).await;
    };
    let threads: Vec<_> = projects
        .threads
        .iter()
        .map(|thread| {
            assert!(thread.terminal.is_some());
            (thread.title.as_str(), thread.workspace.as_deref())
        })
        .collect();
    assert_eq!(
        threads,
        [
            ("Build", Some(folder.as_path())),
            ("work", Some(folder.as_path())),
            ("work", Some(work.as_path())),
        ]
    );
    for (_, seen) in &projects.terminal_folders {
        assert_eq!(seen.path, work);
    }
    assert_eq!(
        projects.terminal_agents,
        [(projects.threads[1].id, "Codex".to_string())]
    );
    // The same shell, with its screen and what was set in it.
    let key = TerminalKey::Thread(projects.threads[0].id);
    assert!(screen(&connection, &key).await.contains("screen-of-3"));
    type_line(&connection, &key, "echo same-$$-$kept");
    assert_eq!(
        wait_for_line(&connection, &key, "same-").await,
        format!("{}-yes", build.process.id())
    );

    drop(connection.request(Request::Shutdown));
    server.wait().expect("the server stops");
    for mut shell in [build, agent, unsaved] {
        shell.process.kill().ok();
        shell.process.wait().ok();
    }
}

/// A server started from the shell of an account's agent (one that relaunched the app) doesn't
/// pass that account's folder on, to its terminals or to the server that takes over, or the
/// External account's agents run in that account's folder. Nor does it carry that agent's
/// mark, or it and its terminals would end with the agent, as what the agent left running.
#[tokio::test(flavor = "multi_thread")]
async fn leaves_out_an_account_folder_it_inherited() {
    let data_dir = ServerDir::new();
    let socket = data_dir.path().join("server.sock");
    let status = server_command(data_dir.path(), "start")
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
    let connection = wait_for_new_server(&socket, old_pid).await;
    let key = open_terminal(&connection, data_dir.path()).await;
    type_line(&connection, &key, check);
    assert_eq!(
        wait_for_line(&connection, &key, "inherited-").await,
        "[]-kept"
    );
}

/// A server an agent runs itself, not through `start`, isn't shown as what that agent left
/// running either, or it would end with the agent, and the user's terminals in it.
#[cfg(target_os = "linux")]
#[test]
fn a_server_an_agent_runs_shows_no_mark() {
    let data_dir = ServerDir::new();
    let socket = data_dir.path().join("server.sock");
    let mut server = server_command(data_dir.path(), "run")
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
fn start_with_the_mock(env: serde_json::Value) -> Option<ServerDir> {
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
    let data_dir = ServerDir::new();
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
    let status = server_command(data_dir.path(), "start")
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
}

/// An agent taken over starts again as the server before would have started it, on ACP v2.
#[tokio::test(flavor = "multi_thread")]
async fn an_agent_taken_over_starts_again_on_the_same_acp_version() {
    let Some(data_dir) = start_with_the_mock(serde_json::json!({"MOCK_ACP_V2": "1"})) else {
        return;
    };
    let project_dir = tempfile::tempdir().expect("temp dir");
    let socket = data_dir.path().join("server.sock");
    let (connection, mut events) = connect_app(&socket).await.expect("connects");
    let (thread, mut view) = open_thread(&connection, project_dir.path()).await;
    let is_ready = |view: &ThreadView| *view.status() == ConnectionStatus::Ready;
    wait_for_thread(&mut events, thread, &mut view, is_ready).await;
    // An agent on v1 takes no messages into its turn; this one isn't Antigravity.
    assert!(view.state.supports_steering);

    let (connection, mut events, mut view) = hand_off(connection, &socket, thread).await;
    wait_for_thread(&mut events, thread, &mut view, is_ready).await;
    let response = connection.request(Request::Reload(thread)).await;
    assert_eq!(response.expect("reloads"), Response::Ok);
    wait_for_thread(&mut events, thread, &mut view, |view| !is_ready(view)).await;
    wait_for_thread(&mut events, thread, &mut view, is_ready).await;
    assert!(view.state.supports_steering);
}

/// On the agent's ACP connection, as Claude Agent takes agentZ's tools, a `agentz_secret_request` that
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
}

/// A secret card for a setting holds what the change is, so the new server makes it once the
/// user has typed the secret, whichever server the call was made to.
#[tokio::test(flavor = "multi_thread")]
async fn a_settings_secret_card_is_answered_in_the_new_server() {
    let Some(data_dir) = start_with_the_mock(serde_json::json!({"MOCK_MCP_ACP": "1"})) else {
        return;
    };
    let project_dir = tempfile::tempdir().expect("temp dir");
    let socket = data_dir.path().join("server.sock");
    let (connection, mut events) = connect_app(&socket).await.expect("connects");
    let (thread, mut view) = open_thread(&connection, project_dir.path()).await;
    // The agent gives up on its call, and the card outlives the turn.
    prompt(
        &connection,
        thread,
        r#"mcp-cancel agentz_mcp_server_save {"name": "docs", "command": "docs-server", "env": {"DOCS_TOKEN": {"ask": true}, "MODE": "fast"}}"#,
    )
    .await;
    wait_for_thread(&mut events, thread, &mut view, |view| {
        !view.is_working()
            && agent_text(view).contains("error -32800")
            && view.has_pending_secret_request()
    })
    .await;

    let (connection, mut events, mut view) = hand_off(connection, &socket, thread).await;
    assert!(view.has_pending_secret_request());
    let response = connection
        .request(Request::AnswerSecretRequest {
            connection: thread,
            request: view.secret_requests()[0].id,
            answer: SecretAnswer::Save {
                values: [("DOCS_TOKEN".to_string(), SecretValue::new("0451".into()))].into(),
            },
        })
        .await
        .expect("saves");
    assert_eq!(response, Response::Ok);
    let kept = std::fs::read(data_dir.path().join("mcp-servers.json")).expect("the servers");
    let servers: Vec<McpServer> = serde_json::from_slice(&kept).expect("JSON");
    let docs = servers
        .into_iter()
        .find(|server| server.name == "docs")
        .expect("the server");
    let McpTransport::Local { mut env, .. } = docs.transport else {
        panic!("a local server");
    };
    env.sort();
    assert_eq!(
        env,
        [
            ("DOCS_TOKEN".to_string(), "0451".to_string()),
            ("MODE".to_string(), "fast".to_string())
        ]
    );
    wait_for_thread(&mut events, thread, &mut view, |view| {
        !view.is_working()
            && view.entries().iter().any(|entry| {
                matches!(entry, Entry::UserMessage(text)
                    if text.starts_with("The user answered your agentz_mcp_server_save card"))
            })
    })
    .await;
}

fn git(folder: &Path, args: &[&str]) {
    let status = std::process::Command::new("git")
        .args(["-c", "user.name=Test", "-c", "user.email=test@example.com"])
        .args(args)
        .current_dir(folder)
        .status()
        .expect("git runs");
    assert!(status.success(), "git {args:?} failed");
}

/// The server hands over while git checks a thread's new worktree out: the first message waits
/// in the new one, with its image, and Retry sends it to an agent in a worktree.
#[tokio::test(flavor = "multi_thread")]
async fn a_message_waiting_for_its_worktree_goes_over() {
    let Some(data_dir) = start_with_the_mock(serde_json::json!({})) else {
        return;
    };
    let project_dir = tempfile::tempdir().expect("temp dir");
    let folder = project_dir.path();
    git(folder, &["init", "-q", "-b", "main"]);
    git(folder, &["commit", "-q", "--allow-empty", "-m", "first"]);
    let hooks = folder.join("held-hooks");
    std::fs::create_dir(&hooks).expect("a folder");
    let hook = hooks.join("post-checkout");
    let (started, go_on) = (hooks.join("started"), hooks.join("go-on"));
    std::fs::write(
        &hook,
        format!(
            "#!/bin/sh\ntouch '{}'\ntries=0\n\
             while [ ! -e '{}' ] && [ $tries -lt 1200 ]; do\n\
             sleep 0.05\ntries=$((tries + 1))\ndone\n",
            started.display(),
            go_on.display()
        ),
    )
    .expect("a hook");
    std::fs::set_permissions(&hook, std::os::unix::fs::PermissionsExt::from_mode(0o755))
        .expect("permissions");
    git(
        folder,
        &["config", "core.hooksPath", &hooks.to_string_lossy()],
    );

    let socket = data_dir.path().join("server.sock");
    let (connection, mut events) = connect_app(&socket).await.expect("connects");
    let (thread, mut view) = open_thread(&connection, folder).await;
    let ConnectionId::Thread(thread_id) = thread else {
        panic!("expected a thread");
    };
    wait_for_thread(&mut events, thread, &mut view, |view| {
        !view.config_options().is_empty()
    })
    .await;
    connection
        .request(Request::PlanWorkspace {
            thread_id,
            plan: Some(projects::PlannedWorkspace {
                kind: projects::WorkspaceKind::Worktree,
                base: None,
                branch: None,
            }),
        })
        .await
        .expect("plans a worktree");
    let Response::Attachment(image) = connection
        .request(Request::AddAttachment {
            thread_id,
            mime_type: "image/png".into(),
            data:
                "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNkYPhfDwAChwGA60e6kgAA\
                   AABJRU5ErkJggg=="
                    .into(),
        })
        .await
        .expect("keeps the image")
    else {
        panic!("expected the image's id");
    };
    let response = connection
        .request(Request::Prompt {
            connection: thread,
            prompt: vec![
                agentz_protocol::PromptPart::Text("Make it look like ".into()),
                agentz_protocol::PromptPart::Image(image.clone()),
            ],
            message_id: None,
        })
        .await
        .expect("prompts");
    assert_eq!(response, Response::Ok);
    let deadline = Instant::now() + TIMEOUT;
    while !started.exists() {
        assert!(Instant::now() < deadline, "the checkout didn't start");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }

    let (connection, mut events, mut view) = hand_off(connection, &socket, thread).await;
    let setup = view.workspace_setup().expect("the message waits");
    assert!(setup.is_failed());
    let message = format!("Make it look like {}", image.markdown_link());
    assert_eq!(setup.message, message);

    std::fs::write(&go_on, "").expect("lets git go on");
    let response = connection
        .request(Request::RetryWorkspaceSetup(thread_id))
        .await
        .expect("retries");
    assert_eq!(response, Response::Ok);
    wait_for_thread(&mut events, thread, &mut view, |view| {
        view.workspace_setup().is_none()
            && !view.is_working()
            && agent_text(view).contains("Echo: Make it look like")
    })
    .await;
    assert!(view.entries().iter().any(|entry| {
        matches!(entry, Entry::UserMessage(text) if text.as_str() == message.as_str())
    }));
}

/// What a card would do stays in the server that raised it, so in the new one the card is
/// folded and its agent told, and a new card gets a number of its own, or its answer would go
/// to the old one.
#[tokio::test(flavor = "multi_thread")]
async fn a_setup_card_left_open_folds_in_the_new_server() {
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
        r#"mcp agentz_skill_create {"name": "one", "description": "d", "body": "b"}"#,
    )
    .await;
    wait_for_thread(&mut events, thread, &mut view, |view| {
        !view.is_working() && agent_text(view).contains("created")
    })
    .await;
    let open_card = |view: &ThreadView| {
        view.state
            .setup_cards
            .iter()
            .find(|card| card.outcome.is_none())
            .map(|card| card.id)
    };
    // The agent gives up on its call, and the card outlives the turn.
    prompt(
        &connection,
        thread,
        r#"mcp-cancel agentz_skill_delete {"name": "one"}"#,
    )
    .await;
    wait_for_thread(&mut events, thread, &mut view, |view| {
        !view.is_working() && agent_text(view).contains("error -32800") && open_card(view).is_some()
    })
    .await;
    let old_card = open_card(&view);
    // And once more, on another.
    prompt(
        &connection,
        thread,
        r#"mcp agentz_skill_create {"name": "two", "description": "d", "body": "b"}"#,
    )
    .await;
    wait_for_thread(&mut events, thread, &mut view, |view| {
        !view.is_working() && agent_text(view).contains("two")
    })
    .await;
    prompt(
        &connection,
        thread,
        r#"mcp-cancel agentz_skill_delete {"name": "two"}"#,
    )
    .await;
    wait_for_thread(&mut events, thread, &mut view, |view| {
        !view.is_working() && view.state.setup_cards.len() == 2
    })
    .await;

    let (connection, mut events, mut view) = hand_off(connection, &socket, thread).await;
    wait_for_thread(&mut events, thread, &mut view, |view| {
        !view.is_working() && agent_text(view).contains("closed unanswered")
    })
    .await;
    assert_eq!(open_card(&view), None);
    // One message tells of both.
    assert!(
        agent_text(&view).contains("The cards you were waiting on"),
        "{}",
        agent_text(&view)
    );
    assert_eq!(
        view.state.setup_cards[0].outcome.as_deref(),
        Some("Not answered")
    );

    prompt(
        &connection,
        thread,
        r#"mcp agentz_skill_delete {"name": "one"}"#,
    )
    .await;
    wait_for_thread(&mut events, thread, &mut view, |view| {
        open_card(view).is_some()
    })
    .await;
    let card = open_card(&view).expect("an open card");
    assert_ne!(Some(card), old_card);
    let ConnectionId::Thread(thread_id) = thread else {
        panic!("a thread's connection");
    };
    let response = connection
        .request(Request::AnswerSetupCard {
            thread_id,
            id: card,
            answer: agentz_protocol::thread::SetupAnswer::Deny,
        })
        .await
        .expect("answers the card");
    assert_eq!(response, Response::Ok);
    wait_for_thread(&mut events, thread, &mut view, |view| {
        !view.is_working() && agent_text(view).contains("user_declined")
    })
    .await;
    assert_eq!(open_card(&view), None);
}

/// Once it has handed over, the old server answers nobody: an app of a new version it answered
/// would think its server needs an update still.
#[tokio::test(flavor = "multi_thread")]
async fn the_old_server_answers_nobody_once_it_handed_over() {
    let Some(data_dir) = start_with_the_mock(serde_json::json!({})) else {
        return;
    };
    let socket = data_dir.path().join("server.sock");
    let (connection, _events) = connect_app(&socket).await.expect("connects");
    let old_pid = connection.welcome().pid;
    let response = connection
        .request(Request::HandOff {
            stop_running_turns: false,
            executable: None,
        })
        .await;
    assert_eq!(response.expect("hands off"), Response::Ok);
    let mut answers = 0;
    while answers < 40 {
        if let Ok((connection, _events)) = connect_app(&socket).await {
            assert_ne!(connection.welcome().pid, old_pid);
            answers += 1;
        }
    }
}

/// A workflow goes on across an update: its agents at work are followed by the new server, each
/// still once and with each step once.
#[tokio::test(flavor = "multi_thread")]
async fn a_workflows_agents_go_on_with_the_new_server() {
    let Some(data_dir) = start_with_the_mock(serde_json::json!({"MOCK_ACP_V2": "1"})) else {
        return;
    };
    let project_dir = tempfile::tempdir().expect("temp dir");
    let socket = data_dir.path().join("server.sock");
    let (connection, mut events) = connect_app(&socket).await.expect("connects");
    let (thread, mut view) = open_thread(&connection, project_dir.path()).await;
    let is_ready = |view: &ThreadView| *view.status() == ConnectionStatus::Ready;
    wait_for_thread(&mut events, thread, &mut view, is_ready).await;
    prompt(&connection, thread, "workflow 4").await;
    // Both first ones were read: their prompts are there to be read twice.
    let at_work = |agents: &[projects::Thread]| agents.len() == 2;
    let agents = workflow_agents_once(&connection, at_work).await;
    let cart = ConnectionId::Thread(agents[0].id);
    let read = |view: &ThreadView| view.entries().len() == 2;
    follow(&connection, &mut events, cart, read).await;

    let (connection, mut events, _) = hand_off(connection, &socket, thread).await;
    let all_ended = |agents: &[projects::Thread]| {
        let ended = |agent: &projects::Thread| {
            let task = agent.task.as_ref();
            task.is_some_and(|task| task.outcome.is_some())
        };
        agents.len() == 3 && agents.iter().all(ended)
    };
    let ended = workflow_agents_once(&connection, all_ended).await;
    let ids = |agents: &[projects::Thread]| agents.iter().map(|agent| agent.id).collect::<Vec<_>>();
    assert_eq!(ids(&ended[..2]), ids(&agents));
    let view = follow(&connection, &mut events, cart, |_| true).await;
    let kinds: Vec<&str> = view
        .entries()
        .iter()
        .map(|entry| match entry {
            Entry::UserMessage(_) => "prompt",
            Entry::ToolCall(_) => "step",
            Entry::AgentMessage(_) => "answer",
            _ => "other",
        })
        .collect();
    assert_eq!(kinds, ["prompt", "step", "answer"]);
}

/// A workflow handed over before its first agent started is followed all the same.
#[tokio::test(flavor = "multi_thread")]
async fn a_workflow_with_no_agent_yet_goes_on_with_the_new_server() {
    let Some(data_dir) = start_with_the_mock(serde_json::json!({"MOCK_ACP_V2": "1"})) else {
        return;
    };
    let project_dir = tempfile::tempdir().expect("temp dir");
    let socket = data_dir.path().join("server.sock");
    let (connection, mut events) = connect_app(&socket).await.expect("connects");
    let (thread, mut view) = open_thread(&connection, project_dir.path()).await;
    let is_ready = |view: &ThreadView| *view.status() == ConnectionStatus::Ready;
    wait_for_thread(&mut events, thread, &mut view, is_ready).await;
    prompt(&connection, thread, "workflow 1 8").await;
    let has_launched = |view: &ThreadView| {
        !view.is_working() && agent_text(view).contains("Started the workflow.")
    };
    wait_for_thread(&mut events, thread, &mut view, has_launched).await;

    let (connection, _events, _) = hand_off(connection, &socket, thread).await;
    workflow_agents_once(&connection, |agents| agents.is_empty()).await;
    let all_ended = |agents: &[projects::Thread]| {
        let ended = |agent: &projects::Thread| {
            let task = agent.task.as_ref();
            task.is_some_and(|task| task.outcome.is_some())
        };
        agents.len() == 3 && agents.iter().all(ended)
    };
    workflow_agents_once(&connection, all_ended).await;
}

/// The threads of a workflow's agents, once they're as asked, in the order they started.
async fn workflow_agents_once(
    connection: &Connection,
    is_so: impl Fn(&[projects::Thread]) -> bool,
) -> Vec<projects::Thread> {
    let deadline = Instant::now() + TIMEOUT;
    loop {
        let response = connection.request(Request::SubscribeSession).await;
        let Ok(Response::Session(session)) = response else {
            panic!("expected the session");
        };
        let mut agents: Vec<_> = session
            .projects
            .threads
            .into_iter()
            .filter(|thread| {
                let task = thread.task.as_ref();
                task.is_some_and(|task| task.workflow.is_some())
            })
            .collect();
        agents.sort_by_key(|agent| agent.id);
        if is_so(&agents) {
            return agents;
        }
        assert!(Instant::now() < deadline, "{agents:?}");
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}

/// A thread's conversation, once it's as asked.
async fn follow(
    connection: &Connection,
    events: &mut futures::channel::mpsc::UnboundedReceiver<Event>,
    thread: ConnectionId,
    is_so: impl Fn(&ThreadView) -> bool,
) -> ThreadView {
    let response = connection.request(Request::SubscribeThread(thread)).await;
    let Ok(Response::Thread(window)) = response else {
        panic!("expected the thread");
    };
    let mut view = window.into_view();
    wait_for_thread(events, thread, &mut view, is_so).await;
    view
}
