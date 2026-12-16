//! Reaching `agentz-server` on another machine over SSH, the way herdr reaches its remote
//! hosts: OpenSSH in batch mode with a shared control master, the server binary uploaded to
//! `~/.agentz/server/`, and `agentz-server proxy` carrying the connection over the session's
//! stdin and stdout. A Windows machine gets the same in PowerShell (`windows_host`,
//! `design/windows` decision 15 A), and the Windows app has no shared master (decision 16 A).
//!
//! Nothing secret is stored. Authentication stays with OpenSSH: keys, the agent and
//! `~/.ssh/config`.

use std::path::{Path, PathBuf};
use std::time::Duration;

#[cfg(unix)]
use anyhow::Context as _;
use anyhow::{Result, bail};
use sha2::{Digest as _, Sha256};

mod connect;
mod forwards;
mod session;
mod stream;
#[cfg(test)]
mod tests;
mod windows_host;

pub use connect::{Connected, UploadProgress, connect, connect_bare, connect_with, install};
pub use forwards::{HeldForward, LocalForward};

/// Printed before a remote command's own output, so whatever the user's shell startup files
/// print can be told apart and dropped (herdr's `REMOTE_OUTPUT_READY_MARKER`).
const OUTPUT_READY_MARKER: &str = "agentz-remote-output-ready:1";
/// Runs this instead of `ssh`, for tests.
const SSH_PROGRAM_ENV_VAR: &str = "AGENTZ_SSH";
const COMMAND_TIMEOUT: Duration = Duration::from_secs(15);
/// For `ssh -G` and asking a master to stop, which answer at once when they work (herdr's
/// `SSH_CONTROL_TIMEOUT`).
#[cfg(unix)]
const CONTROL_TIMEOUT: Duration = Duration::from_secs(3);
/// herdr's options for background commands: never prompt, check host keys strictly, and give
/// up on a dead network.
const BATCH_OPTIONS: [&str; 7] = [
    "BatchMode=yes",
    "NumberOfPasswordPrompts=0",
    "StrictHostKeyChecking=yes",
    "ConnectTimeout=10",
    "ConnectionAttempts=1",
    "ServerAliveInterval=15",
    "ServerAliveCountMax=4",
];
/// How long uploading the server may go without ssh taking more of it. A slow link takes as
/// long as it takes; one that stopped moving is given up.
const UPLOAD_STALL_TIMEOUT: Duration = Duration::from_secs(60);
const UPLOAD_CHUNK_SIZE: usize = 64 * 1024;
/// Covers starting the server on the other end, which loads the login shell's environment.
const PROXY_READY_TIMEOUT: Duration = Duration::from_secs(30);
const STDERR_LIMIT: usize = 16 * 1024;
/// Where the server is installed, quoted for the remote shell with `$HOME` left to it. One
/// path for every version, as herdr installs: a server hands off to the binary at the path it
/// runs from, so a newer version installed beside it would never take over.
const INSTALL_DIRECTORY: &str = "\"$HOME\"/.agentz/server";
/// OpenSSH's limit on a unix socket path, which the control path must fit once `%C` expands.
#[cfg(unix)]
const MAX_CONTROL_PATH_LENGTH: usize = 103;
/// The length of `%C` once expanded, plus the `.` and 16 characters OpenSSH appends for the
/// socket it creates before renaming it into place.
#[cfg(unix)]
const CONTROL_PATH_EXPANSION: usize = 40 + 17;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum RemoteOs {
    Linux,
    Macos,
    /// Found by PowerShell when `uname` isn't there or names MSYS (`windows_host`).
    Windows,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum RemoteArch {
    X86_64,
    Aarch64,
}

/// What `uname -sm` says about the other machine.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct RemotePlatform {
    pub os: RemoteOs,
    pub arch: RemoteArch,
}

impl RemotePlatform {
    /// herdr's `RemotePlatform::from_uname`. `Windows`, which `uname` never prints, is how a
    /// server's welcome and `windows_host`'s probe name Windows here.
    pub fn from_uname(os: &str, arch: &str) -> Result<Self> {
        let parsed_os = match os.trim() {
            "Linux" => Some(RemoteOs::Linux),
            "Darwin" => Some(RemoteOs::Macos),
            "Windows" => Some(RemoteOs::Windows),
            _ => None,
        };
        let parsed_arch = match arch.trim() {
            "x86_64" | "amd64" => Some(RemoteArch::X86_64),
            "aarch64" | "arm64" => Some(RemoteArch::Aarch64),
            _ => None,
        };
        match (parsed_os, parsed_arch) {
            (Some(os), Some(arch)) => Ok(Self { os, arch }),
            _ => bail!("unsupported remote platform: {} {}", os.trim(), arch.trim()),
        }
    }

    /// The platform this binary was built for.
    pub fn current() -> Option<Self> {
        let os = match std::env::consts::OS {
            "linux" => RemoteOs::Linux,
            "macos" => RemoteOs::Macos,
            "windows" => RemoteOs::Windows,
            _ => return None,
        };
        let arch = match std::env::consts::ARCH {
            "x86_64" => RemoteArch::X86_64,
            "aarch64" => RemoteArch::Aarch64,
            _ => return None,
        };
        Some(Self { os, arch })
    }

    /// The Rust target that builds a server for it. Linux servers are static musl builds, so
    /// they run whatever the distribution.
    pub fn rust_target(&self) -> &'static str {
        match (self.os, self.arch) {
            (RemoteOs::Linux, RemoteArch::X86_64) => "x86_64-unknown-linux-musl",
            (RemoteOs::Linux, RemoteArch::Aarch64) => "aarch64-unknown-linux-musl",
            (RemoteOs::Macos, RemoteArch::X86_64) => "x86_64-apple-darwin",
            (RemoteOs::Macos, RemoteArch::Aarch64) => "aarch64-apple-darwin",
            (RemoteOs::Windows, RemoteArch::X86_64) => "x86_64-pc-windows-msvc",
            (RemoteOs::Windows, RemoteArch::Aarch64) => "aarch64-pc-windows-msvc",
        }
    }
}

impl std::fmt::Display for RemotePlatform {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let os = match self.os {
            RemoteOs::Linux => "Linux",
            RemoteOs::Macos => "macOS",
            RemoteOs::Windows => "Windows",
        };
        let arch = match self.arch {
            RemoteArch::X86_64 => "x86_64",
            RemoteArch::Aarch64 => "aarch64",
        };
        write!(formatter, "{os} {arch}")
    }
}

/// Why connecting failed, sorted the way herdr sorts a saved machine's failures: some fix
/// themselves and are retried, others need the user.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SshError {
    pub message: String,
    /// Retrying won't help until the user does something, such as accepting a host key.
    pub needs_attention: bool,
    /// What to do about it.
    pub hint: Option<String>,
    /// The server speaks another protocol: it can only be updated.
    pub protocol_mismatch: Option<crate::ProtocolMismatch>,
}

impl std::fmt::Display for SshError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.message)
    }
}

impl std::error::Error for SshError {}

impl SshError {
    /// herdr's `saved_ssh_failure_needs_attention` and its hints. `command` is what reaches the
    /// machine from a terminal, which the hints name.
    pub fn classify(command: &str, error: &anyhow::Error) -> Self {
        let protocol_mismatch = error.downcast_ref::<crate::ProtocolMismatch>().cloned();
        let message = format!("{error:#}");
        let lowercase = message.to_lowercase();
        let host_key = [
            "host key verification failed",
            "remote host identification has changed",
            "no matching host key",
        ]
        .iter()
        .any(|needle| lowercase.contains(needle));
        let authentication = !host_key
            && ((lowercase.contains("permission denied")
                && ["(publickey", "(keyboard-interactive", "(password"]
                    .iter()
                    .any(|needle| lowercase.contains(needle)))
                || (lowercase.contains("signing failed")
                    && (lowercase.contains("sign_and_send_pubkey")
                        || lowercase.contains("agent"))));
        let hint = if host_key {
            Some(format!(
                "agentZ checks host keys strictly. Run `{command}` in a terminal to check \
                 and accept the host key, then retry."
            ))
        } else if authentication {
            Some(format!(
                "Check that `{command}` works in a terminal. If your key has a passphrase, \
                 add it to ssh-agent with `ssh-add`."
            ))
        } else if lowercase.contains("unsupported remote platform")
            || lowercase.contains("no agentz-server for")
        {
            Some("agentZ runs on Macs, on Linux and on Windows, on x86_64 and aarch64.".to_string())
        } else {
            None
        };
        let needs_attention = host_key
            || authentication
            || hint.is_some()
            || [
                "permission denied",
                "protocol",
                "handshake",
                "refused the connection",
            ]
            .iter()
            .any(|needle| lowercase.contains(needle));
        Self {
            message,
            needs_attention,
            hint,
            protocol_mismatch,
        }
    }
}

/// Rejects what ssh would read as an option, or what can't be a host (herdr's
/// `validate_remote_target`). Aliases, `user@host` and `ssh://user@host:port` all pass.
pub fn validate_target(target: &str) -> Result<()> {
    if target.is_empty() {
        bail!("the SSH host is empty");
    }
    if target.starts_with('-') {
        bail!("an SSH host can't start with “-”");
    }
    if target
        .chars()
        .any(|character| character.is_whitespace() || character.is_control())
    {
        bail!("an SSH host can't contain spaces");
    }
    Ok(())
}

/// Quotes a word for a POSIX shell (herdr's `shell_quote`).
pub fn shell_quote(value: &str) -> String {
    let is_plain = !value.is_empty()
        && value
            .chars()
            .all(|character| character.is_ascii_alphanumeric() || "@%_+=:,./-".contains(character));
    if is_plain {
        value.to_string()
    } else {
        format!("'{}'", value.replace('\'', "'\\''"))
    }
}

/// `ssh` to one machine, with the options every command shares.
#[derive(Clone, Debug)]
pub struct Ssh {
    program: PathBuf,
    target: String,
    /// What reaches the machine from a terminal, for hints.
    terminal_command: String,
    control_path: Option<PathBuf>,
}

/// What a remote command printed, once it succeeded.
fn finished_output(output: std::process::Output) -> Result<Vec<u8>> {
    if !output.status.success() {
        bail!("{}", failure_message(&output.status, &output.stderr));
    }
    discard_preamble(&output.stdout)
}

/// The command ssh gives the user's login shell: `/bin/sh` running the script after the
/// marker, so the script is POSIX even when the login shell isn't (fish, xonsh).
fn remote_script(script: &str) -> String {
    let script = format!("printf '\\n%s\\n' '{OUTPUT_READY_MARKER}'\n{script}");
    format!("/bin/sh -c {}", shell_quote(&script))
}

/// Drops everything up to the marker line (herdr's `discard_remote_output_preamble`).
fn discard_preamble(output: &[u8]) -> Result<Vec<u8>> {
    let mut rest = output;
    loop {
        let (line, after) = match rest.iter().position(|byte| *byte == b'\n') {
            Some(end) => (&rest[..end], &rest[end + 1..]),
            None => (rest, &[][..]),
        };
        if trim_carriage_return(line) == OUTPUT_READY_MARKER.as_bytes() {
            return Ok(after.to_vec());
        }
        if after.is_empty() {
            bail!("the remote command exited before it started");
        }
        rest = after;
    }
}

fn trim_carriage_return(line: &[u8]) -> &[u8] {
    line.strip_suffix(b"\r").unwrap_or(line)
}

fn failure_message(status: &std::process::ExitStatus, stderr: &[u8]) -> String {
    let stderr = String::from_utf8_lossy(&stderr[..stderr.len().min(STDERR_LIMIT)]);
    let stderr = stderr.trim();
    if stderr.is_empty() {
        format!("ssh exited with {status}")
    } else {
        stderr.to_string()
    }
}

fn sha256_hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

/// OpenSSH's `ssh`. On Windows, Windows' own `ssh.exe` (decision 16 A), which reads
/// `~\.ssh\config` and uses Windows' ssh-agent service, rather than whichever `ssh` is first
/// on `PATH` (Git's, whose agent is another).
pub fn ssh_program() -> PathBuf {
    if let Some(program) = std::env::var_os(SSH_PROGRAM_ENV_VAR) {
        return PathBuf::from(program);
    }
    #[cfg(windows)]
    if let Some(system_root) = std::env::var_os("SystemRoot") {
        let windows_ssh = PathBuf::from(system_root).join(r"System32\OpenSSH\ssh.exe");
        if windows_ssh.is_file() {
            return windows_ssh;
        }
    }
    PathBuf::from("ssh")
}

/// The machines this process reached through a shared connection, whose masters
/// [`end_shared_connection_commands`] ends as the app quits.
#[cfg(unix)]
static SHARED_TARGETS: std::sync::Mutex<std::collections::BTreeSet<String>> =
    std::sync::Mutex::new(std::collections::BTreeSet::new());

/// Notes that this process reached `target` through its shared connection.
#[cfg(unix)]
fn note_shared_target(target: &str) {
    if let Ok(mut targets) = SHARED_TARGETS.lock() {
        targets.insert(target.to_string());
    }
}

/// `ssh -O exit` for each machine this process reached through a shared connection, which ends
/// its master. A master stays up ten minutes past its last session (`ControlPersist`), and
/// macOS counts it as the app's, so after quitting, the Dock kept agentZ "Running in
/// Background" for as long as one ran. The app runs them as it quits. Nothing on Windows,
/// whose OpenSSH has no ControlMaster.
pub fn end_shared_connection_commands() -> Vec<std::process::Command> {
    #[cfg(unix)]
    {
        let Some(control_path) = shared_control_path() else {
            return Vec::new();
        };
        let targets = SHARED_TARGETS
            .lock()
            .map(|targets| targets.clone())
            .unwrap_or_default();
        targets
            .into_iter()
            .map(|target| {
                let mut command = std::process::Command::new(ssh_program());
                command
                    .arg("-o")
                    .arg(format!("ControlPath={}", control_path.display()))
                    .args(["-o", "BatchMode=yes", "-O", "exit"])
                    .arg(target);
                command
            })
            .collect()
    }
    #[cfg(not(unix))]
    {
        Vec::new()
    }
}

/// `/tmp/agentz-ssh-<uid>`, private to this user, for the control sockets. It's `/tmp` rather
/// than the temp directory because macOS's is too long for a socket path (herdr's
/// `shared_ssh_control_path`). The control socket, `%C` being the hash of the host, port and user ssh ends up with, so
/// machines behind one gateway each get their own. Windows' OpenSSH has no ControlMaster.
#[cfg(unix)]
fn shared_control_path() -> Option<PathBuf> {
    match control_directory() {
        Ok(directory) => Some(directory.join("%C")),
        Err(error) => {
            log::warn!("connecting without a shared SSH connection: {error:#}");
            None
        }
    }
}

#[cfg(windows)]
fn shared_control_path() -> Option<PathBuf> {
    None
}

#[cfg(unix)]
fn control_directory() -> Result<PathBuf> {
    use std::os::unix::fs::{DirBuilderExt as _, MetadataExt as _, PermissionsExt as _};

    // SAFETY: geteuid has no preconditions and can't fail.
    let uid = unsafe { libc::geteuid() };
    let directory = PathBuf::from(format!("/tmp/agentz-ssh-{uid}"));
    if directory.as_os_str().len() + 1 + CONTROL_PATH_EXPANSION > MAX_CONTROL_PATH_LENGTH {
        bail!("{} is too long for a socket path", directory.display());
    }
    match std::fs::DirBuilder::new().mode(0o700).create(&directory) {
        Ok(()) => {}
        Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
        Err(error) => {
            return Err(error).with_context(|| format!("creating {}", directory.display()));
        }
    }
    let metadata = std::fs::symlink_metadata(&directory)
        .with_context(|| format!("reading {}", directory.display()))?;
    if !metadata.is_dir() || metadata.uid() != uid || metadata.permissions().mode() & 0o077 != 0 {
        bail!(
            "{} isn't a private directory of this user",
            directory.display()
        );
    }
    Ok(directory)
}

/// Where a server binary for another machine comes from: `agentz-server-<rust target>` in
/// `directory` (next to the app, or in a bundle's resources), with `.exe` for Windows.
pub fn bundled_server_binary(directory: &Path, platform: RemotePlatform) -> PathBuf {
    let extension = if platform.os == RemoteOs::Windows {
        ".exe"
    } else {
        ""
    };
    directory.join(format!(
        "agentz-server-{}{extension}",
        platform.rust_target()
    ))
}
