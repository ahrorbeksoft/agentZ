//! Agents whose connection died with a change of network: one that's idle starts again before
//! the next message goes to it, in the session it had, unless something would be lost.

use std::net::Ipv4Addr;
use std::sync::Mutex;

use super::*;
use crate::network::addresses::InternetRoute;

const HOME: Ipv4Addr = Ipv4Addr::new(10, 0, 1, 2);
const CAFE: Ipv4Addr = Ipv4Addr::new(192, 168, 7, 5);

fn on_card(address: Ipv4Addr) -> InternetRoute {
    InternetRoute {
        address: Some(address),
        cards: Some(vec![address]),
    }
}

/// A server whose machine is on the network the test says, with the mock agent, which loads its
/// sessions if it `loads`.
async fn on_network(loads: bool) -> Option<(TestServer, TestClient, Arc<Mutex<InternetRoute>>)> {
    let mut command = mock_agent()?;
    let data_dir = tempfile::tempdir().expect("temp dir");
    if loads {
        let history = data_dir.path().join("history.json");
        command.args.push(history.to_string_lossy().into_owned());
    }
    let server =
        TestServer::start_with_agent(data_dir, tempfile::tempdir().expect("temp dir"), command)?;
    let network = Arc::new(Mutex::new(on_card(HOME)));
    let route = network.clone();
    server
        .handle
        .on_server(move |server| {
            server.agent_connections.read_route =
                Box::new(move || route.lock().expect("the route").clone());
        })
        .await;
    let mut client = server.connect().await;
    let Response::Session(session) = client.ok(Request::SubscribeSession).await else {
        panic!("expected a session snapshot");
    };
    client.projects = Some(session.projects);
    Some((server, client, network))
}

async fn agent(server: &TestServer, thread_id: ThreadId) -> Option<u32> {
    server
        .handle
        .on_server(move |server| server.agent_pid(thread_id))
        .await
}

/// The first message on another network goes to the agent started again, which loaded its
/// session, and shows once, where the client's own copy of it is. The next goes to the same
/// one.
#[tokio::test(flavor = "multi_thread")]
async fn an_idle_agent_starts_again_on_another_network() {
    let Some((server, mut client, network)) = on_network(true).await else {
        return;
    };
    let thread_id = client.create_thread(&server).await;
    let connection = ConnectionId::Thread(thread_id);
    client.wait_until_ready(thread_id).await;
    client.prompt_and_wait(thread_id, "hello").await;
    let first = agent(&server, thread_id).await;
    assert!(first.is_some());
    client.prompt_and_wait(thread_id, "again").await;
    assert_eq!(agent(&server, thread_id).await, first, "the same network");

    *network.lock().expect("the route") = on_card(CAFE);
    client
        .ok(Request::Prompt {
            connection,
            prompt: PromptPart::text("moved"),
            message_id: Some(7),
        })
        .await;
    client
        .wait_until(|client| agent_text(client.thread(connection)).ends_with("Echo: moved"))
        .await;
    client
        .wait_until(|client| !client.thread(connection).is_working())
        .await;
    let second = agent(&server, thread_id).await;
    assert!(second.is_some() && second != first);
    let thread = client.thread(connection);
    assert_eq!(thread.session_restore(), Some(SessionRestore::Loaded));
    assert_eq!(client.user_messages(thread_id), ["hello", "again", "moved"]);
    assert_eq!(agent_text(thread).matches("Echo: hello").count(), 1);
    let shown = thread
        .entries()
        .iter()
        .rposition(|entry| matches!(entry, Entry::UserMessage(_)));
    let marks: Vec<_> = thread
        .state
        .message_marks
        .iter()
        .map(|mark| (mark.id, mark.entry, mark.read))
        .collect();
    assert_eq!(marks, [(7, shown, true)]);

    client.prompt_and_wait(thread_id, "next").await;
    assert_eq!(agent(&server, thread_id).await, second);
}

/// An agent that left a command running is kept, with the command, though nothing on ACP v1
/// tells of it; one that can't load its session is kept too. Neither is asked about the same
/// change again: their next connection is a new one.
#[tokio::test(flavor = "multi_thread")]
async fn an_agent_that_would_lose_something_is_kept() {
    // Long enough to outlast this test's slowest step, and short, as nothing ends it when the
    // test's process does first.
    for (loads, first_message) in [(true, "leave-running exec sleep 60"), (false, "hello")] {
        let Some((server, mut client, network)) = on_network(loads).await else {
            return;
        };
        let thread_id = client.create_thread(&server).await;
        client.wait_until_ready(thread_id).await;
        client.prompt_and_wait(thread_id, first_message).await;
        let first = agent(&server, thread_id).await;
        assert!(first.is_some());

        *network.lock().expect("the route") = on_card(CAFE);
        client.prompt_and_wait(thread_id, "moved").await;
        assert_eq!(agent(&server, thread_id).await, first, "{first_message}");
        assert!(
            agent_text(client.thread(ConnectionId::Thread(thread_id))).ends_with("Echo: moved")
        );
    }
}

/// A task's end told to its idle parent on another network waits for the parent's agent to
/// start again, and reaches it once.
#[tokio::test(flavor = "multi_thread")]
async fn a_tasks_result_waits_for_the_agent_to_start_again() {
    let Some((server, mut client, network)) = on_network(true).await else {
        return;
    };
    let project_id = client.add_project(server.project_dir.path()).await;
    let parent = client.create_thread_in(project_id).await;
    client.wait_until_ready(parent).await;
    client.prompt_and_wait(parent, "hello").await;
    let first = agent(&server, parent).await;
    let task = task_id(
        &client
            .tool(parent, "agentz_subthread_start", json!({"task": "slow"}))
            .await,
    );
    *network.lock().expect("the route") = on_card(CAFE);
    let told = task_notice(&mut client, parent, task).await;
    assert!(told.contains("One two three four five"), "{told}");
    client
        .wait_until(|client| {
            let thread = client.thread(ConnectionId::Thread(parent));
            !thread.is_working() && agent_text(thread).matches("Echo:").count() == 2
        })
        .await;
    let second = agent(&server, parent).await;
    assert!(second.is_some() && second != first);
    assert_eq!(client.user_messages(parent).len(), 2);
}
