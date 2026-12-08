use agentz_protocol::cloud::{SshAddress, SshOptions};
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
    assert!(RemotePlatform::from_uname("FreeBSD", "amd64").is_err());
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

#[test]
fn a_providers_options_come_before_the_target() {
    let options = SshOptions {
        host_name: "ssh.proton.computer".into(),
        port: Some(22021),
        user: Some("ubuntu".into()),
        options: vec![("StrictHostKeyChecking".into(), "yes".into())],
    };
    let ssh = Ssh::with_program_and_options(
        "ssh".into(),
        "proton-devbox-3",
        &options,
        "proton ssh devbox-3",
    )
    .expect("valid options");
    let command = ssh.command("exit");
    let args: Vec<String> = command
        .as_std()
        .get_args()
        .map(|arg| arg.to_string_lossy().into_owned())
        .collect();
    let target = args
        .iter()
        .position(|arg| arg == "proton-devbox-3")
        .expect("has the target");
    assert_eq!(
        args[target - 8..target],
        [
            "-o",
            "HostName=ssh.proton.computer",
            "-o",
            "Port=22021",
            "-o",
            "User=ubuntu",
            "-o",
            "StrictHostKeyChecking=yes",
        ]
    );
    assert_eq!(args.last().map(String::as_str), Some("exit"));
    let host_key = SshError::classify(
        ssh.terminal_command(),
        &anyhow!("Host key verification failed."),
    );
    assert!(
        host_key
            .hint
            .expect("hint")
            .contains("`proton ssh devbox-3`")
    );
}

/// `ssh` splits an option's value at spaces, and agentZ's own key is in "Application
/// Support".
#[test]
fn an_option_with_spaces_is_quoted() {
    let options = SshOptions {
        host_name: "ssh.proton.computer".into(),
        options: vec![
            (
                "IdentityFile".into(),
                "/Users/me/Library/Application Support/agentZ/cloud/id_ed25519".into(),
            ),
            ("IdentityFile".into(), "~/.ssh/id_ed25519".into()),
            ("CertificateFile".into(), r#"/tmp/a "b\c"#.into()),
        ],
        ..Default::default()
    };
    let ssh = Ssh::with_program_and_options("ssh".into(), "x", &options, "x").expect("valid");
    assert_eq!(
        ssh.options,
        [
            "HostName=ssh.proton.computer",
            r#"IdentityFile="/Users/me/Library/Application Support/agentZ/cloud/id_ed25519""#,
            "IdentityFile=~/.ssh/id_ed25519",
            r#"CertificateFile="/tmp/a \"b\\c""#,
        ]
    );
}

#[test]
fn rejects_options_that_could_inject_more() {
    let options = SshOptions {
        host_name: "gateway".into(),
        options: vec![("ProxyCommand".into(), "sh\nevil".into())],
        ..Default::default()
    };
    assert!(Ssh::with_program_and_options("ssh".into(), "x", &options, "x").is_err());
    let options = SshOptions {
        host_name: "-oProxyCommand=evil".into(),
        ..Default::default()
    };
    assert!(Ssh::with_program_and_options("ssh".into(), "x", &options, "x").is_err());
}

const ANSWERS: &str = "exit 0";
const BROKEN_MASTER: &str =
    "echo 'mux_client_request_session: read from master failed: Broken pipe' >&2; exit 255";
const LOCKED: &str = "echo 'me@devbox: Permission denied (publickey).' >&2; exit 255";

/// Runs [`Ssh::prepare_shared_connection`] with a stand-in for `ssh` that records what it's
/// asked, a master that answers its check with `master`, and a connection of its own with
/// `fresh`.
async fn prepare_with(
    scratch: &Path,
    name: &str,
    master: &str,
    fresh: &str,
    has_master: bool,
) -> (Result<bool>, Vec<String>) {
    use std::os::unix::fs::PermissionsExt as _;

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
    std::fs::write(&program, script).expect("writes the fake ssh");
    std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).expect("chmod");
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

fn control_path_of(call: &str) -> PathBuf {
    call.split_whitespace()
        .find_map(|argument| argument.strip_prefix("ControlPath="))
        .map(PathBuf::from)
        .expect("names a control path")
}

/// `ssh -G`'s host name and port, as an SSH machine is linked to a provider's by them.
#[tokio::test]
async fn reads_the_address_ssh_dials() {
    use std::os::unix::fs::PermissionsExt as _;

    let scratch = tempfile::tempdir().expect("temp dir");
    let program = scratch.path().join("ssh");
    std::fs::write(
            &program,
            "#!/bin/sh\nprintf 'user root\\nhostname ssh.proton.computer\\nport 22021\\nhostkeyalias x\\n'\n",
        )
        .expect("writes the fake ssh");
    std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).expect("chmod");
    let ssh = Ssh::with_program(program, "proton").expect("valid target");
    assert_eq!(
        ssh.address().await.expect("reads the address"),
        SshAddress {
            host: "ssh.proton.computer".into(),
            port: 22021,
        }
    );
}

/// herdr's recovery of a stuck shared connection: a master that answers is kept, one that
/// doesn't is stopped (never exited) once a connection of its own works, and a machine
/// that can't be reached at all is reported as such.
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

/// A stand-in for `ssh` running `script`, which leaves a process holding its output open,
/// as one started at the same moment elsewhere in the app can.
fn ssh_leaving_its_output_open(scratch: &Path, script: &str) -> Ssh {
    use std::os::unix::fs::PermissionsExt as _;

    let program = scratch.join("ssh");
    std::fs::write(&program, format!("#!/bin/sh\nsleep 5 &\n{script}\n"))
        .expect("writes the fake ssh");
    std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).expect("chmod");
    Ssh::with_program(program, "devbox").expect("valid target")
}

/// The proxy's stream ends with ssh, though a process holds its output open.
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
