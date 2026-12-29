//! Threads moving to other machines. Here: the machine one leaves, by itself.

mod asked;
mod back;
mod between;
mod halfway;
mod luggage;

use super::*;
use agentz_protocol::thread_move::{
    MoveCheck, MoveId, MoveRequest, MoveResponse, MoveState, MovedMachine, Release,
};
use projects::TurnFailure;

fn move_id(number: u8) -> MoveId {
    MoveId(format!("{number:032x}"))
}

fn machine(name: &str) -> MovedMachine {
    MovedMachine {
        id: format!("{name}-id"),
        label: name.into(),
        host: format!("{name}.local"),
    }
}

/// A server whose project folder is a repository with a commit, as only such a one's threads can
/// move.
async fn start_with_repository() -> Option<TestServer> {
    let server = TestServer::start()?;
    make_repository(server.project_dir.path()).await;
    Some(server)
}

async fn make_repository(folder: &Path) {
    git(folder, &["init", "--quiet", "--initial-branch", "main"]).await;
    git(folder, &["config", "user.name", "Test"]).await;
    git(folder, &["config", "user.email", "test@example.com"]).await;
    std::fs::write(folder.join("README.md"), "A project.\n").expect("write");
    git(folder, &["add", "."]).await;
    git(folder, &["commit", "--quiet", "--message", "Start"]).await;
}

impl TestClient {
    async fn move_request(&mut self, request: MoveRequest) -> Result<MoveResponse, String> {
        match self.request(Request::MoveThread(request)).await {
            Ok(Response::MoveThread(response)) => Ok(response),
            Ok(response) => panic!("unexpected response: {response:?}"),
            Err(error) => Err(error.message),
        }
    }

    async fn check_move(&mut self, thread_id: ThreadId) -> MoveCheck {
        match self.move_request(MoveRequest::Check { thread_id }).await {
            Ok(MoveResponse::Check(check)) => check,
            response => panic!("unexpected response: {response:?}"),
        }
    }

    async fn pack(&mut self, id: &MoveId, thread_id: ThreadId) -> Result<MoveResponse, String> {
        self.move_request(MoveRequest::Pack {
            id: id.clone(),
            thread_id,
            from: machine("mac"),
            to: machine("devbox1"),
            have: Vec::new(),
        })
        .await
    }

    async fn release(&mut self, id: &MoveId, why: Release) -> Result<MoveResponse, String> {
        self.move_request(MoveRequest::Release {
            id: id.clone(),
            why,
        })
        .await
    }

    async fn watch_session(&mut self) {
        let Response::Session(session) = self.ok(Request::SubscribeSession).await else {
            panic!("expected a session snapshot");
        };
        self.projects = Some(session.projects);
    }

    fn move_state(&self, thread_id: ThreadId) -> Option<MoveState> {
        Some(
            self.project_thread(thread_id)?
                .moving_to
                .as_ref()?
                .state
                .clone(),
        )
    }

    async fn refused(&mut self, request: Request) -> String {
        let description = format!("{request:?}");
        match self.request(request).await {
            Err(error) => error.message,
            Ok(response) => panic!("{description} was taken: {response:?}"),
        }
    }
}

/// A thread on its way takes nothing, from the user or from agents, and its agent and what it
/// left running are only paused: given back, the same process answers.
#[tokio::test(flavor = "multi_thread")]
async fn a_thread_being_sent_is_shut_and_comes_back_as_it_was() {
    let Some(server) = start_with_repository().await else {
        return;
    };
    let mut client = server.connect().await;
    client.watch_session().await;
    let thread_id = client.create_thread(&server).await;
    let project_id = client.project_thread(thread_id).expect("listed").project_id;
    let asking = client.create_thread_in(project_id).await;
    let connection = ConnectionId::Thread(thread_id);
    client
        .prompt_ready(thread_id, "leave-running exec sleep 600")
        .await;
    let left_running: u32 = agent_text(client.thread(connection))
        .trim_start_matches("Left running: ")
        .trim_end_matches('.')
        .parse()
        .expect("its id");
    let agent = server
        .handle
        .on_server(move |server| server.agent_pid(thread_id))
        .await;
    assert!(agent.is_some());
    assert_eq!(client.check_move(thread_id).await.refusal, None);

    let id = move_id(1);
    let packed = client.pack(&id, thread_id).await;
    assert!(
        matches!(&packed, Ok(MoveResponse::Packed { files }) if files.len() == 2),
        "{packed:?}"
    );
    assert_eq!(client.move_state(thread_id), Some(MoveState::Sending));

    let shut = "The thread is moving to devbox1.";
    for request in [
        Request::Prompt {
            connection,
            prompt: PromptPart::text("hello"),
            message_id: Some(1),
        },
        Request::QueueMessage {
            connection,
            prompt: PromptPart::text("hello"),
            message_id: Some(2),
        },
        Request::SwitchAgent {
            thread_id,
            agent_id: AgentId::new("mock"),
            account: AccountChoice::Account(AccountId(1)),
            config_options: Vec::new(),
        },
        Request::SwitchBranch {
            thread_id,
            branch: "other".into(),
            create: true,
        },
        Request::GitCommit {
            thread_id,
            message: "Commit".into(),
            push: false,
        },
        Request::RestoreCheckpoint {
            thread_id,
            scope: DiffScope::LatestTurn,
        },
        Request::EditMessage {
            thread_id,
            entry: 0,
            prompt: PromptPart::text("hello"),
            put_files_back: false,
        },
        Request::SetConfigOption {
            connection,
            config_id: acp::SessionConfigId::new("mode"),
            value: acp::SessionConfigOptionValue::value_id("plan"),
        },
        Request::StartTerminal(thread_id),
        Request::RenameThread {
            thread_id,
            title: "Other".into(),
        },
        Request::ArchiveThread(thread_id),
        Request::DeleteThread(thread_id),
    ] {
        assert_eq!(client.refused(request).await, shut);
    }
    assert!(
        client
            .refused(Request::RemoveProject(project_id))
            .await
            .contains("moving to another machine")
    );
    let code = client
        .tool_failure(
            ToolCaller::Thread(asking),
            "agentz_thread_send",
            json!({"threadId": thread_id.0, "message": "hello"}),
        )
        .await;
    assert_eq!(code, "thread_moving");
    // It can't be sent twice at once.
    assert_eq!(
        client.pack(&move_id(2), thread_id).await,
        Err(shut.to_string())
    );
    assert_eq!(
        client.check_move(thread_id).await.refusal.as_deref(),
        Some(shut)
    );
    let on_its_way = server
        .handle
        .on_server(|server| server.threads_on_their_way())
        .await;
    assert_eq!(on_its_way.len(), 1);
    #[cfg(target_os = "linux")]
    assert!(super::left_running::runs(left_running));

    assert_eq!(
        client.release(&id, Release::Cancelled).await,
        Ok(MoveResponse::Done)
    );
    assert_eq!(client.move_state(thread_id), None);
    client.prompt_and_wait(thread_id, "hello").await;
    assert!(agent_text(client.thread(connection)).ends_with("Echo: hello"));
    let after = server
        .handle
        .on_server(move |server| server.agent_pid(thread_id))
        .await;
    assert_eq!(after, agent);
    #[cfg(target_os = "linux")]
    assert!(super::left_running::runs(left_running));
    let _ = left_running;

    // A Confirm or Cancel that comes late does nothing.
    assert!(
        client
            .move_request(MoveRequest::Confirm { id: id.clone() })
            .await
            .is_err()
    );
    assert!(client.release(&id, Release::Cancelled).await.is_err());
    assert_eq!(client.move_state(thread_id), None);
}

/// Another app cancels the move while the thread is packed, whose app hears it.
#[tokio::test(flavor = "multi_thread")]
async fn an_app_hears_that_another_cancelled_its_move() {
    let Some(server) = start_with_repository().await else {
        return;
    };
    let mut client = server.connect().await;
    client.watch_session().await;
    let thread_id = client.create_thread(&server).await;
    client.prompt_ready(thread_id, "hello").await;
    let mut mover = server.connect().await;
    let id = move_id(1);
    let pack = Request::MoveThread(MoveRequest::Pack {
        id: id.clone(),
        thread_id,
        from: machine("mac"),
        to: machine("devbox1"),
        have: Vec::new(),
    });
    let (packed, cancelled) =
        tokio::join!(tokio::time::timeout(TIMEOUT, mover.request(pack)), async {
            client
                .wait_until(|client| client.move_state(thread_id) == Some(MoveState::Sending))
                .await;
            client.release(&id, Release::Cancelled).await
        });
    assert_eq!(cancelled, Ok(MoveResponse::Done));
    let error = packed
        .expect("it's answered")
        .expect_err("it isn't packed any more");
    assert_eq!(error.message, "The move was cancelled.");
}

/// A thread whose files a request is changing waits for it, or it would go with half of that.
#[tokio::test(flavor = "multi_thread")]
async fn a_thread_being_committed_waits() {
    let Some(server) = start_with_repository().await else {
        return;
    };
    let mut client = server.connect().await;
    client.watch_session().await;
    let thread_id = client.create_thread(&server).await;
    client.prompt_ready(thread_id, "write work.txt one").await;
    let folder = server.project_dir.path();
    let hook = folder.join(".git/hooks/pre-commit");
    let gate = folder.join(".git/go-on");
    let script = format!(
        "#!/bin/sh\ntouch .git/started\nwhile [ ! -e '{}' ]; do sleep 0.05; done\n",
        gate.display()
    );
    std::fs::create_dir_all(folder.join(".git/hooks")).expect("a folder");
    std::fs::write(&hook, script).expect("write");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;

        std::fs::set_permissions(&hook, std::fs::Permissions::from_mode(0o755)).expect("runs");
    }
    let mut committing = server.connect().await;
    let commit = Request::GitCommit {
        thread_id,
        message: "Mine".into(),
        push: false,
    };
    let (committed, ()) = tokio::join!(committing.request(commit), async {
        while !folder.join(".git/started").exists() {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        let waits = "Its files are being changed. Wait a moment, then move it.";
        let check = client.check_move(thread_id).await;
        assert_eq!(check.working.as_deref(), Some(waits));
        assert_eq!(
            client.pack(&move_id(1), thread_id).await,
            Err(waits.to_string())
        );
        std::fs::write(&gate, "").expect("write");
    });
    assert!(committed.is_ok(), "{committed:?}");
    assert_eq!(client.check_move(thread_id).await.working, None);
}

impl TestClient {
    async fn prompt_ready(&mut self, thread_id: ThreadId, text: &str) {
        self.wait_until_ready(thread_id).await;
        self.prompt_and_wait(thread_id, text).await;
    }
}

/// The app that sends a thread goes: before the other machine was asked, the thread goes on
/// here. After, it stays shut, as the thread may be there.
#[tokio::test(flavor = "multi_thread")]
async fn an_app_that_goes_gives_back_only_what_it_was_sending() {
    let Some(server) = start_with_repository().await else {
        return;
    };
    let mut watching = server.connect().await;
    watching.watch_session().await;
    let thread_id = watching.create_thread(&server).await;
    watching.prompt_ready(thread_id, "hello").await;

    let mut moving = server.connect().await;
    let id = move_id(1);
    moving.pack(&id, thread_id).await.expect("packs");
    drop(moving);
    watching
        .wait_until(|client| {
            matches!(client.move_state(thread_id), Some(MoveState::Failed { reason })
                if reason == "The connection was lost.")
        })
        .await;
    watching.prompt_and_wait(thread_id, "again").await;
    // The user went on here, so why it failed is gone already.
    assert_eq!(watching.move_state(thread_id), None);
    watching
        .release(&id, Release::Dismissed)
        .await
        .expect("dismisses");

    let mut moving = server.connect().await;
    let id = move_id(2);
    moving.pack(&id, thread_id).await.expect("packs");
    assert_eq!(
        moving
            .move_request(MoveRequest::Confirm { id: id.clone() })
            .await,
        Ok(MoveResponse::Confirmed {
            changed: Vec::new()
        })
    );
    // Only the app that asked the other machine may give up on its answer while it's here, and
    // a Cancel that crossed with Confirm is refused.
    assert!(watching.release(&id, Release::KeptHere).await.is_err());
    assert!(moving.release(&id, Release::Cancelled).await.is_err());
    drop(moving);
    eventually_async(&server, |server| server.clients_count() == 1).await;
    watching
        .wait_until(|client| {
            matches!(
                client.move_state(thread_id),
                Some(MoveState::Confirming { .. })
            )
        })
        .await;
    assert_eq!(
        watching
            .refused(Request::Prompt {
                connection: ConnectionId::Thread(thread_id),
                prompt: PromptPart::text("hello"),
                message_id: None,
            })
            .await,
        "The thread is moving to devbox1."
    );
    watching
        .release(&id, Release::KeptHere)
        .await
        .expect("keeps it");
    watching.prompt_and_wait(thread_id, "kept").await;
}

/// A failed move shows in the list, and what was queued, which may be meant for the other
/// machine, waits until the user goes on here: by closing the error or by writing.
#[tokio::test(flavor = "multi_thread")]
async fn a_failed_move_holds_the_queue_until_the_user_goes_on() {
    let Some(server) = start_with_repository().await else {
        return;
    };
    let mut client = server.connect().await;
    client.watch_session().await;
    let thread_id = client.create_thread(&server).await;
    client.prompt_ready(thread_id, "hello").await;
    let failure = |client: &TestClient| {
        client
            .project_thread(thread_id)
            .and_then(|thread| thread.failure)
    };

    for (number, queued) in [(1, "first"), (2, "second")] {
        let id = move_id(number);
        client.pack(&id, thread_id).await.expect("packs");
        server
            .handle
            .on_server(move |server| {
                server.queue_for_test(thread_id, PromptPart::text(queued));
                server.let_queue_go_for_test(thread_id);
            })
            .await;
        client
            .release(&id, Release::Failed("The line dropped.".into()))
            .await
            .expect("fails");
        assert_eq!(failure(&client), Some(TurnFailure::CouldNotMove));
        // The queue is looked at after each request.
        client.wait_until_ready(thread_id).await;
        client.ok(Request::Ping).await;
        client.ok(Request::Ping).await;
        assert_eq!(client.queued_texts(thread_id), [queued]);
        assert!(
            !client
                .user_messages(thread_id)
                .contains(&queued.to_string())
        );

        if number == 1 {
            client
                .release(&id, Release::Dismissed)
                .await
                .expect("closes it");
        } else {
            client
                .ok(Request::Prompt {
                    connection: ConnectionId::Thread(thread_id),
                    prompt: PromptPart::text("last"),
                    message_id: None,
                })
                .await;
        }
        assert_eq!(client.move_state(thread_id), None);
        assert_eq!(failure(&client), None);
        client
            .wait_until(|client| {
                client.queued_texts(thread_id).is_empty()
                    && client
                        .user_messages(thread_id)
                        .contains(&queued.to_string())
                    && !client.thread(ConnectionId::Thread(thread_id)).is_working()
            })
            .await;
    }
    assert_eq!(
        client.user_messages(thread_id),
        ["hello", "first", "second", "last"]
    );
}

async fn eventually_async(
    server: &TestServer,
    done: impl Fn(&crate::server::Server) -> bool + Copy + Send + 'static,
) {
    tokio::time::timeout(TIMEOUT, async {
        while !server
            .handle
            .on_server(move |server: &mut crate::server::Server| done(server))
            .await
        {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("timed out");
}

/// Once the thread is on the other machine, this one only reads: its agent ends with what it
/// left, opening it starts none, and other threads' agents are told where it goes on. Go On
/// Here makes it a thread again, with what was queued back in the composer.
#[tokio::test(flavor = "multi_thread")]
async fn the_copy_that_stays_only_reads_until_it_goes_on_here() {
    let Some(server) = start_with_repository().await else {
        return;
    };
    let mut client = server.connect().await;
    client.watch_session().await;
    let thread_id = client.create_thread(&server).await;
    let project_id = client.project_thread(thread_id).expect("listed").project_id;
    let asking = client.create_thread_in(project_id).await;
    let connection = ConnectionId::Thread(thread_id);
    client.prompt_ready(thread_id, "hello").await;
    let id = move_id(1);
    client.pack(&id, thread_id).await.expect("packs");
    // Nothing was asked of the other machine, so it can't have answered.
    assert!(
        client
            .move_request(MoveRequest::Finish {
                id: id.clone(),
                thread_id: ThreadId(7),
            })
            .await
            .is_err()
    );
    client
        .move_request(MoveRequest::Confirm { id: id.clone() })
        .await
        .expect("confirms");
    // Asked again after its answer was lost, it says the same.
    for _ in 0..2 {
        client
            .move_request(MoveRequest::Finish {
                id: id.clone(),
                thread_id: ThreadId(7),
            })
            .await
            .expect("finishes");
    }
    let has_agent = move |server: &mut crate::server::Server| server.agent_pid(thread_id).is_some();
    assert!(!server.handle.on_server(has_agent).await);
    let mut other = server.connect().await;
    other.subscribe_thread(connection).await;
    assert!(agent_text(other.thread(connection)).contains("Echo: hello"));
    assert!(!server.handle.on_server(has_agent).await);
    assert_eq!(
        other
            .refused(Request::Prompt {
                connection,
                prompt: PromptPart::text("hello"),
                message_id: None,
            })
            .await,
        "This thread goes on on devbox1."
    );
    let failed = client
        .call_tool(
            ToolCaller::Thread(asking),
            "agentz_thread_read",
            json!({"threadId": thread_id.0}),
        )
        .await;
    assert_eq!(failed.value["code"], json!("thread_moved"));
    assert_eq!(
        failed.value["message"],
        json!("This thread goes on on devbox1 as thread 7; name that machine.")
    );

    server
        .handle
        .on_server(move |server| {
            server.queue_for_test(thread_id, PromptPart::text("still waiting"))
        })
        .await;
    client
        .release(&id, Release::GoesOnHere)
        .await
        .expect("goes on here");
    client
        .wait_until(|client| {
            client
                .project_thread(thread_id)
                .is_some_and(|thread| thread.unsent_text.as_deref() == Some("still waiting"))
        })
        .await;
    client.wait_until_ready(thread_id).await;
    client.prompt_and_wait(thread_id, "here").await;
}

/// The agent's tools can't move a thread: only the app, for the user.
#[tokio::test(flavor = "multi_thread")]
async fn only_the_app_moves_threads() {
    let Some(server) = start_with_repository().await else {
        return;
    };
    let mut client = server.connect().await;
    let thread_id = client.create_thread(&server).await;
    for kind in [ClientKind::Cli, ClientKind::Mcp] {
        let mut other = server.connect_as(kind).await;
        assert_eq!(
            other.move_request(MoveRequest::Check { thread_id }).await,
            Err("only the app moves threads".to_string())
        );
        assert_eq!(
            other.pack(&move_id(1), thread_id).await,
            Err("only the app moves threads".to_string())
        );
    }
}

/// A thread at work stays, and so does one that isn't a thread of its own.
#[tokio::test(flavor = "multi_thread")]
async fn a_thread_at_work_doesnt_go() {
    let Some(server) = start_with_repository().await else {
        return;
    };
    let mut client = server.connect().await;
    client.watch_session().await;
    let thread_id = client.create_thread(&server).await;
    assert_eq!(
        client.check_move(thread_id).await.refusal.as_deref(),
        Some("Only a project's thread or a chat can move.")
    );
    client.prompt_ready(thread_id, "hello").await;
    client.start_waiting_turn(thread_id).await;
    assert_eq!(
        client.pack(&move_id(1), thread_id).await,
        Err("The agent is waiting for your answer. Answer it or stop it, then move it.".into())
    );
    client.answer_permission(thread_id).await;
    let connection = ConnectionId::Thread(thread_id);
    client
        .wait_until(|client| !client.thread(connection).is_working())
        .await;
    client
        .ok(Request::Prompt {
            connection,
            prompt: PromptPart::text("running"),
            message_id: None,
        })
        .await;
    client
        .wait_until(|client| client.thread(connection).is_working())
        .await;
    assert_eq!(
        client.pack(&move_id(1), thread_id).await,
        Err("The agent is working. Stop it or wait, then move it.".into())
    );
    assert_eq!(client.move_state(thread_id), None);
}

/// The server restarts: what it was sending goes on here, and what the other machine was asked
/// to take stays shut.
#[tokio::test(flavor = "multi_thread")]
async fn a_restart_gives_back_only_what_was_being_sent() {
    let Some(server) = start_with_repository().await else {
        return;
    };
    let mut client = server.connect().await;
    client.watch_session().await;
    let sending = client.create_thread(&server).await;
    let project_id = client.project_thread(sending).expect("listed").project_id;
    let confirming = client.create_thread_in(project_id).await;
    for thread_id in [sending, confirming] {
        client.prompt_ready(thread_id, "hello").await;
    }
    client.pack(&move_id(1), sending).await.expect("packs");
    client.pack(&move_id(2), confirming).await.expect("packs");
    client
        .move_request(MoveRequest::Confirm { id: move_id(2) })
        .await
        .expect("confirms");
    let command = mock_agent().expect("python3 was there");
    let server = super::restarts::restart(server, client, command).await;
    let mut client = server.connect().await;
    client.watch_session().await;
    assert_eq!(
        client.move_state(sending),
        Some(MoveState::Failed {
            reason: "The server restarted.".into()
        })
    );
    assert_eq!(
        client.move_state(confirming),
        Some(MoveState::Confirming {
            changed: Vec::new()
        })
    );
    // Without the app that asked, any may give up on the other machine.
    client
        .release(&move_id(2), Release::KeptHere)
        .await
        .expect("keeps it");
    assert_eq!(client.move_state(confirming), None);
}
