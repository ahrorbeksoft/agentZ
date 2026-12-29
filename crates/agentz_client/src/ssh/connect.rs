//! Connecting to the machine's server: checking its platform, installing it when it differs,
//! and starting the proxy.

use std::path::{Path, PathBuf};
use std::sync::LazyLock;
use std::time::SystemTime;

use agentz_protocol::ClientKind;
use agentz_protocol::attachments::content_hash;
use anyhow::{Context as _, Result};
use collections::HashMap;
use parking_lot::Mutex;

use super::{RemotePlatform, Ssh, SshError};
use crate::bare::BareConnection;
use crate::{Connection, Events};

/// A session with a machine's server.
pub struct Connected {
    pub connection: Connection,
    pub events: Events,
    /// The server was already running from an older binary than the one installed now. It
    /// keeps running until someone stops it, since stopping it stops its agents.
    pub is_outdated: bool,
    /// The first requests' answers, in order.
    pub first_responses: Vec<crate::ResponseFuture>,
}

/// How much of the server ssh has taken while installing it on a machine.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UploadProgress {
    pub sent: u64,
    pub total: u64,
}

impl UploadProgress {
    pub fn percent(&self) -> u64 {
        (self.sent * 100).checked_div(self.total).unwrap_or(100)
    }
}

/// Connects to the server on the machine: checks its platform, uploads `server_binary`'s
/// choice when the installed server differs and isn't newer (reporting its progress), starts
/// the proxy and sends `first_requests` with the hello. `server_binary` may download the
/// server first. Frames stay plain: ssh runs with `-C` (for the server's upload too), a zlib
/// stream across every message already, which frames deflated here would only cost a second
/// pass over. Call it on the runtime.
pub async fn connect<ServerBinary>(
    ssh: &Ssh,
    version: &str,
    server_binary: impl FnOnce(RemotePlatform) -> ServerBinary,
    client_kind: ClientKind,
    on_upload_progress: impl Fn(UploadProgress) + Send + Sync,
    first_requests: Vec<agentz_protocol::Request>,
) -> Result<Connected, SshError>
where
    ServerBinary: Future<Output = Result<PathBuf>>,
{
    let connect = async {
        let hash = install_inner(ssh, version, server_binary, &on_upload_progress).await?;
        let stream = ssh.proxy().await?;
        let crate::Started {
            connection,
            events,
            first_responses,
            ..
        } = Connection::start(
            &tokio::runtime::Handle::current(),
            stream,
            crate::Handshake {
                compress: false,
                over_ssh: true,
                first_requests,
                ..crate::Handshake::new(
                    client_kind,
                    version.to_string(),
                    crate::REMOTE_WELCOME_TIMEOUT,
                )
            },
        )
        .await?;
        let is_outdated = connection.welcome().build.as_deref() != Some(hash.as_str());
        if is_outdated {
            log::info!(
                "{} runs another agentz-server (pid {})",
                ssh.target(),
                connection.welcome().pid
            );
        }
        anyhow::Ok(Connected {
            connection,
            events,
            is_outdated,
            first_responses,
        })
    };
    connect
        .await
        .map_err(|error| SshError::classify(ssh.terminal_command(), &error))
}

/// Installs `server_binary`'s choice on the machine when the installed server differs, as
/// [`connect`] does, without connecting: for a machine the app reaches over the network, whose
/// server is still installed over SSH. Returns the SHA-256 of `server_binary`'s choice, which a
/// server's welcome names when it runs that binary. Call it on the runtime.
pub async fn install<ServerBinary>(
    ssh: &Ssh,
    version: &str,
    server_binary: impl FnOnce(RemotePlatform) -> ServerBinary,
    on_upload_progress: impl Fn(UploadProgress) + Send + Sync,
) -> Result<String, SshError>
where
    ServerBinary: Future<Output = Result<PathBuf>>,
{
    install_inner(ssh, version, server_binary, &on_upload_progress)
        .await
        .map_err(|error| SshError::classify(ssh.terminal_command(), &error))
}

async fn install_inner<ServerBinary>(
    ssh: &Ssh,
    version: &str,
    server_binary: impl FnOnce(RemotePlatform) -> ServerBinary,
    on_upload_progress: &(dyn Fn(UploadProgress) + Send + Sync),
) -> Result<String>
where
    ServerBinary: Future<Output = Result<PathBuf>>,
{
    // A master left from before the Mac slept would hold every command until it timed out.
    ssh.prepare_shared_connection().await?;
    let (platform, installed) = ssh.probe().await?;
    let path = server_binary(platform).await?;
    let (hash, size) = hash_of(&path).await?;
    // The size too: an upload cut short by an older client was kept with the whole one's hash.
    if installed == Some((hash.clone(), size)) {
        return Ok(hash);
    }
    // Never put this app's older server over a newer one, which `agentz-server update --latest`
    // or another computer's app installed. One cut short, or none, doesn't say its version.
    if installed.is_some()
        && let Ok(printed) = ssh.run_server(&["--version"]).await
        && let Some(installed_version) = printed.split_whitespace().last()
        && is_newer(installed_version, version)
    {
        log::info!(
            "{} has agentz-server {installed_version}, newer than {version}",
            ssh.target()
        );
        return Ok(hash);
    }
    log::info!(
        "installing agentz-server {version} for {platform} on {}",
        ssh.target()
    );
    let (binary, hash) = tokio::task::spawn_blocking(move || {
        let binary = std::fs::read(&path).with_context(|| format!("reading {}", path.display()))?;
        let hash = content_hash(&binary);
        anyhow::Ok((binary, hash))
    })
    .await
    .context("reading the server")??;
    ssh.install(binary, &hash, on_upload_progress).await?;
    Ok(hash)
}

fn is_newer(candidate: &str, current: &str) -> bool {
    match (
        semver::Version::parse(candidate),
        semver::Version::parse(current),
    ) {
        (Ok(candidate), Ok(current)) => candidate > current,
        _ => false,
    }
}

/// The SHA-256 and size of the server at `path`. Every connection asks, and hashing tens of MB
/// takes a while, so the hash is kept for as long as the file is the same.
async fn hash_of(path: &Path) -> Result<(String, u64)> {
    static HASHES: LazyLock<Mutex<HashMap<(PathBuf, u64, SystemTime), String>>> =
        LazyLock::new(Default::default);

    let path = path.to_path_buf();
    tokio::task::spawn_blocking(move || {
        let reading = || format!("reading {}", path.display());
        let metadata = std::fs::metadata(&path).with_context(reading)?;
        let size = metadata.len();
        let key = (
            path.clone(),
            size,
            metadata.modified().with_context(reading)?,
        );
        let kept = HASHES.lock().get(&key).cloned();
        let hash = match kept {
            Some(hash) => hash,
            None => {
                let hash = content_hash(&std::fs::read(&path).with_context(reading)?);
                HASHES.lock().insert(key, hash.clone());
                hash
            }
        };
        Ok((hash, size))
    })
    .await
    .context("hashing the server")?
}

/// A connection to the machine's server for the bare protocol, which updates it whatever
/// protocol it speaks. Nothing is installed first: the server is updated to the binary
/// [`connect`] put at its path, or asked to download its own. Call it on the runtime.
pub async fn connect_bare(
    ssh: &Ssh,
    version: &str,
    client_kind: ClientKind,
) -> Result<BareConnection, SshError> {
    let connect = async {
        ssh.prepare_shared_connection().await?;
        // Which shell the proxy is started in.
        ssh.is_windows_host().await?;
        let stream = ssh.proxy().await?;
        BareConnection::new(
            stream,
            client_kind,
            version.to_string(),
            crate::REMOTE_WELCOME_TIMEOUT,
        )
        .await
    };
    connect
        .await
        .map_err(|error| SshError::classify(ssh.terminal_command(), &error))
}
