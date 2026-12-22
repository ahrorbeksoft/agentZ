//! New worktrees check their files out with several workers, as t3code's do since e2088b0b0:
//! `git -c checkout.workers=N worktree add …`, unless the user's git config sets
//! `checkout.workers` itself.

use std::path::Path;

use anyhow::Result;

use crate::git::git;

/// On macOS APFS serializes metadata writes in the kernel, so more workers than this only
/// contend (t3code's `MACOS_DEFAULT_CHECKOUT_WORKERS_CAP`).
const MACOS_WORKERS_CAP: usize = 6;

/// How often a checkout that stopped at another's unfinished worktree is tried.
const TRIES: usize = 3;

/// `git worktree add` with `args`, checking out with [`default_workers`] workers when the
/// repository's config (the user's included) doesn't say how many.
pub(super) async fn worktree_add(repo: &Path, args: &[&str]) -> Result<String> {
    let workers = checkout_workers_setting(repo).await;
    let mut command: Vec<&str> = Vec::with_capacity(args.len() + 4);
    if let Some(workers) = &workers {
        command.extend(["-c", workers.as_str()]);
    }
    command.extend(["worktree", "add"]);
    command.extend(args);
    let mut tries = 1;
    loop {
        match git(repo, &command, &[]).await {
            Err(error)
                if tries < TRIES && stopped_at_unfinished_worktree(&format!("{error:#}")) =>
            {
                tries += 1;
            }
            result => return result,
        }
    }
}

/// Whether git gave up because another `worktree add`, run at the same moment (several
/// delegated tasks starting at once), had made its `commondir` file but not filled it yet. It
/// stops before it makes anything, so the same command can run again (t3code's accb1d6e9).
fn stopped_at_unfinished_worktree(error: &str) -> bool {
    let message = error
        .strip_prefix("git worktree failed: ")
        .unwrap_or(error)
        .trim();
    let (before, last) = message.rsplit_once('\n').unwrap_or(("", message));
    before
        .lines()
        .all(|line| line.starts_with("Preparing worktree "))
        && last
            .strip_prefix("fatal: failed to read ")
            .and_then(|rest| rest.split_once("/commondir: "))
            .and_then(|(folder, _)| folder.rsplit_once('/'))
            .is_some_and(|(parent, _)| parent == "worktrees" || parent.ends_with("/worktrees"))
}

/// The `-c` setting a checkout here gets: `None` when git's config has its own.
pub(super) async fn checkout_workers_setting(repo: &Path) -> Option<String> {
    let configured = git(repo, &["config", "--get", "checkout.workers"], &[])
        .await
        .is_ok_and(|value| !value.trim().is_empty());
    if configured {
        return None;
    }
    let cores = std::thread::available_parallelism().map_or(1, usize::from);
    Some(format!(
        "checkout.workers={}",
        default_workers(cfg!(target_os = "macos"), cores)
    ))
}

/// The number of cores, at most [`MACOS_WORKERS_CAP`], on macOS; elsewhere 0, which git takes
/// as one worker per core.
fn default_workers(is_macos: bool, cores: usize) -> usize {
    if is_macos {
        cores.clamp(1, MACOS_WORKERS_CAP)
    } else {
        0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn workers_are_capped_on_macos_and_per_core_elsewhere() {
        assert_eq!(default_workers(true, 12), 6);
        assert_eq!(default_workers(true, 4), 4);
        assert_eq!(default_workers(true, 0), 1);
        assert_eq!(default_workers(false, 12), 0);
        assert_eq!(default_workers(false, 2), 0);
    }

    #[test]
    fn only_another_worktrees_unfinished_folder_is_tried_again() {
        for error in [
            "git worktree failed: fatal: failed to read .git/worktrees/b1-2/commondir: Undefined \
             error: 0",
            "git worktree failed: Preparing worktree (new branch 'b')\nfatal: failed to read \
             /repo/.git/worktrees/b/commondir: Success",
        ] {
            assert!(stopped_at_unfinished_worktree(error), "{error}");
        }
        for error in [
            "git worktree failed: fatal: a branch named 'b' already exists",
            "git worktree failed: fatal: failed to read .git/config: Permission denied",
            // Something else was printed first, so git may have got further.
            "git worktree failed: hook ran\nfatal: failed to read .git/worktrees/b/commondir: \
             Success",
        ] {
            assert!(!stopped_at_unfinished_worktree(error), "{error}");
        }
    }

    #[tokio::test]
    async fn a_configured_number_of_workers_wins() {
        let root = tempfile::tempdir().expect("temp dir");
        let repo = root.path();
        git(repo, &["init", "-q", "-b", "main"], &[])
            .await
            .expect("git init");
        let setting = checkout_workers_setting(repo).await.expect("a setting");
        let expected = if cfg!(target_os = "macos") {
            let cores = std::thread::available_parallelism().map_or(1, usize::from);
            format!("checkout.workers={}", cores.min(MACOS_WORKERS_CAP))
        } else {
            "checkout.workers=0".to_string()
        };
        assert_eq!(setting, expected);

        git(repo, &["config", "checkout.workers", "2"], &[])
            .await
            .expect("git config");
        assert_eq!(checkout_workers_setting(repo).await, None);
    }
}
