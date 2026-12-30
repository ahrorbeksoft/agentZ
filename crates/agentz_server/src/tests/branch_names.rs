//! A branch name that's taken (`design/upstream-features/`, topic 11 B): agents' get the first
//! free suffix, named in their tool's answer; the user's are refused.

use super::*;

#[tokio::test(flavor = "multi_thread")]
async fn agents_taken_branch_names_get_a_free_suffix() {
    let Some(server) = TestServer::start() else {
        return;
    };
    let repository = server.project_dir.path();
    make_repository(repository, &[("README.md", "one\n")]).await;
    git(repository, &["branch", "fix-login"]).await;

    let mut client = server.connect().await;
    let Response::Session(session) = client.ok(Request::SubscribeSession).await else {
        panic!("expected a session snapshot");
    };
    client.projects = Some(session.projects);
    let project_id = client.add_project(repository).await;
    let thread = client.create_thread_in(project_id).await;
    client.wait_until_ready(thread).await;

    // A launched thread asking for a taken branch gets the next free one.
    let launched = client
        .tool(
            thread,
            "agentz_thread_launch",
            json!({"workspaceStrategy": {"type": "worktree", "branch": "fix-login"}}),
        )
        .await;
    assert_eq!(launched["workspace"]["type"], json!("worktree"));
    assert_eq!(launched["workspace"]["branch"], json!("fix-login-2"));
    assert_eq!(launched["workspace"]["requestedBranch"], json!("fix-login"));
    let launched_id = ThreadId(launched["threadId"].as_u64().expect("a thread id"));
    let folder = client
        .project_thread(launched_id)
        .and_then(|thread| thread.workspace.clone())
        .expect("the launched thread works in a worktree");
    assert!(folder.ends_with("fix-login-2"), "{}", folder.display());
    assert_eq!(
        git(&folder, &["branch", "--show-current"]).await.trim(),
        "fix-login-2"
    );

    // So does a delegated task, after that one.
    let delegated = client
        .tool(
            thread,
            "agentz_subthread_start",
            json!({"task": "hello", "workspaceStrategy": {"type": "worktree", "branch": "fix-login"}}),
        )
        .await;
    assert_eq!(delegated["workspace"]["branch"], json!("fix-login-3"));
    assert_eq!(
        delegated["workspace"]["requestedBranch"],
        json!("fix-login")
    );

    // A free name is used as asked, and the answer says only what it got.
    let free = client
        .tool(
            thread,
            "agentz_thread_launch",
            json!({"workspaceStrategy": {"type": "worktree", "branch": "fix-signup"}}),
        )
        .await;
    assert_eq!(free["workspace"]["branch"], json!("fix-signup"));
    assert!(free["workspace"].get("requestedBranch").is_none());

    // A name the user types is refused, so they choose.
    let refused = client
        .request(Request::CreateTerminalThread {
            project_id,
            command: TerminalCommand::default(),
            workspace: WorkspaceChoice::New {
                kind: WorkspaceKind::Worktree,
                base: None,
                branch: Some("fix-login".into()),
            },
        })
        .await
        .expect_err("the branch is taken");
    assert!(
        refused.message.contains("already exists"),
        "{}",
        refused.message
    );
}
