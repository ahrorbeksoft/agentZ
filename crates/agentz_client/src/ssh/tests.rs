use anyhow::anyhow;

use super::*;

#[test]
fn parses_uname() {
    assert_eq!(
        RemotePlatform::from_uname("Linux\n", "x86_64\n").expect("parses"),
        RemotePlatform {
            os: RemoteOs::Linux,
            arch: RemoteArch::X86_64
        }
    );
    assert_eq!(
        RemotePlatform::from_uname("Darwin", "arm64")
            .expect("parses")
            .rust_target(),
        "aarch64-apple-darwin"
    );
    assert_eq!(
        RemotePlatform::from_uname("Windows", "x86_64")
            .expect("parses")
            .rust_target(),
        "x86_64-pc-windows-msvc"
    );
    assert!(RemotePlatform::from_uname("FreeBSD", "amd64").is_err());
    // Git Bash's `uname` on Windows: `windows_host` finds it before `from_uname` runs.
    assert!(RemotePlatform::from_uname("MINGW64_NT-10.0-20348", "x86_64").is_err());
}

#[test]
fn validates_targets() {
    for target in ["devbox1", "me@host", "ssh://me@host:2222"] {
        assert!(validate_target(target).is_ok(), "{target}");
    }
    for target in ["", "-oProxyCommand=x", "a b", "a\nb"] {
        assert!(validate_target(target).is_err(), "{target:?}");
    }
}

/// A machine reached through the shared connection gets an `ssh -O exit` for the app to run
/// as it quits, through the same control socket.
#[cfg(unix)]
#[test]
fn ends_the_shared_connections_it_used() {
    let ssh = Ssh::new("ends-its-master").expect("valid target");
    let _command = ssh.command("true");
    let commands: Vec<Vec<String>> = end_shared_connection_commands()
        .iter()
        .map(|command| {
            command
                .get_args()
                .map(|argument| argument.to_string_lossy().into_owned())
                .collect()
        })
        .collect();
    let control_path = shared_control_path().expect("has a control directory");
    assert!(
        commands.contains(&vec![
            "-o".to_string(),
            format!("ControlPath={}", control_path.display()),
            "-o".to_string(),
            "BatchMode=yes".to_string(),
            "-O".to_string(),
            "exit".to_string(),
            "ends-its-master".to_string(),
        ]),
        "{commands:?}"
    );
}

#[test]
fn quotes_for_the_shell() {
    assert_eq!(shell_quote("plain-word_1.2"), "plain-word_1.2");
    assert_eq!(shell_quote("it's"), "'it'\\''s'");
    assert_eq!(shell_quote(""), "''");
}

#[test]
fn drops_what_startup_files_print() {
    let output = format!("Welcome!\r\n\n{OUTPUT_READY_MARKER}\r\nLinux\nx86_64\n");
    assert_eq!(
        discard_preamble(output.as_bytes()).expect("finds the marker"),
        b"Linux\nx86_64\n"
    );
    assert!(discard_preamble(b"no marker\n").is_err());
}

#[test]
fn sorts_failures() {
    let classify = |message: &str| SshError::classify("ssh devbox1", &anyhow!("{message}"));
    let refused = classify("ssh: connect to host devbox1 port 22: Connection refused");
    assert!(!refused.needs_attention);
    assert!(refused.hint.is_none());
    let timeout = classify("ssh: connect to host devbox1 port 22: Operation timed out");
    assert!(!timeout.needs_attention);
    let authentication = classify("me@devbox1: Permission denied (publickey).");
    assert!(authentication.needs_attention);
    assert!(authentication.hint.expect("hint").contains("ssh-add"));
    let host_key = classify("Host key verification failed.");
    assert!(host_key.needs_attention);
    assert!(host_key.hint.expect("hint").contains("ssh devbox1"));
    assert!(classify("unsupported remote platform: FreeBSD amd64").needs_attention);
}

#[cfg(unix)]
const ANSWERS: &str = "exit 0";
#[cfg(unix)]
const BROKEN_MASTER: &str =
    "echo 'mux_client_request_session: read from master failed: Broken pipe' >&2; exit 255";
#[cfg(unix)]
const LOCKED: &str = "echo 'me@devbox: Permission denied (publickey).' >&2; exit 255";

/// Runs [`Ssh::prepare_shared_connection`] with a stand-in for `ssh` that records what it's
/// asked, a master that answers its check with `master`, and a connection of its own with
/// `fresh`.
#[cfg(unix)]
async fn prepare_with(
    scratch: &Path,
    name: &str,
    master: &str,
    fresh: &str,
    has_master: bool,
) -> (Result<bool>, Vec<String>) {
    let socket = control_directory()
        .expect("control directory")
        .join(format!("test-{}-{name}", std::process::id()));
    let listener = has_master
        .then(|| std::os::unix::net::UnixListener::bind(&socket).expect("binds the socket"));
    let log = scratch.join(format!("{name}.log"));
    let program = scratch.join(format!("ssh-{name}"));
    let script = format!(
        r#"#!/bin/sh
printf '%s\n' "$*" >> '{log}'
case " $* " in
  *" -G "*) echo 'controlpath {socket}' ;;
  *" -O "*) ;;
  *ControlPath=none*) {fresh} ;;
  *ProxyCommand=false*) {master} ;;
esac
"#,
        log = log.display(),
        socket = socket.display(),
    );
    crate::test_programs::write_program(&program, &script);
    let ssh = Ssh::with_program(program, "devbox").expect("valid target");
    let prepared = ssh.prepare_shared_connection().await;
    drop(listener);
    if has_master {
        std::fs::remove_file(&socket).expect("removes the socket");
    }
    let calls = std::fs::read_to_string(&log)
        .expect("ssh ran")
        .lines()
        .map(str::to_string)
        .collect();
    (prepared, calls)
}

#[cfg(unix)]
fn control_path_of(call: &str) -> PathBuf {
    call.split_whitespace()
        .find_map(|argument| argument.strip_prefix("ControlPath="))
        .map(PathBuf::from)
        .expect("names a control path")
}

/// herdr's recovery of a stuck shared connection: a master that answers is kept, one that
/// doesn't is stopped (never exited) once a connection of its own works, and a machine
/// that can't be reached at all is reported as such.
#[cfg(unix)]
#[tokio::test]
async fn retires_a_shared_connection_that_stopped_answering() {
    let scratch = tempfile::tempdir().expect("temp dir");
    let pins = control_directory()
        .expect("control directory")
        .join(format!("r-{}-", std::process::id()));
    let pins = pins.to_string_lossy();
    let is_pinned = |path: &Path| path.to_string_lossy().starts_with(&*pins);

    let (prepared, calls) = prepare_with(scratch.path(), "healthy", ANSWERS, LOCKED, true).await;
    assert!(!prepared.expect("checks"));
    assert_eq!(calls.len(), 2, "{calls:?}");
    assert!(calls[0].contains(" -G devbox"), "{calls:?}");
    assert!(calls[1].contains("ProxyCommand=false"), "{calls:?}");
    assert!(calls[1].ends_with("-T devbox exit"), "{calls:?}");
    assert!(is_pinned(&control_path_of(&calls[1])), "{calls:?}");

    let (prepared, calls) =
        prepare_with(scratch.path(), "stale", BROKEN_MASTER, ANSWERS, true).await;
    assert!(prepared.expect("recovers"));
    assert_eq!(calls.len(), 4, "{calls:?}");
    assert_eq!(control_path_of(&calls[2]), Path::new("none"));
    assert!(calls[3].ends_with("-O stop devbox"), "{calls:?}");
    let alias = control_path_of(&calls[3]);
    assert!(is_pinned(&alias), "{calls:?}");
    assert!(!alias.exists());
    assert!(!alias.parent().expect("pin directory").exists());
    assert!(!calls.iter().any(|call| call.contains("-O exit")));

    let (prepared, calls) =
        prepare_with(scratch.path(), "locked", BROKEN_MASTER, LOCKED, true).await;
    let error = prepared.expect_err("can't connect");
    assert!(
        format!("{error:#}").contains("Permission denied"),
        "{error:#}"
    );
    assert!(!calls.iter().any(|call| call.contains(" -O ")), "{calls:?}");

    let (prepared, calls) =
        prepare_with(scratch.path(), "no-master", BROKEN_MASTER, LOCKED, false).await;
    assert!(prepared.expect("checks"));
    assert_eq!(calls.len(), 1, "{calls:?}");
}

/// After sleep or another network, the old connection's master takes a session and never
/// answers it: reconnecting waited out its 15 seconds before trying anything else. A machine
/// that takes no new login still waits for it.
#[cfg(unix)]
#[tokio::test]
async fn a_silent_master_isnt_waited_out() {
    let scratch = tempfile::tempdir().expect("temp dir");
    let started = std::time::Instant::now();
    let (prepared, calls) =
        prepare_with(scratch.path(), "silent", "exec sleep 14", ANSWERS, true).await;
    assert!(prepared.expect("recovers"));
    assert!(started.elapsed() < Duration::from_secs(8));
    assert!(calls[3].ends_with("-O stop devbox"), "{calls:?}");

    let (prepared, calls) =
        prepare_with(scratch.path(), "slow", "exec sleep 5", LOCKED, true).await;
    assert!(!prepared.expect("the master answers"));
    assert!(!calls.iter().any(|call| call.contains(" -O ")), "{calls:?}");
}

/// A stand-in for `ssh` running `script`, which leaves a process holding its output open,
/// as one started at the same moment elsewhere in the app can.
#[cfg(unix)]
fn ssh_leaving_its_output_open(scratch: &Path, script: &str) -> Ssh {
    let program = scratch.join("ssh");
    crate::test_programs::write_program(&program, &format!("#!/bin/sh\nsleep 5 &\n{script}\n"));
    Ssh::with_program(program, "devbox").expect("valid target")
}

/// The proxy's stream ends with ssh, though a process holds its output open.
#[cfg(unix)]
#[tokio::test]
async fn the_proxy_ends_with_ssh() {
    use tokio::io::AsyncReadExt as _;

    let scratch = tempfile::tempdir().expect("temp dir");
    let ssh = ssh_leaving_its_output_open(
        scratch.path(),
        &format!("echo {OUTPUT_READY_MARKER}\necho more"),
    );
    let started = std::time::Instant::now();
    let mut stream = ssh.proxy().await.expect("starts the proxy");
    let mut rest = Vec::new();
    stream.read_to_end(&mut rest).await.expect("reads");
    assert_eq!(rest, b"more\n");
    assert!(
        started.elapsed() < Duration::from_secs(3),
        "{:?}",
        started.elapsed()
    );
}

/// ssh failing to start the proxy says why at once, though a process holds its output open.
#[cfg(unix)]
#[tokio::test]
async fn a_proxy_that_fails_to_start_says_why_at_once() {
    let scratch = tempfile::tempdir().expect("temp dir");
    let ssh = ssh_leaving_its_output_open(
        scratch.path(),
        "echo 'me@devbox: Permission denied (publickey).' >&2\nexit 255",
    );
    let started = std::time::Instant::now();
    let Err(error) = ssh.proxy().await else {
        panic!("the proxy started");
    };
    assert!(
        format!("{error:#}").contains("Permission denied"),
        "{error:#}"
    );
    assert!(
        started.elapsed() < Duration::from_secs(3),
        "{:?}",
        started.elapsed()
    );
}

/// A machine reached over the network or the relay has no shared connection left for a
/// login's port: one is started for it, as `-O forward` never starts one itself. One that
/// has stopped answering is replaced, not trusted with the port, and a machine that can't
/// be logged in to says why.
#[cfg(unix)]
#[tokio::test]
async fn forwarding_a_port_starts_the_shared_connection_it_needs() {
    let scratch = tempfile::tempdir().expect("temp dir");
    let forward = LocalForward {
        host: "localhost".into(),
        port: 1455,
    };
    // `-O forward` works once a command has started a master, which leaves its mark.
    let forward_with = async |name: &str, master: &str, login: &str, has_master: bool| {
        let socket = control_directory()
            .expect("control directory")
            .join(format!("test-{}-forward-{name}", std::process::id()));
        let listener = has_master
            .then(|| std::os::unix::net::UnixListener::bind(&socket).expect("binds the socket"));
        let log = scratch.path().join(format!("{name}.log"));
        let started = scratch.path().join(format!("{name}.started"));
        let program = scratch.path().join(format!("ssh-{name}"));
        let script = format!(
            r#"#!/bin/sh
case " $* " in
  *" -G "*) echo 'controlpath {socket}' ;;
  *ProxyCommand=false*) {master} ;;
  *ControlPath=none*) {login} ;;
  *" -O stop "*) echo stop >> '{log}' ;;
  *" -O forward "*)
    echo forward >> '{log}'
    [ -e '{started}' ] || {{ echo 'Control socket connect: No such file' >&2; exit 255; }} ;;
  *" exit "*) echo exit >> '{log}'; touch '{started}'; {login} ;;
esac
"#,
            log = log.display(),
            socket = socket.display(),
            started = started.display(),
        );
        crate::test_programs::write_program(&program, &script);
        let ssh = Ssh::with_program(program, "devbox").expect("valid target");
        let result = ssh.forward(&forward).await;
        drop(listener);
        if has_master {
            std::fs::remove_file(&socket).expect("removes the socket");
        }
        let calls = std::fs::read_to_string(&log).unwrap_or_default();
        (result, calls)
    };

    let (result, calls) = forward_with("none", ANSWERS, ANSWERS, false).await;
    result.expect("forwards");
    assert_eq!(calls, "exit\nforward\n");

    let (result, calls) = forward_with("stale", BROKEN_MASTER, ANSWERS, true).await;
    result.expect("forwards");
    assert_eq!(calls, "stop\nexit\nforward\n");

    // The master answered, but was gone by the time it was asked.
    let (result, calls) = forward_with("gone", ANSWERS, ANSWERS, true).await;
    result.expect("forwards");
    assert_eq!(calls, "forward\nexit\nforward\n");

    let (result, calls) = forward_with("locked", ANSWERS, LOCKED, false).await;
    let error = result.expect_err("can't log in");
    assert!(
        format!("{error:#}").contains("Permission denied"),
        "{error:#}"
    );
    assert_eq!(calls, "exit\n");
}
