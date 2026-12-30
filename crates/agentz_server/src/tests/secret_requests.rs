//! `agentz_secret_request` (design/secrets): the mock agent asks for secrets over its ACP connection,
//! as Claude Agent would through agentZ's MCP server, and the test answers its cards as the
//! user would from the app. Every value is searched for where it must never be.

use agentz_protocol::thread::{
    SECRET_NOT_STORED, SECRET_REQUEST_ANSWERED, SECRET_REQUEST_ENDED, SecretAnswer, SecretRequest,
    SecretStatus, SecretValue,
};

use super::*;

const VALUE: &str = "cf-token-0123456789abcdef";

async fn start() -> Option<(TestServer, TestClient, ConnectionId)> {
    start_with(mock_agent()?).await
}

async fn start_with(mut command: AgentCommand) -> Option<(TestServer, TestClient, ConnectionId)> {
    command.env.insert("MOCK_MCP_ACP".into(), "1".into());
    let data_dir = tempfile::tempdir().expect("temp dir");
    let control = crate::AgentControl {
        // Never run: the agent takes the tools on its ACP connection.
        executable: PathBuf::from("/bin/false"),
        socket: data_dir.path().join("server.sock"),
    };
    let server = TestServer::start_with_control(
        data_dir,
        tempfile::tempdir().expect("temp dir"),
        command,
        mock_accounts(),
        Some(control),
    )?;
    let mut client = server.connect().await;
    client.ok(Request::SubscribeSession).await;
    let thread_id = client.create_thread(&server).await;
    let connection = ConnectionId::Thread(thread_id);
    client.subscribe_thread(connection).await;
    Some((server, client, connection))
}

async fn prompt(client: &mut TestClient, connection: ConnectionId, text: &str) {
    client
        .ok(Request::Prompt {
            connection,
            prompt: PromptPart::text(text),
            message_id: None,
        })
        .await;
}

/// Waits for the agent's answer to the last prompt, which is `text`.
async fn answer_to(client: &mut TestClient, connection: ConnectionId, text: &str) -> String {
    client
        .wait_until(|client| {
            let thread = client.thread(connection);
            !thread.is_working()
                && matches!(
                    thread.entries(),
                    [.., Entry::UserMessage(sent), _, Entry::AgentMessage(_)] if sent == text
                )
        })
        .await;
    match client.thread(connection).entries() {
        [.., Entry::AgentMessage(answer)] => answer.to_string(),
        entries => panic!("no answer: {entries:?}"),
    }
}

/// Sends the prompt and waits for its card.
async fn ask(client: &mut TestClient, connection: ConnectionId, text: &str) -> SecretRequest {
    let asked = client.thread(connection).secret_requests().len();
    prompt(client, connection, text).await;
    client
        .wait_until(|client| {
            client
                .thread(connection)
                .secret_requests()
                .get(asked)
                .is_some_and(|request| request.is_pending() && request.tool_call_id.is_some())
        })
        .await;
    client.thread(connection).secret_requests()[asked].clone()
}

/// Waits for what the agent answers the message agentZ sent it once the user answered a card
/// no call waited on any more.
async fn answer_to_message(client: &mut TestClient, connection: ConnectionId) -> String {
    client
        .wait_until(|client| {
            let thread = client.thread(connection);
            !thread.is_working()
                && matches!(
                    thread.entries(),
                    [.., Entry::UserMessage(sent), Entry::AgentMessage(_)]
                        if sent.starts_with("The user answered your agentz_secret_request card")
                )
        })
        .await;
    let thread = client.thread(connection);
    assert!(thread.is_task_notice(thread.entries().len() - 2));
    match thread.entries() {
        [.., Entry::AgentMessage(answer)] => answer.to_string(),
        entries => panic!("no answer: {entries:?}"),
    }
}

/// Has calls answer that they wait for the user at once, not after a minute.
async fn stop_calls_waiting(server: &TestServer) {
    server
        .handle
        .on_server(|server| {
            server.set_setup_times(Duration::from_millis(100), Duration::from_secs(60))
        })
        .await;
}

fn decline(connection: ConnectionId, request: u64) -> Request {
    Request::AnswerSecretRequest {
        connection,
        request,
        answer: SecretAnswer::Decline,
    }
}

fn save(connection: ConnectionId, request: u64, values: &[(&str, &str)]) -> Request {
    Request::AnswerSecretRequest {
        connection,
        request,
        answer: SecretAnswer::Save {
            values: values
                .iter()
                .map(|(name, value)| (name.to_string(), SecretValue::new(value.to_string())))
                .collect(),
        },
    }
}

fn status(client: &TestClient, connection: ConnectionId, request: u64) -> SecretStatus {
    client
        .thread(connection)
        .secret_requests()
        .iter()
        .find(|asked| asked.id == request)
        .map(|asked| asked.status.clone())
        .expect("the request")
}

/// Every file the server keeps but the secrets' own, for the value.
fn files_holding(dir: &Path, value: &str) -> Vec<PathBuf> {
    let mut found = Vec::new();
    for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let path = entry.path();
        if path.ends_with("secrets/files") {
            continue;
        }
        if path.is_dir() {
            found.extend(files_holding(&path, value));
        } else if std::fs::read(&path)
            .is_ok_and(|bytes| String::from_utf8_lossy(&bytes).contains(value))
        {
            found.push(path);
        }
    }
    found
}

#[tokio::test(flavor = "multi_thread")]
async fn a_saved_secret_reaches_only_its_file() {
    let Some((server, mut client, connection)) = start().await else {
        return;
    };
    let ConnectionId::Thread(thread_id) = connection else {
        unreachable!()
    };
    let text = r#"secret {"label": "Cloudflare token", "reason": "Deploys staging. Make one at https://dash.cloudflare.com/profile/api-tokens"}"#;
    let request = ask(&mut client, connection, text).await;
    assert_eq!(request.label, "Cloudflare token");
    assert_eq!(
        request.page(),
        Some("https://dash.cloudflare.com/profile/api-tokens")
    );
    assert!(client.thread(connection).is_awaiting_input());
    let listed = client
        .tool(thread_id, "agentz_thread_list", json!({}))
        .await;
    assert!(listed.to_string().contains("waiting_for_input"), "{listed}");
    // No agent can read or answer it.
    let pending = client
        .tool(
            thread_id,
            "agentz_thread_questions",
            json!({"action": "list"}),
        )
        .await;
    assert_eq!(pending["requestIds"], json!([]));

    client
        .ok(save(connection, request.id, &[("", VALUE)]))
        .await;
    let answer = answer_to(&mut client, connection, text).await;
    assert!(
        answer.starts_with(&format!(
            "Secret: saved, {} characters, sha256 ",
            VALUE.len()
        )),
        "{answer}"
    );
    let SecretStatus::Saved { .. } = status(&client, connection, request.id) else {
        panic!("not saved");
    };
    let file = client.thread(connection).secret_requests()[0].files[0]
        .1
        .clone();
    assert_eq!(std::fs::read_to_string(&file).expect("the file"), VALUE);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        let mode = std::fs::metadata(&file)
            .expect("there")
            .permissions()
            .mode();
        assert_eq!(mode & 0o777, 0o600);
    }
    let again = client
        .request(save(connection, request.id, &[("", VALUE)]))
        .await
        .expect_err("answered already");
    assert!(again.message.contains(SECRET_REQUEST_ANSWERED));
    assert!(!again.message.contains(VALUE));

    // Nowhere else: not in what the app was sent, the thread's record, or anything kept.
    let sent = serde_json::to_string(client.thread(connection)).expect("JSON");
    assert!(!sent.contains(VALUE));
    let read = client
        .tool(
            thread_id,
            "agentz_thread_read",
            json!({"threadId": thread_id.0, "view": "activity"}),
        )
        .await;
    assert!(!read.to_string().contains(VALUE));
    let transcript = server
        .data_dir
        .path()
        .join(format!("transcripts/{}.json", thread_id.0));
    let deadline = Instant::now() + Duration::from_secs(20);
    while !std::fs::read_to_string(&transcript).is_ok_and(|kept| kept.contains("Cloudflare token"))
    {
        assert!(Instant::now() < deadline, "the transcript wasn't saved");
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    assert_eq!(
        files_holding(server.data_dir.path(), VALUE),
        Vec::<PathBuf>::new()
    );

    // Delete Now.
    client
        .ok(Request::DeleteSecretFiles {
            connection,
            request: request.id,
        })
        .await;
    client
        .wait_until(|client| status(client, connection, request.id) == SecretStatus::Deleted)
        .await;
    assert!(!file.exists());

    // Removed with its project, the thread leaves none either.
    let text = r#"secret {"label": "Another token", "reason": "Deploys production."}"#;
    let request = ask(&mut client, connection, text).await;
    client
        .ok(save(connection, request.id, &[("", VALUE)]))
        .await;
    answer_to(&mut client, connection, text).await;
    let file = client.thread(connection).secret_requests()[1].files[0]
        .1
        .clone();
    assert!(file.exists());
    let Response::Session(session) = client.ok(Request::SubscribeSession).await else {
        panic!("expected a session snapshot");
    };
    let project_id = session.projects.projects[0].id;
    client.ok(Request::RemoveProject(project_id)).await;
    assert!(!file.exists());
}

#[tokio::test(flavor = "multi_thread")]
async fn each_ending_tells_the_agent_what_to_do() {
    let Some((server, mut client, connection)) = start().await else {
        return;
    };
    let text = r#"secret {"label": "PIN", "reason": "Pairs the phone."}"#;
    let request = ask(&mut client, connection, text).await;
    client.ok(decline(connection, request.id)).await;
    assert_eq!(
        answer_to(&mut client, connection, text).await,
        "Secret: declined"
    );
    assert!(!client.thread(connection).is_awaiting_input());

    // Stopping the turn closes its card, and a late answer writes nothing.
    let request = ask(&mut client, connection, text).await;
    client.ok(Request::Cancel(connection)).await;
    assert_eq!(
        answer_to(&mut client, connection, text).await,
        "Secret: cancelled"
    );
    assert_eq!(
        status(&client, connection, request.id),
        SecretStatus::Cancelled
    );
    let late = client
        .request(save(connection, request.id, &[("", VALUE)]))
        .await
        .expect_err("its card closed");
    assert!(late.message.contains(SECRET_REQUEST_ENDED));
    assert_eq!(files_written(&server), 0);

    // The call can't wait for long, and the agent can't have the card wait less: its turn
    // ends, and the card stays, answered with a message.
    stop_calls_waiting(&server).await;
    let text = r#"secret {"label": "PIN", "reason": "Pairs the phone.", "timeoutMs": 1000}"#;
    let request = ask(&mut client, connection, text).await;
    assert_eq!(
        answer_to(&mut client, connection, text).await,
        "Secret: waiting_for_user"
    );
    assert!(client.thread(connection).is_awaiting_input());
    // Stopping another turn leaves it.
    prompt(&mut client, connection, "slow").await;
    client
        .wait_until(|client| client.thread(connection).is_working())
        .await;
    client.ok(Request::Cancel(connection)).await;
    client
        .wait_until(|client| !client.thread(connection).is_working())
        .await;
    assert_eq!(
        status(&client, connection, request.id),
        SecretStatus::Pending
    );
    client.ok(decline(connection, request.id)).await;
    assert_eq!(
        answer_to_message(&mut client, connection).await,
        "Secret: declined"
    );

    // Archiving the thread closes its card.
    let request = ask(&mut client, connection, text).await;
    let ConnectionId::Thread(thread_id) = connection else {
        unreachable!()
    };
    client.ok(Request::ArchiveThread(thread_id)).await;
    client
        .wait_until(|client| status(client, connection, request.id) == SecretStatus::Cancelled)
        .await;
}

/// How many files the server keeps secrets in.
fn files_written(server: &TestServer) -> usize {
    std::fs::read_dir(server.data_dir.path().join("secrets/files")).map_or(0, Iterator::count)
}

/// An agent whose MCP client gave up on the call: the card stays, asking again is the same
/// card, and what the user answers once no call waits goes to the agent in a message, the
/// value still only in its file.
#[tokio::test(flavor = "multi_thread")]
async fn a_card_outlives_the_call_that_gave_up() {
    let Some((server, mut client, connection)) = start().await else {
        return;
    };
    let gives_up = r#"secret-cancel {"label": "Cloudflare token", "reason": "Deploys staging."}"#;
    prompt(&mut client, connection, gives_up).await;
    assert_eq!(
        answer_to(&mut client, connection, gives_up).await,
        "Secret: error -32800"
    );
    let first = client.thread(connection).secret_requests()[0].clone();
    assert!(first.is_pending());

    let again = r#"secret {"label": "Cloudflare token", "reason": "Deploys staging."}"#;
    prompt(&mut client, connection, again).await;
    client
        .wait_until(|client| {
            client.thread(connection).secret_requests()[0].asked_at > first.asked_at
        })
        .await;
    client.ok(save(connection, first.id, &[("", VALUE)])).await;
    let answer = answer_to(&mut client, connection, again).await;
    assert!(answer.starts_with("Secret: saved, "), "{answer}");
    assert_eq!(client.thread(connection).secret_requests().len(), 1);

    prompt(&mut client, connection, gives_up).await;
    answer_to(&mut client, connection, gives_up).await;
    let second = client.thread(connection).secret_requests()[1].clone();
    client.ok(save(connection, second.id, &[("", VALUE)])).await;
    let answer = answer_to_message(&mut client, connection).await;
    assert!(
        answer.starts_with(&format!(
            "Secret: saved, {} characters, sha256 ",
            VALUE.len()
        )),
        "{answer}"
    );
    let sent = serde_json::to_string(client.thread(connection)).expect("JSON");
    assert!(!sent.contains(VALUE));
    assert_eq!(
        files_holding(server.data_dir.path(), VALUE),
        Vec::<PathBuf>::new()
    );
}

/// A server that restarts (its machine did, or its update couldn't hand the agent over) keeps
/// the card, whose answer starts the agent's next turn, and the message of one answered while
/// the agent worked.
#[tokio::test(flavor = "multi_thread")]
async fn cards_and_their_answers_outlive_a_restart() {
    let folder = tempfile::tempdir().expect("temp dir");
    let Some(mut command) = mock_agent() else {
        return;
    };
    // The agent started again loads its session.
    let history = folder.path().join("history.json");
    command.args.push(history.to_string_lossy().into_owned());
    let Some((server, mut client, connection)) = start_with(command.clone()).await else {
        return;
    };
    stop_calls_waiting(&server).await;
    let waits = r#"secret {"label": "PIN", "reason": "Pairs the phone."}"#;
    let waiting = ask(&mut client, connection, waits).await;
    answer_to(&mut client, connection, waits).await;
    let answered = r#"secret {"label": "Token", "reason": "Deploys staging."}"#;
    let token = ask(&mut client, connection, answered).await;
    answer_to(&mut client, connection, answered).await;
    prompt(&mut client, connection, "running").await;
    client
        .wait_until(|client| {
            matches!(client.thread(connection).entries().last(),
                Some(Entry::ToolCall(call)) if call.is_running())
        })
        .await;
    client.ok(save(connection, token.id, &[("", VALUE)])).await;
    client.ok(Request::Shutdown).await;
    server.handle.stopped().await;

    let server = TestServer::start_with_agent(server.data_dir, server.project_dir, command)
        .expect("the server starts again");
    let mut client = server.connect().await;
    client.ok(Request::SubscribeSession).await;
    client.subscribe_thread(connection).await;
    let answer = answer_to_message(&mut client, connection).await;
    assert!(
        answer.starts_with(&format!("Secret: saved, {} characters", VALUE.len())),
        "{answer}"
    );
    assert_eq!(
        status(&client, connection, waiting.id),
        SecretStatus::Pending
    );
    client
        .ok(save(connection, waiting.id, &[("", "0451")]))
        .await;
    client
        .wait_until(|client| {
            matches!(client.thread(connection).entries().last(),
                Some(Entry::AgentMessage(answer))
                    if answer.starts_with("Secret: saved, 4 characters, sha256 "))
        })
        .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn fields_pasted_values_and_retries() {
    let Some((server, mut client, connection)) = start().await else {
        return;
    };
    let ConnectionId::Thread(thread_id) = connection else {
        unreachable!()
    };
    let text = r#"secret {"label": "Router login", "reason": "Configures the router.", "fields": [{"name": "email", "label": "Email", "secret": false}, {"name": "password", "label": "Password"}]}"#;
    let request = ask(&mut client, connection, text).await;
    assert_eq!(request.fields.len(), 2);
    assert!(!request.fields[0].secret);
    assert!(request.fields[1].secret);
    let missing = client
        .request(save(connection, request.id, &[("email", "me@example.com")]))
        .await
        .expect_err("a value is missing");
    assert!(missing.message.contains(SECRET_NOT_STORED));
    client
        .ok(save(
            connection,
            request.id,
            &[("email", "me@example.com"), ("password", "pass-word-1")],
        ))
        .await;
    let answer = answer_to(&mut client, connection, text).await;
    assert!(
        answer.starts_with("Secret: saved, email 14 characters, sha256 ")
            && answer.contains("; password 11 characters, sha256 "),
        "{answer}"
    );

    // A pasted value: no card, a file, and the call's input kept without it.
    let pasted = "pasted-secret-value-42";
    let text = format!(
        r#"secret {{"label": "Webhook secret", "reason": "For the subthread.", "value": "{pasted}"}}"#
    );
    prompt(&mut client, connection, &text).await;
    let answer = answer_to(&mut client, connection, &text).await;
    assert!(
        answer.starts_with(&format!("Secret: saved, {} characters", pasted.len())),
        "{answer}"
    );
    let thread = client.thread(connection);
    // The user's own message holds it, as they pasted it; nothing else in the thread does.
    let added: Vec<_> = thread
        .entries()
        .iter()
        .filter(|entry| !matches!(entry, Entry::UserMessage(_)))
        .collect();
    let added = serde_json::to_string(&(added, thread.secret_requests())).expect("JSON");
    assert!(!added.contains(pasted), "{added}");
    let tool_calls: Vec<_> = thread
        .entries()
        .iter()
        .filter_map(|entry| match entry {
            Entry::ToolCall(tool_call) => tool_call.raw_input.clone(),
            _ => None,
        })
        .collect();
    assert!(tool_calls.iter().any(|input| input.contains("(hidden)")));

    // A script's call (the CLI) waits for its card, and a retry gets the same file.
    let mut asker = server.connect().await;
    let arguments = json!({"label": "Sudo password", "reason": "Installs packages.", "clientRequestId": "sudo-1"});
    let first = {
        let arguments = arguments.clone();
        tokio::spawn(async move {
            asker
                .call_tool(
                    ToolCaller::Thread(thread_id),
                    "agentz_secret_request",
                    arguments,
                )
                .await
        })
    };
    client
        .wait_until(|client| client.thread(connection).has_pending_secret_request())
        .await;
    let request = client
        .thread(connection)
        .secret_requests()
        .iter()
        .find(|request| request.is_pending())
        .expect("a card")
        .clone();
    client
        .ok(save(connection, request.id, &[("", "sudo-pass")]))
        .await;
    let first = first.await.expect("answered");
    assert!(!first.is_error, "{}", first.value);
    let retried = client
        .tool(thread_id, "agentz_secret_request", arguments)
        .await;
    assert_eq!(retried["file"], first.value["file"]);
    assert!(!first.value.to_string().contains("sudo-pass"));

    // Only a thread asks.
    assert_eq!(
        client
            .tool_failure(
                ToolCaller::Directory(server.project_dir.path().to_path_buf()),
                "agentz_secret_request",
                json!({"label": "Token", "reason": "r"}),
            )
            .await,
        "capability_denied"
    );
    assert_eq!(
        client
            .tool_failure(
                ToolCaller::Thread(thread_id),
                "agentz_secret_request",
                json!({"label": "Token", "reason": "r", "url": "file:///etc/passwd"}),
            )
            .await,
        "invalid_input"
    );

    // Archiving the thread deletes its files.
    let file = PathBuf::from(first.value["file"].as_str().expect("a file"));
    assert!(file.exists());
    client.ok(Request::ArchiveThread(thread_id)).await;
    let deadline = Instant::now() + Duration::from_secs(10);
    while file.exists() {
        assert!(Instant::now() < deadline, "the file is still there");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

/// A task whose subthread asks for a secret goes on until the user has answered: its call's
/// wait ending, and its turn with it, isn't the task's end.
#[tokio::test(flavor = "multi_thread")]
async fn a_task_waits_for_its_card() {
    let Some((server, mut client, connection)) = start().await else {
        return;
    };
    let ConnectionId::Thread(parent) = connection else {
        unreachable!()
    };
    stop_calls_waiting(&server).await;
    let task = r#"secret {"label": "PIN", "reason": "Pairs the phone."}"#;
    let delegated = client
        .tool(parent, "agentz_subthread_start", json!({"task": task}))
        .await;
    let subthread = ThreadId(delegated["threadId"].as_u64().expect("a task"));
    let asking = ConnectionId::Thread(subthread);
    client.subscribe_thread(asking).await;
    assert_eq!(
        answer_to(&mut client, asking, task).await,
        "Secret: waiting_for_user"
    );
    let status = client
        .tool(
            parent,
            "agentz_subthread_status",
            json!({"threadId": subthread.0}),
        )
        .await;
    assert_ne!(status["status"], json!("completed"), "{status}");

    let request = client.thread(asking).secret_requests()[0].id;
    client.ok(save(asking, request, &[("", "0451")])).await;
    let announced = format!("Delegated task {} ", subthread.0);
    client
        .wait_until(|client| {
            client
                .thread(connection)
                .entries()
                .iter()
                .any(|entry| {
                    matches!(entry, Entry::UserMessage(text)
                        if text.starts_with(&announced) && text.contains("Secret: saved, 4 characters"))
                })
        })
        .await;
}

/// An agent that failed can't use an answer: none is written, and the card is there for once
/// it's started again. Editing the message that led to a card closes it, as the agent's new
/// session never asked.
#[tokio::test(flavor = "multi_thread")]
async fn a_card_waits_for_a_failed_agent_and_goes_with_an_edit() {
    let folder = tempfile::tempdir().expect("temp dir");
    let Some(mut command) = mock_agent() else {
        return;
    };
    // The agent started again loads its session.
    let history = folder.path().join("history.json");
    command.args.push(history.to_string_lossy().into_owned());
    command.env.insert(
        "MOCK_CRASH_FILE".into(),
        folder.path().join("crashed").to_string_lossy().into_owned(),
    );
    let Some((server, mut client, connection)) = start_with(command).await else {
        return;
    };
    let ConnectionId::Thread(thread_id) = connection else {
        unreachable!()
    };
    stop_calls_waiting(&server).await;
    let text = r#"secret {"label": "PIN", "reason": "Pairs the phone."}"#;
    let request = ask(&mut client, connection, text).await;
    answer_to(&mut client, connection, text).await;
    prompt(&mut client, connection, "crash").await;
    client
        .wait_until(|client| {
            matches!(
                client.thread(connection).status(),
                ConnectionStatus::Failed(_)
            )
        })
        .await;
    let error = client
        .request(save(connection, request.id, &[("", "0451")]))
        .await
        .expect_err("nobody to read it");
    assert!(error.message.contains(SECRET_REQUEST_ENDED));
    assert_eq!(
        status(&client, connection, request.id),
        SecretStatus::Pending
    );
    assert_eq!(files_written(&server), 0);
    client.ok(Request::Reload(connection)).await;
    client
        .wait_until(|client| *client.thread(connection).status() == ConnectionStatus::Ready)
        .await;
    client
        .ok(save(connection, request.id, &[("", "0451")]))
        .await;
    let answer = answer_to_message(&mut client, connection).await;
    assert!(
        answer.starts_with("Secret: saved, 4 characters"),
        "{answer}"
    );

    let request = ask(&mut client, connection, text).await;
    answer_to(&mut client, connection, text).await;
    let entries = client.thread(connection).entries();
    let asked = entries
        .iter()
        .rposition(|entry| matches!(entry, Entry::UserMessage(_)))
        .expect("the message");
    client
        .ok(Request::EditMessage {
            thread_id,
            entry: asked,
            prompt: PromptPart::text("hello"),
            put_files_back: false,
        })
        .await;
    client
        .wait_until(|client| status(client, connection, request.id) == SecretStatus::Cancelled)
        .await;
}

/// The answer to a card is told to the agent whatever happens to the turn it runs meanwhile:
/// the user stops it, or the agent crashes in it and is started again.
#[tokio::test(flavor = "multi_thread")]
async fn an_answer_outlives_the_turn_it_came_in() {
    let folder = tempfile::tempdir().expect("temp dir");
    let Some(mut command) = mock_agent() else {
        return;
    };
    // The agent started again loads its session.
    let history = folder.path().join("history.json");
    command.args.push(history.to_string_lossy().into_owned());
    let Some((server, mut client, connection)) = start_with(command).await else {
        return;
    };
    let ConnectionId::Thread(thread_id) = connection else {
        unreachable!()
    };
    stop_calls_waiting(&server).await;
    let text = r#"secret {"label": "PIN", "reason": "Pairs the phone."}"#;
    // Windows has no `kill`.
    let ways: &[bool] = if cfg!(unix) { &[true, false] } else { &[true] };
    for &stopped in ways {
        let request = ask(&mut client, connection, text).await;
        answer_to(&mut client, connection, text).await;
        prompt(&mut client, connection, "running").await;
        client
            .wait_until(|client| client.thread(connection).is_working())
            .await;
        // The mock takes no messages into its turn, so the answer waits for its end.
        client
            .ok(save(connection, request.id, &[("", "0451")]))
            .await;
        if stopped {
            client.ok(Request::Cancel(connection)).await;
        } else {
            let pid = server
                .handle
                .on_server(move |server| server.agent_pid(thread_id))
                .await
                .expect("the agent runs");
            assert!(
                tokio::process::Command::new("kill")
                    .args(["-9", &pid.to_string()])
                    .status()
                    .await
                    .expect("kill runs")
                    .success()
            );
            client
                .wait_until(|client| {
                    matches!(
                        client.thread(connection).status(),
                        ConnectionStatus::Failed(_)
                    )
                })
                .await;
            client.ok(Request::Reload(connection)).await;
        }
        let answer = answer_to_message(&mut client, connection).await;
        assert!(
            answer.starts_with("Secret: saved, 4 characters"),
            "{answer}"
        );
    }
}

/// Two secrets of the same name are two cards when the agent says they're for different
/// things: one answer for both would be the wrong one for one of them.
#[tokio::test(flavor = "multi_thread")]
async fn secrets_for_different_things_are_different_cards() {
    let Some((server, mut client, connection)) = start().await else {
        return;
    };
    stop_calls_waiting(&server).await;
    let staging = r#"secret {"label": "Password", "reason": "Deploys staging."}"#;
    let production = r#"secret {"label": "Password", "reason": "Deploys production."}"#;
    let first = ask(&mut client, connection, staging).await;
    answer_to(&mut client, connection, staging).await;
    let second = ask(&mut client, connection, production).await;
    assert_ne!(first.id, second.id);
    assert_eq!(second.reason, "Deploys production.");
}

/// A card no turn waits on doesn't stand for one: an agent that goes on with other work beside
/// it keeps the machine awake and is continued after a restart, and one whose turn is over has
/// nothing running to ask about before a restart.
#[tokio::test(flavor = "multi_thread")]
async fn an_agent_works_on_beside_its_card() {
    let folder = tempfile::tempdir().expect("temp dir");
    let Some(mut command) = mock_agent() else {
        return;
    };
    command.env.insert("MOCK_MCP_ACP".into(), "1".into());
    // The agent started again loads its session.
    let history = folder.path().join("history.json");
    command.args.push(history.to_string_lossy().into_owned());
    let log = folder.path().join("holds");
    let hold = crate::KeepAwakeCommand::new(
        "/bin/sh",
        [
            "-c".to_string(),
            r#"echo start >> "$0"; cat; echo end >> "$0""#.to_string(),
            log.display().to_string(),
        ],
    );
    let is_held = || {
        let log = std::fs::read_to_string(&log).unwrap_or_default();
        log.lines().last() == Some("start")
    };
    let data_dir = tempfile::tempdir().expect("temp dir");
    let control = crate::AgentControl {
        // Never run: the agent takes the tools on its ACP connection.
        executable: PathBuf::from("/bin/false"),
        socket: data_dir.path().join("server.sock"),
    };
    let Some(server) = TestServer::start_with_config(
        data_dir,
        tempfile::tempdir().expect("temp dir"),
        command.clone(),
        mock_accounts(),
        Some(control),
        move |config| config.keep_awake = vec![hold],
    ) else {
        return;
    };
    let mut client = server.connect().await;
    client.ok(Request::SubscribeSession).await;
    let connection = ConnectionId::Thread(client.create_thread(&server).await);
    client.subscribe_thread(connection).await;
    stop_calls_waiting(&server).await;
    let text = r#"secret {"label": "PIN", "reason": "Pairs the phone."}"#;
    let request = ask(&mut client, connection, text).await;
    answer_to(&mut client, connection, text).await;
    eventually("it's let go once the turn is over", || !is_held()).await;
    let (turns, _) = server
        .handle
        .on_server(|server| server.restart_stops())
        .await;
    assert_eq!(turns, Vec::<String>::new());

    prompt(&mut client, connection, "running").await;
    client
        .wait_until(|client| {
            matches!(client.thread(connection).entries().last(),
                Some(Entry::ToolCall(call)) if call.is_running())
        })
        .await;
    assert_eq!(
        status(&client, connection, request.id),
        SecretStatus::Pending
    );
    eventually("it's held while the agent works", is_held).await;
    client.ok(Request::Shutdown).await;
    server.handle.stopped().await;

    let server = TestServer::start_with_agent(server.data_dir, server.project_dir, command)
        .expect("the server starts again");
    let mut client = server.connect().await;
    client.ok(Request::SubscribeSession).await;
    client.subscribe_thread(connection).await;
    client
        .wait_until(|client| {
            client.thread(connection).entries().iter().any(|entry| {
                matches!(entry, Entry::UserMessage(text)
                    if text.starts_with("Continue where you left off"))
            })
        })
        .await;
    assert_eq!(
        status(&client, connection, request.id),
        SecretStatus::Pending
    );
}
