//! The terminals in threads' drawers: the list every client gets, their numbers, and the
//! panes that show them.

use agentz_protocol::spaces::PaneDrawerTerminal;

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

fn drawer_pane(thread: ThreadId, number: u32) -> PaneContent {
    PaneContent::DrawerTerminal(PaneDrawerTerminal {
        machine: None,
        thread,
        number,
    })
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

/// A pane shows a thread's drawer terminal: closing it leaves the shell, a shell that ends
/// closes it, and after a restart the shell in it starts again in the thread's folder, the
/// drawer's others not.
#[tokio::test(flavor = "multi_thread")]
async fn a_pane_shows_a_drawer_terminal() {
    let Some(server) = TestServer::start() else {
        return;
    };
    let folder = dunce::canonicalize(server.project_dir.path()).expect("canonical path");
    let mut client = server.connect().await;
    client.ok(Request::SubscribeSession).await;
    let project_id = client.add_project(&folder).await;
    let thread_id = client.create_thread_in(project_id).await;
    for number in 1..=3 {
        assert_eq!(client.start_terminal(thread_id).await, number);
    }
    let space = client
        .space_pane(SpaceRequest::CreateSpace {
            folder: folder.clone(),
            project_id: None,
            content: PaneContent::Thread(thread_id),
        })
        .await
        .space;
    let mut open = async |client: &mut TestClient, number: u32| {
        client
            .space_pane(SpaceRequest::OpenPane {
                content: drawer_pane(thread_id, number),
                at: PanePlace::Tab { space, index: None },
            })
            .await
            .pane
    };
    let has_pane = |client: &TestClient, pane| client.space_snapshot().pane(pane).is_some();

    let first = open(&mut client, 1).await;
    let second = open(&mut client, 2).await;
    client
        .wait_until(|client| has_pane(client, first) && has_pane(client, second))
        .await;
    client
        .ok(Request::Spaces(SpaceRequest::ClosePane(first)))
        .await;
    client.wait_until(|client| !has_pane(client, first)).await;
    let all = [(1, None), (2, None), (3, None)];
    client.wait_for_drawer(thread_id, &all).await;

    let key = TerminalKey::drawer(thread_id, 2);
    client.subscribe_terminal(key.clone()).await;
    client.type_into(&key, "exit\n").await;
    client.wait_until(|client| !has_pane(client, second)).await;
    client
        .wait_for_drawer(thread_id, &[(1, None), (3, None)])
        .await;

    let third = open(&mut client, 3).await;
    let missing = client
        .request(Request::Spaces(SpaceRequest::OpenPane {
            content: drawer_pane(ThreadId(9999), 1),
            at: PanePlace::Tab { space, index: None },
        }))
        .await;
    assert!(missing.is_err(), "{missing:?}");

    client.ok(Request::Shutdown).await;
    tokio::time::timeout(TIMEOUT, server.handle.stopped())
        .await
        .expect("the server stops");
    drop(client);
    let Some(server) = TestServer::start_with(server.data_dir, server.project_dir) else {
        return;
    };
    let mut client = server.connect().await;
    let Response::Session(session) = client.ok(Request::SubscribeSession).await else {
        panic!("expected a session snapshot");
    };
    assert_eq!(
        session.projects.drawer_terminals,
        [(thread_id, 3, None)],
        "only the one in a pane"
    );
    let key = TerminalKey::drawer(thread_id, 3);
    client.subscribe_terminal(key.clone()).await;
    client.type_into(&key, "echo back-in-$PWD\n").await;
    client
        .wait_for_screen(&key, &format!("back-in-{}", folder.display()))
        .await;
    assert_eq!(client.start_terminal(thread_id).await, 4);

    client.ok(Request::DeleteThread(thread_id)).await;
    client.wait_until(|client| !has_pane(client, third)).await;
}
