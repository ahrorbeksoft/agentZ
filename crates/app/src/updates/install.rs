//! The app's own update (`design/updates/` topics 1 A and 4 A): where it may install itself,
//! and relaunching into what's installed. Downloading, checking and swapping the app are
//! `releases::app_install`'s, which the server shares to install its machine's app as it
//! updates. The running app goes on from its renamed copy, which the next launch removes;
//! Restart to Update only relaunches.

use std::path::{Path, PathBuf};

use anyhow::{Context as _, Result};
use releases::app_install::{app_of_executable, install_places, is_writable};
pub(crate) use releases::app_install::{
    asset_name, download_and_install, remove_previous, server_in, take_updated_to,
};
// Tests answer the installed app's version themselves.
#[cfg(not(test))]
pub(crate) use releases::app_install::installed_version;
use tokio::process::Command;

use crate::server_client::RELEASE_TAG;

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
        // A bundle built here may sit where a release goes (AGENTS.md installs one after each
        // change), so its place says nothing.
        return Err("This is a local build, so it doesn't update itself.".into());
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
mod tests {
    use super::*;

    /// Where the app runs from says whether it updates itself, and Settings says why not.
    #[test]
    fn says_why_a_build_doesnt_update_itself() {
        assert_eq!(
            runs_from(Path::new("/Users/someone/projects/agentZ/target/debug")),
            if cfg!(windows) {
                "Runs from target\\debug, so it doesn't update itself."
            } else {
                "Runs from target/debug, so it doesn't update itself."
            }
        );
        let home = util::paths::home_dir();
        let app_name = releases::app_install::APP_NAME;
        assert_eq!(
            runs_from(&home.join("Downloads").join(app_name)),
            format!(
                "Runs from ~/Downloads{}{app_name}, so it doesn't update itself.",
                std::path::MAIN_SEPARATOR
            )
        );
        // This test binary is a development build, wherever it runs from.
        assert!(installed_app().is_err());
    }
}
