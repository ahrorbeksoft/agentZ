//! Removing workspaces: a folder goes whole, git's other worktrees stay known while their drive
//! is away, and what's on origin comes back with a pasture made again.

use super::super::removal::set_aside;
use super::super::*;
use super::{recreate, repository, run};
use agentz_protocol::workspace::WorkspaceRemoval;

async fn worktree(root: &Path, repo: &Path, branch: &str) -> Workspace {
    create(NewWorkspace {
        kind: WorkspaceKind::Worktree,
        repo: repo.to_path_buf(),
        data_dir: root.join("data"),
        base: None,
        branch: Some(branch.into()),
        submodules: false,
    })
    .await
    .expect("creates")
}

async fn pasture(root: &Path, repo: &Path) -> Workspace {
    create(NewWorkspace {
        kind: WorkspaceKind::Pasture,
        repo: repo.to_path_buf(),
        data_dir: root.join("data"),
        base: None,
        branch: Some("work".into()),
        submodules: false,
    })
    .await
    .expect("creates")
}

/// A workspace removed at the commit, on its own branch.
fn at(head: &str) -> CheckedOut {
    CheckedOut {
        head: Some(head.to_string()),
        ..Default::default()
    }
}

/// t3code's 45ec281e7: a worktree on a drive that isn't connected looks deleted to git, and
/// `git worktree prune` for another one would forget it, breaking it for when it's back.
#[tokio::test]
async fn only_the_worktree_asked_about_is_forgotten() {
    let root = tempfile::tempdir().expect("temp dir");
    let repo = repository(root.path()).await;
    let gone = worktree(root.path(), &repo, "gone").await;
    let drive = root.path().join("drive");
    std::fs::create_dir(&drive).expect("create");
    let away = drive.join("away");
    let away_arg = away.to_string_lossy();
    run(&repo, &["worktree", "add", "-q", "-b", "away", &away_arg]).await;
    let unplugged = root.path().join("unplugged");
    std::fs::rename(&drive, &unplugged).expect("rename");

    std::fs::remove_dir_all(&gone.path).expect("remove");
    recreate(&repo, &gone, &CheckedOut::default())
        .await
        .expect("made again");
    let removal = remove(&repo, &gone, false).await.expect("removes");
    assert_eq!(removal, WorkspaceRemoval::Removed);
    std::fs::create_dir_all(&gone.path).expect("create");
    std::fs::remove_dir(&gone.path).expect("remove");
    let removal = remove(&repo, &gone, false).await.expect("removes");
    assert_eq!(removal, WorkspaceRemoval::Removed);

    std::fs::rename(&unplugged, &drive).expect("rename");
    assert_eq!(run(&away, &["status", "--porcelain"]).await, "");
    let listed = run(&repo, &["worktree", "list"]).await;
    assert_eq!(listed.lines().count(), 2, "{listed}");

    // One a user deleted elsewhere doesn't keep the branch from being made again.
    let holder = root.path().join("holder");
    let holder_arg = holder.to_string_lossy();
    run(&repo, &["worktree", "add", "-q", &holder_arg, "gone"]).await;
    std::fs::remove_dir_all(&holder).expect("remove");
    recreate(&repo, &gone, &CheckedOut::default())
        .await
        .expect("made again");
}

/// A server stopped while git made a removed worktree again leaves part of it, locked as git
/// locks one it's still filling: that's cleared, and the worktree made anew. One that was
/// finished keeps what's been written there since.
#[tokio::test]
async fn half_of_a_worktree_made_again_is_cleared() {
    let root = tempfile::tempdir().expect("temp dir");
    let repo = repository(root.path()).await;
    let workspace = worktree(root.path(), &repo, "work").await;
    let path = workspace.path.to_string_lossy();
    run(
        &repo,
        &["worktree", "lock", "--reason", "initializing", &path],
    )
    .await;
    let is_whole = is_whole_or_cleared(&repo, &workspace, &CheckedOut::default(), false).await;
    assert!(is_whole.expect("looks at it"), "locked, but whole");
    std::fs::remove_file(workspace.path.join("README.md")).expect("remove");
    let index = run(
        &workspace.path,
        &["rev-parse", "--path-format=absolute", "--git-path", "index"],
    )
    .await;
    std::fs::remove_file(index.trim()).expect("remove");

    let is_whole = is_whole_or_cleared(&repo, &workspace, &CheckedOut::default(), false).await;
    assert!(!is_whole.expect("clears it"));
    recreate(&repo, &workspace, &CheckedOut::default())
        .await
        .expect("made again");
    assert!(workspace.path.join("README.md").exists());

    std::fs::write(workspace.path.join("newer.txt"), "newer\n").expect("write");
    let is_whole = is_whole_or_cleared(&repo, &workspace, &CheckedOut::default(), false).await;
    assert!(is_whole.expect("looks at it"));
    assert!(workspace.path.join("newer.txt").exists());
}

/// A pasture made again that's at its branch is whole, unless setup commands were to run in it:
/// the server may have stopped before they had.
#[tokio::test]
async fn a_pasture_whose_setup_commands_may_not_have_run_is_cleared() {
    let root = tempfile::tempdir().expect("temp dir");
    let repo = repository(root.path()).await;
    let pasture = super::super::create(NewWorkspace {
        kind: WorkspaceKind::Pasture,
        repo: repo.clone(),
        data_dir: root.path().join("data"),
        base: Some("main".into()),
        branch: Some("work".into()),
        submodules: false,
    })
    .await
    .expect("a pasture");
    let was = CheckedOut::of(&pasture.path).await;
    let is_whole = is_whole_or_cleared(&repo, &pasture, &was, false).await;
    assert!(is_whole.expect("looks at it"));
    let is_whole = is_whole_or_cleared(&repo, &pasture, &was, true).await;
    assert!(!is_whole.expect("clears it"));
    assert!(!pasture.path.exists());
}

/// t3code's 0d413237b: git deletes a worktree file by file, so a server stopped meanwhile left
/// half of one, where the thread's next turn went on. Its folder goes in one step here, and what
/// that leaves is deleted later.
#[tokio::test]
async fn a_removal_that_stops_halfway_leaves_no_half_checkout() {
    let root = tempfile::tempdir().expect("temp dir");
    let repo = repository(root.path()).await;
    let workspace = worktree(root.path(), &repo, "work").await;
    // Stopped as it had deleted some of it.
    let aside = set_aside(&workspace.path).await.expect("moves");
    std::fs::remove_file(aside.join("README.md")).expect("remove");
    assert!(!workspace.path.exists());

    recreate(&repo, &workspace, &CheckedOut::default())
        .await
        .expect("made again");
    assert_eq!(run(&workspace.path, &["status", "--porcelain"]).await, "");
    assert!(workspace.path.join("README.md").exists());
    std::fs::write(workspace.path.join("newer.txt"), "newer\n").expect("write");

    delete_leftovers(&root.path().join("data")).await;
    assert!(!aside.exists());
    assert!(workspace.path.join("newer.txt").exists());
}

/// What git keeps isn't deleted, whole or in part: a locked worktree, or a folder that isn't one.
#[tokio::test]
async fn a_locked_worktree_and_a_folder_of_the_users_stay() {
    let root = tempfile::tempdir().expect("temp dir");
    let repo = repository(root.path()).await;
    let workspace = worktree(root.path(), &repo, "work").await;
    let path_arg = workspace.path.to_string_lossy();
    run(
        &repo,
        &["worktree", "lock", "--reason", "on a stick", &path_arg],
    )
    .await;
    let removal = remove(&repo, &workspace, false).await.expect("checks");
    let kept = "This worktree is locked (on a stick). Unlock it with `git worktree unlock` first.";
    assert_eq!(removal, WorkspaceRemoval::NeedsConfirmation(kept.into()));
    let error = remove(&repo, &workspace, true).await.expect_err("locked");
    assert_eq!(format!("{error:#}"), kept);
    assert!(workspace.path.join("README.md").exists());

    let folder = repo.join("src");
    std::fs::create_dir(&folder).expect("create");
    let not_one = Workspace {
        path: folder.clone(),
        ..workspace
    };
    remove(&repo, &not_one, true)
        .await
        .expect_err("not a worktree");
    assert!(folder.exists());
}

/// A pasture whose work was pushed from there goes without asking, and comes back with it,
/// though the project never fetched it.
#[tokio::test]
async fn a_pasture_is_made_again_with_what_it_pushed() {
    let root = tempfile::tempdir().expect("temp dir");
    let repo = repository(root.path()).await;
    run(
        root.path(),
        &["clone", "-q", "--bare", "demo", "origin.git"],
    )
    .await;
    let origin = root.path().join("origin.git");
    run(
        &repo,
        &["remote", "add", "origin", &origin.to_string_lossy()],
    )
    .await;
    let pasture = pasture(root.path(), &repo).await;
    std::fs::write(pasture.path.join("work.txt"), "work\n").expect("write");
    run(&pasture.path, &["add", "-A"]).await;
    run(&pasture.path, &["commit", "-q", "-m", "work"]).await;
    run(&pasture.path, &["push", "-q", "origin", "work"]).await;
    let head = head_commit(&pasture.path).await.expect("a commit");
    assert!(!has_commit(&repo, &head).await);

    let removal = remove(&repo, &pasture, false).await.expect("removes");
    assert_eq!(removal, WorkspaceRemoval::Removed);
    recreate(&repo, &pasture, &at(&head))
        .await
        .expect("made again");
    assert!(pasture.path.join("work.txt").exists());
    assert_eq!(
        current_branch(&pasture.path).await.expect("branch"),
        Some("work".into())
    );
}

/// What the pasture alone knows how to fetch, as from a fork's remote added there, couldn't come
/// back with it, so it stays. A remote the project has too will do, whichever it is.
#[tokio::test]
async fn a_pasture_comes_back_only_from_a_remote_the_project_has() {
    let root = tempfile::tempdir().expect("temp dir");
    let repo = repository(root.path()).await;
    let fork = root.path().join("fork.git");
    let fork_arg = fork.to_string_lossy();
    run(root.path(), &["clone", "-q", "--bare", "demo", "fork.git"]).await;
    let pasture = pasture(root.path(), &repo).await;
    run(&pasture.path, &["remote", "add", "fork", &fork_arg]).await;
    std::fs::write(pasture.path.join("work.txt"), "work\n").expect("write");
    run(&pasture.path, &["add", "-A"]).await;
    run(&pasture.path, &["commit", "-q", "-m", "work"]).await;
    run(&pasture.path, &["push", "-q", "fork", "work"]).await;
    let head = head_commit(&pasture.path).await.expect("a commit");
    assert_eq!(
        losses(&repo, &pasture).await.expect("reads"),
        [Loss::Commits {
            on: vec!["work".into()],
            of_project: true,
        }]
    );

    run(&repo, &["remote", "add", "theirs", &fork_arg]).await;
    let removal = remove(&repo, &pasture, false).await.expect("removes");
    assert_eq!(removal, WorkspaceRemoval::Removed);

    // Offline, it waits rather than go on without the work.
    let offline = root.path().join("offline.git");
    std::fs::rename(&fork, &offline).expect("rename");
    recreate(&repo, &pasture, &at(&head))
        .await
        .expect_err("its commit can't be fetched");
    assert!(!pasture.path.exists());
    std::fs::rename(&offline, &fork).expect("rename");
    recreate(&repo, &pasture, &at(&head))
        .await
        .expect("made again");
    assert!(pasture.path.join("work.txt").exists());

    // A branch deleted there since, as once it's merged, starts again from its base.
    remove(&repo, &pasture, true).await.expect("removes");
    recreate(&repo, &pasture, &at(&"1".repeat(40)))
        .await
        .expect("made again");
    assert!(!pasture.path.join("work.txt").exists());
}

#[test]
fn a_missing_folder_is_deleted_or_away_with_its_drive() {
    let root = tempfile::tempdir().expect("temp dir");
    let root = dunce::canonicalize(root.path()).expect("resolves");
    let data_dir = root.join("data");
    let workspace = data_dir.join("worktrees/shop/fix-login");
    std::fs::create_dir_all(&workspace).expect("create");
    assert!(!may_be_away(&workspace, &data_dir));
    std::fs::remove_dir(&workspace).expect("remove");
    assert!(!may_be_away(&workspace, &data_dir), "only it was deleted");

    // A drive's mount point without the drive has nothing in it.
    std::fs::remove_dir(data_dir.join("worktrees/shop")).expect("remove");
    assert!(may_be_away(&workspace, &data_dir));
    std::fs::create_dir(data_dir.join("worktrees/other")).expect("create");
    assert!(!may_be_away(&workspace, &data_dir), "another project's is");
    std::fs::remove_dir_all(data_dir.join("worktrees")).expect("remove");
    assert!(!may_be_away(&workspace, &data_dir), "all were deleted");

    // `worktrees` is a link to a folder on a drive, whose mount point went with it.
    let linked = root.join("Volumes/Work/shop/fix-login");
    assert!(may_be_away(&linked, &data_dir));
    std::fs::create_dir_all(root.join("Volumes")).expect("create");
    assert!(may_be_away(&linked, &data_dir));
}
