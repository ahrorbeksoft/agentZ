//! What the boot service is on every system: systemd's and launchd's (`service.rs`) and Windows'
//! Run entry (`service_windows.rs`) share these.

use std::path::{Path, PathBuf};
use std::time::Duration;

use agentz_protocol::{
    ClientHello, ClientKind, PROTOCOL_VERSION, ServerWelcome, read_message, write_message,
};
use anyhow::{Context as _, Result};

pub(crate) const VERSION: &str = env!("CARGO_PKG_VERSION");
pub(crate) const DATA_DIR_ENV_VAR: &str = "AGENTZ_DATA_DIR";
/// A log over this size is cleared when the server next starts in the background, and cut to its
/// end while it runs (`Server::trim_log`).
pub const MAX_LOG_SIZE: u64 = 10 * 1024 * 1024;
/// How long the server gets to stop its agents and save before it's given up on.
pub const STOP_TIMEOUT: Duration = Duration::from_secs(80);

/// This binary, followed through `~/.local/bin`'s link, so the service names the file itself.
pub fn current_executable() -> Result<PathBuf> {
    let executable = std::env::current_exe().context("finding this executable")?;
    Ok(dunce::canonicalize(&executable).unwrap_or(executable))
}

/// A data directory as a name's suffix: lowercase letters, digits and dashes.
pub(crate) fn name_suffix(data_dir: &Path) -> String {
    let suffix = data_dir
        .to_string_lossy()
        .chars()
        .map(|character| {
            if character.is_ascii_alphanumeric() {
                character.to_ascii_lowercase()
            } else {
                '-'
            }
        })
        .collect::<String>();
    suffix.trim_matches('-').to_string()
}

/// Opens the server's log for appending, emptied first once it's grown too large.
pub fn open_log(path: &Path) -> Result<std::fs::File> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .with_context(|| format!("creating {}", parent.display()))?;
    }
    // Always appended to, so Settings › Storage's Clear can empty it while the server writes.
    if std::fs::metadata(path).is_ok_and(|metadata| metadata.len() > MAX_LOG_SIZE) {
        std::fs::File::create(path).with_context(|| format!("emptying {}", path.display()))?;
    }
    std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
        .with_context(|| format!("opening {}", path.display()))
}

/// The version of the `agentz-server` at `path`: this one's, or what it prints for
/// `--version`.
pub async fn binary_version(path: &Path) -> Option<String> {
    let this = current_executable().ok();
    if this.as_deref() == Some(path) {
        return Some(VERSION.to_string());
    }
    let output = child_process::output(tokio::process::Command::new(path).arg("--version"))
        .await
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&output.stdout);
    text.split_whitespace().last().map(str::to_string)
}

/// The pid of the server answering on `socket`, even one that then refuses this protocol;
/// `None` when it says nothing in time, as a stuck one does.
pub async fn answering_pid(socket: &Path) -> Option<u32> {
    let welcome = tokio::time::timeout(agentz_client::LOCAL_WELCOME_TIMEOUT, async {
        let stream = agentz_client::connect_local_stream(socket).await.ok()?;
        let (mut reader, mut writer) = tokio::io::split(stream);
        let hello = ClientHello {
            protocol_version: PROTOCOL_VERSION,
            client_version: VERSION.to_string(),
            client_kind: ClientKind::Cli,
            bare: false,
            machine: None,
            compress: false,
            over_ssh: false,
        };
        write_message(&mut writer, &hello).await.ok()?;
        read_message::<ServerWelcome>(&mut reader).await.ok()?
    })
    .await
    .ok()??;
    Some(welcome.pid)
}
