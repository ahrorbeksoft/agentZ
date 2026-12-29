//! First messages waiting for their thread's workspace outlive the server, and one its agent
//! can't be sent waits on.

use agentz_protocol::workspace::{SetupStepState, WorkspaceSetup};

use super::*;

async fn repository(folder: &Path) {
    git(folder, &["init", "-q", "-b", "main"]).await;
    git(folder, &["config", "user.name", "Test"]).await;
    git(folder, &["config", "user.email", "test@example.com"]).await;
    std::fs::create_dir(folder.join("src")).expect("a folder");
    std::fs::write(folder.join("src/login.rs"), "one\n").expect("a file");
    git(folder, &["add", "."]).await;
    git(folder, &["commit", "-q", "-m", "first"]).await;
}

async fn connect_with_session(server: &TestServer) -> TestClient {
    let mut client = server.connect().await;
    let Response::Session(session) = client.ok(Request::SubscribeSession).await else {
        panic!("expected a session snapshot");
    };
    client.projects = Some(session.projects);
    client
}

pub(super) async fn restart(server: TestServer, mut client: TestClient) -> TestServer {
    client.ok(Request::Shutdown).await;
    tokio::time::timeout(TIMEOUT, server.handle.stopped())
        .await
        .expect("the server stops");
    TestServer::start_with(server.data_dir, server.project_dir).expect("the server starts again")
}

/// A draft of a new worktree from `base`, ready for its first message.
async fn worktree_draft(client: &mut TestClient, project_id: ProjectId, base: &str) -> ThreadId {
    let Response::ThreadCreated(thread_id) = client
        .ok(Request::CreateThread {
            project_id,
            agent_id: AgentId::new("mock"),
            workspace: WorkspaceChoice::New {
                kind: WorkspaceKind::Worktree,
                base: Some(base.into()),
                branch: None,
            },
            account: Default::default(),
            config_options: Vec::new(),
        })
        .await
    else {
        panic!("expected a thread");
    };
    client.wait_until_ready(thread_id).await;
    thread_id
}

async fn send(client: &mut TestClient, thread_id: ThreadId, prompt: Vec<PromptPart>) {
    client
        .ok(Request::Prompt {
            connection: ConnectionId::Thread(thread_id),
            prompt,
            message_id: None,
        })
        .await;
}

fn setup(client: &TestClient, thread_id: ThreadId) -> Option<&WorkspaceSetup> {
    client
        .thread(ConnectionId::Thread(thread_id))
        .workspace_setup()
}

fn has_failed(client: &TestClient, thread_id: ThreadId) -> bool {
    setup(client, thread_id).is_some_and(WorkspaceSetup::is_failed)
}

#[cfg(unix)]
async fn wait_until_answered(client: &mut TestClient, thread_id: ThreadId) {
    client
        .wait_until(|client| {
            setup(client, thread_id).is_none()
                && client.user_messages(thread_id).len() == 1
                && !client.thread(ConnectionId::Thread(thread_id)).is_working()
        })
        .await;
}

/// Has every checkout in the repository wait, once its files are there, for
/// `.git/go-on`.
#[cfg(unix)]
fn hold_checkouts(folder: &Path) {
    use std::os::unix::fs::PermissionsExt as _;

    let hook = folder.join(".git/hooks/post-checkout");
    std::fs::create_dir_all(folder.join(".git/hooks")).expect("a folder");
    let git_folder = folder.join(".git").display().to_string();
    std::fs::write(
        &hook,
        format!(
            "#!/bin/sh\ntouch '{git_folder}/checking-out'\ntries=0\n\
             while [ ! -e '{git_folder}/go-on' ] && [ $tries -lt 1200 ]; do\n\
             sleep 0.05\ntries=$((tries + 1))\ndone\n"
        ),
    )
    .expect("a hook");
    std::fs::set_permissions(&hook, std::fs::Permissions::from_mode(0o755)).expect("runs");
}

#[cfg(unix)]
async fn wait_for_checkout(folder: &Path) {
    tokio::time::timeout(TIMEOUT, async {
        while !folder.join(".git/checking-out").exists() {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("the checkout starts");
}

fn made_worktrees(server: &TestServer) -> usize {
    std::fs::read_dir(server.data_dir.path().join("worktrees"))
        .expect("the worktrees")
        .map(|repository| {
            std::fs::read_dir(repository.expect("a repository's").path())
                .expect("its worktrees")
                .count()
        })
        .sum()
}

/// The server stops while one thread's worktree is checked out and another's couldn't be
/// fetched: both messages wait in the next one, whole, for Retry and Use Local, once each, and
/// one sent since behind its own.
#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn messages_waiting_for_their_worktree_outlive_the_server() {
    let Some(server) = TestServer::start() else {
        return;
    };
    let folder = server.project_dir.path().to_path_buf();
    repository(&folder).await;
    hold_checkouts(&folder);

    let mut client = connect_with_session(&server).await;
    let project_id = client.add_project(&folder).await;
    let held = worktree_draft(&mut client, project_id, "main").await;
    let failing = worktree_draft(&mut client, project_id, "origin/missing").await;
    let Response::Attachment(image) = client
        .ok(Request::AddAttachment {
            thread_id: held,
            mime_type: "image/png".into(),
            data:
                "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNkYPhfDwAChwGA60e6kgAA\
                   AABJRU5ErkJggg=="
                    .into(),
        })
        .await
    else {
        panic!("expected the image's id");
    };
    send(
        &mut client,
        held,
        vec![
            PromptPart::Text("Make it look like ".into()),
            PromptPart::Image(image.clone()),
            PromptPart::Text(" in ".into()),
            PromptPart::Path(folder.join("src")),
        ],
    )
    .await;
    let mut mentions = PromptPart::text("hello");
    mentions.push(PromptPart::Path(folder.join("src")));
    // One that's deleted while the message waits.
    mentions.push(PromptPart::Thread(ThreadId(4242)));
    send(&mut client, failing, mentions).await;
    send(&mut client, failing, PromptPart::text("and more")).await;
    wait_for_checkout(&folder).await;
    client
        .wait_until(|client| {
            has_failed(client, failing)
                && setup(client, held)
                    .is_some_and(|setup| setup.steps[0].state == SetupStepState::Running)
        })
        .await;
    let shown = setup(&client, held).expect("the setup").message.clone();
    assert!(shown.contains(&image.markdown_link()), "{shown}");
    let title = client
        .project_thread(held)
        .expect("the thread")
        .title
        .to_string();
    assert!(
        title.starts_with("Make it look like") && !title.contains("]("),
        "{title}"
    );
    let failure = setup(&client, failing).expect("the setup").error.clone();

    let server = restart(server, client).await;
    let mut client = connect_with_session(&server).await;
    for thread_id in [held, failing] {
        client
            .subscribe_thread(ConnectionId::Thread(thread_id))
            .await;
    }
    client
        .wait_until(|client| has_failed(client, held) && has_failed(client, failing))
        .await;
    let kept = setup(&client, held).expect("the setup");
    assert_eq!(kept.message, shown);
    assert_eq!(kept.steps[0].state, SetupStepState::Failed);
    let error = kept.error.as_deref().unwrap_or_default();
    assert!(error.contains("restarted"), "{error}");
    assert_eq!(
        setup(&client, failing).expect("the setup").error,
        failure,
        "what failed says why, still"
    );
    client
        .wait_until(|client| {
            client.queued_texts(failing) == ["and more"] && client.queued_texts(held).is_empty()
        })
        .await;

    std::fs::write(folder.join(".git/go-on"), "").expect("lets it go on");
    client.ok(Request::RetryWorkspaceSetup(held)).await;
    wait_until_answered(&mut client, held).await;
    assert_eq!(
        client.user_messages(held),
        [shown],
        "the entry is what the setup showed, its image and folder with it"
    );
    let worktree = client
        .project_thread(held)
        .and_then(|thread| thread.workspace.clone())
        .expect("the thread works in a worktree");
    assert!(worktree.join("src/login.rs").exists());

    client.ok(Request::UseLocal(failing)).await;
    // While its folder is read the message shows, without the step that failed.
    client
        .wait_until(|client| !has_failed(client, failing))
        .await;
    if let Some(setup) = setup(&client, failing) {
        assert!(setup.steps.is_empty());
    }
    client
        .wait_until(|client| {
            setup(client, failing).is_none()
                && client.user_messages(failing).len() == 2
                && !client.thread(ConnectionId::Thread(failing)).is_working()
        })
        .await;
    let messages = client.user_messages(failing);
    assert!(
        messages[0].starts_with("hello") && messages[0].contains("[@Deleted thread]("),
        "{messages:?}"
    );
    assert_eq!(messages[1], "and more");
}

/// Its worktree made, a message still has what it mentions read. A server that stops then keeps
/// it too, and the next one sends it, once.
#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn a_message_read_as_the_server_stops_goes_with_the_next_one() {
    let Some(server) = TestServer::start() else {
        return;
    };
    repository(server.project_dir.path()).await;
    let folder = tempfile::tempdir().expect("temp dir");
    let pipe = folder.path().join("plan");
    child_process::output(tokio::process::Command::new("mkfifo").arg(&pipe))
        .await
        .expect("a pipe");
    // Reading it lasts for as long as it's open here, and ends as it's closed.
    let open = {
        let pipe = pipe.clone();
        move || {
            std::fs::OpenOptions::new()
                .read(true)
                .write(true)
                .open(&pipe)
                .ok()
        }
    };
    let held = open();
    let mut client = connect_with_session(&server).await;
    let project_id = client.add_project(server.project_dir.path()).await;
    let thread_id = worktree_draft(&mut client, project_id, "main").await;
    let mut prompt = PromptPart::text("Go by ");
    prompt.push(PromptPart::Path(pipe));
    send(&mut client, thread_id, prompt).await;
    client
        .wait_until(|client| {
            client
                .project_thread(thread_id)
                .is_some_and(|thread| thread.workspace.is_some())
        })
        .await;
    assert!(client.user_messages(thread_id).is_empty());

    let server = restart(server, client).await;
    // On a thread of its own, as one still being read keeps the test's from ending.
    std::thread::spawn(move || {
        let _folder = folder;
        drop(held);
        for _ in 0..TIMEOUT.as_millis() / 20 {
            open();
            std::thread::sleep(Duration::from_millis(20));
        }
    });
    let mut client = connect_with_session(&server).await;
    client
        .subscribe_thread(ConnectionId::Thread(thread_id))
        .await;
    wait_until_answered(&mut client, thread_id).await;
    let messages = client.user_messages(thread_id);
    assert!(messages[0].starts_with("Go by [@plan]("), "{messages:?}");
    assert!(client.queued_texts(thread_id).is_empty());
}

/// One waiting message that can't be read takes no other with it: the file is kept as it was,
/// and the user told, before the next server writes over it.
#[tokio::test(flavor = "multi_thread")]
async fn a_waiting_message_that_cannot_be_read_leaves_the_others() {
    let Some(server) = TestServer::start() else {
        return;
    };
    let folder = server.project_dir.path().to_path_buf();
    repository(&folder).await;
    let mut client = connect_with_session(&server).await;
    let project_id = client.add_project(&folder).await;
    let broken = worktree_draft(&mut client, project_id, "origin/missing").await;
    let whole = worktree_draft(&mut client, project_id, "origin/missing").await;
    for thread_id in [broken, whole] {
        send(&mut client, thread_id, PromptPart::text("hello")).await;
    }
    client
        .wait_until(|client| has_failed(client, broken) && has_failed(client, whole))
        .await;
    client.ok(Request::Shutdown).await;
    tokio::time::timeout(TIMEOUT, server.handle.stopped())
        .await
        .expect("the server stops");

    let file = server.data_dir.path().join("workspace-setups.json");
    let mut saved: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&file).expect("the setups")).expect("JSON");
    let of_broken = saved
        .as_array_mut()
        .expect("a list")
        .iter_mut()
        .find(|setup| setup[0] == broken.0)
        .expect("the setup");
    of_broken[1] = "from the future".into();
    let written = saved.to_string();
    std::fs::write(&file, &written).expect("writes");

    let server = TestServer::start_with(server.data_dir, server.project_dir).expect("starts again");
    let mut client = server.connect().await;
    let Response::Session(session) = client.ok(Request::SubscribeSession).await else {
        panic!("expected a session snapshot");
    };
    let told: Vec<&Path> = session
        .unreadable_files
        .iter()
        .map(|unreadable| unreadable.file.as_path())
        .collect();
    assert_eq!(told, [file.as_path()]);
    client.projects = Some(session.projects);
    client.subscribe_thread(ConnectionId::Thread(whole)).await;
    client.wait_until(|client| has_failed(client, whole)).await;
    assert_eq!(
        setup(&client, whole).expect("the setup").message,
        "hello",
        "the other message is whole"
    );

    client.ok(Request::UseLocal(whole)).await;
    wait_until_answered(&mut client, whole).await;
    assert_eq!(
        std::fs::read_to_string(projects::unreadable_path(&file)).expect("kept"),
        written
    );
}

/// The worktree is made, but the agent can't be sent the message: it waits as a failed setup,
/// after a restart too, and trying again doesn't make a second worktree. Deleting the thread
/// drops it.
#[tokio::test(flavor = "multi_thread")]
async fn a_message_that_cant_be_sent_waits_beside_its_worktree() {
    let Some(server) = TestServer::start() else {
        return;
    };
    repository(server.project_dir.path()).await;
    let mut client = connect_with_session(&server).await;
    let project_id = client.add_project(server.project_dir.path()).await;
    let thread_id = worktree_draft(&mut client, project_id, "main").await;
    // A terminal has no conversation to go with it.
    let Response::ThreadCreated(terminal) = client
        .ok(Request::CreateTerminalThread {
            project_id,
            command: TerminalCommand { command: None },
            workspace: WorkspaceChoice::Checkout,
        })
        .await
    else {
        panic!("expected a thread");
    };
    send(
        &mut client,
        thread_id,
        vec![
            PromptPart::Text("go on from ".into()),
            PromptPart::Thread(terminal),
        ],
    )
    .await;
    client
        .wait_until(|client| has_failed(client, thread_id))
        .await;
    let is_whole = |client: &TestClient| {
        let setup = setup(client, thread_id).expect("the setup");
        assert_eq!(setup.error.as_deref(), Some("the mentioned thread is gone"));
        assert!(
            setup
                .steps
                .iter()
                .all(|step| step.state == SetupStepState::Done)
        );
    };
    is_whole(&client);

    let server = restart(server, client).await;
    let mut client = connect_with_session(&server).await;
    client
        .subscribe_thread(ConnectionId::Thread(thread_id))
        .await;
    client
        .wait_until(|client| has_failed(client, thread_id))
        .await;
    is_whole(&client);
    client.ok(Request::RetryWorkspaceSetup(thread_id)).await;
    client
        .wait_until(|client| has_failed(client, thread_id))
        .await;
    is_whole(&client);
    assert_eq!(made_worktrees(&server), 1);
    assert!(client.request(Request::UseLocal(thread_id)).await.is_err());
    client
        .wait_until(|client| has_failed(client, thread_id))
        .await;

    let saved = server.data_dir.path().join("workspace-setups.json");
    let read = || std::fs::read_to_string(&saved).expect("the saved setups");
    assert!(read().contains("go on from"));
    client.ok(Request::DeleteThread(thread_id)).await;
    tokio::time::timeout(TIMEOUT, async {
        while read().contains("go on from") {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("its message goes with the thread");
}

/// Stop while a worktree is checked out leaves the message waiting, and the checkout runs to
/// its end. Retry meanwhile waits for it rather than making a second worktree, and after Use
/// Local the worktree is the project's, where it can be removed.
#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn a_stopped_worktree_waits_for_retry_or_use_local() {
    let Some(server) = TestServer::start() else {
        return;
    };
    let folder = server.project_dir.path().to_path_buf();
    repository(&folder).await;
    let mut client = connect_with_session(&server).await;
    let project_id = client.add_project(&folder).await;
    let is_stopped = |client: &TestClient, thread_id| {
        setup(client, thread_id).is_some_and(WorkspaceSetup::is_stopped)
    };

    for (made, uses_local) in [(1, false), (2, true)] {
        for file in ["checking-out", "go-on"] {
            std::fs::remove_file(folder.join(".git").join(file)).ok();
        }
        hold_checkouts(&folder);
        let thread_id = worktree_draft(&mut client, project_id, "main").await;
        let connection = ConnectionId::Thread(thread_id);
        send(&mut client, thread_id, PromptPart::text("hello")).await;
        wait_for_checkout(&folder).await;
        client.ok(Request::Cancel(connection)).await;
        client
            .wait_until(|client| is_stopped(client, thread_id))
            .await;
        assert_eq!(
            setup(&client, thread_id).expect("the setup").steps[0].state,
            SetupStepState::Waiting,
            "it didn't fail"
        );
        assert!(client.user_messages(thread_id).is_empty());

        if uses_local {
            client.ok(Request::UseLocal(thread_id)).await;
        } else {
            client.ok(Request::RetryWorkspaceSetup(thread_id)).await;
            client
                .wait_until(|client| {
                    setup(client, thread_id)
                        .is_some_and(|setup| setup.steps[0].state == SetupStepState::Running)
                })
                .await;
        }
        std::fs::write(folder.join(".git/go-on"), "").expect("lets it go on");
        wait_until_answered(&mut client, thread_id).await;
        client
            .wait_until(|client| {
                client.projects.as_ref().is_some_and(|projects| {
                    projects
                        .projects
                        .iter()
                        .any(|project| project.workspaces.len() == made)
                })
            })
            .await;
        assert_eq!(made_worktrees(&server), made);
        let works_in = client
            .project_thread(thread_id)
            .expect("the thread")
            .workspace
            .clone();
        assert_eq!(works_in.is_none(), uses_local);
    }
}

/// A step that ends after Stop starts nothing more: its worktree waits with the message.
#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn a_stopped_worktree_goes_no_further_by_itself() {
    let Some(server) = TestServer::start() else {
        return;
    };
    let folder = server.project_dir.path().to_path_buf();
    repository(&folder).await;
    hold_checkouts(&folder);
    let mut client = connect_with_session(&server).await;
    let project_id = client.add_project(&folder).await;
    let thread_id = worktree_draft(&mut client, project_id, "main").await;
    send(&mut client, thread_id, PromptPart::text("hello")).await;
    wait_for_checkout(&folder).await;
    client
        .ok(Request::Cancel(ConnectionId::Thread(thread_id)))
        .await;
    std::fs::write(folder.join(".git/go-on"), "").expect("lets it go on");
    client
        .wait_until(|client| {
            setup(client, thread_id)
                .is_some_and(|setup| setup.steps[0].state == SetupStepState::Done)
        })
        .await;
    assert!(setup(&client, thread_id).is_some_and(WorkspaceSetup::is_stopped));

    client.ok(Request::RetryWorkspaceSetup(thread_id)).await;
    wait_until_answered(&mut client, thread_id).await;
    assert_eq!(made_worktrees(&server), 1);
}
