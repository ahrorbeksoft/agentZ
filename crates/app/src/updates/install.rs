//! Installing the app's update (`design/updates/` topics 1 A and 4 A): the release's app for
//! this machine downloaded into `updates/<version>/` in the data directory and checked against
//! `SHA256SUMS`, unpacked there as `site/install.sh` unpacks it (the DMG for the Mac's chip,
//! copied out with `ditto`; Linux's tar.xz), then put in place of the installed app by two
//! renames, so a crash leaves one whole app. On Windows the release's setup is run silently
//! over the installed app as `site/install.ps1` runs it, and it sets the running `.exe`s aside
//! (round topic 4 A in `design/windows/`). The running app goes on from its renamed copy,
//! which the next launch removes; Restart to Update only relaunches.

use std::path::{Path, PathBuf};

use anyhow::{Context as _, Result};
use http_client::HttpClient;
use releases::{DownloadError, DownloadStep, FailedStep, Release};
use tokio::process::Command;

use crate::server_client::RELEASE_TAG;

/// Names the version an update installed, for the first launch of it to say so (topic 6 C).
const UPDATED_TO_FILE: &str = "updated-to";

/// What the app is called where `install.sh` puts it, or on Windows the folder its setup
/// installs into.
#[cfg(target_os = "macos")]
const APP_NAME: &str = "agentZ.app";
#[cfg(all(unix, not(target_os = "macos")))]
const APP_NAME: &str = "agentz.app";
#[cfg(windows)]
const APP_NAME: &str = "agentZ";

/// Where Windows' setup (`crates/app/resources/windows/agentZ.iss`) sets the running app's
/// executable aside, for the next launch to remove.
#[cfg(windows)]
const PREVIOUS_EXECUTABLE: &str = ".agentz.exe.previous";

/// Where updates are downloaded and unpacked, a folder per version.
pub(crate) fn updates_dir() -> PathBuf {
    paths::data_dir().join("updates")
}

/// The installed app this one may replace with an update: a published build where
/// `install.sh` puts it (`/Applications/agentZ.app`, `~/Applications/agentZ.app` or
/// `~/.local/agentz.app`), or Windows' setup does (`%LOCALAPPDATA%\Programs\agentZ`), in a
/// folder the user can write. Otherwise why it doesn't update
/// itself, as Settings says it: a development build, or a copy elsewhere, only checks.
pub(crate) fn installed_app() -> Result<PathBuf, String> {
    let executable = std::env::current_exe()
        .map_err(|error| format!("Can't find the app's executable: {error}"))?;
    let Some(app) = app_of_executable(&executable) else {
        return Err(runs_from(executable.parent().unwrap_or(&executable)));
    };
    if RELEASE_TAG.is_none() {
        return Err(runs_from(executable.parent().unwrap_or(&executable)));
    }
    if !install_places().contains(&app) {
        return Err(runs_from(&app));
    }
    let folder = app.parent().unwrap_or(&app);
    if !is_writable(folder) {
        return Err(format!(
            "{} isn't writable by you, so agentZ doesn't update itself.",
            shown_path(folder)
        ));
    }
    Ok(app)
}

fn runs_from(path: &Path) -> String {
    format!(
        "Runs from {}, so it doesn't update itself.",
        shown_path(path)
    )
}

/// A path as Settings shows it: a build from its `target` folder on (`target/debug`), anything
/// else with the home folder as `~`.
fn shown_path(path: &Path) -> String {
    let components: Vec<_> = path.components().collect();
    if let Some(target) = components
        .iter()
        .rposition(|component| component.as_os_str() == "target")
    {
        return components[target..]
            .iter()
            .collect::<PathBuf>()
            .display()
            .to_string();
    }
    match path.strip_prefix(util::paths::home_dir()) {
        Ok(rest) => format!("~/{}", rest.display()),
        Err(_) => path.display().to_string(),
    }
}

/// The app an executable belongs to: the bundle on a Mac (`…/agentZ.app/Contents/MacOS/agentz`),
/// the folder on Linux (`…/agentz.app/bin/agentz`) and on Windows (`…\agentZ\agentz.exe`).
fn app_of_executable(executable: &Path) -> Option<PathBuf> {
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

/// The server an app carries, which this Mac's server runs from: on a Mac the helper's,
/// which `Contents/MacOS/agentz-server` links to (`agentz_server`'s `helper_app`).
pub(crate) fn server_in(app: &Path) -> PathBuf {
    if cfg!(windows) {
        app.join("agentz-server.exe")
    } else if cfg!(target_os = "macos") {
        app.join("Contents/Helpers/agentz-server.app/Contents/MacOS/agentz-server")
    } else {
        app.join("bin/agentz-server")
    }
}

fn install_places() -> Vec<PathBuf> {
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

fn is_writable(folder: &Path) -> bool {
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

/// The release's app for this machine: the DMG for the Mac's chip rather than the running
/// build's, so an Intel build under Rosetta moves to the Apple one (as t3code warns).
pub(crate) async fn asset_name() -> Option<String> {
    let arch = if cfg!(target_os = "macos") && is_apple_silicon().await {
        "aarch64"
    } else {
        std::env::consts::ARCH
    };
    releases::app_asset_name(std::env::consts::OS, arch)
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
/// unpacks it and puts it in place of `app`, noting the version for the next launch. Run on
/// a Tokio runtime, for its commands. What's downloaded is removed once it's in place.
pub(crate) async fn download_and_install(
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
        tokio::fs::remove_dir_all(&folder)
            .await
            .with_context(|| format!("removing {}", folder.display()))
            .map_err(install_error)?;
    }
    let download = folder.join(asset);
    releases::download_asset(http_client, release, asset, &download, on_step).await?;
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
/// this app and its server go on running; its log stays in `updates_dir` for a failure.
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
        let mount = folder.join("mount");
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
        if let Err(error) = run(Command::new("hdiutil")
            .args(["detach", "-quiet"])
            .arg(&mount))
        .await
        {
            log::warn!("closing the disk image: {error:#}");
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

#[cfg(not(windows))]
async fn run(command: &mut Command) -> Result<()> {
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
fn staged_path(app: &Path) -> Option<PathBuf> {
    Some(app.with_file_name(format!(".{}.new", app.file_name()?.to_str()?)))
}

/// Where the replaced app waits to be removed by the next launch: on Windows only its
/// executable, which the setup renames aside.
fn previous_path(app: &Path) -> Option<PathBuf> {
    #[cfg(windows)]
    return Some(app.join(PREVIOUS_EXECUTABLE));
    #[cfg(not(windows))]
    Some(app.with_file_name(format!(".{}.previous", app.file_name()?.to_str()?)))
}

/// Puts `new` in place of `app` (topic 4 A): renamed in beside it, the installed app renamed
/// aside, then the new one renamed to its name. A running app goes on from the renamed one.
/// When the last rename fails, the installed app is put back.
#[cfg(not(windows))]
pub(crate) async fn swap(app: &Path, new: &Path) -> Result<()> {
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
pub(crate) async fn remove_previous(app: &Path) -> Result<()> {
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
pub(crate) fn take_updated_to(updates_dir: &Path, running: &str) -> Option<String> {
    let note = updates_dir.join(UPDATED_TO_FILE);
    let version = std::fs::read_to_string(&note).ok()?;
    if let Err(error) = std::fs::remove_file(&note) {
        log::warn!("removing {}: {error}", note.display());
    }
    let version = version.trim().to_string();
    (version == running).then_some(version)
}

/// Opens the installed app anew (topic 4 A), without the variables of an agent's session
/// that `AGENTS.md`'s run steps strip, so a terminal there doesn't think it's that agent's
/// child. `AGENTZ_DATA_DIR` stays, so the app opens on the same data.
#[cfg_attr(test, allow(dead_code, reason = "tests never relaunch anything"))]
pub(crate) async fn relaunch(app: &Path) -> Result<()> {
    let mut command = if cfg!(target_os = "macos") {
        let mut command = Command::new("open");
        command.arg("-n").arg(app);
        command
    } else {
        let executable = if cfg!(windows) {
            app.join("agentz.exe")
        } else {
            app.join("bin").join("agentz")
        };
        #[cfg(unix)]
        let mut command = Command::new(executable);
        #[cfg(windows)]
        let command = Command::new(executable);
        // A session of its own, so it outlives this app. Windows processes already outlive
        // the updating app; nothing like a process group needs detaching there.
        #[cfg(unix)]
        command.process_group(0);
        command
    };
    for (name, _) in std::env::vars_os() {
        let Some(name) = name.to_str() else { continue };
        let is_agents = name.starts_with("CLAUDE")
            || name.starts_with("FACTORY_")
            || name == "AI_AGENT"
            || (name.starts_with("AGENTZ_") && name != "AGENTZ_DATA_DIR");
        if is_agents {
            command.env_remove(name);
        }
    }
    command
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    if cfg!(target_os = "macos") {
        let status = command.status().await.context("running open")?;
        anyhow::ensure!(status.success(), "open failed: {status}");
    } else {
        let child = command
            .spawn()
            .with_context(|| format!("starting {}", app.display()))?;
        // It runs on in its own session; nothing waits for it here.
        drop(child);
    }
    Ok(())
}

/// Runs `work` on the Tokio runtime the installer's commands need; `Err` when it stopped
/// before finishing. It starts now, whether or not the answer is awaited.
pub(crate) fn on_runtime<T: Send + 'static>(
    work: impl Future<Output = T> + Send + 'static,
) -> impl Future<Output = Result<T, String>> {
    let task = reqwest_client::runtime().spawn(work);
    async move { task.await.map_err(|error| error.to_string()) }
}

#[cfg(test)]
mod tests;
