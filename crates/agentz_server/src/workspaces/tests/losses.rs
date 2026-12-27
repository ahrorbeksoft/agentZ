//! What removing a workspace would lose, told before it's removed: paused git operations whose
//! status is clean, a pasture's own branches, tags and stashes, and submodules' work.

use super::super::*;
use super::{repository, run};
use agentz_protocol::workspace::WorkspaceRemoval;

/// The project, with an origin that has its commits, and a workspace of it.
async fn project(root: &Path) -> PathBuf {
    let repo = repository(root).await;
    run(root, &["clone", "-q", "--bare", "demo", "origin.git"]).await;
    let origin = root.join("origin.git");
    run(
        &repo,
        &["remote", "add", "origin", &origin.to_string_lossy()],
    )
    .await;
    run(&repo, &["fetch", "-q", "origin"]).await;
    repo
}

async fn workspace(root: &Path, repo: &Path, kind: WorkspaceKind, branch: &str) -> Workspace {
    create(NewWorkspace {
        kind,
        repo: repo.to_path_buf(),
        data_dir: root.join("data"),
        base: Some("main".into()),
        branch: Some(branch.into()),
        submodules: false,
    })
    .await
    .expect("creates")
}

async fn commit(folder: &Path, file: &str, text: &str) {
    std::fs::write(folder.join(file), text).expect("write");
    run(folder, &["add", file]).await;
    run(folder, &["commit", "-q", "-m", file]).await;
}

/// What it asks before removing the workspace, which stays then.
async fn asks(repo: &Path, workspace: &Workspace) -> String {
    let removal = remove(repo, workspace, false).await.expect("checks");
    assert!(workspace.path.join("README.md").exists());
    match removal {
        WorkspaceRemoval::NeedsConfirmation(reason) => reason,
        removal => panic!("it was removed: {removal:?}"),
    }
}

/// While git has an operation paused, the status can be clean with everything at `HEAD` pushed,
/// and the operation have the rest.
#[tokio::test]
async fn a_paused_operation_is_told_though_the_status_is_clean() {
    let root = tempfile::tempdir().expect("temp dir");
    let repo = project(root.path()).await;
    let main = head_commit(&repo).await.expect("a commit");
    run(&repo, &["checkout", "-q", "-b", "side"]).await;
    commit(&repo, "README.md", "# Side\n").await;
    commit(&repo, "README.md", "# Side again\n").await;
    run(&repo, &["push", "-q", "origin", "side"]).await;
    run(&repo, &["checkout", "-q", "main"]).await;

    for kind in [WorkspaceKind::Worktree, WorkspaceKind::Pasture] {
        let label = kind.label().to_lowercase();
        for operation in ["rebase", "merge", "cherry-pick", "revert", "bisect"] {
            let branch = format!("{label}-{operation}");
            let workspace = workspace(root.path(), &repo, kind, &branch).await;
            let path = &workspace.path;
            commit(path, "README.md", &format!("# {branch}\n")).await;
            commit(path, "README.md", &format!("# {branch} again\n")).await;
            run(path, &["push", "-q", "origin", &branch]).await;
            assert_eq!(losses(&repo, &workspace).await.expect("reads"), []);

            match operation {
                "rebase" => {
                    let editor = "sequence.editor=echo break >";
                    run(path, &["-c", editor, "rebase", "-q", "-i", "HEAD~1"]).await;
                }
                "merge" => {
                    let merge = ["merge", "-q", "-s", "ours", "--no-commit", "side"];
                    run(path, &merge).await;
                }
                "bisect" => {
                    run(path, &["bisect", "start"]).await;
                }
                _ => {
                    // It stops at a conflict, which is settled with nothing left to commit.
                    let commit = if operation == "revert" {
                        "HEAD~1"
                    } else {
                        "side"
                    };
                    git(path, &[operation, commit], &[])
                        .await
                        .expect_err("a conflict");
                    run(path, &["checkout", "HEAD", "--", "README.md"]).await;
                }
            }
            assert_eq!(run(path, &["status", "--porcelain"]).await, "");
            assert_eq!(
                unpushed_commits(path).await.expect("counts"),
                Some(0),
                "{branch}"
            );
            let found = losses(&repo, &workspace).await.expect("reads");
            assert_eq!(
                found.iter().map(Loss::reason).collect::<Vec<_>>(),
                [format!("A {operation} is paused")]
            );
            assert_eq!(
                asks(&repo, &workspace).await,
                format!("This {label} has a paused {operation}. Removing it loses that.")
            );
        }
    }
    assert_eq!(head_commit(&repo).await, Some(main));
}

/// A copy made while the project has a rebase paused doesn't have one of its own.
#[tokio::test]
async fn a_pasture_leaves_the_projects_paused_rebase_to_it() {
    let root = tempfile::tempdir().expect("temp dir");
    let repo = project(root.path()).await;
    let editor = "sequence.editor=echo break >";
    run(&repo, &["-c", editor, "rebase", "-q", "-i", "HEAD"]).await;
    let pasture = workspace(root.path(), &repo, WorkspaceKind::Pasture, "copy").await;
    assert_eq!(losses(&repo, &pasture).await.expect("reads"), []);
    run(&repo, &["rebase", "--continue"]).await;
}

/// A pasture is a repository of its own: commits on a branch it isn't on, on no branch, under a
/// tag or in a stash go with it, unless the project or a remote has them.
#[tokio::test]
async fn a_pastures_own_branches_tags_and_stashes_are_told() {
    let root = tempfile::tempdir().expect("temp dir");
    let repo = project(root.path()).await;
    // Not pushed, but the project's, so the copy has them only as well.
    run(&repo, &["checkout", "-q", "-b", "projects-own"]).await;
    commit(&repo, "own.txt", "the project's\n").await;
    run(&repo, &["checkout", "-q", "main"]).await;
    std::fs::write(repo.join("README.md"), "# The project's\n").expect("write");
    run(&repo, &["stash", "-q"]).await;
    let pasture = workspace(root.path(), &repo, WorkspaceKind::Pasture, "copy").await;
    let path = &pasture.path;
    assert_eq!(losses(&repo, &pasture).await.expect("reads"), []);

    run(path, &["checkout", "-q", "-b", "valuable"]).await;
    commit(path, "valuable.txt", "the only copy\n").await;
    run(path, &["checkout", "-q", "copy"]).await;
    assert_eq!(
        asks(&repo, &pasture).await,
        "This pasture has commits on valuable the project doesn't have. Removing it loses them; \
         bring its branch to the project first to keep its commits."
    );

    // On origin they're safe, though the project hasn't fetched them.
    run(path, &["push", "-q", "origin", "valuable"]).await;
    assert_eq!(losses(&repo, &pasture).await.expect("reads"), []);

    run(path, &["checkout", "-q", "--detach"]).await;
    commit(path, "detached.txt", "on no branch\n").await;
    let found = losses(&repo, &pasture).await.expect("reads");
    assert_eq!(
        found.iter().map(Loss::reason).collect::<Vec<_>>(),
        ["Has commits on no branch the project doesn't have"]
    );
    run(path, &["tag", "-a", "-m", "Backup", "backup"]).await;
    run(path, &["checkout", "-q", "copy"]).await;
    let found = losses(&repo, &pasture).await.expect("reads");
    assert_eq!(
        found.iter().map(Loss::reason).collect::<Vec<_>>(),
        ["Has commits on the tag backup the project doesn't have"]
    );
    // Once the project has the commit, a stash is still the pasture's own.
    let path_arg = path.to_string_lossy().into_owned();
    run(&repo, &["fetch", "-q", &path_arg, "tag", "backup"]).await;
    std::fs::write(path.join("README.md"), "# Stashed\n").expect("write");
    run(path, &["stash", "-q"]).await;
    std::fs::write(path.join("README.md"), "# Changed\n").expect("write");
    // A setting that hides new files from the status doesn't hide them here.
    run(path, &["config", "status.showUntrackedFiles", "no"]).await;
    std::fs::write(path.join("new.txt"), "new\n").expect("write");
    assert_eq!(
        asks(&repo, &pasture).await,
        "This pasture has 2 uncommitted changes and 1 stash. Removing it loses them."
    );

    // With no project to ask, as once its folder is gone, only the remotes have them.
    let found = losses(path, &pasture).await.expect("reads");
    assert_eq!(
        found.last(),
        Some(&Loss::Stashes(2)),
        "the project's was copied too: {found:?}"
    );
    assert!(
        found.contains(&Loss::Commits {
            on: vec!["projects-own".into(), "the tag backup".into()],
            of_project: false,
        }),
        "{found:?}"
    );

    let removal = remove(&repo, &pasture, true).await.expect("removes");
    assert_eq!(removal, WorkspaceRemoval::Removed);
    assert!(!path.exists());
}

/// A worktree's branches and stashes are the project's and stay, but not commits it made on none.
#[tokio::test]
async fn a_worktrees_commits_on_no_branch_are_told() {
    let root = tempfile::tempdir().expect("temp dir");
    let repo = project(root.path()).await;
    let worktree = workspace(root.path(), &repo, WorkspaceKind::Worktree, "work").await;
    let path = &worktree.path;
    commit(path, "branch.txt", "on its branch\n").await;
    std::fs::write(path.join("README.md"), "# Stashed\n").expect("write");
    run(path, &["stash", "-q"]).await;
    assert_eq!(losses(&repo, &worktree).await.expect("reads"), []);

    run(path, &["checkout", "-q", "--detach"]).await;
    assert_eq!(losses(&repo, &worktree).await.expect("reads"), []);
    commit(path, "detached.txt", "on no branch\n").await;
    assert_eq!(
        asks(&repo, &worktree).await,
        "This worktree has commits on no branch. Removing it loses them."
    );
}

/// A submodule's repository is inside its workspace. With its new commit committed in the
/// project, the workspace's status is clean though nothing else has the submodule's.
#[tokio::test]
async fn a_submodules_commits_and_paused_operation_are_told() {
    let root = tempfile::tempdir().expect("temp dir");
    let library = root.path().join("library");
    std::fs::create_dir(&library).expect("create");
    run(&library, &["init", "-q", "-b", "main"]).await;
    commit(&library, "lib.txt", "one\n").await;
    run(
        root.path(),
        &["clone", "-q", "--bare", "library", "library.git"],
    )
    .await;
    let repo = project(root.path()).await;
    let library = root.path().join("library.git");
    let add = ["-c", "protocol.file.allow=always", "submodule", "add", "-q"];
    let library = library.to_string_lossy();
    run(&repo, &[&add[..], &[&library, "libs/parser"]].concat()).await;
    run(&repo, &["commit", "-q", "-m", "Add the parser"]).await;

    let pasture = workspace(root.path(), &repo, WorkspaceKind::Pasture, "copy").await;
    assert_eq!(losses(&repo, &pasture).await.expect("reads"), []);
    let submodule = pasture.path.join("libs/parser");
    run(&submodule, &["checkout", "-q", "--detach"]).await;
    commit(&submodule, "lib.txt", "two\n").await;
    run(&pasture.path, &["commit", "-q", "-am", "Update the parser"]).await;
    run(&pasture.path, &["push", "-q", "origin", "copy"]).await;
    assert_eq!(run(&pasture.path, &["status", "--porcelain"]).await, "");
    assert_eq!(
        losses(&repo, &pasture).await.expect("reads"),
        [Loss::SubmoduleCommits("libs/parser".into())]
    );
    assert_eq!(
        asks(&repo, &pasture).await,
        "This pasture has commits not pushed in the submodule libs/parser. Removing it loses \
         them."
    );

    run(&submodule, &["push", "-q", "origin", "HEAD:refs/heads/two"]).await;
    let editor = "sequence.editor=echo break >";
    run(&submodule, &["-c", editor, "rebase", "-q", "-i", "HEAD"]).await;
    let found = losses(&repo, &pasture).await.expect("reads");
    assert_eq!(
        found.iter().map(Loss::reason).collect::<Vec<_>>(),
        ["A rebase is paused in the submodule libs/parser"]
    );

    // git takes a worktree with submodules only when told to, as before.
    let worktree = workspace(root.path(), &repo, WorkspaceKind::Worktree, "work").await;
    assert_eq!(losses(&repo, &worktree).await.expect("reads"), []);
    let init = ["-c", "protocol.file.allow=always", "submodule", "update"];
    run(&worktree.path, &[&init[..], &["-q", "--init"]].concat()).await;
    assert_eq!(
        losses(&repo, &worktree).await.expect("reads"),
        [Loss::Submodules]
    );
    let removal = remove(&repo, &worktree, true).await.expect("removes");
    assert_eq!(removal, WorkspaceRemoval::Removed);
    assert!(!worktree.path.exists());
}

/// Where refs are kept in a reftable, a stopped pick is one of them and has no file.
#[tokio::test]
async fn a_paused_pick_is_told_with_refs_in_a_reftable() {
    let root = tempfile::tempdir().expect("temp dir");
    let repo = root.path().join("demo");
    std::fs::create_dir(&repo).expect("create");
    let init = ["init", "-q", "-b", "main", "--ref-format=reftable"];
    if git(&repo, &init, &[]).await.is_err() {
        eprintln!("this git has no reftable");
        return;
    }
    commit(&repo, "README.md", "one\n").await;
    run(&repo, &["checkout", "-q", "-b", "side"]).await;
    commit(&repo, "README.md", "side\n").await;
    run(&repo, &["checkout", "-q", "main"]).await;
    let worktree = workspace(root.path(), &repo, WorkspaceKind::Worktree, "work").await;
    commit(&worktree.path, "README.md", "work\n").await;
    assert_eq!(losses(&repo, &worktree).await.expect("reads"), []);
    git(&worktree.path, &["cherry-pick", "side"], &[])
        .await
        .expect_err("a conflict");
    run(&worktree.path, &["checkout", "HEAD", "--", "README.md"]).await;
    assert_eq!(
        losses(&repo, &worktree).await.expect("reads"),
        [Loss::Paused {
            operation: "cherry-pick",
            submodule: None,
        }]
    );
}
