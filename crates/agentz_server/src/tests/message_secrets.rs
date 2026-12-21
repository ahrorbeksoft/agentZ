//! A secret the user adds to a message (`design/upstream-features`, topic 5 A): the value goes
//! to a private file of the thread, the agent is told its name and file, and the value is
//! searched for where it must never be.

use agentz_protocol::thread::{SECRET_NOT_STORED, SecretValue};

use super::*;

const VALUE: &str = "sk-proj-4f9a1c0d7e3b2a8f6c5d";

#[tokio::test(flavor = "multi_thread")]
async fn a_secret_added_to_a_message_reaches_the_agent_as_its_file() {
    let Some(server) = TestServer::start() else {
        return;
    };
    let mut client = server.connect().await;
    client.ok(Request::SubscribeSession).await;
    let thread_id = client.create_thread(&server).await;
    let connection = ConnectionId::Thread(thread_id);
    client.subscribe_thread(connection).await;

    let Response::SecretFile { path } = client
        .ok(Request::SaveMessageSecret {
            connection,
            value: SecretValue::new(format!(" {VALUE}\n")),
        })
        .await
    else {
        panic!("no file");
    };
    assert!(path.starts_with(server.data_dir.path().join("secrets/files")));
    assert_eq!(std::fs::read_to_string(&path).expect("the file"), VALUE);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        let mode = std::fs::metadata(&path)
            .expect("there")
            .permissions()
            .mode();
        assert_eq!(mode & 0o777, 0o600);
    }
    // An empty one isn't saved, and only a thread has files.
    let empty = client
        .request(Request::SaveMessageSecret {
            connection,
            value: SecretValue::new("  ".into()),
        })
        .await
        .expect_err("empty");
    assert!(empty.message.contains(SECRET_NOT_STORED));

    client
        .ok(Request::Prompt {
            connection,
            prompt: vec![
                PromptPart::Text("Deploy with ".into()),
                PromptPart::Secret {
                    name: "OPENAI_API_KEY".into(),
                    path: path.clone(),
                },
                PromptPart::Text(" set".into()),
            ],
            message_id: None,
        })
        .await;
    client
        .wait_until(|client| {
            let thread = client.thread(connection);
            !thread.is_working()
                && thread
                    .entries()
                    .iter()
                    .any(|entry| matches!(entry, Entry::AgentMessage(_)))
        })
        .await;
    let entries = client.thread(connection).entries().to_vec();
    let Some(Entry::UserMessage(sent)) = entries
        .iter()
        .find(|entry| matches!(entry, Entry::UserMessage(_)))
    else {
        panic!("no message: {entries:?}");
    };
    // The conversation names it with its link, which draws as its chip.
    assert_eq!(
        sent.to_string(),
        format!(
            "Deploy with [@OPENAI_API_KEY]({}) set",
            agentz_protocol::secret_uri("OPENAI_API_KEY", &path)
        )
    );
    // The agent reads its name and file.
    let Some(Entry::AgentMessage(answer)) = entries
        .iter()
        .find(|entry| matches!(entry, Entry::AgentMessage(_)))
    else {
        panic!("no answer");
    };
    assert!(
        answer.to_string().starts_with(&format!(
            "Echo: Deploy with {} set",
            agentz_protocol::secret_reference("OPENAI_API_KEY", &path)
        )),
        "{answer}"
    );
    // A title made from the message names the secret, not its file.
    let title = client
        .project_thread(thread_id)
        .map(|thread| thread.title.clone())
        .unwrap_or_default();
    assert!(!title.contains("saved in"), "{title}");

    // Nowhere else: not in what the app was sent, the thread's record, or anything kept.
    let sent = serde_json::to_string(client.thread(connection)).expect("JSON");
    assert!(!sent.contains(VALUE));
    let transcript = server
        .data_dir
        .path()
        .join(format!("transcripts/{}.json", thread_id.0));
    let deadline = Instant::now() + Duration::from_secs(20);
    while !std::fs::read_to_string(&transcript).is_ok_and(|kept| kept.contains("OPENAI_API_KEY")) {
        assert!(Instant::now() < deadline, "the transcript wasn't saved");
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    assert_eq!(
        files_holding(server.data_dir.path(), VALUE),
        Vec::<PathBuf>::new()
    );

    // Archiving the thread deletes its file.
    client.ok(Request::ArchiveThread(thread_id)).await;
    let deadline = Instant::now() + Duration::from_secs(10);
    while path.exists() {
        assert!(Instant::now() < deadline, "the file is still there");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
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
