//! How many delegated tasks a thread runs at once (`Request::SetSubthreadLimit`); more wait
//! their turn ([`projects::Task::queued`]). `None` is no limit: every task starts at once. The
//! setting is the app's; the server keeps its own copy so tasks delegated while the app is
//! closed keep to it.

use std::path::{Path, PathBuf};

use agentz_protocol::DEFAULT_SUBTHREAD_LIMIT;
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

impl Server {
    pub(super) fn set_subthread_limit(&mut self, limit: Option<u32>) -> Result<()> {
        let limit = limit.map(|limit| limit.max(1));
        if limit == self.subthread_limit {
            return Ok(());
        }
        write_json(&path(&self.data_dir), &limit)?;
        self.subthread_limit = limit;
        // A higher limit lets queued tasks start now.
        self.start_queued_tasks();
        Ok(())
    }

    /// The parent runs as many tasks as the limit allows, so another waits its turn.
    pub(super) fn at_subthread_limit(&self, parent: ThreadId) -> bool {
        self.subthread_limit
            .is_some_and(|limit| self.running_tasks(parent) >= limit as usize)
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
