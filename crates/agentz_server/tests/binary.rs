//! `agentz-server start`, `proxy`, `stop` and `update`, run as processes against a scratch data
//! directory.
//!
//! On Windows the server restarts to update rather than handing off (round topic 8 A in
//! `design/windows/`, tested in `restart_update.rs`), Windows starts it at login with no
//! launcher (topic 7 B), and releases have no Windows server yet, so the tests of handing off,
//! of downloads and of the launcher are Unix's.

#![allow(
    clippy::disallowed_methods,
    reason = "a plain test, with no executor to block"
)]

use std::io::{Read as _, Write as _};
#[cfg(unix)]
use std::os::unix::fs::PermissionsExt as _;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use agentz_protocol::{ClientHello, ClientKind, PROTOCOL_VERSION, ServerWelcome};

#[path = "support/processes.rs"]
mod processes;
#[cfg(unix)]
use processes::is_running;
use processes::listening;

fn server(data_dir: &Path, argument: &str) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_agentz-server"));
    command
        .arg(argument)
        .env("AGENTZ_DATA_DIR", data_dir)
        // Never the server of the agent running the tests.
        .env_remove("AGENTZ_SOCKET")
        // Never this Mac's Tailscale: Browsers would turn its `tailscale serve` on.
        .env(agentz_client::tailscale::TAILSCALE_ENV_VAR, "")
        .env("RUST_LOG", "warn");
    command
}

fn frame(message: &impl serde::Serialize) -> Vec<u8> {
    let body = serde_json::to_vec(message).expect("encodes");
    let mut frame = u32::try_from(body.len())
        .expect("fits")
        .to_le_bytes()
        .to_vec();
    frame.extend(body);
    frame
}

#[test]
fn starts_proxies_and_stops() {
    let data_dir = tempfile::tempdir().expect("temp dir");
    let pid_file = data_dir.path().join("server.pid");

    let status = server(data_dir.path(), "start").status().expect("start");
    assert!(status.success());
    assert!(listening(data_dir.path()));
    let pid = std::fs::read_to_string(&pid_file).expect("pid file");
    // Starting again finds the running server.
    let status = server(data_dir.path(), "start").status().expect("start");
    assert!(status.success());
    assert_eq!(std::fs::read_to_string(&pid_file).expect("pid file"), pid);

    let mut proxy = server(data_dir.path(), "proxy")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .expect("proxy");
    let mut stdin = proxy.stdin.take().expect("stdin");
    stdin
        .write_all(&frame(&ClientHello {
            protocol_version: PROTOCOL_VERSION,
            client_version: "0.0.0-test".into(),
            client_kind: ClientKind::App,
            bare: false,
            machine: None,
            compress: false,
            over_ssh: false,
        }))
        .expect("hello");
    let mut stdout = proxy.stdout.take().expect("stdout");
    let mut length = [0; 4];
    stdout.read_exact(&mut length).expect("welcome length");
    let mut body = vec![0; u32::from_le_bytes(length) as usize];
    stdout.read_exact(&mut body).expect("welcome");
    let welcome: ServerWelcome = serde_json::from_slice(&body).expect("decodes");
    assert_eq!(welcome.pid.to_string(), pid);
    drop(stdin);
    assert!(proxy.wait().expect("proxy exits").success());

    let status = server(data_dir.path(), "stop").status().expect("stop");
    assert!(status.success());
    let deadline = Instant::now() + Duration::from_secs(10);
    while listening(data_dir.path()) {
        assert!(Instant::now() < deadline, "the server still listens");
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(!pid_file.exists());
}

/// SIGTERM, as the boot service and a system shutting down send, ends it as `stop` does.
#[cfg(unix)]
#[test]
fn stops_cleanly_when_told_to_terminate() {
    let data_dir = tempfile::tempdir().expect("temp dir");
    let mut running = server(data_dir.path(), "run").spawn().expect("run");
    let deadline = Instant::now() + Duration::from_secs(30);
    // It listens before it hears signals, and answers after.
    while status(data_dir.path()).0["running"] != true {
        assert!(Instant::now() < deadline, "the server doesn't answer");
        std::thread::sleep(Duration::from_millis(20));
    }
    let signalled = Command::new("kill")
        .args(["-TERM", &running.id().to_string()])
        .status()
        .expect("kill");
    assert!(signalled.success());
    assert!(running.wait().expect("it exits").success());
    assert!(!data_dir.path().join("server.sock").exists());
    assert!(!data_dir.path().join("server.pid").exists());
}

/// A server that's stopped takes connections and answers none: `status` says so rather than
/// wait for ever.
#[cfg(unix)]
#[test]
fn status_reports_a_server_that_does_not_answer() {
    let data_dir = tempfile::tempdir().expect("temp dir");
    let started = server(data_dir.path(), "start").status().expect("start");
    assert!(started.success());
    let pid = pid(data_dir.path());
    let signal = |name: &str| {
        let sent = Command::new("kill").args([name, pid.trim()]).status();
        assert!(sent.expect("kill").success());
    };
    signal("-STOP");
    let (shown, code) = status(data_dir.path());
    signal("-CONT");
    assert_eq!(shown["problems"][0]["name"], "not-answering", "{shown}");
    assert_eq!(shown["pid"].to_string(), pid.trim());
    assert_eq!(code, Some(2));
    let stopped = server(data_dir.path(), "stop").status().expect("stop");
    assert!(stopped.success());
}

fn pid(data_dir: &Path) -> String {
    std::fs::read_to_string(data_dir.join("server.pid")).expect("pid file")
}

/// The pages server's port and token, from `artifacts/server.json`, once the server has
/// written them: it accepts connections a moment before its pages server starts.
#[cfg(unix)]
fn pages(data_dir: &Path) -> (u16, String) {
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        let file = std::fs::read_to_string(data_dir.join("artifacts/server.json"))
            .ok()
            .and_then(|text| serde_json::from_str::<serde_json::Value>(&text).ok());
        if let Some(file) = file
            && let Some(port) = file["port"].as_u64().filter(|port| *port != 0)
        {
            let token = file["token"].as_str().expect("a token").to_string();
            return (port as u16, token);
        }
        assert!(Instant::now() < deadline, "no pages server file");
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// The status line the pages server answers its home page with.
#[cfg(unix)]
fn pages_status(port: u16, token: &str) -> String {
    let mut stream = std::net::TcpStream::connect(("127.0.0.1", port)).expect("connects");
    stream
        .set_read_timeout(Some(Duration::from_secs(10)))
        .expect("a timeout");
    write!(
        stream,
        "GET /?t={token} HTTP/1.1\r\nHost: localhost\r\n\r\n"
    )
    .expect("asks");
    let mut reply = Vec::new();
    stream.read_to_end(&mut reply).expect("reads");
    String::from_utf8_lossy(&reply)
        .lines()
        .next()
        .unwrap_or_default()
        .to_string()
}

#[cfg(unix)]
fn wait_for_exit(pid: &str) {
    let deadline = Instant::now() + Duration::from_secs(10);
    while is_running(pid) {
        assert!(Instant::now() < deadline, "pid {pid} didn't exit");
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// `update` hands off as the app's Update Server does: a new server takes over, on the same
/// socket, and the pages server keeps its port, so open pages and links keep working.
#[cfg(unix)]
#[test]
fn updates_by_handing_off() {
    let data_dir = tempfile::tempdir().expect("temp dir");
    let output = server(data_dir.path(), "update").output().expect("update");
    assert!(output.status.success());
    assert!(String::from_utf8_lossy(&output.stdout).contains("No server is running"));

    let status = server(data_dir.path(), "start").status().expect("start");
    assert!(status.success());
    let old_pid = pid(data_dir.path());
    let (port, token) = pages(data_dir.path());
    assert_eq!(pages_status(port, &token), "HTTP/1.1 200 OK");

    let output = server(data_dir.path(), "update").output().expect("update");
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        output.status.success(),
        "{stdout}{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(stdout.contains("Updated the server"), "{stdout}");
    let new_pid = pid(data_dir.path());
    assert_ne!(new_pid, old_pid);
    assert!(data_dir.path().join("server.sock").exists());

    wait_for_exit(&old_pid);
    assert_eq!(pages(data_dir.path()), (port, token.clone()));
    assert_eq!(pages_status(port, &token), "HTTP/1.1 200 OK");

    let status = server(data_dir.path(), "stop").status().expect("stop");
    assert!(status.success());
    wait_for_exit(&new_pid);
}

/// When the new server can't take over, the old one keeps running, and `update` says so.
#[cfg(unix)]
#[test]
fn a_failed_update_keeps_the_old_server() {
    let data_dir = tempfile::tempdir().expect("temp dir");
    // The server hands off to the binary at its own path, which is broken here.
    let bin_dir = tempfile::tempdir().expect("temp dir");
    let installed = bin_dir.path().join("agentz-server");
    std::fs::copy(env!("CARGO_BIN_EXE_agentz-server"), &installed).expect("copies the server");
    let status = when_not_busy(|| {
        Command::new(&installed)
            .arg("start")
            .env("AGENTZ_DATA_DIR", data_dir.path())
            .env(agentz_client::tailscale::TAILSCALE_ENV_VAR, "")
            .env("RUST_LOG", "warn")
            .status()
    })
    .expect("start");
    assert!(status.success());
    let old_pid = pid(data_dir.path());
    std::fs::remove_file(&installed).expect("removes the server");
    std::fs::write(&installed, "#!/bin/sh\nexit 1\n").expect("breaks the server");
    std::fs::set_permissions(&installed, std::fs::Permissions::from_mode(0o755))
        .expect("makes it runnable");

    let output = server(data_dir.path(), "update").output().expect("update");
    assert!(!output.status.success());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains(&format!(
            "handing off failed, so the server (pid {old_pid}) keeps running"
        )),
        "{stderr}"
    );
    assert_eq!(pid(data_dir.path()), old_pid);
    assert!(is_running(&old_pid));
    let (port, token) = pages(data_dir.path());
    assert_eq!(pages_status(port, &token), "HTTP/1.1 200 OK");

    let status = server(data_dir.path(), "stop").status().expect("stop");
    assert!(status.success());
    wait_for_exit(&old_pid);
}

/// A copy of the server in a folder of its own.
#[cfg(unix)]
fn server_copy() -> (tempfile::TempDir, std::path::PathBuf) {
    let bin_dir = tempfile::tempdir().expect("temp dir");
    let installed = bin_dir.path().join("agentz-server");
    std::fs::copy(env!("CARGO_BIN_EXE_agentz-server"), &installed).expect("copies the server");
    (bin_dir, installed)
}

/// The copy, and gzipped as a release publishes it.
#[cfg(unix)]
fn compressed_server_copy() -> (tempfile::TempDir, std::path::PathBuf, Vec<u8>) {
    let (bin_dir, installed) = server_copy();
    let compressed = Command::new("gzip")
        .arg("-c")
        .arg(&installed)
        .output()
        .expect("gzip");
    assert!(compressed.status.success());
    (bin_dir, installed, compressed.stdout)
}

#[cfg(unix)]
fn release_asset() -> String {
    let platform = agentz_client::ssh::RemotePlatform::current().expect("a published platform");
    releases::server_asset_name(platform.rust_target())
}

#[cfg(unix)]
fn run_installed(
    installed: &Path,
    data_dir: &Path,
    releases_url: &str,
    arguments: &[&str],
) -> std::process::Output {
    when_not_busy(|| {
        Command::new(installed)
            .args(arguments)
            .env("AGENTZ_DATA_DIR", data_dir)
            .env(releases::RELEASES_URL_VARIABLE, releases_url)
            .env(agentz_client::tailscale::TAILSCALE_ENV_VAR, "")
            .env("RUST_LOG", "warn")
            .output()
    })
    .expect("runs")
}

/// Runs a binary a test just wrote. On Linux a child another test's thread forks while the
/// file is still open for writing keeps that descriptor until it execs, and running the file
/// meanwhile fails with "Text file busy".
#[cfg(unix)]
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

/// `update --latest <version>` has the server download that release's server from a fake
/// release, check it against `SHA256SUMS`, install it over its own binary (recording its
/// SHA-256 as the SSH installer does) and hand off to it; with no server running, it installs
/// over the binary it runs.
#[cfg(unix)]
#[test]
fn updates_to_a_downloaded_release() {
    let data_dir = tempfile::tempdir().expect("temp dir");
    let (bin_dir, installed, compressed) = compressed_server_copy();
    let binary = std::fs::read(&installed).expect("reads the server");
    let digest = releases::test_support::sha256_hex(&binary);
    let release = releases::test_support::FakeRelease::serve(
        "99.0.0",
        vec![(release_asset(), compressed)],
        None,
    );
    let build_file = bin_dir.path().join("agentz-server.sha256");

    let output = run_installed(
        &installed,
        data_dir.path(),
        release.url(),
        &["update", "--latest", "99.0.0"],
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        output.status.success(),
        "{stdout}{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(
        stdout.contains("No server is running; installed agentz-server 99.0.0"),
        "{stdout}"
    );
    assert_eq!(
        std::fs::read_to_string(&build_file).expect("the build"),
        format!("{digest}\n")
    );
    std::fs::remove_file(&build_file).expect("removes the build");

    let output = run_installed(&installed, data_dir.path(), release.url(), &["start"]);
    assert!(output.status.success());
    let old_pid = pid(data_dir.path());
    let output = run_installed(
        &installed,
        data_dir.path(),
        release.url(),
        &["update", "--latest", "99.0.0"],
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        output.status.success(),
        "{stdout}{}",
        String::from_utf8_lossy(&output.stderr)
    );
    for step in [
        "Reading the release",
        "Downloading agentz-server",
        "SHA256SUMS",
        "Handing the terminals",
    ] {
        assert!(stdout.contains(step), "{step}: {stdout}");
    }
    assert!(stdout.contains("Updated the server"), "{stdout}");
    let new_pid = pid(data_dir.path());
    assert_ne!(new_pid, old_pid);
    wait_for_exit(&old_pid);
    assert_eq!(std::fs::read(&installed).expect("reads the server"), binary);
    assert_eq!(
        std::fs::read_to_string(&build_file).expect("the build"),
        format!("{digest}\n")
    );
    assert_eq!(
        release
            .requests()
            .iter()
            .filter(|path| path.as_str() == "/releases/download/v99.0.0/SHA256SUMS")
            .count(),
        2
    );

    let output = run_installed(&installed, data_dir.path(), release.url(), &["stop"]);
    assert!(output.status.success());
    wait_for_exit(&new_pid);
}

/// A download that doesn't match the release's checksums installs nothing, and the server
/// keeps running.
#[cfg(unix)]
#[test]
fn a_damaged_download_keeps_the_old_server() {
    let data_dir = tempfile::tempdir().expect("temp dir");
    let (bin_dir, installed) = server_copy();
    let binary = std::fs::read(&installed).expect("reads the server");
    let checksums = format!("{}  {}\n", "0".repeat(64), release_asset());
    let release = releases::test_support::FakeRelease::serve(
        "99.0.0",
        vec![(release_asset(), b"a damaged download".to_vec())],
        Some(checksums),
    );
    let output = run_installed(&installed, data_dir.path(), release.url(), &["start"]);
    assert!(output.status.success());
    let old_pid = pid(data_dir.path());

    let output = run_installed(
        &installed,
        data_dir.path(),
        release.url(),
        &["update", "--latest"],
    );
    assert!(!output.status.success());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains(&format!(
            "the download didn't match the release's checksums, so the server (pid {old_pid}) \
             keeps running"
        )),
        "{stderr}"
    );
    assert_eq!(pid(data_dir.path()), old_pid);
    assert!(is_running(&old_pid));
    assert_eq!(std::fs::read(&installed).expect("reads the server"), binary);
    assert_eq!(std::fs::read_dir(bin_dir.path()).expect("lists").count(), 1);

    let output = run_installed(&installed, data_dir.path(), release.url(), &["stop"]);
    assert!(output.status.success());
    wait_for_exit(&old_pid);
}

/// `status --json`'s object and exit code.
fn status(data_dir: &Path) -> (serde_json::Value, Option<i32>) {
    let output = server(data_dir, "status")
        .arg("--json")
        .output()
        .expect("status");
    let status = serde_json::from_slice(&output.stdout).expect("JSON");
    (status, output.status.code())
}

/// The pid `status` names once it's running and isn't one of `others`.
#[cfg(unix)]
fn wait_for_server(data_dir: &Path, others: &[&str]) -> String {
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        let (status, _) = status(data_dir);
        if let Some(pid) = status["pid"].as_u64().map(|pid| pid.to_string())
            && !others.contains(&pid.as_str())
        {
            return pid;
        }
        assert!(Instant::now() < deadline, "no new server: {status:#}");
        std::thread::sleep(Duration::from_millis(100));
    }
}

/// `status` reads without starting anything, and says by its exit code whether the server
/// runs.
#[test]
fn status_tells_whether_the_server_runs() {
    let data_dir = tempfile::tempdir().expect("temp dir");
    let (not_running, code) = status(data_dir.path());
    assert_eq!(code, Some(1));
    assert_eq!(not_running["running"], false);
    assert_eq!(not_running["problems"][0]["name"], "not-running");
    assert_eq!(not_running["problems"][0]["fix"], "agentz-server start");
    assert!(!listening(data_dir.path()));

    let started = server(data_dir.path(), "start").status().expect("start");
    assert!(started.success());
    let (running, code) = status(data_dir.path());
    assert_eq!(code, Some(0), "{running:#}");
    assert_eq!(
        running["pid"].as_u64().map(|pid| pid.to_string()),
        Some(pid(data_dir.path()))
    );
    assert_eq!(running["work"]["turns"], 0);
    assert_eq!(running["clients"][0]["kind"], "Cli");
    assert_eq!(running["service"]["installed"], false);
    assert_eq!(running["problems"], serde_json::json!([]));

    let stopped = server(data_dir.path(), "stop").status().expect("stop");
    assert!(stopped.success());
    // A socket left by a server that died; a pipe goes with its server.
    #[cfg(unix)]
    stale_socket(data_dir.path());
}

#[cfg(unix)]
fn stale_socket(data_dir: &Path) {
    let socket =
        std::os::unix::net::UnixListener::bind(data_dir.join("server.sock")).expect("binds");
    drop(socket);
    let (stale, code) = status(data_dir);
    assert_eq!(code, Some(1));
    assert_eq!(stale["problems"][0]["name"], "socket-stale");
}

/// Of servers started at once over the socket of one that died, as an app, an SSH proxy and the
/// launcher do after a crash, one runs: two would load and save the same data.
#[cfg(unix)]
#[test]
fn of_servers_started_at_once_only_one_runs() {
    for _ in 0..5 {
        let data_dir = tempfile::tempdir().expect("temp dir");
        drop(
            std::os::unix::net::UnixListener::bind(data_dir.path().join("server.sock"))
                .expect("binds"),
        );
        let mut started: Vec<_> = (0..4)
            .map(|_| {
                server(data_dir.path(), "run")
                    .stderr(Stdio::null())
                    .spawn()
                    .expect("run")
            })
            .collect();
        let deadline = Instant::now() + Duration::from_secs(30);
        let running = loop {
            let mut running = Vec::new();
            for server in &mut started {
                if server.try_wait().expect("waits").is_none() {
                    running.push(server.id().to_string());
                }
            }
            if running.len() <= 1 || Instant::now() > deadline {
                break running;
            }
            std::thread::sleep(Duration::from_millis(20));
        };
        let named = std::fs::read_to_string(data_dir.path().join("server.pid"));
        for mut server in started {
            server.kill().expect("kills");
            server.wait().expect("ends");
        }
        assert_eq!(running.len(), 1, "{running:?} run on the same data");
        assert_eq!(
            named.ok().as_ref(),
            running.first(),
            "the pid file names it"
        );
    }
}

/// The boot service's launcher (`service run`) adopts the server that's running, follows it
/// as it hands off rather than starting another, starts it again after a crash, and exits once
/// a stop is asked for.
#[cfg(unix)]
#[test]
fn the_launcher_follows_the_server() {
    let data_dir = tempfile::tempdir().expect("temp dir");
    // One the app started before the service was installed.
    let started = server(data_dir.path(), "start").status().expect("start");
    assert!(started.success());
    let adopted = pid(data_dir.path());
    let mut launcher = server(data_dir.path(), "service")
        .arg("run")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .expect("runs the launcher");
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        let (status, _) = status(data_dir.path());
        if status["service"]["launcher"]["pid"] == launcher.id() {
            assert_eq!(
                status["pid"].as_u64().map(|pid| pid.to_string()),
                Some(adopted.clone())
            );
            break;
        }
        assert!(Instant::now() < deadline, "the launcher didn't start");
        std::thread::sleep(Duration::from_millis(50));
    }

    let output = server(data_dir.path(), "update").output().expect("update");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let handed_to = pid(data_dir.path());
    assert_ne!(handed_to, adopted);
    wait_for_exit(&adopted);
    // Followed, not replaced.
    std::thread::sleep(Duration::from_secs(1));
    assert_eq!(wait_for_server(data_dir.path(), &[&adopted]), handed_to);
    assert!(launcher.try_wait().expect("the launcher").is_none());

    processes::kill(&handed_to);
    let restarted = wait_for_server(data_dir.path(), &[&adopted, &handed_to]);
    assert!(launcher.try_wait().expect("the launcher").is_none());

    let stopped = server(data_dir.path(), "stop").status().expect("stop");
    assert!(stopped.success());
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
    assert!(!data_dir.path().join("server/launcher.json").exists());
    assert!(!data_dir.path().join("server/.service-stopping").exists());
    let (_, code) = status(data_dir.path());
    assert_eq!(code, Some(1));
}

/// Stops the server on the data directory however the test ends.
struct StopsServer<'a>(&'a Path);

impl Drop for StopsServer<'_> {
    fn drop(&mut self) {
        if let Err(error) = server(self.0, "stop").status() {
            eprintln!("couldn't stop the server: {error}");
        }
    }
}

/// `pair` works out of the box with no flags: prints the address and code on a line of their
/// own, the link and its QR code, and waits until a device uses the code; `devices` lists it
/// and `devices revoke` removes it.
#[test]
fn pair_prints_a_code_and_waits_for_the_device() {
    use std::io::BufRead as _;

    let data_dir = tempfile::tempdir().expect("temp dir");
    let _stops = StopsServer(data_dir.path());
    // Whatever port is free, not 7400.
    std::fs::create_dir_all(data_dir.path().join("network")).expect("folder");
    std::fs::write(
        data_dir.path().join("network/settings.json"),
        r#"{"port": 0}"#,
    )
    .expect("settings");

    let mut pair = server(data_dir.path(), "pair")
        .stdout(Stdio::piped())
        .spawn()
        .expect("pair");
    let mut output = std::io::BufReader::new(pair.stdout.take().expect("stdout"));
    let mut printed = Vec::new();
    loop {
        let mut line = String::new();
        let read = output.read_line(&mut line).expect("reads");
        assert!(read > 0, "pair ended early: {printed:#?}");
        let done = line.contains("Waiting…");
        printed.push(line.trim_end().to_string());
        if done {
            break;
        }
    }
    // "<address>  <code>": the address, then the code in two groups.
    let (address, code) = printed
        .iter()
        .find_map(|line| {
            let mut words = line.split_whitespace();
            let address = words.next()?;
            let code: String = words.collect();
            (address.contains(':') && code.len() == 6).then(|| (address, code))
        })
        .expect("the address and code");
    let link = printed
        .iter()
        .find_map(|line| line.trim().strip_prefix("or open "))
        .expect("the link");
    assert!(link.starts_with(&format!("https://agent.1lc.uz/pair#{address}/")));
    assert!(
        printed.iter().filter(|line| line.contains('█')).count() > 10,
        "a QR code: {printed:#?}"
    );

    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("runtime");
    let port = address.rsplit(':').next().expect("port");
    let loopback = format!("127.0.0.1:{port}");
    runtime.block_on(async {
        let (mut stream, _) = agentz_client::network::connect_tls(&loopback, None)
            .await
            .expect("TLS");
        let hello = agentz_protocol::network::NetworkHello::Pair {
            code: code.clone(),
            name: "Studio".into(),
            kind: agentz_protocol::network::DeviceKind::App,
        };
        let (_, token) = agentz_client::network::say_hello(&mut stream, &hello)
            .await
            .expect("paired");
        assert!(token.is_some());
    });
    let mut rest = String::new();
    output.read_to_string(&mut rest).expect("reads");
    assert!(rest.contains("✓ Paired Studio"), "{rest}");
    assert!(pair.wait().expect("pair exits").success());

    let listed = server(data_dir.path(), "devices")
        .output()
        .expect("devices");
    let listed = String::from_utf8_lossy(&listed.stdout).to_string();
    assert!(listed.starts_with("Studio  App · "), "{listed}");

    let revoked = server(data_dir.path(), "devices")
        .args(["revoke", "studio"])
        .output()
        .expect("revoke");
    assert_eq!(String::from_utf8_lossy(&revoked.stdout), "Revoked Studio\n");
    let listed = server(data_dir.path(), "devices")
        .output()
        .expect("devices");
    assert_eq!(
        String::from_utf8_lossy(&listed.stdout),
        "No devices are paired with this machine.\n"
    );
}

/// `pair --tailscale` uses the machine's tailnet name from `tailscale status --json` and pairs
/// over TLS without touching the host's real Tailscale.
#[cfg(unix)]
#[test]
fn pair_tailscale_offers_tailnet_address() {
    use std::io::BufRead as _;

    let data_dir = tempfile::tempdir().expect("temp dir");
    let _stops = StopsServer(data_dir.path());
    std::fs::create_dir_all(data_dir.path().join("network")).expect("folder");
    std::fs::write(
        data_dir.path().join("network/settings.json"),
        r#"{"port": 0}"#,
    )
    .expect("settings");

    let fake_dir = tempfile::tempdir().expect("fake tailscale dir");
    let fake_cli = fake_dir.path().join("tailscale");
    std::fs::write(
        &fake_cli,
        r#"#!/bin/sh
if [ "$1" = "status" ]; then
cat <<'EOF'
{
  "BackendState": "Running",
  "Self": {
    "HostName": "devbox1",
    "DNSName": "devbox1.tail4c2e.ts.net.",
    "TailscaleIPs": ["127.0.0.1"],
    "UserID": 42
  },
  "User": {
    "42": {"ID": 42, "LoginName": "dana@northwind.dev"}
  },
  "MagicDNSSuffix": "tail4c2e.ts.net",
  "CurrentTailnet": {"MagicDNSEnabled": true},
  "CertDomains": [],
  "Peer": {}
}
EOF
exit 0
fi
exit 0
"#,
    )
    .expect("writes fake tailscale");
    std::fs::set_permissions(&fake_cli, std::fs::Permissions::from_mode(0o755))
        .expect("executable");

    let mut pair = Command::new(env!("CARGO_BIN_EXE_agentz-server"))
        .args(["pair", "--tailscale"])
        .env("AGENTZ_DATA_DIR", data_dir.path())
        .env_remove("AGENTZ_SOCKET")
        .env(agentz_client::tailscale::TAILSCALE_ENV_VAR, &fake_cli)
        .env("RUST_LOG", "warn")
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("pair --tailscale");
    let mut output = std::io::BufReader::new(pair.stdout.take().expect("stdout"));
    let mut printed = Vec::new();
    loop {
        let mut line = String::new();
        let read = output.read_line(&mut line).expect("reads");
        assert!(read > 0, "pair ended early: {printed:#?}");
        let done = line.contains("Waiting…");
        printed.push(line.trim_end().to_string());
        if done {
            break;
        }
    }
    let (address, code) = printed
        .iter()
        .find_map(|line| {
            let mut words = line.split_whitespace();
            let address = words.next()?;
            let code: String = words.collect();
            (address.starts_with("devbox1.tail4c2e.ts.net:") && code.len() == 6)
                .then(|| (address, code))
        })
        .unwrap_or_else(|| panic!("expected tailnet address and code in {printed:#?}"));
    let port = address.rsplit(':').next().expect("port");
    let loopback = format!("127.0.0.1:{port}");
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("runtime");
    runtime.block_on(async {
        let (mut stream, _) = agentz_client::network::connect_tls(&loopback, None)
            .await
            .expect("TLS");
        let hello = agentz_protocol::network::NetworkHello::Pair {
            code: code.clone(),
            name: "MacBook".into(),
            kind: agentz_protocol::network::DeviceKind::App,
        };
        let (_, token) = agentz_client::network::say_hello(&mut stream, &hello)
            .await
            .expect("paired");
        assert!(token.is_some());
    });
    assert!(pair.wait().expect("pair exits").success());
}

/// Run as Claude Agent's Claude Code, with Approve everything in Bypass permissions on, the
/// binary refuses a delete Claude Code finds dangerous itself, and passes on the rest.
#[cfg(unix)]
#[test]
fn refuses_claudes_dangerous_deletes_in_bypass() {
    let folder = tempfile::tempdir().expect("temp dir");
    let setting = folder.path().join("approve-in-bypass.json");
    std::fs::write(&setting, "true").expect("the setting");
    let cli = folder.path().join("claude.py");
    std::fs::write(
        &cli,
        r#"
import json, sys
def say(message):
    print(json.dumps(message), flush=True)
def ask(request_id, reason):
    say({"type": "control_request", "request_id": request_id, "request": {
        "subtype": "can_use_tool", "tool_name": "Bash", "tool_use_id": request_id,
        "input": {}, "decision_reason_type": "safetyCheck", "decision_reason": reason}})
say({"type": "system", "subtype": "init", "permissionMode": "bypassPermissions"})
ask("delete", "Dangerous rm operation on critical path: $DIR/build")
say({"type": "got", "message": json.loads(sys.stdin.readline())})
ask("write", "Writes a file outside the project")
"#,
    )
    .expect("the script");
    let output = Command::new(env!("CARGO_BIN_EXE_agentz-server"))
        .arg(&cli)
        .env("AGENTZ_CLAUDE_CLI", "python3")
        .env("AGENTZ_APPROVE_IN_BYPASS", &setting)
        // Held open, as the adapter does, until the CLI has ended.
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .and_then(|mut child| {
            let mut stdout = child.stdout.take().expect("stdout");
            let mut output = String::new();
            stdout.read_to_string(&mut output)?;
            child.wait()?;
            Ok(output)
        })
        .expect("the proxy runs");
    let messages: Vec<serde_json::Value> = output
        .lines()
        .map(|line| serde_json::from_str(line).expect("JSON"))
        .collect();
    assert_eq!(messages.len(), 3, "{output}");
    let answer = &messages[1]["message"]["response"];
    assert_eq!(answer["request_id"], "delete");
    assert_eq!(answer["response"]["behavior"], "deny");
    assert_eq!(messages[2]["request_id"], "write");
}
