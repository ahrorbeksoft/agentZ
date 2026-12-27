//! Workspaces' tests: reading worktree lists, and making, removing and remaking worktrees,
//! with the helpers that make repositories; pastures', branches', and those of what removing
//! loses and leaves are under `tests/`.

use agentz_protocol::workspace::{Checkout, WorkspaceRemoval};

use super::branches::local_branches;
use super::checkouts::parse_worktree_list;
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
    assert_eq!(
        parse_worktree_list(output),
        vec![
            Checkout {
                path: PathBuf::from("/repo/main"),
                branch: Some("main".into()),
                kind: None,
            },
            Checkout {
                path: PathBuf::from("/repo/issue"),
                branch: Some("agentz/issue".into()),
                kind: Some(WorkspaceKind::Worktree),
            },
            Checkout {
                path: PathBuf::from("/repo/detached"),
                branch: None,
                kind: Some(WorkspaceKind::Worktree),
            },
        ]
    );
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
    switch_copy(&repo, "agentz/copy", "release", false)
        .await
        .expect("switches");
    assert_eq!(run(&repo, &["rev-parse", "HEAD"]).await, release);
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

        recreate(&repo, &workspace, Some(&head))
            .await
            .expect("made again");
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
            recreate(&repo, &workspace, None).await.is_err(),
            "it's there already"
        );
    }
}
