//! A project's own setup commands (its `.cow.json`'s `post_clone`), shown as steps of the pasture
//! made with a thread's first message.

use agentz_protocol::workspace::{SetupStepKind, SetupStepState, WorkspaceSetup};

use super::*;

/// What the setup shows of each step: the command for one of the project's, and its state.
fn steps(setup: &WorkspaceSetup) -> Vec<(Option<&str>, SetupStepState)> {
    setup
        .steps
        .iter()
        .map(|step| {
            let command = match &step.kind {
                SetupStepKind::Command(command) => Some(command.as_str()),
                _ => None,
            };
            (command, step.state)
        })
        .collect()
}

#[tokio::test(flavor = "multi_thread")]
async fn a_projects_setup_commands_are_steps_of_its_pasture() {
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
    // The second command holds until the test has seen it run.
    let gates = tempfile::tempdir().expect("temp dir");
    let gate = gates.path().join("gate");
    let first = "echo installed > installed.txt";
    let held = format!("while [ ! -e '{}' ]; do sleep 0.02; done", gate.display());
    let failing = "echo 'no such script' >&2; exit 3";
    let write_commands = |commands: &[&str]| {
        std::fs::write(
            repository.join(".cow.json"),
            json!({"post_clone": {"run": commands}}).to_string(),
        )
        .expect("a file")
    };
    write_commands(&[first, &held, failing]);

    let mut client = server.connect().await;
    client.ok(Request::SubscribeSession).await;
    let project_id = client.add_project(repository).await;
    let Response::ThreadCreated(thread_id) = client
        .ok(Request::CreateThread {
            project_id,
            agent_id: AgentId::new("mock"),
            workspace: WorkspaceChoice::New {
                kind: WorkspaceKind::Pasture,
                base: Some("main".into()),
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
                .is_some_and(|setup| {
                    steps(setup)
                        == [
                            (None, SetupStepState::Done),
                            (Some(first), SetupStepState::Done),
                            (Some(held.as_str()), SetupStepState::Running),
                            (Some(failing), SetupStepState::Waiting),
                        ]
                })
        })
        .await;

    std::fs::write(&gate, "").expect("a file");
    client
        .wait_until(|client| {
            client
                .thread(connection)
                .workspace_setup()
                .is_some_and(|setup| setup.is_failed())
        })
        .await;
    let setup = client
        .thread(connection)
        .workspace_setup()
        .cloned()
        .expect("the setup");
    assert_eq!(
        steps(&setup),
        [
            (None, SetupStepState::Done),
            (Some(first), SetupStepState::Done),
            (Some(held.as_str()), SetupStepState::Done),
            (Some(failing), SetupStepState::Failed),
        ]
    );
    let error = setup.error.unwrap_or_default();
    assert!(error.contains("no such script"), "{error}");

    // The failure undid the copy, so Retry makes it again, with the commands as they are now.
    write_commands(&[first]);
    client.ok(Request::RetryWorkspaceSetup(thread_id)).await;
    client
        .wait_until(|client| {
            client.user_messages(thread_id) == ["hello"]
                && !client.thread(connection).is_working()
                && client.thread(connection).workspace_setup().is_none()
        })
        .await;
    let pasture = client
        .project_thread(thread_id)
        .and_then(|thread| thread.workspace.clone())
        .expect("the thread works in a pasture");
    assert!(pasture.join("installed.txt").exists());
}
