//! Threads' diffs: against the base branch, and per turn from checkpoints.

use super::*;

/// The thread inspector's git requests act on the thread's checkout, and a switch shows the
/// new branch before its answer.
#[tokio::test(flavor = "multi_thread")]
async fn thread_branches_commits_and_diff_against_the_base() {
    if child_process::output(tokio::process::Command::new("git").arg("--version"))
        .await
        .is_err()
    {
        return;
    }
    let Some(server) = TestServer::start() else {
        return;
    };
    let repository = server.project_dir.path();
    git(repository, &["init", "-q", "-b", "main"]).await;
    git(repository, &["config", "user.name", "Test"]).await;
    git(repository, &["config", "user.email", "test@example.com"]).await;
    git(repository, &["config", "commit.gpgsign", "false"]).await;
    std::fs::write(repository.join("README.md"), "one\n").expect("a file");
    git(repository, &["add", "."]).await;
    git(repository, &["commit", "-q", "-m", "first"]).await;

    let mut client = server.connect().await;
    let Response::Session(session) = client.ok(Request::SubscribeSession).await else {
        panic!("expected a session snapshot");
    };
    client.projects = Some(session.projects);
    let project_id = client.add_project(repository).await;
    let thread = client.create_thread_in(project_id).await;

    let Response::Branches {
        current,
        base_ref,
        branches,
    } = client.ok(Request::ListBranches { thread_id: thread }).await
    else {
        panic!("expected branches");
    };
    assert_eq!(current.as_deref(), Some("main"));
    // No remote, so the base is the local default branch.
    assert_eq!(base_ref.as_deref(), Some("main"));
    assert_eq!(branches, ["main"]);

    client
        .ok(Request::SwitchBranch {
            thread_id: thread,
            branch: "feature".into(),
            create: true,
        })
        .await;
    let shown_branch = |client: &TestClient| {
        let projects = client.projects.as_ref()?;
        let project = projects
            .projects
            .iter()
            .find(|project| project.id == project_id)?;
        projects
            .git_heads
            .iter()
            .find(|(folder, _)| *folder == project.path)
            .map(|(_, head)| head.branch.clone())
    };
    assert_eq!(shown_branch(&client).as_deref(), Some("feature"));
    assert_eq!(
        git(repository, &["branch", "--show-current"]).await.trim(),
        "feature"
    );
    let error = client
        .request(Request::SwitchBranch {
            thread_id: thread,
            branch: "missing".into(),
            create: false,
        })
        .await
        .expect_err("no such branch");
    assert_eq!(error.message, "There's no branch \"missing\".");

    std::fs::write(repository.join("README.md"), "one\ntwo\n").expect("a change");
    std::fs::write(repository.join("new.txt"), "new\n").expect("a file");
    let diff = client.thread_diff(thread, DiffScope::AgainstBase).await;
    assert_eq!(diff.base_ref.as_deref(), Some("main"));
    assert_eq!((diff.added, diff.removed), (2, 0));
    assert_eq!(
        diff_files(&diff),
        [
            ("README.md", FileChange::Modified, 1, 0),
            ("new.txt", FileChange::Added, 1, 0),
        ]
    );
    // The panel's row counts them without the patch.
    assert_eq!(
        client
            .ok(Request::ThreadChanges {
                thread_id: thread,
                scope: DiffScope::AgainstBase,
            })
            .await,
        Response::ThreadChanges {
            changes: projects::TaskChanges {
                files: 2,
                additions: 2,
                deletions: 0,
            },
            base_ref: Some("main".into()),
        }
    );

    let Response::GitCommitted { sha, pushed } = client
        .ok(Request::GitCommit {
            thread_id: thread,
            message: "Add a line".into(),
            push: false,
        })
        .await
    else {
        panic!("expected a commit");
    };
    assert!(!pushed);
    assert_eq!(git(repository, &["rev-parse", "HEAD"]).await.trim(), sha);
    // Committed, the changes still count against the base.
    let diff = client.thread_diff(thread, DiffScope::AgainstBase).await;
    assert_eq!((diff.added, diff.removed), (2, 0));
    let error = client
        .request(Request::GitCommit {
            thread_id: thread,
            message: "Again".into(),
            push: false,
        })
        .await
        .expect_err("nothing to commit");
    assert_eq!(
        error.message,
        "Worktree is clean. Make changes before committing."
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn turns_are_checkpointed_for_diffs() {
    if child_process::output(tokio::process::Command::new("git").arg("--version"))
        .await
        .is_err()
    {
        return;
    }
    let Some(server) = TestServer::start() else {
        return;
    };
    let repository = server.project_dir.path();
    git(repository, &["init", "-q", "-b", "main"]).await;
    git(repository, &["config", "user.name", "Test"]).await;
    git(repository, &["config", "user.email", "test@example.com"]).await;
    std::fs::write(repository.join("README.md"), "one\n").expect("a file");
    git(repository, &["add", "."]).await;
    git(repository, &["commit", "-q", "-m", "first"]).await;

    let mut client = server.connect().await;
    assert!(
        client
            .welcome
            .capabilities
            .iter()
            .any(|capability| capability == agentz_protocol::CAPABILITY_THREAD_DIFF)
    );
    let Response::Session(session) = client.ok(Request::SubscribeSession).await else {
        panic!("expected a session snapshot");
    };
    client.projects = Some(session.projects);
    let project_id = client.add_project(repository).await;
    let thread = client.create_thread_in(project_id).await;
    client.wait_until_ready(thread).await;
    let diff = client.thread_diff(thread, DiffScope::All).await;
    assert_eq!((diff.status, diff.turns), (DiffStatus::NoTurns, 0));

    client
        .prompt_and_wait(thread, "write src/a.txt hello")
        .await;
    let diff = client.thread_diff(thread, DiffScope::All).await;
    assert_eq!((diff.status.clone(), diff.turns), (DiffStatus::Ready, 1));
    assert_eq!(
        diff_files(&diff),
        vec![("src/a.txt", FileChange::Added, 1, 0)]
    );

    client.prompt_and_wait(thread, "write README.md two").await;
    let latest = client.thread_diff(thread, DiffScope::LatestTurn).await;
    assert_eq!(latest.turns, 2);
    assert_eq!(
        diff_files(&latest),
        vec![("README.md", FileChange::Modified, 1, 1)]
    );
    let all = client.thread_diff(thread, DiffScope::All).await;
    assert_eq!(
        diff_files(&all),
        vec![
            ("README.md", FileChange::Modified, 1, 1),
            ("src/a.txt", FileChange::Added, 1, 0),
        ]
    );
    // The user's branch has no new commits.
    assert_eq!(
        git(repository, &["rev-list", "--count", "HEAD"])
            .await
            .trim(),
        "1"
    );

    // One earlier turn, and the turns there are to pick from.
    let first = client.thread_diff(thread, DiffScope::Turn(1)).await;
    assert_eq!(
        diff_files(&first),
        vec![("src/a.txt", FileChange::Added, 1, 0)]
    );
    let numbers: Vec<u32> = first
        .finished_turns
        .iter()
        .map(|turn| turn.number)
        .collect();
    assert_eq!(numbers, [1, 2]);

    // t3code's working tree: everything uncommitted, untracked files too, as it is now.
    std::fs::write(repository.join("notes.txt"), "todo\n").expect("a file");
    let working_tree = client.thread_diff(thread, DiffScope::WorkingTree).await;
    assert_eq!(
        diff_files(&working_tree),
        vec![
            ("README.md", FileChange::Modified, 1, 1),
            ("notes.txt", FileChange::Added, 1, 0),
            ("src/a.txt", FileChange::Added, 1, 0),
        ]
    );
    assert!(matches!(
        working_tree.restore,
        RestoreAvailability::Unavailable(_)
    ));
    std::fs::remove_file(repository.join("notes.txt")).expect("removed");

    // t3code's branch changes: on main there's no base to compare with.
    let branch = client.thread_diff(thread, DiffScope::Branch).await;
    assert_eq!((branch.base_ref.clone(), branch.files.len()), (None, 0));

    // Agents read diffs too.
    let files = client
        .tool(
            thread,
            "agentz_thread_diff",
            json!({"scope": "latest_turn", "format": "files"}),
        )
        .await;
    assert_eq!(files["status"], json!("ready"));
    assert_eq!(files["files"][0]["path"], json!("README.md"));
    assert_eq!(files["files"][0]["change"], json!("modified"));
    assert!(files.get("patch").is_none());
    let patch = client
        .tool(thread, "agentz_thread_diff", json!({"threadId": thread.0}))
        .await;
    let text = patch["patch"].as_str().unwrap_or_default();
    assert!(text.contains("+two") && text.contains("+hello"), "{text}");

    // A folder outside git has no checkpoints.
    let plain = tempfile::tempdir().expect("temp dir");
    let plain_project = client.add_project(plain.path()).await;
    let plain_thread = client.create_thread_in(plain_project).await;
    client.wait_until_ready(plain_thread).await;
    client.prompt_and_wait(plain_thread, "write a.txt hi").await;
    let diff = client.thread_diff(plain_thread, DiffScope::All).await;
    assert_eq!(diff.status, DiffStatus::NotRepository);

    // Deleting the thread removes its checkpoints.
    assert!(
        !git(repository, &["for-each-ref", "refs/agentz/"])
            .await
            .is_empty()
    );
    client.ok(Request::DeleteThread(thread)).await;
    tokio::time::timeout(TIMEOUT, async {
        while !git(repository, &["for-each-ref", "refs/agentz/"])
            .await
            .is_empty()
        {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("the checkpoints are removed");
}

/// A branch switch refuses while another thread works in the same checkout, in its folder or
/// in a subfolder reached through a link, since it would swap the files under that turn. The
/// thread switched itself doesn't count.
#[tokio::test(flavor = "multi_thread")]
async fn a_branch_switch_refuses_while_another_thread_works_in_the_checkout() {
    if child_process::output(tokio::process::Command::new("git").arg("--version"))
        .await
        .is_err()
    {
        return;
    }
    let Some(server) = TestServer::start() else {
        return;
    };
    let repository = server.project_dir.path();
    git(repository, &["init", "-q", "-b", "main"]).await;
    git(repository, &["config", "user.name", "Test"]).await;
    git(repository, &["config", "user.email", "test@example.com"]).await;
    git(repository, &["config", "commit.gpgsign", "false"]).await;
    std::fs::create_dir(repository.join("app")).expect("a subfolder");
    std::fs::write(repository.join("app/main.rs"), "fn main() {}\n").expect("a file");
    git(repository, &["add", "."]).await;
    git(repository, &["commit", "-q", "-m", "first"]).await;
    git(repository, &["branch", "other"]).await;
    let links = tempfile::tempdir().expect("temp dir");
    let link = links.path().join("app");
    #[cfg(unix)]
    std::os::unix::fs::symlink(repository.join("app"), &link).expect("a link");
    #[cfg(not(unix))]
    let link = repository.join("app");

    let mut client = server.connect().await;
    client.ok(Request::SubscribeSession).await;
    let project_id = client.add_project(repository).await;
    let switched = client.create_thread_in(project_id).await;
    let working = client.create_thread_in(project_id).await;
    let linked_project = client.add_project(&link).await;
    let linked = client.create_thread_in(linked_project).await;
    let switch = || Request::SwitchBranch {
        thread_id: switched,
        branch: "other".into(),
        create: false,
    };
    let refusal = |client: &TestClient, thread_id| {
        let title = client
            .project_thread(thread_id)
            .map(|thread| thread.title.clone())
            .unwrap_or_default();
        format!(
            "\"{title}\" is still working in this checkout. Wait for it to finish, or use a \
             worktree for a separate branch."
        )
    };

    for thread_id in [working, linked] {
        client.wait_until_ready(thread_id).await;
        client.start_waiting_turn(thread_id).await;
        let error = client
            .request(switch())
            .await
            .expect_err("another thread works in the checkout");
        assert_eq!(error.message, refusal(&client, thread_id));
        assert_eq!(
            git(repository, &["branch", "--show-current"]).await.trim(),
            "main"
        );
        client.answer_permission(thread_id).await;
        let connection = ConnectionId::Thread(thread_id);
        client
            .wait_until(|client| !client.thread(connection).is_working())
            .await;
    }

    client.wait_until_ready(switched).await;
    client.start_waiting_turn(switched).await;
    client.ok(switch()).await;
    assert_eq!(
        git(repository, &["branch", "--show-current"]).await.trim(),
        "other"
    );
}

/// The Commit block's push can be stopped while git waits on the remote: the push answers as
/// stopped and the commit stays (`design/upstream-features/`, topic 8 A).
#[tokio::test(flavor = "multi_thread")]
async fn a_push_can_be_stopped() {
    if child_process::output(tokio::process::Command::new("git").arg("--version"))
        .await
        .is_err()
    {
        return;
    }
    let Some(server) = TestServer::start() else {
        return;
    };
    let repository = server.project_dir.path();
    git(repository, &["init", "-q", "-b", "main"]).await;
    git(repository, &["config", "user.name", "Test"]).await;
    git(repository, &["config", "user.email", "test@example.com"]).await;
    git(repository, &["config", "commit.gpgsign", "false"]).await;
    // A remote that never answers, as one that's down or waits for a login does.
    git(repository, &["config", "core.sshCommand", "sleep 60 #"]).await;
    git(
        repository,
        &["remote", "add", "origin", "ssh://example.invalid/repo.git"],
    )
    .await;
    std::fs::write(repository.join("README.md"), "one\n").expect("a file");

    let mut client = server.connect().await;
    let mut stopper = server.connect().await;
    let Response::Session(session) = client.ok(Request::SubscribeSession).await else {
        panic!("expected a session snapshot");
    };
    client.projects = Some(session.projects);
    let project_id = client.add_project(repository).await;
    let thread = client.create_thread_in(project_id).await;
    let Response::GitCommitted { sha, pushed } = client
        .ok(Request::GitCommit {
            thread_id: thread,
            message: "First".into(),
            push: false,
        })
        .await
    else {
        panic!("expected a commit");
    };
    assert!(!pushed);

    let started = Instant::now();
    let (pushed, stopped) = tokio::join!(
        client.request(Request::GitPush { thread_id: thread }),
        async {
            tokio::time::sleep(Duration::from_secs(1)).await;
            stopper
                .request(Request::StopGitPush { thread_id: thread })
                .await
        }
    );
    assert_eq!(stopped.expect("Stop is answered"), Response::Ok);
    assert_eq!(
        pushed.expect("the push is answered"),
        Response::GitPushed { stopped: true }
    );
    assert!(started.elapsed() < Duration::from_secs(30), "git was ended");
    assert_eq!(git(repository, &["rev-parse", "HEAD"]).await.trim(), sha);

    // A Stop with no push running does nothing.
    assert_eq!(
        client.ok(Request::StopGitPush { thread_id: thread }).await,
        Response::Ok
    );
}
