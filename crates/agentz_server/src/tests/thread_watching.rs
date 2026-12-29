//! Threads a client keeps without showing them (`Request::UnwatchThread`): they don't count as
//! open, and showing one again (`Request::WatchThread`) brings the client's copy up to date
//! without sending the conversation again.

use super::*;

/// An archived thread's agent stops a moment after no client shows it, as after an
/// unsubscribe, though the client keeps its copy. Shown again, the agent starts, and the copy
/// gets only what changed: its entries are never sent empty, nor again whole.
#[tokio::test(flavor = "multi_thread")]
async fn a_kept_thread_stops_its_agent_and_catches_up_when_shown_again() {
    let Some(mut command) = mock_agent() else {
        return;
    };
    let dir = tempfile::tempdir().expect("temp dir");
    let closed = dir.path().join("closed");
    command.env.insert(
        "MOCK_CLOSED_FILE".into(),
        closed.to_string_lossy().into_owned(),
    );
    // Its sessions load after a restart.
    command.args.push(
        dir.path()
            .join("history.json")
            .to_string_lossy()
            .into_owned(),
    );
    let Some(server) = TestServer::start_with_agent(
        tempfile::tempdir().expect("temp dir"),
        tempfile::tempdir().expect("temp dir"),
        command,
    ) else {
        return;
    };
    let mut client = server.connect().await;
    client.ok(Request::SubscribeSession).await;
    let thread_id = client.create_thread(&server).await;
    let connection = ConnectionId::Thread(thread_id);
    client.subscribe_thread(connection).await;
    client
        .ok(Request::Prompt {
            connection,
            prompt: PromptPart::text("hello"),
            message_id: None,
        })
        .await;
    client
        .wait_until(|client| {
            let thread = client.thread(connection);
            !thread.is_working() && agent_text(thread) == "Echo: hello"
        })
        .await;
    client.ok(Request::ArchiveThread(thread_id)).await;
    let entries = client.thread(connection).entries.clone();

    client.ok(Request::UnwatchThread(connection)).await;
    let deadline = Instant::now() + Duration::from_secs(10);
    while std::fs::read_to_string(&closed)
        .unwrap_or_default()
        .is_empty()
        && Instant::now() < deadline
    {
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert_eq!(
        std::fs::read_to_string(&closed)
            .unwrap_or_default()
            .lines()
            .count(),
        1,
        "the agent of the kept thread stopped"
    );

    client.events.clear();
    client.ok(Request::WatchThread(connection)).await;
    client
        .wait_until(|client| {
            // The copy says Ready from before: the server has to say so again.
            let is_told = client.events.iter().any(
                |event| matches!(event, Event::Thread { connection: updated, .. } if *updated == connection),
            );
            is_told && client.thread(connection).status() == &ConnectionStatus::Ready
        })
        .await;
    assert_eq!(client.thread(connection).entries, entries);
    for event in &client.events {
        if let Event::Thread {
            connection: updated,
            update,
        } = event
            && *updated == connection
        {
            assert_eq!(update.entry_count, entries.len(), "{update:?}");
            assert!(update.entries.is_empty(), "sent again: {update:?}");
        }
    }
}

/// A kept draft counts as left: one with nothing typed is removed.
#[tokio::test(flavor = "multi_thread")]
async fn a_kept_empty_draft_is_removed() {
    let Some(server) = TestServer::start() else {
        return;
    };
    let mut client = server.connect().await;
    client.ok(Request::SubscribeSession).await;
    let thread_id = client.create_thread(&server).await;
    let connection = ConnectionId::Thread(thread_id);
    client.subscribe_thread(connection).await;
    assert!(
        client
            .projects
            .as_ref()
            .and_then(|projects| projects.threads.iter().find(|t| t.id == thread_id))
            .is_some_and(|thread| thread.is_draft)
    );

    client.ok(Request::UnwatchThread(connection)).await;
    client
        .wait_until(|client| {
            client
                .projects
                .as_ref()
                .is_some_and(|projects| projects.threads.iter().all(|t| t.id != thread_id))
        })
        .await;
}

/// Only a subscription can be kept or shown again.
#[tokio::test(flavor = "multi_thread")]
async fn watching_needs_a_subscription() {
    let Some(server) = TestServer::start() else {
        return;
    };
    let mut client = server.connect().await;
    client.ok(Request::SubscribeSession).await;
    let thread_id = client.create_thread(&server).await;
    let connection = ConnectionId::Thread(thread_id);
    assert!(
        client
            .request(Request::WatchThread(connection))
            .await
            .is_err()
    );
    assert!(
        client
            .request(Request::UnwatchThread(connection))
            .await
            .is_err()
    );
}

/// Switching a thread's account restarts its agent, which reads the conversation again: what
/// the client has isn't emptied and sent again meanwhile, so its view doesn't redo every row.
#[tokio::test(flavor = "multi_thread")]
async fn switching_the_account_keeps_the_clients_conversation() {
    let Some(server) = TestServer::start() else {
        return;
    };
    let mut client = server.connect().await;
    client.ok(Request::SubscribeSession).await;
    let thread_id = client.create_thread(&server).await;
    let connection = ConnectionId::Thread(thread_id);
    client.subscribe_thread(connection).await;
    client
        .ok(Request::Prompt {
            connection,
            prompt: PromptPart::text("build the page"),
            message_id: None,
        })
        .await;
    client
        .wait_until(|client| {
            let thread = client.thread(connection);
            !thread.is_working() && agent_text(thread) == "Echo: build the page"
        })
        .await;
    let entries = client.thread(connection).entries.clone();
    let Response::AccountAdded(work) = client.ok(Request::AddAccount(AgentId::new("mock"))).await
    else {
        panic!("expected an account");
    };

    client.events.clear();
    client
        .ok(Request::SwitchAgent {
            thread_id,
            agent_id: AgentId::new("mock"),
            account: AccountChoice::Account(work),
            config_options: Vec::new(),
        })
        .await;
    client
        .wait_until(|client| !client.thread(connection).pending_handoffs().is_empty())
        .await;
    assert_eq!(client.thread(connection).entries, entries);
    for event in &client.events {
        if let Event::Thread {
            connection: updated,
            update,
        } = event
            && *updated == connection
        {
            assert_eq!(update.entry_count, entries.len(), "{update:?}");
            assert!(update.entries.is_empty(), "sent again: {update:?}");
        }
    }
}
