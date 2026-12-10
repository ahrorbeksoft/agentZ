//! Whether agents use their own subagents for same-agent work they split off by themselves
//! (`Request::SetNativeSubagents`, t3code's `nativeSubagents`), on by default. Off, every
//! subagent is a subthread. The setting is the app's; the server keeps its own copy so agents
//! started while the app is closed are told it. It changes what agents are told: the
//! instructions their sessions' prompts bring ([`crate::orchestration_instructions`]), the
//! `agentz` MCP server's, and `delegate_task`'s description.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use agent_thread::AgentThread;
use anyhow::Result;
use projects::ThreadId;

use super::Server;
use crate::agent_settings::{read_json, write_json};
use crate::orchestration_instructions::prompt_instructions;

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
        let given_tools: HashSet<ThreadId> = self.tool_sessions.values().copied().collect();
        for thread_id in given_tools {
            if let Some(thread) = self.threads.get_mut(&thread_id) {
                give_instructions(thread, native_subagents);
            }
        }
        Ok(())
    }
}

/// Has the thread's sessions told how to use agentZ's tools, for a thread whose agent has
/// them.
pub(super) fn give_instructions(thread: &mut AgentThread, native_subagents: bool) {
    thread.set_instructions(Some(prompt_instructions(native_subagents)));
}
