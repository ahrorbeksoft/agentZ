//! The boot service (t3code's `t3 service` and `bootService.ts`): `agentz-server service
//! install` registers `agentz-server service run` ([`launcher`]) with the system's service
//! manager, a systemd user unit with lingering on Linux ([`systemd`]) and a launch agent on
//! macOS ([`launchd`]), so the server starts at boot or login and again if it stops. The
//! launcher follows Update Server's handoff to the new server rather than restarting it.
//!
//! Each data directory has its own service, so a scratch one (`AGENTZ_DATA_DIR`) never replaces
//! the real one.

mod launchd;
pub mod launcher;
mod systemd;

#[cfg(target_os = "linux")]
pub(crate) use systemd::UNIT;

use std::path::{Path, PathBuf};
use std::time::Duration;

use agentz_protocol::server_status::{Launcher, Problem, ServiceManager, ServiceStatus};
use anyhow::{Context as _, Result, bail};

const VERSION: &str = env!("CARGO_PKG_VERSION");
const DATA_DIR_ENV_VAR: &str = "AGENTZ_DATA_DIR";
/// Left by an asked-for stop, so the launcher exits instead of starting the server again.
const STOP_MARKER: &str = ".service-stopping";
/// Where the running launcher notes itself, for `status` and the server's welcome.
const LAUNCHER_FILE: &str = "launcher.json";
/// A log over this size is cleared when the server next starts in the background, and cut to its
/// end while it runs (`Server::trim_log`).
pub const MAX_LOG_SIZE: u64 = 10 * 1024 * 1024;
/// How long the server gets to stop its agents and save before the launcher gives up on it.
pub const STOP_TIMEOUT: Duration = Duration::from_secs(80);

/// The service of one data directory: its name, the binary it runs and the data directory it
/// names when that isn't the default.
#[derive(Clone, Debug, PartialEq)]
pub struct ServiceDefinition {
    /// The unit's name without `.service`, or the launch agent's label.
    pub name: String,
    pub program: PathBuf,
    /// `AGENTZ_DATA_DIR`, when it's set.
    pub data_dir: Option<PathBuf>,
    /// Where the launcher and the server log.
    pub log: PathBuf,
}

impl ServiceDefinition {
    /// The service for this process's data directory, running `program`.
    pub fn new(program: PathBuf) -> Self {
        let data_dir = std::env::var_os(DATA_DIR_ENV_VAR).map(PathBuf::from);
        Self::for_data_dir(program, data_dir, paths::server_log_file())
    }

    pub fn for_data_dir(program: PathBuf, data_dir: Option<PathBuf>, log: PathBuf) -> Self {
        let base = if cfg!(target_os = "macos") {
            launchd::LABEL
        } else {
            systemd::UNIT
        };
        let name = match &data_dir {
            Some(data_dir) => {
                let separator = if cfg!(target_os = "macos") { '.' } else { '-' };
                format!("{base}{separator}{}", name_suffix(data_dir))
            }
            None => base.to_string(),
        };
        Self {
            name,
            program,
            data_dir,
            log,
        }
    }

    /// The service for this binary, followed through links, as `service install` writes it.
    pub fn current() -> Result<Self> {
        Ok(Self::new(current_executable()?))
    }
}

/// This binary, followed through `~/.local/bin`'s link, so the service names the file itself.
pub fn current_executable() -> Result<PathBuf> {
    let executable = std::env::current_exe().context("finding this executable")?;
    Ok(dunce::canonicalize(&executable).unwrap_or(executable))
}

/// A data directory as a name's suffix: lowercase letters, digits and dashes.
fn name_suffix(data_dir: &Path) -> String {
    let suffix = data_dir
        .to_string_lossy()
        .chars()
        .map(|character| {
            if character.is_ascii_alphanumeric() {
                character.to_ascii_lowercase()
            } else {
                '-'
            }
        })
        .collect::<String>();
    suffix.trim_matches('-').to_string()
}

fn service_folder(data_dir: &Path) -> PathBuf {
    data_dir.join("server")
}

pub fn stop_marker(data_dir: &Path) -> PathBuf {
    service_folder(data_dir).join(STOP_MARKER)
}

/// Tells the launcher the server's coming stop was asked for, so it exits rather than start
/// the server again.
pub fn mark_stop(data_dir: &Path) -> Result<()> {
    let marker = stop_marker(data_dir);
    if let Some(parent) = marker.parent() {
        std::fs::create_dir_all(parent)
            .with_context(|| format!("creating {}", parent.display()))?;
    }
    std::fs::write(&marker, "").with_context(|| format!("writing {}", marker.display()))
}

/// Removes the stop marker, returning whether there was one.
pub(crate) fn take_stop_marker(data_dir: &Path) -> bool {
    std::fs::remove_file(stop_marker(data_dir)).is_ok()
}

fn launcher_path(data_dir: &Path) -> PathBuf {
    service_folder(data_dir).join(LAUNCHER_FILE)
}

/// The launcher running for this data directory, if any.
pub fn running_launcher(data_dir: &Path) -> Option<Launcher> {
    let text = std::fs::read(launcher_path(data_dir)).ok()?;
    let launcher: Launcher = serde_json::from_slice(&text).ok()?;
    pid_is_alive(launcher.pid).then_some(launcher)
}

/// Whether a process with this id exists (a zombie counts until it's reaped).
pub fn pid_is_alive(pid: u32) -> bool {
    let Ok(pid) = libc::pid_t::try_from(pid) else {
        return false;
    };
    // SAFETY: signal 0 only checks that the process exists.
    if unsafe { libc::kill(pid, 0) } == 0 {
        return true;
    }
    std::io::Error::last_os_error().raw_os_error() == Some(libc::EPERM)
}

/// Opens the server's log for appending, emptied first once it's grown too large.
pub fn open_log(path: &Path) -> Result<std::fs::File> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .with_context(|| format!("creating {}", parent.display()))?;
    }
    // Always appended to, so Settings › Storage's Clear can empty it while the server writes.
    if std::fs::metadata(path).is_ok_and(|metadata| metadata.len() > MAX_LOG_SIZE) {
        std::fs::File::create(path).with_context(|| format!("emptying {}", path.display()))?;
    }
    std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
        .with_context(|| format!("opening {}", path.display()))
}

/// The service manager on this system, if agentZ has a service for it.
pub fn manager() -> Option<ServiceManager> {
    if cfg!(target_os = "macos") {
        Some(ServiceManager::Launchd)
    } else if cfg!(target_os = "linux") {
        Some(ServiceManager::Systemd)
    } else {
        None
    }
}

/// The unit or launch agent file.
pub fn file(definition: &ServiceDefinition) -> Result<PathBuf> {
    match manager() {
        Some(ServiceManager::Launchd) => launchd::file(definition),
        Some(ServiceManager::Systemd) => systemd::file(definition),
        None => bail!("agentZ has no boot service on {}", std::env::consts::OS),
    }
}

/// Whether the service is installed: its file is there and runs the launcher. The login item
/// of before had the launch agent's path but ran `agentz-server start` once.
pub fn is_installed(definition: &ServiceDefinition) -> bool {
    file(definition)
        .ok()
        .and_then(|file| std::fs::read_to_string(file).ok())
        .is_some_and(|contents| {
            contents.contains(" service run\n")
                || contents.contains("<string>service</string>\n\t\t<string>run</string>")
        })
}

/// Writes the service and starts it now, at boot (with lingering) or login after. A server
/// that's already running is adopted, not replaced. Returns what still keeps it from running
/// at boot, such as lingering a user can't turn on.
pub async fn install(definition: &ServiceDefinition) -> Result<Vec<Problem>> {
    match manager() {
        Some(ServiceManager::Launchd) => launchd::install(definition).await,
        Some(ServiceManager::Systemd) => systemd::install(definition).await,
        None => bail!("agentZ has no boot service on {}", std::env::consts::OS),
    }
}

/// Stops the service, and with it the server, and removes it.
pub async fn uninstall(definition: &ServiceDefinition) -> Result<()> {
    match manager() {
        Some(ServiceManager::Launchd) => launchd::uninstall(definition).await,
        Some(ServiceManager::Systemd) => systemd::uninstall(definition).await,
        None => bail!("agentZ has no boot service on {}", std::env::consts::OS),
    }
}

/// Starts the installed service, which starts the server.
pub async fn start(definition: &ServiceDefinition) -> Result<()> {
    match manager() {
        Some(ServiceManager::Launchd) => launchd::start(definition).await,
        Some(ServiceManager::Systemd) => systemd::start(definition).await,
        None => bail!("agentZ has no boot service on {}", std::env::consts::OS),
    }
}

/// Stops the installed service, whose launcher stops the server, until the next `start`,
/// boot or login.
pub async fn stop(definition: &ServiceDefinition) -> Result<()> {
    match manager() {
        Some(ServiceManager::Launchd) => launchd::stop(definition).await,
        Some(ServiceManager::Systemd) => systemd::stop(definition).await,
        None => bail!("agentZ has no boot service on {}", std::env::consts::OS),
    }
}

/// Stops the service and the server, and starts them again: the launcher too, so a new one
/// runs.
pub async fn restart(definition: &ServiceDefinition) -> Result<()> {
    if !is_installed(definition) {
        bail!("the service isn't installed; `agentz-server service install` installs it");
    }
    match manager() {
        Some(ServiceManager::Launchd) => launchd::restart(definition).await,
        Some(ServiceManager::Systemd) => systemd::restart(definition).await,
        None => bail!("agentZ has no boot service on {}", std::env::consts::OS),
    }
}

/// The service's state and its problems, read without changing anything.
pub async fn status(definition: &ServiceDefinition, data_dir: &Path) -> ServiceStatus {
    let file = file(definition).ok();
    let installed = is_installed(definition);
    let mut status = ServiceStatus {
        manager: manager(),
        installed,
        file,
        active: false,
        enabled: None,
        linger: None,
        launcher: running_launcher(data_dir),
        problems: Vec::new(),
    };
    if installed {
        match status.manager {
            Some(ServiceManager::Launchd) => launchd::read_status(definition, &mut status).await,
            Some(ServiceManager::Systemd) => systemd::read_status(definition, &mut status).await,
            None => {}
        }
    }
    status.problems = service_problems(&status).await;
    status
}

async fn service_problems(status: &ServiceStatus) -> Vec<Problem> {
    let mut problems = Vec::new();
    if !status.installed {
        return problems;
    }
    if status.enabled == Some(false) {
        problems.push(Problem {
            name: "service-disabled".into(),
            text: "The service is installed but doesn't start at boot.".into(),
            fix: Some("agentz-server service install".into()),
        });
    }
    if !status.active {
        problems.push(Problem {
            name: "service-stopped".into(),
            text: "The service is installed but isn't running.".into(),
            fix: Some("agentz-server start".into()),
        });
    }
    if status.linger == Some(false) {
        problems.push(linger_problem());
    }
    if let Some(launcher) = &status.launcher
        && let Some(installed) = binary_version(&launcher.executable).await
        && installed != launcher.version
    {
        problems.push(Problem {
            name: "launcher-outdated".into(),
            text: format!(
                "The service's launcher is {}, and {installed} is installed.",
                launcher.version
            ),
            fix: Some("agentz-server service restart".into()),
        });
    }
    problems
}

fn linger_problem() -> Problem {
    Problem {
        name: "linger-disabled".into(),
        text: "Lingering is off, so the server stops when your last login ends and doesn't \
               start at boot."
            .into(),
        fix: Some(format!("sudo loginctl enable-linger {}", user_name())),
    }
}

fn user_name() -> String {
    std::env::var("USER")
        .ok()
        .filter(|user| !user.is_empty())
        // SAFETY: getuid can't fail.
        .unwrap_or_else(|| unsafe { libc::getuid() }.to_string())
}

/// The version of the `agentz-server` at `path`: this one's, or what it prints for
/// `--version`.
pub async fn binary_version(path: &Path) -> Option<String> {
    let this = current_executable().ok();
    if this.as_deref() == Some(path) {
        return Some(VERSION.to_string());
    }
    let output = child_process::output(tokio::process::Command::new(path).arg("--version"))
        .await
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&output.stdout);
    text.split_whitespace().last().map(str::to_string)
}

/// Runs a service manager's command, failing with what it printed when it fails.
async fn run(program: &str, arguments: &[&str]) -> Result<String> {
    let output = child_process::output(tokio::process::Command::new(program).args(arguments))
        .await
        .with_context(|| format!("running {program}"))?;
    if !output.status.success() {
        let message = String::from_utf8_lossy(&output.stderr).trim().to_string();
        let message = if message.is_empty() {
            String::from_utf8_lossy(&output.stdout).trim().to_string()
        } else {
            message
        };
        bail!(
            "`{program} {}` failed ({}): {message}",
            arguments.join(" "),
            output.status
        );
    }
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

/// Writes the service's file, creating its folder.
fn write_file(path: &Path, contents: &str) -> Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .with_context(|| format!("creating {}", parent.display()))?;
    }
    std::fs::write(path, contents).with_context(|| format!("writing {}", path.display()))
}

fn remove_file(path: &Path) -> Result<()> {
    match std::fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error).with_context(|| format!("removing {}", path.display())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_data_directory_has_its_own_service() {
        let log = PathBuf::from("/tmp/log");
        let program = PathBuf::from("/bin/agentz-server");
        let default = ServiceDefinition::for_data_dir(program.clone(), None, log.clone());
        let scratch =
            ServiceDefinition::for_data_dir(program, Some(PathBuf::from("/tmp/azshot/Data")), log);
        if cfg!(target_os = "macos") {
            assert_eq!(default.name, "dev.agentz.server");
            assert_eq!(scratch.name, "dev.agentz.server.tmp-azshot-data");
        } else {
            assert_eq!(default.name, "agentz-server");
            assert_eq!(scratch.name, "agentz-server-tmp-azshot-data");
        }
    }

    #[test]
    fn a_launcher_counts_only_while_it_runs() {
        let data_dir = tempfile::tempdir().expect("temp dir");
        assert_eq!(running_launcher(data_dir.path()), None);
        let note = |pid: u32| {
            let launcher = Launcher {
                pid,
                version: VERSION.into(),
                executable: PathBuf::from("/bin/agentz-server"),
            };
            write_file(
                &launcher_path(data_dir.path()),
                &serde_json::to_string(&launcher).expect("encodes"),
            )
            .expect("writes");
            launcher
        };
        let running = note(std::process::id());
        assert_eq!(running_launcher(data_dir.path()), Some(running));
        // Pids are below 2^22 on Linux and 99999 on macOS.
        note(1 << 30);
        assert_eq!(running_launcher(data_dir.path()), None);
    }
}
