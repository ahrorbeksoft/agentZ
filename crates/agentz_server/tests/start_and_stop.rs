//! Starting and stopping the real server when something is in the way: others that start at
//! once, a lock that can't be taken, and servers that go or follow each other meanwhile.
#![cfg(unix)]
#![allow(
    clippy::disallowed_methods,
    reason = "tests run commands and wait for them"
)]

use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use agentz_protocol::bare::{
    BareClientMessage, BareResponse, BareResult, BareServerMessage, UpdateFailure, UpdateStage,
};
use agentz_protocol::{
    ClientHello, ClientMessage, PROTOCOL_VERSION, Response, ServerMessage, ServerWelcome,
    read_message, write_message,
};

fn server(data_dir: &Path, argument: &str) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_agentz-server"));
    command
        .arg(argument)
        .env("AGENTZ_DATA_DIR", data_dir)
        // Never the server of the agent running the tests.
        .env_remove("AGENTZ_SOCKET")
        // Never this machine's Tailscale.
        .env(agentz_client::tailscale::TAILSCALE_ENV_VAR, "")
        .env("RUST_LOG", "warn");
    command
}

/// Stops the data directory's server as the test ends, however it does.
struct StopsServer<'a>(&'a Path);

impl Drop for StopsServer<'_> {
    fn drop(&mut self) {
        server(self.0, "stop")
            .stderr(Stdio::null())
            .status()
            .expect("stop");
    }
}

/// A socket nobody listens on, as a server that died leaves.
fn leave_a_dead_socket(data_dir: &Path) {
    drop(std::os::unix::net::UnixListener::bind(data_dir.join("server.sock")).expect("binds"));
}

fn wait_until_ended(child: &mut Child, within: Duration) -> Option<std::process::ExitStatus> {
    let deadline = Instant::now() + within;
    loop {
        if let Some(status) = child.try_wait().expect("waits") {
            return Some(status);
        }
        if Instant::now() > deadline {
            return None;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// Each `start` of several at once succeeds, whichever's server it is that runs: the app, an
/// SSH proxy and a shell do so after a crash.
#[test]
fn every_start_at_once_finds_the_one_server() {
    for _ in 0..5 {
        let data_dir = tempfile::tempdir().expect("temp dir");
        let _stops = StopsServer(data_dir.path());
        leave_a_dead_socket(data_dir.path());
        let started: Vec<_> = (0..6)
            .map(|_| server(data_dir.path(), "start").spawn().expect("start"))
            .collect();
        for mut start in started {
            assert!(start.wait().expect("start ends").success());
        }
    }
}

/// What can't be locked, as a network folder without locks or one another user left, is no
/// reason to run no server at all.
#[test]
fn a_server_starts_where_it_cant_lock() {
    let data_dir = tempfile::tempdir().expect("temp dir");
    let _stops = StopsServer(data_dir.path());
    std::fs::create_dir(data_dir.path().join("server.lock")).expect("a folder in its place");
    assert!(
        server(data_dir.path(), "start")
            .status()
            .expect("start")
            .success()
    );
}

/// One that hangs as it starts, holding the lock, doesn't pile up others behind it, each of
/// which would start whenever it let go.
#[test]
fn a_server_gives_up_on_one_that_never_gets_to_listen() {
    let data_dir = tempfile::tempdir().expect("temp dir");
    let held = std::fs::File::create(data_dir.path().join("server.lock")).expect("the lock");
    held.lock().expect("locks");
    let mut waiting = server(data_dir.path(), "run")
        .stderr(Stdio::null())
        .spawn()
        .expect("run");
    let ended = wait_until_ended(&mut waiting, Duration::from_secs(20));
    if ended.is_none() {
        waiting.kill().expect("kills");
        waiting.wait().expect("ends");
    }
    assert!(ended.is_some_and(|status| !status.success()), "{ended:?}");
}

/// The next client on `listener`, told that the server is the process `pid`.
async fn welcome_client(listener: &tokio::net::UnixListener, pid: u32) -> tokio::net::UnixStream {
    let (mut stream, _) = listener.accept().await.expect("a client");
    let hello = read_message::<ClientHello>(&mut stream).await;
    assert!(hello.expect("a hello").is_some());
    let welcome: ServerWelcome = serde_json::from_value(serde_json::json!({
        "protocol_version": PROTOCOL_VERSION,
        "server_version": "0.0.0-test",
        "machine": {"id": "m", "hostname": "h", "os": "linux", "arch": "x86_64"},
        "pid": pid,
    }))
    .expect("a welcome");
    write_message(&mut stream, &welcome).await.expect("written");
    stream
}

/// Stands in for servers that follow each other on one socket, as after a handoff or a crash:
/// each says it's its process, which ends once it's asked to stop, having answered or not.
/// Returns how many were asked.
fn serve_stops(
    data_dir: &Path,
    servers: Vec<(Child, bool)>,
) -> (
    tokio::runtime::Runtime,
    std::sync::Arc<std::sync::atomic::AtomicUsize>,
) {
    let asked = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let listener =
        std::os::unix::net::UnixListener::bind(data_dir.join("server.sock")).expect("binds");
    listener.set_nonblocking(true).expect("nonblocking");
    let runtime = tokio::runtime::Runtime::new().expect("runtime");
    let count = asked.clone();
    runtime.spawn(async move {
        let listener = tokio::net::UnixListener::from_std(listener).expect("a listener");
        for (mut process, answers) in servers {
            loop {
                let mut stream = welcome_client(&listener, process.id()).await;
                // `stop` looks who's there first, and hangs up.
                let Ok(Some(ClientMessage::Request { id, .. })) = read_message(&mut stream).await
                else {
                    continue;
                };
                count.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                if answers {
                    let result = Ok(Response::Ok);
                    write_message(&mut stream, &ServerMessage::Response { id, result })
                        .await
                        .expect("answered");
                }
                process.kill().expect("kills");
                process.wait().expect("ends");
                break;
            }
        }
    });
    (runtime, asked)
}

fn a_process() -> Child {
    Command::new("sleep").arg("60").spawn().expect("sleep")
}

fn stops_in_time(data_dir: &Path) {
    let mut stop = server(data_dir, "stop").spawn().expect("stop");
    let ended = wait_until_ended(&mut stop, Duration::from_secs(10));
    if ended.is_none() {
        stop.kill().expect("kills");
        stop.wait().expect("ends");
    }
    assert!(ended.is_some_and(|status| status.success()), "{ended:?}");
}

/// A server that stopped has, though its socket is still there: another listens on it by now,
/// or it crashed. `stop` waited 80 seconds for the socket to go, and said it didn't exit.
#[test]
fn a_stop_ends_with_the_server_it_asked() {
    let data_dir = tempfile::tempdir().expect("temp dir");
    let (_runtime, asked) = serve_stops(data_dir.path(), vec![(a_process(), true)]);
    stops_in_time(data_dir.path());
    assert_eq!(asked.load(std::sync::atomic::Ordering::SeqCst), 1);
}

/// One that handed off as it was asked, and so never answered, leaves another running: that
/// one is asked too.
#[test]
fn a_stop_goes_after_the_server_handed_to() {
    let data_dir = tempfile::tempdir().expect("temp dir");
    let servers = vec![(a_process(), false), (a_process(), true)];
    let (_runtime, asked) = serve_stops(data_dir.path(), servers);
    stops_in_time(data_dir.path());
    assert_eq!(asked.load(std::sync::atomic::Ordering::SeqCst), 2);
}

/// What `update` says, asking servers that follow each other on one socket: each answers so,
/// and ends.
fn update_asks(servers: Vec<(Child, BareResult)>) -> std::process::Output {
    let data_dir = tempfile::tempdir().expect("temp dir");
    let socket = data_dir.path().join("server.sock");
    let listener = std::os::unix::net::UnixListener::bind(&socket).expect("binds");
    listener.set_nonblocking(true).expect("nonblocking");
    let runtime = tokio::runtime::Runtime::new().expect("runtime");
    runtime.spawn(async move {
        let listener = tokio::net::UnixListener::from_std(listener).expect("a listener");
        for (mut process, result) in servers {
            let mut stream = welcome_client(&listener, process.id()).await;
            let asked = read_message::<BareClientMessage>(&mut stream).await;
            let id = asked.expect("reads").expect("a request").id;
            write_message(&mut stream, &BareServerMessage::Response { id, result })
                .await
                .expect("answered");
            process.kill().expect("kills");
            process.wait().expect("ends");
        }
    });
    let update = server(data_dir.path(), "update")
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("update");
    update.wait_with_output().expect("update ends")
}

fn stopping() -> BareResult {
    Err(UpdateFailure {
        stage: UpdateStage::HandOff,
        message: "the server is stopping".into(),
        stopping: true,
    })
}

/// `update` said that handing off failed and the server "keeps running", of one that was
/// stopping.
#[test]
fn an_update_says_that_the_server_was_stopping() {
    let process = a_process();
    let pid = process.id();
    let output = update_asks(vec![(process, stopping())]);
    let text = String::from_utf8_lossy(&output.stdout);
    assert!(output.status.success(), "{output:?}");
    assert!(
        text.contains(&format!("The server (pid {pid}) was stopping")) && text.contains("start"),
        "{output:?}"
    );
}

/// The one that followed it is updated, as the user asked.
#[test]
fn an_update_goes_after_the_next_server() {
    let next = a_process();
    let pid = next.id();
    let answer = Ok(BareResponse::AlreadyCurrent("9.9.9".into()));
    let output = update_asks(vec![(a_process(), stopping()), (next, answer)]);
    assert!(output.status.success(), "{output:?}");
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        format!("The server (pid {pid}) already runs agentZ 9.9.9.\n")
    );
}
