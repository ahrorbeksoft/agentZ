//! How many delegated tasks a thread runs at once (`Request::SetSubthreadLimit`). One more
//! isn't started: the agent delegating it is told what runs (`tools/delegation.rs`). `None` is
//! no limit. Kept in `subthread-limit.json`.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Weak};

use agentz_protocol::{DEFAULT_SUBTHREAD_LIMIT, Event};
use anyhow::Result;

use projects::ThreadId;

use super::Server;
use crate::agent_settings::{read_json, write_json};

fn path(data_dir: &Path) -> PathBuf {
    data_dir.join("subthread-limit.json")
}

/// The saved limit: a number, or `null` for no limit; the default when nothing is saved.
pub(crate) fn load(data_dir: &Path) -> Result<Option<u32>> {
    Ok(read_json::<Option<u32>>(&path(data_dir))?
        .unwrap_or(Some(DEFAULT_SUBTHREAD_LIMIT))
        .map(|limit| limit.max(1)))
}

/// A task's place under its parent's limit from when it's let start until its subthread is
/// there, which can take a while: its worktree is made first, or another machine starts it.
/// Calls made meanwhile count it. Dropping it gives the place back, also when the task failed
/// to start.
pub(super) type StartingTask = Arc<()>;

/// The tasks being started, by their parent.
pub(super) type StartingTasks = Vec<(ThreadId, Weak<()>)>;

impl Server {
    pub(super) fn set_subthread_limit(&mut self, limit: Option<u32>) -> Result<()> {
        let limit = limit.map(|limit| limit.max(1));
        if limit == self.subthread_limit {
            return Ok(());
        }
        write_json(&path(&self.data_dir), &limit)?;
        self.subthread_limit = limit;
        self.broadcast(Event::SubthreadLimit(limit));
        Ok(())
    }

    /// A place for one more task of the parent's, or the limit that leaves no room for it.
    pub(super) fn place_under_limit(&mut self, parent: ThreadId) -> Result<StartingTask, u32> {
        self.starting_tasks
            .retain(|(_, starting)| starting.strong_count() > 0);
        if let Some(limit) = self.subthread_limit
            && self.running_tasks(parent).len() + self.starting_tasks(parent) >= limit as usize
        {
            return Err(limit);
        }
        let place = StartingTask::default();
        self.starting_tasks.push((parent, Arc::downgrade(&place)));
        Ok(place)
    }

    /// The parent's tasks that count toward the limit: those agentZ started, here or on
    /// another machine, that haven't ended.
    pub(super) fn running_tasks(&self, parent: ThreadId) -> Vec<&projects::Thread> {
        self.projects
            .subthreads(parent)
            .into_iter()
            .filter(|thread| {
                thread
                    .task
                    .as_ref()
                    .is_some_and(|task| task.outcome.is_none() && !task.is_agents_own())
            })
            .collect()
    }

    /// How many of the parent's tasks have a place and no subthread yet.
    pub(super) fn starting_tasks(&self, parent: ThreadId) -> usize {
        self.starting_tasks
            .iter()
            .filter(|(starting, place)| *starting == parent && place.strong_count() > 0)
            .count()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A saved number keeps loading, `null` is no limit, and nothing saved is the default.
    #[test]
    fn the_saved_limit_loads() -> Result<()> {
        let data_dir = tempfile::tempdir()?;
        assert_eq!(load(data_dir.path())?, Some(DEFAULT_SUBTHREAD_LIMIT));
        std::fs::write(path(data_dir.path()), "8")?;
        assert_eq!(load(data_dir.path())?, Some(8));
        std::fs::write(path(data_dir.path()), "null")?;
        assert_eq!(load(data_dir.path())?, None);
        Ok(())
    }
}
