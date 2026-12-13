//! macOS: the server runs as its own background-only app, the helper
//! `agentZ.app/Contents/Helpers/agentz-server.app` (`LSBackgroundOnly`), rather than in the
//! app that started it.
//!
//! Started by the app, the server, its agents and their commands were in the app's coalition,
//! and LaunchServices keeps an app listed while anything there runs (`lsappinfo` marks it
//! `exited-with-subordinates`): after quitting agentZ, the Dock showed it "Running in
//! Background" for as long as the server ran. Disclaiming responsibility doesn't leave the
//! coalition, and a launchd job the app loads, or one loaded by a job it loaded, is listed as
//! the app's (`loadedJobs`) for as long as it stays loaded, the boot service's included. An app
//! that LaunchServices opens for a process that isn't an app, `open` here, has a coalition of
//! its own and no parent, and a background-only one never shows in the Dock.
//!
//! So the commands that start the server or load its launchd job (`start`, `service install`
//! and `service restart`) run again inside the helper when this binary is its executable:
//! `open -g -n -W` with this process's environment, their output in files passed back, and
//! their exit status in a file named by the hidden `--in-helper`, since `open` doesn't return
//! it. The server they start is the helper's, and its launch agent is loaded by it.
//! `Contents/MacOS/agentz-server` links to the helper's executable, so the app, the
//! `~/.local/bin` link and the boot service still find it there.

use std::ffi::OsString;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use anyhow::{Context as _, Result, bail};
use util::ResultExt as _;

/// The helper's folder name, in `Contents/Helpers` of the app.
const HELPER_NAME: &str = "agentz-server.app";

/// Where this process writes its exit status, when the helper's `open` started it.
static STATUS_FILE: OnceLock<PathBuf> = OnceLock::new();

/// Notes that this process runs in the helper, for the command that opened it.
pub(crate) fn note_in_helper(status_file: PathBuf) {
    STATUS_FILE.set(status_file).ok();
}

/// Tells the command that opened this process in the helper how it ended.
pub(crate) fn report_exit(code: i32) {
    if let Some(file) = STATUS_FILE.get() {
        std::fs::write(file, code.to_string())
            .with_context(|| format!("writing {}", file.display()))
            .log_err();
    }
}

/// The helper this binary is the executable of, when this process doesn't already run in it.
pub(crate) fn helper_to_run_in() -> Option<PathBuf> {
    if STATUS_FILE.get().is_some() {
        return None;
    }
    let executable = agentz_server::service::current_executable().ok()?;
    helper_of(&executable)
}

/// The helper bundle of `…/Contents/Helpers/agentz-server.app/Contents/MacOS/agentz-server`.
fn helper_of(executable: &Path) -> Option<PathBuf> {
    let directory = executable.parent()?;
    if !directory.ends_with("Contents/MacOS") {
        return None;
    }
    let helper = directory.parent()?.parent()?;
    (helper.file_name()? == HELPER_NAME && helper.parent()?.ends_with("Contents/Helpers"))
        .then(|| helper.to_path_buf())
}

/// Runs `agentz-server <arguments>` in `helper` and returns its exit code, having passed on
/// what it printed. Fails when it couldn't be run there (`open` needs a login session's
/// LaunchServices, which a Mac nobody is logged in to over SSH lacks).
pub(crate) fn run_in(helper: &Path, arguments: &[&str]) -> Result<i32> {
    let folder = tempfile::Builder::new()
        .prefix("agentz-helper")
        .tempdir()
        .context("making a folder for the helper's output")?;
    let output = folder.path().join("output");
    let errors = folder.path().join("errors");
    let status = folder.path().join("status");
    let mut command = tokio::process::Command::new("/usr/bin/open");
    command.args(open_arguments(
        helper,
        arguments,
        &output,
        &errors,
        &status,
        std::env::vars_os(),
    ));
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .context("starting the runtime")?;
    let opened = runtime
        .block_on(child_process::output(&mut command))
        .context("running open")?;
    // What it printed, even when it failed.
    for (file, mut sink) in [
        (
            &output,
            Box::new(std::io::stdout()) as Box<dyn std::io::Write>,
        ),
        (&errors, Box::new(std::io::stderr())),
    ] {
        if let Ok(text) = std::fs::read(file) {
            sink.write_all(&text).and_then(|()| sink.flush()).log_err();
        }
    }
    if !opened.status.success() {
        bail!(
            "open failed ({}): {}",
            opened.status,
            String::from_utf8_lossy(&opened.stderr).trim()
        );
    }
    let code = std::fs::read_to_string(&status)
        .context("it ended without an exit status")?
        .trim()
        .parse()
        .context("reading its exit status")?;
    Ok(code)
}

fn open_arguments(
    helper: &Path,
    arguments: &[&str],
    output: &Path,
    errors: &Path,
    status: &Path,
    environment: impl IntoIterator<Item = (OsString, OsString)>,
) -> Vec<OsString> {
    // In the background, a new instance each time, waiting for it to exit.
    let mut open: Vec<OsString> = ["-g", "-n", "-W", "--stdout"]
        .into_iter()
        .map(OsString::from)
        .collect();
    open.push(output.into());
    open.push("--stderr".into());
    open.push(errors.into());
    for (name, value) in environment {
        // LaunchServices names the helper in both; the app's would name the app.
        if name == "__CFBundleIdentifier" || name == "XPC_SERVICE_NAME" {
            continue;
        }
        let mut variable = name;
        variable.push("=");
        variable.push(value);
        open.push("--env".into());
        open.push(variable);
    }
    open.push(helper.into());
    open.push("--args".into());
    open.extend(arguments.iter().map(OsString::from));
    open.push("--in-helper".into());
    open.push(status.into());
    open
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_helper_its_binary_is_in() {
        let helper = Path::new("/Applications/agentZ.app/Contents/Helpers/agentz-server.app");
        assert_eq!(
            helper_of(&helper.join("Contents/MacOS/agentz-server")),
            Some(helper.to_path_buf())
        );
        // The app's own folder, a binary installed by itself, or a build.
        for executable in [
            "/Applications/agentZ.app/Contents/MacOS/agentz-server",
            "/Users/me/.agentz/server/agentz-server",
            "/Users/me/agentZ/target/debug/agentz-server",
            "/tmp/agentz-server.app/Contents/MacOS/agentz-server",
        ] {
            assert_eq!(helper_of(Path::new(executable)), None, "{executable}");
        }
    }

    #[test]
    fn opens_the_helper_with_the_command_and_environment() {
        let arguments = open_arguments(
            Path::new("/A.app/Contents/Helpers/agentz-server.app"),
            &["service", "install"],
            Path::new("/tmp/h/output"),
            Path::new("/tmp/h/errors"),
            Path::new("/tmp/h/status"),
            [
                ("AGENTZ_DATA_DIR".into(), "/tmp/a=b".into()),
                ("__CFBundleIdentifier".into(), "dev.agentz.agentZ".into()),
                (
                    "XPC_SERVICE_NAME".into(),
                    "application.dev.agentz.agentZ".into(),
                ),
            ],
        );
        let arguments: Vec<_> = arguments
            .iter()
            .map(|argument| argument.to_string_lossy().into_owned())
            .collect();
        assert_eq!(
            arguments,
            [
                "-g",
                "-n",
                "-W",
                "--stdout",
                "/tmp/h/output",
                "--stderr",
                "/tmp/h/errors",
                "--env",
                "AGENTZ_DATA_DIR=/tmp/a=b",
                "/A.app/Contents/Helpers/agentz-server.app",
                "--args",
                "service",
                "install",
                "--in-helper",
                "/tmp/h/status",
            ]
        );
    }
}
