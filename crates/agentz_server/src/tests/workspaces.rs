//! Where threads work: worktrees and pastures, any folder, chats' own folder, and
//! workspaces made as the first message is sent.

use super::*;

async fn wait_for_file(path: &std::path::Path) {
    tokio::time::timeout(TIMEOUT, async {
        while !path.exists() {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .unwrap_or_else(|_| panic!("{} never appeared", path.display()));
}

#[tokio::test(flavor = "multi_thread")]
async fn threads_work_in_worktrees_and_pastures() {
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
            .any(|capability| capability == agentz_protocol::CAPABILITY_WORKSPACES)
    );
    let Response::Session(session) = client.ok(Request::SubscribeSession).await else {
        panic!("expected a session snapshot");
    };
    client.projects = Some(session.projects);
    let project_id = client.add_project(repository).await;
    let Response::ProjectGit(project_git) = client.ok(Request::ProjectGit(project_id)).await else {
        panic!("expected the project's git");
    };
    assert!(project_git.is_repository);
    assert_eq!(project_git.branch.as_deref(), Some("main"));
    let branch_names: Vec<&str> = project_git
        .branches
        .iter()
        .map(|branch| branch.name.as_str())
        .collect();
    assert_eq!(branch_names, vec!["main"]);
    assert_eq!(project_git.mark(&project_git.branches[0]), Some("current"));

    // A new thread in a new worktree works there once its first message makes it, and its
    // turns are checkpointed there.
    let Response::ThreadCreated(thread) = client
        .ok(Request::CreateThread {
            project_id,
            agent_id: AgentId::new("mock"),
            workspace: WorkspaceChoice::New {
                kind: WorkspaceKind::Worktree,
                base: None,
                branch: Some("feature".into()),
            },
            account: Default::default(),

            config_options: Vec::new(),
        })
        .await
    else {
        panic!("expected a thread");
    };
    let draft = client.project_thread(thread).expect("the draft");
    assert_eq!(
        draft.workspace, None,
        "a draft works in the project's folder"
    );
    assert_eq!(
        draft.planned_workspace.as_ref().map(|plan| plan.kind),
        Some(WorkspaceKind::Worktree)
    );
    client.wait_until_ready(thread).await;
    client.prompt_and_wait(thread, "write a.txt hi").await;
    let worktree = client
        .project_thread(thread)
        .and_then(|thread| thread.workspace.clone())
        .expect("the thread works in a workspace");
    assert!(worktree.ends_with("feature"), "{}", worktree.display());
    assert_eq!(client.user_messages(thread), vec!["write a.txt hi"]);
    assert!(
        client
            .thread(ConnectionId::Thread(thread))
            .workspace_setup()
            .is_none()
    );
    assert!(worktree.join("a.txt").exists());
    assert!(!repository.join("a.txt").exists());
    let diff = client.thread_diff(thread, DiffScope::All).await;
    assert_eq!(diff_files(&diff), vec![("a.txt", FileChange::Added, 1, 0)]);

    // Alone in its worktree, the thread can put its files back.
    assert_eq!(diff.restore, RestoreAvailability::Available);
    client.prompt_and_wait(thread, "write c.txt bye").await;
    let Response::ThreadDiff(restored) = client
        .ok(Request::RestoreCheckpoint {
            thread_id: thread,
            scope: DiffScope::LatestTurn,
        })
        .await
    else {
        panic!("expected the diff after restoring");
    };
    assert!(!worktree.join("c.txt").exists());
    assert!(worktree.join("a.txt").exists());
    assert_eq!(restored.turns, 1);
    assert_eq!(
        diff_files(&restored),
        vec![("a.txt", FileChange::Added, 1, 0)]
    );

    let status = client
        .tool(thread, "agentz_workspace_status", json!({}))
        .await;
    assert_eq!(status["kind"], json!("worktree"));
    assert_eq!(status["branch"], json!("feature"));
    assert_eq!(status["baseRef"], json!("main"));
    let list = client
        .tool(thread, "agentz_workspace_list", json!({}))
        .await;
    assert_eq!(list["workspaces"][0]["threadIds"], json!([thread.0]));
    let feature = list["branches"]
        .as_array()
        .and_then(|branches| branches.iter().find(|branch| branch["name"] == "feature"))
        .expect("the worktree's branch is listed");
    assert_eq!(feature["checkouts"][0]["kind"], json!("worktree"));

    // A delegated task works where its parent does unless told otherwise; this one gets a
    // worktree of its own, made before the call is answered.
    let delegated = client
        .tool(
            thread,
            "delegate_task",
            json!({"task": "write b.txt hi", "workspaceStrategy": {"type": "worktree", "branch": "task"}}),
        )
        .await;
    let task = ThreadId(delegated["taskId"].as_u64().expect("a task id"));
    let task_folder = client
        .project_thread(task)
        .and_then(|thread| thread.workspace.clone())
        .expect("the task works in a workspace");
    assert!(task_folder.ends_with("task"), "{}", task_folder.display());
    wait_for_file(&task_folder.join("b.txt")).await;
    // A launched thread can join an existing worktree.
    let launched = client
        .tool(
            thread,
            "agentz_thread_launch",
            json!({"workspaceStrategy": {"type": "existing", "path": worktree}}),
        )
        .await;
    let launched = ThreadId(launched["threadId"].as_u64().expect("a thread id"));
    assert_eq!(
        client
            .project_thread(launched)
            .and_then(|thread| thread.workspace.clone()),
        Some(worktree.clone())
    );
    // Sharing it, neither may restore.
    let shared = client.thread_diff(thread, DiffScope::All).await;
    assert!(matches!(
        shared.restore,
        RestoreAvailability::Unavailable(_)
    ));
    assert!(
        client
            .request(Request::RestoreCheckpoint {
                thread_id: thread,
                scope: DiffScope::All,
            })
            .await
            .is_err()
    );

    // The task's end is told to its parent in a turn of the parent's, in the worktree.
    let notice = format!("Delegated task {} (", task.0);
    client
        .wait_until(|client| {
            client
                .user_messages(thread)
                .iter()
                .any(|message| message.starts_with(&notice))
                && client
                    .projects
                    .as_ref()
                    .is_some_and(|projects| projects.working_threads.is_empty())
        })
        .await;

    // Removing asks first when work would be lost.
    let Response::WorkspaceRemoval(removal) = client
        .ok(Request::RemoveWorkspace {
            path: worktree.clone(),
            force: false,
        })
        .await
    else {
        panic!("expected a removal");
    };
    assert!(matches!(removal, WorkspaceRemoval::NeedsConfirmation(_)));
    let Response::WorkspaceRemoval(removal) = client
        .ok(Request::RemoveWorkspace {
            path: worktree.clone(),
            force: true,
        })
        .await
    else {
        panic!("expected a removal");
    };
    assert_eq!(removal, WorkspaceRemoval::Removed);
    assert!(!worktree.exists());
    assert!(
        client.projects.as_ref().expect("projects").projects[0]
            .workspaces
            .iter()
            .all(|workspace| workspace.path != worktree)
    );

    // A thread that worked there says its folder is gone, in place of failing to start its
    // agent in it, and so does a message to it.
    let ended = ConnectionId::Thread(thread);
    client.subscribe_thread(ended).await;
    let gone = format!(
        "The folder this thread works in is gone: {}. Start a new thread to go on.",
        worktree.display()
    );
    client
        .wait_until(|client| {
            matches!(
                client.thread(ended).status(),
                ConnectionStatus::Failed(reason) if **reason == *gone
            )
        })
        .await;
    let refused = client
        .request(Request::Prompt {
            connection: ended,
            prompt: PromptPart::text("hello"),
            message_id: None,
        })
        .await
        .expect_err("its folder is gone");
    assert_eq!(refused.message, gone);

    // Any linked worktree goes too, one the project never made (herdr's Delete worktree
    // checkout), keeping its branch.
    let outside = tempfile::tempdir().expect("tempdir");
    let linked = outside.path().join("linked");
    git(
        &repository,
        &[
            "worktree",
            "add",
            "-q",
            "-b",
            "linked",
            &linked.to_string_lossy(),
        ],
    )
    .await;
    let Response::WorkspaceRemoval(removal) = client
        .ok(Request::RemoveWorkspace {
            path: linked.clone(),
            force: false,
        })
        .await
    else {
        panic!("expected a removal");
    };
    assert_eq!(removal, WorkspaceRemoval::Removed);
    assert!(!linked.exists());
    assert!(
        git(&repository, &["branch", "--list", "linked"])
            .await
            .contains("linked")
    );

    // A thread in the checkout hands itself off, and its continuation runs in the new folder.
    let root_thread = client.create_thread_in(project_id).await;
    client.wait_until_ready(root_thread).await;
    let handoff = client
        .tool(
            root_thread,
            "agentz_workspace_handoff",
            json!({"type": "worktree", "branch": "moved", "continuationPrompt": "write c.txt hi"}),
        )
        .await;
    let moved = PathBuf::from(handoff["workspacePath"].as_str().expect("a path"));
    wait_for_file(&moved.join("c.txt")).await;
    assert!(!repository.join("c.txt").exists());
    let again = client
        .call_tool(
            ToolCaller::Thread(root_thread),
            "agentz_workspace_handoff",
            json!({"type": "worktree"}),
        )
        .await;
    assert_eq!(again.value["code"], json!("already_in_workspace"));

    // A terminal's new worktree is made at once, and is one of the project's for later threads.
    let new_worktree = || Request::CreateTerminalThread {
        project_id,
        command: TerminalCommand::default(),
        workspace: WorkspaceChoice::New {
            kind: WorkspaceKind::Worktree,
            base: None,
            branch: Some("shell".into()),
        },
    };
    let Response::ThreadCreated(terminal) = client.ok(new_worktree()).await else {
        panic!("expected a thread");
    };
    let shell = client
        .project_thread(terminal)
        .and_then(|thread| thread.workspace.clone())
        .expect("the terminal works in a worktree");
    assert!(shell.ends_with("shell"), "{}", shell.display());
    assert!(shell.join("README.md").exists());
    let project = client
        .projects
        .as_ref()
        .and_then(|projects| {
            projects
                .projects
                .iter()
                .find(|project| project.id == project_id)
        })
        .expect("the project");
    assert!(project.workspaces.iter().any(|kept| kept.path == shell));
    assert!(client.request(new_worktree()).await.is_err());
    // Asked from inside a worktree, the repository's branches come with the worktree's own.
    let Response::ProjectGit(from_inside) = client.ok(Request::FolderGit(shell)).await else {
        panic!("expected the repository");
    };
    assert_eq!(from_inside.branch.as_deref(), Some("shell"));
    assert!(
        from_inside
            .branches
            .iter()
            .any(|branch| branch.name == "main" && branch.is_checked_out)
    );

    if cfg!(target_os = "macos") {
        let Response::ThreadCreated(pasture_thread) = client
            .ok(Request::CreateThread {
                project_id,
                agent_id: AgentId::new("mock"),
                workspace: WorkspaceChoice::New {
                    kind: WorkspaceKind::Pasture,
                    base: None,
                    branch: Some("grazing".into()),
                },
                account: Default::default(),

                config_options: Vec::new(),
            })
            .await
        else {
            panic!("expected a thread");
        };
        // Made as its first message is sent, as the worktree was.
        client.wait_until_ready(pasture_thread).await;
        client.prompt_and_wait(pasture_thread, "hello").await;
        let pasture = client
            .project_thread(pasture_thread)
            .and_then(|thread| thread.workspace.clone())
            .expect("the thread works in a pasture");
        assert!(pasture.join("README.md").exists());
        let brought = client
            .tool(pasture_thread, "agentz_workspace_bring_back", json!({}))
            .await;
        assert!(
            brought["message"]
                .as_str()
                .is_some_and(|message| message.contains("grazing")),
            "{brought}"
        );
        assert!(
            git(repository, &["branch", "--list", "grazing"])
                .await
                .contains("grazing")
        );
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn threads_started_in_panes_work_in_any_folder() {
    if child_process::output(tokio::process::Command::new("git").arg("--version"))
        .await
        .is_err()
    {
        return;
    }
    let Some(server) = TestServer::start() else {
        return;
    };
    let repository = dunce::canonicalize(server.project_dir.path()).expect("a resolved path");
    git(&repository, &["init", "-q", "-b", "main"]).await;
    git(&repository, &["config", "user.name", "Test"]).await;
    git(&repository, &["config", "user.email", "test@example.com"]).await;
    std::fs::create_dir_all(repository.join("src")).expect("a folder");
    std::fs::write(repository.join("src/main.rs"), "fn main() {}\n").expect("a file");
    git(&repository, &["add", "."]).await;
    git(&repository, &["commit", "-q", "-m", "first"]).await;

    let mut client = server.connect().await;
    let Response::Session(session) = client.ok(Request::SubscribeSession).await else {
        panic!("expected a session snapshot");
    };
    client.projects = Some(session.projects);
    let project_id = client.add_project(&repository).await;
    let create = |folder: PathBuf, workspace| Request::CreateWorkspacesThread {
        folder,
        agent_id: AgentId::new("mock"),
        workspace,
        account: Default::default(),

        config_options: Vec::new(),
    };
    let new_worktree = || WorkspaceChoice::New {
        kind: WorkspaceKind::Worktree,
        base: None,
        branch: None,
    };

    // It works in the folder it was started in, inside a project but not one of its threads.
    let src = repository.join("src");
    let Response::ThreadCreated(in_src) = client
        .ok(create(src.clone(), WorkspaceChoice::Checkout))
        .await
    else {
        panic!("expected a thread");
    };
    let thread = client.project_thread(in_src).expect("the thread");
    assert_eq!(thread.project_id, ProjectId::WORKSPACES);
    assert_eq!(thread.workspace.as_ref(), Some(&src));
    client.wait_until_ready(in_src).await;
    client.prompt_and_wait(in_src, "write a.txt hi").await;
    assert!(src.join("a.txt").exists());
    let capabilities = client
        .tool(in_src, "orchestrator_capabilities", json!({}))
        .await;
    assert_eq!(capabilities["projectId"], Value::Null);
    assert_eq!(capabilities["projectPath"], json!(src));

    // Or in a new worktree of the folder's repository, which is the project's, made with its
    // first message.
    let Response::ThreadCreated(in_worktree) = client.ok(create(src.clone(), new_worktree())).await
    else {
        panic!("expected a thread");
    };
    let draft = client.project_thread(in_worktree).expect("the draft");
    assert_eq!(draft.workspace.as_ref(), Some(&src));
    assert!(draft.planned_workspace.is_some());
    client.wait_until_ready(in_worktree).await;
    client.prompt_and_wait(in_worktree, "hello").await;
    let thread = client.project_thread(in_worktree).expect("the thread");
    let worktree = thread.workspace.clone().expect("a worktree");
    assert_ne!(worktree, src);
    assert_eq!(thread.started_in.as_ref(), Some(&src));
    assert!(worktree.join("src/main.rs").exists());
    let project = |client: &TestClient| {
        client
            .projects
            .as_ref()
            .and_then(|projects| projects.projects.iter().find(|p| p.id == project_id))
            .cloned()
            .expect("the project")
    };
    assert!(
        project(&client)
            .workspaces
            .iter()
            .any(|workspace| workspace.path == worktree)
    );

    // Moved to the Threads list, it's a thread of the project its folder is in, still there.
    client.ok(Request::MoveToAgents(in_src)).await;
    let thread = client.project_thread(in_src).expect("the thread");
    assert_eq!(thread.project_id, project_id);
    assert_eq!(thread.workspace.as_ref(), Some(&src));
    assert!(client.request(Request::MoveToAgents(in_src)).await.is_err());

    // Outside every project, moving it adds its folder as a project.
    let docs = tempfile::tempdir().expect("a folder");
    let docs = dunce::canonicalize(docs.path()).expect("a resolved path");
    let Response::ThreadCreated(in_docs) = client
        .ok(create(docs.clone(), WorkspaceChoice::Checkout))
        .await
    else {
        panic!("expected a thread");
    };
    assert!(
        client
            .request(create(docs.clone(), new_worktree()))
            .await
            .is_err(),
        "a folder outside git has no worktrees"
    );
    client.wait_until_ready(in_docs).await;
    client.prompt_and_wait(in_docs, "hello").await;
    client.ok(Request::MoveToAgents(in_docs)).await;
    let projects = client.projects.clone().expect("projects");
    let docs_project = projects
        .projects
        .iter()
        .find(|project| project.path == docs)
        .expect("the folder is a project");
    let thread = client.project_thread(in_docs).expect("the thread");
    assert_eq!(thread.project_id, docs_project.id);
    assert_eq!(thread.workspace, None);

    assert!(!projects.workspaces_expanded);
    client.ok(Request::ToggleWorkspacesExpanded).await;
    assert!(
        client
            .projects
            .as_ref()
            .is_some_and(|p| p.workspaces_expanded)
    );
}

/// A chat works in a folder of its own, made with its first message and removed with the
/// chat. Its agent reads every project's threads, and starts or changes none.
#[tokio::test(flavor = "multi_thread")]
async fn chats_work_in_their_own_folder_and_read_every_project() {
    let Some(server) = TestServer::start() else {
        return;
    };
    let mut client = server.connect().await;
    client.ok(Request::SubscribeSession).await;
    let project_id = client.add_project(server.project_dir.path()).await;
    let thread = client.create_thread_in(project_id).await;
    client.wait_until_ready(thread).await;
    client.prompt_and_wait(thread, "hello there").await;

    let chat = client.create_thread_in(ProjectId::CHATS).await;
    client.wait_until_ready(chat).await;
    assert!(
        client
            .project_thread(chat)
            .is_some_and(|chat| chat.is_chat() && chat.workspace.is_none())
    );
    client.prompt_and_wait(chat, "What is a Pin?").await;
    let folder = client
        .project_thread(chat)
        .and_then(|chat| chat.workspace.clone())
        .expect("the chat's folder");
    assert_eq!(
        folder.parent(),
        Some(server.data_dir.path().join("chats").as_path())
    );
    let name = folder
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    assert!(
        name.ends_with(&format!("-what-is-a-pin-{}", chat.0)),
        "{name}"
    );
    assert!(folder.is_dir());
    client
        .wait_until(|client| {
            agent_text(client.thread(ConnectionId::Thread(chat))).contains("What is a Pin?")
        })
        .await;

    let list = client.tool(chat, "agentz_thread_list", json!({})).await;
    let listed: Vec<(u64, String)> = list["threads"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|thread| {
            (
                thread["threadId"].as_u64().unwrap_or_default(),
                thread["projectName"]
                    .as_str()
                    .unwrap_or_default()
                    .to_string(),
            )
        })
        .collect();
    let project_name = server
        .project_dir
        .path()
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    assert_eq!(listed, [(thread.0, project_name)], "projects' threads only");
    let read = client
        .tool(chat, "agentz_thread_read", json!({"threadId": thread.0}))
        .await;
    assert_eq!(read["items"][0]["text"], json!("hello there"));
    let denied = client
        .tool_failure(
            ToolCaller::Thread(chat),
            "agentz_thread_send",
            json!({"threadId": thread.0, "message": "hi"}),
        )
        .await;
    assert_eq!(denied, "capability_denied");
    let hidden = client
        .tool_failure(
            ToolCaller::Thread(thread),
            "agentz_thread_read",
            json!({"threadId": chat.0}),
        )
        .await;
    assert_eq!(
        hidden, "thread_not_found",
        "a project's thread can't read a chat"
    );

    // A message on another machine mentions a thread here with the conversation read here.
    let Response::Conversation { title, text } = client.ok(Request::MentionedThread(thread)).await
    else {
        panic!("expected the thread's conversation");
    };
    assert_eq!(title, "hello there");
    assert!(text.contains("hello there"), "{text}");

    client.ok(Request::ArchiveThread(chat)).await;
    client
        .wait_until(|client| {
            client
                .project_thread(chat)
                .is_some_and(|chat| chat.archived_at.is_some())
        })
        .await;
    assert!(folder.is_dir(), "an archived chat keeps its folder");
    client.ok(Request::DeleteThread(chat)).await;
    tokio::time::timeout(TIMEOUT, async {
        while folder.exists() {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("the chat's folder is removed with it");
}

#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn new_workspaces_are_made_as_the_first_message_is_sent() {
    use agentz_protocol::title_generation::{TitleGeneration, TitleProvider};
    use agentz_protocol::workspace::{SetupStepKind, SetupStepState};

    let Some(command) = mock_agent() else {
        return;
    };
    let (_clis, search_path) = fake_title_clis("Login Redirect Fix");
    let Some(server) = TestServer::start_with_config(
        tempfile::tempdir().expect("temp dir"),
        tempfile::tempdir().expect("temp dir"),
        command,
        mock_accounts(),
        None,
        move |config| config.title_generation_path = Some(search_path),
    ) else {
        return;
    };
    // The project is a clone of origin, which a teammate pushes to.
    let remotes = tempfile::tempdir().expect("temp dir");
    let upstream = remotes.path().join("upstream");
    let origin = remotes.path().join("origin.git");
    std::fs::create_dir_all(&upstream).expect("a folder");
    git(&upstream, &["init", "-q", "-b", "main"]).await;
    git(&upstream, &["config", "user.name", "Test"]).await;
    git(&upstream, &["config", "user.email", "test@example.com"]).await;
    std::fs::write(upstream.join("README.md"), "one\n").expect("a file");
    git(&upstream, &["add", "."]).await;
    git(&upstream, &["commit", "-q", "-m", "first"]).await;
    let origin_path = origin.to_string_lossy().into_owned();
    git(
        remotes.path(),
        &[
            "clone",
            "-q",
            "--bare",
            &upstream.to_string_lossy(),
            &origin_path,
        ],
    )
    .await;
    let repository = dunce::canonicalize(server.project_dir.path()).expect("a resolved path");
    git(&repository, &["clone", "-q", &origin_path, "."]).await;

    let mut client = server.connect().await;
    client.ok(Request::SubscribeSession).await;
    let settings = TitleGeneration {
        enabled: true,
        ..TitleGeneration::default()
    };
    client
        .ok(Request::SetTitleGeneration(settings.clone()))
        .await;
    client
        .wait_until(|client| {
            client.events.iter().any(|event| match event {
                Event::TitleGeneration(state) => state
                    .providers
                    .iter()
                    .any(|info| info.provider == TitleProvider::Codex && info.installed),
                _ => false,
            })
        })
        .await;
    let project_id = client.add_project(&repository).await;

    // origin's branches follow the local ones, and Fetch brings a teammate's.
    let Response::ProjectGit(listed) = client.ok(Request::ProjectGit(project_id)).await else {
        panic!("expected the project's git");
    };
    let names = |listed: &agentz_protocol::workspace::ProjectGit| -> Vec<String> {
        listed
            .branches
            .iter()
            .map(|branch| branch.name.clone())
            .collect()
    };
    assert_eq!(names(&listed), vec!["main", "origin/main"]);
    assert!(listed.has_origin);
    git(&upstream, &["checkout", "-q", "-b", "teammate"]).await;
    git(
        &upstream,
        &["commit", "-q", "--allow-empty", "-m", "theirs"],
    )
    .await;
    git(&upstream, &["checkout", "-q", "main"]).await;
    git(&upstream, &["push", "-q", &origin_path, "teammate"]).await;
    let Response::ProjectGit(listed) = client.ok(Request::FetchOrigin(repository.clone())).await
    else {
        panic!("expected the project's git");
    };
    assert!(names(&listed).contains(&"origin/teammate".to_string()));
    assert_eq!(listed.branch.as_deref(), Some("main"));

    // main moves on at origin. A thread from origin/main fetches it first, then checks it
    // out, as its first message goes; its branch is named after its title.
    std::fs::write(upstream.join("NEWS.md"), "news\n").expect("a file");
    git(&upstream, &["add", "."]).await;
    git(&upstream, &["commit", "-q", "-m", "news"]).await;
    git(&upstream, &["push", "-q", &origin_path, "main"]).await;
    let new_thread = |base: &str| Request::CreateThread {
        project_id,
        agent_id: AgentId::new("mock"),
        workspace: WorkspaceChoice::New {
            kind: WorkspaceKind::Worktree,
            base: Some(base.into()),
            branch: None,
        },
        account: Default::default(),

        config_options: Vec::new(),
    };
    let Response::ThreadCreated(thread_id) = client.ok(new_thread("origin/main")).await else {
        panic!("expected a thread");
    };
    let connection = ConnectionId::Thread(thread_id);
    client.wait_until_ready(thread_id).await;
    client
        .ok(Request::Prompt {
            connection,
            prompt: PromptPart::text("fix the login redirect"),
            message_id: None,
        })
        .await;
    client
        .wait_until(|client| {
            client.user_messages(thread_id).len() == 1
                && !client.thread(connection).is_working()
                && client.thread(connection).workspace_setup().is_none()
        })
        .await;
    let worktree = client
        .project_thread(thread_id)
        .and_then(|thread| thread.workspace.clone())
        .expect("the thread works in a worktree");
    assert!(
        worktree.join("NEWS.md").exists(),
        "origin's main was fetched"
    );
    client
        .wait_until(|client| {
            client
                .projects
                .as_ref()
                .and_then(|projects| projects.projects.iter().find(|p| p.id == project_id))
                .and_then(|project| project.workspaces.iter().find(|w| w.path == worktree))
                .and_then(|workspace| workspace.branch.as_deref())
                == Some("agentz/login-redirect-fix")
        })
        .await;
    assert_eq!(
        git(&worktree, &["branch", "--show-current"]).await.trim(),
        "agentz/login-redirect-fix"
    );

    // A base origin doesn't have fails at its fetch, and waits for Retry or Use Local.
    let Response::ThreadCreated(failing) = client.ok(new_thread("origin/missing")).await else {
        panic!("expected a thread");
    };
    let connection = ConnectionId::Thread(failing);
    client.wait_until_ready(failing).await;
    client
        .ok(Request::Prompt {
            connection,
            prompt: PromptPart::text("hello"),
            message_id: None,
        })
        .await;
    let is_failed = move |client: &TestClient| {
        client
            .thread(connection)
            .workspace_setup()
            .is_some_and(|setup| setup.is_failed())
    };
    client.wait_until(is_failed).await;
    let setup = client
        .thread(connection)
        .workspace_setup()
        .cloned()
        .expect("the setup");
    assert_eq!(setup.base, "origin/missing");
    assert_eq!(setup.message, "hello");
    assert_eq!(setup.steps[0].kind, SetupStepKind::Fetch);
    assert_eq!(setup.steps[0].state, SetupStepState::Failed);
    assert_eq!(setup.steps[1].state, SetupStepState::Waiting);
    // The first message waits, and the next one behind it.
    client
        .ok(Request::Prompt {
            connection,
            prompt: PromptPart::text("again"),
            message_id: None,
        })
        .await;
    client
        .wait_until(|client| client.queued_texts(failing) == ["again"])
        .await;
    client.ok(Request::RetryWorkspaceSetup(failing)).await;
    client.wait_until(move |client| !is_failed(client)).await;
    client.wait_until(is_failed).await;
    client.ok(Request::UseLocal(failing)).await;
    client
        .wait_until(|client| {
            client.user_messages(failing) == ["hello", "again"]
                && !client.thread(connection).is_working()
        })
        .await;
    let thread = client.project_thread(failing).expect("the thread");
    assert_eq!(thread.workspace, None);
    assert_eq!(thread.planned_workspace, None);
    assert!(client.thread(connection).workspace_setup().is_none());
}

/// A first message that waits for its workspace is in no conversation yet, and the app that sent
/// it keeps no copy: it's still there when the server starts again meanwhile.
#[tokio::test(flavor = "multi_thread")]
async fn a_message_waiting_for_its_workspace_outlives_a_restart() {
    let Some(command) = mock_agent() else {
        return;
    };
    let Some(server) = TestServer::start_with_agent(
        tempfile::tempdir().expect("temp dir"),
        tempfile::tempdir().expect("temp dir"),
        command.clone(),
    ) else {
        return;
    };
    let repository = dunce::canonicalize(server.project_dir.path()).expect("a resolved path");
    git(&repository, &["init", "-q", "-b", "main"]).await;
    let mut client = server.connect().await;
    let project_id = client.add_project(&repository).await;
    // There's no such branch to start from, so it waits for Retry or Use Local.
    let Response::ThreadCreated(thread_id) = client
        .ok(Request::CreateThread {
            project_id,
            agent_id: AgentId::new("mock"),
            workspace: WorkspaceChoice::New {
                kind: WorkspaceKind::Worktree,
                base: Some("origin/missing".into()),
                branch: None,
            },
            account: Default::default(),
            config_options: Vec::new(),
        })
        .await
    else {
        panic!("expected a thread");
    };
    let connection = ConnectionId::Thread(thread_id);
    client.wait_until_ready(thread_id).await;
    client
        .ok(Request::Prompt {
            connection,
            prompt: PromptPart::text("hello"),
            message_id: None,
        })
        .await;
    client
        .wait_until(|client| {
            client
                .thread(connection)
                .workspace_setup()
                .is_some_and(|setup| setup.is_failed())
        })
        .await;
    client.ok(Request::Shutdown).await;
    tokio::time::timeout(TIMEOUT, server.handle.stopped())
        .await
        .expect("the server stops");

    let server = TestServer::start_with_agent(server.data_dir, server.project_dir, command)
        .expect("the server starts again");
    let mut client = server.connect().await;
    client.subscribe_thread(connection).await;
    client
        .wait_until(|client| client.queued_texts(thread_id) == ["hello"])
        .await;
}
