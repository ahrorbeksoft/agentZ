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
