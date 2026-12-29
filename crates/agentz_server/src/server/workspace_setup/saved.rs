//! The first messages waiting for their workspace, in `workspace-setups.json` in the data
//! directory: until its agent has it, nothing else keeps such a message. The next server shows
//! each in its thread as a setup that failed, and the user retries it. It doesn't go on by
//! itself: that would run git in the user's repository unasked.
//!
//! A handoff has two servers at once. The one before keeps the file until it lets go; the one
//! taking over reads it as it starts, and again once the file is its own.

use std::path::{Path, PathBuf};

use agentz_protocol::ConnectionId;
use agentz_protocol::workspace::{SetupStepKind, SetupStepState};
use collections::HashMap;
use projects::{Saver, ThreadId, load_state};

use super::SetupRun;
use crate::server::Server;

fn path(data_dir: &Path) -> PathBuf {
    data_dir.join("workspace-setups.json")
}

pub(in crate::server) struct SavedSetups {
    saver: Option<Saver<Vec<(ThreadId, SetupRun)>>>,
    /// This server owns the file: one taking over writes nothing until the one before let go.
    active: bool,
}

impl SavedSetups {
    pub(in crate::server) fn new(data_dir: &Path) -> Self {
        Self {
            saver: Some(Saver::new(path(data_dir), "workspace-setups-saver")),
            active: false,
        }
    }

    /// Written at once rather than after a pause: a crash while git runs must find it.
    fn save(&self, setups: &HashMap<ThreadId, SetupRun>) {
        if !self.active {
            return;
        }
        if let Some(saver) = &self.saver {
            let mut setups: Vec<(ThreadId, SetupRun)> = setups
                .iter()
                .map(|(thread_id, run)| (*thread_id, run.clone()))
                .collect();
            setups.sort_by_key(|(thread_id, _)| *thread_id);
            saver.save_now(setups);
        }
    }

    pub(in crate::server) fn flush(&self) {
        if let Some(saver) = &self.saver {
            saver.flush();
        }
    }

    /// Another server owns the file now.
    #[cfg(unix)]
    pub(in crate::server) fn stop_saving(&mut self) {
        if let Some(saver) = self.saver.take() {
            saver.discard();
        }
    }
}

impl SetupRun {
    /// The server that made the workspace is gone, and what it ran with it.
    fn interrupted_by_restart(&mut self) {
        // What failed or was stopped says why, and noted what it left.
        if self.setup.is_failed() {
            return;
        }
        // The copy counts as done while its commands run, but there's no workspace without them.
        let is_copied =
            self.setup.steps.iter().any(|step| {
                step.kind == SetupStepKind::CheckOut && step.state == SetupStepState::Done
            });
        if is_copied && self.made.is_none() {
            self.setup.undo_copy();
            self.checkout_interrupted = true;
        }
        self.checkout_interrupted |= self.setup.is_copying();
        if let Some(step) = self
            .setup
            .steps
            .iter_mut()
            .find(|step| step.state != SetupStepState::Done)
        {
            step.state = SetupStepState::Failed;
        }
        self.setup.error = Some(format!(
            "agentZ's server restarted while the {} was being made",
            self.setup.kind.label().to_lowercase()
        ));
    }
}

impl Server {
    pub(super) fn save_workspace_setups(&self) {
        self.saved_workspace_setups.save(&self.workspace_setups);
    }

    /// Takes in what the server before left waiting, as failed setups.
    pub(in crate::server) fn load_workspace_setups(&mut self) {
        let saved: Vec<(ThreadId, SetupRun)> = load_state(&path(&self.data_dir)).state;
        // Read after the start gathered the other files that couldn't be.
        self.unreadable_files
            .extend(projects::take_unreadable(&self.data_dir));
        self.workspace_setups = saved
            .into_iter()
            .filter(|(thread_id, _)| self.projects.thread(*thread_id).is_some())
            .map(|(thread_id, mut run)| {
                run.interrupted_by_restart();
                (thread_id, run)
            })
            .collect();
    }

    /// The file is this server's from now on.
    pub(in crate::server) fn take_over_workspace_setups(&mut self) {
        // A step that ended while the server before handed over is in its last write alone.
        self.load_workspace_setups();
        self.saved_workspace_setups.active = true;
        let waiting: Vec<(ThreadId, bool)> = self
            .workspace_setups
            .iter()
            .map(|(thread_id, run)| (*thread_id, run.remake.is_some()))
            .collect();
        for (thread_id, is_remake) in waiting {
            // A crash can come before the thread itself was saved as sent, and drafts are swept.
            self.projects.set_draft(thread_id, false);
            self.draft_due.remove(&thread_id);
            let setup = self.workspace_setup(thread_id);
            if let Some(thread) = self.threads.get_mut(&thread_id) {
                thread.set_workspace_setup(setup);
                self.thread_changed(ConnectionId::Thread(thread_id));
            } else if !is_remake {
                // The draft's session never had a message, so an agent has nothing to load.
                self.projects.forget_thread_session(thread_id);
            }
        }
    }
}
