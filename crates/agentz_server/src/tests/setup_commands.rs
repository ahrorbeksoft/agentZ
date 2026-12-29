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

/// Stop ends the command that runs, with what it started, and undoes the copy it ran in; the
/// next command never starts. Retry copies again, also when it comes before the command has
/// ended, and after Use Local nothing is left of the pasture.
#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn stop_ends_the_setup_command_that_runs() {
    use SetupStepState::{Done, Running, Waiting};
    #[derive(Clone, Copy, PartialEq)]
    enum Then {
        RetryOnceEnded,
        RetryAtOnce,
        UseLocal,
    }
    for then in [Then::RetryOnceEnded, Then::RetryAtOnce, Then::UseLocal] {
        let Some(server) = TestServer::start() else {
            return;
        };
        let notes = tempfile::tempdir().expect("temp dir");
        let (started, never) = (notes.path().join("started"), notes.path().join("never"));
        // One that takes no notice of being told to end runs until it's killed.
        let trap = if then == Then::RetryAtOnce {
            "trap '' TERM; "
        } else {
            ""
        };
        let first = "echo one > one.txt";
        let held = format!(
            "{trap}(while :; do sleep 0.05; done) & echo \"$! $(pwd)\" > '{0}.new'; \
             mv '{0}.new' '{0}'; wait",
            started.display()
        );
        let last = format!("touch '{}'", never.display());
        let (mut client, thread_id) = send_to_a_pasture(&server, &[first, &held, &last]).await;
        let connection = ConnectionId::Thread(thread_id);
        let (first, held, last) = (Some(first), Some(held.as_str()), Some(last.as_str()));
        wait_for_steps(
            &mut client,
            thread_id,
            &[
                (None, Done),
                (first, Done),
                (held, Running),
                (last, Waiting),
            ],
        )
        .await;
        tokio::time::timeout(TIMEOUT, async {
            while !started.exists() {
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        })
        .await
        .expect("the command starts");
        let noted = std::fs::read_to_string(&started).expect("what it noted");
        let (child, folder) = noted
            .trim()
            .split_once(' ')
            .expect("a process and a folder");
        let child: libc::pid_t = child.parse().expect("a process id");
        let folder = PathBuf::from(folder);
        let is_undone = || {
            // SAFETY: signal 0 only asks whether the process is there.
            let is_running = unsafe { libc::kill(child, 0) } == 0;
            !is_running && !folder.exists()
        };
        assert!(!is_undone());

        client.ok(Request::Cancel(connection)).await;
        wait_for_steps(
            &mut client,
            thread_id,
            &[
                (None, Waiting),
                (first, Waiting),
                (held, Waiting),
                (last, Waiting),
            ],
        )
        .await;
        assert!(
            client
                .thread(connection)
                .workspace_setup()
                .is_some_and(WorkspaceSetup::is_stopped)
        );
        let wait_until_undone = async {
            tokio::time::timeout(TIMEOUT, async {
                while !is_undone() {
                    tokio::time::sleep(Duration::from_millis(20)).await;
                }
            })
            .await
            .expect("the command and its pasture go")
        };
        write_commands(server.project_dir.path(), &["echo two > two.txt"]);
        match then {
            Then::RetryOnceEnded => {
                wait_until_undone.await;
                client.ok(Request::RetryWorkspaceSetup(thread_id)).await;
            }
            Then::RetryAtOnce => {
                assert!(!is_undone());
                client.ok(Request::RetryWorkspaceSetup(thread_id)).await;
                wait_until_undone.await;
            }
            Then::UseLocal => {
                client.ok(Request::UseLocal(thread_id)).await;
                wait_until_undone.await;
            }
        }
        wait_until_answered(&mut client, thread_id).await;
        assert!(!never.exists());
        let works_in = client
            .project_thread(thread_id)
            .expect("the thread")
            .workspace
            .clone();
        let kept: Vec<PathBuf> = client
            .projects
            .iter()
            .flat_map(|projects| &projects.projects)
            .flat_map(|project| &project.workspaces)
            .map(|workspace| workspace.path.clone())
            .collect();
        assert_eq!(kept, Vec::from_iter(works_in.clone()));
        assert_eq!(works_in.is_none(), then == Then::UseLocal);
        if let Some(pasture) = works_in {
            assert!(pasture.join("two.txt").exists());
            assert!(!pasture.join("one.txt").exists());
        }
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
