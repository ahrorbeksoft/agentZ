//! Whether agents on this machine use their own subagents for same-agent work they split off
//! by themselves (`Request::SetNativeSubagents`, t3code's `nativeSubagents`), on by default.
//! Off, every subagent is a subthread. Kept in `native-subagents.json`. It changes what agents
//! are told: the instructions their sessions' prompts bring
//! ([`crate::orchestration_instructions`]), the `agentz` MCP server's, and `agentz_subthread_start`'s
//! description.

use std::path::{Path, PathBuf};

use agentz_protocol::Event;

use anyhow::Result;

use super::Server;
use crate::agent_settings::{read_json, write_json};

fn path(data_dir: &Path) -> PathBuf {
    data_dir.join("native-subagents.json")
}

pub(crate) fn load(data_dir: &Path) -> Result<bool> {
    Ok(read_json::<bool>(&path(data_dir))?.unwrap_or(true))
}

impl Server {
    pub(super) fn set_native_subagents(&mut self, native_subagents: bool) -> Result<()> {
        if native_subagents == self.native_subagents {
            return Ok(());
        }
        write_json(&path(&self.data_dir), &native_subagents)?;
        self.native_subagents = native_subagents;
        // Each session hears of the change with its next prompt.
        self.refresh_thread_instructions();
        self.broadcast(Event::NativeSubagents(native_subagents));
        Ok(())
    }
}
