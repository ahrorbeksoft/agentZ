//! The checkpoint each user message's turn started from, for an edit of the message that puts
//! the files back as they were before it (`Request::EditMessage`). Turns are numbered by
//! their order, which Revert and the agent's own turns shift, so each message's turn marks its
//! checkpoint with a ref of its own, `refs/agentz/messages/<machine>/<thread>/<entry>`, which
//! also keeps the commit after Revert drops its turn's ref.

use anyhow::{Context as _, Result};

use super::Checkpoints;
use super::refs::RefChanges;
use crate::git::git;

impl Checkpoints {
    pub(super) fn message_ref(&self, entry: usize) -> String {
        format!("{}/{entry}", self.message_prefix)
    }

    /// The checkpoint the turn of the message at `entry` started from.
    pub(super) async fn message_commit(&self, entry: usize) -> Result<String> {
        let commit = git(
            &self.cwd,
            &[
                "rev-parse",
                "--verify",
                "--quiet",
                &format!("{}^{{commit}}", self.message_ref(entry)),
            ],
            &[],
        )
        .await
        .ok()
        .context("there's no checkpoint from before that message")?;
        Ok(commit.trim().to_string())
    }

    /// The files that differ now, untracked ones included, from the checkpoint the message at
    /// `entry` started from, relative to the folder. None without one.
    pub(crate) async fn changed_since_message(&self, entry: usize) -> Result<Vec<String>> {
        let Ok(commit) = self.message_commit(entry).await else {
            return Ok(Vec::new());
        };
        match self.snapshot(None).await? {
            Some(snapshot) => self.changed_files(&commit, &snapshot).await,
            None => Ok(Vec::new()),
        }
    }

    /// Whether the files can go back to the checkpoint of the message at `entry`, to ask before
    /// the agent goes back to it.
    pub(crate) async fn ensure_message_restores(&self, entry: usize) -> Result<()> {
        self.message_commit(entry).await?;
        anyhow::ensure!(
            !self.is_sparse().await,
            "a sparse checkout can't go back to a checkpoint"
        );
        Ok(())
    }

    /// Drops the marks of the messages from `entry` on, which an edit replaced.
    pub(crate) async fn forget_messages_from(&self, entry: usize) -> Result<()> {
        if self.repository().await.is_err() {
            return Ok(());
        }
        let refs = self.refs(&[&self.message_prefix]).await?;
        let mut changes = RefChanges::default();
        for reference in &refs {
            let marked = reference
                .name
                .rsplit('/')
                .next()
                .and_then(|entry| entry.parse::<usize>().ok());
            if marked.is_some_and(|marked| marked >= entry) {
                changes.delete_all(&[reference]);
            }
        }
        self.update_refs(&changes).await
    }
}

#[cfg(test)]
mod tests {
    use agent_thread::TurnPoint;
    use projects::ThreadId;

    use super::super::tests::repository;
    use super::*;

    /// A message's turn marks the checkpoint it started from: what changed since lists, and
    /// restoring puts the files back and drops the later turns' checkpoints.
    #[tokio::test]
    async fn messages_restore_the_checkpoint_their_turn_started_from() {
        let repository = repository().await;
        let cwd = repository.path();
        let checkpoints = Checkpoints::new(cwd.to_path_buf(), "machine-1", ThreadId(9));
        // The first message's turn edits README.md, the second's adds a file.
        checkpoints
            .on_turn(TurnPoint::Starting { message: Some(0) })
            .await;
        std::fs::write(cwd.join("README.md"), "two\n").expect("a file");
        checkpoints.on_turn(TurnPoint::Ended).await;
        checkpoints
            .on_turn(TurnPoint::Starting { message: Some(2) })
            .await;
        std::fs::write(cwd.join("added.txt"), "new\n").expect("a file");
        checkpoints.on_turn(TurnPoint::Ended).await;

        assert_eq!(
            checkpoints.changed_since_message(2).await.expect("listed"),
            ["added.txt"]
        );
        assert_eq!(
            checkpoints.changed_since_message(0).await.expect("listed"),
            ["README.md", "added.txt"]
        );
        assert!(
            checkpoints
                .changed_since_message(4)
                .await
                .expect("listed")
                .is_empty()
        );

        checkpoints.restore_message(2).await.expect("restored");
        assert!(!cwd.join("added.txt").exists());
        assert_eq!(
            std::fs::read_to_string(cwd.join("README.md")).expect("read"),
            "two\n"
        );
        assert_eq!(checkpoints.latest().await.expect("listed"), Some(1));
        assert!(
            checkpoints
                .changed_since_message(2)
                .await
                .expect("listed")
                .is_empty()
        );
        assert_eq!(
            checkpoints.changed_since_message(0).await.expect("listed"),
            ["README.md"]
        );
    }
}
