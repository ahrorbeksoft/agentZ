//! Opening a thread sends a window of its newest entries with long tool calls' bodies left
//! out (`Request::SubscribeThread`), older entries and bodies come as asked
//! (`Request::ThreadEntries`, `Request::ToolCallBodies`), and a thread whose agent wasn't
//! running answers once, with its conversation.

use agentz_protocol::thread::{ThreadWindow, hold_calls, hold_window, preview_entry};

use super::*;

/// The bytes of a frame answering a request with `response`.
fn frame_bytes(response: &Response) -> usize {
    serde_json::to_vec(&ServerMessage::Response {
        id: 1,
        result: Ok(response.clone()),
    })
    .map(|json| json.len())
    .unwrap_or_default()
}

/// The bytes of the frame subscribing answered with before windows: the whole view.
fn whole_view_bytes(view: &ThreadView) -> usize {
    serde_json::to_vec(&json!({"Response": {"id": 1, "result": {"Ok": {"Thread": view}}}}))
        .map(|json| json.len())
        .unwrap_or_default()
}

async fn window(client: &mut TestClient, connection: ConnectionId) -> ThreadWindow {
    match client.ok(Request::SubscribeThread(connection)).await {
        Response::Thread(window) => window,
        response => panic!("unexpected response: {response:?}"),
    }
}

/// A thread of a few hundred long commands opens on its newest entries, with each command's
/// body left out but its row's; older pages and whole bodies come as asked.
#[tokio::test(flavor = "multi_thread")]
async fn a_long_thread_opens_on_a_window() {
    let Some(server) = TestServer::start() else {
        return;
    };
    let mut client = server.connect().await;
    client.ok(Request::SubscribeSession).await;
    let thread_id = client.create_thread(&server).await;
    let connection = ConnectionId::Thread(thread_id);
    client.subscribe_thread(connection).await;
    for _ in 0..4 {
        client
            .ok(Request::Prompt {
                connection,
                prompt: PromptPart::text("big-tool-calls 60 20000"),
                message_id: None,
            })
            .await;
        client
            .wait_until(|client| !client.thread(connection).is_working())
            .await;
    }
    let whole = client.thread(connection).clone();
    assert_eq!(whole.entries.len(), 4 * 61);

    let mut other = server.connect().await;
    let response = other.ok(Request::SubscribeThread(connection)).await;
    let Response::Thread(window) = &response else {
        panic!("unexpected response: {response:?}");
    };
    let (before, after) = (whole_view_bytes(&whole), frame_bytes(&response));
    eprintln!(
        "{} entries of 20 KB commands: whole {before} bytes, window {after} bytes ({} entries)",
        whole.entries.len(),
        window.entry_count - window.page.start
    );
    assert!(after * 20 < before, "{after} of {before}");
    assert_eq!(window.entry_count, whole.entries.len());
    let start = window.page.start;
    // A turn of 61 entries is longer than the window, so it starts inside one.
    assert!(start > 0);
    assert_eq!(window.outline, (0..start).step_by(61).collect::<Vec<_>>());
    let Response::ThreadOutline(outlines) = other
        .ok(Request::ThreadOutline {
            connection,
            before: start,
        })
        .await
    else {
        panic!("the turns' outlines");
    };
    assert_eq!(outlines.len(), window.outline.len());
    assert_eq!(outlines[0].message, "big-tool-calls 60 20000");
    // A command's row reads as it did: its title, its command, how it ended.
    let elided = window.page.elided.first().expect("bodies left out");
    assert!(!elided.complete);
    assert!(elided.bytes > 20_000);
    let (Entry::ToolCall(preview), Entry::ToolCall(full)) = (
        &window.page.entries[elided.entry - start],
        &whole.entries[elided.entry],
    ) else {
        panic!("a tool call");
    };
    assert_eq!(preview.title, full.title);
    assert_eq!(preview.raw_input, full.raw_input);
    assert!(preview.text[0].len() < 1024);
    assert!(
        preview.text[0]
            .trim_end_matches('`')
            .trim_end()
            .ends_with("Exit code 0")
    );

    // Scrolling up.
    let Response::ThreadEntries(page) = other
        .ok(Request::ThreadEntries {
            connection,
            before: start,
            from: None,
        })
        .await
    else {
        panic!("a page");
    };
    assert_eq!(page.start + page.entries.len(), start);
    assert!(page.start < start);
    // Opening a call.
    let Response::ToolCallBodies { calls: bodies, .. } = other
        .ok(Request::ToolCallBodies {
            connection,
            entries: vec![elided.entry, 0],
        })
        .await
    else {
        panic!("bodies");
    };
    assert_eq!(bodies, vec![(elided.entry, full.clone())]);
}

/// A thread whose agent stopped answers its subscription once its transcript is in, with
/// the conversation, rather than empty and then whole.
#[tokio::test(flavor = "multi_thread")]
async fn an_idle_thread_answers_once_with_its_conversation() {
    let Some(mut command) = mock_agent() else {
        return;
    };
    let dir = tempfile::tempdir().expect("temp dir");
    let closed = dir.path().join("closed");
    command.env.insert(
        "MOCK_CLOSED_FILE".into(),
        closed.to_string_lossy().into_owned(),
    );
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
    for prompt in ["hello", "again"] {
        client
            .ok(Request::Prompt {
                connection,
                prompt: PromptPart::text(prompt),
                message_id: None,
            })
            .await;
        client
            .wait_until(|client| !client.thread(connection).is_working())
            .await;
    }
    let entries = client.thread(connection).entries.clone();
    assert!(entries.len() >= 4, "{entries:?}");
    // Archived and closed, its agent stops a moment later.
    client.ok(Request::ArchiveThread(thread_id)).await;
    client.ok(Request::UnsubscribeThread(connection)).await;
    let deadline = Instant::now() + Duration::from_secs(10);
    while std::fs::read_to_string(&closed)
        .unwrap_or_default()
        .is_empty()
        && Instant::now() < deadline
    {
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert!(
        !std::fs::read_to_string(&closed)
            .unwrap_or_default()
            .is_empty(),
        "the agent stopped"
    );

    let mut other = server.connect().await;
    let window = window(&mut other, connection).await;
    assert_eq!(window.entry_count, entries.len());
    assert_eq!(window.page.start, 0);
    // Whole, but for what each call sent its agent.
    let previews = entries
        .iter()
        .enumerate()
        .map(|(index, entry)| preview_entry(index, entry).0)
        .collect::<Vec<_>>();
    assert_eq!(window.page.entries, previews);
    other.threads.insert(connection, window.into_view());
    other
        .wait_until(|client| client.thread(connection).status() == &ConnectionStatus::Ready)
        .await;
    // Nothing of the conversation came again.
    for event in &other.events {
        if let Event::Thread {
            connection: updated,
            update,
        } = event
            && *updated == connection
        {
            assert!(update.entries.is_empty(), "sent again: {update:?}");
            assert_eq!(update.entry_count, entries.len());
        }
    }
    assert_eq!(other.thread(connection).entries, previews);
}

fn command_output(view: &ThreadView) -> (usize, String) {
    view.entries()
        .iter()
        .enumerate()
        .find_map(|(index, entry)| match entry {
            Entry::ToolCall(tool_call) => Some((index, tool_call.text.concat())),
            _ => None,
        })
        .unwrap_or_default()
}

/// A long command streams into a call a client opened the thread on cut short: it's sent its
/// row's sliding end, not the output; opened midway, the call comes whole, and what streams
/// after goes onto it, so it ends as the thread has it. The command waits at its gates, so
/// it's still running when the thread and the call are opened however slow the test is.
#[tokio::test(flavor = "multi_thread")]
async fn a_long_command_streams_into_a_call_held_cut_short() {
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
            prompt: PromptPart::text("command-stream 1500 gated"),
            message_id: None,
        })
        .await;
    client
        .wait_until(|client| command_output(client.thread(connection)).1.len() > 16 * 1024)
        .await;

    let mut other = server.connect().await;
    other.whole_bodies = false;
    let window = window(&mut other, connection).await;
    let (index, _) = command_output(&window.clone().into_view());
    assert!(
        window.page.elided.iter().any(|body| body.entry == index),
        "the running command is cut short"
    );
    let (held, bodies) = hold_window(&window);
    other.threads.insert(connection, held);
    other.held_bodies.insert(connection, bodies);
    other.events.clear();
    let shown = |other: &TestClient| command_output(other.thread(connection)).1;
    let opened_on = shown(&other);
    let gate = |name: &str| {
        std::fs::write(server.project_dir.path().join(name), "").expect("the gate opens");
    };
    // Streams until the command's second gate, half its output.
    gate("stream-gate-1");
    other
        .wait_until(|other| shown(other).contains("test case_749_9 ... ok"))
        .await;
    assert_ne!(shown(&other), opened_on);
    let preview_bytes = frame_count_bytes(&other.events, connection);
    let preview_events = other.events.len();
    assert!(
        shown(&other).len() < 2 * 1024,
        "still cut short: {} bytes",
        shown(&other).len()
    );

    // Opened midway.
    let Response::ToolCallBodies { calls, .. } = other
        .ok(Request::ToolCallBodies {
            connection,
            entries: vec![index],
        })
        .await
    else {
        panic!("bodies");
    };
    let held = other.threads.get_mut(&connection).expect("subscribed");
    hold_calls(
        held,
        other.held_bodies.entry(connection).or_default(),
        &calls,
    );
    assert!(shown(&other).len() > 16 * 1024, "whole once opened");
    gate("stream-gate-2");
    other
        .wait_until(|other| !other.thread(connection).is_working())
        .await;
    client
        .wait_until(|client| !client.thread(connection).is_working())
        .await;
    assert!(shown(&other).contains("test case_1499_9 ... ok"));
    assert_eq!(other.thread(connection), client.thread(connection));
    eprintln!("{preview_events} events, {preview_bytes} bytes while cut short");
    assert!(
        preview_bytes < preview_events * 1024,
        "{preview_bytes} bytes in {preview_events} events"
    );
}

/// The bytes of the thread's events, as they'd go over the wire.
fn frame_count_bytes(events: &[Event], connection: ConnectionId) -> usize {
    events
        .iter()
        .filter(|event| matches!(event, Event::Thread { connection: updated, .. } if *updated == connection))
        .map(|event| {
            serde_json::to_vec(&ServerMessage::Event(event.clone()))
                .map(|json| json.len())
                .unwrap_or_default()
        })
        .sum()
}
