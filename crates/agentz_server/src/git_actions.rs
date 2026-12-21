//! The thread inspector's git actions, after t3code's branch selector and Commit menu: listing
//! and switching branches, and committing and pushing, in a thread's checkout.

use std::path::Path;

use anyhow::{Context as _, Result};

use crate::git::{base_ref, checked_out_branch, git, is_repository, ref_exists, upstream};

/// A push must fail rather than wait for a password nobody can type.
const NO_PROMPT: [(&str, &str); 1] = [("GIT_TERMINAL_PROMPT", "0")];

/// [`agentz_protocol::Response::Branches`].
#[derive(Debug, PartialEq)]
pub(crate) struct Branches {
    pub current: Option<String>,
    pub base_ref: Option<String>,
    pub branches: Vec<String>,
}

/// [`agentz_protocol::Response::GitCommitted`].
#[derive(Debug, PartialEq)]
pub(crate) struct Committed {
    pub sha: String,
    pub pushed: bool,
}

async fn ensure_repository(cwd: &Path) -> Result<()> {
    anyhow::ensure!(
        is_repository(cwd).await,
        "This folder isn't a git repository."
    );
    Ok(())
}

/// The local branches, the most recently committed to first, as t3code's selector lists them.
pub(crate) async fn list_branches(cwd: &Path) -> Result<Branches> {
    ensure_repository(cwd).await?;
    let output = git(
        cwd,
        &[
            "for-each-ref",
            "--sort=-committerdate",
            "--format=%(refname:strip=2)",
            "refs/heads/",
        ],
        &[],
    )
    .await?;
    let branches = output
        .lines()
        .map(str::trim)
        .filter(|branch| !branch.is_empty())
        .map(str::to_string)
        .collect();
    Ok(Branches {
        current: checked_out_branch(cwd).await,
        base_ref: base_ref(cwd, true).await,
        branches,
    })
}

/// Checks out the local branch, or with `create` makes it from HEAD and checks it out.
pub(crate) async fn switch_branch(cwd: &Path, branch: &str, create: bool) -> Result<()> {
    ensure_repository(cwd).await?;
    let branch = branch.trim();
    anyhow::ensure!(!branch.is_empty(), "Name the branch.");
    // t3code's `refuseOptionLikeRefName`: git would read it as an option.
    anyhow::ensure!(
        !branch.starts_with('-'),
        "A branch name can't start with \"-\"."
    );
    if create {
        git(cwd, &["check-ref-format", "--branch", branch], &[])
            .await
            .with_context(|| format!("\"{branch}\" isn't a valid branch name"))?;
        git(cwd, &["checkout", "-b", branch], &[]).await?;
    } else {
        anyhow::ensure!(
            ref_exists(cwd, &format!("refs/heads/{branch}")).await,
            "There's no branch \"{branch}\"."
        );
        // The `--` keeps a branch named like a file from being read as one.
        git(cwd, &["checkout", branch, "--"], &[]).await?;
    }
    Ok(())
}

/// Stages everything, untracked files included, commits it, and with `push` pushes the
/// branch, publishing it to `origin` when it has no upstream yet.
pub(crate) async fn commit(cwd: &Path, message: &str, push: bool) -> Result<Committed> {
    ensure_repository(cwd).await?;
    let message = message.trim();
    anyhow::ensure!(!message.is_empty(), "Write a commit message.");
    git(cwd, &["add", "-A"], &[]).await?;
    // git commits the whole index: a submodule's update and paths outside `cwd` too, whatever
    // the user's `diff.ignoreSubmodules`, `submodule.*.ignore` or `diff.relative` hide.
    let staged = git(
        cwd,
        &[
            "-c",
            "diff.relative=false",
            "diff",
            "--cached",
            "--ignore-submodules=none",
            "--name-only",
            "-z",
        ],
        &[],
    )
    .await?;
    anyhow::ensure!(
        !staged.is_empty(),
        "Worktree is clean. Make changes before committing."
    );
    git(cwd, &["commit", "--quiet", "-m", message], &[]).await?;
    let sha = git(cwd, &["rev-parse", "HEAD"], &[]).await?;
    let sha = sha.trim().to_string();
    if push {
        push_branch(cwd).await.with_context(|| {
            let short = sha.get(..7).unwrap_or(&sha);
            format!("Committed {short}, but the push failed")
        })?;
    }
    Ok(Committed { sha, pushed: push })
}

/// t3code's `pushCurrentBranch`: to the upstream, or to `origin` under the branch's name,
/// which then becomes its upstream.
async fn push_branch(cwd: &Path) -> Result<()> {
    anyhow::ensure!(
        checked_out_branch(cwd).await.is_some(),
        "Detached HEAD: check out a branch before pushing."
    );
    if upstream(cwd).await.is_some() {
        git(cwd, &["push"], &NO_PROMPT).await?;
        return Ok(());
    }
    anyhow::ensure!(
        git(cwd, &["remote", "get-url", "origin"], &[])
            .await
            .is_ok(),
        "Add an \"origin\" remote before pushing."
    );
    git(
        cwd,
        &["push", "--set-upstream", "origin", "HEAD"],
        &NO_PROMPT,
    )
    .await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use agentz_protocol::diff::DiffScope;
    use projects::ThreadId;

    use crate::checkpoints::Checkpoints;

    async fn run(cwd: &Path, args: &[&str]) -> String {
        git(cwd, args, &[]).await.expect("git runs")
    }

    /// A repository with one commit on `main`, cloned so it has an `origin`.
    async fn cloned_repository() -> (tempfile::TempDir, std::path::PathBuf) {
        let root = tempfile::tempdir().expect("a temporary directory");
        let origin = root.path().join("origin");
        std::fs::create_dir(&origin).expect("origin's folder");
        run(&origin, &["init", "--quiet", "--initial-branch=main"]).await;
        configure(&origin).await;
        std::fs::write(origin.join("file.txt"), "one\ntwo\n").expect("a file");
        run(&origin, &["add", "-A"]).await;
        run(&origin, &["commit", "--quiet", "-m", "first"]).await;
        let bare = root.path().join("origin.git");
        run(
            root.path(),
            &[
                "clone",
                "--quiet",
                "--bare",
                &origin.to_string_lossy(),
                &bare.to_string_lossy(),
            ],
        )
        .await;
        let checkout = root.path().join("checkout");
        run(
            root.path(),
            &[
                "clone",
                "--quiet",
                &bare.to_string_lossy(),
                &checkout.to_string_lossy(),
            ],
        )
        .await;
        configure(&checkout).await;
        (root, checkout)
    }

    async fn configure(cwd: &Path) {
        run(cwd, &["config", "user.name", "Test"]).await;
        run(cwd, &["config", "user.email", "test@example.com"]).await;
        run(cwd, &["config", "commit.gpgsign", "false"]).await;
    }

    #[tokio::test]
    async fn branches_are_listed_and_switched() {
        let (_root, checkout) = cloned_repository().await;
        let listed = list_branches(&checkout).await.expect("branches");
        assert_eq!(
            listed,
            Branches {
                current: Some("main".into()),
                base_ref: Some("origin/main".into()),
                branches: vec!["main".into()],
            }
        );

        switch_branch(&checkout, "feature/one", true)
            .await
            .expect("a new branch");
        assert_eq!(
            checked_out_branch(&checkout).await.as_deref(),
            Some("feature/one")
        );
        let listed = list_branches(&checkout).await.expect("branches");
        assert_eq!(listed.current.as_deref(), Some("feature/one"));
        assert_eq!(listed.base_ref.as_deref(), Some("origin/main"));
        let mut names = listed.branches.clone();
        names.sort();
        assert_eq!(names, ["feature/one", "main"]);

        switch_branch(&checkout, "main", false)
            .await
            .expect("an existing branch");
        assert_eq!(checked_out_branch(&checkout).await.as_deref(), Some("main"));

        let missing = switch_branch(&checkout, "nowhere", false)
            .await
            .expect_err("no such branch");
        assert_eq!(missing.to_string(), "There's no branch \"nowhere\".");
        let existing = switch_branch(&checkout, "main", true).await;
        assert!(existing.is_err(), "main exists already");
        let invalid = switch_branch(&checkout, "bad..name", true).await;
        assert!(invalid.is_err(), "not a valid branch name");
        let option = switch_branch(&checkout, "-f", false).await;
        assert!(option.is_err(), "read as an option");
    }

    #[tokio::test]
    async fn a_commit_is_pushed_and_publishes_a_new_branch() {
        let (root, checkout) = cloned_repository().await;
        let clean = commit(&checkout, "nothing", false)
            .await
            .expect_err("nothing to commit");
        assert_eq!(
            clean.to_string(),
            "Worktree is clean. Make changes before committing."
        );

        std::fs::write(checkout.join("new.txt"), "new\n").expect("a file");
        let committed = commit(&checkout, "Add a file", false)
            .await
            .expect("a commit");
        assert!(!committed.pushed);
        assert_eq!(
            run(&checkout, &["rev-parse", "HEAD"]).await.trim(),
            committed.sha
        );
        assert_eq!(
            run(&checkout, &["log", "-1", "--format=%s"]).await.trim(),
            "Add a file"
        );
        assert!(run(&checkout, &["status", "--porcelain"]).await.is_empty());

        std::fs::write(checkout.join("file.txt"), "one\nTWO\n").expect("a change");
        let committed = commit(&checkout, "Change a file", true)
            .await
            .expect("a pushed commit");
        assert!(committed.pushed);
        let bare = root.path().join("origin.git");
        assert_eq!(
            run(&bare, &["rev-parse", "main"]).await.trim(),
            committed.sha
        );

        switch_branch(&checkout, "feature", true)
            .await
            .expect("a new branch");
        std::fs::write(checkout.join("feature.txt"), "feature\n").expect("a file");
        let committed = commit(&checkout, "Start a feature", true)
            .await
            .expect("a published branch");
        assert_eq!(
            run(&bare, &["rev-parse", "feature"]).await.trim(),
            committed.sha
        );
        assert_eq!(upstream(&checkout).await.as_deref(), Some("origin/feature"));
    }

    /// A staged submodule update commits, though the user's config hides it from a plain
    /// `git diff --cached`.
    #[tokio::test]
    async fn a_commit_includes_a_submodule_update_diff_config_hides() {
        let (root, checkout) = cloned_repository().await;
        let library = root.path().join("library");
        std::fs::create_dir(&library).expect("the library's folder");
        run(&library, &["init", "--quiet", "--initial-branch=main"]).await;
        configure(&library).await;
        run(
            &library,
            &["commit", "--quiet", "--allow-empty", "-m", "first"],
        )
        .await;
        run(
            &checkout,
            &[
                "-c",
                "protocol.file.allow=always",
                "submodule",
                "add",
                "--quiet",
                &library.to_string_lossy(),
                "lib",
            ],
        )
        .await;
        run(&checkout, &["commit", "--quiet", "-m", "Add lib"]).await;
        let submodule = checkout.join("lib");
        configure(&submodule).await;
        run(
            &submodule,
            &["commit", "--quiet", "--allow-empty", "-m", "update"],
        )
        .await;
        let updated = run(&submodule, &["rev-parse", "HEAD"]).await;
        run(&checkout, &["add", "lib"]).await;
        run(&checkout, &["config", "diff.ignoreSubmodules", "all"]).await;

        commit(&checkout, "Update lib", false)
            .await
            .expect("the update commits");
        assert_eq!(run(&checkout, &["rev-parse", "HEAD:lib"]).await, updated);

        // A thread in a subfolder commits changes outside it, whatever `diff.relative` says.
        let docs = checkout.join("docs");
        std::fs::create_dir(&docs).expect("a subfolder");
        std::fs::write(docs.join("notes.md"), "notes\n").expect("a file");
        commit(&checkout, "Add notes", false)
            .await
            .expect("a commit");
        run(&checkout, &["config", "diff.relative", "true"]).await;
        std::fs::write(checkout.join("file.txt"), "one\nTWO\n").expect("a change");
        commit(&docs, "Change a file", false)
            .await
            .expect("the change outside the subfolder commits");
        assert!(run(&checkout, &["status", "--porcelain"]).await.is_empty());
    }

    #[tokio::test]
    async fn a_push_without_origin_fails_after_committing() {
        let folder = tempfile::tempdir().expect("a temporary directory");
        run(folder.path(), &["init", "--quiet", "--initial-branch=main"]).await;
        configure(folder.path()).await;
        std::fs::write(folder.path().join("file.txt"), "one\n").expect("a file");
        let error = commit(folder.path(), "First", true)
            .await
            .expect_err("no origin");
        let message = format!("{error:#}");
        assert!(message.starts_with("Committed "), "{message}");
        assert!(
            message.ends_with("but the push failed: Add an \"origin\" remote before pushing."),
            "{message}"
        );
        assert_eq!(
            run(folder.path(), &["log", "-1", "--format=%s"])
                .await
                .trim(),
            "First"
        );
    }

    #[tokio::test]
    async fn diff_against_the_base_includes_the_working_tree() {
        let (_root, checkout) = cloned_repository().await;
        let checkpoints = Checkpoints::new(checkout.clone(), "machine", ThreadId(1));

        // On `main` itself the base is its remote copy, so the uncommitted changes show.
        std::fs::write(checkout.join("file.txt"), "one\nTWO\nthree\n").expect("a change");
        let diff = checkpoints
            .diff(DiffScope::AgainstBase)
            .await
            .expect("a diff");
        assert_eq!(diff.base_ref.as_deref(), Some("origin/main"));
        let files = agentz_protocol::diff::parse_patch(&diff.patch);
        assert_eq!(files.len(), 1);
        assert_eq!((files[0].additions, files[0].deletions), (2, 1));

        // A branch's commits, staged and untracked files all count, against where it left main.
        switch_branch(&checkout, "feature", true)
            .await
            .expect("a new branch");
        commit(&checkout, "Change a file", false)
            .await
            .expect("a commit");
        std::fs::write(checkout.join("untracked.txt"), "a\nb\n").expect("a file");
        let diff = checkpoints
            .diff(DiffScope::AgainstBase)
            .await
            .expect("a diff");
        assert_eq!(diff.base_ref.as_deref(), Some("origin/main"));
        let files = agentz_protocol::diff::parse_patch(&diff.patch);
        let mut summary: Vec<(&str, u32, u32)> = files
            .iter()
            .map(|file| (file.path.as_str(), file.additions, file.deletions))
            .collect();
        summary.sort();
        assert_eq!(summary, [("file.txt", 2, 1), ("untracked.txt", 2, 0)]);
        // The private index used for untracked files leaves the user's alone.
        assert!(
            run(&checkout, &["diff", "--cached", "--name-only"])
                .await
                .is_empty()
        );

        // `Branch` leaves the working tree out.
        let branch = checkpoints.diff(DiffScope::Branch).await.expect("a diff");
        assert_eq!(branch.base_ref.as_deref(), Some("origin/main"));
        let files = agentz_protocol::diff::parse_patch(&branch.patch);
        assert_eq!(files.len(), 1);
    }

    #[tokio::test]
    async fn without_a_remote_the_base_is_the_local_default_branch() {
        let folder = tempfile::tempdir().expect("a temporary directory");
        let folder = folder.path();
        run(folder, &["init", "--quiet", "--initial-branch=main"]).await;
        configure(folder).await;
        std::fs::write(folder.join("file.txt"), "one\n").expect("a file");
        commit(folder, "First", false).await.expect("a commit");
        assert_eq!(base_ref(folder, true).await.as_deref(), Some("main"));
        assert_eq!(base_ref(folder, false).await, None);
        switch_branch(folder, "feature", true)
            .await
            .expect("a new branch");
        assert_eq!(base_ref(folder, true).await.as_deref(), Some("main"));
        assert_eq!(base_ref(folder, false).await.as_deref(), Some("main"));
    }
}
