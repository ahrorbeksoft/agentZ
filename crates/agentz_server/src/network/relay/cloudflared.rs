//! `cloudflared` for Cloud Relay: the one named by `AGENTZ_CLOUDFLARED`, in the data
//! directory's `bin`, or on `PATH`, else downloaded from its GitHub releases. Tests never run
//! the real one.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use anyhow::{Context as _, Result, bail};
use futures::AsyncReadExt as _;
use http_client::{AsyncBody, HttpClient as _, Method, Request};
use tokio::process::Command;

use reqwest_client::ReqwestClient;

const CLOUDFLARED_ENV: &str = "AGENTZ_CLOUDFLARED";
/// How long a download may go without a byte. It has no limit in all: the file is some 40 MB,
/// which a slow line takes many minutes for.
const DOWNLOAD_STALL: Duration = Duration::from_secs(60);
/// The age at which the downloaded one is replaced: Cloudflare supports a version for a year.
const REPLACED_AFTER: Duration = Duration::from_secs(180 * 24 * 60 * 60);
/// How long replacing it may keep the tunnel waiting.
const REPLACE_TIMEOUT: Duration = Duration::from_secs(120);
/// Whether replacing it was tried since the server started: once is enough.
static REPLACE_TRIED: AtomicBool = AtomicBool::new(false);

pub(super) fn find_cloudflared(data_dir: &Path) -> Option<PathBuf> {
    if let Ok(explicit) = std::env::var(CLOUDFLARED_ENV) {
        let trimmed = explicit.trim();
        return (!trimmed.is_empty()).then(|| PathBuf::from(trimmed));
    }
    let managed = managed_cloudflared_path(data_dir);
    if managed.is_file() {
        return Some(managed);
    }
    if let Some(path_var) = std::env::var_os("PATH") {
        let bin_name = if cfg!(windows) {
            "cloudflared.exe"
        } else {
            "cloudflared"
        };
        for dir in std::env::split_paths(&path_var) {
            let candidate = dir.join(bin_name);
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    for common in [
        "/opt/homebrew/bin/cloudflared",
        "/usr/local/bin/cloudflared",
        "/usr/bin/cloudflared",
    ] {
        let path = PathBuf::from(common);
        if path.is_file() {
            return Some(path);
        }
    }
    None
}

fn managed_cloudflared_path(data_dir: &Path) -> PathBuf {
    let name = if cfg!(windows) {
        "cloudflared.exe"
    } else {
        "cloudflared"
    };
    data_dir.join("bin").join(name)
}

#[cfg_attr(test, allow(dead_code))]
pub(super) async fn find_or_install_cloudflared(data_dir: &Path) -> Result<PathBuf> {
    if let Ok(explicit) = std::env::var(CLOUDFLARED_ENV) {
        let trimmed = explicit.trim();
        if trimmed.is_empty() {
            bail!("disabled by {CLOUDFLARED_ENV}");
        }
        return Ok(PathBuf::from(trimmed));
    }
    let Some(found) = find_cloudflared(data_dir) else {
        return install_cloudflared(data_dir).await;
    };
    // Before it's started, as Windows replaces no running program.
    if found == managed_cloudflared_path(data_dir)
        && is_old(&found)
        && !REPLACE_TRIED.swap(true, Ordering::Relaxed)
    {
        match tokio::time::timeout(REPLACE_TIMEOUT, install_cloudflared(data_dir)).await {
            Ok(Ok(_)) => log::info!("replaced the cloudflared downloaded long ago"),
            Ok(Err(error)) => log::warn!("couldn't replace the old cloudflared: {error:#}"),
            Err(_) => log::warn!("replacing the old cloudflared took too long"),
        }
    }
    Ok(found)
}

fn is_old(path: &Path) -> bool {
    std::fs::metadata(path)
        .and_then(|metadata| metadata.modified())
        .ok()
        .and_then(|modified| modified.elapsed().ok())
        .is_some_and(|age| age >= REPLACED_AFTER)
}

/// Whether `cloudflared`, serving its metrics on `port` of 127.0.0.1, has a connection to
/// Cloudflare; `None` when it can't be asked.
pub(super) async fn is_connected(port: u16) -> Option<bool> {
    let ask = async {
        let mut stream =
            tokio::net::TcpStream::connect((std::net::Ipv4Addr::LOCALHOST, port)).await?;
        let request =
            format!("GET /ready HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\n\r\n");
        tokio::io::AsyncWriteExt::write_all(&mut stream, request.as_bytes()).await?;
        let mut line = String::new();
        tokio::io::AsyncBufReadExt::read_line(&mut tokio::io::BufReader::new(stream), &mut line)
            .await?;
        std::io::Result::Ok(line)
    };
    let line = tokio::time::timeout(Duration::from_secs(2), ask)
        .await
        .ok()?
        .ok()?;
    match line.split_whitespace().nth(1)? {
        "200" => Some(true),
        "503" => Some(false),
        _ => None,
    }
}

#[cfg_attr(test, allow(dead_code))]
async fn install_cloudflared(data_dir: &Path) -> Result<PathBuf> {
    let (asset, is_tgz) = match (std::env::consts::OS, std::env::consts::ARCH) {
        ("macos", "aarch64") => ("cloudflared-darwin-arm64.tgz", true),
        ("macos", "x86_64") => ("cloudflared-darwin-amd64.tgz", true),
        ("linux", "x86_64") => ("cloudflared-linux-amd64", false),
        ("linux", "aarch64") => ("cloudflared-linux-arm64", false),
        ("windows", "x86_64") => ("cloudflared-windows-amd64.exe", false),
        (os, arch) => {
            bail!("no automatic cloudflared download for {os}/{arch}; install it manually")
        }
    };
    let url = format!("https://github.com/cloudflare/cloudflared/releases/latest/download/{asset}");
    log::info!("downloading cloudflared from {url}");

    let client = ReqwestClient::proxy_user_agent_and_read_timeout(
        None,
        concat!("agentZ-server/", env!("CARGO_PKG_VERSION")),
        Some(DOWNLOAD_STALL),
    )?;
    let request = Request::builder()
        .method(Method::GET)
        .uri(&url)
        .body(AsyncBody::empty())
        .context("building cloudflared download request")?;
    let response = client
        .send(request)
        .await
        .with_context(|| format!("downloading {url}"))?;
    if !response.status().is_success() {
        bail!(
            "downloading cloudflared failed with HTTP {}",
            response.status().as_u16()
        );
    }
    let mut bytes = Vec::new();
    response
        .into_body()
        .read_to_end(&mut bytes)
        .await
        .context("reading cloudflared download")?;

    let target = managed_cloudflared_path(data_dir);
    let bin_dir = target.parent().context("cloudflared bin dir")?;
    tokio::fs::create_dir_all(bin_dir)
        .await
        .with_context(|| format!("creating {}", bin_dir.display()))?;

    let tmp_dir = tempfile::tempdir_in(bin_dir).context("creating cloudflared temp dir")?;
    let extracted = if is_tgz {
        let archive = tmp_dir.path().join(asset);
        tokio::fs::write(&archive, &bytes)
            .await
            .context("writing cloudflared archive")?;
        let status = Command::new("tar")
            // Dated now, not as in the archive: its age says when to replace it.
            .args(["-xmzf"])
            .arg(&archive)
            .arg("-C")
            .arg(tmp_dir.path())
            .status()
            .await
            .context("extracting cloudflared archive")?;
        if !status.success() {
            bail!("tar exited with {status} while extracting cloudflared");
        }
        tmp_dir.path().join("cloudflared")
    } else {
        let binary = tmp_dir.path().join("cloudflared");
        tokio::fs::write(&binary, &bytes)
            .await
            .context("writing cloudflared binary")?;
        binary
    };

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        tokio::fs::set_permissions(&extracted, std::fs::Permissions::from_mode(0o755))
            .await
            .context("marking cloudflared executable")?;
    }
    tokio::fs::rename(&extracted, &target)
        .await
        .with_context(|| format!("installing {}", target.display()))?;
    Ok(target)
}
