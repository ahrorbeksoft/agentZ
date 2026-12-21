//! The thread inspector's git actions, after t3code's branch selector and Commit menu: listing
//! and switching branches, and committing and pushing, in a thread's checkout.

use std::path::{Path, PathBuf};

use anyhow::{Context as _, Result};

use crate::git::{base_ref, checked_out_branch, git, is_repository, ref_exists, upstream};

/// A push must fail rather than wait for a password nobody can type.
const NO_PROMPT: [(&str, &str); 1] = [("GIT_TERMINAL_PROMPT", "0")];
/// Paths given to one git command at a time, well within the system's argument limit.
const PATHS_PER_COMMAND: usize = 200;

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

/// Refuses while one of `working`, the other threads' titles and folders, works in `cwd`'s
/// checkout: a switch would swap the files under its turn (t3code's `assertCheckoutIdle`).
/// Folders are compared by their checkout's top folder, resolved, so a thread in a subfolder
/// or through a link counts, and one in a nested repository or another worktree doesn't.
pub(crate) async fn refuse_switch_while_working(
    cwd: &Path,
    working: Vec<(String, PathBuf)>,
) -> Result<()> {
    let Some(checkout) = checkout_top(cwd).await else {
        return Ok(());
    };
    let mut titles = Vec::new();
    for (title, folder) in working {
        if checkout_top(&folder).await.as_ref() == Some(&checkout) && !titles.contains(&title) {
            titles.push(title);
        }
    }
    if titles.is_empty() {
        return Ok(());
    }
    let quoted: Vec<String> = titles.iter().map(|title| format!("\"{title}\"")).collect();
    let names = match quoted.as_slice() {
        [one] => one.clone(),
        [first, second] => format!("{first} and {second}"),
        [first, second, rest @ ..] => format!("{first}, {second} and {} more", rest.len()),
        [] => String::new(),
    };
    let (verb, pronoun) = if quoted.len() == 1 {
        ("is", "it")
    } else {
        ("are", "them")
    };
    anyhow::bail!(
        "{names} {verb} still working in this checkout. Wait for {pronoun} to finish, or use a \
         worktree for a separate branch."
    )
}

/// The top folder of the checkout `folder` is in, resolved.
async fn checkout_top(folder: &Path) -> Option<PathBuf> {
    let top = git(folder, &["rev-parse", "--show-toplevel"], &[])
        .await
        .ok()?;
    let top = tokio::fs::canonicalize(top.trim_end_matches('\n'))
        .await
        .ok()?;
    Some(dunce::simplified(&top).to_path_buf())
}

/// Stages everything, untracked files included, commits it, and with `push` pushes the
/// branch, publishing it to `origin` when it has no upstream yet.
pub(crate) async fn commit(cwd: &Path, message: &str, push: bool) -> Result<Committed> {
    ensure_repository(cwd).await?;
    let message = message.trim();
    anyhow::ensure!(!message.is_empty(), "Write a commit message.");
    refuse_conflict_markers(cwd).await?;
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

/// `git add -A` marks an unmerged file resolved, conflict markers and all, so a commit refuses
/// while one still has them (t3code's guard).
async fn refuse_conflict_markers(cwd: &Path) -> Result<()> {
    let unmerged = git(
        cwd,
        &[
            "-c",
            "diff.relative=false",
            "diff",
            "--name-only",
            "--diff-filter=U",
            "-z",
        ],
        &[],
    )
    .await?;
    let unmerged: Vec<&str> = unmerged
        .split('\0')
        .filter(|file| !file.is_empty())
        .collect();
    if unmerged.is_empty() {
        return Ok(());
    }
    // check-attr reads paths from its own folder; unmerged paths start at the top.
    let top = git(cwd, &["rev-parse", "--show-toplevel"], &[]).await?;
    let top = Path::new(top.trim_end_matches('\n'));
    let mut conflicted = Vec::new();
    for files in unmerged.chunks(PATHS_PER_COMMAND) {
        let mut args = vec!["check-attr", "-z", "conflict-marker-size", "--"];
        args.extend(files);
        let attributes = git(top, &args, &[]).await?;
        // Each answer is path, attribute and value, each ended by a NUL.
        let sizes: Vec<&str> = attributes.split('\0').skip(2).step_by(3).collect();
        for (index, file) in files.iter().enumerate() {
            // Git merges text under `-diff`, which `diff --check` skips as binary, so read the
            // lines added to "ours" as text, after working-tree-encoding and clean filters.
            // Marker lines "ours" already had are content.
            let pathspec = format!(":(top,literal){file}");
            let added = git(
                cwd,
                &[
                    "-c",
                    "diff.relative=false",
                    "diff",
                    "--ours",
                    "--text",
                    "--no-color",
                    "--no-ext-diff",
                    "--no-textconv",
                    "--submodule=short",
                    "--unified=0",
                    "--output-indicator-new=~",
                    "--",
                    &pathspec,
                ],
                &[],
            )
            .await
            .with_context(|| format!("Couldn't check {file} for conflict markers"))?;
            let size = conflict_marker_size(sizes.get(index).copied());
            if adds_conflict_markers(&added, size) {
                conflicted.push(*file);
            }
        }
    }
    anyhow::ensure!(
        conflicted.is_empty(),
        "Can't commit with unresolved merge conflicts in {}. Resolve them, then commit.",
        conflicted.join(", ")
    );
    Ok(())
}

/// The `conflict-marker-size` attribute as git reads it: `atoi`'s number, and 7 unless that's
/// positive.
fn conflict_marker_size(attribute: Option<&str>) -> usize {
    let attribute = attribute.unwrap_or_default();
    let sign = usize::from(attribute.starts_with(['+', '-']));
    let digits = attribute[sign..]
        .find(|character: char| !character.is_ascii_digit())
        .map_or(attribute.len(), |end| end + sign);
    // A long cut to an int, as git does.
    match attribute[..digits].parse::<i64>() {
        Ok(size) if size as i32 > 0 => size as i32 as usize,
        _ => 7,
    }
}

/// Whether the added lines (`~` with `--output-indicator-new=~`) open and close a conflict:
/// a run of `size` `<` and one of `>`, each ended by whitespace. A lone `=======` is valid
/// content, such as a heading's underline.
fn adds_conflict_markers(diff: &str, size: usize) -> bool {
    let (mut opens, mut closes) = (false, false);
    // Lines end at LF alone: a CR is content, and git takes one after the run as the
    // whitespace that ends it.
    for line in diff.split_inclusive('\n') {
        let Some(line) = line.strip_prefix('~') else {
            continue;
        };
        let Some(marker) = line
            .chars()
            .next()
            .filter(|first| matches!(first, '<' | '>'))
        else {
            continue;
        };
        let run = line.len() - line.trim_start_matches(marker).len();
        let ended = line[run..].starts_with([' ', '\t', '\r', '\n']);
        if ended && run == size {
            if marker == '<' {
                opens = true;
            } else {
                closes = true;
            }
        }
    }
    opens && closes
}

/// t3code's `pushCurrentBranch`: to the upstream, or to `origin` under the branch's name,
/// which then becomes its upstream.
pub(crate) async fn push_branch(cwd: &Path) -> Result<()> {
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

    /// `git add -A` would mark a conflicted file resolved; the commit refuses instead, also
    /// for a file `-diff` hides from `git diff --check`, and goes through once it's resolved.
    #[tokio::test]
    async fn a_commit_refuses_unresolved_conflict_markers() {
        let (_root, checkout) = cloned_repository().await;
        std::fs::write(checkout.join(".git/info/attributes"), "file.txt -diff\n")
            .expect("attributes");
        run(&checkout, &["checkout", "--quiet", "-b", "other"]).await;
        std::fs::write(checkout.join("file.txt"), "one\nother\n").expect("a change");
        run(&checkout, &["commit", "--quiet", "-am", "other"]).await;
        run(&checkout, &["checkout", "--quiet", "main"]).await;
        std::fs::write(checkout.join("file.txt"), "one\nmain\n").expect("a change");
        run(&checkout, &["commit", "--quiet", "-am", "main"]).await;
        let merged = git(&checkout, &["merge", "--quiet", "other"], &[]).await;
        assert!(merged.is_err(), "the merge conflicts");
        let head = run(&checkout, &["rev-parse", "HEAD"]).await;

        let error = commit(&checkout, "Merge", false)
            .await
            .expect_err("conflict markers remain");
        assert_eq!(
            error.to_string(),
            "Can't commit with unresolved merge conflicts in file.txt. Resolve them, then commit."
        );
        assert_eq!(run(&checkout, &["rev-parse", "HEAD"]).await, head);
        assert!(
            !run(&checkout, &["diff", "--name-only", "--diff-filter=U"])
                .await
                .is_empty(),
            "the file is still unmerged"
        );

        // A heading's underline is no conflict.
        std::fs::write(checkout.join("file.txt"), "Title\n=======\nmain\n").expect("resolved");
        commit(&checkout, "Merge", false)
            .await
            .expect("a resolved merge commits");
        assert!(run(&checkout, &["status", "--porcelain"]).await.is_empty());
    }

    #[test]
    fn conflict_markers_are_read_as_git_writes_them() {
        let markers = "~<<<<<<< HEAD\n~main\n~=======\n~other\n~>>>>>>> other\n";
        assert!(adds_conflict_markers(markers, 7));
        assert!(!adds_conflict_markers(markers, 10));
        // A bare CR ends the run too, label and all.
        assert!(adds_conflict_markers("~<<<<<<<\n~x\n~>>>>>>>\rlabel\n", 7));
        // Lines "ours" had already aren't added, and a longer run isn't a marker.
        assert!(!adds_conflict_markers("-<<<<<<<\n~>>>>>>>\n", 7));
        assert!(!adds_conflict_markers("~<<<<<<<<\n~>>>>>>>\n", 7));
        assert!(!adds_conflict_markers("~<<<<<<<x\n~>>>>>>>\n", 7));
        assert_eq!(conflict_marker_size(Some("unspecified")), 7);
        assert_eq!(conflict_marker_size(Some("10")), 10);
        assert_eq!(conflict_marker_size(Some("+12x")), 12);
        assert_eq!(conflict_marker_size(Some("-3")), 7);
        assert_eq!(conflict_marker_size(Some("4294967296")), 7);
        assert_eq!(conflict_marker_size(None), 7);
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
