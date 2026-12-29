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

async fn make_repository(repository: &Path) {
    git(repository, &["init", "-q", "-b", "main"]).await;
    git(repository, &["config", "user.name", "Test"]).await;
    git(repository, &["config", "user.email", "test@example.com"]).await;
    std::fs::write(repository.join("README.md"), "one\n").expect("a file");
    git(repository, &["add", "."]).await;
    git(repository, &["commit", "-q", "-m", "first"]).await;
}

fn write_commands(repository: &Path, commands: &[&str]) {
    std::fs::write(
        repository.join(".cow.json"),
        json!({"post_clone": {"run": commands}}).to_string(),
    )
    .expect("a file")
}

/// Sends a new thread's first message, which a new pasture is made for.
async fn send_from_a_new_pasture(client: &mut TestClient, project_id: ProjectId) -> ThreadId {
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
    thread_id
}

#[tokio::test(flavor = "multi_thread")]
async fn a_projects_setup_commands_are_steps_of_its_pasture() {
    let Some(server) = TestServer::start() else {
        return;
    };
    let repository = server.project_dir.path();
    make_repository(repository).await;
    // The second command holds until the test has seen it run.
    let gates = tempfile::tempdir().expect("temp dir");
    let gate = gates.path().join("gate");
    let first = "echo installed > installed.txt";
    let held = format!("while [ ! -e '{}' ]; do sleep 0.02; done", gate.display());
    let failing = "echo 'no such script' >&2; exit 3";
    write_commands(repository, &[first, &held, failing]);

    let mut client = server.connect().await;
    client.ok(Request::SubscribeSession).await;
    let project_id = client.add_project(repository).await;
    let thread_id = send_from_a_new_pasture(&mut client, project_id).await;
    let connection = ConnectionId::Thread(thread_id);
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
    write_commands(repository, &[first]);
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

/// Stop ends the setup command that runs, with what it started, and undoes the copy it ran in.
/// Retry copies again, also when it comes before the command has ended, and after Use Local
/// nothing is left of the pasture.
#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn stop_ends_the_setup_command_that_runs() {
    let Some(server) = TestServer::start() else {
        return;
    };
    let repository = server.project_dir.path();
    make_repository(repository).await;
    let mut client = server.connect().await;
    client.ok(Request::SubscribeSession).await;
    let project_id = client.add_project(repository).await;
    let notes = tempfile::tempdir().expect("temp dir");
    let pastures = |client: &TestClient| {
        client.projects.as_ref().map_or(0, |projects| {
            projects
                .projects
                .iter()
                .map(|project| project.workspaces.len())
                .sum::<usize>()
        })
    };

    enum Then {
        RetryOnceEnded,
        RetryAtOnce,
        UseLocal,
    }
    let mut made = 0;
    for then in [Then::RetryOnceEnded, Then::RetryAtOnce, Then::UseLocal] {
        let started = notes.path().join("started");
        std::fs::remove_file(&started).ok();
        // Told to end, one that takes no notice runs until it's killed.
        let trap = if matches!(then, Then::RetryAtOnce) {
            "trap '' TERM; "
        } else {
            ""
        };
        let held = format!(
            "{trap}(while :; do sleep 0.05; done) & echo \"$! $(pwd)\" > '{0}.new'; \
             mv '{0}.new' '{0}'; wait",
            started.display()
        );
        write_commands(
            repository,
            &["echo one > one.txt", &held, "echo never > never.txt"],
        );
        let thread_id = send_from_a_new_pasture(&mut client, project_id).await;
        let connection = ConnectionId::Thread(thread_id);
        client
            .wait_until(|client| {
                client
                    .thread(connection)
                    .workspace_setup()
                    .is_some_and(|setup| {
                        steps(setup).get(2) == Some(&(Some(&held), SetupStepState::Running))
                    })
            })
            .await;
        tokio::time::timeout(TIMEOUT, async {
            while !started.exists() {
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        })
        .await
        .expect("the command starts");
        let started = std::fs::read_to_string(&started).expect("what it noted");
        let (child, folder) = started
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
        client
            .wait_until(|client| {
                client
                    .thread(connection)
                    .workspace_setup()
                    .is_some_and(WorkspaceSetup::is_stopped)
            })
            .await;
        let setup = client
            .thread(connection)
            .workspace_setup()
            .expect("the setup");
        assert!(
            steps(setup)
                .iter()
                .all(|(_, state)| *state == SetupStepState::Waiting),
            "none failed, and all of them run again"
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
        write_commands(repository, &["echo two > two.txt"]);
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
        client
            .wait_until(|client| {
                client.user_messages(thread_id) == ["hello"]
                    && !client.thread(connection).is_working()
                    && client.thread(connection).workspace_setup().is_none()
            })
            .await;
        let works_in = client
            .project_thread(thread_id)
            .expect("the thread")
            .workspace
            .clone();
        if matches!(then, Then::UseLocal) {
            assert_eq!(works_in, None);
        } else {
            made += 1;
            let pasture = works_in.expect("the thread works in a pasture");
            assert!(pasture.join("two.txt").exists());
            assert!(!pasture.join("one.txt").exists());
        }
        assert_eq!(pastures(&client), made);
    }
}
