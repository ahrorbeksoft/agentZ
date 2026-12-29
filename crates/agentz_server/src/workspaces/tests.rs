//! Workspaces' tests: reading worktree lists, and making, removing and remaking worktrees,
//! with the helpers that make repositories; pastures', branches', and those of what removing
//! loses and leaves are under `tests/`.

use agentz_protocol::workspace::WorkspaceRemoval;

use super::checkouts::parse_worktree_branches;
use super::*;

mod branches;
mod losses;
mod pastures;
mod removal;

async fn run(cwd: &Path, args: &[&str]) -> String {
    let env = [
        ("GIT_AUTHOR_NAME", "test"),
        ("GIT_AUTHOR_EMAIL", "test@example.com"),
        ("GIT_COMMITTER_NAME", "test"),
        ("GIT_COMMITTER_EMAIL", "test@example.com"),
    ];
    git(cwd, args, &env).await.expect("git runs")
}

async fn repository(root: &Path) -> PathBuf {
    let repo = root.join("demo");
    std::fs::create_dir_all(&repo).expect("create");
    run(&repo, &["init", "-q", "-b", "main"]).await;
    std::fs::write(repo.join("README.md"), "# Demo\n").expect("write");
    std::fs::write(repo.join(".gitignore"), ".env\nserver.pid\ntarget/\n").expect("write");
    run(&repo, &["add", "-A"]).await;
    run(&repo, &["commit", "-q", "-m", "init"]).await;
    repo
}

async fn recreate(repo: &Path, workspace: &Workspace, was: &CheckedOut) -> Result<Option<String>> {
    super::recreate(repo, workspace, was, &super::SetupCommands::unwatched()).await
}

#[test]
fn worktree_lists_are_read_as_herdr_reads_them() {
    let output = "\
worktree /repo/main
HEAD abc
branch refs/heads/main

worktree /repo/issue
HEAD def
branch refs/heads/agentz/issue

worktree /repo/detached
HEAD fed
detached

worktree /repo/gone
HEAD 123
branch refs/heads/gone
prunable gitdir file points to non-existent location
";
    let branches = parse_worktree_branches(output);
    let expected = ["main", "agentz/issue"].map(str::to_string);
    assert_eq!(branches, expected.into_iter().collect());
}

#[tokio::test]
async fn worktrees_are_made_and_removed() {
    let root = tempfile::tempdir().expect("temp dir");
    let repo = repository(root.path()).await;
    let data_dir = root.path().join("data");
    let workspace = create(NewWorkspace {
        kind: WorkspaceKind::Worktree,
        repo: repo.clone(),
        data_dir: data_dir.clone(),
        base: None,
        branch: Some("feature/login".into()),
        submodules: true,
    })
    .await
    .expect("creates");
    assert_eq!(
        workspace.path,
        dunce::canonicalize(&data_dir)
            .expect("resolves")
            .join("worktrees/demo/feature-login")
    );
    assert_eq!(workspace.base.as_deref(), Some("main"));
    assert!(workspace.path.join("README.md").exists());
    assert_eq!(
        current_branch(&workspace.path)
            .await
            .expect("branch")
            .as_deref(),
        Some("feature/login")
    );

    let taken = create(NewWorkspace {
        kind: WorkspaceKind::Worktree,
        repo: repo.clone(),
        data_dir: data_dir.clone(),
        base: None,
        branch: Some("feature/login".into()),
        submodules: true,
    })
    .await;
    assert!(taken.is_err(), "the branch exists");

    std::fs::write(workspace.path.join("notes.txt"), "draft\n").expect("write");
    let removal = remove(&repo, &workspace, false).await.expect("removes");
    assert!(matches!(removal, WorkspaceRemoval::NeedsConfirmation(_)));
    assert!(workspace.path.exists());
    let removal = remove(&repo, &workspace, true).await.expect("removes");
    assert_eq!(removal, WorkspaceRemoval::Removed);
    assert!(!workspace.path.exists());
    assert!(
        local_branches(&repo)
            .await
            .expect("branches")
            .contains(&"feature/login".into()),
        "branches are kept"
    );
}

/// git reads a name a branch and a tag share as the tag; a workspace starts from the branch.
#[tokio::test]
async fn workspaces_start_from_a_branch_a_tag_shares_its_name_with() {
    let root = tempfile::tempdir().expect("temp dir");
    let repo = repository(root.path()).await;
    run(&repo, &["checkout", "-q", "-b", "release"]).await;
    run(
        &repo,
        &["commit", "-q", "--allow-empty", "-m", "release work"],
    )
    .await;
    run(&repo, &["checkout", "-q", "main"]).await;
    run(&repo, &["tag", "release", "main"]).await;
    let release = run(&repo, &["rev-parse", "refs/heads/release"]).await;

    let workspace = create(NewWorkspace {
        kind: WorkspaceKind::Worktree,
        repo: repo.clone(),
        data_dir: root.path().join("data"),
        base: Some("release".into()),
        branch: Some("feature".into()),
        submodules: false,
    })
    .await
    .expect("creates");
    assert_eq!(workspace.base.as_deref(), Some("release"));
    assert_eq!(run(&workspace.path, &["rev-parse", "HEAD"]).await, release);

    // A pasture's copy is put on its branch the same way.
    switch_copy(&repo, Switch::New("agentz/copy"), "release")
        .await
        .expect("switches");
    assert_eq!(run(&repo, &["rev-parse", "HEAD"]).await, release);

    // So is one brought up to date with the project's.
    let pasture = root.path().join("pasture");
    let (repo_arg, pasture_arg) = (repo.to_string_lossy(), pasture.to_string_lossy());
    run(
        root.path(),
        &["clone", "-q", "-b", "main", &repo_arg, &pasture_arg],
    )
    .await;
    sync(&repo, &pasture, "release", false)
        .await
        .expect("syncs");
    assert_eq!(run(&pasture, &["rev-parse", "HEAD"]).await, release);
    // A name is never read as an option, one of which has git run a command.
    let ran = root.path().join("ran");
    let option = format!("--upload-pack=touch {}; git-upload-pack", ran.display());
    assert!(sync(&repo, &pasture, &option, false).await.is_err());
    assert!(!ran.exists());

    let listed = local_branches(&repo).await.expect("lists");
    assert!(listed.contains(&"release".to_string()), "{listed:?}");
    assert!(!listed.contains(&"heads/release".to_string()));
}

/// A hook that fails once the files are there costs the workspace nothing, and a failure that
/// leaves no workspace leaves no branch either, so the same name can be tried again.
#[cfg(unix)]
#[tokio::test]
async fn a_failing_hook_or_filter_leaves_nothing_in_the_way() {
    use std::os::unix::fs::PermissionsExt as _;

    let root = tempfile::tempdir().expect("temp dir");
    let repo = repository(root.path()).await;
    let data_dir = root.path().join("data");
    // What a pasture brings of the project's own edits doesn't fit its base, so it's switched in
    // two tries.
    run(&repo, &["checkout", "-q", "-b", "base"]).await;
    std::fs::write(repo.join("README.md"), "# Theirs\n").expect("write");
    run(&repo, &["commit", "-q", "-a", "-m", "theirs"]).await;
    run(&repo, &["checkout", "-q", "main"]).await;
    std::fs::write(repo.join("README.md"), "# Mine\n").expect("write");
    let hook = repo.join(".git/hooks/post-checkout");
    std::fs::create_dir_all(repo.join(".git/hooks")).expect("create");
    std::fs::write(&hook, "#!/bin/sh\necho no git-lfs >&2\nexit 2\n").expect("write");
    std::fs::set_permissions(&hook, std::fs::Permissions::from_mode(0o755)).expect("a hook");
    let new = |kind: WorkspaceKind| NewWorkspace {
        kind,
        repo: repo.clone(),
        data_dir: data_dir.clone(),
        base: Some("base".into()),
        branch: Some(format!("hook/{}", kind.label().to_lowercase())),
        submodules: false,
    };
    for kind in [WorkspaceKind::Worktree, WorkspaceKind::Pasture] {
        let workspace = create(new(kind)).await.expect("only the hook failed");
        assert_eq!(
            current_branch(&workspace.path).await.expect("a branch"),
            workspace.branch
        );
        let readme = workspace.path.join("README.md");
        assert_eq!(
            std::fs::read_to_string(&readme).expect("read"),
            "# Theirs\n"
        );
        let was = CheckedOut::of(&workspace.path).await;
        remove(&repo, &workspace, true).await.expect("removes");
        recreate(&repo, &workspace, &was)
            .await
            .expect("only the hook failed");
        assert_eq!(
            std::fs::read_to_string(&readme).expect("read"),
            "# Theirs\n"
        );
    }

    std::fs::remove_file(&hook).expect("removed");
    std::fs::write(repo.join(".gitattributes"), "*.asset filter=broken\n").expect("write");
    std::fs::write(repo.join("big.asset"), "big\n").expect("write");
    run(&repo, &["add", "-A"]).await;
    run(&repo, &["commit", "-q", "-m", "asset"]).await;
    run(&repo, &["config", "filter.broken.required", "true"]).await;
    run(&repo, &["config", "filter.broken.smudge", "false"]).await;
    let branch = || NewWorkspace {
        base: None,
        branch: Some("filter".into()),
        ..new(WorkspaceKind::Worktree)
    };
    assert!(create(branch()).await.is_err());
    assert!(
        !local_branches(&repo)
            .await
            .expect("lists")
            .contains(&"filter".to_string())
    );
    run(&repo, &["config", "filter.broken.smudge", "cat"]).await;
    let workspace = create(branch()).await.expect("the same name again");
    assert!(workspace.path.join("big.asset").exists());
}

#[tokio::test]
async fn removed_workspaces_are_made_again_on_their_branch() {
    let root = tempfile::tempdir().expect("temp dir");
    let repo = repository(root.path()).await;
    let main = head_commit(&repo).await.expect("a commit");
    let data_dir = root.path().join("data");
    for kind in [WorkspaceKind::Worktree, WorkspaceKind::Pasture] {
        let workspace = create(NewWorkspace {
            kind,
            repo: repo.clone(),
            data_dir: data_dir.clone(),
            base: None,
            branch: Some(format!("agentz/{}", kind.label().to_lowercase())),
            submodules: false,
        })
        .await
        .expect("creates");
        // Different for each, or both commits would be one and the project would have it.
        std::fs::write(workspace.path.join("work.txt"), kind.label()).expect("write");
        run(&workspace.path, &["add", "-A"]).await;
        run(&workspace.path, &["commit", "-q", "-m", "work"]).await;
        let head = head_commit(&workspace.path).await.expect("a commit");
        let removal = remove(&repo, &workspace, true).await.expect("removes");
        assert_eq!(removal, WorkspaceRemoval::Removed);
        assert!(!workspace.path.exists());

        // As noted before the branch was: it's the workspace's own.
        let was = CheckedOut {
            head: Some(head.clone()),
            ..Default::default()
        };
        recreate(&repo, &workspace, &was).await.expect("made again");
        assert_eq!(
            current_branch(&workspace.path).await.expect("branch"),
            workspace.branch
        );
        match kind {
            // The branch stayed in the project, with its commit.
            WorkspaceKind::Worktree => {
                assert_eq!(head_commit(&workspace.path).await, Some(head));
                assert!(workspace.path.join("work.txt").exists());
            }
            // The commit was the copy's alone, so it starts again from its base.
            WorkspaceKind::Pasture => {
                assert_eq!(head_commit(&workspace.path).await, Some(main.clone()));
                assert!(!workspace.path.join("work.txt").exists());
            }
        }
        assert!(
            recreate(&repo, &workspace, &was).await.is_err(),
            "it's there already"
        );
    }
}

/// An agent can switch branches in its workspace, whose work is on that one then: made again,
/// it goes on there, or at its commit when git can't check that branch out twice.
#[tokio::test]
async fn removed_workspaces_come_back_to_what_was_checked_out() {
    let root = tempfile::tempdir().expect("temp dir");
    let repo = repository(root.path()).await;
    let workspace = create(NewWorkspace {
        kind: WorkspaceKind::Worktree,
        repo: repo.clone(),
        data_dir: root.path().join("data"),
        base: None,
        branch: Some("agentz/fix".into()),
        submodules: false,
    })
    .await
    .expect("creates");
    let path = &workspace.path;
    run(path, &["checkout", "-q", "-b", "feature/real"]).await;
    std::fs::write(path.join("work.txt"), "work\n").expect("write");
    run(path, &["add", "-A"]).await;
    run(path, &["commit", "-q", "-m", "work"]).await;
    let head = head_commit(path).await;

    let was = CheckedOut::of(path).await;
    remove(&repo, &workspace, true).await.expect("removes");
    let on = recreate(&repo, &workspace, &was).await.expect("made again");
    assert_eq!(on.as_deref(), Some("feature/real"));
    assert_eq!(current_branch(path).await.expect("branch"), on);
    assert!(path.join("work.txt").exists());

    // The user took the branch over in the project's own folder.
    remove(&repo, &workspace, true).await.expect("removes");
    run(&repo, &["checkout", "-q", "feature/real"]).await;
    let on = recreate(&repo, &workspace, &was).await.expect("made again");
    assert_eq!(on, None);
    assert_eq!(head_commit(path).await, head);

    let was = CheckedOut::of(path).await;
    assert!(was.is_detached);
    remove(&repo, &workspace, true).await.expect("removes");
    let on = recreate(&repo, &workspace, &was).await.expect("made again");
    assert_eq!(on, None);
    assert_eq!(head_commit(path).await, head);
}
