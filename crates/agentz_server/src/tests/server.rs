//! The server itself: protocol versions, its state file, the machine's editors and icon,
//! keeping the machine awake, and shutting down.

use super::*;

#[tokio::test(flavor = "multi_thread")]
async fn refuses_other_protocol_versions() {
    let Some(server) = TestServer::start() else {
        return;
    };
    let client = server.connect().await;
    assert_eq!(client.welcome.error, None);
    assert_eq!(client.welcome.pid, std::process::id());
    assert!(!client.welcome.machine.id.is_empty());

    let mut client = TestClient::connect_with_version(&server.handle, PROTOCOL_VERSION + 1).await;
    assert!(client.welcome.error.is_some());
    let closed: Option<ServerMessage> = read_message(&mut client.reader).await.expect("read");
    assert_eq!(closed, None);
}

#[tokio::test(flavor = "multi_thread")]
async fn lists_the_editors_installed_and_refuses_one_it_doesnt_know() {
    let Some(server) = TestServer::start() else {
        return;
    };
    let mut client = server.connect().await;
    match client.ok(Request::ListEditors).await {
        Response::Editors(installed) => {
            for id in installed {
                assert!(agentz_protocol::editors::find(&id).is_some(), "{id}");
            }
        }
        response => panic!("unexpected response: {response:?}"),
    }
    let error = client
        .request(Request::OpenInEditor {
            editor: "notepad".into(),
            path: server.project_dir.path().to_path_buf(),
            line: None,
        })
        .await
        .expect_err("an editor agentZ doesn't know");
    assert!(
        error.message.contains("unknown editor"),
        "{}",
        error.message
    );
}

/// A state file it can't read stops the server, which would otherwise start with no threads
/// and remove every thread's transcript and attachments as those of deleted threads.
#[tokio::test(flavor = "multi_thread")]
async fn an_unreadable_state_stops_the_server_and_keeps_the_threads_files() {
    let data_dir = tempfile::tempdir().expect("temp dir");
    let state = data_dir.path().join("state.json");
    std::fs::write(&state, b"{broken").expect("state");
    let transcript = data_dir.path().join("transcripts").join("42.json");
    let attachment = data_dir
        .path()
        .join("attachments")
        .join("42")
        .join("shot.png");
    for path in [&transcript, &attachment] {
        std::fs::create_dir_all(path.parent().expect("a folder")).expect("folder");
        std::fs::write(path, b"the user's").expect("file");
    }
    let config = ServerConfig {
        data_dir: data_dir.path().to_path_buf(),
        version: "0.0.0-test".into(),
        http_client: Arc::new(http_client::BlockedHttpClient),
        shell_environment_ready: futures::future::ready(()).boxed().shared(),
        custom_agents: BTreeMap::new(),
        agent_control: None,
        hands_pages_to_clients: false,
        terminal_shell: Some("/bin/sh".into()),
        agent_cli_home: None,
        title_generation_path: None,
        keep_awake: Vec::new(),
        listener: None,
        handed_over: None,
    };
    let Err(error) = crate::start(tokio::runtime::Handle::current(), config) else {
        panic!("the server started without its threads");
    };
    assert!(format!("{error:#}").contains("state.json"), "{error:#}");
    assert_eq!(std::fs::read(&state).expect("state"), b"{broken");
    assert!(transcript.exists() && attachment.exists());
}

/// The server keeps the machine awake while an agent works (Zed's idle sleep prevention), and
/// lets it sleep once the turn is over, or while it waits for the user.
#[tokio::test(flavor = "multi_thread")]
async fn keeps_the_machine_awake_while_agents_work() {
    let Some(command) = mock_agent() else {
        return;
    };
    let holds = tempfile::tempdir().expect("temp dir");
    let log = holds.path().join("holds");
    let hold = crate::KeepAwakeCommand::new(
        "/bin/sh",
        [
            "-c".to_string(),
            r#"echo start >> "$0"; cat; echo end >> "$0""#.to_string(),
            log.display().to_string(),
        ],
    );
    let Some(server) = TestServer::start_with_config(
        tempfile::tempdir().expect("temp dir"),
        tempfile::tempdir().expect("temp dir"),
        command,
        mock_accounts(),
        None,
        move |config| config.keep_awake = vec![hold],
    ) else {
        return;
    };
    // How many holds were taken, and how many of them let go.
    let holds = || {
        let log = std::fs::read_to_string(&log).unwrap_or_default();
        let count = |line: &str| log.lines().filter(|logged| *logged == line).count();
        (count("start"), count("end"))
    };

    let mut client = server.connect().await;
    let thread_id = client.create_thread(&server).await;
    let connection = ConnectionId::Thread(thread_id);
    client.subscribe_thread(connection).await;
    client
        .ok(Request::Prompt {
            connection,
            prompt: PromptPart::text("slow"),
        })
        .await;
    eventually("it's held", || {
        let (started, ended) = holds();
        started > ended
    })
    .await;
    client
        .wait_until(|client| {
            let thread = client.thread(connection);
            !thread.is_working() && agent_text(thread) == "One two three four five"
        })
        .await;
    eventually("it's let go", || holds() == (1, 1)).await;

    client
        .ok(Request::Prompt {
            connection,
            prompt: PromptPart::text("permission"),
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
    eventually("it's let go while asking", || {
        let (started, ended) = holds();
        started == ended
    })
    .await;
    // A hold taken before the question would have shown by now.
    tokio::time::sleep(Duration::from_millis(300)).await;
    let (started, ended) = holds();
    assert_eq!(
        started, ended,
        "nothing holds the machine awake while the agent asks"
    );
}

/// Waits until `done`, checking every 20 milliseconds.
async fn eventually(what: &str, done: impl Fn() -> bool) {
    tokio::time::timeout(TIMEOUT, async {
        while !done() {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .unwrap_or_else(|_| panic!("timed out waiting until {what}"));
}

#[tokio::test(flavor = "multi_thread")]
async fn shuts_down_on_request() {
    let Some(server) = TestServer::start() else {
        return;
    };
    let mut client = server.connect().await;
    let unknown = client
        .request(Request::Unknown(serde_json::json!({"FromTheFuture": 1})))
        .await;
    assert!(unknown.is_err());
    client.ok(Request::Ping).await;
    client.ok(Request::Shutdown).await;
    tokio::time::timeout(TIMEOUT, server.handle.stopped())
        .await
        .expect("the server stops");
}

#[tokio::test(flavor = "multi_thread")]
async fn the_machine_icon_is_chosen_and_kept() {
    let Some(server) = TestServer::start() else {
        return;
    };
    let mut client = server.connect().await;
    assert!(
        client
            .welcome
            .capabilities
            .iter()
            .any(|capability| capability == agentz_protocol::CAPABILITY_MACHINE_ICON)
    );
    let Response::Session(session) = client.ok(Request::SubscribeSession).await else {
        panic!("expected the session");
    };
    assert_eq!(session.machine_icon.chosen, None);

    client
        .ok(Request::SetMachineIcon(Some(MachineKind::MacStudio)))
        .await;
    client
        .wait_until(|client| {
            client.events.iter().any(|event| {
                matches!(event, Event::MachineIcon(icon) if icon.kind() == MachineKind::MacStudio)
            })
        })
        .await;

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
        panic!("expected the session");
    };
    assert_eq!(session.machine_icon.chosen, Some(MachineKind::MacStudio));
}
