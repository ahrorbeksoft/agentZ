//! What a message does to a thread that's put away: an archived one comes back, and a snoozed
//! one wakes, unless the message leaves it snoozed.

use super::*;

async fn connect(server: &TestServer) -> TestClient {
    let mut client = server.connect().await;
    let Response::Session(session) = client.ok(Request::SubscribeSession).await else {
        panic!("expected a session snapshot");
    };
    client.projects = Some(session.projects);
    client
}

fn is_archived(client: &TestClient, thread_id: ThreadId) -> bool {
    client
        .project_thread(thread_id)
        .is_some_and(|thread| thread.archived_at.is_some())
}

async fn prompt(client: &mut TestClient, thread_id: ThreadId, text: &str) {
    client
        .ok(Request::Prompt {
            connection: ConnectionId::Thread(thread_id),
            prompt: PromptPart::text(text),
            message_id: None,
        })
        .await;
}

/// The user's message to an archived thread brings it back and is answered. One sent while its
/// agent still works brings it back too, and goes once that turn ends, after what was queued
/// before it was archived, and so does Send Now on what's queued.
#[tokio::test(flavor = "multi_thread")]
async fn a_message_brings_an_archived_thread_back() {
    let Some(server) = TestServer::start() else {
        return;
    };
    let mut client = connect(&server).await;
    let thread_id = client.create_thread(&server).await;
    let connection = ConnectionId::Thread(thread_id);
    client.wait_until_ready(thread_id).await;
    prompt_and_wait(&mut client, thread_id, "hello").await;
    client.ok(Request::ArchiveThread(thread_id)).await;
    client
        .wait_until(|client| is_archived(client, thread_id))
        .await;

    prompt_and_wait(&mut client, thread_id, "again").await;
    assert_eq!(client.user_messages(thread_id), ["hello", "again"]);
    client
        .wait_until(|client| !is_archived(client, thread_id))
        .await;

    // An edit of one, open as it was archived, does too.
    client.ok(Request::ArchiveThread(thread_id)).await;
    client
        .wait_until(|client| is_archived(client, thread_id))
        .await;
    let entry = client
        .thread(connection)
        .entries()
        .iter()
        .rposition(|entry| matches!(entry, Entry::UserMessage(_)))
        .expect("the message");
    client
        .ok(Request::EditMessage {
            thread_id,
            entry,
            prompt: PromptPart::text("once more"),
            put_files_back: false,
        })
        .await;
    client
        .wait_until(|client| {
            !is_archived(client, thread_id)
                && client.user_messages(thread_id) == ["hello", "once more"]
                && !client.thread(connection).is_working()
        })
        .await;

    client.start_waiting_turn(thread_id).await;
    client.queue(thread_id, "first").await;
    client.ok(Request::ArchiveThread(thread_id)).await;
    client
        .wait_until(|client| is_archived(client, thread_id))
        .await;
    client.queue(thread_id, "second").await;
    client
        .wait_until(|client| {
            !is_archived(client, thread_id) && client.queued_texts(thread_id) == ["first", "second"]
        })
        .await;
    client.ok(Request::Cancel(connection)).await;
    client
        .wait_until(|client| {
            client
                .user_messages(thread_id)
                .ends_with(&["first".to_string(), "second".to_string()])
                && !client.thread(connection).is_working()
        })
        .await;

    client.start_waiting_turn(thread_id).await;
    client.queue(thread_id, "third").await;
    client.ok(Request::ArchiveThread(thread_id)).await;
    client
        .wait_until(|client| {
            is_archived(client, thread_id) && client.queued_texts(thread_id) == ["third"]
        })
        .await;
    let id = client.thread(connection).state.queued_messages[0].id;
    client
        .ok(Request::SendQueuedMessageNow { connection, id })
        .await;
    client
        .wait_until(|client| {
            !is_archived(client, thread_id)
                && client
                    .user_messages(thread_id)
                    .ends_with(&["third".to_string()])
        })
        .await;
}

/// Left snoozed over a message, a thread answers it and stays snoozed, a queued one included;
/// a turn that asks the user something wakes it. Otherwise a message wakes it.
#[tokio::test(flavor = "multi_thread")]
async fn a_message_can_leave_a_thread_snoozed() {
    let Some(server) = TestServer::start() else {
        return;
    };
    let mut client = connect(&server).await;
    let thread_id = client.create_thread(&server).await;
    client.wait_until_ready(thread_id).await;
    prompt_and_wait(&mut client, thread_id, "hello").await;
    let snoozes = |client: &TestClient| {
        client
            .project_thread(thread_id)
            .is_some_and(|thread| thread.snoozed_until.is_some())
    };
    let snooze = Request::SnoozeThread {
        thread_id,
        until: projects::indefinitely(),
    };

    client.ok(snooze.clone()).await;
    client.ok(Request::KeepSnoozed(thread_id)).await;
    prompt_and_wait(&mut client, thread_id, "quietly").await;
    client.queue(thread_id, "and this").await;
    client
        .wait_until(|client| {
            client.user_messages(thread_id) == ["hello", "quietly", "and this"]
                && !client.thread(ConnectionId::Thread(thread_id)).is_working()
        })
        .await;
    client
        .wait_until(|client| {
            client.project_thread(thread_id).is_some_and(|thread| {
                thread
                    .completed_at
                    .zip(thread.snoozed_at)
                    .is_some_and(|(completed_at, snoozed_at)| completed_at > snoozed_at)
            })
        })
        .await;
    let store = projects::ProjectStore::from_snapshot(client.projects.clone().expect("projects"));
    assert!(store.is_thread_snoozed(thread_id, SystemTime::now()));

    prompt(&mut client, thread_id, "permission").await;
    client
        .wait_until(|client| {
            client.projects.clone().is_some_and(|projects| {
                projects::ProjectStore::from_snapshot(projects)
                    .has_thread_woken(thread_id, SystemTime::now())
            })
        })
        .await;
    client
        .ok(Request::Cancel(ConnectionId::Thread(thread_id)))
        .await;
    client
        .wait_until(|client| !client.thread(ConnectionId::Thread(thread_id)).is_working())
        .await;

    client.ok(Request::WakeThread(thread_id)).await;
    client.ok(snooze).await;
    client.wait_until(snoozes).await;
    prompt(&mut client, thread_id, "wake up").await;
    client.wait_until(|client| !snoozes(client)).await;
}
