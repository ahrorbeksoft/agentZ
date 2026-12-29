//! The `agentz-server` binaries the app starts and installs: its own, and other platforms'
//! from its release.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use agentz_client::ssh::RemotePlatform;
use anyhow::{Context as _, Result};
use futures::StreamExt as _;
use http_client::HttpClient;
use util::ResultExt as _;

use super::{RELEASE_TAG, REMOTE_SERVERS_ENV_VAR, SERVER_BINARY_ENV_VAR};

/// `agentz-server` next to the app's executable, as `cargo build` and the app bundle place it.
/// In the bundle that's a link to the helper's (`Contents/Helpers/agentz-server.app`), which
/// is the file named: the path the server reports, and where Update Server hands it over.
pub(crate) fn server_binary() -> Result<PathBuf> {
    if let Some(path) = std::env::var_os(SERVER_BINARY_ENV_VAR) {
        return Ok(PathBuf::from(path));
    }
    let file_name = if cfg!(windows) {
        "agentz-server.exe"
    } else {
        "agentz-server"
    };
    let path = executable_directory()?.join(file_name);
    anyhow::ensure!(
        path.exists(),
        "{} is missing; build it with `cargo build`",
        path.display()
    );
    #[cfg(target_os = "macos")]
    let path = dunce::canonicalize(&path).unwrap_or(path);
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
    let releases_url = releases::releases_url();
    let tag = match RELEASE_TAG {
        Some(tag) => tag.to_string(),
        None => {
            let release = releases::read_release(http_client.as_ref(), &releases_url, None)
                .await
                .with_context(|| {
                    format!(
                        "finding latest agentZ release on GitHub to download agentz-server for \
                         {platform} (or build locally with `tooling/build-remote-servers.sh {}`)",
                        platform.rust_target()
                    )
                })?;
            release.tag
        }
    };
    download_remote_server(
        http_client.as_ref(),
        &paths::remote_servers_dir(),
        &releases_url,
        &tag,
        platform,
    )
    .await
}

/// The server of release `version` for a machine of `platform`, downloaded from that release
/// as [`download_remote_server`] does: the app's copy for a server moving to its update.
pub(crate) async fn release_server_binary(
    http_client: Arc<dyn HttpClient>,
    version: &str,
    platform: RemotePlatform,
) -> Result<PathBuf> {
    download_remote_server(
        http_client.as_ref(),
        &paths::remote_servers_dir(),
        &releases::releases_url(),
        &releases::tag(version),
        platform,
    )
    .await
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
    let release_directory = directory.join(tag);
    let path = release_directory.join(format!("agentz-server-{}", platform.rust_target()));
    if path.is_file() {
        return Ok(path);
    }
    // One at a time: after an update every machine connects, and wants the same one.
    static DOWNLOADING: futures::lock::Mutex<()> = futures::lock::Mutex::new(());
    let _downloading = DOWNLOADING.lock().await;
    if path.is_file() {
        return Ok(path);
    }
    log::info!("downloading agentz-server for {platform} from agentZ {tag}");
    let download = async {
        let release = releases::read_release(http_client, releases_url, Some(tag)).await?;
        releases::download_server(
            http_client,
            &release,
            platform.rust_target(),
            &path,
            &|_| {},
        )
        .await?;
        anyhow::Ok(())
    };
    download
        .await
        .with_context(|| format!("downloading agentz-server for {platform}"))?;
    remove_other_releases(directory, tag).await.log_err();
    Ok(path)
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
