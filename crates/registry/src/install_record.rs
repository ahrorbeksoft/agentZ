//! What an installed agent's files are: the registry entry they were installed from, kept
//! beside them. The registry's list is newer than the files until the agent is updated, and
//! its newest entry can name another npm package, command or arguments than theirs, or ship
//! the agent the other way (npm or a binary).

use std::path::Path;

use agentz_protocol::agents::AgentId;
use anyhow::{Context as _, Result};
use collections::HashMap;
use serde::{Deserialize, Serialize};

use crate::RegistryAgent;
use crate::install::{binary_agent_dir, bounded_npm_package_spec, current_target, npx_agent_dir};

const RECORD_FILE_NAME: &str = "agentz-install.json";

#[derive(Serialize, Deserialize)]
struct InstallRecord {
    /// The version whose files these are: a record an interrupted update left behind says
    /// nothing about the files there now.
    version: String,
    launch: Launch,
}

/// How an agent's files are started.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(super) struct Launch {
    pub(super) files: LaunchFiles,
    pub(super) args: Vec<String>,
    pub(super) env: HashMap<String, String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(super) enum LaunchFiles {
    Binary { cmd: String },
    Npx { package_name: String },
}

impl Launch {
    /// As the registry's entry says.
    pub(super) fn of(agent: &RegistryAgent) -> Result<Self> {
        Ok(match agent {
            RegistryAgent::Binary(agent) => {
                let target = current_target(agent)?;
                Self {
                    files: LaunchFiles::Binary {
                        cmd: target.cmd.clone(),
                    },
                    args: target.args.clone(),
                    env: target.env.clone(),
                }
            }
            RegistryAgent::Npx(agent) => Self {
                files: LaunchFiles::Npx {
                    package_name: bounded_npm_package_spec(&agent.package).0.to_string(),
                },
                args: agent.args.clone(),
                env: agent.env.clone(),
            },
        })
    }

    /// How to start the files that are there. The registry's entry is for them when it's the
    /// version installed, and then it can correct arguments they were installed with. Agents
    /// installed before records were kept have only the registry's.
    pub(super) fn of_installed(
        agent: &RegistryAgent,
        installed_version: &str,
        registry_dir: &Path,
    ) -> Result<Self> {
        let current = Self::of(agent);
        let Some(installed) = read(registry_dir, agent.id(), installed_version) else {
            return current;
        };
        match current {
            Ok(current)
                if &**agent.version() == installed_version && current.files == installed.files =>
            {
                Ok(current)
            }
            _ => Ok(installed),
        }
    }
}

fn read(registry_dir: &Path, id: &AgentId, installed_version: &str) -> Option<Launch> {
    [
        npx_agent_dir(registry_dir, id),
        binary_agent_dir(registry_dir, id),
    ]
    .iter()
    .find_map(|dir| {
        let record = std::fs::read(dir.join(RECORD_FILE_NAME)).ok()?;
        let record: InstallRecord = serde_json::from_slice(&record).ok()?;
        (record.version == installed_version).then_some(record.launch)
    })
}

/// Notes what was installed in `agent_dir`, once the files are there.
pub(super) fn write(agent: &RegistryAgent, version: String, agent_dir: &Path) -> Result<()> {
    let record = InstallRecord {
        version,
        launch: Launch::of(agent)?,
    };
    let path = agent_dir.join(RECORD_FILE_NAME);
    std::fs::write(&path, serde_json::to_vec_pretty(&record)?)
        .with_context(|| format!("writing {}", path.display()))
}
