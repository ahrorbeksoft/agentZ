//! Installing a release's app in place of the installed one (`design/updates/` topics 1 A and
//! 4 A): the release's app for this machine downloaded into `updates/<version>/` in the data
//! directory and checked against `SHA256SUMS`, unpacked there as `site/install.sh` unpacks it
//! (the DMG for the Mac's chip, copied out with `ditto`; Linux's tar.xz), then put in place of
//! the installed app by two renames, so a crash leaves one whole app. On Windows the release's
//! setup is run silently over the installed app as `site/install.ps1` runs it, and it sets the
//! running `.exe`s aside (round topic 4 A in `design/windows/`). A running app goes on from its
//! renamed copy, which the next launch removes.
//!
//! The app installs its own update with it, and a server updating to a newer release installs
//! its machine's app with it, so the server is never left ahead of the app (Releases and
//! installing in `docs/architecture.md`). Run it on a Tokio runtime, for its commands.

use std::path::{Path, PathBuf};

use anyhow::{Context as _, Result};
use http_client::HttpClient;
use tokio::process::Command;

use crate::{DownloadError, DownloadStep, FailedStep, Release};

/// Names the version an update installed, in the updates folder, for the first launch of it
/// to say so (topic 6 C).
pub const UPDATED_TO_FILE: &str = "updated-to";

/// Where an update's disk image is open while the app is copied out of it, in its folder.
#[cfg(not(windows))]
const MOUNT_FOLDER: &str = "mount";

/// What the app is called where `install.sh` puts it, or on Windows the folder its setup
/// installs into.
#[cfg(target_os = "macos")]
pub const APP_NAME: &str = "agentZ.app";
#[cfg(all(unix, not(target_os = "macos")))]
pub const APP_NAME: &str = "agentz.app";
#[cfg(windows)]
pub const APP_NAME: &str = "agentZ";

/// Where Windows' setup (`crates/app/resources/windows/agentZ.iss`) sets the running app's
/// executable aside, for the next launch to remove.
#[cfg(windows)]
const PREVIOUS_EXECUTABLE: &str = ".agentz.exe.previous";

/// Where `install.sh` puts the app (`/Applications/agentZ.app`, `~/Applications/agentZ.app` or
/// `~/.local/agentz.app`), or Windows' setup does (`%LOCALAPPDATA%\Programs\agentZ`).
pub fn install_places() -> Vec<PathBuf> {
    let home = util::paths::home_dir();
    if cfg!(windows) {
        // Inno Setup's `{autopf}` for a per-user install.
        let local_app_data = std::env::var_os("LOCALAPPDATA")
            .map(PathBuf::from)
            .unwrap_or_else(|| home.join("AppData").join("Local"));
        vec![local_app_data.join("Programs").join(APP_NAME)]
    } else if cfg!(target_os = "macos") {
        vec![
            Path::new("/Applications").join(APP_NAME),
            home.join("Applications").join(APP_NAME),
        ]
    } else {
        vec![home.join(".local").join(APP_NAME)]
    }
}

/// The app an executable belongs to: the bundle on a Mac (`…/agentZ.app/Contents/MacOS/agentz`),
/// the folder on Linux (`…/agentz.app/bin/agentz`) and on Windows (`…\agentZ\agentz.exe`).
pub fn app_of_executable(executable: &Path) -> Option<PathBuf> {
    let directory = executable.parent()?;
    let app = if cfg!(windows) {
        directory
    } else if cfg!(target_os = "macos") {
        directory
            .ends_with("Contents/MacOS")
            .then(|| directory.parent()?.parent())??
    } else {
        directory.ends_with("bin").then(|| directory.parent())??
    };
    Some(app.to_path_buf())
}

/// The server an app carries, which this machine's server runs from when the app started
/// it: on a Mac the helper's, which `Contents/MacOS/agentz-server` links to
/// (`agentz_server`'s `helper_app`).
pub fn server_in(app: &Path) -> PathBuf {
    if cfg!(windows) {
        app.join("agentz-server.exe")
    } else if cfg!(target_os = "macos") {
        app.join("Contents/Helpers/agentz-server.app/Contents/MacOS/agentz-server")
    } else {
        app.join("bin/agentz-server")
    }
}

/// Whether this user can make files in `folder`, as replacing an app there needs.
pub fn is_writable(folder: &Path) -> bool {
    let probe = folder.join(format!(".agentz-write-check-{}", std::process::id()));
    let created = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&probe)
        .is_ok();
    if created && let Err(error) = std::fs::remove_file(&probe) {
        log::warn!("removing {}: {error}", probe.display());
    }
    created
}

/// The version of the app at `app`, as its server says it (`agentz-server --version`), which
/// every release's app carries.
pub async fn installed_version(app: &Path) -> Result<String> {
    let server = server_in(app);
    let output = child_process::output(Command::new(&server).arg("--version"))
        .await
        .with_context(|| format!("running {} --version", server.display()))?;
    anyhow::ensure!(
        output.status.success(),
        "{} --version failed ({})",
        server.display(),
        output.status
    );
    String::from_utf8_lossy(&output.stdout)
        .split_whitespace()
        .last()
        .map(|version| version.trim_start_matches('v').to_string())
        .with_context(|| format!("{} --version printed nothing", server.display()))
}

/// The release's app for this machine: the DMG for the Mac's chip rather than the running
/// build's, so an Intel build under Rosetta moves to the Apple one (as t3code warns).
pub async fn asset_name() -> Option<String> {
    let arch = if cfg!(target_os = "macos") && is_apple_silicon().await {
        "aarch64"
    } else {
        std::env::consts::ARCH
    };
    crate::app_asset_name(std::env::consts::OS, arch)
}

async fn is_apple_silicon() -> bool {
    let mut sysctl = Command::new("sysctl");
    sysctl.args(["-n", "hw.optional.arm64"]);
    match child_process::output(&mut sysctl).await {
        Ok(output) => String::from_utf8_lossy(&output.stdout).trim() == "1",
        Err(error) => {
            log::warn!("asking for the Mac's chip: {error}");
            std::env::consts::ARCH == "aarch64"
        }
    }
}

/// Downloads `release`'s app (`asset`) into `updates/<version>/` in `updates_dir`, checks it,
/// unpacks it and puts it in place of `app`, noting the version for the next launch. What's
/// downloaded is removed once it's in place.
pub async fn download_and_install(
    http_client: &dyn HttpClient,
    release: &Release,
    asset: &str,
    app: &Path,
    updates_dir: &Path,
    on_step: &(dyn Fn(DownloadStep) + Send + Sync),
) -> Result<(), DownloadError> {
    let install_error = |error| DownloadError {
        step: FailedStep::Install,
        error,
    };
    let folder = updates_dir.join(release.version());
    if folder.exists() {
        // An app that quit while its download was unpacked left the disk image open there, and
        // nothing deletes a read-only volume's files.
        #[cfg(target_os = "macos")]
        {
            let mount = folder.join(MOUNT_FOLDER);
            if mount.exists()
                && let Err(error) = close_disk_image(&mount, true).await
            {
                log::info!("closing the disk image left open: {error:#}");
            }
        }
        tokio::fs::remove_dir_all(&folder)
            .await
            .with_context(|| format!("removing {}", folder.display()))
            .map_err(install_error)?;
    }
    let download = folder.join(asset);
    crate::download_asset(http_client, release, asset, &download, on_step).await?;
    on_step(DownloadStep::Installing);
    let install = async {
        #[cfg(windows)]
        run_setup(&download, app, updates_dir).await?;
        #[cfg(not(windows))]
        {
            let unpacked = unpack(&download, &folder).await?;
            swap(app, &unpacked).await?;
        }
        tokio::fs::write(updates_dir.join(UPDATED_TO_FILE), release.version())
            .await
            .context("noting the update")?;
        anyhow::Ok(())
    };
    let result = install.await.map_err(install_error);
    if let Err(error) = tokio::fs::remove_dir_all(&folder).await {
        log::warn!("removing {}: {error}", folder.display());
    }
    result
}

/// Runs Windows' setup over `app` without showing anything, as `install.ps1` runs it. It sets
/// the running `agentz.exe` and `agentz-server.exe` aside before it writes the new ones, so
/// the app and its server go on running; its log stays in `updates_dir` for a failure.
#[cfg(windows)]
async fn run_setup(setup: &Path, app: &Path, updates_dir: &Path) -> Result<()> {
    let log = updates_dir.join("setup.log");
    let mut command = Command::new(setup);
    command.args([
        "/VERYSILENT",
        "/SUPPRESSMSGBOXES",
        "/NORESTART",
        "/CURRENTUSER",
    ]);
    // Inno Setup reads `/DIR="…"` with the quotes after the `=`, which Rust's quoting of a
    // whole argument wouldn't give.
    command.raw_arg(format!("/DIR=\"{}\"", app.display()));
    command.raw_arg(format!("/LOG=\"{}\"", log.display()));
    let output = child_process::output(&mut command)
        .await
        .with_context(|| format!("running {}", setup.display()))?;
    anyhow::ensure!(
        output.status.success(),
        "the setup failed ({}); see {}",
        output.status,
        log.display()
    );
    if let Err(error) = tokio::fs::remove_file(&log).await {
        log::warn!("removing {}: {error}", log.display());
    }
    Ok(())
}

/// Unpacks the download into `folder`, as `install.sh` does, returning the app in it.
#[cfg(not(windows))]
async fn unpack(download: &Path, folder: &Path) -> Result<PathBuf> {
    let unpacked = folder.join(APP_NAME);
    if download
        .extension()
        .is_some_and(|extension| extension == "dmg")
    {
        let mount = folder.join(MOUNT_FOLDER);
        run(Command::new("hdiutil")
            .args(["attach", "-quiet", "-nobrowse", "-noautoopen", "-readonly"])
            .arg("-mountpoint")
            .arg(&mount)
            .arg(download))
        .await
        .context("opening the disk image")?;
        let copied = run(Command::new("ditto")
            .arg(mount.join(APP_NAME))
            .arg(&unpacked))
        .await;
        if let Err(error) = close_disk_image(&mount, false).await {
            log::info!("closing the disk image, now by force: {error:#}");
            if let Err(error) = close_disk_image(&mount, true).await {
                log::warn!("closing the disk image: {error:#}");
            }
        }
        copied.with_context(|| format!("copying {APP_NAME} out of the disk image"))?;
    } else {
        run(Command::new("tar")
            .arg("-xJf")
            .arg(download)
            .arg("-C")
            .arg(folder))
        .await
        .context("unpacking the download")?;
    }
    anyhow::ensure!(unpacked.is_dir(), "the download has no {APP_NAME} in it");
    Ok(unpacked)
}

/// Closes the image open at `mount`. By force, even one something still looks at (Spotlight,
/// say), which must wait until the copy out of it has ended.
#[cfg(not(windows))]
async fn close_disk_image(mount: &Path, by_force: bool) -> Result<()> {
    let mut command = Command::new("hdiutil");
    command.args(["detach", "-quiet"]);
    if by_force {
        command.arg("-force");
    }
    run(command.arg(mount)).await
}

/// Runs `command`, failing with what it printed when it fails.
#[cfg(not(windows))]
pub async fn run(command: &mut Command) -> Result<()> {
    let output = child_process::output(command).await?;
    anyhow::ensure!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr).trim()
    );
    Ok(())
}

/// The new app, staged beside the installed one, from `updates_dir` or copied there when that's
/// on another volume.
#[cfg(not(windows))]
pub fn staged_path(app: &Path) -> Option<PathBuf> {
    Some(app.with_file_name(format!(".{}.new", app.file_name()?.to_str()?)))
}

/// Where the replaced app waits to be removed by the next launch: on Windows only its
/// executable, which the setup renames aside.
pub fn previous_path(app: &Path) -> Option<PathBuf> {
    #[cfg(windows)]
    return Some(app.join(PREVIOUS_EXECUTABLE));
    #[cfg(not(windows))]
    Some(app.with_file_name(format!(".{}.previous", app.file_name()?.to_str()?)))
}

/// Puts `new` in place of `app` (topic 4 A): renamed in beside it, the installed app renamed
/// aside, then the new one renamed to its name. A running app goes on from the renamed one.
/// When the last rename fails, the installed app is put back.
#[cfg(not(windows))]
pub async fn swap(app: &Path, new: &Path) -> Result<()> {
    let staged = staged_path(app).context("the app has no name")?;
    let previous = previous_path(app).context("the app has no name")?;
    for leftover in [&staged, &previous] {
        if leftover.exists() {
            tokio::fs::remove_dir_all(leftover)
                .await
                .with_context(|| format!("removing {}", leftover.display()))?;
        }
    }
    if let Err(error) = tokio::fs::rename(new, &staged).await {
        // Across volumes a rename can't move it, so it's copied, keeping what `ditto` and
        // `cp -a` keep (permissions, links, extended attributes).
        log::info!("copying the update over, as renaming failed: {error}");
        let mut copier = if cfg!(target_os = "macos") {
            Command::new("ditto")
        } else {
            let mut copier = Command::new("cp");
            copier.arg("-a");
            copier
        };
        run(copier.arg(new).arg(&staged))
            .await
            .with_context(|| format!("copying the update to {}", staged.display()))?;
    }
    tokio::fs::rename(app, &previous)
        .await
        .with_context(|| format!("moving {} aside", app.display()))?;
    if let Err(error) = tokio::fs::rename(&staged, app).await {
        tokio::fs::rename(&previous, app)
            .await
            .with_context(|| format!("putting {} back", app.display()))?;
        return Err(anyhow::anyhow!(error).context(format!("installing {}", app.display())));
    }
    Ok(())
}

/// The app an update replaced, once the new one runs (topic 4 A).
pub async fn remove_previous(app: &Path) -> Result<()> {
    let Some(previous) = previous_path(app) else {
        return Ok(());
    };
    #[cfg(windows)]
    {
        // The app before runs from it until it has quit, which Restart to Update has it do
        // as this one starts.
        const ATTEMPTS: u32 = 40;
        for attempt in 1..=ATTEMPTS {
            match tokio::fs::remove_file(&previous).await {
                Ok(()) => return Ok(()),
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
                Err(error) if attempt == ATTEMPTS => {
                    return Err(error).with_context(|| format!("removing {}", previous.display()));
                }
                Err(_) => tokio::time::sleep(std::time::Duration::from_millis(500)).await,
            }
        }
        Ok(())
    }
    #[cfg(not(windows))]
    {
        if previous.exists() {
            tokio::fs::remove_dir_all(&previous)
                .await
                .with_context(|| format!("removing {}", previous.display()))?;
        }
        Ok(())
    }
}

/// The version an update installed, when it's the one running now: its first launch, which
/// says so (topic 6 C). Read once: the note is removed.
pub fn take_updated_to(updates_dir: &Path, running: &str) -> Option<String> {
    let note = updates_dir.join(UPDATED_TO_FILE);
    let version = std::fs::read_to_string(&note).ok()?;
    if let Err(error) = std::fs::remove_file(&note) {
        log::warn!("removing {}: {error}", note.display());
    }
    let version = version.trim().to_string();
    (version == running).then_some(version)
}

#[cfg(test)]
mod tests;
