//! What a turn carries and how it ends: stopping it, plan mode, mentions and images, the
//! agent's background work, and conversations that outlive the server.

use super::*;

/// A tool call the agent left running when its turn was stopped shows as stopped.
#[tokio::test(flavor = "multi_thread")]
async fn stopping_a_turn_stops_its_tool_calls() {
    let Some(server) = TestServer::start() else {
        return;
    };
    let mut client = server.connect().await;
    let thread_id = client.create_thread(&server).await;
    let connection = ConnectionId::Thread(thread_id);
    client.subscribe_thread(connection).await;
    client
        .ok(Request::Prompt {
            connection,
            prompt: PromptPart::text("running"),
            message_id: None,
        })
        .await;
    let running = |thread: &ThreadView| {
        thread.entries().iter().find_map(|entry| match entry {
            Entry::ToolCall(tool_call) if tool_call.title == "sleep 60" => Some(tool_call.clone()),
            _ => None,
        })
    };
    client
        .wait_until(|client| running(client.thread(connection)).is_some())
        .await;
    assert!(running(client.thread(connection)).is_some_and(|tool_call| tool_call.is_running()));
    client.ok(Request::Cancel(connection)).await;
    client
        .wait_until(|client| !client.thread(connection).is_working())
        .await;
    let stopped = running(client.thread(connection)).expect("the tool call");
    assert!(stopped.stopped);
    assert!(!stopped.is_running());
    assert_eq!(stopped.status, acp::ToolCallStatus::InProgress);
}

/// An approved plan notes the mode it left, as Claude Agent's ExitPlanMode leaves plan mode.
#[tokio::test(flavor = "multi_thread")]
async fn an_approved_plan_notes_its_mode_switch() {
    let Some(server) = TestServer::start() else {
        return;
    };
    let mut client = server.connect().await;
    let thread_id = client.create_thread(&server).await;
    let connection = ConnectionId::Thread(thread_id);
    client.subscribe_thread(connection).await;
    client
        .ok(Request::Prompt {
            connection,
            prompt: PromptPart::text("plan"),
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
    assert_eq!(
        config_value(client.thread(connection), "mode").as_deref(),
        Some("plan")
    );
    let request = client.thread(connection).state.permission_requests[0].clone();
    client
        .ok(Request::RespondToPermission {
            connection,
            tool_call_id: request.tool_call_id,
            option_id: acp::PermissionOptionId::new("exit-plan-default"),
        })
        .await;
    client
        .wait_until(|client| !client.thread(connection).is_working())
        .await;
    let switch = client
        .thread(connection)
        .entries()
        .iter()
        .find_map(|entry| match entry {
            Entry::ToolCall(tool_call) if tool_call.kind == acp::ToolKind::SwitchMode => {
                tool_call.mode_switch.clone()
            }
            _ => None,
        });
    assert_eq!(
        switch,
        Some(ModeSwitch {
            from: "Plan".into(),
            to: "Default".into(),
        })
    );
}

/// Zed's mentions: a file goes as its contents and another thread as its conversation, and the
/// user's message shows them as links.
#[tokio::test(flavor = "multi_thread")]
async fn mentions_go_to_the_agent() {
    let Some(server) = TestServer::start() else {
        return;
    };
    let notes = server.project_dir.path().join("notes.md");
    std::fs::write(&notes, "remember the milk").expect("a file");
    let mut client = server.connect().await;
    client.ok(Request::SubscribeSession).await;
    let project_id = client.add_project(server.project_dir.path()).await;
    let earlier = client.create_thread_in(project_id).await;
    client.wait_until_ready(earlier).await;
    client.prompt_and_wait(earlier, "hello there").await;

    let thread = client.create_thread_in(project_id).await;
    client.wait_until_ready(thread).await;
    let connection = ConnectionId::Thread(thread);
    client
        .ok(Request::Prompt {
            connection,
            prompt: vec![
                PromptPart::Text("look at ".into()),
                PromptPart::Path(notes.clone()),
                PromptPart::Text(" and ".into()),
                PromptPart::Thread(earlier),
            ],
            message_id: None,
        })
        .await;
    let file_uri = format!("file://{}", notes.display());
    let thread_uri = format!("agentz://thread/{}", earlier.0);
    let expected = format!("[with {file_uri}, {thread_uri}]");
    client
        .wait_until(|client| {
            let view = client.thread(connection);
            !view.is_working() && agent_text(view).contains(&expected)
        })
        .await;
    assert_eq!(
        client.user_messages(thread),
        [format!(
            "look at [@notes.md]({file_uri}) and [@hello there]({thread_uri})"
        )]
    );

    // The files @ can mention are the folder's.
    let Response::Files(listing) = client.ok(Request::ListFiles(FilesOf::Thread(thread))).await
    else {
        panic!("expected the thread's files");
    };
    assert!(listing.entries.iter().any(|entry| entry.path == "notes.md"));
    // Of those a message names, the ones that are there.
    let folder = listing.root.clone();
    let there = folder.join("notes.md");
    let Response::ExistingFiles(files) = client
        .ok(Request::ExistingFiles(vec![
            there.clone(),
            folder.join("gone.md"),
            folder.clone(),
        ]))
        .await
    else {
        panic!("expected the files that are there");
    };
    assert_eq!(files, [there]);
    // An explorer lists a folder of its own, with no thread in it.
    let Response::Files(same) = client.ok(Request::ListFiles(FilesOf::Folder(folder))).await else {
        panic!("expected the folder's files");
    };
    assert_eq!(same, listing);
}

/// A thread's conversation outlives the server in its transcript, though the agent replays
/// only its end, and goes with the thread.
#[tokio::test(flavor = "multi_thread")]
async fn conversations_outlive_the_server() {
    let Some(mut command) = mock_agent() else {
        return;
    };
    let history_dir = tempfile::tempdir().expect("temp dir");
    let history = history_dir.path().join("history.json");
    command.args.push(history.to_string_lossy().into_owned());
    let Some(server) = TestServer::start_with_agent(
        tempfile::tempdir().expect("temp dir"),
        tempfile::tempdir().expect("temp dir"),
        command.clone(),
    ) else {
        return;
    };
    let mut client = server.connect().await;
    let project_id = client.add_project(server.project_dir.path()).await;
    let thread_id = client.create_thread_in(project_id).await;
    let connection = ConnectionId::Thread(thread_id);
    client.wait_until_ready(thread_id).await;
    client
        .ok(Request::Prompt {
            connection,
            prompt: PromptPart::text("hello there"),
            message_id: None,
        })
        .await;
    client
        .wait_until(|client| {
            let thread = client.thread(connection);
            !thread.is_working() && agent_text(thread) == "Echo: hello there"
        })
        .await;
    let entries = client.thread(connection).entries.clone();
    client.ok(Request::Shutdown).await;
    tokio::time::timeout(TIMEOUT, server.handle.stopped())
        .await
        .expect("the server stops");
    drop(client);
    let transcript = server
        .data_dir
        .path()
        .join("transcripts")
        .join(format!("{}.json", thread_id.0));
    assert!(transcript.exists());
    let updates: Vec<Value> =
        serde_json::from_slice(&std::fs::read(&history).expect("the agent's history"))
            .expect("updates");
    let end = &updates[updates.len() - 1..];
    std::fs::write(&history, serde_json::to_vec(end).expect("encodes")).expect("written");

    let Some(server) = TestServer::start_with_agent(server.data_dir, server.project_dir, command)
    else {
        return;
    };
    let mut client = server.connect().await;
    client.subscribe_thread(connection).await;
    client
        .wait_until(|client| {
            client.thread(connection).entries == entries
                && client.thread(connection).status() == &ConnectionStatus::Ready
        })
        .await;
    assert_eq!(
        client.thread(connection).session_restore(),
        Some(agentz_protocol::thread::SessionRestore::Loaded)
    );
    assert_eq!(client.thread(connection).entries, entries);

    client.ok(Request::DeleteThread(thread_id)).await;
    // Removed on the transcripts' saver thread, which the server's loop doesn't wait for.
    eventually("the transcript is removed", || !transcript.exists()).await;
}

/// A thread whose session doesn't load on the account the agent is logged in to now (another
/// login made in a terminal) doesn't go on without its conversation: its messages, its queue
/// and other agents' messages wait for the user, who resends with the conversation.
#[tokio::test(flavor = "multi_thread")]
async fn threads_that_lost_their_conversation_wait_for_the_user() {
    let Some(mut command) = mock_agent() else {
        return;
    };
    let history_dir = tempfile::tempdir().expect("temp dir");
    let history = history_dir.path().join("history.json");
    command.args.push(history.to_string_lossy().into_owned());
    let data_dir = tempfile::tempdir().expect("temp dir");
    let home = data_dir.path().join("accounts/mock/1");
    std::fs::create_dir_all(&home).expect("the account's home");
    let email = home.join("email");
    std::fs::write(&email, "a@example.com").expect("written");
    let login = |email: &str| projects::LoginIdentity {
        kind: "account".into(),
        key: Some(email.into()),
    };
    let Some(server) = TestServer::start_with_agent(
        data_dir,
        tempfile::tempdir().expect("temp dir"),
        command.clone(),
    ) else {
        return;
    };
    let mut client = server.connect().await;
    client.ok(Request::SubscribeSession).await;
    let project_id = client.add_project(server.project_dir.path()).await;
    let thread_id = client.create_thread_in(project_id).await;
    let connection = ConnectionId::Thread(thread_id);
    client.wait_until_ready(thread_id).await;
    client
        .ok(Request::Prompt {
            connection,
            prompt: PromptPart::text("hello"),
            message_id: None,
        })
        .await;
    client
        .wait_until(|client| {
            let thread = client.thread(connection);
            !thread.is_working() && agent_text(thread) == "Echo: hello"
        })
        .await;
    client
        .wait_until(|client| {
            client
                .project_thread(thread_id)
                .and_then(|thread| thread.session_login.clone())
                == Some(login("a@example.com"))
        })
        .await;
    client.ok(Request::Shutdown).await;
    tokio::time::timeout(TIMEOUT, server.handle.stopped())
        .await
        .expect("the server stops");
    drop(client);

    std::fs::write(&email, "b@example.com").expect("written");
    let Some(server) = TestServer::start_with_agent(server.data_dir, server.project_dir, command)
    else {
        return;
    };
    let mut client = server.connect().await;
    client.ok(Request::SubscribeSession).await;
    client.subscribe_thread(connection).await;
    client
        .wait_until(|client| {
            let thread = client.thread(connection);
            thread.status() == &ConnectionStatus::Ready
                && thread.lost_history() == Some(LostHistory::AccountChanged)
        })
        .await;
    client
        .ok(Request::Prompt {
            connection,
            prompt: PromptPart::text("go on"),
            message_id: None,
        })
        .await;
    client
        .wait_until(|client| {
            client.thread(connection).failed_message() == Some(FailedMessage::LostHistory)
        })
        .await;
    client.queue(thread_id, "later").await;

    let other = client.create_thread_in(project_id).await;
    let code = client
        .tool_failure(
            ToolCaller::Thread(other),
            "agentz_thread_send",
            json!({"threadId": thread_id.0, "message": "are you there?"}),
        )
        .await;
    assert_eq!(code, "thread_not_sendable");
    assert_eq!(client.queued_texts(thread_id), ["later"]);
    assert_eq!(agent_text(client.thread(connection)), "Echo: hello");

    // Resend with Context: the new session is told the conversation before the message.
    client.ok(Request::RetryMessage(connection)).await;
    client
        .wait_until(|client| {
            let thread = client.thread(connection);
            !thread.is_working()
                && agent_text(thread) == "Echo: helloEcho: go on [with agentz://handoff]Echo: later"
        })
        .await;
    let thread = client.thread(connection);
    assert_eq!(thread.lost_history(), None);
    assert_eq!(thread.failed_message(), None);
    assert!(thread.pending_handoffs().is_empty());
    client
        .wait_until(|client| {
            client
                .project_thread(thread_id)
                .and_then(|thread| thread.session_login.clone())
                == Some(login("b@example.com"))
        })
        .await;
}

/// A command an agent on ACP v2 leaves running doesn't hold its thread, until the agent says
/// with `agentz_background_wait` that it waits for it: the thread is then waiting, not done,
/// until the command ends (here, stopped from the thread).
#[tokio::test(flavor = "multi_thread")]
async fn a_thread_waits_for_the_background_command_its_agent_waits_for() {
    let Some(mut command) = mock_agent() else {
        return;
    };
    command.env.insert("MOCK_ACP_V2".into(), "1".into());
    let Some(server) = TestServer::start_with_agent(
        tempfile::tempdir().expect("temp dir"),
        tempfile::tempdir().expect("temp dir"),
        command,
    ) else {
        return;
    };
    let mut client = server.connect().await;
    let Response::Session(session) = client.ok(Request::SubscribeSession).await else {
        panic!("expected a session snapshot");
    };
    client.projects = Some(session.projects);
    client.ok(Request::SetAcpV2(true)).await;
    let project_id = client.add_project(server.project_dir.path()).await;
    let thread_id = client.create_thread_in(project_id).await;
    let connection = ConnectionId::Thread(thread_id);
    client.subscribe_thread(connection).await;
    client.wait_until_ready(thread_id).await;
    let is_waiting = move |client: &TestClient| {
        client
            .projects
            .as_ref()
            .is_some_and(|projects| projects.waiting_threads.contains(&thread_id))
    };
    let completed_at = move |client: &TestClient| {
        client
            .project_thread(thread_id)
            .and_then(|t| t.completed_at)
    };

    client
        .ok(Request::Prompt {
            connection,
            prompt: PromptPart::text("background-task 60 server"),
            message_id: None,
        })
        .await;
    client
        .wait_until(|client| {
            let thread = client.thread(connection);
            !thread.is_working()
                && !thread.state.background_tasks.is_empty()
                && completed_at(client).is_some()
        })
        .await;
    assert!(!is_waiting(&client));

    let missing = client
        .call_tool(
            ToolCaller::Thread(thread_id),
            "agentz_background_wait",
            json!({"taskIds": ["task-9"]}),
        )
        .await;
    assert!(missing.is_error);
    assert_eq!(missing.value["code"], "task_not_found");
    let marked = client
        .tool(
            thread_id,
            "agentz_background_wait",
            json!({"taskIds": ["task-1"]}),
        )
        .await;
    assert_eq!(marked["matched"], json!(["npm run dev"]));
    client.wait_until(move |client| is_waiting(client)).await;
    assert!(client.thread(connection).state.background_tasks[0].awaited);

    let tool_call_id = client.thread(connection).state.background_tasks[0]
        .tool_call_id
        .clone()
        .expect("its tool call");
    client
        .ok(Request::CancelToolCall {
            connection,
            tool_call_id,
        })
        .await;
    client
        .wait_until(move |client| {
            client.thread(connection).state.background_tasks.is_empty()
                && !is_waiting(client)
                && completed_at(client).is_some()
        })
        .await;
}

/// Images are kept by the thread's server and named by their hash: the user's go to the agent
/// from there, the agent's are kept as it shows them, and clients fetch both, or thumbnails.
#[tokio::test(flavor = "multi_thread")]
async fn images_are_kept_for_the_thread() {
    use agentz_protocol::attachments::AttachmentId;
    use base64::Engine as _;

    let Some(mut command) = mock_agent() else {
        return;
    };
    command.env.insert("MOCK_IMAGES".into(), "1".into());
    let Some(server) = TestServer::start_with_agent(
        tempfile::tempdir().expect("temp dir"),
        tempfile::tempdir().expect("temp dir"),
        command,
    ) else {
        return;
    };
    let mut client = server.connect().await;
    client.ok(Request::SubscribeSession).await;
    let project_id = client.add_project(server.project_dir.path()).await;
    let thread_id = client.create_thread_in(project_id).await;
    let connection = ConnectionId::Thread(thread_id);
    client.wait_until_ready(thread_id).await;

    let mut png = Vec::new();
    image::RgbaImage::from_pixel(1200, 600, image::Rgba([10, 120, 200, 255]))
        .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
        .expect("a PNG");
    let base64 = &base64::engine::general_purpose::STANDARD;
    let Response::Attachment(id) = client
        .ok(Request::AddAttachment {
            thread_id,
            mime_type: "image/png".into(),
            data: base64.encode(&png),
        })
        .await
    else {
        panic!("expected the image's id");
    };
    client
        .ok(Request::Prompt {
            connection,
            prompt: vec![
                PromptPart::Text("see ".into()),
                PromptPart::Image(id.clone()),
            ],
            message_id: None,
        })
        .await;
    client
        .wait_until(|client| {
            !client.thread(connection).is_working()
                && agent_text(client.thread(connection)).contains("[with image/png]")
        })
        .await;
    assert_eq!(
        client.user_messages(thread_id),
        [format!("see [@Image]({})", id.uri())]
    );
    // Another thread's message can bring it too, copied here rather than through the client.
    let other = client.create_thread_in(project_id).await;
    let copied = client
        .ok(Request::CopyAttachment {
            thread_id: other,
            from: thread_id,
            id: id.clone(),
        })
        .await;
    assert_eq!(copied, Response::Attachment(id.clone()));
    // A message whose image isn't there says so, rather than going as if it was whole.
    let without = client.create_thread_in(project_id).await;
    client.wait_until_ready(without).await;
    client
        .ok(Request::Prompt {
            connection: ConnectionId::Thread(without),
            prompt: vec![
                PromptPart::Text("see ".into()),
                PromptPart::Image(id.clone()),
            ],
            message_id: None,
        })
        .await;
    client
        .wait_until(|client| {
            client.user_messages(without) == ["see (An image here couldn't be read.)"]
        })
        .await;
    let original = Request::Attachment {
        thread_id: other,
        id: id.clone(),
        thumbnail: false,
    };
    let Response::AttachmentData(copy) = client.ok(original).await else {
        panic!("expected the copy");
    };
    assert_eq!(copy.data, base64.encode(&png));
    let Response::AttachmentData(thumbnail) = client
        .ok(Request::Attachment {
            thread_id,
            id: id.clone(),
            thumbnail: true,
        })
        .await
    else {
        panic!("expected a thumbnail");
    };
    let thumbnail =
        image::load_from_memory(&base64.decode(thumbnail.data).expect("base64")).expect("an image");
    assert_eq!((thumbnail.width(), thumbnail.height()), (640, 320));

    // The agent's images, in its reply and its tool call.
    client.prompt_and_wait(thread_id, "image").await;
    let view = client.thread(connection);
    let tool_images = view
        .entries()
        .iter()
        .find_map(|entry| match entry {
            Entry::ToolCall(tool_call) if tool_call.title == "Take a screenshot" => {
                Some(tool_call.images.clone())
            }
            _ => None,
        })
        .expect("the tool call");
    let [shown] = tool_images.as_slice() else {
        panic!("expected one image, got {tool_images:?}");
    };
    assert!(agent_text(view).contains(&shown.markdown_link()));
    let Response::AttachmentData(original) = client
        .ok(Request::Attachment {
            thread_id,
            id: shown.clone(),
            thumbnail: false,
        })
        .await
    else {
        panic!("expected the image");
    };
    assert_eq!(original.mime_type, "image/png");

    // A reply's markdown names image files by their path in the thread's folder.
    let cart = server.project_dir.path().join("cart.png");
    std::fs::write(&cart, &png).expect("written");
    let Response::AttachmentData(file) = client
        .ok(Request::ImageFile {
            thread_id,
            path: "cart.png".into(),
            thumbnail: false,
        })
        .await
    else {
        panic!("expected the image file");
    };
    assert_eq!(file.mime_type, "image/png");
    assert_eq!(base64.decode(file.data).expect("base64"), png);

    // A file sent to the thread is read back for the one made in its place; no other is.
    let Response::UploadedFile(uploaded) = client
        .ok(Request::UploadFile {
            thread_id,
            name: "pasted-text.txt".into(),
            data: base64.encode("a long paste"),
        })
        .await
    else {
        panic!("expected where the file is");
    };
    for (path, expected) in [
        (uploaded, Some(base64.encode("a long paste"))),
        (cart, None),
    ] {
        let response = client
            .ok(Request::ReadUploadedFile { thread_id, path })
            .await;
        assert_eq!(response, Response::UploadedFileData(expected));
    }

    // Only well-formed ids name an image, and deleting the thread forgets its images.
    let attachments = server
        .data_dir
        .path()
        .join("attachments")
        .join(thread_id.0.to_string());
    assert!(attachments.is_dir());
    assert!(serde_json::from_value::<AttachmentId>(json!("../state.json")).is_err());
    client.ok(Request::DeleteThread(thread_id)).await;
    let deadline = Instant::now() + TIMEOUT;
    while attachments.exists() {
        assert!(Instant::now() < deadline, "the images are still kept");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

/// With prompt suggestions on, a thread's agent is told agentZ takes them, and the next prompt
/// it predicts reaches the client until the thread's next turn.
#[tokio::test(flavor = "multi_thread")]
async fn prompt_suggestions_reach_the_client_while_they_are_on() {
    let Some(server) = TestServer::start() else {
        return;
    };
    let mut client = server.connect().await;
    client.ok(Request::SetPromptSuggestions(true)).await;
    let thread_id = client.create_thread(&server).await;
    let connection = ConnectionId::Thread(thread_id);
    client.subscribe_thread(connection).await;
    client
        .ok(Request::Prompt {
            connection,
            prompt: PromptPart::text("suggest Ship it"),
            message_id: None,
        })
        .await;
    client
        .wait_until(|client| {
            let thread = client.thread(connection);
            !thread.is_working()
                && thread
                    .prompt_suggestion()
                    .is_some_and(|text| text.as_ref() == "Ship it")
        })
        .await;

    client
        .ok(Request::Prompt {
            connection,
            prompt: PromptPart::text("hello"),
            message_id: None,
        })
        .await;
    client
        .wait_until(|client| {
            let thread = client.thread(connection);
            !thread.is_working() && thread.prompt_suggestion().is_none()
        })
        .await;
}

/// A delegated task's agent isn't told, as nobody types its next message.
#[tokio::test(flavor = "multi_thread")]
async fn a_delegated_task_is_not_asked_for_prompt_suggestions() {
    let Some(server) = TestServer::start() else {
        return;
    };
    let mut client = server.connect().await;
    client.ok(Request::SetPromptSuggestions(true)).await;
    let parent = client.create_thread(&server).await;
    let started = client
        .tool(
            parent,
            "agentz_subthread_start",
            serde_json::json!({"task": "suggest Ship it"}),
        )
        .await;
    let child = projects::ThreadId(started["threadId"].as_u64().expect("the task's thread"));
    let connection = ConnectionId::Thread(child);
    client.subscribe_thread(connection).await;
    // The mock only echoes the prompt when it isn't told suggestions are taken.
    client
        .wait_until(|client| {
            let thread = client.thread(connection);
            !thread.is_working()
                && thread
                    .entries()
                    .iter()
                    .any(|entry| matches!(entry, agentz_protocol::thread::Entry::AgentMessage(_)))
        })
        .await;
    assert!(client.thread(connection).prompt_suggestion().is_none());
}
