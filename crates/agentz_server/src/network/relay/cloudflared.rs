//! `cloudflared` for Cloud Relay: the one named by `AGENTZ_CLOUDFLARED`, in the data
//! directory's `bin`, or on `PATH`, else downloaded from its GitHub releases. Tests never run
//! the real one.

use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::{Context as _, Result, bail};
use futures::AsyncReadExt as _;
use http_client::{AsyncBody, HttpClient as _, HttpRequestExt as _, Method, Request};
use tokio::process::Command;

use super::api::relay_http_client;

const CLOUDFLARED_ENV: &str = "AGENTZ_CLOUDFLARED";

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
    if let Some(found) = find_cloudflared(data_dir) {
        return Ok(found);
    }
    install_cloudflared(data_dir).await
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

    let client = relay_http_client();
    let request = Request::builder()
        .method(Method::GET)
        .uri(&url)
        .timeout(Duration::from_secs(120))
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
            .args(["-xzf"])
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
