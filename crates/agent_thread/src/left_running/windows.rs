//! On Windows an agent's job object holds everything it started and ends with it, so there's
//! nothing to look for once it's gone.

use crate::AgentThread;

impl AgentThread {
    /// Whether the agent started the process `pid`. Unknown here: its job ends what it started.
    pub fn started(&self, _pid: u32) -> bool {
        false
    }

    /// Whether anything the agent started since its first message still runs. Unknown here,
    /// so it's taken to.
    pub fn left_commands_running(&self) -> bool {
        true
    }
}
