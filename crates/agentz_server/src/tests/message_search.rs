//! Go To's search of what threads said: the messages of the threads asked about, from their
//! kept transcripts, the most recently written first.

use agentz_protocol::message_search::{MessageMatch, MessageSearch};

use super::*;

async fn search(client: &mut TestClient, query: &str, threads: Vec<ThreadId>) -> Vec<MessageMatch> {
    let Response::MessageMatches(found) = client
        .ok(Request::SearchMessages(MessageSearch {
            query: query.into(),
            threads,
            limit: 10,
        }))
        .await
    else {
        panic!("expected message matches");
    };
    found
}

/// [`search`], once `count` are found: each thread's transcript is saved a moment after its
/// conversation changes, by itself.
async fn search_until(
    client: &mut TestClient,
    query: &str,
    threads: Vec<ThreadId>,
    count: usize,
) -> Vec<MessageMatch> {
    let deadline = Instant::now() + TIMEOUT;
    loop {
        let found = search(client, query, threads.clone()).await;
        if found.len() == count || Instant::now() > deadline {
            return found;
        }
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
}

/// A thread's messages are found by what they say, the user's and the agent's, once its
/// transcript is saved; another thread's aren't unless it's asked about.
#[tokio::test(flavor = "multi_thread")]
async fn messages_are_found_in_the_threads_searched() {
    let Some(server) = TestServer::start() else {
        return;
    };
    let mut client = server.connect().await;
    client.ok(Request::SubscribeSession).await;
    let thread_id = client.create_thread(&server).await;
    client.wait_until_ready(thread_id).await;
    client
        .prompt_and_wait(thread_id, "Wire the Pay Button")
        .await;
    let other = client.create_thread(&server).await;
    client.wait_until_ready(other).await;
    client.prompt_and_wait(other, "Nothing to see").await;

    let found = search_until(&mut client, "pay button", vec![thread_id, other], 2).await;
    let rows: Vec<_> = found
        .iter()
        .map(|found| (found.thread_id, found.from_user, found.snippet.as_str()))
        .collect();
    // The agent's reply was written after the message it answers.
    assert_eq!(
        rows,
        [
            (thread_id, false, "Echo: Wire the Pay Button"),
            (thread_id, true, "Wire the Pay Button"),
        ]
    );
    let entries = client.thread(ConnectionId::Thread(thread_id)).entries();
    assert!(matches!(
        &entries[found[1].entry],
        Entry::UserMessage(text) if text == "Wire the Pay Button"
    ));
    assert!(found.iter().all(|found| found.written_at.is_some()));

    // Only the threads asked about are searched, and an empty query finds nothing.
    assert!(
        search(&mut client, "pay button", vec![other])
            .await
            .is_empty()
    );
    assert!(search(&mut client, "  ", vec![thread_id]).await.is_empty());
    let found = search_until(&mut client, "SEE", vec![thread_id, other], 2).await;
    assert_eq!(found.len(), 2);
    assert!(found.iter().all(|found| found.thread_id == other));
}
