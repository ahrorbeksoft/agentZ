//! New worktrees check their files out with several workers, as t3code's do since e2088b0b0:
//! `git -c checkout.workers=N worktree add …`, unless the user's git config sets
//! `checkout.workers` itself.

use std::path::Path;

use anyhow::Result;

use crate::git::git;

/// On macOS APFS serializes metadata writes in the kernel, so more workers than this only
/// contend (t3code's `MACOS_DEFAULT_CHECKOUT_WORKERS_CAP`).
const MACOS_WORKERS_CAP: usize = 6;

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
    git(repo, &command, &[]).await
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
