//! Files the server can't read whole (`projects::load_state`): what can be read of them is
//! used, they're kept before anything is written over them, and the user is told once.

use super::*;

/// One broken value in each of the settings files leaves the rest of it, and a file broken as
/// a whole is kept beside the new one. The apps are told until one says the user has seen it,
/// and the next server on the same files doesn't tell again.
#[tokio::test(flavor = "multi_thread")]
async fn settings_that_cannot_be_read_are_kept_and_told_of_once() {
    let data_dir = tempfile::tempdir().expect("temp dir");
    let agents = data_dir.path().join("agents");
    std::fs::create_dir_all(&agents).expect("creates");
    let files = [
        (
            agents.join("accounts.json"),
            r#"{"mock": {"accounts": [{"id": 1, "label": "Work"}, {"id": "two"}], "last_id": 2}}"#,
        ),
        (
            agents.join("settings.json"),
            r#"{"mock": {"env": {"KEY": "x"}, "known_config_options": "from the future"}}"#,
        ),
        (
            data_dir.path().join("mcp-servers.json"),
            r#"[{"name": "github", "url": 5}, "#,
        ),
        (
            data_dir.path().join("network").join("devices.json"),
            r#"[{"id": "phone"}]"#,
        ),
    ];
    for (path, contents) in &files {
        std::fs::create_dir_all(path.parent().expect("a folder")).expect("creates");
        std::fs::write(path, contents).expect("writes");
    }
    let Some(server) = TestServer::start_with(data_dir, tempfile::tempdir().expect("temp dir"))
    else {
        return;
    };
    let mock = AgentId::new("mock");
    let mut client = server.connect().await;
    let session = |response: Response| {
        let Response::Session(session) = response else {
            panic!("expected a session");
        };
        session
    };
    let first = session(client.ok(Request::SubscribeSession).await);
    assert_eq!(first.accounts[&mock].accounts.len(), 1);
    assert_eq!(first.accounts[&mock].last_id, 2);
    assert_eq!(
        first.agent_settings[&mock].env.get("KEY"),
        Some(&"x".to_string())
    );
    let mut told: Vec<PathBuf> = first
        .unreadable_files
        .iter()
        .map(|file| file.file.clone())
        .collect();
    told.sort();
    let mut expected: Vec<PathBuf> = files.iter().map(|(path, _)| path.clone()).collect();
    expected.sort();
    assert_eq!(told, expected);

    // A change writes over the file: what it was is beside it.
    client
        .ok(Request::SetMcpServerEnabled {
            name: agentz_protocol::mcp_servers::AGENTZ_SERVER_NAME.into(),
            enabled: false,
        })
        .await;
    for (path, contents) in &files {
        assert_eq!(
            std::fs::read_to_string(projects::unreadable_path(path)).expect("kept"),
            *contents
        );
    }

    // Another app is told too, until one has told the user.
    let mut other = server.connect().await;
    let again = session(other.ok(Request::SubscribeSession).await);
    assert_eq!(again.unreadable_files.len(), files.len());
    client.ok(Request::UnreadableFilesSeen).await;
    let after = session(client.ok(Request::SubscribeSession).await);
    assert!(after.unreadable_files.is_empty());

    client.ok(Request::Shutdown).await;
    tokio::time::timeout(TIMEOUT, server.handle.stopped())
        .await
        .expect("the server stops");
    drop((client, other));
    let server = TestServer::start_with(server.data_dir, server.project_dir).expect("starts again");
    let mut client = server.connect().await;
    let next = session(client.ok(Request::SubscribeSession).await);
    assert!(next.unreadable_files.is_empty(), "told already");
}

/// A thread whose transcript can't be read whole opens with what can be, says so, and saves
/// over it only once the file is kept; one that can't be read at all doesn't lose it either.
#[tokio::test(flavor = "multi_thread")]
async fn a_transcript_that_cannot_be_read_is_kept_and_the_thread_says_so() {
    let Some(mut command) = mock_agent() else {
        return;
    };
    let history_dir = tempfile::tempdir().expect("temp dir");
    let history = history_dir.path().join("history.json");
    command.args.push(history.to_string_lossy().into_owned());
    let Some(mut server) = TestServer::start_with_agent(
        tempfile::tempdir().expect("temp dir"),
        tempfile::tempdir().expect("temp dir"),
        command.clone(),
    ) else {
        return;
    };
    let mut client = server.connect().await;
    client.ok(Request::SubscribeSession).await;
    let thread_id = client.create_thread(&server).await;
    let connection = ConnectionId::Thread(thread_id);
    client.subscribe_thread(connection).await;
    client.wait_until_ready(thread_id).await;
    let echoed = |client: &TestClient, text: &str| {
        let thread = client.thread(connection);
        !thread.is_working() && agent_text(thread).ends_with(&format!("Echo: {text}"))
    };
    client
        .ok(Request::Prompt {
            connection,
            prompt: PromptPart::text("hello"),
            message_id: None,
        })
        .await;
    client.wait_until(|client| echoed(client, "hello")).await;

    // The conversation's file as it's broken, whether some of it can still be read, and what
    // the thread says.
    let transcript = |server: &TestServer| {
        server
            .data_dir
            .path()
            .join("transcripts")
            .join(format!("{}.json", thread_id.0))
    };
    let breaks: [(&str, fn(&str) -> String, &str); 2] = [
        (
            "a message this build can't read",
            |json| json.replacen("\"AgentMessage\"", "\"Hologram\"", 1),
            "Part of this conversation couldn't be read",
        ),
        (
            "a file cut off",
            |json| json[..json.len() / 2].to_string(),
            "The conversation so far couldn't be read",
        ),
    ];
    for (what, break_it, says) in breaks {
        client.ok(Request::Shutdown).await;
        tokio::time::timeout(TIMEOUT, server.handle.stopped())
            .await
            .expect("the server stops");
        drop(client);
        let file = transcript(&server);
        let broken = break_it(&std::fs::read_to_string(&file).expect("the transcript"));
        std::fs::write(&file, &broken).expect("writes");

        server = TestServer::start_with_agent(server.data_dir, server.project_dir, command.clone())
            .expect("starts again");
        client = server.connect().await;
        client.ok(Request::SubscribeSession).await;
        client.subscribe_thread(connection).await;
        client.wait_until_ready(thread_id).await;
        let file = transcript(&server);
        let kept_as = projects::unreadable_path(&file);
        assert_eq!(
            std::fs::read_to_string(&kept_as).expect("kept"),
            broken,
            "{what}"
        );
        let notices = client.thread(connection).notices().to_vec();
        let [notice] = &notices[..] else {
            panic!("{what}: {notices:?}");
        };
        assert_eq!(notice.title, says);
        assert!(
            notice
                .description
                .as_ref()
                .is_some_and(|text| text.contains(&kept_as.display().to_string()))
        );

        // The thread goes on, and what's saved from here on is a file of its own.
        client
            .ok(Request::Prompt {
                connection,
                prompt: PromptPart::text("and then"),
                message_id: None,
            })
            .await;
        client.wait_until(|client| echoed(client, "and then")).await;
        eventually("the conversation is saved again", || {
            std::fs::read_to_string(&file).is_ok_and(|json| json.contains("Echo: and then"))
        })
        .await;
        assert_eq!(
            std::fs::read_to_string(&kept_as).expect("kept"),
            broken,
            "{what}"
        );
    }
}
