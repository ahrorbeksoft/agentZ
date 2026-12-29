//! A project's own setup commands (its `.cow.json`'s `post_clone`), shown as steps of the pasture
//! made with a thread's first message.

use agentz_protocol::workspace::{SetupStepKind, SetupStepState, WorkspaceSetup};

use super::workspace_setups::restart;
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

fn write_commands(repository: &std::path::Path, commands: &[&str]) {
    std::fs::write(
        repository.join(".cow.json"),
        json!({"post_clone": {"run": commands}}).to_string(),
    )
    .expect("a file")
}

/// Sends "hello" in a new thread that works in a pasture, whose project has these commands.
async fn send_to_a_pasture(server: &TestServer, commands: &[&str]) -> (TestClient, ThreadId) {
    let repository = server.project_dir.path();
    git(repository, &["init", "-q", "-b", "main"]).await;
    git(repository, &["config", "user.name", "Test"]).await;
    git(repository, &["config", "user.email", "test@example.com"]).await;
    std::fs::write(repository.join("README.md"), "one\n").expect("a file");
    git(repository, &["add", "."]).await;
    git(repository, &["commit", "-q", "-m", "first"]).await;
    write_commands(repository, commands);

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
    (client, thread_id)
}

async fn wait_for_steps(
    client: &mut TestClient,
    thread_id: ThreadId,
    expected: &[(Option<&str>, SetupStepState)],
) {
    client
        .wait_until(|client| {
            client
                .thread(ConnectionId::Thread(thread_id))
                .workspace_setup()
                .is_some_and(|setup| steps(setup) == expected)
        })
        .await;
}

async fn wait_until_answered(client: &mut TestClient, thread_id: ThreadId) {
    let connection = ConnectionId::Thread(thread_id);
    client
        .wait_until(|client| {
            client.user_messages(thread_id) == ["hello"]
                && !client.thread(connection).is_working()
                && client.thread(connection).workspace_setup().is_none()
        })
        .await;
}

/// Stopped while a command runs, the copy goes on to its end. Retry meanwhile waits for it
/// rather than copying again; after a command failed, which undid the copy, it copies again.
#[tokio::test(flavor = "multi_thread")]
async fn a_pasture_stopped_during_a_command_goes_on_from_there() {
    use SetupStepState::{Done, Running, Waiting};
    for fails in [false, true] {
        let Some(server) = TestServer::start() else {
            return;
        };
        let gates = tempfile::tempdir().expect("temp dir");
        let (gate, copies) = (gates.path().join("gate"), gates.path().join("copies"));
        let first = format!("echo copy >> '{}'", copies.display());
        let held = format!(
            "while [ ! -e '{}' ]; do sleep 0.02; done; exit {}",
            gate.display(),
            i32::from(fails)
        );
        let (mut client, thread_id) = send_to_a_pasture(&server, &[&first, &held]).await;
        let (first, held) = (Some(first.as_str()), Some(held.as_str()));
        wait_for_steps(
            &mut client,
            thread_id,
            &[(None, Done), (first, Done), (held, Running)],
        )
        .await;
        client
            .ok(Request::Cancel(ConnectionId::Thread(thread_id)))
            .await;
        wait_for_steps(
            &mut client,
            thread_id,
            &[(None, Done), (first, Done), (held, Waiting)],
        )
        .await;

        if fails {
            std::fs::write(&gate, "").expect("a file");
            write_commands(server.project_dir.path(), &[first.unwrap_or_default()]);
            wait_for_steps(
                &mut client,
                thread_id,
                &[(None, Waiting), (first, Waiting), (held, Waiting)],
            )
            .await;
        }
        client.ok(Request::RetryWorkspaceSetup(thread_id)).await;
        if !fails {
            wait_for_steps(
                &mut client,
                thread_id,
                &[(None, Done), (first, Done), (held, Running)],
            )
            .await;
            std::fs::write(&gate, "").expect("a file");
        }
        wait_until_answered(&mut client, thread_id).await;
        let copied = std::fs::read_to_string(&copies).expect("the copies");
        assert_eq!(copied.lines().count(), if fails { 2 } else { 1 });
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_projects_setup_commands_are_steps_of_its_pasture() {
    let Some(server) = TestServer::start() else {
        return;
    };
    // The second command holds until the test has seen it run.
    let gates = tempfile::tempdir().expect("temp dir");
    let gate = gates.path().join("gate");
    let first = "echo installed > installed.txt";
    let held = format!("while [ ! -e '{}' ]; do sleep 0.02; done", gate.display());
    let failing = "echo 'no such script' >&2; exit 3";
    let (mut client, thread_id) = send_to_a_pasture(&server, &[first, &held, failing]).await;
    let connection = ConnectionId::Thread(thread_id);
    wait_for_steps(
        &mut client,
        thread_id,
        &[
            (None, SetupStepState::Done),
            (Some(first), SetupStepState::Done),
            (Some(held.as_str()), SetupStepState::Running),
            (Some(failing), SetupStepState::Waiting),
        ],
    )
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
    write_commands(server.project_dir.path(), &[first]);
    client.ok(Request::RetryWorkspaceSetup(thread_id)).await;
    wait_until_answered(&mut client, thread_id).await;
    let pasture = client
        .project_thread(thread_id)
        .and_then(|thread| thread.workspace.clone())
        .expect("the thread works in a pasture");
    assert!(pasture.join("installed.txt").exists());
}

/// A server that ends while a command runs leaves the copy half made, though it counts as done
/// meanwhile, so the next one's Retry copies again.
#[tokio::test(flavor = "multi_thread")]
async fn a_pasture_cut_short_by_a_restart_is_copied_again() {
    use SetupStepState::{Done, Failed, Running, Waiting};
    let Some(server) = TestServer::start() else {
        return;
    };
    let gates = tempfile::tempdir().expect("temp dir");
    let gate = gates.path().join("gate");
    let held = format!("while [ ! -e '{}' ]; do sleep 0.02; done", gate.display());
    let (mut client, thread_id) = send_to_a_pasture(&server, &[&held]).await;
    let held = Some(held.as_str());
    let connection = ConnectionId::Thread(thread_id);
    wait_for_steps(&mut client, thread_id, &[(None, Done), (held, Running)]).await;
    // Stopping saves where it is: with the copy done, but no pasture.
    client.ok(Request::Cancel(connection)).await;
    wait_for_steps(&mut client, thread_id, &[(None, Done), (held, Waiting)]).await;

    let server = restart(server, client).await;
    let mut client = server.connect().await;
    client.ok(Request::SubscribeSession).await;
    client.subscribe_thread(connection).await;
    client
        .wait_until(|client| {
            client
                .thread(connection)
                .workspace_setup()
                .is_some_and(|setup| {
                    setup.is_failed()
                        && matches!(steps(setup)[..], [(_, Waiting | Failed), (_, Waiting)])
                })
        })
        .await;
    std::fs::write(&gate, "").expect("a file");
    client.ok(Request::RetryWorkspaceSetup(thread_id)).await;
    wait_until_answered(&mut client, thread_id).await;
    let works_in = client
        .project_thread(thread_id)
        .and_then(|thread| thread.workspace.clone());
    assert!(works_in.is_some_and(|pasture| pasture.join("README.md").exists()));
}
