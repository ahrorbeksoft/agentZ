//! Tests of turns that fail: what their records say, and Retry on an agent that stopped.

use projects::TurnFailure;

use super::*;

fn last_failure(thread: &AgentThread) -> Option<&FailedTurn> {
    thread.state.finished_turns.last()?.failure.as_ref()
}

fn failures(thread: &AgentThread) -> Vec<bool> {
    let transcript = Transcript::from(thread.transcript().expect("the conversation"));
    transcript
        .finished_turns
        .iter()
        .map(|turn| turn.failure.is_some())
        .collect()
}

/// The turn's record keeps what it failed with, the transcript included, until a Retry works.
#[tokio::test(flavor = "multi_thread")]
async fn a_failed_turn_keeps_what_went_wrong_until_a_retry_works() {
    let Some(command) = mock_agent(&[]) else {
        return;
    };
    let mut thread = start(command, None);
    thread
        .wait_until(|thread| thread.status() == &ConnectionStatus::Ready)
        .await;
    thread.update(|thread| thread.send("network-error".into()));
    thread
        .wait_until(|thread| !thread.is_working() && thread.failure().is_some())
        .await;
    assert_eq!(thread.thread.failure(), Some(TurnFailure::ConnectionLost));
    let failure = last_failure(&thread.thread).expect("the turn's failure");
    assert_eq!(failure.kind, TurnFailure::ConnectionLost);
    assert_eq!(failure.message, "API Error: Connection error.");
    assert_eq!(failures(&thread.thread), [true]);

    thread.update(AgentThread::retry_message);
    thread
        .wait_until(|thread| !thread.is_working() && thread.state.finished_turns.len() == 2)
        .await;
    assert_eq!(thread.thread.failure(), None);
    assert_eq!(failures(&thread.thread), [false, false]);
}

/// Another message in place of a Retry leaves what went wrong with the reply it cut short.
#[tokio::test(flavor = "multi_thread")]
async fn a_failure_not_retried_stays() {
    let Some(command) = mock_agent(&[]) else {
        return;
    };
    let mut thread = start(command, None);
    thread
        .wait_until(|thread| thread.status() == &ConnectionStatus::Ready)
        .await;
    thread.update(|thread| thread.send("network-error".into()));
    thread
        .wait_until(|thread| !thread.is_working() && thread.failure().is_some())
        .await;
    thread.update(|thread| thread.send("hello".into()));
    thread
        .wait_until(|thread| !thread.is_working() && thread.state.finished_turns.len() == 2)
        .await;
    assert_eq!(failures(&thread.thread), [true, false]);
}

/// A turn the user stopped didn't fail.
#[tokio::test(flavor = "multi_thread")]
async fn a_stopped_turn_is_no_failure() {
    let Some(command) = mock_agent(&[]) else {
        return;
    };
    let mut thread = start(command, None);
    thread
        .wait_until(|thread| thread.status() == &ConnectionStatus::Ready)
        .await;
    thread.update(|thread| thread.send("running".into()));
    thread.wait_until(|thread| thread.entries().len() > 1).await;
    thread.update(AgentThread::cancel);
    thread.wait_until(|thread| !thread.is_working()).await;
    assert_eq!(thread.thread.failure(), None);
    assert_eq!(last_failure(&thread.thread), None);
}

/// An agent that exits in the middle of a turn fails it as stopped, and Retry starts it again
/// with the message.
#[tokio::test(flavor = "multi_thread")]
async fn retry_starts_an_agent_that_stopped() {
    let dir = tempfile::tempdir().expect("temp dir");
    // The agent started again loads the session.
    let history = dir
        .path()
        .join("history.json")
        .to_string_lossy()
        .into_owned();
    let Some(mut command) = mock_agent(&[history]) else {
        return;
    };
    command.env.insert(
        "MOCK_CRASH_FILE".into(),
        dir.path().join("crashed").to_string_lossy().into_owned(),
    );
    let mut thread = start(command, None);
    thread
        .wait_until(|thread| thread.status() == &ConnectionStatus::Ready)
        .await;
    thread.update(|thread| thread.send("crash".into()));
    thread
        .wait_until(|thread| matches!(thread.status(), ConnectionStatus::Failed(_)))
        .await;
    assert!(!thread.thread.is_working());
    assert_eq!(thread.thread.failure(), Some(TurnFailure::AgentStopped));
    assert_eq!(
        last_failure(&thread.thread).map(|failure| failure.kind),
        Some(TurnFailure::AgentStopped)
    );

    thread.update(AgentThread::retry_message);
    thread
        .wait_until(|thread| {
            !thread.is_working()
                && last_agent_message(thread).is_some_and(|text| text.contains("Echo"))
        })
        .await;
    assert_eq!(thread.thread.failure(), None);
    assert_eq!(user_messages(&thread.thread), ["crash"]);
    assert_eq!(last_failure(&thread.thread), None);
    assert!(!failures(&thread.thread).contains(&true));
}

/// A command whose agent exits in the middle of its first turn (the mock's `crash`), and loads
/// its session when it starts again.
fn crashing_mock_agent(dir: &tempfile::TempDir) -> Option<AgentCommand> {
    let path = |name: &str| dir.path().join(name).to_string_lossy().into_owned();
    let mut command = mock_agent(&[path("history.json")])?;
    command.env.insert("MOCK_QUOTA".into(), "1".into());
    command
        .env
        .insert("MOCK_CRASH_FILE".into(), path("crashed"));
    Some(command)
}

/// Another message to an agent that stopped, in place of Retry, starts it again and gets its
/// answer. Till then nothing is asked of the agent that's gone.
#[tokio::test(flavor = "multi_thread")]
async fn a_message_starts_an_agent_that_stopped_again() {
    let dir = tempfile::tempdir().expect("temp dir");
    let Some(command) = crashing_mock_agent(&dir) else {
        return;
    };
    let mut thread = start(command, None);
    thread
        .wait_until(|thread| thread.status() == &ConnectionStatus::Ready)
        .await;
    assert!(thread.thread.offers_quota());
    thread.update(|thread| thread.send("crash".into()));
    thread.wait_until(AgentThread::has_failed).await;
    assert!(!thread.thread.offers_quota());
    thread
        .wait_until(|thread| thread.stderr_lines == ["the agent crashed"])
        .await;

    thread.update(|thread| thread.send("are you there".into()));
    assert!(thread.thread.is_working());
    thread
        .wait_until(|thread| {
            !thread.is_working()
                && last_agent_message(thread).as_deref() == Some("Echo: are you there")
        })
        .await;
    assert_eq!(user_messages(&thread.thread), ["crash", "are you there"]);
    assert_eq!(thread.thread.failed_message(), None);
    // What the old one printed isn't why the new one would fail.
    assert_eq!(thread.thread.stderr_lines, Vec::<String>::new());
}

/// An agent that can't start fails the message that waited for it, which stays in the
/// conversation, and in what's kept of it, for Retry. The next message goes with it once the
/// agent starts: the agent never saw the first.
#[tokio::test(flavor = "multi_thread")]
async fn a_message_outlives_an_agent_that_cant_start() {
    let Some(command) = mock_agent(&[]) else {
        return;
    };
    let mut thread = TestThread::new(AgentThread::start(
        tokio::runtime::Handle::current(),
        "Mock".into(),
        futures::future::ready(Err(anyhow::anyhow!("npm isn't there"))).boxed(),
        std::env::temp_dir(),
        None,
        None,
        None,
        true,
        false,
    ));
    thread.update(|thread| {
        thread.expect_transcript();
        thread.send("a long message".into());
        thread.transcript_loaded(None);
    });
    thread.wait_until(AgentThread::has_failed).await;
    let assert_unsent = |thread: &TestThread, messages: &[&str]| {
        assert!(!thread.thread.is_working());
        assert_eq!(
            thread.thread.failed_message(),
            Some(FailedMessage::TurnFailed)
        );
        assert_eq!(thread.thread.failure(), Some(TurnFailure::CouldNotStart));
        assert_eq!(user_messages(&thread.thread), messages);
        let kept = Transcript::from(thread.thread.transcript().expect("it's kept"));
        assert!(kept.last_message.is_some());
        assert_eq!(kept.entries.len(), messages.len());
    };
    assert_unsent(&thread, &["a long message"]);

    // It still can't start.
    assert!(!thread.thread.can_reload());
    thread.update(|thread| {
        thread.restart_on(futures::future::ready(Err(anyhow::anyhow!("npm isn't there"))).boxed());
        thread.send("and another".into());
    });
    thread.wait_until(AgentThread::has_failed).await;
    assert_unsent(&thread, &["a long message", "and another"]);

    thread.update(|thread| {
        thread.restart_on(ready(command));
        thread.resend_kept_message();
    });
    thread
        .wait_until(|thread| !thread.is_working() && last_agent_message(thread).is_some())
        .await;
    assert_eq!(
        last_agent_message(&thread.thread).as_deref(),
        Some("Echo: a long message\n\nand another")
    );
    assert_eq!(thread.thread.failed_message(), None);
    let kept = Transcript::from(thread.thread.transcript().expect("it's kept"));
    assert_eq!(kept.last_message, None);
}

/// A change of the agent's command, such as its account's Network exit, holds though the start
/// with it failed: the next message starts the agent with it, never as it was before.
#[tokio::test(flavor = "multi_thread")]
async fn a_changed_command_is_kept_when_its_start_fails() {
    let Some(command) = mock_agent(&[]) else {
        return;
    };
    let mut thread = start(command, None);
    let is_ready = |thread: &AgentThread| thread.status() == &ConnectionStatus::Ready;
    thread.wait_until(is_ready).await;
    thread.update(|thread| {
        let restarts = thread.restart_with(
            |mut command| {
                command.env.insert("HTTPS_PROXY".into(), "exit".into());
                command.path = "/no/such/agent".into();
                command
            },
            None,
        );
        assert!(restarts);
    });
    thread.wait_until(AgentThread::has_failed).await;
    let kept = thread.thread.command().expect("it's kept");
    assert_eq!(
        kept.env.get("HTTPS_PROXY").map(String::as_str),
        Some("exit")
    );
}

/// A message kept with the conversation while no agent had it waits for Retry when the thread
/// opens again, or goes by itself when the server says so.
#[tokio::test(flavor = "multi_thread")]
async fn a_message_kept_unsent_is_there_when_the_thread_opens_again() {
    let Some(command) = mock_agent(&[]) else {
        return;
    };
    let kept = || Transcript {
        entries: vec![Entry::UserMessage("hello".into())],
        last_message: Some(LastMessage::unsent(vec![MessagePart::Text("hello".into())])),
        ..Transcript::default()
    };
    let mut thread = start(command.clone(), None);
    thread.update(|thread| {
        thread.expect_transcript();
        thread.transcript_loaded(Some(kept()));
    });
    thread
        .wait_until(|thread| thread.status() == &ConnectionStatus::Ready)
        .await;
    assert!(!thread.thread.is_working());
    assert_eq!(
        thread.thread.failed_message(),
        Some(FailedMessage::TurnFailed)
    );
    thread.update(AgentThread::retry_message);
    thread
        .wait_until(|thread| {
            !thread.is_working() && last_agent_message(thread).as_deref() == Some("Echo: hello")
        })
        .await;

    let mut thread = start(command, None);
    thread.update(|thread| {
        thread.expect_transcript();
        thread.resend_kept_message();
        thread.transcript_loaded(Some(kept()));
    });
    thread
        .wait_until(|thread| {
            !thread.is_working() && last_agent_message(thread).as_deref() == Some("Echo: hello")
        })
        .await;
    assert_eq!(user_messages(&thread.thread), ["hello"]);
}

/// Stopped while it waits for the agent to start, a message never goes: it says so, with Retry.
/// So does one whose turn the server fails then, with the reason, which isn't the next turn's.
#[tokio::test(flavor = "multi_thread")]
async fn a_turn_ended_before_its_message_went_keeps_the_message() {
    let Some(command) = mock_agent(&[]) else {
        return;
    };
    for reason in [None, Some("The exit isn't reachable")] {
        let mut thread = start(command.clone(), None);
        thread.update(|thread| {
            thread.send("hello".into());
            match reason {
                Some(reason) => thread.fail_turn(reason.into()),
                None => thread.cancel(),
            }
        });
        assert!(!thread.thread.is_working());
        assert_eq!(
            thread.thread.failed_message(),
            Some(FailedMessage::TurnFailed)
        );
        let turn = thread.thread.state.finished_turns.last().expect("the turn");
        assert_eq!(
            turn.outcome,
            match reason {
                Some(_) => TurnOutcome::Failed,
                None => TurnOutcome::Stopped,
            }
        );
        assert_eq!(
            last_failure(&thread.thread).map(|failure| failure.message.as_str()),
            reason
        );
        thread
            .wait_until(|thread| thread.status() == &ConnectionStatus::Ready)
            .await;
        assert_eq!(agent_messages(&thread.thread), Vec::<String>::new());

        thread.update(AgentThread::retry_message);
        thread
            .wait_until(|thread| {
                !thread.is_working() && last_agent_message(thread).as_deref() == Some("Echo: hello")
            })
            .await;
        assert_eq!(user_messages(&thread.thread), ["hello"]);
        assert_eq!(last_failure(&thread.thread), None);
        assert_eq!(thread.thread.turn_error(), None);
    }

    // Another message in place of Retry leaves the one the user stopped behind.
    let mut thread = start(command, None);
    thread.update(|thread| {
        thread.send("the wrong thing".into());
        thread.cancel();
        thread.send("hello".into());
    });
    thread
        .wait_until(|thread| !thread.is_working() && last_agent_message(thread).is_some())
        .await;
    assert_eq!(
        last_agent_message(&thread.thread).as_deref(),
        Some("Echo: hello")
    );
}

/// An agent that goes away while it waits for a permission takes its question with it: nobody
/// would hear the answer.
#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn an_agent_that_stops_leaves_no_permission_to_answer() {
    let Some(command) = mock_agent(&[]) else {
        return;
    };
    let mut thread = start(command, None);
    thread
        .wait_until(|thread| thread.status() == &ConnectionStatus::Ready)
        .await;
    thread.update(|thread| thread.send("permission".into()));
    thread
        .wait_until(|thread| !thread.state.permission_requests.is_empty())
        .await;
    kill_agent(&thread);
    thread.wait_until(AgentThread::has_failed).await;
    assert!(thread.thread.state.permission_requests.is_empty());
    assert!(!thread.thread.is_pending_approval());
}

/// After a crash, a message that waits for the new session to have the thread's settings stops
/// as asked: nothing of the lost turn stands in the way.
#[tokio::test(flavor = "multi_thread")]
async fn stop_holds_back_a_message_after_a_crash() {
    let dir = tempfile::tempdir().expect("temp dir");
    let Some(mut command) = crashing_mock_agent(&dir) else {
        return;
    };
    command.env.insert("MOCK_SLOW_MODEL".into(), "1".into());
    let mut thread = start(command, None);
    thread
        .wait_until(|thread| thread.status() == &ConnectionStatus::Ready)
        .await;
    thread.update(|thread| {
        thread.set_config_option(
            acp::SessionConfigId::new("model"),
            acp::SessionConfigOptionValue::value_id("haiku".to_string()),
        );
    });
    // The agent answers a change of model late.
    thread.handle_messages_for(Duration::from_millis(600)).await;
    thread.update(|thread| thread.send("crash".into()));
    thread.wait_until(AgentThread::has_failed).await;

    thread.update(AgentThread::retry_message);
    thread
        .wait_until(|thread| thread.status() == &ConnectionStatus::Ready)
        .await;
    assert!(thread.thread.choices_run.is_some());
    let replies = agent_messages(&thread.thread);
    thread.update(AgentThread::cancel);
    assert!(!thread.thread.is_working());
    thread.handle_messages_for(Duration::from_secs(1)).await;
    assert!(thread.thread.choices_run.is_none());
    assert_eq!(agent_messages(&thread.thread), replies);
    assert_eq!(
        thread.thread.failed_message(),
        Some(FailedMessage::TurnFailed)
    );
}
