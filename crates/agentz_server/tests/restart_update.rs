//! Updating a server that can't hand off (round topic 8 A in `design/windows/`), run as
//! processes against scratch data directories: on Windows, and on Unix with
//! `AGENTZ_NO_HAND_OFF`, which makes a server there update by restarting as a Windows server
//! does. The new binary goes in with the running one renamed aside, the server stops and
//! starts it at the same path, and the turns it cut short continue; a new binary that doesn't
//! start is replaced by the one before, started again.

#![allow(
    clippy::disallowed_methods,
    reason = "plain tests that start servers as the app does, before anything else runs"
)]

use std::path::{Path, PathBuf};
use std::process::Command;
#[cfg(unix)]
use std::process::Stdio;
use std::time::{Duration, Instant};

use agentz_client::Connection;
use agentz_protocol::agents::AgentId;
use agentz_protocol::thread::{Entry, ThreadView};
use agentz_protocol::{
    CAPABILITY_HAND_OFF, ClientKind, ConnectionId, Event, PromptPart, Request, Response,
    ServerWelcome,
};
use agentz_server::restart_update::NO_HAND_OFF_VARIABLE;
use futures::StreamExt as _;

const TIMEOUT: Duration = Duration::from_secs(30);

/// A data directory whose `server.sock` fits in `SUN_LEN`.
#[cfg(unix)]
fn data_dir() -> tempfile::TempDir {
    tempfile::Builder::new()
        .prefix("az")
        .tempdir_in("/tmp")
        .expect("temp dir")
}

#[cfg(windows)]
fn data_dir() -> tempfile::TempDir {
    tempfile::Builder::new()
        .prefix("az")
        .tempdir()
        .expect("temp dir")
}

/// Where the server on the data directory listens: its `server.sock`, or on Windows the
/// named pipe its folder names.
fn socket(data_dir: &Path) -> PathBuf {
    #[cfg(windows)]
    return paths::server_pipe(data_dir);
    #[cfg(not(windows))]
    data_dir.join("server.sock")
}

const SERVER_FILE_NAME: &str = if cfg!(windows) {
    "agentz-server.exe"
} else {
    "agentz-server"
};

/// `program` on the data directory, as a server that can't hand off.
fn command(program: &Path, data_dir: &Path, arguments: &[&str]) -> Command {
    let mut command = Command::new(program);
    command
        .args(arguments)
        .env("AGENTZ_DATA_DIR", data_dir)
        .env(NO_HAND_OFF_VARIABLE, "1")
        // Never the server of the agent running the tests.
        .env_remove("AGENTZ_SOCKET")
        // Never this Mac's Tailscale.
        .env(agentz_client::tailscale::TAILSCALE_ENV_VAR, "")
        // The server log says when the binary set aside is removed.
        .env("RUST_LOG", "info");
    command
}

fn run(program: &Path, data_dir: &Path, arguments: &[&str]) -> std::process::Output {
    when_not_busy(|| command(program, data_dir, arguments).output()).expect("runs")
}

fn run_with_releases(
    program: &Path,
    data_dir: &Path,
    releases_url: &str,
    arguments: &[&str],
) -> std::process::Output {
    when_not_busy(|| {
        command(program, data_dir, arguments)
            .env(releases::RELEASES_URL_VARIABLE, releases_url)
            .output()
    })
    .expect("runs")
}

/// Runs a binary a test just wrote: on Linux, a child another test's thread forks while the
/// file is open for writing keeps it busy until it execs.
fn when_not_busy<T>(mut run: impl FnMut() -> std::io::Result<T>) -> std::io::Result<T> {
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        match run() {
            Err(error)
                if error.kind() == std::io::ErrorKind::ExecutableFileBusy
                    && Instant::now() < deadline =>
            {
                std::thread::sleep(Duration::from_millis(20));
            }
            result => return result,
        }
    }
}

fn output_text(output: &std::process::Output) -> String {
    format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    )
}

fn pid(data_dir: &Path) -> String {
    std::fs::read_to_string(data_dir.join("server.pid"))
        .expect("the pid file")
        .trim()
        .to_string()
}

#[cfg(unix)]
fn is_running(pid: &str) -> bool {
    Command::new("kill")
        .args(["-0", pid])
        .stderr(Stdio::null())
        .status()
        .expect("kill")
        .success()
}

#[cfg(windows)]
fn is_running(pid: &str) -> bool {
    let output = Command::new("tasklist")
        .args(["/FI", &format!("PID eq {pid}"), "/NH", "/FO", "CSV"])
        .output()
        .expect("tasklist");
    String::from_utf8_lossy(&output.stdout).contains(&format!("\"{pid}\""))
}

fn wait_for_exit(pid: &str) {
    let deadline = Instant::now() + Duration::from_secs(10);
    while is_running(pid) {
        assert!(Instant::now() < deadline, "pid {pid} didn't exit");
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// The servers running from the binaries in `bin_dir`.
fn servers_running_from(bin_dir: &Path) -> Vec<String> {
    #[cfg(unix)]
    let output = Command::new("ps")
        .args(["-axo", "pid=,command="])
        .output()
        .expect("ps");
    #[cfg(windows)]
    let output = Command::new("powershell.exe")
        .args([
            "-NoProfile",
            "-Command",
            "Get-CimInstance Win32_Process -Filter \"Name='agentz-server.exe'\" | \
             ForEach-Object { \"$($_.ProcessId) $($_.CommandLine)\" }",
        ])
        .output()
        .expect("powershell");
    let folder = bin_dir
        .file_name()
        .expect("a folder name")
        .to_string_lossy()
        .into_owned();
    String::from_utf8_lossy(&output.stdout)
        .lines()
        .filter(|line| {
            let line = line.trim_end();
            line.contains(&folder) && (line.ends_with(" run") || line.ends_with(" run --restarted"))
        })
        .map(|line| line.trim().to_string())
        .collect()
}

/// What the server on the data directory says of itself.
fn welcome(data_dir: &Path) -> ServerWelcome {
    let socket = socket(data_dir);
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("a runtime")
        .block_on(async move {
            agentz_client::bare::connect_local(&socket, ClientKind::Cli, "0.0.0-test".into())
                .await
                .expect("connects")
                .expect("a server runs")
                .welcome()
                .clone()
        })
}

/// A copy of the server in a folder of its own, and its bytes.
fn server_copy() -> (tempfile::TempDir, PathBuf, Vec<u8>) {
    let bin_dir = tempfile::tempdir().expect("temp dir");
    let installed = bin_dir.path().join(SERVER_FILE_NAME);
    std::fs::copy(env!("CARGO_BIN_EXE_agentz-server"), &installed).expect("copies the server");
    let binary = std::fs::read(&installed).expect("reads the server");
    (bin_dir, installed, binary)
}

fn release_asset() -> String {
    let platform = agentz_client::ssh::RemotePlatform::current().expect("a published platform");
    releases::server_asset_name(platform.rust_target())
}

fn log_text(data_dir: &Path) -> String {
    std::fs::read_to_string(data_dir.join("logs/server.log")).unwrap_or_default()
}

/// Stops the server on the data directory however the test ends.
struct StopsServer<'a>(&'a Path);

impl Drop for StopsServer<'_> {
    fn drop(&mut self) {
        let stopped = Command::new(env!("CARGO_BIN_EXE_agentz-server"))
            .arg("stop")
            .env("AGENTZ_DATA_DIR", self.0)
            .env_remove("AGENTZ_SOCKET")
            .output();
        if let Err(error) = stopped {
            eprintln!("couldn't stop the server: {error}");
        }
    }
}

/// `update --latest` on a server that can't hand off: the download goes in with the running
/// binary renamed aside, the server stops and starts it at the same path, and then one
/// server runs, the new binary, which deletes the binary set aside as it starts.
#[test]
fn updates_by_restarting_into_the_new_binary() {
    let data_dir = data_dir();
    let _stops = StopsServer(data_dir.path());
    let (bin_dir, installed, binary) = server_copy();
    let digest = releases::test_support::sha256_hex(&binary);
    let release = releases::test_support::FakeRelease::serve(
        "99.0.0",
        vec![(release_asset(), releases::test_support::gzip(&binary))],
        None,
    );

    // The server reads the release, so never GitHub's.
    let output = run_with_releases(&installed, data_dir.path(), release.url(), &["start"]);
    assert!(output.status.success(), "{}", output_text(&output));
    let old_pid = pid(data_dir.path());
    let before = welcome(data_dir.path());
    assert!(
        !before
            .capabilities
            .iter()
            .any(|capability| capability == CAPABILITY_HAND_OFF)
    );
    assert_eq!(before.build, None);

    let output = run_with_releases(
        &installed,
        data_dir.path(),
        release.url(),
        &["update", "--latest", "99.0.0"],
    );
    let text = output_text(&output);
    assert!(output.status.success(), "{text}");
    assert!(text.contains("Restarting into it"), "{text}");
    assert!(
        text.contains(&format!("pid {old_pid} restarted as pid")),
        "{text}"
    );

    let new_pid = pid(data_dir.path());
    assert_ne!(new_pid, old_pid);
    wait_for_exit(&old_pid);
    // The new binary: its build was recorded as it was installed, before it started.
    let after = welcome(data_dir.path());
    assert_eq!(after.pid.to_string(), new_pid);
    assert_eq!(after.build.as_deref(), Some(digest.as_str()));
    assert_eq!(std::fs::read(&installed).expect("reads the server"), binary);
    assert_eq!(servers_running_from(bin_dir.path()).len(), 1);

    // The running binary was renamed aside to make way, and the new server removes it.
    let previous = agentz_server::previous_binary::previous_path(&installed);
    let deadline = Instant::now() + Duration::from_secs(10);
    while previous.exists() {
        assert!(Instant::now() < deadline, "{} is left", previous.display());
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(
        log_text(data_dir.path()).contains("removed the binary before"),
        "{}",
        log_text(data_dir.path())
    );
    assert!(!bin_dir.path().join(".agentz-server.new").exists());

    let output = run(&installed, data_dir.path(), &["stop"]);
    assert!(output.status.success(), "{}", output_text(&output));
    wait_for_exit(&new_pid);
}

/// A new binary that doesn't start: the binary before is put back at the path and started,
/// so a server runs it, and `update` says why it failed.
#[test]
fn a_new_binary_that_doesnt_start_is_replaced_by_the_one_before() {
    let data_dir = data_dir();
    let _stops = StopsServer(data_dir.path());
    let (bin_dir, installed, binary) = server_copy();
    // A program that starts and exits 1: a script on Unix, and on Windows, which runs only
    // `.exe`s, `where.exe`, which without arguments does.
    #[cfg(unix)]
    let broken = b"#!/bin/sh\necho 'not a server' >&2\nexit 1\n".to_vec();
    #[cfg(windows)]
    let broken = std::fs::read(r"C:\Windows\System32\where.exe").expect("reads where.exe");
    let release = releases::test_support::FakeRelease::serve(
        "99.0.0",
        vec![(release_asset(), releases::test_support::gzip(&broken))],
        None,
    );
    // The server reads the release, so never GitHub's.
    let output = run_with_releases(&installed, data_dir.path(), release.url(), &["start"]);
    assert!(output.status.success(), "{}", output_text(&output));
    let old_pid = pid(data_dir.path());

    let output = run_with_releases(
        &installed,
        data_dir.path(),
        release.url(),
        &["update", "--latest", "99.0.0"],
    );
    let text = output_text(&output);
    assert!(!output.status.success(), "{text}");
    assert!(
        text.contains(&format!(
            "the server (pid {old_pid}) stopped to update, but the new server didn't start"
        )),
        "{text}"
    );
    assert!(text.contains("The binary before is back at"), "{text}");

    wait_for_exit(&old_pid);
    assert_eq!(std::fs::read(&installed).expect("reads the server"), binary);
    assert!(!agentz_server::previous_binary::previous_path(&installed).exists());
    let restored = pid(data_dir.path());
    assert_ne!(restored, old_pid);
    assert!(is_running(&restored));
    assert!(text.contains(&format!("runs as pid {restored}")), "{text}");
    assert_eq!(welcome(data_dir.path()).pid.to_string(), restored);
    assert_eq!(servers_running_from(bin_dir.path()).len(), 1);

    let output = run(&installed, data_dir.path(), &["stop"]);
    assert!(output.status.success(), "{}", output_text(&output));
    wait_for_exit(&restored);
}

/// The boot service's launcher follows the server a restart started, as it follows a
/// handoff, rather than starting another. Windows has no launcher: its Run entry starts the
/// server once.
#[cfg(unix)]
#[test]
fn the_launcher_follows_a_restart() {
    let data_dir = data_dir();
    let _stops = StopsServer(data_dir.path());
    let server = Path::new(env!("CARGO_BIN_EXE_agentz-server"));
    let output = run(server, data_dir.path(), &["start"]);
    assert!(output.status.success(), "{}", output_text(&output));
    let adopted = pid(data_dir.path());
    let mut launcher = command(server, data_dir.path(), &["service", "run"])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .expect("runs the launcher");
    let launcher_note = data_dir.path().join("server/launcher.json");
    let deadline = Instant::now() + Duration::from_secs(10);
    while !launcher_note.exists() {
        assert!(Instant::now() < deadline, "the launcher didn't start");
        std::thread::sleep(Duration::from_millis(50));
    }
    // Adopting the server, it asks the socket who answers.
    std::thread::sleep(Duration::from_millis(500));

    let output = run(server, data_dir.path(), &["update"]);
    let text = output_text(&output);
    assert!(output.status.success(), "{text}");
    assert!(text.contains("restarted as pid"), "{text}");
    let restarted = pid(data_dir.path());
    assert_ne!(restarted, adopted);
    wait_for_exit(&adopted);
    // Followed, not replaced.
    std::thread::sleep(Duration::from_secs(1));
    assert_eq!(pid(data_dir.path()), restarted);
    assert_eq!(welcome(data_dir.path()).pid.to_string(), restarted);
    assert!(launcher.try_wait().expect("the launcher").is_none());

    let output = run(server, data_dir.path(), &["stop"]);
    assert!(output.status.success(), "{}", output_text(&output));
    wait_for_exit(&restarted);
    let deadline = Instant::now() + Duration::from_secs(10);
    let exit = loop {
        if let Some(exit) = launcher.try_wait().expect("the launcher") {
            break exit;
        }
        assert!(Instant::now() < deadline, "the launcher didn't exit");
        std::thread::sleep(Duration::from_millis(50));
    };
    assert!(exit.success());
}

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

/// Update Server on a server that can't hand off, in the middle of a turn: it first says
/// what a restart stops, and once told to go ahead, restarts, and the new server continues
/// the turn with "Continue where you left off".
#[tokio::test(flavor = "multi_thread")]
async fn a_turn_the_restart_cut_short_continues() {
    let path = std::env::var_os("PATH").unwrap_or_default();
    let python_names: &[&str] = if cfg!(windows) {
        &["python.exe", "python3.exe"]
    } else {
        &["python3"]
    };
    let Some(python) = std::env::split_paths(&path)
        .flat_map(|dir| python_names.iter().map(move |name| dir.join(name)))
        // Not the Microsoft Store's stand-in, which only offers to install Python.
        .find(|candidate| {
            candidate.is_file() && !candidate.to_string_lossy().contains("WindowsApps")
        })
    else {
        eprintln!("skipping: python3 not found");
        return;
    };
    let script = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../agent_thread/test_support/mock_agent.py");
    let data_dir = data_dir();
    let _stops = StopsServer(data_dir.path());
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
    let socket = socket(data_dir.path());
    let server = Path::new(env!("CARGO_BIN_EXE_agentz-server"));
    let output = run(server, data_dir.path(), &["start"]);
    assert!(output.status.success(), "{}", output_text(&output));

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
    let Response::Thread(window) = connection
        .request(Request::SubscribeThread(thread))
        .await
        .expect("subscribes")
    else {
        panic!("expected the thread");
    };
    let mut view = window.into_view();
    // Its turn runs until it's stopped.
    connection
        .request(Request::Prompt {
            connection: thread,
            prompt: PromptPart::text("running"),
            message_id: None,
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

    let asked = connection
        .request(Request::HandOff {
            stop_running_turns: false,
            executable: None,
        })
        .await
        .expect("answers");
    let Response::WouldRestart { turns, .. } = asked else {
        panic!("expected what a restart stops, got {asked:?}");
    };
    assert_eq!(turns, vec!["running".to_string()]);
    assert!(view.is_working(), "nothing stopped");

    // A client that doesn't hang up: the server closes its connection before it starts the
    // new one, since a Windows pipe can't be made again while one is open.
    let (bystander, mut bystander_events) = connect_app(&socket).await.expect("connects");
    let restarted = connection
        .request(Request::HandOff {
            stop_running_turns: true,
            executable: None,
        })
        .await
        .expect("answers as it stops");
    assert!(matches!(restarted, Response::Ok), "{restarted:?}");
    drop(connection);
    tokio::time::timeout(TIMEOUT, async {
        while bystander_events.next().await.is_some() {}
    })
    .await
    .expect("the server closed the other connection");
    drop(bystander);

    let deadline = Instant::now() + TIMEOUT;
    let (connection, mut events) = loop {
        if let Ok((connection, events)) = connect_app(&socket).await
            && connection.welcome().pid != old_pid
        {
            break (connection, events);
        }
        assert!(Instant::now() < deadline, "the new server doesn't answer");
        tokio::time::sleep(Duration::from_millis(50)).await;
    };
    let Response::Thread(window) = connection
        .request(Request::SubscribeThread(thread))
        .await
        .expect("subscribes")
    else {
        panic!("expected the thread");
    };
    let mut view = window.into_view();
    wait_for_thread(&mut events, thread, &mut view, |view| {
        view.entries().iter().any(|entry| {
            matches!(entry, Entry::AgentMessage(text)
                if text.contains("Echo: Continue where you left off"))
        })
    })
    .await;
    let continuation = view
        .entries()
        .iter()
        .position(|entry| {
            matches!(entry, Entry::UserMessage(text)
                if text.starts_with("Continue where you left off."))
        })
        .expect("the continuation");
    assert_eq!(
        view.prompt_sender(continuation),
        Some(projects::ThreadCreator::Server)
    );
}
