//! A client's copy of the projects from before, resumed (`Request::ResubscribeSession` with
//! `projects`): the session's snapshot brings only the threads that changed since, rather
//! than every thread (12 KB of the web harness's 39 KB snapshot). Each update sent
//! (`Event::Projects`) carries the revision it brings clients to, and the server logs which
//! threads each changed; a copy from this run of the server (its `epoch`) whose revision is
//! still logged resumes.

use std::collections::VecDeque;

use agentz_protocol::{ProjectsRevision, Response, SessionSnapshot};
use anyhow::Result;
use collections::HashSet;
use projects::{ProjectsSnapshot, ProjectsUpdate, ThreadId};

use super::thread_copies::random_id;
use super::{ClientId, Server};

impl Server {
    /// The session's snapshot for `client` (`SubscribeSession`, or `ResubscribeSession` with
    /// the registry and projects it has).
    pub(super) fn session_snapshot(
        &mut self,
        client: ClientId,
        known_registry: Option<u64>,
        known_projects: Option<ProjectsRevision>,
    ) -> Result<Response> {
        // The other subscribers catch up first, so what's sent from now on is a change
        // from the snapshot this one gets.
        self.broadcast_projects();
        let client = self.client(client)?;
        let first = !client.subscribed_to_session;
        client.subscribed_to_session = true;
        // An app opened: what wasn't read lately is read now, then every 5 minutes.
        if first {
            self.refresh_usage();
            // Read only while an app shows them, so they're read now.
            self.refresh_favicons();
            self.refresh_terminal_folders();
        }
        self.refresh_storage();
        let (projects, projects_revision, projects_thread_ids) = self.projects_log.snapshot_for(
            &self.projects_sent,
            self.projects_revision_sent,
            known_projects,
        );
        let mut snapshot = SessionSnapshot {
            projects,
            projects_revision,
            projects_thread_ids,
            registry: Some(self.registry_snapshot())
                .filter(|registry| known_registry != Some(registry.content_hash())),
            agent_settings: self.agent_settings.all().clone(),
            accounts: self.accounts.all().clone(),
            skills: self.skills.clone(),
            instructions: self.instructions.clone(),
            instructions_warnings: self.instructions_warnings.clone(),
            mcp_servers: self.mcp_servers.clone(),
            machine_icon: self.machine_icon.clone(),
            title_generation: self.title_generation.clone(),
            storage: self.storage.clone(),
            artifacts: self.artifacts_snapshot(),
            https_exit: self.network.exit_listens(),
            model_preferences: self.model_preferences.clone(),
            acp_v2: self.acp_v2,
            prompt_suggestions: self.prompt_suggestions,
            continue_after_restarts: self.restarts.enabled,
            approve_in_bypass: self.approve_in_bypass,
            native_subagents: self.native_subagents,
            subthread_limit: self.subthread_limit,
            auto_archive_days: self.auto_archive_days,
            design_settings: self.artifacts.design_settings().clone(),
            always_allowed_tools: self.always_allowed_tools.clone(),
            unreadable_files: self.unreadable_files.clone(),
        };
        snapshot.withhold(&self.stand_ins);
        Ok(Response::Session(snapshot))
    }
}

/// How many updates' changed threads are kept: hours of an idle machine's, minutes of a
/// busy one's.
const LOGGED_UPDATES: usize = 512;

/// Which threads each update since `base` changed.
pub(super) struct ProjectsLog {
    epoch: u64,
    /// The revision before the first logged update.
    base: u64,
    updates: VecDeque<(u64, Vec<ThreadId>)>,
}

impl ProjectsLog {
    pub(super) fn new(revision: u64) -> Self {
        Self {
            epoch: random_id(),
            base: revision,
            updates: VecDeque::new(),
        }
    }

    /// Notes `update`, about to go, as bringing clients to `revision`.
    pub(super) fn note(&mut self, update: &mut ProjectsUpdate, revision: u64) {
        update.revision = revision;
        let changed = update
            .changed
            .threads
            .iter()
            .map(|thread| thread.id)
            .collect();
        self.updates.push_back((revision, changed));
        if self.updates.len() > LOGGED_UPDATES
            && let Some((dropped, _)) = self.updates.pop_front()
        {
            self.base = dropped;
        }
    }

    /// The projects as a client gets them: what changed since its copy at `known` when that
    /// can be told (with every thread's id), else all of them.
    pub(super) fn snapshot_for(
        &self,
        current: &ProjectsSnapshot,
        revision: u64,
        known: Option<ProjectsRevision>,
    ) -> (ProjectsSnapshot, ProjectsRevision, Option<Vec<ThreadId>>) {
        let now = ProjectsRevision {
            epoch: self.epoch,
            revision,
        };
        let Some(changed) = known.and_then(|known| self.changed_since(known, revision)) else {
            return (current.clone(), now, None);
        };
        let snapshot = ProjectsSnapshot {
            threads: current
                .threads
                .iter()
                .filter(|thread| changed.contains(&thread.id))
                .cloned()
                .collect(),
            ..current.without_threads()
        };
        let thread_ids = current.threads.iter().map(|thread| thread.id).collect();
        (snapshot, now, Some(thread_ids))
    }

    fn changed_since(&self, known: ProjectsRevision, revision: u64) -> Option<HashSet<ThreadId>> {
        if known.epoch != self.epoch || known.revision < self.base || known.revision > revision {
            return None;
        }
        Some(
            self.updates
                .iter()
                .filter(|(update_revision, _)| *update_revision > known.revision)
                .flat_map(|(_, changed)| changed.iter().copied())
                .collect(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn snapshot(threads: &[(u64, &str)]) -> ProjectsSnapshot {
        ProjectsSnapshot {
            threads: threads
                .iter()
                .map(|(id, title)| {
                    serde_json::from_value(serde_json::json!({
                        "id": id,
                        "project_id": 1,
                        "title": title,
                    }))
                    .expect("a thread")
                })
                .collect(),
            ..ProjectsSnapshot::default()
        }
    }

    #[test]
    fn a_copy_gets_the_threads_changed_since() {
        let first = snapshot(&[(1, "One"), (2, "Two")]);
        let mut log = ProjectsLog::new(3);
        let (_, at_first, _) = log.snapshot_for(&first, 3, None);

        let second = snapshot(&[(1, "One"), (2, "Two, renamed"), (3, "Three")]);
        let mut update = first.update_to(&second);
        log.note(&mut update, 5);
        assert_eq!(update.revision, 5);

        let (resumed, now, ids) = log.snapshot_for(&second, 5, Some(at_first));
        assert_eq!(now.revision, 5);
        assert_eq!(ids, Some(vec![ThreadId(1), ThreadId(2), ThreadId(3)]));
        let titles: Vec<&str> = resumed.threads.iter().map(|t| t.title.as_str()).collect();
        assert_eq!(titles, ["Two, renamed", "Three"]);
        let mut copy = first;
        copy.apply(ProjectsUpdate {
            changed: resumed,
            thread_ids: ids.unwrap_or_default(),
            revision: now.revision,
        });
        assert_eq!(copy, second);

        // Up to date: nothing to send but the ids.
        let (resumed, _, ids) = log.snapshot_for(&second, 5, Some(now));
        assert!(resumed.threads.is_empty());
        assert!(ids.is_some());
    }

    #[test]
    fn a_copy_from_another_run_or_too_old_gets_everything() {
        let current = snapshot(&[(1, "One")]);
        let log = ProjectsLog::new(10);
        let other_run = ProjectsRevision {
            epoch: log.epoch.wrapping_add(1),
            revision: 10,
        };
        let (_, _, ids) = log.snapshot_for(&current, 10, Some(other_run));
        assert_eq!(ids, None);
        let too_old = ProjectsRevision {
            epoch: log.epoch,
            revision: 9,
        };
        let (whole, _, ids) = log.snapshot_for(&current, 10, Some(too_old));
        assert_eq!(ids, None);
        assert_eq!(whole, current);
    }
}
