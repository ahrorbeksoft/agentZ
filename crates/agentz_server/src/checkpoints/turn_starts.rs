//! Where each turn started: a checkpoint taken as the turn starts, `<turn>-start` beside the
//! turn's own ref (t3code's `turnStartRef`). A turn's own diff starts there, so edits another
//! thread or the user made in the folder between turns don't count as the turn's. The
//! previous turn's end stays what Revert, Edit from Here and the whole thread's diff go by.
//!
//! Taken for every turn after the baseline, in any folder: a project's checkout is shared with
//! other threads, but so may be a worktree or pasture, and the user edits in any of them, so
//! there's no folder where the previous turn's end is surely where this one started. Turn 1
//! has none, since the baseline is taken as it starts, nor have turns from before these were
//! taken, which diff from the previous turn's end as before.
//!
//! A terminal agent's turns take none ([`Checkpoints::without_turn_starts`]): they're read from
//! its screen once it's working, and nothing holds the agent back meanwhile as an ACP prompt
//! waits for its turn's start, so such a checkpoint could take in the turn's first edits.

use anyhow::Result;

use crate::git::git;

use super::Checkpoints;

/// What a turn's start checkpoint adds to its turn's ref.
pub(super) const START_SUFFIX: &str = "-start";

impl Checkpoints {
    pub(super) fn turn_start_ref(&self, turn: u32) -> String {
        format!("{}/{turn}{START_SUFFIX}", self.prefix)
    }

    /// Takes the start checkpoint of `turn`, unless it has one already: a turn started again
    /// before its end was checkpointed (that failed) is one turn with the one before, as its
    /// end checkpoint will be, so it keeps its first start and what it did before still counts
    /// (t3code keeps it for a steer's restart).
    pub(super) async fn capture_turn_start(&self, turn: u32) -> Result<()> {
        let reference = self.turn_start_ref(turn);
        let existing = git(
            &self.cwd,
            &["for-each-ref", "--format=%(refname)", &reference],
            &[],
        )
        .await?;
        if existing.lines().any(|name| name == reference) {
            return Ok(());
        }
        // A stale start from a turn that never ended, and was reverted past, can't stand for
        // this one's.
        for (_, name) in self.turn_starts_after(turn).await? {
            git(&self.cwd, &["update-ref", "-d", &name], &[]).await?;
        }
        self.capture(&reference).await
    }

    /// The ref a diff of `turn` alone starts from: its start checkpoint, or the previous
    /// turn's end without one.
    pub(super) async fn single_turn_start(&self, turn: u32) -> Result<String> {
        let start = self.turn_start_ref(turn);
        let existing = git(
            &self.cwd,
            &["for-each-ref", "--format=%(refname)", &start],
            &[],
        )
        .await?;
        Ok(if existing.lines().any(|name| name == start) {
            start
        } else {
            self.turn_ref(turn.saturating_sub(1))
        })
    }

    /// The start checkpoints of the turns after `turn`, with their refs.
    pub(super) async fn turn_starts_after(&self, turn: u32) -> Result<Vec<(u32, String)>> {
        let refs = git(
            &self.cwd,
            &[
                "for-each-ref",
                "--format=%(refname)",
                &format!("{}/", self.prefix),
            ],
            &[],
        )
        .await?;
        Ok(refs
            .lines()
            .filter_map(|name| {
                let number = name
                    .rsplit('/')
                    .next()?
                    .strip_suffix(START_SUFFIX)?
                    .parse::<u32>()
                    .ok()?;
                (number > turn).then(|| (number, name.to_string()))
            })
            .collect())
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use agent_thread::TurnPoint;
    use agentz_protocol::diff::DiffScope;
    use projects::ThreadId;

    use super::*;

    async fn run(cwd: &Path, args: &[&str]) {
        git(cwd, args, &[]).await.expect("git runs");
    }

    fn paths(patch: &str) -> Vec<String> {
        agentz_protocol::diff::parse_patch(patch)
            .into_iter()
            .map(|file| file.path)
            .collect()
    }

    async fn diff_paths(checkpoints: &Checkpoints, scope: DiffScope) -> Vec<String> {
        paths(&checkpoints.diff(scope).await.expect("a diff").patch)
    }

    /// t3code's "keeps other threads' earlier edits out of turn diffs": what another thread
    /// wrote between two turns is in neither turn's diff, only in the whole thread's, and a
    /// revert and its undo keep it that way.
    #[tokio::test]
    async fn edits_between_turns_stay_out_of_the_next_turn() {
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
            run(cwd, args).await;
        }
        std::fs::write(cwd.join("README.md"), "one\n").expect("a file");
        run(cwd, &["add", "."]).await;
        run(cwd, &["commit", "-q", "-m", "first"]).await;
        let checkpoints = Checkpoints::new(cwd.to_path_buf(), "machine-1", ThreadId(5));

        checkpoints
            .on_turn(TurnPoint::Starting { message: None })
            .await;
        std::fs::write(cwd.join("first.txt"), "first\n").expect("a file");
        checkpoints.on_turn(TurnPoint::Ended).await;
        // Another thread in the same checkout.
        std::fs::write(cwd.join("other.txt"), "other\n").expect("a file");
        checkpoints
            .on_turn(TurnPoint::Starting { message: None })
            .await;
        std::fs::write(cwd.join("second.txt"), "second\n").expect("a file");
        checkpoints.on_turn(TurnPoint::Ended).await;

        assert_eq!(
            diff_paths(&checkpoints, DiffScope::LatestTurn).await,
            ["second.txt"]
        );
        assert_eq!(
            diff_paths(&checkpoints, DiffScope::Turn(2)).await,
            ["second.txt"]
        );
        assert_eq!(
            diff_paths(&checkpoints, DiffScope::Turn(1)).await,
            ["first.txt"]
        );
        assert_eq!(
            diff_paths(&checkpoints, DiffScope::All).await,
            ["first.txt", "other.txt", "second.txt"]
        );

        checkpoints
            .restore(DiffScope::LatestTurn)
            .await
            .expect("the revert");
        assert!(
            checkpoints
                .turn_starts_after(1)
                .await
                .expect("refs")
                .is_empty(),
            "the reverted turn's start goes with it"
        );
        checkpoints.undo_restore().await.expect("undo revert");
        assert_eq!(
            diff_paths(&checkpoints, DiffScope::LatestTurn).await,
            ["second.txt"]
        );

        checkpoints.delete().await.expect("deleted");
        let left = git(cwd, &["for-each-ref", "refs/agentz/"], &[])
            .await
            .expect("git runs");
        assert_eq!(left, "");
    }

    /// A turn started again before its end was checkpointed keeps its first start, as t3code
    /// keeps it for a steer's restart, and a terminal agent's turns take none.
    #[tokio::test]
    async fn a_turn_started_again_keeps_its_first_start() {
        if git(Path::new("/"), &["--version"], &[]).await.is_err() {
            return;
        }
        let dir = tempfile::tempdir().expect("a temporary directory");
        let cwd = dir.path();
        run(cwd, &["init", "-q", "-b", "main"]).await;
        let checkpoints = Checkpoints::new(cwd.to_path_buf(), "machine-1", ThreadId(6));
        checkpoints
            .on_turn(TurnPoint::Starting { message: None })
            .await;
        checkpoints.on_turn(TurnPoint::Ended).await;
        checkpoints
            .on_turn(TurnPoint::Starting { message: None })
            .await;
        std::fs::write(cwd.join("before.txt"), "before\n").expect("a file");
        checkpoints
            .on_turn(TurnPoint::Starting { message: None })
            .await;
        std::fs::write(cwd.join("after.txt"), "after\n").expect("a file");
        checkpoints.on_turn(TurnPoint::Ended).await;
        assert_eq!(
            diff_paths(&checkpoints, DiffScope::LatestTurn).await,
            ["after.txt", "before.txt"]
        );

        let terminal =
            Checkpoints::new(cwd.to_path_buf(), "machine-1", ThreadId(8)).without_turn_starts();
        for point in [
            TurnPoint::Starting { message: None },
            TurnPoint::Ended,
            TurnPoint::Starting { message: None },
            TurnPoint::Ended,
        ] {
            terminal.on_turn(point).await;
        }
        assert_eq!(terminal.latest().await.expect("refs"), Some(2));
        assert!(
            terminal
                .turn_starts_after(0)
                .await
                .expect("refs")
                .is_empty()
        );
    }
}
