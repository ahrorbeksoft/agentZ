//! What a thread changed in one file: the file as it is now against the thread's baseline
//! checkpoint. A file read while a turn runs has that turn's changes too, which no checkpoint
//! has yet.

use std::ops::Range;
use std::path::{Path, PathBuf};

use agentz_protocol::diff::FileChanges;
use anyhow::Result;

use super::Checkpoints;
use crate::git::{git, git_limited, is_repository};

/// Past this the marks stop, as a file with so many changes has no use for them.
const MAX_DIFF_BYTES: usize = 32 * 1024 * 1024;

impl Checkpoints {
    /// `None` for a file no checkpoint covers: outside the thread's folder, ignored by git, or
    /// in a thread without a baseline.
    pub(crate) async fn file_changes(&self, path: &Path) -> Result<Option<FileChanges>> {
        let Some(relative) = self.path_in_folder(path).await else {
            return Ok(None);
        };
        if !is_repository(&self.cwd).await || self.latest().await?.is_none() {
            return Ok(None);
        }
        // `./` counts it from the thread's folder, which may be inside the repository.
        let baseline = format!("{}:./{relative}", self.turn_ref(0));
        let baseline = git(
            &self.cwd,
            &["rev-parse", "--verify", "--quiet", &baseline],
            &[],
        )
        .await;
        let Ok(baseline) = baseline else {
            let is_ignored = git(
                &self.cwd,
                &["check-ignore", "--quiet", "--", &relative],
                &[],
            )
            .await
            .is_ok();
            return Ok((!is_ignored).then(|| FileChanges {
                is_new: true,
                ..Default::default()
            }));
        };
        // Against the blob rather than the checkpoint, which would take a file that isn't in
        // the user's index for a deleted one.
        let (patch, _) = git_limited(
            &self.cwd,
            &[
                "diff",
                "--patch",
                "--unified=0",
                "--no-color",
                "--no-ext-diff",
                "--no-textconv",
                baseline.trim(),
                "--",
                &relative,
            ],
            &[],
            MAX_DIFF_BYTES,
        )
        .await?;
        Ok(Some(changes_in(&patch)))
    }

    /// The file's path from the thread's folder, as git takes it. Either may go through a
    /// symbolic link (macOS's `/tmp`), so they're compared by their real paths too.
    async fn path_in_folder(&self, path: &Path) -> Option<String> {
        let relative = match path.strip_prefix(&self.cwd) {
            Ok(relative) => relative.to_path_buf(),
            Err(_) => {
                let folder = real_path(&self.cwd).await?;
                let path = real_path(path).await?;
                path.strip_prefix(folder).ok()?.to_path_buf()
            }
        };
        let relative = relative.to_str()?;
        Some(if cfg!(windows) {
            relative.replace('\\', "/")
        } else {
            relative.to_string()
        })
    }
}

async fn real_path(path: &Path) -> Option<PathBuf> {
    tokio::fs::canonicalize(path).await.ok()
}

/// The lines a patch without context adds and changes, from its hunks' headers.
fn changes_in(patch: &str) -> FileChanges {
    let mut changes = FileChanges::default();
    // A line of the file never starts a line of the patch with `@@`: each has its sign first.
    for header in patch.lines().filter(|line| line.starts_with("@@ ")) {
        let mut parts = header.split(' ').skip(1);
        let (Some(old), Some(new)) = (
            parts.next().and_then(|part| hunk_side(part, '-')),
            parts.next().and_then(|part| hunk_side(part, '+')),
        ) else {
            continue;
        };
        if new.is_empty() {
            continue;
        }
        changes.additions += new.end - new.start;
        if old.is_empty() {
            changes.added.push(new);
        } else {
            changes.changed.push(new);
        }
    }
    changes
}

/// `+12,3` or `+12`, as lines counted from 0. A side without lines names the line before it.
fn hunk_side(part: &str, sign: char) -> Option<Range<u32>> {
    let part = part.strip_prefix(sign)?;
    let (start, count) = match part.split_once(',') {
        Some((start, count)) => (start.parse::<u32>().ok()?, count.parse::<u32>().ok()?),
        None => (part.parse::<u32>().ok()?, 1),
    };
    let start = start.saturating_sub(1);
    Some(start..start + count)
}

#[cfg(test)]
mod tests {
    use agent_thread::TurnPoint;
    use projects::ThreadId;

    use super::*;

    async fn run(cwd: &Path, args: &[&str]) {
        git(cwd, args, &[]).await.expect("git runs");
    }

    /// Lines added and changed since the thread's first turn, committed or not, while files the
    /// checkpoints leave out have none.
    #[tokio::test]
    async fn a_files_changes_are_since_the_threads_baseline() {
        let repository = tempfile::tempdir().expect("a temporary directory");
        // The thread works in a folder inside the repository.
        let cwd = repository.path().join("app");
        std::fs::create_dir(&cwd).expect("a folder");
        run(repository.path(), &["init", "-q", "-b", "main"]).await;
        run(repository.path(), &["config", "user.name", "Test"]).await;
        run(
            repository.path(),
            &["config", "user.email", "t@example.com"],
        )
        .await;
        std::fs::write(cwd.join("pay.ts"), "one\ntwo\nthree\nfour\n").expect("a file");
        std::fs::write(cwd.join(".gitignore"), "*.log\n").expect("a file");
        run(repository.path(), &["add", "."]).await;
        run(repository.path(), &["commit", "-q", "-m", "first"]).await;

        let checkpoints = Checkpoints::new(cwd.clone(), "machine-1", ThreadId(3));
        let changes = async |name: &str| {
            checkpoints
                .file_changes(&cwd.join(name))
                .await
                .expect("git compares")
        };
        assert_eq!(changes("pay.ts").await, None, "no turn has started");
        checkpoints
            .on_turn(TurnPoint::Starting { message: None })
            .await;
        assert_eq!(changes("pay.ts").await, Some(FileChanges::default()));

        let edited = "zero\none\nTWO\nthree\nfour\nfive\nsix\n";
        std::fs::write(cwd.join("pay.ts"), edited).expect("an edit");
        std::fs::write(cwd.join("new.ts"), "new\n").expect("a new file");
        std::fs::write(cwd.join("a.log"), "log\n").expect("an ignored file");
        let expected = Some(FileChanges {
            is_new: false,
            added: vec![0..1, 5..7],
            changed: vec![2..3],
            additions: 4,
        });
        assert_eq!(changes("pay.ts").await, expected);
        assert!(
            changes("new.ts")
                .await
                .is_some_and(|changes| changes.is_new)
        );
        assert_eq!(changes("a.log").await, None);
        assert_eq!(
            checkpoints
                .file_changes(&repository.path().join("README.md"))
                .await
                .expect("git compares"),
            None
        );

        run(&cwd, &["commit", "-q", "-am", "second"]).await;
        assert_eq!(changes("pay.ts").await, expected);
    }
}
