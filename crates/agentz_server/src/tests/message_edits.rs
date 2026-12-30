//! Edit from Here: the user's message and the conversation after it replaced, in a new
//! session told only what came before it, with the files put back if asked.

use super::*;

/// The index of the user's message that says `text`.
fn message_at(client: &TestClient, thread_id: ThreadId, text: &str) -> usize {
    client
        .thread(ConnectionId::Thread(thread_id))
        .entries()
        .iter()
        .position(|entry| matches!(entry, Entry::UserMessage(message) if message == text))
        .expect("the message")
}

/// Edits the message at `entry` into `text`, until the edited thread's messages are `messages`
/// and its agent has answered.
async fn edit(
    client: &mut TestClient,
    thread_id: ThreadId,
    entry: usize,
    text: &str,
    messages: &[&str],
) {
    client
        .ok(Request::EditMessage {
            thread_id,
            entry,
            prompt: PromptPart::text(text),
            put_files_back: false,
        })
        .await;
    let connection = ConnectionId::Thread(thread_id);
    client
        .wait_until(|client| {
            let thread = client.thread(connection);
            !thread.is_working()
                && client.user_messages(thread_id) == messages
                && matches!(thread.entries().last(), Some(Entry::AgentMessage(_)))
        })
        .await;
}

/// The edited message goes to a new session, which knows only the conversation before it,
/// in place of it and what came after; what was replaced stays to be shown.
#[tokio::test(flavor = "multi_thread")]
async fn an_edited_message_replaces_the_conversation_from_there() {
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
    let mut client = server.connect().await;
    client.ok(Request::SubscribeSession).await;
    let thread_id = client.create_thread(&server).await;
    let connection = ConnectionId::Thread(thread_id);
    client.wait_until_ready(thread_id).await;
    client.prompt_and_wait(thread_id, "hello").await;
    client.prompt_and_wait(thread_id, "second").await;
    // The thread is named by its first message, before the edit and after it.
    let title = |client: &TestClient| {
        client
            .project_thread(thread_id)
            .map(|thread| thread.title.clone())
    };
    assert_eq!(title(&client).as_deref(), Some("hello"));
    let second = message_at(&client, thread_id, "second");
    let replaced = client.thread(connection).entries()[second..].to_vec();

    // Only the user's own messages can be edited.
    let error = client
        .request(Request::EditMessage {
            thread_id,
            entry: second + 1,
            prompt: PromptPart::text("recall"),
            put_files_back: false,
        })
        .await
        .expect_err("a reply isn't a message of the user's");
    assert!(
        error.message.contains("your own messages"),
        "{}",
        error.message
    );

    edit(
        &mut client,
        thread_id,
        second,
        "recall",
        &["hello", "recall"],
    )
    .await;
    assert_eq!(client.user_messages(thread_id), ["hello", "recall"]);
    let thread = client.thread(connection);
    assert!(
        agent_text(thread).ends_with("Remembered: hello"),
        "{}",
        agent_text(thread)
    );
    let mark = *thread.edit_mark(second).expect("the edit's mark");
    assert_eq!(mark.messages, 2);
    assert!(matches!(
        thread.handoff_mark(second).map(|mark| &mark.source),
        Some(HandoffSource::Edit)
    ));
    assert_eq!(thread.state.finished_turns.len(), 2);
    // The edited message's turn is its own, not the conversation's from its start.
    assert_eq!(thread.state.finished_turns[1].entries_start, second + 1);
    assert!(thread.steered_messages().is_empty());
    assert!(thread.sent_time(second).is_some());
    assert_eq!(title(&client).as_deref(), Some("hello"));
    // A new session, not the thread's, which knows what's replaced.
    assert_eq!(thread.session_restore(), Some(SessionRestore::New));
    let Response::Entries(entries) = client
        .ok(Request::ReplacedEntries {
            thread_id,
            made_at: mark.made_at,
        })
        .await
    else {
        panic!("expected the replaced entries");
    };
    assert_eq!(entries, replaced);

    // The first message has nothing before it to bring.
    let replaced = client.thread(connection).entries().to_vec();
    edit(&mut client, thread_id, 0, "recall", &["recall"]).await;
    assert_eq!(client.user_messages(thread_id), ["recall"]);
    client
        .wait_until(|client| title(client).as_deref() == Some("recall"))
        .await;
    let thread = client.thread(connection);
    assert_eq!(agent_text(thread), "Remembered: nothing");
    assert_eq!(thread.state.edits.len(), 1);
    assert_eq!(thread.edit_mark(0).map(|mark| mark.messages), Some(4));

    let entries = client.thread(connection).entries.clone();
    let mark = *client
        .thread(connection)
        .edit_mark(0)
        .expect("the edit's mark");

    // It all stays in the transcript, past the server.
    client.ok(Request::Shutdown).await;
    tokio::time::timeout(TIMEOUT, server.handle.stopped())
        .await
        .expect("the server stops");
    drop(client);
    let Some(server) = TestServer::start_with_agent(server.data_dir, server.project_dir, command)
    else {
        return;
    };
    let mut client = server.connect().await;
    client.subscribe_thread(connection).await;
    client
        .wait_until(|client| client.thread(connection).entries == entries)
        .await;
    assert_eq!(client.thread(connection).state.edits, [mark]);
    let Response::Entries(entries) = client
        .ok(Request::ReplacedEntries {
            thread_id,
            made_at: mark.made_at,
        })
        .await
    else {
        panic!("expected the replaced entries");
    };
    assert_eq!(entries, replaced);
}

/// A thread in a worktree of its own, where files can go back, with `agent` on ACP v2 if `v2`.
async fn thread_in_a_worktree(
    agent: AgentCommand,
    v2: bool,
) -> Option<(TestServer, TestClient, ThreadId)> {
    let server = TestServer::start_with_agent(
        tempfile::tempdir().expect("temp dir"),
        tempfile::tempdir().expect("temp dir"),
        agent,
    )?;
    let repository = server.project_dir.path();
    make_repository(repository, &[("README.md", "one\n")]).await;
    let mut client = server.connect().await;
    let Response::Session(session) = client.ok(Request::SubscribeSession).await else {
        panic!("expected a session snapshot");
    };
    client.projects = Some(session.projects);
    if v2 {
        client.ok(Request::SetAcpV2(true)).await;
    }
    let project_id = client.add_project(repository).await;
    let Response::ThreadCreated(thread_id) = client
        .ok(Request::CreateThread {
            project_id,
            agent_id: AgentId::new("mock"),
            workspace: WorkspaceChoice::New {
                kind: WorkspaceKind::Worktree,
                base: None,
                branch: Some("edits".into()),
            },
            account: Default::default(),
            config_options: Vec::new(),
        })
        .await
    else {
        panic!("expected a thread");
    };
    client.wait_until_ready(thread_id).await;
    Some((server, client, thread_id))
}

/// The thread's worktree, made with its first message.
fn worktree_of(client: &TestClient, thread_id: ThreadId) -> PathBuf {
    client
        .project_thread(thread_id)
        .and_then(|thread| thread.workspace.clone())
        .expect("the thread works in a worktree")
}

/// Put back: the files go back to the checkpoint the message's turn started from, and those
/// changed since are listed first.
#[tokio::test(flavor = "multi_thread")]
async fn an_edit_puts_back_the_files_changed_since_the_message() {
    let Some(command) = mock_agent() else {
        return;
    };
    let Some((_server, mut client, thread_id)) = thread_in_a_worktree(command, false).await else {
        return;
    };
    client.prompt_and_wait(thread_id, "write a.txt hi").await;
    client.prompt_and_wait(thread_id, "write b.txt bye").await;
    let worktree = worktree_of(&client, thread_id);
    let second = message_at(&client, thread_id, "write b.txt bye");
    let Response::ChangedFiles(files) = client
        .ok(Request::ChangesSinceMessage {
            thread_id,
            entry: second,
        })
        .await
    else {
        panic!("expected the changed files");
    };
    assert_eq!(files, ["b.txt"]);
    let Response::ChangedFiles(files) = client
        .ok(Request::ChangesSinceMessage {
            thread_id,
            entry: 0,
        })
        .await
    else {
        panic!("expected the changed files");
    };
    assert_eq!(files, ["a.txt", "b.txt"]);

    client
        .ok(Request::EditMessage {
            thread_id,
            entry: second,
            prompt: PromptPart::text("hello"),
            put_files_back: true,
        })
        .await;
    assert!(!worktree.join("b.txt").exists());
    assert!(worktree.join("a.txt").exists());
    let connection = ConnectionId::Thread(thread_id);
    client
        .wait_until(|client| {
            let thread = client.thread(connection);
            !thread.is_working()
                && agent_text(thread).ends_with("Echo: hello [with agentz://handoff]")
        })
        .await;
    let diff = client.thread_diff(thread_id, DiffScope::All).await;
    assert_eq!(diff_files(&diff), vec![("a.txt", FileChange::Added, 1, 0)]);
}

/// The refs agentZ keeps for the thread, with the commits they name.
async fn checkpoint_refs(worktree: &std::path::Path) -> String {
    git(
        worktree,
        &[
            "for-each-ref",
            "--format=%(refname) %(objectname)",
            "refs/agentz",
        ],
    )
    .await
}

/// An agent that refuses to rewind leaves the files, and the checkpoints they'd go back to, as
/// they are.
#[tokio::test(flavor = "multi_thread")]
async fn files_stay_when_the_agent_refuses_an_edit() {
    let Some(mut command) = mock_agent() else {
        return;
    };
    command.env.insert("MOCK_REWIND".into(), "fail".into());
    command.env.insert("MOCK_ACP_V2".into(), "1".into());
    let Some((_server, mut client, thread_id)) = thread_in_a_worktree(command, true).await else {
        return;
    };
    client.prompt_and_wait(thread_id, "hello").await;
    client.prompt_and_wait(thread_id, "write b.txt bye").await;
    let worktree = worktree_of(&client, thread_id);
    std::fs::write(worktree.join("README.md"), "by hand\n").expect("a file");
    let refs = checkpoint_refs(&worktree).await;
    let error = client
        .request(Request::EditMessage {
            thread_id,
            entry: message_at(&client, thread_id, "write b.txt bye"),
            prompt: PromptPart::text("hello"),
            put_files_back: true,
        })
        .await
        .expect_err("the agent refuses");
    assert!(error.message.contains("refused"), "{}", error.message);
    assert!(worktree.join("b.txt").exists());
    assert_eq!(
        std::fs::read_to_string(worktree.join("README.md")).expect("read"),
        "by hand\n"
    );
    assert_eq!(checkpoint_refs(&worktree).await, refs);
}

/// Once the agent has rewound, the files go back and the edit is sent. When they can't, it says
/// so, and the conversation, which can't come back, goes on from there.
#[tokio::test(flavor = "multi_thread")]
async fn files_go_back_once_the_agent_has_rewound() {
    for can_write in [true, false] {
        let Some(mut command) = mock_agent() else {
            return;
        };
        command.env.insert("MOCK_REWIND".into(), "1".into());
        command.env.insert("MOCK_ACP_V2".into(), "1".into());
        let Some((_server, mut client, thread_id)) = thread_in_a_worktree(command, true).await
        else {
            return;
        };
        client.prompt_and_wait(thread_id, "hello").await;
        let worktree = worktree_of(&client, thread_id);
        let smudge = if can_write { "cat" } else { "false" };
        git(&worktree, &["config", "filter.asset.required", "true"]).await;
        git(&worktree, &["config", "filter.asset.clean", "cat"]).await;
        git(&worktree, &["config", "filter.asset.smudge", smudge]).await;
        std::fs::write(worktree.join(".gitattributes"), "*.asset filter=asset\n").expect("a file");
        std::fs::write(worktree.join("big.asset"), "big\n").expect("a file");
        client.prompt_and_wait(thread_id, "delete big.asset").await;
        assert!(!worktree.join("big.asset").exists());

        let edited = client
            .request(Request::EditMessage {
                thread_id,
                entry: message_at(&client, thread_id, "delete big.asset"),
                prompt: PromptPart::text("revised"),
                put_files_back: true,
            })
            .await;
        assert_eq!(worktree.join("big.asset").exists(), can_write);
        if can_write {
            edited.expect("edited");
            client.wait_until_ready(thread_id).await;
            assert_eq!(client.user_messages(thread_id), ["hello", "revised"]);
        } else {
            let error = edited.expect_err("the files can't go back").message;
            assert!(error.contains("the conversation went back"), "{error}");
            assert_eq!(client.user_messages(thread_id), ["hello"]);
            client.prompt_and_wait(thread_id, "revised").await;
            assert_eq!(client.user_messages(thread_id), ["hello", "revised"]);
        }
    }
}

/// A task works in its parent's folder, so files can't go back there while it runs, though the
/// parent's own turn is over.
#[tokio::test(flavor = "multi_thread")]
async fn files_stay_while_a_subthread_works_there() {
    let Some(command) = mock_agent() else {
        return;
    };
    let Some((_server, mut client, thread_id)) = thread_in_a_worktree(command, false).await else {
        return;
    };
    client.prompt_and_wait(thread_id, "write a.txt hi").await;
    let task = task_id(
        &client
            .tool(
                thread_id,
                "agentz_subthread_start",
                json!({"task": "running"}),
            )
            .await,
    );
    client.subscribe_thread(ConnectionId::Thread(task)).await;
    client
        .wait_until(|client| client.thread(ConnectionId::Thread(task)).is_working())
        .await;
    let worktree = worktree_of(&client, thread_id);
    std::fs::write(worktree.join("task.txt"), "the task's\n").expect("a file");
    let edit = |put_files_back| Request::EditMessage {
        thread_id,
        entry: 0,
        prompt: PromptPart::text("hello"),
        put_files_back,
    };
    let error = client.request(edit(true)).await.expect_err("it's refused");
    assert!(
        error.message.contains("a turn is running"),
        "{}",
        error.message
    );
    assert!(worktree.join("a.txt").exists());
    assert!(worktree.join("task.txt").exists());
    client.ok(edit(false)).await;
}

/// When the agent announces a rewind cursor before a user message, which it can on ACP v2,
/// editing it rewinds the same session in place (no new session and no `agentz://handoff`), and
/// leaves files alone. When the agent refuses or omits `session_rewound`, the edit fails and
/// the transcript stays untouched.
#[tokio::test(flavor = "multi_thread")]
async fn editing_a_message_with_a_rewind_cursor_rewinds_in_place() {
    for mode in ["1", "fail", "no-update"] {
        let Some(mut command) = mock_agent() else {
            return;
        };
        command.env.insert("MOCK_REWIND".into(), mode.into());
        command.env.insert("MOCK_ACP_V2".into(), "1".into());
        let Some(server) = TestServer::start_with_agent(
            tempfile::tempdir().expect("temp dir"),
            tempfile::tempdir().expect("temp dir"),
            command,
        ) else {
            return;
        };
        let mut client = server.connect().await;
        client.ok(Request::SubscribeSession).await;
        client.ok(Request::SetAcpV2(true)).await;
        let project_id = client.add_project(server.project_dir.path()).await;
        let Response::ThreadCreated(thread_id) = client
            .ok(Request::CreateThread {
                project_id,
                agent_id: AgentId::new("mock"),
                workspace: Default::default(),
                account: AccountChoice::Default,
                config_options: Vec::new(),
            })
            .await
        else {
            panic!("expected a thread");
        };
        let connection = ConnectionId::Thread(thread_id);
        client.subscribe_thread(connection).await;
        for text in ["first", "second"] {
            client
                .ok(Request::Prompt {
                    connection,
                    prompt: PromptPart::text(text),
                    message_id: None,
                })
                .await;
            client
                .wait_until(|client| {
                    let thread = client.thread(connection);
                    !thread.is_working() && agent_text(thread).contains(&format!("Echo: {text}"))
                })
                .await;
        }
        let second = client
            .thread(connection)
            .entries
            .iter()
            .position(|entry| matches!(entry, Entry::UserMessage(text) if text == "second"))
            .expect("second user message");
        let outcome = client
            .request(Request::EditMessage {
                thread_id,
                entry: second,
                prompt: PromptPart::text("revised"),
                put_files_back: false,
            })
            .await;
        if mode == "1" {
            assert!(outcome.is_ok(), "mode {mode}: {outcome:?}");
            client
                .wait_until(|client| {
                    let thread = client.thread(connection);
                    !thread.is_working() && agent_text(thread).ends_with("Echo: revised")
                })
                .await;
            let text = agent_text(client.thread(connection));
            assert!(
                !text.contains("agentz://handoff"),
                "unexpected handoff: {text}"
            );
            assert!(
                !text.contains("Echo: second"),
                "stale reply remained: {text}"
            );
            assert_eq!(client.user_messages(thread_id), ["first", "revised"]);
        } else {
            assert!(outcome.is_err(), "mode {mode} should fail: {outcome:?}");
            assert_eq!(client.user_messages(thread_id), ["first", "second"]);
        }
    }
}
