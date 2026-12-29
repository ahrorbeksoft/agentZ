//! The activity log: what agents changed through the setup catalog and what connected apps did,
//! newest last, kept in
//! `activity.jsonl` in the server's data directory (at most [`CAP`] entries, ordered writes
//! like the other stores). Each entry says what changed and where in Settings it shows
//! ([`SettingsPlace`]); raw arguments and credentials are never logged.

use std::io::Write as _;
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
        let bytes = match std::fs::read(&path) {
            Ok(bytes) => bytes,
            Err(error) => {
                if error.kind() != std::io::ErrorKind::NotFound {
                    log::error!("reading {}: {error}", path.display());
                }
                Vec::new()
            }
        };
        // Each line on its own, so one that's damaged doesn't take the rest with it.
        let mut entries: Vec<Activity> = bytes
            .split(|byte| *byte == b'\n')
            .filter(|line| !line.is_empty())
            .filter_map(|line| serde_json::from_slice(line).log_err())
            .collect();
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
        // It waits for the disk, which the server's own threads shouldn't.
        self.runtime.spawn_blocking(move || {
            write
                .write(|| {
                    projects::write_durably(&path, &path.with_extension("jsonl.tmp"), |file| {
                        file.write_all(text.as_bytes())
                    })
                })
                .log_err();
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One damaged line, not even text, loses that change and no other.
    #[test]
    fn a_damaged_line_leaves_the_rest() {
        let temp = tempfile::tempdir().expect("temp dir");
        let path = temp.path().join("activity.jsonl");
        let line = |id| {
            serde_json::to_vec(&Activity {
                id,
                at: SystemTime::UNIX_EPOCH,
                thread_id: Some(ThreadId(1)),
                app: None,
                thread_title: String::new(),
                agent: "mock".to_string(),
                tool: "agentz_skill_create".to_string(),
                summary: "Created a skill".to_string(),
                allowed: false,
                machine: "mac".to_string(),
                place: None,
            })
            .expect("JSON")
        };
        std::fs::write(
            &path,
            [line(1), b"\xff\xfe{".to_vec(), line(3)].join(&b'\n'),
        )
        .expect("the log");
        let activities = Activities::load(path);
        let ids: Vec<u64> = activities.entries.iter().map(|entry| entry.id).collect();
        assert_eq!(ids, [1, 3]);
        assert_eq!(activities.next_id, 4);
    }
}
