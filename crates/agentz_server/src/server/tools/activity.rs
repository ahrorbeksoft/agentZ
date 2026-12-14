//! The activity log: what agents changed through the setup catalog, newest last, kept in
//! `activity.jsonl` in the server's data directory (at most [`CAP`] entries, ordered writes
//! like the other stores). Every logged change may carry the catalog call that takes it
//! back, kept privately in the file — [`Request::UndoActivity`] and `agentz_activity_undo`
//! run it, subject to that call's own tier. Raw arguments and credentials are never logged.

use std::path::PathBuf;
use std::time::SystemTime;

use agentz_protocol::setup::Activity;
use projects::OrderedWrites;
use projects::ThreadId;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use util::ResultExt as _;

use super::Server;

/// The most entries kept.
const CAP: usize = 2000;

/// A catalog call kept privately as a change's inverse, for undo.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub(in crate::server) struct InverseCall {
    pub name: String,
    #[serde(default)]
    pub arguments: Map<String, Value>,
}

/// A line of `activity.jsonl`: the public entry plus the private inverse and the undone
/// mark.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub(in crate::server) struct LoggedActivity {
    #[serde(flatten)]
    pub activity: Activity,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub inverse: Option<InverseCall>,
    /// The thing the change is about, when a later change of it should take this undo's
    /// life (a skill's name — create, delete, re-create share it).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub undo_key: Option<String>,
    #[serde(default)]
    pub undone: bool,
    /// Its undo is running — a second one waits for it. In memory only: a restart clears it.
    #[serde(skip)]
    pub pending: bool,
}

pub(in crate::server) struct Activities {
    entries: Vec<LoggedActivity>,
    path: PathBuf,
    writes: OrderedWrites,
    next_id: u64,
    /// `send_changes` tells the session's clients of a new entry or an undo.
    pub(in crate::server) changed: bool,
}

impl Activities {
    /// Reads `path`, dropping what's unreadable and everything over [`CAP`].
    pub(in crate::server) fn load(path: PathBuf) -> Self {
        let mut entries: Vec<LoggedActivity> = std::fs::read_to_string(&path)
            .ok()
            .map(|text| {
                text.lines()
                    .filter_map(|line| serde_json::from_str(line).log_err())
                    .collect()
            })
            .unwrap_or_default();
        if entries.len() > CAP {
            entries.drain(..entries.len() - CAP);
        }
        let next_id = entries.last().map_or(1, |entry| entry.activity.id + 1);
        Self {
            entries,
            path,
            writes: OrderedWrites::default(),
            next_id,
            changed: false,
        }
    }

    /// The public entries after `since`, newest last: `can_undo` reflects the kept inverse
    /// and the undone mark, so a client only offers undos that work.
    pub(in crate::server) fn since(&self, since: Option<u64>) -> Vec<Activity> {
        self.entries
            .iter()
            .filter(|entry| since.is_none_or(|since| entry.activity.id > since))
            .map(|entry| {
                let mut activity = entry.activity.clone();
                activity.can_undo = entry.inverse.is_some() && !entry.undone;
                activity
            })
            .collect()
    }

    /// The kept record `id` is, for undo.
    pub(in crate::server) fn find(&self, id: u64) -> Option<&LoggedActivity> {
        self.entries.iter().find(|entry| entry.activity.id == id)
    }

    /// Marks `id` undone; its `can_undo` reads false from here on.
    pub(in crate::server) fn mark_undone(&mut self, id: u64) {
        if let Some(entry) = self
            .entries
            .iter_mut()
            .find(|entry| entry.activity.id == id)
        {
            entry.undone = true;
            self.changed = true;
        }
    }

    /// Flags `id`'s undo as running (or, when it failed, free again) so it runs once.
    pub(in crate::server) fn set_pending(&mut self, id: u64, pending: bool) {
        if let Some(entry) = self
            .entries
            .iter_mut()
            .find(|entry| entry.activity.id == id)
        {
            entry.pending = pending;
        }
    }
}

impl Server {
    /// Logs a catalog change and queues its file write, answering its id. `inverse` is the
    /// catalog call that takes the change back, when it has one. `undo_key` names the
    /// thing the change is about: a previous change of it keeps no inverse — this change
    /// is newer, and undoing a superseded one would put back the wrong thing.
    pub(in crate::server) fn log_activity(
        &mut self,
        thread_id: ThreadId,
        tool: &str,
        summary: String,
        allowed: bool,
        machine: String,
        inverse: Option<InverseCall>,
        undo_key: Option<String>,
    ) -> u64 {
        if let Some(key) = &undo_key {
            // A later change of the same thing supersedes the earlier undo.
            for entry in &mut self.activities.entries {
                if entry.undo_key.as_deref() == Some(key) && entry.inverse.is_some() {
                    entry.inverse = None;
                }
            }
        }
        let (thread_title, agent) = self
            .projects
            .thread(thread_id)
            .map(|thread| {
                (
                    thread.title.clone(),
                    thread.agent_id.clone().unwrap_or_default(),
                )
            })
            .unwrap_or_default();
        let id = self.activities.next_id;
        self.activities.next_id += 1;
        self.activities.entries.push(LoggedActivity {
            activity: Activity {
                id,
                at: SystemTime::now(),
                thread_id,
                thread_title,
                agent,
                tool: tool.to_string(),
                summary,
                allowed,
                can_undo: inverse.is_some(),
                machine,
            },
            inverse,
            undo_key,
            undone: false,
            pending: false,
        });
        if self.activities.entries.len() > CAP {
            self.activities
                .entries
                .drain(..self.activities.entries.len() - CAP);
        }
        self.activities.changed = true;
        self.persist_activities();
        id
    }

    /// Writes the whole file; the newest write wins ([`OrderedWrites`]' own rule), so a
    /// stale write landing late can't resurrect an older list.
    /// Writes `activity.jsonl`; called wherever the log changed (`mark_undone`'s
    /// callers too, which have no runtime of their own).
    pub(in crate::server) fn persist_activities(&mut self) {
        let write = self.activities.writes.next();
        let path = self.activities.path.clone();
        let mut text = String::new();
        for entry in &self.activities.entries {
            match serde_json::to_string(entry) {
                Ok(line) => {
                    text.push_str(&line);
                    text.push('\n');
                }
                Err(error) => log::warn!("an activity entry didn't serialize: {error}"),
            }
        }
        self.runtime.spawn(async move {
            write
                .write(|| std::fs::write(&path, text).map_err(anyhow::Error::from))
                .log_err();
        });
    }
}
