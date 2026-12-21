//! The checkpoint each user message's turn started from, for an edit of the message that puts
//! the files back as they were before it (`Request::EditMessage`). Turns are numbered by
//! their order, which Revert and the agent's own turns shift, so each message's turn marks its
//! checkpoint with a ref of its own, `refs/agentz/messages/<machine>/<thread>/<entry>`, which
//! also keeps the commit after Revert drops its turn's ref.

use anyhow::Result;

use crate::git::{git, is_repository};

use super::Checkpoints;

impl Checkpoints {
    fn message_ref(&self, entry: usize) -> String {
        format!("{}/{entry}", self.message_prefix)
    }

    /// Marks the newest checkpoint, taken by the time the turn of the message at `entry`
    /// starts, as the one it started from.
    pub(super) async fn mark_message(&self, entry: usize) -> Result<()> {
        if !is_repository(&self.cwd).await {
            return Ok(());
        }
        let Some(latest) = self.latest().await? else {
            return Ok(());
        };
        git(
            &self.cwd,
            &[
                "update-ref",
                &self.message_ref(entry),
                &format!("{}^{{commit}}", self.turn_ref(latest)),
            ],
            &[],
        )
        .await?;
        Ok(())
    }

    /// The checkpoint the turn of the message at `entry` started from, if it was marked.
    async fn message_commit(&self, entry: usize) -> Result<Option<String>> {
        if !is_repository(&self.cwd).await {
            return Ok(None);
        }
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
        .await;
        Ok(commit
            .ok()
            .map(|commit| commit.trim().to_string())
            .filter(|commit| !commit.is_empty()))
    }

    /// The files that differ now, untracked ones included, from the checkpoint the message at
    /// `entry` started from, relative to the folder. None without one.
    pub(crate) async fn changed_since_message(&self, entry: usize) -> Result<Vec<String>> {
        let Some(commit) = self.message_commit(entry).await? else {
            return Ok(Vec::new());
        };
        let Some(tree) = self.snapshot_tree().await? else {
            return Ok(Vec::new());
        };
        let names = git(
            &self.cwd,
            &[
                "-c",
                "core.quotePath=false",
                "diff",
                "--name-only",
                "--no-renames",
                "-z",
                &commit,
                &tree,
            ],
            &[],
        )
        .await?;
        Ok(names
            .split('\0')
            .filter(|name| !name.is_empty())
            .map(str::to_string)
            .collect())
    }

    /// Puts the folder back as it was when the message at `entry` was sent, and drops the
    /// checkpoints taken after that one, as Revert does, with the marks of the later messages.
    pub(crate) async fn restore_message(&self, entry: usize) -> Result<()> {
        let commit = self
            .message_commit(entry)
            .await?
            .ok_or_else(|| anyhow::anyhow!("there's no checkpoint from before that message"))?;
        self.put_back(&commit).await?;
        let refs = git(
            &self.cwd,
            &[
                "for-each-ref",
                "--format=%(refname) %(objectname)",
                &format!("{}/", self.prefix),
            ],
            &[],
        )
        .await?;
        let turns: Vec<(u32, &str)> = refs
            .lines()
            .filter_map(|line| {
                let (name, object) = line.split_once(' ')?;
                Some((name.rsplit('/').next()?.parse::<u32>().ok()?, object))
            })
            .collect();
        // A Revert since may have dropped its turn's ref, and then the later ones stay.
        if let Some(restored) = turns
            .iter()
            .find(|(_, object)| *object == commit)
            .map(|(number, _)| *number)
        {
            for (number, _) in turns.iter().filter(|(number, _)| *number > restored) {
                git(
                    &self.cwd,
                    &["update-ref", "-d", &self.turn_ref(*number)],
                    &[],
                )
                .await?;
            }
            for (_, name) in self.turn_starts_after(restored).await? {
                git(&self.cwd, &["update-ref", "-d", &name], &[]).await?;
            }
        }
        self.forget_messages_from(entry).await
    }

    /// Drops the marks of the messages from `entry` on, which an edit replaced.
    pub(crate) async fn forget_messages_from(&self, entry: usize) -> Result<()> {
        if !is_repository(&self.cwd).await {
            return Ok(());
        }
        let refs = git(
            &self.cwd,
            &[
                "for-each-ref",
                "--format=%(refname)",
                &format!("{}/", self.message_prefix),
            ],
            &[],
        )
        .await?;
        for name in refs.lines() {
            let marked = name
                .rsplit('/')
                .next()
                .and_then(|entry| entry.parse::<usize>().ok());
            if marked.is_some_and(|marked| marked >= entry) {
                git(&self.cwd, &["update-ref", "-d", name], &[]).await?;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use agent_thread::TurnPoint;
    use projects::ThreadId;

    use super::*;

    /// A message's turn marks the checkpoint it started from: what changed since lists, and
    /// restoring puts the files back, drops the later turns' checkpoints and the later
    /// messages' marks.
    #[tokio::test]
    async fn messages_restore_the_checkpoint_their_turn_started_from() {
        if git(Path::new("/"), &["--version"], &[]).await.is_err() {
            return;
        }
        let dir = tempfile::tempdir().expect("a temporary directory");
        let cwd = dir.path();
        for args in [
            &["init", "-q", "-b", "main"][..],
            &["config", "user.name", "Test"],
            &["config", "user.email", "test@example.com"],
        ] {
            git(cwd, args, &[]).await.expect("git runs");
        }
        std::fs::write(cwd.join("README.md"), "one\n").expect("a file");
        git(cwd, &["add", "."], &[]).await.expect("git runs");
        git(cwd, &["commit", "-q", "-m", "first"], &[])
            .await
            .expect("git runs");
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
