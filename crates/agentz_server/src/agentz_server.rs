//! The agentZ server: it owns the projects, the agent registry, agent settings and the agents
//! themselves, so threads keep working while no app is connected (herdr's model). Clients talk
//! to it in [`agentz_protocol`] over any byte stream.
//!
//! One task owns all the state. Client requests and the results of background work arrive on
//! its channel; after each batch it sends subscribers what changed.

mod accounts;
mod agent_resume;
mod agent_settings;
mod artifacts;
mod bare_connection;
pub mod browser;
mod checkpoints;
pub mod claude_steering;
mod cloning;
mod command_tree;
mod connection;
mod continuations;
mod detect;
mod directories;
mod editors;
mod exit_route;
mod favicons;
mod folder_git;
mod folder_links;
mod git;
mod git_actions;
#[cfg(unix)]
pub mod handoff;
mod keep_awake;
mod local_servers;
mod login_callback;
mod mac_permissions;
mod machine_kind;
mod machine_load;
mod mcp_auth;
pub(crate) mod mcp_proxy;
mod mcp_servers;
pub mod mcp_tools;
mod message_search;
mod moves;
mod network;
pub mod orchestration_instructions;
mod pages;
pub mod previous_binary;
mod proxy_connect;
mod repositories;
pub mod restart_update;
mod secret_files;
pub mod self_update;
mod server;
#[cfg(unix)]
pub mod service;
#[cfg(windows)]
#[path = "service_windows.rs"]
pub mod service;
mod service_shared;
mod skills;
mod storage;
mod system_open;
mod terminal_programs;
mod terminals;
mod title_generation;
mod transcripts;
mod usage_history;
#[cfg(windows)]
mod windows_processes;
#[cfg(windows)]
pub mod windows_spawn;
mod workspace_shells;
mod workspaces;

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use agentz_protocol::agents::AgentId;
use agentz_protocol::{MachineInfo, PROTOCOL_VERSION, ServerWelcome};
use anyhow::{Context as _, Result};
use futures::channel::mpsc;
use gpui_shared_string::SharedString;
use http_client::HttpClient;
use registry::{AgentCommand, ShellEnvironmentReady};
use serde::{Deserialize, Serialize};
use tokio::io::{AsyncRead, AsyncWrite};
#[cfg(unix)]
use util::ResultExt as _;

pub use accounts::{
    AgentDescription, KeyLogin, LoggedIn, LoginCheck, Reader, ReaderCommand, StatusCommand,
};
pub use agent_settings::AgentSettingsStore;
pub use keep_awake::KeepAwakeCommand;

use crate::server::{Input, Server};

pub struct ServerConfig {
    /// Holds the projects, agent settings and installed agents.
    pub data_dir: PathBuf,
    pub version: String,
    pub http_client: Arc<dyn HttpClient>,
    /// Where the server reads releases to update itself ([`releases::releases_url`]).
    pub releases_url: String,
    /// The machine's app, which an update to a newer release installs too.
    pub machine_app: self_update::MachineApp,
    pub shell_environment_ready: ShellEnvironmentReady,
    /// Agents started from a fixed command rather than from the registry.
    pub custom_agents: BTreeMap<AgentId, CustomAgent>,
    /// How agents reach the agent-control tools. `None` leaves them out.
    pub agent_control: Option<AgentControl>,
    /// Agents' login pages go to the clients ([`browser`]), which needs `agent_control`.
    pub hands_pages_to_clients: bool,
    /// The shell terminals run, and run commands with (`-c`). `None` is the user's login
    /// shell, which tests avoid since it reads the user's own setup.
    pub terminal_shell: Option<String>,
    /// The home whose `.claude` and `.codex` hold the sessions of agent CLIs run in terminals,
    /// where their environment doesn't name those folders ([`agent_resume`]). `None` is the
    /// user's home, which tests avoid.
    pub agent_cli_home: Option<PathBuf>,
    /// The `PATH` the CLIs that write thread titles are looked for on and run with. `None` is
    /// the server's own.
    pub title_generation_path: Option<std::ffi::OsString>,
    /// The commands that keep the machine awake while agents work, tried in order
    /// ([`KeepAwakeCommand::system`]). Empty lets it sleep.
    pub keep_awake: Vec<KeepAwakeCommand>,
    /// Whether Update Server restarts the server when it can't hand off: its binary's `run`
    /// starts the new one ([`restart_update`]). A server run in-process, with nothing to start
    /// another, fails to hand off instead.
    pub restarts_to_update: bool,
    /// The socket clients connect to, handed with the terminals to a newer server
    /// ([`agentz_protocol::Request::HandOff`]). `None` can't hand off.
    #[cfg(unix)]
    pub listener: Option<std::os::fd::RawFd>,
    /// The terminals the server before this one handed over.
    #[cfg(unix)]
    pub handed_over: Option<handoff::HandedOver>,
}

/// What agents are given to manage threads: the `agentz` MCP server in every session, and the
/// environment for the CLI.
#[derive(Clone, Debug)]
pub struct AgentControl {
    /// The `agentz-server` binary, run as `mcp-bridge` and `call`.
    pub executable: PathBuf,
    /// The socket the bridge and the CLI connect to.
    pub socket: PathBuf,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct CustomAgent {
    pub name: SharedString,
    pub command: AgentCommand,
    /// What the agent said it is (ACP's `agentInfo`) when it was last saved from Settings.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub info: Option<agent_client_protocol::v1::schema::Implementation>,
    /// How it keeps an account in a folder of agentZ's, if it can have several.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub accounts: Option<AgentDescription>,
}

/// A running server. Cloning it is cheap.
#[derive(Clone)]
pub struct ServerHandle {
    runtime: tokio::runtime::Handle,
    /// The actor's inbox — tests send `Input::Run` on it to drive internals directly.
    pub(crate) inputs: mpsc::UnboundedSender<Input>,
    welcome: Arc<ServerWelcome>,
    next_client_id: Arc<AtomicU64>,
    stopped: tokio::sync::watch::Receiver<bool>,
    handed_off: Arc<AtomicBool>,
    restart: restart_update::RestartSlot,
    /// Locked while a stopped server's clients stay connected ([`Self::hold_clients`]).
    clients_held: Arc<tokio::sync::Mutex<()>>,
    update: Arc<self_update::UpdateContext>,
    /// Where a launcher running the server notes itself ([`service::running_launcher`]).
    #[cfg(unix)]
    data_dir: PathBuf,
}

/// Reads `agents/custom.json`: agent ids, each with a `name` and a `command` (`path`, `args`,
/// `env`), and optionally how it keeps `accounts` ([`AgentDescription`]).
pub fn load_custom_agents(data_dir: &Path) -> Result<BTreeMap<AgentId, CustomAgent>> {
    let path = custom_agents_path(data_dir);
    match std::fs::read(&path) {
        Ok(bytes) => {
            serde_json::from_slice(&bytes).with_context(|| format!("parsing {}", path.display()))
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(BTreeMap::new()),
        Err(error) => Err(error).with_context(|| format!("reading {}", path.display())),
    }
}

fn custom_agents_path(data_dir: &Path) -> PathBuf {
    data_dir.join("agents").join("custom.json")
}

/// The variables in the server's environment that put an agent in one of its accounts' folders,
/// inherited from an account's agent that started this server
/// ([`accounts::inherited_account_variables`]). The server drops them as it starts.
pub fn inherited_account_variables(
    data_dir: &Path,
    custom_agents: &BTreeMap<AgentId, CustomAgent>,
) -> BTreeSet<String> {
    let descriptions: Vec<AgentDescription> = accounts::BUILT_IN_DESCRIPTIONS
        .into_iter()
        .filter_map(accounts::built_in_description)
        .chain(
            custom_agents
                .values()
                .filter_map(|agent| agent.accounts.clone()),
        )
        .collect();
    accounts::inherited_account_variables(data_dir, &descriptions, |variable| {
        std::env::var_os(variable)
    })
}

/// The hash the SSH installer wrote beside this binary. Read at start, because a newer
/// install replaces the file while this server keeps running.
fn installed_build() -> Option<String> {
    let executable = std::env::current_exe().ok()?;
    let hash = std::fs::read_to_string(executable.with_file_name("agentz-server.sha256")).ok()?;
    Some(hash.trim().to_string()).filter(|hash| !hash.is_empty())
}

/// When this binary was last modified, read at start for the same reason.
fn binary_modified() -> Option<u64> {
    let modified = std::fs::metadata(std::env::current_exe().ok()?)
        .ok()?
        .modified()
        .ok()?;
    let since_epoch = modified.duration_since(std::time::UNIX_EPOCH).ok()?;
    u64::try_from(since_epoch.as_millis()).ok()
}

/// Starts the server on the runtime.
pub fn start(runtime: tokio::runtime::Handle, config: ServerConfig) -> Result<ServerHandle> {
    #[cfg(unix)]
    util::increase_open_file_limit().log_err();
    let machine = machine_info(&config.data_dir)?;
    // Without it, Update Server restarts the server ([`restart_update`]).
    #[cfg(unix)]
    let can_hand_off = config.listener.is_some()
        && config.agent_control.is_some()
        && !restart_update::hand_off_disabled();
    #[cfg(not(unix))]
    let can_hand_off = false;
    let welcome = ServerWelcome {
        protocol_version: PROTOCOL_VERSION,
        server_version: config.version.clone(),
        machine,
        pid: std::process::id(),
        capabilities: vec![
            agentz_protocol::CAPABILITY_THREAD_DIFF.to_string(),
            agentz_protocol::CAPABILITY_WORKSPACES.to_string(),
            agentz_protocol::CAPABILITY_TERMINALS.to_string(),
            agentz_protocol::CAPABILITY_BROWSE_DIRECTORIES.to_string(),
            agentz_protocol::CAPABILITY_RELAY.to_string(),
            agentz_protocol::CAPABILITY_MACHINE_ICON.to_string(),
            agentz_protocol::CAPABILITY_IMPORT_SESSIONS.to_string(),
            agentz_protocol::CAPABILITY_USAGE_STATS.to_string(),
        ]
        .into_iter()
        .chain(can_hand_off.then(|| agentz_protocol::CAPABILITY_HAND_OFF.to_string()))
        .collect(),
        build: installed_build(),
        binary_modified: binary_modified(),
        executable: std::env::current_exe()
            .ok()
            .map(|executable| dunce::canonicalize(&executable).unwrap_or(executable)),
        service: false,
        error: None,
    };
    let update = Arc::new(self_update::UpdateContext {
        http_client: config.http_client.clone(),
        releases_url: config.releases_url.clone(),
        version: config.version.clone(),
        executable: config
            .agent_control
            .as_ref()
            .map(|control| control.executable.clone()),
        machine_app: config.machine_app.clone(),
    });
    // The machine's app follows the server to its version, however it got here.
    runtime.spawn({
        let update = update.clone();
        async move { self_update::bring_machine_app_along(&update).await }
    });
    let data_dir = config.data_dir.clone();
    let (inputs, inbox) = mpsc::unbounded();
    let (stopped_sender, stopped) = tokio::sync::watch::channel(false);
    let handed_off = Arc::new(AtomicBool::new(false));
    let next_client_id = Arc::new(AtomicU64::new(1));
    let network = network::Network::new(&data_dir, runtime.clone(), inputs.clone());
    let server = {
        // The stores spawn their background work onto the runtime as they're created.
        let _guard = runtime.enter();
        Server::new(
            runtime.clone(),
            config,
            welcome.machine.clone(),
            inputs.clone(),
            next_client_id.clone(),
            handed_off.clone(),
            network.clone(),
        )?
    };
    let restart = server.restart_slot();
    let clients_held = Arc::new(tokio::sync::Mutex::new(()));
    runtime.spawn({
        let clients_held = clients_held.clone();
        async move {
            let clients = server.run(inbox).await;
            stopped_sender.send_replace(true);
            let _let_go = clients_held.lock().await;
            drop(clients);
        }
    });
    let handle = ServerHandle {
        runtime,
        inputs,
        welcome: Arc::new(welcome),
        next_client_id,
        stopped,
        handed_off,
        restart,
        clients_held,
        update,
        #[cfg(unix)]
        data_dir,
    };
    network.start(handle.clone());
    Ok(handle)
}

impl ServerHandle {
    pub fn machine(&self) -> &MachineInfo {
        &self.welcome.machine
    }

    /// The agentZ version the server runs.
    pub fn version(&self) -> &str {
        &self.welcome.server_version
    }

    /// Serves one client on the stream until either side closes it.
    pub fn serve(&self, stream: impl AsyncRead + AsyncWrite + Send + 'static) {
        self.runtime
            .spawn(self.serve_until(stream, std::future::pending()));
    }

    /// Serves one client on the stream until either side closes it or `until` resolves.
    pub fn serve_until(
        &self,
        stream: impl AsyncRead + AsyncWrite + Send + 'static,
        until: impl Future<Output = ()> + Send + 'static,
    ) -> impl Future<Output = ()> + Send + 'static {
        self.serve_client_until(stream, false, until).1
    }

    /// [`Self::serve_until`], with the id the client is served as, for what the network
    /// keeps of its connection (`network/account_access.rs`). `from_network`: the client
    /// came over the network, so it's on another computer than this one.
    pub(crate) fn serve_client_until(
        &self,
        stream: impl AsyncRead + AsyncWrite + Send + 'static,
        from_network: bool,
        until: impl Future<Output = ()> + Send + 'static,
    ) -> (server::ClientId, impl Future<Output = ()> + Send + 'static) {
        let client = self.next_client_id.fetch_add(1, Ordering::Relaxed);
        let welcome = ServerWelcome {
            // Read for each client: a launcher may adopt a server that's running.
            #[cfg(unix)]
            service: service::running_launcher(&self.data_dir).is_some(),
            ..ServerWelcome::clone(&self.welcome)
        };
        let inputs = self.inputs.clone();
        let update = self.update.clone();
        let serving = async move {
            if let Err(error) =
                connection::serve(stream, client, from_network, welcome, inputs, update, until)
                    .await
            {
                log::warn!("client {client}: {error:#}");
            }
        };
        (client, serving)
    }

    /// Stops the agents, saves, and ends the server.
    pub fn shut_down(&self) {
        self.inputs.unbounded_send(Input::Shutdown).ok();
    }

    /// The server before let go of the agents it handed over: what the handoff cut short is
    /// continued now (`Server::continue_after_restart`).
    pub fn taken_over(&self) {
        self.inputs
            .unbounded_send(Input::Run(Box::new(Server::continue_after_restart)))
            .ok();
    }

    /// Keeps the clients connected once the server has stopped, until what this returns is
    /// dropped. A client that's cut off connects again at once: whoever listens for clients
    /// stops listening first, or it reaches this server again, which hangs up on it as it
    /// exits, and the machine looks offline.
    pub fn hold_clients(&self) -> Result<impl Send + use<>> {
        self.clients_held
            .clone()
            .try_lock_owned()
            .context("the clients are held already")
    }

    /// Whether the server stopped because it handed its terminals and socket to a newer one,
    /// which listens on the socket now.
    pub fn handed_off(&self) -> bool {
        self.handed_off.load(Ordering::Acquire)
    }

    /// The restart the server stopped for, to update a server that can't hand off: the
    /// binary's `run` starts the new server once this one has let go of its socket
    /// ([`restart_update`]).
    pub fn take_restart(&self) -> Option<restart_update::Restart> {
        self.restart.lock().ok()?.take()
    }

    /// Runs `run` on the server, between its inputs, and returns what it returned.
    #[cfg(test)]
    pub(crate) async fn on_server<T: Send + 'static>(
        &self,
        run: impl FnOnce(&mut server::Server) -> T + Send + 'static,
    ) -> T {
        let (sender, receiver) = futures::channel::oneshot::channel();
        let input = Input::Run(Box::new(move |server: &mut server::Server| {
            sender.send(run(server)).ok();
        }));
        self.inputs
            .unbounded_send(input)
            .expect("the server is running");
        receiver.await.expect("the server ran it")
    }

    /// Resolves once the server has shut down.
    pub async fn stopped(&self) {
        let mut stopped = self.stopped.clone();
        if stopped.wait_for(|stopped| *stopped).await.is_err() {
            log::error!("the server ended without saying so");
        }
    }
}

/// Identifies this machine to clients, however they reach it.
fn machine_info(data_dir: &Path) -> Result<MachineInfo> {
    let id_path = data_dir.join("machine-id");
    let id = match std::fs::read_to_string(&id_path) {
        Ok(id) if !id.trim().is_empty() => id.trim().to_string(),
        Ok(_) => write_machine_id(&id_path)?,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => write_machine_id(&id_path)?,
        Err(error) => {
            return Err(error).with_context(|| format!("reading {}", id_path.display()));
        }
    };
    Ok(MachineInfo {
        id,
        hostname: hostname(),
        os: std::env::consts::OS.to_string(),
        arch: std::env::consts::ARCH.to_string(),
    })
}

fn write_machine_id(path: &Path) -> Result<String> {
    let id = uuid::Uuid::new_v4().to_string();
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .with_context(|| format!("creating {}", parent.display()))?;
    }
    std::fs::write(path, &id).with_context(|| format!("writing {}", path.display()))?;
    Ok(id)
}

fn hostname() -> String {
    #[cfg(unix)]
    match nix::unistd::gethostname() {
        Ok(name) => return name.to_string_lossy().into_owned(),
        Err(error) => log::error!("failed to read the hostname: {error}"),
    }
    std::env::var("COMPUTERNAME").unwrap_or_default()
}

#[cfg(test)]
mod tests;
