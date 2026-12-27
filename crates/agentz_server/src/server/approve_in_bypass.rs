//! Whether what an agent still asks for in a mode that approves everything is allowed without the
//! user (`Request::SetApproveInBypass`), as Claude asks in Bypass permissions for the user's own
//! "ask" rules and Claude Code's safety checks. Off by default. Kept in
//! `approve-in-bypass.json`, which Claude Code's proxy reads too, to refuse the deletes its
//! check calls dangerous ([`crate::claude_steering::permissions`]).

use std::path::{Path, PathBuf};

use agentz_protocol::Event;
use anyhow::Result;

use super::Server;
use crate::agent_settings::{read_json, write_json};

pub(super) fn path(data_dir: &Path) -> PathBuf {
    data_dir.join("approve-in-bypass.json")
}

pub(crate) fn load(data_dir: &Path) -> Result<bool> {
    Ok(read_json::<bool>(&path(data_dir))?.unwrap_or(false))
}

impl Server {
    /// Running threads follow a change at once; a request already shown stays the user's.
    pub(super) fn set_approve_in_bypass(&mut self, approve: bool) -> Result<()> {
        if approve == self.approve_in_bypass {
            return Ok(());
        }
        write_json(&path(&self.data_dir), &approve)?;
        self.approve_in_bypass = approve;
        for thread in self.threads.values_mut() {
            thread.set_approves_in_bypass(approve);
        }
        self.broadcast(Event::ApproveInBypass(approve));
        Ok(())
    }
}
