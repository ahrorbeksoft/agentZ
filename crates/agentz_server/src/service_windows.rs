//! Windows has no systemd or launchd service. Decision 7 B is a HKCU Run entry instead:
//! it starts `agentz-server start` once when the user logs in. Unlike the Unix services it
//! doesn't watch the server afterwards, so there is no launcher and no live service process
//! to stop; `stop` only lets the caller's ordinary server shutdown go ahead.

use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use agentz_protocol::server_status::{Problem, ServiceManager, ServiceStatus};
use anyhow::{Context as _, Result, bail};

const VERSION: &str = env!("CARGO_PKG_VERSION");
const MAX_LOG_SIZE: u64 = 10 * 1024 * 1024;
const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const RUN_ENTRY: &str = "agentZ Server";
const DATA_DIR_ENV_VAR: &str = "AGENTZ_DATA_DIR";

pub const STOP_TIMEOUT: Duration = Duration::from_secs(80);

pub mod launcher {
    use std::path::{Path, PathBuf};
    use std::time::Duration;

    use agentz_protocol::{
        ClientHello, ClientKind, PROTOCOL_VERSION, ServerWelcome, read_message, write_message,
    };
    use anyhow::{Result, bail};

    pub const RESTART_DELAY: Duration = Duration::from_secs(2);

    pub fn run(
        _program: PathBuf,
        _data_dir: PathBuf,
        _socket: PathBuf,
        _log: PathBuf,
    ) -> Result<()> {
        bail!("Windows starts the server once from its Run entry; it has no service launcher")
    }

    /// The pid of the server answering on `socket`, even one that then refuses this protocol.
    pub async fn answering_pid(socket: &Path) -> Option<u32> {
        let stream = agentz_client::connect_local_stream(socket).await.ok()?;
        let (mut reader, mut writer) = tokio::io::split(stream);
        let hello = ClientHello {
            protocol_version: PROTOCOL_VERSION,
            client_version: super::VERSION.to_string(),
            client_kind: ClientKind::Cli,
            bare: false,
            machine: agentz_client::hostname(),
        };
        write_message(&mut writer, &hello).await.ok()?;
        let welcome: ServerWelcome = read_message(&mut reader).await.ok()??;
        Some(welcome.pid)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct ServiceDefinition {
    pub name: String,
    pub program: PathBuf,
    pub data_dir: Option<PathBuf>,
    pub log: PathBuf,
}

impl ServiceDefinition {
    pub fn new(program: PathBuf) -> Self {
        let data_dir = std::env::var_os(DATA_DIR_ENV_VAR).map(PathBuf::from);
        let name = match &data_dir {
            Some(data_dir) => format!("{RUN_ENTRY} ({})", name_suffix(data_dir)),
            None => RUN_ENTRY.to_string(),
        };
        Self {
            name,
            program,
            data_dir,
            log: paths::server_log_file(),
        }
    }

    pub fn current() -> Result<Self> {
        Ok(Self::new(current_executable()?))
    }
}

/// A data directory as a Run value name's suffix, so a scratch service doesn't replace the
/// real one.
fn name_suffix(data_dir: &Path) -> String {
    let suffix = data_dir
        .to_string_lossy()
        .chars()
        .map(|character| {
            if character.is_ascii_alphanumeric() {
                character
            } else {
                '-'
            }
        })
        .collect::<String>();
    suffix.trim_matches('-').to_string()
}

pub fn current_executable() -> Result<PathBuf> {
    let executable = std::env::current_exe().context("finding this executable")?;
    Ok(dunce::canonicalize(&executable).unwrap_or(executable))
}

pub fn open_log(path: &Path) -> Result<std::fs::File> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .with_context(|| format!("creating {}", parent.display()))?;
    }
    if std::fs::metadata(path).is_ok_and(|metadata| metadata.len() > MAX_LOG_SIZE) {
        std::fs::File::create(path).with_context(|| format!("emptying {}", path.display()))?;
    }
    std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
        .with_context(|| format!("opening {}", path.display()))
}

pub fn manager() -> Option<ServiceManager> {
    None
}

/// Where the entry is, for status. It is a registry value rather than a file.
pub fn file(definition: &ServiceDefinition) -> Result<PathBuf> {
    Ok(PathBuf::from(format!(
        r"HKCU\{RUN_KEY}\{}",
        definition.name
    )))
}

pub fn is_installed(definition: &ServiceDefinition) -> bool {
    read_run_value(&definition.name).is_some()
}

fn read_run_value(name: &str) -> Option<String> {
    windows_registry::CURRENT_USER
        .open(RUN_KEY)
        .ok()?
        .get_string(name)
        .ok()
}

fn write_run_value(name: &str, command: &str) -> Result<()> {
    windows_registry::CURRENT_USER
        .create(RUN_KEY)
        .context("opening the Run key")?
        .set_string(name, command)
        .context("writing the Run entry")
}

fn remove_run_value(name: &str) -> Result<()> {
    windows_registry::CURRENT_USER
        .options()
        .write()
        .open(RUN_KEY)
        .context("opening the Run key")?
        .remove_value(name)
        .context("removing the Run entry")
}

fn quoted(path: &Path) -> String {
    format!("\"{}\"", path.display())
}

/// The command the Run entry gets. A custom data directory can't be passed in the value
/// itself, so a small batch file in that data directory sets it.
fn run_command(definition: &ServiceDefinition) -> Result<String> {
    if definition.data_dir.is_none() {
        return Ok(format!("{} start", quoted(&definition.program)));
    }
    let script = write_start_script(definition)?;
    Ok(quoted(&script))
}

fn write_start_script(definition: &ServiceDefinition) -> Result<PathBuf> {
    let Some(data_dir) = &definition.data_dir else {
        bail!("the default data directory needs no start script");
    };
    let folder = data_dir.join("server");
    std::fs::create_dir_all(&folder).with_context(|| format!("creating {}", folder.display()))?;
    let script = folder.join("start-agentz-server.cmd");
    let contents = format!(
        "@echo off\r\nset \"{DATA_DIR_ENV_VAR}={}\"\r\n{} start\r\n",
        data_dir.display(),
        quoted(&definition.program)
    );
    std::fs::write(&script, contents).with_context(|| format!("writing {}", script.display()))?;
    Ok(script)
}

async fn run_program(definition: &ServiceDefinition, arguments: &[&str]) -> Result<()> {
    let mut command = tokio::process::Command::new(&definition.program);
    command.args(arguments);
    if let Some(data_dir) = &definition.data_dir {
        command.env(DATA_DIR_ENV_VAR, data_dir);
    }
    let output = child_process::output(&mut command)
        .await
        .with_context(|| format!("running {}", definition.program.display()))?;
    if output.status.success() {
        return Ok(());
    }
    let stderr = String::from_utf8_lossy(&output.stderr);
    let stdout = String::from_utf8_lossy(&output.stdout);
    bail!(
        "{} {} exited with {}: {}{}",
        definition.program.display(),
        arguments.join(" "),
        output.status,
        stderr.trim(),
        stdout.trim()
    )
}

/// Writes the Run entry and starts the server now unless one already answers. The entry only
/// runs again at login; it doesn't watch the server as systemd and launchd do.
pub async fn install(definition: &ServiceDefinition) -> Result<Vec<Problem>> {
    let command = run_command(definition)?;
    write_run_value(&definition.name, &command)?;
    if launcher::answering_pid(&paths::server_socket())
        .await
        .is_none()
    {
        start(definition).await?;
    }
    Ok(Vec::new())
}

/// Removes the Run entry and stops the server through the binary's ordinary command, whose
/// service stop is a no-op here because there is no launcher to stop.
pub async fn uninstall(definition: &ServiceDefinition) -> Result<()> {
    run_program(definition, &["stop"]).await?;
    remove_run_value(&definition.name)
}

/// Starts the server detached. `agentz-server start` reaches here rather than spawning
/// itself again when the Run entry is installed.
pub async fn start(definition: &ServiceDefinition) -> Result<()> {
    let log = open_log(&definition.log)?;
    let mut command = tokio::process::Command::new(&definition.program);
    command
        .arg("run")
        .stdin(Stdio::null())
        .stdout(Stdio::from(log.try_clone().context("opening the log")?))
        .stderr(Stdio::from(log))
        .creation_flags(
            windows_sys::Win32::System::Threading::CREATE_NEW_PROCESS_GROUP
                | windows_sys::Win32::System::Threading::CREATE_NO_WINDOW,
        );
    if let Some(data_dir) = &definition.data_dir {
        command.env(DATA_DIR_ENV_VAR, data_dir);
    }
    let child = command.spawn().context("starting the server")?;
    drop(child);
    Ok(())
}

/// The Run entry is not a running service, so there is nothing to stop. The caller goes on
/// to shut the server down itself.
pub async fn stop(_definition: &ServiceDefinition) -> Result<()> {
    Ok(())
}

pub async fn restart(definition: &ServiceDefinition) -> Result<()> {
    if !is_installed(definition) {
        bail!("the service isn't installed; `agentz-server service install` installs it");
    }
    run_program(definition, &["stop"]).await?;
    start(definition).await
}

pub async fn status(definition: &ServiceDefinition, _data_dir: &Path) -> ServiceStatus {
    let installed = is_installed(definition);
    let active = launcher::answering_pid(&paths::server_socket())
        .await
        .is_some();
    let mut problems = Vec::new();
    if installed && !active {
        problems.push(Problem {
            name: "service-stopped".into(),
            text: "The Run entry is installed, but the server isn't running.".into(),
            fix: Some("agentz-server start".into()),
        });
    }
    ServiceStatus {
        manager: manager(),
        installed,
        file: file(definition).ok(),
        active,
        enabled: installed.then_some(true),
        linger: None,
        launcher: None,
        problems,
    }
}

pub fn running_launcher(_data_dir: &Path) -> Option<agentz_protocol::server_status::Launcher> {
    None
}

pub fn mark_stop(_data_dir: &Path) -> Result<()> {
    Ok(())
}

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
    text.split_whitespace().nth(1).map(str::to_string)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn definition(data_dir: Option<PathBuf>) -> ServiceDefinition {
        ServiceDefinition {
            name: RUN_ENTRY.into(),
            program: PathBuf::from(r"C:\Program Files\agentZ\agentz-server.exe"),
            data_dir,
            log: PathBuf::from(r"C:\Users\me\.agentz\logs\server.log"),
        }
    }

    #[test]
    fn the_run_entry_starts_the_server_once() {
        assert_eq!(
            run_command(&definition(None)).expect("command"),
            r#""C:\Program Files\agentZ\agentz-server.exe" start"#
        );
    }

    #[test]
    fn a_custom_data_directory_gets_its_own_start_script() {
        let scratch = tempfile::tempdir().expect("scratch");
        let data_dir = scratch.path().join("data dir");
        let command = run_command(&definition(Some(data_dir.clone()))).expect("command");
        let script = data_dir.join("server").join("start-agentz-server.cmd");
        assert_eq!(command, quoted(&script));
        let contents = std::fs::read_to_string(script).expect("script");
        assert!(contents.contains(&format!(
            "set \"{DATA_DIR_ENV_VAR}={}\"",
            data_dir.display()
        )));
        assert!(contents.contains("agentz-server.exe\" start"));
    }
}
