//! The activity log: what agents changed through the setup catalog and what connected apps did,
//! newest last, kept in
//! `activity.jsonl` in the server's data directory (at most [`CAP`] entries, ordered writes
//! like the other stores). Each entry says what changed and where in Settings it shows
//! ([`SettingsPlace`]); raw arguments and credentials are never logged.

use std::path::PathBuf;
use std::time::SystemTime;

use agentz_protocol::setup::{Activity, SettingsPlace};
use projects::{ConnectedAppId, OrderedWrites, ThreadId};
use util::ResultExt as _;

use super::Server;

/// The most entries kept.
const CAP: usize = 2000;

pub(in crate::server) struct Activities {
    entries: Vec<Activity>,
    path: PathBuf,
    writes: OrderedWrites,
    next_id: u64,
    /// `send_changes` tells the session's clients of a new entry.
    pub(in crate::server) changed: bool,
}

impl Activities {
    /// Reads `path`, dropping what's unreadable and everything over [`CAP`].
    pub(in crate::server) fn load(path: PathBuf) -> Self {
        let mut entries: Vec<Activity> = std::fs::read_to_string(&path)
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
        let next_id = entries.last().map_or(1, |entry| entry.id + 1);
        Self {
            entries,
            path,
            writes: OrderedWrites::default(),
            next_id,
            changed: false,
        }
    }

    /// The entries after `since`, newest last.
    pub(in crate::server) fn since(&self, since: Option<u64>) -> Vec<Activity> {
        self.entries
            .iter()
            .filter(|entry| since.is_none_or(|since| entry.id > since))
            .cloned()
            .collect()
    }
}

/// What a logged change was, for [`Server::log_activity`].
pub(in crate::server) struct Change {
    /// The thread that made it, or that a connected app did it to.
    pub thread_id: Option<ThreadId>,
    /// The connected app that did it.
    pub app: Option<ConnectedAppId>,
    pub tool: &'static str,
    pub summary: String,
    /// The user confirmed it in a card first.
    pub allowed: bool,
    pub machine: String,
    pub place: Option<SettingsPlace>,
}

impl Server {
    /// Logs a change and queues its file write, answering its id.
    pub(in crate::server) fn log_activity(&mut self, change: Change) -> u64 {
        let (thread_title, agent) = self
            .projects
            .threads()
            .iter()
            .find(|thread| Some(thread.id) == change.thread_id)
            // An app's summary names the thread where it may: a new one's title is what the
            // app typed, and a terminal's the command it runs.
            .filter(|_| change.app.is_none())
            .map(|thread| {
                (
                    thread.title.clone(),
                    thread.agent_id.clone().unwrap_or_default(),
                )
            })
            .unwrap_or_default();
        let app = change
            .app
            .and_then(|app| self.projects.connected_app(app))
            .map(str::to_string);
        let id = self.activities.next_id;
        self.activities.next_id += 1;
        self.activities.entries.push(Activity {
            id,
            at: SystemTime::now(),
            thread_id: change.thread_id,
            thread_title,
            agent,
            app,
            tool: change.tool.to_string(),
            summary: change.summary,
            allowed: change.allowed,
            machine: change.machine,
            place: change.place,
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
    fn persist_activities(&mut self) {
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
