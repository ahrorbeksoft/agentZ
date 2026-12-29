//! Going back to an agent after another one compacted (`design/upstream-features/`, topic
//! 13 B): the session from before the compaction is retired, and a new one starts from the
//! thread as it stands after it.

use super::*;

#[tokio::test(flavor = "multi_thread")]
async fn a_compaction_retires_the_sessions_from_before_it() {
    let Some(server) = TestServer::start() else {
        return;
    };
    let mut client = server.connect().await;
    client.ok(Request::SubscribeSession).await;
    let thread_id = client.create_thread(&server).await;
    let connection = ConnectionId::Thread(thread_id);
    client.subscribe_thread(connection).await;
    let record = |client: &TestClient| {
        client
            .projects
            .as_ref()
            .and_then(|projects| {
                projects
                    .threads
                    .iter()
                    .find(|thread| thread.id == thread_id)
            })
            .cloned()
            .expect("the thread")
    };
    let prompt = async |client: &mut TestClient, text: &str| {
        client
            .ok(Request::Prompt {
                connection,
                prompt: PromptPart::text(text),
                message_id: None,
            })
            .await;
        // `/compact` answers with its compaction alone.
        let answered = |client: &TestClient| {
            let thread = client.thread(connection);
            if text == "/compact" {
                thread.entries().iter().any(|entry| {
                    matches!(entry, Entry::Compaction(compaction)
                        if compaction.status == acp::CompactionStatus::Completed)
                })
            } else {
                agent_text(thread).ends_with(&format!("Echo: {text}"))
                    || agent_text(thread)
                        .ends_with(&format!("Echo: {text} [with agentz://handoff]"))
            }
        };
        client
            .wait_until(|client| {
                answered(client)
                    && !client.thread(connection).is_working()
                    && client.thread(connection).pending_handoffs().is_empty()
            })
            .await;
    };
    prompt(&mut client, "build the page").await;
    client
        .wait_until(|client| record(client).session_id.is_some())
        .await;
    let first_session = record(&client).session_id.expect("a session");

    // Another account goes on, and compacts the conversation.
    let Response::AccountAdded(work) = client.ok(Request::AddAccount(AgentId::new("mock"))).await
    else {
        panic!("expected an account");
    };
    let switch = async |client: &mut TestClient, account: AccountId| {
        client
            .ok(Request::SwitchAgent {
                thread_id,
                agent_id: AgentId::new("mock"),
                account: AccountChoice::Account(account),
                config_options: Vec::new(),
            })
            .await;
        client
            .wait_until(|client| record(client).account == Some(account))
            .await;
    };
    // How full its context was says nothing of the new account's session.
    client
        .ok(Request::Prompt {
            connection,
            prompt: PromptPart::text("background-task 0"),
            message_id: None,
        })
        .await;
    client
        .wait_until(|client| {
            let thread = client.thread(connection);
            !thread.is_working() && thread.state.usage.is_some()
        })
        .await;
    switch(&mut client, work).await;
    client
        .wait_until(|client| {
            let thread = client.thread(connection);
            thread.status() == &ConnectionStatus::Ready
                && !thread.entries().is_empty()
                && thread.state.usage.is_none()
        })
        .await;
    prompt(&mut client, "next").await;
    prompt(&mut client, "/compact").await;
    prompt(&mut client, "after").await;

    // Back on the first account, its old session is retired: a new one starts, told the
    // summary and what came after it.
    switch(&mut client, AccountId(1)).await;
    let thread = record(&client);
    assert_eq!(thread.session_id, None);
    let retired = thread
        .other_sessions
        .iter()
        .find(|session| session.session_id == first_session)
        .expect("the old session is kept");
    assert!(retired.retired);
    assert!(
        thread
            .other_sessions
            .iter()
            .any(|session| session.account == Some(work) && !session.retired),
        "the session that compacted isn't retired"
    );
    client
        .wait_until(|client| !client.thread(connection).pending_handoffs().is_empty())
        .await;
    let handoff = client
        .thread(connection)
        .pending_handoffs()
        .first()
        .cloned()
        .expect("the thread as it stands after the compaction");
    assert!(
        handoff.text.contains("compacted the conversation"),
        "{}",
        handoff.text
    );
    assert!(handoff.text.contains("The user wants a checkout page."));
    assert!(handoff.text.contains("\nafter\n"));
    // The thread's title is its first message, so only the message itself is left out.
    assert!(
        !handoff.text.contains("position=\"0\">\nbuild the page"),
        "{}",
        handoff.text
    );

    // The account that compacted goes back to its own session, told what came since.
    switch(&mut client, work).await;
    assert!(record(&client).session_id.is_some());
}
