//! The instructions a session's first prompt brings: unseen in the conversation and in what
//! the agent replays, and kept with the transcript so a loaded session isn't told again.

use super::*;

#[tokio::test(flavor = "multi_thread")]
async fn instructions_go_with_a_sessions_first_prompt() {
    let history_dir = tempfile::tempdir().expect("temp dir");
    let history_file = history_dir
        .path()
        .join("history.json")
        .to_string_lossy()
        .into_owned();
    let Some(command) = mock_agent(&[history_file]) else {
        return;
    };
    let instructions = "Use agentz_subthread_start for subthreads.".to_string();
    let mut first = start(command.clone(), None);
    first.update(|thread| thread.set_instructions(Some(instructions.clone())));
    first
        .wait_until(|thread| thread.status() == &ConnectionStatus::Ready)
        .await;
    first.update(|thread| thread.send("hello".into()));
    first
        .wait_until(|thread| !thread.is_working() && thread.entries().len() >= 3)
        .await;
    first.update(|thread| thread.send("instructions".into()));
    first
        .wait_until(|thread| {
            !thread.is_working()
                && last_agent_message(thread).as_deref() == Some("Instructions: other none")
        })
        .await;
    assert_eq!(user_messages(&first.thread), ["hello", "instructions"]);
    let transcript = Transcript::from(first.thread.transcript().expect("a transcript"));
    assert_eq!(
        transcript.instructions,
        Some(DeliveredInstructions {
            session: "session-1".into(),
            text: instructions.clone(),
        })
    );

    // What the agent replays of them is dropped.
    let mut replayed = start(command.clone(), Some(acp::SessionId::new("session-1")));
    replayed
        .wait_until(|thread| thread.status() == &ConnectionStatus::Ready)
        .await;
    assert_eq!(user_messages(&replayed.thread), ["hello", "instructions"]);

    // The loaded session has them already.
    let mut loaded = start(command, Some(acp::SessionId::new("session-1")));
    loaded.update(|thread| {
        thread.restore_transcript(transcript);
        thread.set_instructions(Some(instructions));
    });
    loaded
        .wait_until(|thread| thread.status() == &ConnectionStatus::Ready)
        .await;
    loaded.update(|thread| thread.send("instructions".into()));
    loaded
        .wait_until(|thread| {
            !thread.is_working()
                && last_agent_message(thread).as_deref() == Some("Instructions: none")
        })
        .await;
}

/// A prompt starting with an absolute path isn't a slash command: it brings them.
#[tokio::test(flavor = "multi_thread")]
async fn a_prompt_starting_with_a_path_brings_them() {
    let Some(command) = mock_agent(&[]) else {
        return;
    };
    let mut thread = start(command, None);
    thread.update(|thread| thread.set_instructions(Some("Use agentz_subthread_start.".into())));
    thread
        .wait_until(|thread| thread.status() == &ConnectionStatus::Ready)
        .await;
    thread.update(|thread| thread.send("/Users/me/foo.rs fix this".into()));
    thread
        .wait_until(|thread| !thread.is_working() && thread.entries().len() >= 3)
        .await;
    thread.update(|thread| thread.send("instructions".into()));
    thread
        .wait_until(|thread| {
            !thread.is_working()
                && last_agent_message(thread)
                    .is_some_and(|message| message.starts_with("Instructions:"))
        })
        .await;
    assert_eq!(
        last_agent_message(&thread.thread).as_deref(),
        Some("Instructions: other none")
    );
}
