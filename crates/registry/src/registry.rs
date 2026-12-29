//! The ACP agent registry: fetching the list of available agents, installing them, and
//! building the command that launches an installed agent.
//!
//! Ported from Zed's `project::agent_registry_store` and the registry parts of
//! `project::agent_server_store`, without Zed's settings and fs layers. npx agents run with
//! the system's Node.js, or one downloaded for them ([`node_runtime`]).
//!
//! Plain Rust on tokio, so the server can own it. Background work reports back as
//! [`RegistryMessage`]s, which the store's owner passes to [`AgentRegistryStore::handle`].

pub mod download;
mod index;
mod install;
mod install_record;
mod node_runtime;
#[cfg(test)]
mod tests;

use std::future::Future;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use anyhow::{Context as _, Result, anyhow};
use collections::{HashMap, HashSet};
use futures::channel::{mpsc, oneshot};
use futures::future::{BoxFuture, FutureExt as _, Shared};
use gpui_shared_string::SharedString;
use http_client::HttpClient;
use tokio::task::JoinSet;
use util::ResultExt as _;

use crate::index::{RegistryIndex, build_registry_agents, fetch_registry_index};
use crate::install::{
    agent_command, binary_agent_dir, install_agent, npx_agent_dir, scan_installed_versions,
    scan_installed_versions_in_background,
};
use crate::node_runtime::NodeRuntime;
// `node_runtime` downloads Node.js with these, from the crate root.
use crate::index::fetch_url_body;
use crate::install::remove_other_versions;

pub use crate::index::agent_icon;

pub use agentz_protocol::agents::{
    AgentCommand, AgentIcon, AgentId, AgentListing, IconId, InstallState, RegistryAgentMetadata,
    RegistrySnapshot,
};

const REGISTRY_URL: &str = "https://cdn.agentclientprotocol.com/registry/v1/latest/registry.json";
const REFRESH_THROTTLE_DURATION: Duration = Duration::from_secs(60 * 60);
// Bounds the whole request including the body; the HTTP client only has a connect timeout.
const REGISTRY_FETCH_TIMEOUT: Duration = Duration::from_secs(30);
const REGISTRY_ICON_FETCH_TIMEOUT: Duration = Duration::from_secs(10);
const NPX_DIR_NAME: &str = "npx";

#[derive(Clone, Debug)]
pub struct RegistryBinaryAgent {
    pub metadata: RegistryAgentMetadata,
    pub icon: Option<AgentIcon>,
    pub targets: HashMap<String, RegistryTargetConfig>,
    pub supports_current_platform: bool,
}

#[derive(Clone, Debug)]
pub struct RegistryNpxAgent {
    pub metadata: RegistryAgentMetadata,
    pub icon: Option<AgentIcon>,
    pub package: SharedString,
    pub args: Vec<String>,
    pub env: HashMap<String, String>,
}

#[derive(Clone, Debug)]
pub enum RegistryAgent {
    Binary(RegistryBinaryAgent),
    Npx(RegistryNpxAgent),
}

impl RegistryAgent {
    pub fn metadata(&self) -> &RegistryAgentMetadata {
        match self {
            RegistryAgent::Binary(agent) => &agent.metadata,
            RegistryAgent::Npx(agent) => &agent.metadata,
        }
    }

    pub fn id(&self) -> &AgentId {
        &self.metadata().id
    }

    pub fn name(&self) -> &SharedString {
        &self.metadata().name
    }

    pub fn description(&self) -> &SharedString {
        &self.metadata().description
    }

    pub fn version(&self) -> &SharedString {
        &self.metadata().version
    }

    pub fn icon(&self) -> Option<&AgentIcon> {
        match self {
            RegistryAgent::Binary(agent) => agent.icon.as_ref(),
            RegistryAgent::Npx(agent) => agent.icon.as_ref(),
        }
    }

    pub fn supports_current_platform(&self) -> bool {
        match self {
            RegistryAgent::Binary(agent) => agent.supports_current_platform,
            RegistryAgent::Npx(_) => true,
        }
    }
}

#[derive(Clone, Debug)]
pub struct RegistryTargetConfig {
    pub archive: String,
    pub cmd: String,
    pub args: Vec<String>,
    pub sha256: Option<String>,
    pub env: HashMap<String, String>,
}

/// Resolves once the user's login-shell environment (and with it `PATH`) has been loaded, so
/// `npm` and `node` can be found when the app was started from Finder.
pub type ShellEnvironmentReady = Shared<BoxFuture<'static, ()>>;

/// Resolves to the command that starts an agent.
pub type CommandFuture = BoxFuture<'static, Result<AgentCommand>>;

/// The result of background work, for [`AgentRegistryStore::handle`].
pub struct RegistryMessage(MessageKind);

pub type RegistryInbox = mpsc::UnboundedReceiver<RegistryMessage>;

enum MessageKind {
    CacheLoaded(Result<(Option<Vec<RegistryAgent>>, HashMap<AgentId, SharedString>)>),
    Refreshed {
        agents: Result<Vec<RegistryAgent>>,
        installed_versions: HashMap<AgentId, SharedString>,
    },
    Installed {
        id: AgentId,
        result: Result<()>,
        installed_versions: HashMap<AgentId, SharedString>,
    },
    Uninstalled(HashMap<AgentId, SharedString>),
}

pub struct AgentRegistryStore {
    runtime: tokio::runtime::Handle,
    http_client: Arc<dyn HttpClient>,
    shell_environment_ready: ShellEnvironmentReady,
    registry_dir: PathBuf,
    node_runtime: NodeRuntime,
    agents: Vec<RegistryAgent>,
    installed_versions: HashMap<AgentId, SharedString>,
    /// Set once the installed agents have been scanned, which may come before the agent list.
    knows_installed: bool,
    installing: HashSet<AgentId>,
    install_errors: HashMap<AgentId, SharedString>,
    is_fetching: bool,
    fetch_error: Option<SharedString>,
    last_refresh: Option<Instant>,
    /// Set once the agent list is known, from the cache or the network.
    has_loaded: bool,
    loaded_waiters: Vec<(AgentId, oneshot::Sender<CommandFuture>)>,
    messages: mpsc::UnboundedSender<RegistryMessage>,
    /// Dropping the store cancels its background work.
    tasks: JoinSet<()>,
}

impl AgentRegistryStore {
    /// Creates the store and starts loading the cached registry. Pass what arrives on the
    /// returned inbox to [`Self::handle`]. Node.js is downloaded into `node_dir` when an npm
    /// agent needs it and the machine has none.
    pub fn new(
        runtime: tokio::runtime::Handle,
        http_client: Arc<dyn HttpClient>,
        shell_environment_ready: ShellEnvironmentReady,
        registry_dir: PathBuf,
        node_dir: PathBuf,
    ) -> (Self, RegistryInbox) {
        let (messages, inbox) = mpsc::unbounded();
        let node_runtime = NodeRuntime::new(node_dir, http_client.clone());
        let mut store = Self {
            runtime,
            http_client,
            shell_environment_ready,
            registry_dir,
            node_runtime,
            agents: Vec::new(),
            installed_versions: HashMap::default(),
            knows_installed: false,
            installing: HashSet::default(),
            install_errors: HashMap::default(),
            is_fetching: false,
            fetch_error: None,
            last_refresh: None,
            has_loaded: false,
            loaded_waiters: Vec::new(),
            messages,
            tasks: JoinSet::new(),
        };
        store.load_cached_registry();
        (store, inbox)
    }

    pub fn agents(&self) -> &[RegistryAgent] {
        &self.agents
    }

    pub fn agent(&self, id: &AgentId) -> Option<&RegistryAgent> {
        self.agents.iter().find(|agent| agent.id() == id)
    }

    pub fn is_fetching(&self) -> bool {
        self.is_fetching
    }

    pub fn icon(&self, id: &IconId) -> Option<&AgentIcon> {
        self.agents
            .iter()
            .filter_map(RegistryAgent::icon)
            .find(|icon| &icon.id == id)
    }

    pub fn fetch_error(&self) -> Option<SharedString> {
        self.fetch_error.clone()
    }

    /// Whether [`Self::install_state`] knows which agents are installed yet: until then, every
    /// agent reads as not installed.
    pub fn knows_installed(&self) -> bool {
        self.knows_installed
    }

    pub fn install_state(&self, id: &AgentId) -> InstallState {
        let is_installing = self.installing.contains(id);
        if let Some(version) = self.installed_versions.get(id) {
            let update_available = self.has_update(id, version);
            return InstallState::Installed {
                version: version.clone(),
                update_available,
                is_updating: is_installing,
                update_error: self
                    .install_errors
                    .get(id)
                    .filter(|_| update_available)
                    .cloned(),
            };
        }
        if is_installing {
            return InstallState::Installing;
        }
        if let Some(error) = self.install_errors.get(id) {
            return InstallState::Failed(error.clone());
        }
        InstallState::NotInstalled
    }

    fn has_update(&self, id: &AgentId, installed_version: &SharedString) -> bool {
        self.agent(id)
            .is_some_and(|agent| agent.version() != installed_version)
    }

    /// The registry as clients see it.
    pub fn snapshot(&self) -> RegistrySnapshot {
        RegistrySnapshot {
            agents: self
                .agents
                .iter()
                .map(|agent| AgentListing {
                    metadata: agent.metadata().clone(),
                    supports_current_platform: agent.supports_current_platform(),
                    install_state: self.install_state(agent.id()),
                    custom_command: None,
                    accounts: None,
                })
                .collect(),
            is_fetching: self.is_fetching,
            fetch_error: self.fetch_error.clone(),
        }
    }

    /// Fetches the latest registry from the network and updates the cache.
    pub fn refresh(&mut self) {
        if self.is_fetching {
            return;
        }
        self.fetch(false);
    }

    /// Deletes the cached list and icons, and fetches them again at once, so agents keep their
    /// icons. The agents installed stay.
    pub fn clear_cache(&mut self) {
        self.fetch(true);
    }

    fn fetch(&mut self, clear_cache: bool) {
        self.is_fetching = true;
        self.fetch_error = None;
        self.last_refresh = Some(Instant::now());

        let http_client = self.http_client.clone();
        let registry_dir = self.registry_dir.clone();
        let cache_paths = self.cache_paths();
        self.spawn(async move {
            if clear_cache {
                tokio::task::spawn_blocking(move || {
                    for path in cache_paths {
                        let removed = if path.is_dir() {
                            std::fs::remove_dir_all(&path)
                        } else {
                            std::fs::remove_file(&path)
                        };
                        match removed {
                            Err(error) if error.kind() != std::io::ErrorKind::NotFound => {
                                log::error!("removing {}: {error}", path.display())
                            }
                            _ => {}
                        }
                    }
                })
                .await
                .log_err();
            }
            let agents = match fetch_registry_index(http_client.clone()).await {
                Ok(data) => {
                    build_registry_agents(
                        http_client,
                        registry_dir.clone(),
                        data.index,
                        Some(data.raw_body),
                    )
                    .await
                }
                Err(error) => {
                    log::error!("failed to fetch the ACP registry: {error:#}");
                    Err(error)
                }
            };
            let installed_versions = scan_installed_versions_in_background(registry_dir).await;
            MessageKind::Refreshed {
                agents,
                installed_versions,
            }
        });
    }

    /// Refreshes at most once an hour.
    pub fn refresh_if_stale(&mut self) {
        let should_refresh = self
            .last_refresh
            .map(|last| last.elapsed() >= REFRESH_THROTTLE_DURATION)
            .unwrap_or(true);
        if should_refresh {
            self.refresh();
        }
    }

    /// Installs (or updates to) the registry's current version of the agent.
    pub fn install(&mut self, id: &AgentId) {
        if self.installing.contains(id) {
            return;
        }
        let Some(agent) = self.agent(id).cloned() else {
            return;
        };
        self.install_errors.remove(id);
        self.installing.insert(id.clone());

        let http_client = self.http_client.clone();
        let registry_dir = self.registry_dir.clone();
        let shell_environment_ready = self.shell_environment_ready.clone();
        let node_runtime = self.node_runtime.clone();
        let id = id.clone();
        self.spawn(async move {
            shell_environment_ready.await;
            let result =
                install_agent(&agent, &registry_dir, http_client.as_ref(), &node_runtime).await;
            let installed_versions = scan_installed_versions_in_background(registry_dir).await;
            MessageKind::Installed {
                id,
                result,
                installed_versions,
            }
        });
    }

    /// Deletes an installed agent's files.
    pub fn uninstall(&mut self, id: &AgentId) {
        if self.installing.contains(id) || !self.installed_versions.contains_key(id) {
            return;
        }
        let registry_dir = self.registry_dir.clone();
        let folders = self.agent_folders(id);
        self.spawn(async move {
            let installed_versions = tokio::task::spawn_blocking(move || {
                for dir in folders {
                    if dir.exists() {
                        std::fs::remove_dir_all(&dir)
                            .with_context(|| format!("removing {}", dir.display()))
                            .log_err();
                    }
                }
                scan_installed_versions(&registry_dir)
            })
            .await
            .unwrap_or_default();
            MessageKind::Uninstalled(installed_versions)
        });
    }

    /// The agents installed now.
    pub fn installed(&self) -> impl Iterator<Item = &AgentId> {
        self.installed_versions.keys()
    }

    /// Where an installed agent's files are: a binary agent's in `<id>/<version>`, an npm
    /// agent's in `npx/<id>`.
    pub fn agent_folders(&self, id: &AgentId) -> [PathBuf; 2] {
        [
            binary_agent_dir(&self.registry_dir, id),
            npx_agent_dir(&self.registry_dir, id),
        ]
    }

    /// The cached list of agents and their icons.
    pub fn cache_paths(&self) -> [PathBuf; 2] {
        [
            self.registry_dir.join("registry.json"),
            self.registry_dir.join("icons"),
        ]
    }

    /// Where Node.js is downloaded when the machine has none new enough.
    pub fn node_dir(&self) -> &Path {
        self.node_runtime.dir()
    }

    /// An npm package, which runs on Node.js.
    pub fn is_npm_agent(&self, id: &AgentId) -> bool {
        matches!(self.agent(id), Some(RegistryAgent::Npx(_)))
    }

    /// Whether npm agents run on the downloaded Node.js rather than the machine's own.
    pub fn uses_downloaded_node(&self) -> bool {
        self.node_runtime.uses_download()
    }

    /// Deletes the downloaded Node.js. The next npm agent to start or install downloads it
    /// again.
    pub fn delete_downloaded_node(&self) -> BoxFuture<'static, Result<()>> {
        let node_runtime = self.node_runtime.clone();
        async move { node_runtime.delete_download().await }.boxed()
    }

    /// Builds the command that starts an installed agent.
    pub fn command(&self, id: &AgentId) -> CommandFuture {
        let Some(agent) = self.agent(id).cloned() else {
            return futures::future::ready(Err(anyhow!("agent {id} is not in the registry")))
                .boxed();
        };
        let Some(installed_version) = self.installed_versions.get(id).cloned() else {
            return futures::future::ready(Err(anyhow!("agent {id} is not installed"))).boxed();
        };
        let registry_dir = self.registry_dir.clone();
        let shell_environment_ready = self.shell_environment_ready.clone();
        let node_runtime = self.node_runtime.clone();
        async move {
            shell_environment_ready.await;
            agent_command(&agent, &installed_version, &registry_dir, &node_runtime).await
        }
        .boxed()
    }

    /// Like [`Self::command`], but waits until the agent list has loaded, so threads opened
    /// right after launch can still find their agent.
    pub fn command_when_loaded(&mut self, id: &AgentId) -> CommandFuture {
        if self.has_loaded {
            return self.command(id);
        }
        let (sender, receiver) = oneshot::channel();
        self.loaded_waiters.push((id.clone(), sender));
        async move {
            let command = receiver
                .await
                .map_err(|_| anyhow!("the agent registry closed before loading"))?;
            command.await
        }
        .boxed()
    }

    /// Applies the result of background work.
    pub fn handle(&mut self, message: RegistryMessage) {
        match message.0 {
            MessageKind::CacheLoaded(Err(error)) => {
                log::error!("failed to load the cached registry: {error:#}")
            }
            MessageKind::CacheLoaded(Ok((agents, installed_versions))) => {
                // A network refresh may have finished first; its list is newer.
                if let Some(agents) = agents
                    && self.agents.is_empty()
                {
                    self.agents = agents;
                }
                self.set_installed_versions(installed_versions);
                if !self.agents.is_empty() {
                    self.mark_loaded();
                }
            }
            MessageKind::Refreshed {
                agents,
                installed_versions,
            } => {
                self.is_fetching = false;
                match agents {
                    Ok(agents) => {
                        self.agents = agents;
                        self.fetch_error = None;
                    }
                    Err(error) => {
                        self.fetch_error = Some(SharedString::from(format!("{error:#}")));
                    }
                }
                self.set_installed_versions(installed_versions);
                self.mark_loaded();
            }
            MessageKind::Installed {
                id,
                result,
                installed_versions,
            } => {
                self.installing.remove(&id);
                self.set_installed_versions(installed_versions);
                // After the scan, which clears the errors of what's installed and current.
                if let Err(error) = result {
                    log::error!("failed to install agent {id}: {error:#}");
                    self.install_errors
                        .insert(id, SharedString::from(format!("{error:#}")));
                }
            }
            MessageKind::Uninstalled(installed_versions) => {
                // A failed update's error goes with the agent.
                self.install_errors.retain(|id, _| {
                    installed_versions.contains_key(id) || !self.installed_versions.contains_key(id)
                });
                self.set_installed_versions(installed_versions)
            }
        }
    }

    fn spawn(&mut self, work: impl Future<Output = MessageKind> + Send + 'static) {
        while self.tasks.try_join_next().is_some() {}
        let messages = self.messages.clone();
        self.tasks.spawn_on(
            async move {
                let message = work.await;
                messages.unbounded_send(RegistryMessage(message)).ok();
            },
            &self.runtime,
        );
    }

    fn mark_loaded(&mut self) {
        self.has_loaded = true;
        for (id, waiter) in std::mem::take(&mut self.loaded_waiters) {
            waiter.send(self.command(&id)).ok();
        }
    }

    fn set_installed_versions(&mut self, installed_versions: HashMap<AgentId, SharedString>) {
        // An installed agent keeps the error of an update that failed, until it's up to date.
        let settled: Vec<AgentId> = self
            .install_errors
            .keys()
            .filter(|id| {
                installed_versions.get(*id).is_some_and(|version| {
                    !self.installed_versions.contains_key(*id) || !self.has_update(id, version)
                })
            })
            .cloned()
            .collect();
        for id in settled {
            self.install_errors.remove(&id);
        }
        self.installed_versions = installed_versions;
        self.knows_installed = true;
    }

    fn load_cached_registry(&mut self) {
        let http_client = self.http_client.clone();
        let registry_dir = self.registry_dir.clone();
        self.spawn(async move {
            let result = async {
                let (bytes, installed_versions) = {
                    let registry_dir = registry_dir.clone();
                    tokio::task::spawn_blocking(move || {
                        let cache_path = registry_dir.join("registry.json");
                        let bytes = match std::fs::read(&cache_path) {
                            Ok(bytes) => Some(bytes),
                            Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
                            Err(error) => {
                                log::error!("reading {}: {error}", cache_path.display());
                                None
                            }
                        };
                        (bytes, scan_installed_versions(&registry_dir))
                    })
                    .await?
                };
                let agents = match bytes {
                    Some(bytes) => {
                        let index: RegistryIndex =
                            serde_json::from_slice(&bytes).context("parsing cached registry")?;
                        Some(build_registry_agents(http_client, registry_dir, index, None).await?)
                    }
                    None => None,
                };
                anyhow::Ok((agents, installed_versions))
            }
            .await;
            MessageKind::CacheLoaded(result)
        });
    }
}
