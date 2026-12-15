//! The catalog tools the user lets change without asking on this machine
//! (`Request::SetAlwaysAllowedTools`, or a card's Always Allow): a call to one runs as a
//! `Runs` tool's does, still logged in Settings › Activity. Only tools that ask
//! ([`ASKING_TOOLS`]) can be, and a change relayed from another machine always asks. Kept
//! in `always-allowed-tools.json`.

use std::path::{Path, PathBuf};

use agentz_protocol::Event;
use agentz_protocol::setup::ASKING_TOOLS;
use anyhow::Result;

use super::Server;
use crate::agent_settings::{read_json, write_json};

fn path(data_dir: &Path) -> PathBuf {
    data_dir.join("always-allowed-tools.json")
}

/// The saved tools, those that still ask, in the catalog's order.
pub(crate) fn load(data_dir: &Path) -> Result<Vec<String>> {
    let saved = read_json::<Vec<String>>(&path(data_dir))?.unwrap_or_default();
    Ok(only_asking(&saved))
}

fn only_asking(tools: &[String]) -> Vec<String> {
    ASKING_TOOLS
        .iter()
        .filter(|tool| tools.iter().any(|saved| saved == *tool))
        .map(|tool| (*tool).to_string())
        .collect()
}

impl Server {
    pub(super) fn set_always_allowed_tools(&mut self, tools: Vec<String>) -> Result<()> {
        let tools = only_asking(&tools);
        if tools == self.always_allowed_tools {
            return Ok(());
        }
        write_json(&path(&self.data_dir), &tools)?;
        self.always_allowed_tools = tools.clone();
        self.broadcast(Event::AlwaysAllowedTools(tools));
        Ok(())
    }

    /// Lets `tool` change without asking from now on (a card's Always Allow).
    pub(super) fn always_allow_tool(&mut self, tool: &str) -> Result<()> {
        let mut tools = self.always_allowed_tools.clone();
        tools.push(tool.to_string());
        self.set_always_allowed_tools(tools)
    }

    pub(crate) fn always_allows(&self, tool: &str) -> bool {
        self.always_allowed_tools
            .iter()
            .any(|allowed| allowed == tool)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Only tools that ask are kept, in the catalog's order, and nothing saved is none.
    #[test]
    fn the_saved_tools_load() -> Result<()> {
        let data_dir = tempfile::tempdir()?;
        assert!(load(data_dir.path())?.is_empty());
        std::fs::write(
            path(data_dir.path()),
            r#"["agentz_workspace_remove", "agentz_thread_list", "agentz_agent_uninstall"]"#,
        )?;
        assert_eq!(
            load(data_dir.path())?,
            ["agentz_agent_uninstall", "agentz_workspace_remove"]
        );
        Ok(())
    }
}
