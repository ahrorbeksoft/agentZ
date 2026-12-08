//! The `agentz-server` binaries the app starts and installs: its own, and other platforms'
//! from its release.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use agentz_client::ssh::RemotePlatform;
use anyhow::{Context as _, Result, anyhow};
use futures::{AsyncReadExt as _, StreamExt as _};
use http_client::{AsyncBody, HttpClient};
use registry::download::AssetKind;
use util::ResultExt as _;

use super::{RELEASE_TAG, RELEASES_URL, REMOTE_SERVERS_ENV_VAR, SERVER_BINARY_ENV_VAR};

/// `agentz-server` next to the app's executable, as `cargo build` and the app bundle place it.
pub(crate) fn server_binary() -> Result<PathBuf> {
    if let Some(path) = std::env::var_os(SERVER_BINARY_ENV_VAR) {
        return Ok(PathBuf::from(path));
    }
    let path = executable_directory()?.join("agentz-server");
    anyhow::ensure!(
        path.exists(),
        "{} is missing; build it with `cargo build`",
        path.display()
    );
    Ok(path)
}

fn executable_directory() -> Result<PathBuf> {
    let executable = std::env::current_exe().context("finding the app's executable")?;
    Ok(executable
        .parent()
        .context("finding the app's directory")?
        .to_path_buf())
}

/// The server to install on a machine of this platform: this computer's own when it matches,
/// or `agentz-server-<rust target>` from `AGENTZ_REMOTE_SERVERS`, next to the app, in the
/// bundle's resources, or where `tooling/build-remote-servers.sh` puts it. A published app
/// carries only its own and downloads the others from its release, as Zed downloads its remote
/// server.
pub(super) async fn remote_server_binary(
    http_client: Arc<dyn HttpClient>,
    platform: RemotePlatform,
) -> Result<PathBuf> {
    if Some(platform) == RemotePlatform::current() {
        return server_binary();
    }
    let executable_directory = executable_directory()?;
    let mut directories = Vec::new();
    if let Some(directory) = std::env::var_os(REMOTE_SERVERS_ENV_VAR) {
        directories.push(PathBuf::from(directory));
    }
    directories.push(executable_directory.clone());
    directories.push(executable_directory.join("../Resources"));
    directories.push(executable_directory.join("../remote-servers"));
    if let Some(path) = directories
        .iter()
        .map(|directory| agentz_client::ssh::bundled_server_binary(directory, platform))
        .find(|path| path.is_file())
    {
        return Ok(path);
    }
    match RELEASE_TAG {
        Some(tag) => {
            download_remote_server(
                http_client.as_ref(),
                &paths::remote_servers_dir(),
                RELEASES_URL,
                tag,
                platform,
            )
            .await
        }
        None => Err(anyhow!(
            "no agentz-server for {platform} was built with this app; build it with \
             `tooling/build-remote-servers.sh {}`",
            platform.rust_target()
        )),
    }
}

/// `agentz-server-<rust target>.gz` from the release, checked against its `SHA256SUMS` and
/// kept in `<tag>/` in `directory`. Older releases' servers are removed once it's there.
pub(super) async fn download_remote_server(
    http_client: &dyn HttpClient,
    directory: &Path,
    releases_url: &str,
    tag: &str,
    platform: RemotePlatform,
) -> Result<PathBuf> {
    let name = format!("agentz-server-{}", platform.rust_target());
    let release_directory = directory.join(tag);
    let path = release_directory.join(&name);
    if path.is_file() {
        return Ok(path);
    }
    let release = format!("{releases_url}/{tag}");
    let checksums = download_text(http_client, &format!("{release}/SHA256SUMS")).await?;
    let asset = format!("{name}.gz");
    let digest = release_checksum(&checksums, &asset)
        .with_context(|| format!("agentZ {tag} has no agentz-server for {platform}"))?;
    smol::fs::create_dir_all(&release_directory)
        .await
        .with_context(|| format!("creating {}", release_directory.display()))?;
    log::info!("downloading agentz-server for {platform} from agentZ {tag}");
    registry::download::download_server_binary(
        http_client,
        &format!("{release}/{asset}"),
        Some(digest),
        &path,
        AssetKind::Gz,
    )
    .await
    .with_context(|| format!("downloading agentz-server for {platform}"))?;
    remove_other_releases(directory, tag).await.log_err();
    Ok(path)
}

async fn download_text(http_client: &dyn HttpClient, url: &str) -> Result<String> {
    let mut response = http_client
        .get(url, AsyncBody::empty(), true)
        .await
        .with_context(|| format!("downloading {url}"))?;
    anyhow::ensure!(
        response.status().is_success(),
        "downloading {url}: {}",
        response.status()
    );
    let mut text = String::new();
    response
        .body_mut()
        .read_to_string(&mut text)
        .await
        .with_context(|| format!("reading {url}"))?;
    Ok(text)
}

/// The asset's SHA-256 in a `sha256sum` listing.
fn release_checksum<'a>(checksums: &'a str, asset: &str) -> Option<&'a str> {
    checksums.lines().find_map(|line| {
        let (digest, name) = line.split_once(char::is_whitespace)?;
        let name = name.trim_start();
        (name.strip_prefix('*').unwrap_or(name) == asset).then_some(digest)
    })
}

async fn remove_other_releases(directory: &Path, tag: &str) -> Result<()> {
    let mut entries = smol::fs::read_dir(directory)
        .await
        .with_context(|| format!("reading {}", directory.display()))?;
    while let Some(entry) = entries.next().await {
        let entry = entry?;
        if entry.file_name() != tag {
            let path = entry.path();
            smol::fs::remove_dir_all(&path)
                .await
                .with_context(|| format!("removing {}", path.display()))?;
        }
    }
    Ok(())
}
