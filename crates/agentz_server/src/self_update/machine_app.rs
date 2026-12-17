//! The agentZ app installed on the server's machine, which a server updating to a newer
//! release installs with it, so the server is never left ahead of the app: a server of a
//! newer protocol refuses the app (the protocol gate in `docs/architecture.md`). It's
//! installed as the app installs itself ([`releases::app_install`]). When the server runs
//! from inside that app (a Mac's bundle, Linux's `~/.local/agentz.app`, Windows' folder), the
//! new app carries the new server at the same path, so nothing else is downloaded and the
//! hand-off starts it, as the app's own One Update hands off to its update's server.

use std::path::{Path, PathBuf};

use http_client::HttpClient;
use releases::app_install;
use releases::{DownloadError, DownloadStep, FailedStep, Release};

/// Where this machine's app is looked for, and whether this server may install it.
#[derive(Clone, Debug)]
pub struct MachineApp {
    /// Where `install.sh` puts the app ([`app_install::install_places`]); tests give scratch
    /// folders.
    pub places: Vec<PathBuf>,
    /// The data directory's `updates`, where the app's download unpacks and its first launch
    /// reads that an update installed it, as with the app's own update.
    pub updates_dir: PathBuf,
    /// Only a published server (built with `AGENTZ_RELEASE_TAG`, as each release's is)
    /// installs an app: a development build's machine is a developer's, whose app is theirs.
    pub published: bool,
}

impl MachineApp {
    /// The app where `install.sh` puts it, for a server keeping its data in `data_dir`.
    pub fn installed(data_dir: &Path) -> Self {
        Self {
            places: app_install::install_places(),
            updates_dir: data_dir.join("updates"),
            published: option_env!("AGENTZ_RELEASE_TAG").is_some(),
        }
    }

    /// No app to update, for servers that aren't a machine's own (tests).
    pub fn none() -> Self {
        Self {
            places: Vec::new(),
            updates_dir: PathBuf::new(),
            published: false,
        }
    }
}

/// What the machine's app comes to for a release.
#[derive(Debug, PartialEq)]
pub(super) enum AppPlan {
    /// No app to update: none is installed, or it's left alone, logged with why.
    Untouched,
    /// The app at this path runs the release's version already.
    Current(PathBuf),
    /// The app at this path is older: it's installed with the server.
    Install(PathBuf),
}

impl AppPlan {
    /// Whether `executable` is the server inside the app, which the app's install replaces.
    pub(super) fn carries(&self, executable: &Path) -> bool {
        match self {
            AppPlan::Untouched => false,
            AppPlan::Current(app) | AppPlan::Install(app) => {
                app_install::server_in(app) == executable
            }
        }
    }
}

/// What to do with the machine's app for the release of `version`, the server's binary
/// being `executable`: the app it runs from, or else the first installed where `install.sh`
/// puts it.
pub(super) async fn plan(machine: &MachineApp, executable: &Path, version: &str) -> AppPlan {
    let app = machine
        .places
        .iter()
        .find(|place| app_install::server_in(place) == executable)
        .or_else(|| machine.places.iter().find(|place| place.is_dir()));
    let Some(app) = app else {
        return AppPlan::Untouched;
    };
    if !machine.published {
        log::info!(
            "not updating the app at {}: this server is a development build",
            app.display()
        );
        return AppPlan::Untouched;
    }
    let installed = match app_install::installed_version(app).await {
        Ok(installed) => installed,
        Err(error) => {
            log::warn!(
                "not updating the app at {}: its version can't be read: {error:#}",
                app.display()
            );
            return AppPlan::Untouched;
        }
    };
    if installed == version {
        return AppPlan::Current(app.clone());
    }
    if !releases::is_newer(version, &installed) {
        log::info!(
            "not updating the app at {}: it's {installed}, newer than {version}",
            app.display()
        );
        return AppPlan::Untouched;
    }
    let folder = app.parent().unwrap_or(app);
    if !app_install::is_writable(folder) {
        log::warn!(
            "not updating the app at {} to {version}: {} isn't writable by this user",
            app.display(),
            folder.display()
        );
        return AppPlan::Untouched;
    }
    AppPlan::Install(app.clone())
}

/// Downloads the release's app for this machine and puts it in place of `app`, as the app's
/// own update does.
pub(super) async fn install(
    http_client: &dyn HttpClient,
    release: &Release,
    app: &Path,
    updates_dir: &Path,
    on_step: &(dyn Fn(DownloadStep) + Send + Sync),
) -> Result<(), DownloadError> {
    let asset = app_install::asset_name()
        .await
        .ok_or_else(|| DownloadError {
            step: FailedStep::Download,
            error: anyhow::anyhow!(
                "agentZ publishes no app for {} {}",
                std::env::consts::OS,
                std::env::consts::ARCH
            ),
        })?;
    log::info!(
        "installing agentZ {} at {} with its server",
        release.version(),
        app.display()
    );
    app_install::download_and_install(http_client, release, &asset, app, updates_dir, on_step).await
}
