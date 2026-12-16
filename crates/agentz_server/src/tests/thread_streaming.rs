//! A turn that streams fast (a long command's output, then a long reply) reaches a client in
//! few frames, held back at most a frame's interval, and what has to go at once (a permission
//! request, the turn's end) never comes before the text streamed ahead of it.

use super::*;

/// The frames and bytes the thread's events took, as they'd go over the wire.
fn thread_traffic(events: &[Event], connection: ConnectionId) -> (usize, usize) {
    events
        .iter()
        .filter(|event| matches!(event, Event::Thread { connection: updated, .. } if *updated == connection))
        .map(|event| {
            let message = ServerMessage::Event(event.clone());
            4 + serde_json::to_vec(&message).expect("encodes").len()
        })
        .fold((0, 0), |(frames, bytes), size| (frames + 1, bytes + size))
}

fn tool_output(view: &ThreadView) -> String {
    view.entries()
        .iter()
        .find_map(|entry| match entry {
            Entry::ToolCall(tool_call) => Some(tool_call.text.concat()),
            _ => None,
        })
        .unwrap_or_default()
}

#[tokio::test(flavor = "multi_thread")]
async fn a_streamed_turn_goes_in_few_frames() {
    let Some(server) = TestServer::start() else {
        return;
    };
    let mut client = server.connect().await;
    client.ok(Request::SubscribeSession).await;
    let thread_id = client.create_thread(&server).await;
    let connection = ConnectionId::Thread(thread_id);
    client.subscribe_thread(connection).await;
    client.events.clear();
    let started = Instant::now();
    client
        .ok(Request::Prompt {
            connection,
            prompt: PromptPart::text("command-stream 200"),
            message_id: None,
        })
        .await;
    client
        .wait_until(|client| !client.thread(connection).is_working())
        .await;
    // The turn's end goes at once, with all the text before it.
    let text = agent_text(client.thread(connection));
    assert!(text.ends_with("Line 199 of the reply, which goes on a while.\n"));
    assert!(tool_output(client.thread(connection)).contains("test case_199_9 ... ok"));
    let (frames, bytes) = thread_traffic(&client.events, connection);
    eprintln!(
        "a streamed turn of 400 chunks in {:?}: {frames} thread frames, {bytes} bytes",
        started.elapsed()
    );
    assert!(frames < 150, "{frames} frames for 400 chunks");

    // The copy kept by updates is the thread.
    let copy = client.thread(connection).clone();
    client.ok(Request::UnsubscribeThread(connection)).await;
    client.subscribe_thread(connection).await;
    assert_eq!(client.thread(connection), &copy);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_permission_request_comes_after_the_text_before_it() {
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
            prompt: PromptPart::text("command-stream 60 permission"),
            message_id: None,
        })
        .await;
    client
        .wait_until(|client| {
            !client
                .thread(connection)
                .state
                .permission_requests
                .is_empty()
        })
        .await;
    assert!(
        agent_text(client.thread(connection))
            .ends_with("Line 59 of the reply, which goes on a while.\n"),
        "the request came before the text streamed ahead of it"
    );
}
