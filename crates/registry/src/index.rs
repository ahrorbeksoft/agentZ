//! Fetching the registry's index and the agents' icons, and reading the index into agents for
//! this platform.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use agentz_protocol::agents::{AgentIcon, AgentId, IconId, RegistryAgentMetadata};
use anyhow::{Context as _, Result, anyhow, bail};
use collections::HashMap;
use futures::AsyncReadExt as _;
use futures::future::join_all;
use http_client::{AsyncBody, HttpClient, StatusCode};
use serde::Deserialize;
use sha2::{Digest as _, Sha256};
use util::ResultExt as _;

use crate::install::sanitize_path_component;
use crate::{
    REGISTRY_FETCH_TIMEOUT, REGISTRY_ICON_FETCH_TIMEOUT, REGISTRY_URL, RegistryAgent,
    RegistryBinaryAgent, RegistryNpxAgent, RegistryTargetConfig,
};

pub(super) struct RegistryFetchResult {
    pub(super) index: RegistryIndex,
    pub(super) raw_body: Vec<u8>,
}

pub(super) async fn fetch_registry_index(
    http_client: Arc<dyn HttpClient>,
) -> Result<RegistryFetchResult> {
    let (status, body) = fetch_url_body(http_client, REGISTRY_URL, REGISTRY_FETCH_TIMEOUT)
        .await
        .context("fetching ACP registry")?;

    if !status.is_success() {
        let text = String::from_utf8_lossy(body.as_slice());
        bail!(
            "registry status error {}, response: {text:?}",
            status.as_u16()
        );
    }

    let index: RegistryIndex = serde_json::from_slice(&body).context("parsing ACP registry")?;
    Ok(RegistryFetchResult {
        index,
        raw_body: body,
    })
}

/// Turns the registry index into agents, caching the index and downloading missing icons
/// when `raw_body` (a freshly fetched index) is given.
pub(super) async fn build_registry_agents(
    http_client: Arc<dyn HttpClient>,
    registry_dir: PathBuf,
    index: RegistryIndex,
    raw_body: Option<Vec<u8>>,
) -> Result<Vec<RegistryAgent>> {
    let icons_dir = registry_dir.join("icons");
    let update_cache = raw_body.is_some();
    if let Some(raw_body) = raw_body {
        let registry_dir = registry_dir.clone();
        tokio::task::spawn_blocking(move || {
            std::fs::create_dir_all(registry_dir.join("icons"))
                .with_context(|| format!("creating {}", registry_dir.display()))?;
            std::fs::write(registry_dir.join("registry.json"), raw_body)
                .context("writing registry cache")
        })
        .await??;
    }

    let icons = join_all(index.agents.iter().map(|entry| {
        let http_client = http_client.clone();
        let icons_dir = icons_dir.clone();
        async move {
            resolve_icon(entry, &icons_dir, update_cache, http_client)
                .await
                .log_err()
                .flatten()
        }
    }))
    .await;

    Ok(registry_agents_from_index(index, icons))
}

pub(super) fn registry_agents_from_index(
    index: RegistryIndex,
    icons: Vec<Option<AgentIcon>>,
) -> Vec<RegistryAgent> {
    let current_platform = current_platform_key();
    let mut agents = Vec::new();
    for (entry, icon) in index.agents.into_iter().zip(icons) {
        let metadata = RegistryAgentMetadata {
            id: AgentId::new(entry.id),
            name: entry.name.into(),
            description: entry.description.into(),
            version: entry.version.into(),
            repository: entry.repository.map(Into::into),
            website: entry.website.map(Into::into),
            license_url: entry.license_url.map(Into::into),
            icon: icon.as_ref().map(|icon| icon.id.clone()),
        };

        let binary_agent = entry.distribution.binary.as_ref().and_then(|binary| {
            if binary.is_empty() {
                return None;
            }

            let mut targets = HashMap::default();
            for (platform, target) in binary.iter() {
                targets.insert(
                    platform.clone(),
                    RegistryTargetConfig {
                        archive: target.archive.clone(),
                        cmd: target.cmd.clone(),
                        args: target.args.clone(),
                        sha256: target.sha256.clone(),
                        env: target.env.clone(),
                    },
                );
            }

            let supports_current_platform =
                current_platform.is_some_and(|platform| targets.contains_key(platform));

            Some(RegistryBinaryAgent {
                metadata: metadata.clone(),
                icon: icon.clone(),
                targets,
                supports_current_platform,
            })
        });

        let npx_agent = entry.distribution.npx.as_ref().map(|npx| RegistryNpxAgent {
            metadata: metadata.clone(),
            icon: icon.clone(),
            package: npx.package.clone().into(),
            args: npx.args.clone(),
            env: npx.env.clone(),
        });

        let agent = match (binary_agent, npx_agent) {
            (Some(binary_agent), Some(npx_agent)) => {
                if binary_agent.supports_current_platform {
                    RegistryAgent::Binary(binary_agent)
                } else {
                    RegistryAgent::Npx(npx_agent)
                }
            }
            (Some(binary_agent), None) => RegistryAgent::Binary(binary_agent),
            (None, Some(npx_agent)) => RegistryAgent::Npx(npx_agent),
            (None, None) => continue,
        };

        agents.push(agent);
    }
    agents
}

/// The agent's icon, downloaded into `icons_dir` once.
async fn resolve_icon(
    entry: &RegistryEntry,
    icons_dir: &Path,
    update_cache: bool,
    http_client: Arc<dyn HttpClient>,
) -> Result<Option<AgentIcon>> {
    let Some(icon_url) = resolve_icon_url(entry) else {
        return Ok(None);
    };

    let icon_path = icons_dir.join(format!("{}.svg", sanitize_path_component(&entry.id)));
    if update_cache && !icon_path.is_file() {
        let download = async {
            let (status, body) =
                fetch_url_body(http_client, &icon_url, REGISTRY_ICON_FETCH_TIMEOUT).await?;
            if !status.is_success() {
                bail!("icon status error {}", status.as_u16());
            }
            std::fs::write(&icon_path, &body)
                .with_context(|| format!("writing {}", icon_path.display()))
        };
        if let Err(error) = download.await {
            log::warn!(
                "failed to download ACP registry icon for {}: {error:#}",
                entry.id
            );
        }
    }

    if !icon_path.is_file() {
        return Ok(None);
    }
    let svg = std::fs::read_to_string(&icon_path)
        .with_context(|| format!("reading {}", icon_path.display()))?;
    Ok(Some(agent_icon(svg)))
}

pub(super) async fn fetch_url_body(
    http_client: Arc<dyn HttpClient>,
    url: &str,
    timeout: Duration,
) -> Result<(StatusCode, Vec<u8>)> {
    let request = async {
        let mut response = http_client
            .get(url, AsyncBody::default(), true)
            .await
            .with_context(|| format!("requesting {url}"))?;

        let status = response.status();
        let mut body = Vec::new();
        response
            .body_mut()
            .read_to_end(&mut body)
            .await
            .with_context(|| format!("reading response from {url}"))?;

        Ok((status, body))
    };
    tokio::time::timeout(timeout, request).await.map_err(|_| {
        anyhow!(
            "timed out after {}s while fetching {url}",
            timeout.as_secs()
        )
    })?
}

/// The icon with its id, a hash of the SVG, so machines that have the same icon name it alike.
pub fn agent_icon(svg: String) -> AgentIcon {
    let hash = Sha256::digest(svg.as_bytes());
    AgentIcon {
        id: IconId(hex::encode(hash).into()),
        svg: svg.into(),
    }
}

fn resolve_icon_url(entry: &RegistryEntry) -> Option<String> {
    let icon = entry.icon.as_ref()?;
    if icon.starts_with("https://") || icon.starts_with("http://") {
        return Some(icon.to_string());
    }

    let relative_icon = icon.trim_start_matches("./");
    Some(format!(
        "https://raw.githubusercontent.com/agentclientprotocol/registry/main/{}/{relative_icon}",
        entry.id
    ))
}

pub(super) fn current_platform_key() -> Option<&'static str> {
    Some(match (std::env::consts::OS, std::env::consts::ARCH) {
        ("macos", "aarch64") => "darwin-aarch64",
        ("macos", "x86_64") => "darwin-x86_64",
        ("linux", "aarch64") => "linux-aarch64",
        ("linux", "x86_64") => "linux-x86_64",
        ("windows", "aarch64") => "windows-aarch64",
        ("windows", "x86_64") => "windows-x86_64",
        _ => return None,
    })
}

#[derive(Deserialize)]
pub(super) struct RegistryIndex {
    pub(super) agents: Vec<RegistryEntry>,
}

#[derive(Deserialize)]
pub(super) struct RegistryEntry {
    id: String,
    name: String,
    version: String,
    description: String,
    #[serde(default)]
    repository: Option<String>,
    #[serde(default)]
    website: Option<String>,
    #[serde(default)]
    license_url: Option<String>,
    #[serde(default)]
    icon: Option<String>,
    distribution: RegistryDistribution,
}

#[derive(Deserialize)]
struct RegistryDistribution {
    #[serde(default)]
    binary: Option<HashMap<String, RegistryBinaryTarget>>,
    #[serde(default)]
    npx: Option<RegistryNpxDistribution>,
}

#[derive(Deserialize)]
struct RegistryBinaryTarget {
    archive: String,
    cmd: String,
    #[serde(default)]
    args: Vec<String>,
    #[serde(default)]
    sha256: Option<String>,
    #[serde(default)]
    env: HashMap<String, String>,
}

#[derive(Deserialize)]
struct RegistryNpxDistribution {
    package: String,
    #[serde(default)]
    args: Vec<String>,
    #[serde(default)]
    env: HashMap<String, String>,
}
