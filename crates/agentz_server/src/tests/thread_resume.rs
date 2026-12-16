//! A client picking up its copy of a thread, and of the projects, from where it was
//! (`Request::ResumeThread`, `Request::ResubscribeSession` with `projects`): only what changed
//! since comes, and a window or the whole projects when the server can't tell what did.

use agentz_protocol::thread::ThreadUpdate;
use projects::ProjectsUpdate;

use super::*;

/// What a client keeps of a thread to resume it.
struct Copy {
    id: u64,
    revision: u64,
    view: ThreadView,
    bodies: HeldBodies,
}

fn copy_of(client: &TestClient, connection: ConnectionId) -> Copy {
    let (id, revision) = client.copies[&connection];
    Copy {
        id,
        revision,
        view: client.thread(connection).clone(),
        bodies: client.held_bodies[&connection].clone(),
    }
}

/// Resumes `copy` on `client`, which holds it from now on.
async fn resume(client: &mut TestClient, connection: ConnectionId, copy: Copy) -> Response {
    client.threads.insert(connection, copy.view);
    client.held_bodies.insert(connection, copy.bodies);
    client.copies.insert(connection, (copy.id, copy.revision));
    let response = client
        .ok(Request::ResumeThread {
            connection,
            copy: copy.id,
            revision: copy.revision,
        })
        .await;
    if let Response::ThreadResumed { copy } = &response
        && let Some((id, _)) = client.copies.get_mut(&connection)
    {
        *id = *copy;
    }
    response
}

async fn send(client: &mut TestClient, connection: ConnectionId, text: &str) {
    client
        .ok(Request::Prompt {
            connection,
            prompt: PromptPart::text(text),
            message_id: None,
        })
        .await;
    let reply = format!("Echo: {text}");
    client
        .wait_until(|client| {
            let thread = client.thread(connection);
            !thread.is_working() && agent_text(thread).ends_with(&reply)
        })
        .await;
}

fn thread_updates(events: &[Event], connection: ConnectionId) -> Vec<&ThreadUpdate> {
    events
        .iter()
        .filter_map(|event| match event {
            Event::Thread {
                connection: updated,
                update,
            } if *updated == connection => Some(update),
            _ => None,
        })
        .collect()
}

/// A thread opened again, after a turn ran in it from another app, gets only what changed:
/// nothing it had is sent again.
#[tokio::test(flavor = "multi_thread")]
async fn a_thread_opened_again_resumes_from_its_copy() {
    let Some(server) = TestServer::start() else {
        return;
    };
    let mut client = server.connect().await;
    client.ok(Request::SubscribeSession).await;
    let thread_id = client.create_thread(&server).await;
    let connection = ConnectionId::Thread(thread_id);
    client.subscribe_thread(connection).await;
    send(&mut client, connection, "hello").await;
    let copy = copy_of(&client, connection);
    let (id, held) = (copy.id, copy.view.entries.len());
    assert!(copy.revision > 0);
    client.ok(Request::UnsubscribeThread(connection)).await;

    let mut other = server.connect().await;
    other.subscribe_thread(connection).await;
    send(&mut other, connection, "again").await;

    client.events.clear();
    let response = resume(&mut client, connection, copy).await;
    assert_eq!(response, Response::ThreadResumed { copy: id });
    // The bodies of the calls that came cut short.
    client.wait_until(|_| true).await;
    assert_eq!(
        client.thread(connection).entries,
        other.thread(connection).entries
    );
    assert_eq!(
        client.thread(connection).state.message_marks,
        other.thread(connection).state.message_marks
    );
    let updates = thread_updates(&client.events, connection);
    assert!(!updates.is_empty());
    for update in updates {
        assert!(
            update.entries.iter().all(|(index, _)| *index >= held),
            "sent again: {update:?}"
        );
    }
}

/// A connection that dropped while updates went to it resumes from the last it got: the
/// server sends again those it missed. A copy the server still holds for a connection it
/// hasn't noticed dropped is copied, under an id of its own; one it noticed is kept.
#[tokio::test(flavor = "multi_thread")]
async fn a_dropped_connection_gets_the_updates_it_missed() {
    let Some(server) = TestServer::start() else {
        return;
    };
    let mut client = server.connect().await;
    client.ok(Request::SubscribeSession).await;
    let thread_id = client.create_thread(&server).await;
    let connection = ConnectionId::Thread(thread_id);
    client.subscribe_thread(connection).await;
    send(&mut client, connection, "hello").await;
    // What it had when the connection dropped; what came after was lost on the way.
    let behind = copy_of(&client, connection);
    let behind_revision = behind.revision;
    send(&mut client, connection, "again").await;
    let (id, now) = client.copies[&connection];
    assert!(now > behind_revision);

    let mut second = server.connect().await;
    let response = resume(&mut second, connection, behind).await;
    let Response::ThreadResumed { copy: copied } = response else {
        panic!("unexpected response: {response:?}");
    };
    assert_ne!(copied, id, "a copy of its own");
    let resent: Vec<u64> = thread_updates(&second.events, connection)
        .iter()
        .map(|update| update.revision)
        .filter(|revision| *revision <= now)
        .collect();
    assert_eq!(
        resent,
        ((behind_revision + 1)..=now).collect::<Vec<_>>(),
        "the updates it missed, in order"
    );
    second.wait_until(|_| true).await;
    assert_eq!(
        second.thread(connection).entries,
        client.thread(connection).entries
    );

    // Gone for good: its copy is kept, and resumes under its id.
    let kept = copy_of(&client, connection);
    drop(client);
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        let mut third = server.connect().await;
        let copy = Copy {
            id: kept.id,
            revision: kept.revision,
            view: kept.view.clone(),
            bodies: kept.bodies.clone(),
        };
        let response = resume(&mut third, connection, copy).await;
        if response == (Response::ThreadResumed { copy: kept.id }) {
            third.wait_until(|_| true).await;
            assert_eq!(
                third.thread(connection).entries,
                second.thread(connection).entries
            );
            break;
        }
        assert!(Instant::now() < deadline, "the copy wasn't kept");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

/// A copy the server doesn't know, or one it can't bring up to date (a page was answered
/// since), gets a window as subscribing does.
#[tokio::test(flavor = "multi_thread")]
async fn a_copy_the_server_cant_bring_up_to_date_gets_a_window() {
    let Some(server) = TestServer::start() else {
        return;
    };
    let mut client = server.connect().await;
    client.ok(Request::SubscribeSession).await;
    let thread_id = client.create_thread(&server).await;
    let connection = ConnectionId::Thread(thread_id);
    client.subscribe_thread(connection).await;
    send(&mut client, connection, "hello").await;
    let behind = copy_of(&client, connection);
    // An answer the connection lost: it can't be sent again.
    client
        .ok(Request::ToolCallBodies {
            connection,
            entries: vec![0],
        })
        .await;

    let mut second = server.connect().await;
    let unknown = Copy {
        id: behind.id.wrapping_add(1),
        revision: behind.revision,
        view: behind.view.clone(),
        bodies: behind.bodies.clone(),
    };
    let response = resume(&mut second, connection, unknown).await;
    assert!(matches!(response, Response::Thread(_)), "{response:?}");
    let response = resume(&mut second, connection, behind).await;
    let Response::Thread(window) = response else {
        panic!("unexpected response: {response:?}");
    };
    assert_eq!(window.entry_count, client.thread(connection).entries.len());
}

/// A copy of the projects from before gets only the threads that changed since, with every
/// thread's id; one from another run of the server gets them all.
#[tokio::test(flavor = "multi_thread")]
async fn a_session_resumes_with_the_threads_changed_since() {
    let Some(server) = TestServer::start() else {
        return;
    };
    let mut client = server.connect().await;
    client.ok(Request::SubscribeSession).await;
    let first_thread = client.create_thread(&server).await;
    client.wait_until_ready(first_thread).await;
    let Response::Session(before) = client.ok(Request::SubscribeSession).await else {
        panic!("expected a session");
    };
    let second_thread = client.create_thread(&server).await;

    let mut other = server.connect().await;
    let Response::Session(resumed) = other
        .ok(Request::ResubscribeSession {
            registry_hash: None,
            projects: Some(before.projects_revision),
        })
        .await
    else {
        panic!("expected a session");
    };
    let Response::Session(whole) = other.ok(Request::SubscribeSession).await else {
        panic!("expected a session");
    };
    let thread_ids = resumed.projects_thread_ids.clone().expect("what changed");
    assert!(
        resumed
            .projects
            .threads
            .iter()
            .any(|thread| thread.id == second_thread)
    );
    assert!(resumed.projects.threads.len() < whole.projects.threads.len());
    let mut copy = before.projects.clone();
    copy.apply(ProjectsUpdate {
        changed: resumed.projects,
        thread_ids,
        revision: resumed.projects_revision.revision,
    });
    assert_eq!(copy, whole.projects);
    assert_eq!(resumed.projects_revision, whole.projects_revision);

    let other_run = agentz_protocol::ProjectsRevision {
        epoch: before.projects_revision.epoch.wrapping_add(1),
        ..before.projects_revision
    };
    let Response::Session(again) = other
        .ok(Request::ResubscribeSession {
            registry_hash: None,
            projects: Some(other_run),
        })
        .await
    else {
        panic!("expected a session");
    };
    assert_eq!(again.projects_thread_ids, None);
    assert_eq!(again.projects, whole.projects);
}
