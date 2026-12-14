//! Pastures' tests: cloning, removing, syncing and bringing work back, and `.cow.json`'s
//! patterns.

#[cfg(target_os = "macos")]
use agentz_protocol::workspace::PastureSupport;

use super::super::pastures::expand_pattern;
use super::super::*;
use super::{repository, run};

#[cfg(target_os = "macos")]
#[tokio::test]
async fn pastures_clone_everything_and_bring_work_back() {
    let root = tempfile::tempdir().expect("temp dir");
    let repo = repository(root.path()).await;
    let data_dir = root.path().join("data");
    std::fs::write(repo.join(".env"), "SECRET=1\n").expect("write");
    std::fs::write(repo.join("server.pid"), "123\n").expect("write");
    std::fs::create_dir_all(repo.join("target/debug")).expect("create");
    std::fs::write(repo.join("target/debug/app"), "binary").expect("write");
    std::fs::create_dir_all(repo.join("dist")).expect("create");
    std::fs::write(
        repo.join(".cow.json"),
        r#"{"post_clone": {"remove": ["dist"], "run": ["touch ready"]}}"#,
    )
    .expect("write");
    run(&repo, &["worktree", "add", "-q", "-b", "other", "../other"]).await;

    assert_eq!(
        project_git(&repo, &data_dir).await.pastures,
        PastureSupport::CopyOnWrite
    );
    let pasture = create(NewWorkspace {
        kind: WorkspaceKind::Pasture,
        repo: repo.clone(),
        data_dir: data_dir.clone(),
        base: Some("main".into()),
        branch: None,
        submodules: true,
    })
    .await
    .expect("creates");
    let path = &pasture.path;
    let branch = pasture.branch.clone().expect("branch");
    assert!(branch.starts_with("agentz/"));
    assert_eq!(
        current_branch(path).await.expect("branch"),
        Some(branch.clone())
    );
    assert!(path.join(".env").exists(), "untracked files come along");
    assert!(
        !path.join("server.pid").exists(),
        "runtime files are removed"
    );
    assert!(!path.join("target").exists(), "build output is skipped");
    assert!(!path.join("dist").exists(), ".cow.json removes");
    assert!(path.join("ready").exists(), ".cow.json runs");
    assert!(!path.join(".git/worktrees").exists());
    let worktrees = run(path, &["worktree", "list"]).await;
    assert_eq!(worktrees.lines().count(), 1, "{worktrees}");

    // The project moves on; the pasture commits.
    std::fs::write(repo.join("CHANGELOG.md"), "# Changes\n").expect("write");
    run(&repo, &["add", "CHANGELOG.md"]).await;
    run(&repo, &["commit", "-q", "-m", "changelog"]).await;
    std::fs::write(path.join("feature.txt"), "new\n").expect("write");
    run(path, &["add", "feature.txt"]).await;
    run(path, &["commit", "-q", "-m", "feature"]).await;

    let removal = remove(&repo, &pasture, false).await.expect("checks");
    assert!(matches!(removal, WorkspaceRemoval::NeedsConfirmation(_)));

    sync(&repo, path, "main", false).await.expect("syncs");
    assert!(path.join("CHANGELOG.md").exists());
    bring_back(&repo, path, &branch).await.expect("brings back");
    let log = run(&repo, &["log", "--format=%s", &branch]).await;
    assert_eq!(
        log.lines().collect::<Vec<_>>(),
        ["feature", "changelog", "init"]
    );

    // Untracked files left from the clone.
    std::fs::remove_file(path.join("ready")).expect("remove");
    std::fs::remove_file(path.join(".cow.json")).expect("remove");
    let removal = remove(&repo, &pasture, false).await.expect("removes");
    assert_eq!(removal, WorkspaceRemoval::Removed);
    assert!(!path.exists());
}

/// A pasture's commits on a branch it isn't on, or in a stash, go with it too.
#[tokio::test]
async fn removing_a_pasture_asks_for_commits_on_its_other_branches_and_stashes() {
    let root = tempfile::tempdir().expect("temp dir");
    let repo = repository(root.path()).await;
    // A second clone stands in for a pasture, which works the same on any file system.
    let path = root.path().join("pasture");
    let path_arg = path.to_string_lossy().into_owned();
    run(
        root.path(),
        &["clone", "-q", &repo.to_string_lossy(), &path_arg],
    )
    .await;
    let pasture = Workspace {
        kind: WorkspaceKind::Pasture,
        path: path.clone(),
        branch: Some("main".into()),
        base: None,
        created_at: SystemTime::now(),
        removed: false,
    };
    assert!(!has_own_commits(&repo, &path).await);

    run(&path, &["checkout", "-q", "-b", "valuable"]).await;
    std::fs::write(path.join("valuable.txt"), "the only copy\n").expect("write");
    run(&path, &["add", "valuable.txt"]).await;
    run(&path, &["commit", "-q", "-m", "valuable"]).await;
    run(&path, &["checkout", "-q", "main"]).await;
    let removal = remove(&repo, &pasture, false).await.expect("checks");
    assert!(
        matches!(removal, WorkspaceRemoval::NeedsConfirmation(_)),
        "{removal:?}"
    );

    // Once the project has the branch, a stash is still the pasture's own.
    run(&repo, &["fetch", "-q", &path_arg, "valuable:valuable"]).await;
    assert!(!has_own_commits(&repo, &path).await);
    std::fs::write(path.join("README.md"), "# Stashed\n").expect("write");
    run(&path, &["stash", "-q"]).await;
    assert!(has_own_commits(&repo, &path).await);
    assert!(path.exists());
}

#[tokio::test]
async fn sync_undoes_conflicts() {
    let root = tempfile::tempdir().expect("temp dir");
    let repo = repository(root.path()).await;
    // A second clone stands in for a pasture, which works the same on any file system.
    let pasture = root.path().join("pasture");
    run(
        root.path(),
        &[
            "clone",
            "-q",
            &repo.to_string_lossy(),
            &pasture.to_string_lossy(),
        ],
    )
    .await;
    std::fs::write(repo.join("README.md"), "# Project\n").expect("write");
    run(&repo, &["commit", "-q", "-am", "project"]).await;
    std::fs::write(pasture.join("README.md"), "# Pasture\n").expect("write");
    run(&pasture, &["commit", "-q", "-am", "pasture"]).await;

    let error = sync(&repo, &pasture, "main", false)
        .await
        .expect_err("conflicts");
    assert!(format!("{error:#}").contains("README.md"), "{error:#}");
    assert_eq!(
        std::fs::read_to_string(pasture.join("README.md")).expect("read"),
        "# Pasture\n"
    );
    assert!(run(&pasture, &["status", "--porcelain"]).await.is_empty());
}

#[tokio::test]
async fn copies_switch_to_their_base_leaving_out_what_does_not_fit() {
    let root = tempfile::tempdir().expect("temp dir");
    let repo = repository(root.path()).await;
    run(&repo, &["checkout", "-q", "-b", "other"]).await;
    std::fs::write(repo.join("README.md"), "# Other\n").expect("write");
    std::fs::write(repo.join("added.txt"), "theirs\n").expect("write");
    run(&repo, &["add", "-A"]).await;
    run(&repo, &["commit", "-q", "-m", "other"]).await;
    run(&repo, &["checkout", "-q", "main"]).await;
    // A copy of a project with changes that don't fit `other`, and one that does.
    std::fs::write(repo.join("README.md"), "# Mine\n").expect("write");
    std::fs::write(repo.join("added.txt"), "mine\n").expect("write");
    std::fs::write(repo.join(".gitignore"), ".env\n").expect("write");

    switch_copy(&repo, "agentz/copy", "other", false)
        .await
        .expect("switches");
    assert_eq!(
        current_branch(&repo).await.expect("branch").as_deref(),
        Some("agentz/copy")
    );
    assert_eq!(
        std::fs::read_to_string(repo.join("README.md")).expect("read"),
        "# Other\n"
    );
    assert_eq!(
        std::fs::read_to_string(repo.join("added.txt")).expect("read"),
        "theirs\n"
    );
    assert_eq!(
        std::fs::read_to_string(repo.join(".gitignore")).expect("read"),
        ".env\n",
        "a change that fits is kept"
    );
}

#[test]
fn patterns_expand_one_folder_at_a_time() {
    let root = tempfile::tempdir().expect("temp dir");
    for folder in ["apps/web/dist", "apps/api/dist", "apps/api/src"] {
        std::fs::create_dir_all(root.path().join(folder)).expect("create");
    }
    let mut matches = expand_pattern(root.path(), "apps/*/dist").expect("expands");
    matches.sort();
    assert_eq!(
        matches,
        vec![
            root.path().join("apps/api/dist"),
            root.path().join("apps/web/dist")
        ]
    );
    assert!(expand_pattern(root.path(), "../outside").is_err());
}

/// A link to a folder outside isn't gone through, so a pattern can't remove what it
/// points at; the link itself can be removed.
#[cfg(unix)]
#[test]
fn patterns_dont_go_through_links_to_folders() {
    let root = tempfile::tempdir().expect("temp dir");
    let clone = root.path().join("clone");
    let outside = root.path().join("outside");
    std::fs::create_dir_all(outside.join("dist")).expect("create");
    std::fs::create_dir_all(clone.join("apps")).expect("create");
    std::os::unix::fs::symlink(&outside, clone.join("linked")).expect("link");
    std::os::unix::fs::symlink(&outside, clone.join("apps/linked")).expect("link");
    for pattern in ["linked/*", "linked/dist", "apps/*/dist"] {
        assert_eq!(
            expand_pattern(&clone, pattern).expect("expands"),
            Vec::<PathBuf>::new(),
            "{pattern}"
        );
    }
    assert_eq!(
        expand_pattern(&clone, "linked").expect("expands"),
        vec![clone.join("linked")]
    );
}
