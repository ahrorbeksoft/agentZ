//! Windows has no systemd or launchd service. Decision 7 B is a HKCU Run entry instead;
//! until that is installed these commands bail rather than writing an unexpected service.

use std::path::{Path, PathBuf};
use std::time::Duration;

use agentz_protocol::server_status::{Problem, ServiceManager, ServiceStatus};
use anyhow::{Context as _, Result, bail};

const VERSION: &str = env!("CARGO_PKG_VERSION");
const MAX_LOG_SIZE: u64 = 10 * 1024 * 1024;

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
        bail!("agentZ has no Windows service launcher; `agentz-server start` starts it")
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
        let data_dir = std::env::var_os("AGENTZ_DATA_DIR").map(PathBuf::from);
        Self {
            name: "agentz-server".into(),
            program,
            data_dir,
            log: paths::server_log_file(),
        }
    }

    pub fn current() -> Result<Self> {
        Ok(Self::new(current_executable()?))
    }
}

pub fn current_executable() -> Result<PathBuf> {
    let executable = std::env::current_exe().context("finding this executable")?;
    Ok(std::fs::canonicalize(&executable).unwrap_or(executable))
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

pub fn file(_definition: &ServiceDefinition) -> Result<PathBuf> {
    bail!("agentZ has no boot service on Windows yet")
}

pub fn is_installed(_definition: &ServiceDefinition) -> bool {
    false
}

pub async fn install(_definition: &ServiceDefinition) -> Result<Vec<Problem>> {
    bail!("agentZ has no boot service on Windows yet")
}

pub async fn uninstall(_definition: &ServiceDefinition) -> Result<()> {
    bail!("agentZ has no boot service on Windows yet")
}

pub async fn start(_definition: &ServiceDefinition) -> Result<()> {
    bail!("agentZ has no boot service on Windows yet")
}

pub async fn stop(_definition: &ServiceDefinition) -> Result<()> {
    bail!("agentZ has no boot service on Windows yet")
}

pub async fn restart(_definition: &ServiceDefinition) -> Result<()> {
    bail!("agentZ has no boot service on Windows yet")
}

pub async fn status(_definition: &ServiceDefinition, _data_dir: &Path) -> ServiceStatus {
    ServiceStatus {
        manager: manager(),
        installed: false,
        file: None,
        active: false,
        enabled: None,
        linger: None,
        launcher: None,
        problems: Vec::new(),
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
