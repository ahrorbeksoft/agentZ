//! Workspace mode's shells, which a server from before kept in `spaces.json`, as terminal
//! threads (`server/workspace_shells.rs`). Those it hands over running are in
//! `tests/handoff.rs`, against the real binary.

use super::agent_resume::FakeAgents;
use super::*;

/// Stops the server, so another starts in its folders.
async fn stop(server: TestServer, client: TestClient) -> (tempfile::TempDir, tempfile::TempDir) {
    let mut client = client;
    client.ok(Request::Shutdown).await;
    tokio::time::timeout(TIMEOUT, server.handle.stopped())
        .await
        .expect("the server stops");
    (server.data_dir, server.project_dir)
}

fn terminal_threads(session: &agentz_protocol::SessionSnapshot) -> Vec<&projects::Thread> {
    session
        .projects
        .threads
        .iter()
        .filter(|thread| thread.terminal.is_some())
        .collect()
}

/// The first start without Workspace mode: each shell that belonged to no thread is a terminal
/// thread in its folder, under the user's name for it, an agent CLI that ran in one resumes,
/// threads keep the terminals they had in panes, and `spaces.json` goes. A server killed on the
/// way makes no more of them as it starts again.
#[tokio::test(flavor = "multi_thread")]
async fn a_workspaces_shells_start_again_as_terminal_threads() {
    let agents = FakeAgents::new();
    let Some(server) = agents.start_server(
        tempfile::tempdir().expect("temp dir"),
        tempfile::tempdir().expect("temp dir"),
    ) else {
        return;
    };
    let project_folder = dunce::canonicalize(server.project_dir.path()).expect("canonical path");
    let elsewhere = tempfile::tempdir().expect("temp dir");
    let elsewhere = dunce::canonicalize(elsewhere.path()).expect("canonical path");
    let mut client = server.connect().await;
    let project_id = client.add_project(&project_folder).await;
    let thread_id = client.create_thread_in(project_id).await;
    let (data_dir, project_dir) = stop(server, client).await;

    let inner = project_folder.join("api");
    std::fs::create_dir(&inner).expect("folder");
    let terminal = |folder: &Path, command: Option<&str>| json!({"Terminal": {"folder": folder, "command": command}});
    let spaces = json!({"next_id": 30, "spaces": [
        {"id": 1, "name": "Work", "folder": project_folder, "project_id": project_id, "tabs": [
            {"id": 2, "name": "Servers", "root": {"Split": {
                "direction": "Horizontal", "ratio": 0.5, "first": {"Pane": 3}, "second": {"Pane": 4},
            }}, "panes": [
                {"id": 3, "content": terminal(&project_folder, Some("echo serving-$PWD; sleep 30"))},
                {"id": 4, "content": {"Thread": thread_id}},
                // A tab in pane 3's place, with a name of its own.
                {"id": 5, "content": terminal(&inner, None), "shares": 3, "name": "API"},
            ]},
            {"id": 6, "name": null, "root": {"Pane": 7}, "panes": [
                {"id": 7, "content": {"DrawerTerminal": {"thread": thread_id, "number": 2}}},
            ]},
            {"id": 8, "root": {"Pane": 9}, "panes": [
                {"id": 9, "content": {"DrawerTerminal": {
                    "machine": "another", "thread": thread_id, "number": 3,
                }}},
            ]},
            {"id": 10, "root": {"Pane": 11}, "panes": [{"id": 11, "content": "Empty"}]},
        ]},
        {"id": 12, "name": null, "folder": elsewhere, "tabs": [
            {"id": 13, "root": {"Pane": 14}, "panes": [{"id": 14, "content": terminal(&elsewhere, None)}]},
            // Its folder is gone, so it starts in its workspace's.
            {"id": 15, "root": {"Pane": 16}, "panes": [
                {"id": 16, "content": terminal(Path::new("/no/such/folder"), None)},
            ]},
            {"id": 17, "root": {"Pane": 18}, "panes": [
                {"id": 18, "content": {"RemoteThread": {"machine": "another", "thread": 4}}},
            ]},
        ]},
    ]});
    let spaces_file = data_dir.path().join("spaces.json");
    std::fs::write(&spaces_file, spaces.to_string()).expect("spaces.json");
    // Claude ran in the unnamed shell, in a folder it was told to go to.
    let agents_file = data_dir.path().join("terminal-agents.json");
    let pane_agents = json!({"terminals": [{"terminal": {"Pane": 14}, "session": {
        "agent": "claude", "folder": inner, "session_id": "claude-session-7",
    }}]});
    std::fs::write(&agents_file, pane_agents.to_string()).expect("terminal-agents.json");

    let server = agents
        .start_server(data_dir, project_dir)
        .expect("the server starts");
    let mut client = server.connect().await;
    let Response::Session(session) = client.ok(Request::SubscribeSession).await else {
        panic!("expected a session snapshot");
    };
    let shells = terminal_threads(&session);
    let kept: Vec<_> = shells
        .iter()
        .map(|thread| {
            (
                thread.has_custom_title.then_some(thread.title.as_str()),
                thread.project_id,
                thread.workspace.as_deref(),
            )
        })
        .collect();
    let outside = ProjectId::WORKSPACES;
    assert_eq!(
        kept,
        [
            (Some("Servers"), project_id, None),
            (Some("API"), project_id, Some(inner.as_path())),
            (None, outside, Some(elsewhere.as_path())),
            (None, outside, Some(elsewhere.as_path())),
        ]
    );
    let keys: Vec<TerminalKey> = shells
        .iter()
        .map(|thread| TerminalKey::Thread(thread.id))
        .collect();
    let [servers, api, claude, _] = keys.as_slice() else {
        panic!("four shells");
    };
    client.subscribe_terminal(servers.clone()).await;
    client
        .wait_for_screen(servers, &format!("serving-{}", project_folder.display()))
        .await;
    client.subscribe_terminal(api.clone()).await;
    client.type_into(api, "echo in-$PWD\n").await;
    client
        .wait_for_screen(api, &format!("in-{}", inner.display()))
        .await;
    client.subscribe_terminal(claude.clone()).await;
    client
        .wait_for_screen(claude, "claude args: --resume claude-session-7")
        .await;
    // The thread's terminal that was in a pane runs, listed with the thread.
    client
        .wait_until(move |client| {
            client
                .projects
                .as_ref()
                .is_some_and(|projects| projects.drawer_terminals == [(thread_id, 2, None)])
        })
        .await;

    // Everything's on disk before the file goes.
    tokio::time::timeout(TIMEOUT, async {
        while spaces_file.exists() {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("spaces.json goes");
    let saved = |name: &str| {
        std::fs::read_to_string(server.data_dir.path().join(name)).expect("a state file")
    };
    assert!(saved("state.json").contains("\"API\""));
    let sessions: Value = serde_json::from_str(&saved("terminal-agents.json")).expect("JSON");
    assert_eq!(sessions["terminals"][0]["terminal"], json!(claude));

    // The user closes one, and the server is killed with the threads saved but not yet what
    // follows: the agents' sessions, and the file's removal.
    let TerminalKey::Thread(closed) = api else {
        panic!("a terminal thread");
    };
    client.ok(Request::DeleteThread(*closed)).await;
    let left: Vec<_> = keys.iter().filter(|key| *key != api).cloned().collect();
    let (data_dir, project_dir) = stop(server, client).await;
    std::fs::write(&spaces_file, spaces.to_string()).expect("spaces.json");
    std::fs::write(&agents_file, pane_agents.to_string()).expect("terminal-agents.json");
    let server = agents
        .start_server(data_dir, project_dir)
        .expect("the server starts");
    let mut client = server.connect().await;
    let Response::Session(session) = client.ok(Request::SubscribeSession).await else {
        panic!("expected a session snapshot");
    };
    let shells: Vec<TerminalKey> = terminal_threads(&session)
        .iter()
        .map(|thread| TerminalKey::Thread(thread.id))
        .collect();
    assert_eq!(shells, left);
    client.subscribe_terminal(claude.clone()).await;
    client
        .wait_for_screen(claude, "claude args: --resume claude-session-7")
        .await;
}

/// One that can't be read is left for the user, and the agents of its shells with it.
#[tokio::test(flavor = "multi_thread")]
async fn a_spaces_file_that_cant_be_read_stays() {
    let data_dir = tempfile::tempdir().expect("temp dir");
    let spaces_file = data_dir.path().join("spaces.json");
    std::fs::write(&spaces_file, "{\"spaces\": [").expect("spaces.json");
    let sessions = json!({"terminals": [{"terminal": {"Pane": 14}, "session": {
        "agent": "claude", "folder": "/work", "session_id": "claude-session-7",
    }}]});
    let sessions_file = data_dir.path().join("terminal-agents.json");
    std::fs::write(&sessions_file, sessions.to_string()).expect("terminal-agents.json");
    let agents = FakeAgents::new();
    let Some(server) = agents.start_server(data_dir, tempfile::tempdir().expect("temp dir")) else {
        return;
    };
    let mut client = server.connect().await;
    let Response::Session(session) = client.ok(Request::SubscribeSession).await else {
        panic!("expected a session snapshot");
    };
    assert!(terminal_threads(&session).is_empty());

    // Another agent's session is saved beside it.
    let project_id = client.add_project(server.project_dir.path()).await;
    let Response::ThreadCreated(thread_id) = client
        .ok(Request::CreateTerminalThread {
            project_id,
            command: TerminalCommand { command: None },
            workspace: Default::default(),
        })
        .await
    else {
        panic!("expected a thread");
    };
    let key = TerminalKey::Thread(thread_id);
    client.subscribe_terminal(key.clone()).await;
    client.type_into(&key, "codex resume codex-9\n").await;
    client
        .wait_for_screen(&key, "codex args: resume codex-9")
        .await;
    super::agent_resume::wait_for_saved_sessions(
        server.data_dir.path(),
        &["codex-9", "claude-session-7"],
    )
    .await;
    let (data_dir, _project_dir) = stop(server, client).await;
    let spaces_file = data_dir.path().join("spaces.json");
    assert_eq!(
        std::fs::read_to_string(spaces_file).expect("still there"),
        "{\"spaces\": ["
    );
}
