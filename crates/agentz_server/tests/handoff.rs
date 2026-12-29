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
use agentz_protocol::thread::{Entry, SecretAnswer, SecretValue, ThreadView};
use agentz_protocol::{
    CAPABILITY_HAND_OFF, ClientKind, ConnectionId, Event, Request, Response, ToolCaller,
};
use futures::StreamExt as _;

#[cfg(target_os = "linux")]
#[path = "support/processes.rs"]
mod processes;

#[path = "handoff/failed.rs"]
mod failed;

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
    let data_dir = tempfile::Builder::new()
        .prefix("az")
        .tempdir_in("/tmp")
        .expect("temp dir");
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

/// A remote MCP server that opens session `upstream-1` for whoever asks, by its address.
async fn fake_mcp_server() -> String {
    use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("listen");
    let address = listener.local_addr().expect("an address");
    tokio::spawn(async move {
        while let Ok((mut stream, _)) = listener.accept().await {
            tokio::spawn(async move {
                // The requests are small, so each comes in one or two reads; the answer doesn't
                // depend on them.
                let mut request = Vec::new();
                while !request.ends_with(b"}") {
                    let mut chunk = [0; 4096];
                    match stream.read(&mut chunk).await {
                        Ok(read) if read > 0 => request.extend_from_slice(&chunk[..read]),
                        _ => return,
                    }
                }
                let answer = r#"{"jsonrpc":"2.0","id":1,"result":{}}"#;
                let response = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\n\
                     Mcp-Session-Id: upstream-1\r\nContent-Length: {}\r\n\
                     Connection: close\r\n\r\n{answer}",
                    answer.len()
                );
                stream.write_all(response.as_bytes()).await.ok();
            });
        }
    });
    format!("http://{address}/mcp")
}

/// POSTs an MCP request to the relay as the agent does, and returns the answer's head.
async fn relayed(url: &str, authorization: &str, session: Option<&str>) -> String {
    use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};

    let (host, path) = url
        .strip_prefix("http://")
        .and_then(|rest| rest.split_once('/'))
        .expect("a loopback address");
    let session = session
        .map(|session| format!("Mcp-Session-Id: {session}\r\n"))
        .unwrap_or_default();
    let body = r#"{"jsonrpc":"2.0","id":1,"method":"tools/list","params":{}}"#;
    let mut stream = tokio::net::TcpStream::connect(host)
        .await
        .expect("connects");
    stream
        .write_all(
            format!(
                "POST /{path} HTTP/1.1\r\nHost: {host}\r\nAuthorization: {authorization}\r\n\
                 {session}Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            )
            .as_bytes(),
        )
        .await
        .expect("writes");
    let mut answer = String::new();
    tokio::time::timeout(TIMEOUT, stream.read_to_string(&mut answer))
        .await
        .expect("answered in time")
        .expect("reads");
    answer
        .split_once("\r\n\r\n")
        .map(|(head, _)| head.to_ascii_lowercase())
        .expect("an answer's head")
}

/// An agent goes on with the session a remote MCP server opened for it, through the new
/// server's relay.
#[tokio::test(flavor = "multi_thread")]
async fn an_agents_remote_mcp_session_goes_on_in_the_new_server() {
    let Some(data_dir) = start_with_the_mock(serde_json::json!({"MOCK_MCP_HTTP": "1"})) else {
        return;
    };
    let project_dir = tempfile::tempdir().expect("temp dir");
    let socket = data_dir.path().join("server.sock");
    let (connection, mut events) = connect_app(&socket).await.expect("connects");
    let response = connection
        .request(Request::SaveMcpServer {
            replacing: None,
            server: McpServer {
                name: "fake".into(),
                enabled: true,
                transport: McpTransport::Remote {
                    url: fake_mcp_server().await,
                    headers: Default::default(),
                    oauth: None,
                },
                kept_off: Vec::new(),
                sign_in: None,
                missing_environment: Vec::new(),
            },
        })
        .await
        .expect("saves the server");
    assert_eq!(response, Response::Ok);
    let (thread, mut view) = open_thread(&connection, project_dir.path()).await;
    prompt(&connection, thread, "mcp-show fake").await;
    wait_for_thread(&mut events, thread, &mut view, |view| {
        !view.is_working() && agent_text(view).starts_with("MCP: ")
    })
    .await;
    let text = agent_text(&view);
    let entry: serde_json::Value = text
        .strip_prefix("MCP: ")
        .and_then(|entry| serde_json::from_str(entry).ok())
        .unwrap_or_else(|| panic!("expected the session's entry, got {text}"));
    let url = entry["url"].as_str().expect("the relay's address");
    let authorization = entry["headers"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|header| header["name"] == "Authorization")
        .and_then(|header| header["value"].as_str())
        .expect("the session's credential");
    let opened = relayed(url, authorization, None).await;
    assert!(opened.contains("mcp-session-id: upstream-1"), "{opened}");

    let (connection, _events, _view) = hand_off(connection, &socket, thread).await;
    let answer = relayed(url, authorization, Some("upstream-1")).await;
    assert!(answer.starts_with("http/1.1 200"), "{answer}");
    let foreign = relayed(url, authorization, Some("upstream-2")).await;
    assert!(foreign.starts_with("http/1.1 404"), "{foreign}");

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

    shut_down(connection, &socket).await;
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

    shut_down(connection, &socket).await;
}
