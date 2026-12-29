//! Branches' tests: naming, fetching and renaming them.

use super::super::*;
use super::{repository, run};

#[test]
fn branches_are_named_after_titles_as_t3code_names_them() {
    assert_eq!(
        branch_for_title("Fix the login redirect!"),
        "agentz/fix-the-login-redirect"
    );
    assert_eq!(
        branch_for_title("  \"Quoted\" title / API  "),
        "agentz/quoted-title-/-api"
    );
    // Agents and macOS write curly quotes.
    assert_eq!(
        branch_for_title("Don’t retry “twice”"),
        "agentz/dont-retry-twice"
    );
    assert_eq!(branch_for_title("Émoji 🚀 time"), "agentz/moji-time");
    assert_eq!(branch_for_title("…"), "agentz/update");
    let long = branch_for_title(&"word ".repeat(30));
    assert_eq!(long.len(), "agentz/".len() + 64);
    let cut_at_a_dash = branch_for_title(&format!("{}-tail", "a".repeat(63)));
    assert_eq!(cut_at_a_dash, format!("agentz/{}", "a".repeat(63)));
}

#[tokio::test]
async fn origin_branches_follow_local_ones_and_are_fetched() {
    let root = tempfile::tempdir().expect("temp dir");
    let upstream = repository(root.path()).await;
    let origin = root.path().join("origin.git");
    let project = root.path().join("project");
    run(
        root.path(),
        &[
            "clone",
            "-q",
            "--bare",
            &upstream.to_string_lossy(),
            &origin.to_string_lossy(),
        ],
    )
    .await;
    run(
        root.path(),
        &[
            "clone",
            "-q",
            &origin.to_string_lossy(),
            &project.to_string_lossy(),
        ],
    )
    .await;
    run(&project, &["branch", "-q", "local-only"]).await;
    let data_dir = root.path().join("data");

    let listed = project_git(&project, &data_dir).await;
    assert!(listed.has_origin);
    assert_eq!(listed.default_branch.as_deref(), Some("main"));
    let branches: Vec<(&str, Option<&str>)> = listed
        .branches
        .iter()
        .map(|branch| (branch.name.as_str(), listed.mark(branch)))
        .collect();
    assert_eq!(
        branches
            .iter()
            .filter(|(_, mark)| *mark == Some("remote"))
            .count(),
        1
    );
    assert!(branches.contains(&("main", Some("current"))));
    assert!(branches.contains(&("local-only", None)));
    assert_eq!(branches.last(), Some(&("origin/main", Some("remote"))));

    // A teammate pushes a branch and a commit to main.
    run(&upstream, &["checkout", "-q", "-b", "teammate"]).await;
    run(
        &upstream,
        &["commit", "-q", "--allow-empty", "-m", "theirs"],
    )
    .await;
    run(&upstream, &["checkout", "-q", "main"]).await;
    std::fs::write(upstream.join("NEWS.md"), "news\n").expect("write");
    run(&upstream, &["add", "NEWS.md"]).await;
    run(&upstream, &["commit", "-q", "-m", "news"]).await;
    let origin_path = origin.to_string_lossy();
    run(&upstream, &["push", "-q", &origin_path, "teammate", "main"]).await;

    fetch_base(&project, "main").await.expect("fetches main");
    let listed = project_git(&project, &data_dir).await;
    assert!(
        !listed
            .branches
            .iter()
            .any(|branch| branch.name == "origin/teammate"),
        "only main was fetched"
    );
    let workspace = create(NewWorkspace {
        kind: WorkspaceKind::Worktree,
        repo: project.clone(),
        data_dir: data_dir.clone(),
        base: Some("origin/main".into()),
        branch: None,
        submodules: true,
    })
    .await
    .expect("creates");
    assert!(workspace.path.join("NEWS.md").exists());
    let upstream_branch = git(
        &workspace.path,
        &["rev-parse", "--abbrev-ref", "@{upstream}"],
        &[],
    )
    .await;
    assert!(upstream_branch.is_err(), "it doesn't track origin's main");

    fetch_origin(&project).await.expect("fetches");
    let listed = project_git(&project, &data_dir).await;
    assert!(
        listed
            .branches
            .iter()
            .any(|branch| branch.name == "origin/teammate" && branch.is_remote)
    );
    assert!(listed.branches.iter().any(|branch| branch.name
        == workspace.branch.clone().expect("a branch")
        && listed.mark(branch) == Some("worktree")));
}

/// Several threads started at once in worktrees from origin's branch each fetch it, and git has
/// all but the first of them fail on the ref it moved.
#[tokio::test]
async fn fetches_at_once_all_succeed() {
    let root = tempfile::tempdir().expect("temp dir");
    let upstream = repository(root.path()).await;
    let project = root.path().join("project");
    let (from, to) = (upstream.to_string_lossy(), project.to_string_lossy());
    run(root.path(), &["clone", "-q", &from, &to]).await;
    for round in 0..5 {
        let message = format!("work {round}");
        run(
            &upstream,
            &["commit", "-q", "--allow-empty", "-m", &message],
        )
        .await;
        let fetches = (0..8).map(|_| fetch_base(&project, "main"));
        for fetched in futures::future::join_all(fetches).await {
            fetched.expect("fetches");
        }
        let fetched = run(&project, &["rev-parse", "origin/main"]).await;
        assert_eq!(fetched, run(&upstream, &["rev-parse", "main"]).await);
    }
    // One that can't work isn't tried again.
    let before = crate::git::commands_in(&project);
    assert!(fetch_base(&project, "missing").await.is_err());
    assert_eq!(crate::git::commands_in(&project) - before, 1);
}

#[tokio::test]
async fn branches_are_renamed_unless_the_name_is_taken() {
    let root = tempfile::tempdir().expect("temp dir");
    let repo = repository(root.path()).await;
    let data_dir = root.path().join("data");
    let new = || NewWorkspace {
        kind: WorkspaceKind::Worktree,
        repo: repo.clone(),
        data_dir: data_dir.clone(),
        base: None,
        branch: None,
        submodules: true,
    };
    let first = create(new()).await.expect("creates");
    let second = create(new()).await.expect("creates");
    let temporary = second.branch.clone().expect("a branch");
    assert!(temporary.starts_with("agentz/"));
    let renamed = rename_branch(
        &repo,
        &first.path,
        &first.branch.clone().expect("a branch"),
        "agentz/fix-login",
    )
    .await
    .expect("renames");
    assert!(renamed);
    assert_eq!(
        current_branch(&first.path)
            .await
            .expect("branch")
            .as_deref(),
        Some("agentz/fix-login")
    );
    let renamed = rename_branch(&repo, &second.path, &temporary, "agentz/fix-login")
        .await
        .expect("checks");
    assert!(!renamed, "the name is taken");
    assert_eq!(
        current_branch(&second.path).await.expect("branch"),
        Some(temporary)
    );
}
