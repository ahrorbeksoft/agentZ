//! The server itself: protocol versions, its state file, the machine's editors and icon,
//! keeping the machine awake, and shutting down.

use super::*;

/// Clients of other protocol versions are in `updates.rs`: they can only update the server.
#[tokio::test(flavor = "multi_thread")]
async fn welcomes_clients_of_its_protocol() {
    let Some(server) = TestServer::start() else {
        return;
    };
    let client = server.connect().await;
    assert_eq!(client.welcome.error, None);
    assert_eq!(client.welcome.pid, std::process::id());
    assert!(!client.welcome.machine.id.is_empty());
}

/// A client of the same protocol that knows more requests hears that this server doesn't, and
/// its connection goes on: ended, it connected and asked the same again without end.
#[tokio::test(flavor = "multi_thread")]
async fn a_request_it_doesnt_know_fails_alone() {
    let Some(server) = TestServer::start() else {
        return;
    };
    let mut client = server.connect().await;
    for request in [
        serde_json::json!({ "BrewCoffee": { "cups": 2 } }),
        serde_json::json!("BrewCoffee"),
    ] {
        let message = serde_json::json!({ "Request": { "id": 900, "request": request } });
        write_message(&mut client.writer, &message)
            .await
            .expect("sent");
        let answer = tokio::time::timeout(TIMEOUT, client.next_message())
            .await
            .expect("an answer in time");
        let ServerMessage::Response {
            id: 900,
            result: Err(error),
        } = answer
        else {
            panic!("unexpected message: {answer:?}");
        };
        assert_eq!(
            error.message,
            "this server doesn't know BrewCoffee; update it"
        );
    }
    client.ok(Request::Ping).await;
}

/// What isn't even a message's outline ends the connection, which says why first.
#[tokio::test(flavor = "multi_thread")]
async fn what_it_cant_read_at_all_closes_with_a_reason() {
    let Some(server) = TestServer::start() else {
        return;
    };
    let mut client = server.connect().await;
    write_message(&mut client.writer, &serde_json::json!({ "Hum": 1 }))
        .await
        .expect("sent");
    // Sent meanwhile and never read, it doesn't take the reason along.
    write_message(&mut client.writer, &serde_json::json!({ "Hum": 2 }))
        .await
        .expect("sent");
    let closing = tokio::time::timeout(TIMEOUT, client.next_message())
        .await
        .expect("the reason in time");
    assert!(
        matches!(&closing, ServerMessage::Closing { reason } if reason.contains("couldn't read")),
        "{closing:?}"
    );
    let ended = tokio::time::timeout(TIMEOUT, read_message::<ServerMessage>(&mut client.reader))
        .await
        .expect("ends in time");
    assert!(matches!(ended, Ok(None)), "{ended:?}");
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
        releases_url: "http://127.0.0.1:9".into(),
        machine_app: crate::self_update::MachineApp::none(),
        shell_environment_ready: futures::future::ready(()).boxed().shared(),
        custom_agents: BTreeMap::new(),
        agent_control: None,
        hands_pages_to_clients: false,
        terminal_shell: Some("/bin/sh".into()),
        agent_cli_home: None,
        title_generation_path: None,
        keep_awake: Vec::new(),
        restarts_to_update: false,
        #[cfg(unix)]
        listener: None,
        #[cfg(unix)]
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
            message_id: None,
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

#[tokio::test(flavor = "multi_thread")]
async fn shuts_down_on_request() {
    let Some(server) = TestServer::start() else {
        return;
    };
    let mut client = server.connect().await;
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

/// Agent-behavior settings live on the server: changes broadcast to connected clients, survive a
/// restart, and connecting another client leaves them untouched.
#[tokio::test(flavor = "multi_thread")]
async fn agent_behavior_settings_survive_a_restart_and_new_clients_keep_them() {
    use agentz_protocol::artifacts::{DesignDefaults, DesignSettings, DesignSizes, VariantsAs};

    let Some(server) = TestServer::start() else {
        return;
    };
    let mut writer = server.connect().await;
    let mut watcher = server.connect().await;
    let Response::Session(initial) = watcher.ok(Request::SubscribeSession).await else {
        panic!("expected the session");
    };
    assert!(initial.model_preferences.is_empty());
    assert!(!initial.acp_v2);
    assert!(!initial.prompt_suggestions);
    assert!(initial.continue_after_restarts);
    assert!(!initial.approve_in_bypass);
    assert!(initial.native_subagents);
    assert_eq!(
        initial.subthread_limit,
        Some(agentz_protocol::DEFAULT_SUBTHREAD_LIMIT)
    );
    assert_eq!(initial.auto_archive_days, None);
    assert_eq!(initial.design_settings, DesignSettings::default());

    let mut preferences = BTreeMap::new();
    preferences.insert(
        AgentId::new("mock"),
        ModelPreferences {
            hidden: std::collections::BTreeSet::from(["legacy".into()]),
            favorites: Default::default(),
            order: vec!["fast".into(), "smart".into()],
        },
    );
    let design_settings = DesignSettings {
        general: DesignDefaults {
            variants: 4,
            include_today: false,
            sizes: DesignSizes::Both,
            variants_as: VariantsAs::LivePages,
        },
        projects: vec![(
            ProjectId(7),
            DesignDefaults {
                variants: 2,
                include_today: true,
                sizes: DesignSizes::Phone,
                variants_as: VariantsAs::Both,
            },
        )],
    };

    writer
        .ok(Request::SetModelPreferences(preferences.clone()))
        .await;
    writer.ok(Request::SetAcpV2(true)).await;
    writer.ok(Request::SetPromptSuggestions(true)).await;
    writer.ok(Request::SetContinueAfterRestarts(false)).await;
    writer.ok(Request::SetApproveInBypass(true)).await;
    writer.ok(Request::SetNativeSubagents(false)).await;
    writer.ok(Request::SetSubthreadLimit(Some(9))).await;
    writer.ok(Request::SetAutoArchive(Some(3))).await;
    writer
        .ok(Request::SetDesignDefaults(design_settings.clone()))
        .await;

    watcher
        .wait_until(|client| {
            client
                .events
                .iter()
                .any(|event| matches!(event, Event::ModelPreferences(p) if p == &preferences))
                && client
                    .events
                    .iter()
                    .any(|event| matches!(event, Event::AcpV2(true)))
                && client
                    .events
                    .iter()
                    .any(|event| matches!(event, Event::PromptSuggestions(true)))
                && client
                    .events
                    .iter()
                    .any(|event| matches!(event, Event::ContinueAfterRestarts(false)))
                && client
                    .events
                    .iter()
                    .any(|event| matches!(event, Event::ApproveInBypass(true)))
                && client
                    .events
                    .iter()
                    .any(|event| matches!(event, Event::NativeSubagents(false)))
                && client
                    .events
                    .iter()
                    .any(|event| matches!(event, Event::SubthreadLimit(Some(9))))
                && client
                    .events
                    .iter()
                    .any(|event| matches!(event, Event::AutoArchive(Some(3))))
                && client
                    .events
                    .iter()
                    .any(|event| matches!(event, Event::DesignSettings(d) if d == &design_settings))
        })
        .await;

    writer.ok(Request::Shutdown).await;
    tokio::time::timeout(TIMEOUT, server.handle.stopped())
        .await
        .expect("the server stops");
    drop(writer);
    drop(watcher);

    let Some(server) = TestServer::start_with(server.data_dir, server.project_dir) else {
        return;
    };
    let mut fresh = server.connect().await;
    let Response::Session(restarted) = fresh.ok(Request::SubscribeSession).await else {
        panic!("expected the session");
    };
    assert_eq!(restarted.model_preferences, preferences);
    assert!(restarted.acp_v2);
    assert!(restarted.prompt_suggestions);
    assert!(!restarted.continue_after_restarts);
    assert!(restarted.approve_in_bypass);
    assert!(!restarted.native_subagents);
    assert_eq!(restarted.subthread_limit, Some(9));
    assert_eq!(restarted.auto_archive_days, Some(3));
    assert_eq!(restarted.design_settings, design_settings);

    // Connecting another client leaves every server setting intact.
    let mut another = server.connect().await;
    let Response::Session(again) = another.ok(Request::SubscribeSession).await else {
        panic!("expected the session");
    };
    assert_eq!(again.model_preferences, preferences);
    assert!(again.acp_v2);
    assert!(again.prompt_suggestions);
    assert!(!again.continue_after_restarts);
    assert!(!again.native_subagents);
    assert_eq!(again.subthread_limit, Some(9));
    assert_eq!(again.auto_archive_days, Some(3));
    assert_eq!(again.design_settings, design_settings);
}
