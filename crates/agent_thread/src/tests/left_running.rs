//! What an agent left running, in sessions of its own as Claude Code runs commands, ends with
//! it: real processes on Linux, where every one can be read (macOS hides the shell's).

use super::*;

/// The mock leaves `command` running and says its process's id.
async fn leave_running(thread: &mut TestThread, command: &str) -> u32 {
    let replies = agent_text(&thread.thread).len();
    thread.update(|thread| thread.send(format!("leave-running {command}")));
    thread
        .wait_until(|thread| !thread.is_working() && agent_text(thread).len() > replies)
        .await;
    agent_text(&thread.thread)[replies..]
        .trim_start_matches("Left running: ")
        .trim_end_matches('.')
        .parse()
        .expect("the process's id")
}

/// Whether the process runs: one that ended but that nobody waited for doesn't.
fn runs(pid: u32) -> bool {
    std::fs::read_to_string(format!("/proc/{pid}/stat")).is_ok_and(|stat| {
        stat.rsplit_once(')')
            .is_some_and(|(_, fields)| !fields.trim_start().starts_with(['Z', 'X']))
    })
}

async fn until_ended(pids: &[u32]) {
    let deadline = std::time::Instant::now() + Duration::from_secs(20);
    while pids.iter().any(|pid| runs(*pid)) {
        assert!(
            std::time::Instant::now() < deadline,
            "still running: {:?}",
            pids.iter().filter(|pid| runs(**pid)).collect::<Vec<_>>()
        );
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

async fn start_ready() -> Option<TestThread> {
    let mut thread = start(mock_agent(&[])?, None);
    thread
        .wait_until(|thread| thread.status() == &ConnectionStatus::Ready)
        .await;
    Some(thread)
}

/// Long enough for a pass over an ended agent's processes to have come.
const PAST_THE_PASS: Duration = Duration::from_secs(3);

/// Commands an agent left end with its thread, one that ignores SIGTERM too, while another
/// agent's go on, and so does what it started with a clean environment to outlive it.
#[tokio::test(flavor = "multi_thread")]
async fn what_an_agent_left_running_ends_with_it() {
    let Some(mut thread) = start_ready().await else {
        return;
    };
    let mut other = start_ready().await.expect("another agent");
    let command = leave_running(&mut thread, "exec sleep 600").await;
    let stubborn =
        leave_running(&mut thread, "trap '' TERM HUP; while :; do sleep 0.2; done").await;
    let outlives = leave_running(&mut thread, "exec env -u AGENTZ_AGENT_LAUNCH sleep 600").await;
    let others = leave_running(&mut other, "exec sleep 600").await;
    assert!(thread.thread.started(command));
    assert!(!thread.thread.started(others));
    assert!([command, stubborn, outlives, others].into_iter().all(runs));

    drop(thread);
    until_ended(&[command, stubborn]).await;
    assert!(runs(others), "another agent's");
    assert!(runs(outlives), "started without the agent's mark");

    drop(other);
    until_ended(&[others]).await;
    // SAFETY: ends the process this test started.
    unsafe { libc::kill(outlives as libc::pid_t, libc::SIGKILL) };
}

/// An agent that crashed leaves nothing either, though its thread stays.
#[tokio::test(flavor = "multi_thread")]
async fn what_a_crashed_agent_left_running_ends() {
    let Some(mut command) = mock_agent(&[]) else {
        return;
    };
    let folder = tempfile::tempdir().expect("temp dir");
    command.env.insert(
        "MOCK_CRASH_FILE".into(),
        folder.path().join("crashed").to_string_lossy().into_owned(),
    );
    let mut thread = start(command, None);
    thread
        .wait_until(|thread| thread.status() == &ConnectionStatus::Ready)
        .await;
    let left = leave_running(&mut thread, "exec sleep 600").await;
    thread.update(|thread| thread.send("crash".into()));
    thread
        .wait_until(|thread| matches!(thread.status(), ConnectionStatus::Failed(_)))
        .await;
    until_ended(&[left]).await;
}

/// An agent handed to another server goes on, and so does what it left running, until its
/// thread there ends.
#[tokio::test(flavor = "multi_thread")]
async fn what_a_handed_off_agent_left_running_goes_on() {
    let Some(mut thread) = start_ready().await else {
        return;
    };
    let left = leave_running(&mut thread, "exec sleep 600").await;
    let mut adopted = super::hand_off::hand_to_new_thread(thread).await;
    adopted
        .wait_until(|thread| thread.status() == &ConnectionStatus::Ready)
        .await;
    tokio::time::sleep(PAST_THE_PASS).await;
    assert!(runs(left));
    assert!(adopted.thread.started(left));
    assert!(adopted.thread.left_commands_running());

    drop(adopted);
    until_ended(&[left]).await;
}

/// An agent's own helpers, started before its first message, aren't work it left; a command of
/// a turn is, for as long as it runs. A restart ended what's in the agent's own group already
/// before agentZ ended what agents leave, such as an MCP server that was late to start.
#[tokio::test(flavor = "multi_thread")]
async fn an_agent_with_a_command_running_is_told_from_an_idle_one() {
    let Some(mut command) = mock_agent(&[]) else {
        return;
    };
    let folder = tempfile::tempdir().expect("temp dir");
    let helper = folder.path().join("helper");
    command.env.insert(
        "MOCK_CHILD_PID_FILE".into(),
        helper.to_string_lossy().into_owned(),
    );
    let mut thread = start(command, None);
    thread
        .wait_until(|thread| thread.status() == &ConnectionStatus::Ready)
        .await;
    // Processes' starts are told apart to a hundredth of a second.
    tokio::time::sleep(Duration::from_millis(50)).await;
    thread.update(|thread| thread.send("hello".into()));
    thread.wait_until(|thread| !thread.is_working()).await;
    let helper: u32 = std::fs::read_to_string(&helper)
        .expect("the helper's id")
        .parse()
        .expect("an id");
    assert!(runs(helper));
    assert!(!thread.thread.left_commands_running());

    let left = leave_running(&mut thread, "exec sleep 600").await;
    assert!(thread.thread.left_commands_running());
    assert!(thread.thread.restart_ends_commands());
    // SAFETY: ends the process this test had the agent start.
    unsafe { libc::kill(left as libc::pid_t, libc::SIGKILL) };
    until_ended(&[left]).await;
    assert!(!thread.thread.left_commands_running());

    // As if the helper had started after the first message.
    thread.thread.first_prompt_at = Some(0);
    assert!(thread.thread.left_commands_running());
    assert!(!thread.thread.restart_ends_commands());
}
