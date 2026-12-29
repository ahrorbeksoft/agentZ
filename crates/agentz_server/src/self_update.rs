//! Putting a new server binary at the running server's path, ready for it to hand off to:
//! downloaded from a release (round topic 7 A in `design/updates/`, herdr's
//! `install_downloaded_update`), or sent by the client in parts when the server can't reach
//! the release. Either is checked before it's renamed into place, with the old binary set
//! aside ([`previous_binary`], as Windows needs), and the old binary stays when anything
//! fails. [`crate::bare_connection`] serves the requests. A release's update installs the
//! machine's app with it ([`machine_app`]).

use std::path::{Path, PathBuf};
use std::sync::Arc;

use agentz_client::ssh::RemotePlatform;
use agentz_protocol::bare::{BareResponse, UpdateFailure, UpdateStage, UpdateStep};
use anyhow::{Context as _, anyhow};
use base64::Engine as _;
use http_client::HttpClient;
use releases::{DownloadStep, FailedStep};
use sha2::{Digest as _, Sha256};
use tokio::io::AsyncWriteExt as _;

use crate::previous_binary;

mod machine_app;

use machine_app::AppPlan;
pub use machine_app::MachineApp;

/// The file beside the binary holding its SHA-256, which the SSH installer writes too: the
/// server reports it as its build, and an app that would upload the same binary sees it's
/// already there.
const BUILD_FILE: &str = "agentz-server.sha256";

/// What a server needs to update itself.
pub(crate) struct UpdateContext {
    pub http_client: Arc<dyn HttpClient>,
    /// Where releases are read ([`releases::releases_url`]).
    pub releases_url: String,
    /// The version this server runs.
    pub version: String,
    /// The binary it runs, which a hand-off starts. `None` can't be updated.
    pub executable: Option<PathBuf>,
    /// The machine's app, updated with the server.
    pub machine_app: MachineApp,
}

/// What came of [`install_release`].
#[derive(Debug, PartialEq)]
pub enum Installed {
    /// The release's server is at the path now.
    Version(String),
    /// The server already runs the release's version; nothing was downloaded.
    AlreadyCurrent(String),
}

pub(crate) fn failure(stage: UpdateStage, error: anyhow::Error) -> UpdateFailure {
    UpdateFailure {
        stage,
        message: format!("{error:#}"),
        stopping: false,
    }
}

impl UpdateContext {
    fn executable(&self) -> Result<&Path, UpdateFailure> {
        self.executable.as_deref().ok_or_else(|| {
            failure(
                UpdateStage::Install,
                anyhow!("this server doesn't know its binary"),
            )
        })
    }
}

pub(crate) async fn install_release_for(
    context: &UpdateContext,
    version: Option<&str>,
    on_step: &(dyn Fn(UpdateStep) + Send + Sync),
) -> Result<Installed, UpdateFailure> {
    install_release(
        context.http_client.as_ref(),
        &context.releases_url,
        &context.version,
        context.executable()?,
        &context.machine_app,
        version,
        on_step,
    )
    .await
}

/// Downloads this machine's server from the release of `version` (the newest with none),
/// checks it against the release's `SHA256SUMS` and renames it over `executable`, recording
/// its SHA-256 beside it. A release of `current_version` downloads nothing. The machine's
/// app, when one is installed and older, is installed from the release first; a server
/// inside it then comes with it, and nothing else is downloaded.
pub async fn install_release(
    http_client: &dyn HttpClient,
    releases_url: &str,
    current_version: &str,
    executable: &Path,
    machine_app: &MachineApp,
    version: Option<&str>,
    on_step: &(dyn Fn(UpdateStep) + Send + Sync),
) -> Result<Installed, UpdateFailure> {
    let platform = RemotePlatform::current().ok_or_else(|| {
        failure(
            UpdateStage::Download,
            anyhow!(
                "agentZ publishes no server for {} {}",
                std::env::consts::OS,
                std::env::consts::ARCH
            ),
        )
    })?;
    on_step(UpdateStep::Checking);
    let release = releases::read_release(http_client, releases_url, version)
        .await
        .map_err(|error| failure(UpdateStage::Download, error))?;
    if release.version() == current_version.trim_start_matches('v') {
        return Ok(Installed::AlreadyCurrent(release.version().to_string()));
    }
    let report = |step| {
        on_step(match step {
            DownloadStep::Downloading { received, total } => {
                UpdateStep::Downloading { received, total }
            }
            DownloadStep::Verifying => UpdateStep::Verifying,
            DownloadStep::Installing => UpdateStep::Installing,
        })
    };
    let app = machine_app::plan(machine_app, executable, release.version()).await;
    if let AppPlan::Install(path) = &app {
        // A failure fails the update: the server stays on the version its app speaks.
        machine_app::install(
            http_client,
            &release,
            path,
            &machine_app.updates_dir,
            &report,
        )
        .await
        .map_err(download_failure)?;
    }
    if app.carries(executable) {
        log::info!(
            "agentz-server {} is in place with its app, at {}",
            release.version(),
            executable.display()
        );
        return Ok(Installed::Version(release.version().to_string()));
    }
    log::info!(
        "installing agentz-server {} for {platform} at {}",
        release.version(),
        executable.display()
    );
    // Unpacked beside the binary first: it's renamed in with the running one set aside, as
    // Windows needs.
    let staged = staged_path(executable);
    let digest = releases::download_server(
        http_client,
        &release,
        platform.rust_target(),
        &staged,
        &report,
    )
    .await
    .map_err(download_failure)?;
    install_staged(&staged, executable).map_err(|error| failure(UpdateStage::Install, error))?;
    record_build(executable, &digest)
        .await
        .map_err(|error| failure(UpdateStage::Install, error))?;
    Ok(Installed::Version(release.version().to_string()))
}

/// Installs the release's app of this server's version when the machine's app is older:
/// a server handed off to a binary installed by other means (uploaded over SSH, by
/// `install.sh`, or an `update` with no download) would otherwise be left ahead of it. Run as
/// the server starts; a release's download ([`install_release`]) installs the app before
/// handing off, so then it finds it current. Failures are logged.
pub(crate) async fn bring_machine_app_along(context: &UpdateContext) {
    let Some(executable) = &context.executable else {
        return;
    };
    let AppPlan::Install(app) =
        machine_app::plan(&context.machine_app, executable, &context.version).await
    else {
        return;
    };
    let http_client = context.http_client.as_ref();
    let release =
        match releases::read_release(http_client, &context.releases_url, Some(&context.version))
            .await
        {
            Ok(release) => release,
            Err(error) => {
                log::warn!(
                    "not updating the app at {} to {}: {error:#}",
                    app.display(),
                    context.version
                );
                return;
            }
        };
    let installed = machine_app::install(
        http_client,
        &release,
        &app,
        &context.machine_app.updates_dir,
        &|_| {},
    )
    .await;
    match installed {
        Ok(()) => log::info!(
            "updated the app at {} to {}",
            app.display(),
            context.version
        ),
        Err(error) => log::warn!(
            "updating the app at {} to {} failed: {error}",
            app.display(),
            context.version
        ),
    }
}

fn download_failure(error: releases::DownloadError) -> UpdateFailure {
    let stage = match error.step {
        FailedStep::Download => UpdateStage::Download,
        FailedStep::Checksum => UpdateStage::Checksum,
        FailedStep::Install => UpdateStage::Install,
    };
    failure(stage, error.error)
}

/// Where a new binary waits beside `executable` until it's renamed in.
fn staged_path(executable: &Path) -> PathBuf {
    executable.with_file_name(".agentz-server.new")
}

/// Renames the staged binary over `executable`, the one there set aside
/// ([`previous_binary::install`]); a staged one that can't go in is deleted.
fn install_staged(staged: &Path, executable: &Path) -> anyhow::Result<()> {
    let installed = previous_binary::install(staged, executable);
    if installed.is_err() {
        std::fs::remove_file(staged).ok();
    }
    installed
}

/// Writes the binary's SHA-256 beside it, as the SSH installer does. Not inside an app
/// bundle: a file added there breaks the bundle's signature, and the app tells this Mac's
/// server is older by the binary's modification time instead.
async fn record_build(executable: &Path, digest: &str) -> anyhow::Result<()> {
    let in_bundle = executable
        .parent()
        .is_some_and(|directory| directory.ends_with("Contents/MacOS"));
    if in_bundle {
        return Ok(());
    }
    let path = executable.with_file_name(BUILD_FILE);
    tokio::fs::write(&path, format!("{digest}\n"))
        .await
        .with_context(|| format!("writing {}", path.display()))
}

/// A server binary the client is sending in parts, kept beside the binary it replaces.
pub(crate) struct Upload {
    file: tempfile::NamedTempFile,
    writer: tokio::fs::File,
    hasher: Sha256,
    received: u64,
    total: u64,
    sha256: String,
}

/// Takes one part of an upload. The first starts it; the last checks the whole and renames
/// it over the server's binary. A part out of order drops what was sent.
pub(crate) async fn upload_part(
    context: &UpdateContext,
    upload: &mut Option<Upload>,
    offset: u64,
    total: u64,
    sha256: String,
    data: &str,
) -> Result<BareResponse, UpdateFailure> {
    let executable = context.executable()?;
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(data)
        .context("decoding the part")
        .map_err(|error| failure(UpdateStage::Download, error))?;
    if offset == 0 {
        *upload = Some(
            start_upload(executable, total, sha256)
                .map_err(|error| failure(UpdateStage::Install, error))?,
        );
    }
    let Some(current) = upload
        .as_mut()
        .filter(|current| current.received == offset && current.total == total)
    else {
        *upload = None;
        return Err(failure(
            UpdateStage::Download,
            anyhow!("the upload's part at {offset} isn't the next one; start again"),
        ));
    };
    if current.received + bytes.len() as u64 > total {
        *upload = None;
        return Err(failure(
            UpdateStage::Download,
            anyhow!("the upload is longer than {total} bytes"),
        ));
    }
    if let Err(error) = current.writer.write_all(&bytes).await {
        *upload = None;
        return Err(failure(
            UpdateStage::Install,
            anyhow::Error::from(error).context("saving the upload"),
        ));
    }
    current.hasher.update(&bytes);
    current.received += bytes.len() as u64;
    let received = current.received;
    if received < total {
        return Ok(BareResponse::Uploaded { received });
    }
    let Some(finished) = upload.take() else {
        return Ok(BareResponse::Uploaded { received });
    };
    finish_upload(finished, executable).await?;
    Ok(BareResponse::Uploaded { received })
}

fn start_upload(executable: &Path, total: u64, sha256: String) -> anyhow::Result<Upload> {
    let directory = executable
        .parent()
        .with_context(|| format!("{} has no folder", executable.display()))?;
    let file = tempfile::Builder::new()
        .prefix(".agentz-server-upload-")
        .tempfile_in(directory)
        .with_context(|| format!("creating a file in {}", directory.display()))?;
    let writer = tokio::fs::File::from_std(file.reopen().context("opening the upload")?);
    Ok(Upload {
        file,
        writer,
        hasher: Sha256::new(),
        received: 0,
        total,
        sha256,
    })
}

async fn finish_upload(mut upload: Upload, executable: &Path) -> Result<(), UpdateFailure> {
    upload
        .writer
        .flush()
        .await
        .context("saving the upload")
        .map_err(|error| failure(UpdateStage::Install, error))?;
    let digest = format!("{:x}", upload.hasher.finalize());
    if !digest.eq_ignore_ascii_case(&upload.sha256) {
        // Dropping the temporary file deletes it.
        return Err(failure(
            UpdateStage::Checksum,
            anyhow!(
                "the upload arrived damaged (expected {}, got {digest})",
                upload.sha256
            ),
        ));
    }
    let install = async {
        util::fs::make_file_executable(upload.file.path())
            .await
            .context("making it executable")?;
        let staged = staged_path(executable);
        upload
            .file
            .persist(&staged)
            .map_err(|error| anyhow::Error::from(error.error))
            .with_context(|| format!("installing {}", executable.display()))?;
        install_staged(&staged, executable)?;
        record_build(executable, &digest).await
    };
    install
        .await
        .map_err(|error| failure(UpdateStage::Install, error))
}
