//! The terminals in threads' drawers: the list every client gets, and their numbers.

use super::*;

impl TestClient {
    async fn start_terminal(&mut self, thread_id: ThreadId) -> u32 {
        match self.ok(Request::StartTerminal(thread_id)).await {
            Response::TerminalStarted(number) => number,
            response => panic!("unexpected response: {response:?}"),
        }
    }

    /// The thread's terminals as last reported, with what runs in each.
    fn drawer_terminals(&self, thread_id: ThreadId) -> Vec<(u32, Option<String>)> {
        self.projects
            .iter()
            .flat_map(|projects| projects.drawer_terminals.clone())
            .filter(|(id, _, _)| *id == thread_id)
            .map(|(_, number, command)| (number, command))
            .collect()
    }

    async fn wait_for_drawer(&mut self, thread_id: ThreadId, expected: &[(u32, Option<&str>)]) {
        let expected: Vec<(u32, Option<String>)> = expected
            .iter()
            .map(|(number, command)| (*number, command.map(String::from)))
            .collect();
        self.wait_until(move |client| client.drawer_terminals(thread_id) == expected)
            .await;
    }
}

/// Every client hears which terminals a thread has, idle ones too, with what runs in front of
/// each one's shell. A new one gets the number after them, whichever client starts it, and
/// one that ends isn't listed.
#[tokio::test(flavor = "multi_thread")]
async fn a_drawer_holds_several_terminals() {
    let Some(server) = TestServer::start() else {
        return;
    };
    let mut client = server.connect().await;
    client.ok(Request::SubscribeSession).await;
    let thread_id = client.create_thread(&server).await;
    let mut other = server.connect().await;
    other.ok(Request::SubscribeSession).await;
    assert_eq!(client.drawer_terminals(thread_id), []);

    // Terminal 1 is the drawer's own, which starts as a client opens it.
    let first = TerminalKey::Drawer(thread_id);
    client.subscribe_terminal(first.clone()).await;
    let idle = [(1, None)];
    client.wait_for_drawer(thread_id, &idle).await;
    other.wait_for_drawer(thread_id, &idle).await;
    assert_eq!(client.start_terminal(thread_id).await, 2);
    assert_eq!(other.start_terminal(thread_id).await, 3);
    let third = TerminalKey::drawer(thread_id, 3);
    client.subscribe_terminal(third.clone()).await;
    client.type_into(&third, "sleep 30\n").await;
    let running = [(1, None), (2, None), (3, Some("sleep"))];
    client.wait_for_drawer(thread_id, &running).await;
    other.wait_for_drawer(thread_id, &running).await;
    client.type_into(&third, "\x03").await;
    let idle = [(1, None), (2, None), (3, None)];
    client.wait_for_drawer(thread_id, &idle).await;

    // One closed, one whose shell exits: both are gone for everyone, and their numbers aren't
    // given to another while a client may still show them.
    client.ok(Request::CloseTerminal(third)).await;
    client.type_into(&first, "exit\n").await;
    let left = [(2, None)];
    client.wait_for_drawer(thread_id, &left).await;
    other.wait_for_drawer(thread_id, &left).await;
    client
        .wait_until(|client| !client.terminals.contains_key(&first))
        .await;
    assert_eq!(other.start_terminal(thread_id).await, 4);

    // Without any, the next is the first again.
    for number in [2, 4] {
        client
            .ok(Request::CloseTerminal(TerminalKey::drawer(
                thread_id, number,
            )))
            .await;
    }
    client.wait_for_drawer(thread_id, &[]).await;
    assert_eq!(client.start_terminal(thread_id).await, 1);

    client.ok(Request::DeleteThread(thread_id)).await;
    client.wait_for_drawer(thread_id, &[]).await;
}

/// A tool's wait on a drawer whose shell exits ends with it, and starts no other.
#[tokio::test(flavor = "multi_thread")]
async fn waiting_on_a_drawer_ends_with_its_shell() {
    let Some(server) = TestServer::start() else {
        return;
    };
    let mut client = server.connect().await;
    client.ok(Request::SubscribeSession).await;
    let thread_id = client.create_thread(&server).await;
    client
        .tool(
            thread_id,
            "agentz_terminal_send",
            json!({"text": "sleep 0.5; exit", "submit": true}),
        )
        .await;
    let waited = client
        .tool(
            thread_id,
            "agentz_terminal_wait",
            json!({"timeoutMs": 10_000}),
        )
        .await;
    assert_eq!(waited["status"], "exited", "{waited}");
    assert_eq!(waited["timedOut"], false);
    client.wait_for_drawer(thread_id, &[]).await;
}
