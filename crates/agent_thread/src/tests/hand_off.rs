//! Tests of pausing a thread and handing its agent to a new thread, as another server does.

use super::*;

/// Pauses the thread, hands its agent to a new thread as another server would, and
/// drops the old one.
pub(super) async fn hand_to_new_thread(mut old: TestThread) -> TestThread {
    pause(&mut old).await;
    hand_paused_to_new_thread(old)
}

async fn pause(old: &mut TestThread) {
    old.update(|thread| assert!(thread.pause(), "pausing starts"));
    old.wait_until(|thread| thread.wire.as_ref().is_some_and(Wire::is_paused))
        .await;
    assert!(
        old.events
            .iter()
            .any(|event| matches!(event, AgentThreadEvent::Paused))
    );
}

fn hand_paused_to_new_thread(mut old: TestThread) -> TestThread {
    let handed_off = old.thread.hand_off().expect("the thread can be handed off");
    old.thread.release();
    // As the snapshot crosses to the other server.
    let snapshot: AgentSnapshot =
        serde_json::from_str(&serde_json::to_string(&handed_off.snapshot).unwrap()).unwrap();
    drop(old);
    TestThread::new(
        AgentThread::adopt(
            tokio::runtime::Handle::current(),
            snapshot,
            handed_off.stdin,
            handed_off.stdout,
            handed_off.stderr,
            None,
            None,
        )
        .expect("the agent is adopted"),
    )
}

/// A turn streaming when its agent is handed off goes on and ends on the new connection.
#[tokio::test(flavor = "multi_thread")]
async fn hands_off_a_turn_in_progress() {
    let Some(mut command) = mock_agent(&[]) else {
        return;
    };
    let closed_dir = tempfile::tempdir().expect("temp dir");
    let closed_file = closed_dir.path().join("closed");
    command.env.insert(
        "MOCK_CLOSED_FILE".into(),
        closed_file.to_string_lossy().into_owned(),
    );
    let mut thread = start(command, None);
    thread
        .wait_until(|thread| thread.status() == &ConnectionStatus::Ready)
        .await;
    thread.update(|thread| thread.send("slow".into()));
    thread
        .wait_until(|thread| agent_text(thread).contains("One"))
        .await;
    assert!(thread.thread.can_hand_off());

    let mut thread = hand_to_new_thread(thread).await;
    assert!(thread.thread.is_working(), "the turn goes on");
    thread.wait_until(|thread| !thread.is_working()).await;
    assert!(
        thread
            .events
            .iter()
            .any(|event| matches!(event, AgentThreadEvent::WorkingChanged(true)))
    );
    assert_eq!(agent_text(&thread.thread), "One two three four five");
    assert_eq!(
        thread.thread.last_stop_reason(),
        Some(&acp::StopReason::EndTurn)
    );

    // The new connection works like any other.
    thread.update(|thread| thread.send("hello".into()));
    thread.wait_until(|thread| !thread.is_working()).await;
    assert!(agent_text(&thread.thread).ends_with("Echo: hello"));
    // The thread that handed the agent off left its session open.
    assert_eq!(
        std::fs::read_to_string(&closed_file).unwrap_or_default(),
        ""
    );
}

/// An agent on v2 is handed off with what's in flight on v2: the turn streaming goes on,
/// and ends at its `idle`, on the new connection.
#[tokio::test(flavor = "multi_thread")]
async fn hands_off_a_v2_turn_in_progress() {
    let Some(command) = v2_mock_agent(&[]) else {
        return;
    };
    let mut thread = start(command, None);
    thread
        .wait_until(|thread| thread.status() == &ConnectionStatus::Ready)
        .await;
    thread.update(|thread| thread.send("slow".into()));
    thread
        .wait_until(|thread| agent_text(thread).contains("One"))
        .await;
    assert!(thread.thread.can_hand_off());

    let mut thread = hand_to_new_thread(thread).await;
    assert!(thread.thread.is_working(), "the turn goes on");
    thread.wait_until(|thread| !thread.is_working()).await;
    assert!(thread.thread.is_v2());
    assert_eq!(agent_text(&thread.thread), "One two three four five");
    assert_eq!(
        thread.thread.last_stop_reason(),
        Some(&acp::StopReason::EndTurn)
    );
    thread.update(|thread| thread.send("hello".into()));
    thread.wait_until(|thread| !thread.is_working()).await;
    assert!(agent_text(&thread.thread).ends_with("Echo: hello"));
    assert_eq!(user_messages(&thread.thread), ["slow", "hello"]);
}

/// Word that a tool call is still at work, sent just as the connection paused, doesn't keep
/// the agent from being handed over: the new server gets the call again and says so itself.
#[tokio::test(flavor = "multi_thread")]
async fn hands_off_with_progress_not_sent_yet() {
    let Some(command) = mock_agent(&[]) else {
        return;
    };
    let mut thread = start(command, None);
    thread
        .wait_until(|thread| thread.status() == &ConnectionStatus::Ready)
        .await;
    thread.update(|thread| thread.send("slow".into()));
    thread
        .wait_until(|thread| agent_text(thread).contains("One"))
        .await;
    pause(&mut thread).await;
    let progress: acp::MessageMcpNotification = serde_json::from_value(serde_json::json!({
        "serverId": "agentz",
        "requestId": "mcp-1",
        "method": "notifications/progress",
        "params": {"progressToken": 1, "progress": 1},
    }))
    .unwrap();
    thread
        .thread
        .session
        .as_ref()
        .unwrap()
        .connection
        .send_notification(progress)
        .unwrap();
    // It reaches the paused pipe.
    tokio::time::sleep(Duration::from_millis(200)).await;

    let mut thread = hand_paused_to_new_thread(thread);
    thread.wait_until(|thread| !thread.is_working()).await;
    assert_eq!(agent_text(&thread.thread), "One two three four five");
}

/// A permission request the agent waits on is asked again on the new connection, which
/// answers it.
#[tokio::test(flavor = "multi_thread")]
async fn hands_off_a_waiting_permission_request() {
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

    let mut thread = hand_to_new_thread(thread).await;
    thread
        .wait_until(|thread| !thread.state.permission_requests.is_empty())
        .await;
    assert_eq!(thread.thread.state.permission_requests.len(), 1);
    thread.update(|thread| {
        thread.respond_to_permission(
            &acp::ToolCallId::new("call-2"),
            acp::PermissionOptionId::new("allow"),
        )
    });
    thread.wait_until(|thread| !thread.is_working()).await;
    assert!(
        agent_text(&thread.thread).ends_with("(chose allow)"),
        "{:?} {:?} {:?}",
        thread.thread.entries(),
        thread.thread.turn_error(),
        thread.thread.status()
    );
}

/// A request the user was shown stays theirs on the new connection, though the server would
/// allow it by itself now: the setting was off, or the mode another, as it came.
#[tokio::test(flavor = "multi_thread")]
async fn a_request_shown_before_a_hand_off_stays_the_users() {
    let Some(command) = mock_agent(&[]) else {
        return;
    };
    let mut thread = start(command, None);
    thread
        .wait_until(|thread| thread.status() == &ConnectionStatus::Ready)
        .await;
    thread.update(|thread| {
        thread.set_config_option(
            acp::SessionConfigId::new("mode"),
            acp::SessionConfigOptionValue::value_id("agent-full-access"),
        );
        thread.send("run-tests".into());
    });
    thread
        .wait_until(|thread| {
            !thread.state.permission_requests.is_empty()
                && thread.confirmed_mode.as_deref() == Some("agent-full-access")
        })
        .await;

    let mut thread = hand_to_new_thread(thread).await;
    thread.update(|thread| thread.set_approves_in_bypass(true));
    let is_asked = |thread: &AgentThread| !thread.state.permission_requests.is_empty();
    thread
        .wait_until(|thread| is_asked(thread) || !thread.is_working())
        .await;
    assert!(is_asked(&thread.thread), "the request was allowed");
    // The next one is allowed.
    thread.update(|thread| thread.cancel());
    thread.wait_until(|thread| !thread.is_working()).await;
    thread.update(|thread| thread.send("run-tests".into()));
    thread
        .wait_until(|thread| is_asked(thread) || !thread.is_working())
        .await;
    assert!(!is_asked(&thread.thread));
}

/// The notices shown go along, and the next one doesn't take the id of one of them, by which
/// they're dismissed.
#[tokio::test(flavor = "multi_thread")]
async fn notices_keep_their_own_ids_after_a_hand_off() {
    let Some(command) = mock_agent(&[]) else {
        return;
    };
    let mut thread = start(command, None);
    thread
        .wait_until(|thread| thread.status() == &ConnectionStatus::Ready)
        .await;
    thread.update(|thread| thread.send("notice".into()));
    thread.wait_until(|thread| !thread.is_working()).await;
    let shown = thread.thread.notices().len();
    assert!(shown > 0);

    let mut thread = hand_to_new_thread(thread).await;
    thread
        .wait_until(|thread| thread.status() == &ConnectionStatus::Ready)
        .await;
    thread.update(|thread| thread.send("notice".into()));
    thread.wait_until(|thread| !thread.is_working()).await;
    let ids: HashSet<u64> = thread
        .thread
        .notices()
        .iter()
        .map(|notice| notice.id)
        .collect();
    assert_eq!(ids.len(), 2 * shown);
}

/// The wait of a call for a sign-in stays with the server that held it: its card holds nothing
/// in the new one, which gets the call again and asks on one card, not two.
#[tokio::test(flavor = "multi_thread")]
async fn a_sign_in_a_call_waits_for_is_asked_once_after_a_hand_off() {
    let Some(command) = mock_agent(&[]) else {
        return;
    };
    let ask = |thread: &mut AgentThread, call: &str| {
        thread.add_mcp_sign_in_card(
            "linear",
            "https://mcp.linear.app/mcp".into(),
            String::new(),
            Some(call.into()),
            true,
        )
    };
    let mut thread = start(command, None);
    thread
        .wait_until(|thread| thread.status() == &ConnectionStatus::Ready)
        .await;
    thread.update(|thread| {
        thread.send("slow".into());
        ask(thread, "sign-in-1-1");
    });
    thread
        .wait_until(|thread| agent_text(thread).contains("One"))
        .await;

    let mut thread = hand_to_new_thread(thread).await;
    let card = thread.thread.state.mcp_sign_in_cards[0].clone();
    assert!(!card.waiting && card.notify_on_sign_in);
    thread.update(|thread| ask(thread, "sign-in-2-1"));
    let cards = &thread.thread.state.mcp_sign_in_cards;
    assert_eq!(cards.len(), 1);
    assert!(cards[0].waiting);
}

/// A pause that's called off loses nothing.
#[tokio::test(flavor = "multi_thread")]
async fn resumes_after_a_pause() {
    let Some(command) = mock_agent(&[]) else {
        return;
    };
    let mut thread = start(command, None);
    thread
        .wait_until(|thread| thread.status() == &ConnectionStatus::Ready)
        .await;
    thread.update(|thread| thread.send("slow".into()));
    thread
        .wait_until(|thread| agent_text(thread).contains("One"))
        .await;
    thread.update(|thread| assert!(thread.pause()));
    thread
        .wait_until(|thread| thread.wire.as_ref().is_some_and(Wire::is_paused))
        .await;
    thread.update(AgentThread::resume);
    assert!(!thread.thread.is_paused());
    thread.wait_until(|thread| !thread.is_working()).await;
    assert_eq!(agent_text(&thread.thread), "One two three four five");
}

/// Antigravity's synthetic YOLO and prompt steering survive a server handoff, so permission
/// requests keep auto-approving and switching YOLO doesn't fail with "Unknown mode: yolo".
#[tokio::test(flavor = "multi_thread")]
async fn hands_off_antigravity_synthetic_yolo_and_steering() {
    let Some(mut command) = mock_agent(&[]) else {
        return;
    };
    command
        .env
        .insert("MOCK_ANTIGRAVITY".into(), "1.5.2".into());
    let mut thread = start(command, None);
    thread
        .wait_until(|thread| thread.status() == &ConnectionStatus::Ready)
        .await;
    thread.update(|thread| thread.set_mode(acp::SessionModeId::new("yolo")));
    thread.update(|thread| thread.send("mode".into()));
    thread.wait_until(|thread| !thread.is_working()).await;
    assert!(thread.thread.synthesizes_yolo);
    assert!(thread.thread.synthetic_yolo);
    assert!(thread.thread.steers_with_prompts);

    let mut thread = hand_to_new_thread(thread).await;
    assert!(thread.thread.synthesizes_yolo);
    assert!(thread.thread.synthetic_yolo);
    assert!(thread.thread.steers_with_prompts);

    // Permissions keep auto-approving without asking the user.
    thread.update(|thread| thread.send("permission".into()));
    thread.wait_until(|thread| !thread.is_working()).await;
    assert!(agent_text(&thread.thread).ends_with(" (chose allow)"));
    assert!(thread.thread.state.permission_requests.is_empty());

    // Re-selecting YOLO translates to `default` instead of sending `yolo` to `agy acp`.
    thread.update(|thread| {
        thread.set_config_option(
            acp::SessionConfigId::new("mode"),
            acp::SessionConfigOptionValue::value_id("yolo"),
        )
    });
    thread.update(|thread| thread.send("mode".into()));
    thread.wait_until(|thread| !thread.is_working()).await;
    assert!(agent_text(&thread.thread).ends_with("Mode: default"));
    assert!(thread.thread.synthetic_yolo);
}

/// Steering into an Antigravity turn that was handed off mid-turn still moves the message out
/// of `steering_messages` as soon as the agent takes it in (answering the adopted prompt).
#[tokio::test(flavor = "multi_thread")]
async fn steers_into_an_antigravity_turn_handed_off_mid_turn() {
    let Some(mut command) = mock_agent(&[]) else {
        return;
    };
    command
        .env
        .insert("MOCK_ANTIGRAVITY".into(), "1.5.2".into());
    let mut thread = start(command, None);
    thread
        .wait_until(|thread| thread.status() == &ConnectionStatus::Ready)
        .await;
    thread.update(|thread| thread.send("running".into()));
    let running = acp::ToolCallId::new("running-1");
    thread
        .wait_until(|thread| {
            thread
                .entries()
                .iter()
                .any(|entry| matches!(entry, Entry::ToolCall(call) if call.id == running))
        })
        .await;

    let mut thread = hand_to_new_thread(thread).await;
    thread
        .wait_until(|thread| thread.status() == &ConnectionStatus::Ready)
        .await;
    assert!(thread.thread.is_working());
    assert!(thread.thread.steers_with_prompts);

    thread.update(|thread| {
        thread.show_steering(agentz_protocol::thread::QueuedMessage {
            id: 1,
            prompt: agentz_protocol::PromptPart::text("running"),
            message_id: None,
        });
        thread.steer(1, "running".into());
    });
    // The steered message must move into the thread while the new turn is still running,
    // not stay stuck in `steering_messages` until the whole turn ends.
    thread
        .wait_until(|thread| user_messages(thread) == ["running", "running"])
        .await;
    assert!(thread.thread.state.steering_messages.is_empty());
    assert!(thread.thread.is_working());

    thread.update(|thread| {
        thread.show_steering(agentz_protocol::thread::QueuedMessage {
            id: 2,
            prompt: agentz_protocol::PromptPart::text("hello"),
            message_id: None,
        });
        thread.steer(2, "hello".into());
    });
    thread
        .wait_until(|thread| {
            !thread.is_working() && last_agent_message(thread).as_deref() == Some("Echo: hello")
        })
        .await;
    assert!(thread.thread.state.steering_messages.is_empty());
}

/// Started again after a handoff, an agent still gets its whole environment: its account's key,
/// its tool credential and the user's secrets, of which clients never see anything.
#[tokio::test(flavor = "multi_thread")]
async fn a_handed_off_agent_starts_again_with_its_environment() {
    const TOKEN: &str = agentz_protocol::TOOL_TOKEN_VARIABLE;
    const ACCOUNT_KEY: &str = "sk-secret";
    const SECRET: &str = "helper-secret-0123456789";
    let is_shown = |thread: &TestThread| {
        let view = serde_json::to_string(&thread.thread.view).expect("JSON");
        [SECRET, ACCOUNT_KEY, "the-token"]
            .iter()
            .any(|secret| view.contains(secret))
    };
    // The agent started again loads its session.
    let folder = tempfile::tempdir().expect("temp dir");
    let history = folder.path().join("history.json");
    let Some(mut command) = mock_agent(&[history.to_string_lossy().into_owned()]) else {
        return;
    };
    command.env.insert(TOKEN.into(), "the-token".into());
    command
        .env
        .insert("MOCK_API_KEY".into(), ACCOUNT_KEY.into());
    command.env.insert("HELPER_TOKEN".into(), SECRET.into());
    let mut thread = start(command.clone(), None);
    thread
        .wait_until(|thread| thread.status() == &ConnectionStatus::Ready)
        .await;
    assert!(!is_shown(&thread));
    thread.update(|thread| thread.send("hello".into()));
    thread
        .wait_until(|thread| {
            !thread.is_working() && last_agent_message(thread).as_deref() == Some("Echo: hello")
        })
        .await;
    let mut thread = hand_to_new_thread(thread).await;
    thread
        .wait_until(|thread| thread.status() == &ConnectionStatus::Ready)
        .await;
    let first = thread.thread.agent_pid();
    assert!(!is_shown(&thread));

    thread.update(|thread| thread.reload());
    thread
        .wait_until(|thread| {
            thread.status() == &ConnectionStatus::Ready && thread.agent_pid() != first
        })
        .await;
    assert_eq!(thread.thread.command(), Some(&command));
    for (name, value) in [
        (TOKEN, "the-token"),
        ("MOCK_API_KEY", ACCOUNT_KEY),
        ("HELPER_TOKEN", SECRET),
    ] {
        let answer = format!("Variable: {} characters", value.len());
        thread.update(|thread| thread.send(format!("variable {name}")));
        thread
            .wait_until(|thread| {
                !thread.is_working() && last_agent_message(thread).as_deref() == Some(&*answer)
            })
            .await;
    }
    assert!(!is_shown(&thread));
}

/// A turn a message was steered into, which carries it on under the message's prompt, is handed
/// off as any turn, and ends on the new connection.
#[tokio::test(flavor = "multi_thread")]
async fn hands_off_a_turn_carried_on_under_a_steered_message() {
    let Some(command) = antigravity_mock_agent("1.5.2") else {
        return;
    };
    let mut thread = start(command, None);
    thread
        .wait_until(|thread| thread.status() == &ConnectionStatus::Ready)
        .await;
    thread.update(|thread| thread.send("running".into()));
    thread
        .wait_until(|thread| {
            matches!(thread.entries().last(), Some(Entry::ToolCall(call)) if call.is_running())
        })
        .await;
    thread.update(|thread| thread.steer(1, "slow".into()));
    thread
        .wait_until(|thread| thread.works_on_its_own() && agent_text(thread).contains("One"))
        .await;
    assert!(thread.thread.can_hand_off());

    let mut thread = hand_to_new_thread(thread).await;
    assert!(thread.thread.is_working(), "the turn goes on");
    thread.wait_until(|thread| !thread.is_working()).await;
    assert_eq!(agent_text(&thread.thread), "One two three four five");
    assert_eq!(user_messages(&thread.thread), ["running", "slow"]);
    assert_eq!(
        thread.thread.last_stop_reason(),
        Some(&acp::StopReason::EndTurn)
    );
}

/// An agent on v2 that works by itself, with no prompt in flight, is handed off too, and goes on
/// until it's idle.
#[tokio::test(flavor = "multi_thread")]
async fn hands_off_a_v2_agent_that_works_on_its_own() {
    let Some(command) = v2_mock_agent(&[]) else {
        return;
    };
    let mut thread = start(command, None);
    thread
        .wait_until(|thread| thread.status() == &ConnectionStatus::Ready)
        .await;
    thread.update(|thread| thread.send("background-task 0.3".into()));
    thread
        .wait_until(|thread| {
            thread.works_on_its_own() && !thread.is_quiet_work() && thread.prompts_sent == 1
        })
        .await;
    assert!(thread.thread.can_hand_off());
    let mut thread = hand_to_new_thread(thread).await;
    assert!(thread.thread.is_working(), "it goes on");
    thread.wait_until(|thread| !thread.is_working()).await;
    assert_eq!(
        last_agent_message(&thread.thread).as_deref(),
        Some("The command finished.")
    );
}

/// The message that waits for Retry is handed over with the thread.
#[tokio::test(flavor = "multi_thread")]
async fn a_failed_message_is_retried_after_a_hand_off() {
    let Some(command) = mock_agent(&[]) else {
        return;
    };
    let mut thread = start(command, None);
    thread
        .wait_until(|thread| thread.status() == &ConnectionStatus::Ready)
        .await;
    thread.update(|thread| thread.send("network-error".into()));
    thread
        .wait_until(|thread| thread.failed_message().is_some() && !thread.is_working())
        .await;
    let mut thread = hand_to_new_thread(thread).await;
    thread
        .wait_until(|thread| thread.status() == &ConnectionStatus::Ready)
        .await;
    thread.update(AgentThread::retry_message);
    thread
        .wait_until(|thread| {
            !thread.is_working()
                && last_agent_message(thread).as_deref() == Some("Echo: network-error")
        })
        .await;
    assert_eq!(user_messages(&thread.thread), ["network-error"]);
}

/// When the agent handed over stops too, Retry starts it again with the command that came with it,
/// and sends the message that did: either alone would leave the message unsent.
#[tokio::test(flavor = "multi_thread")]
async fn a_failed_message_is_retried_on_a_handed_off_agent_that_stopped() {
    // The agent started again loads its session.
    let folder = tempfile::tempdir().expect("temp dir");
    let history = folder.path().join("history.json");
    let Some(command) = mock_agent(&[history.to_string_lossy().into_owned()]) else {
        return;
    };
    let mut thread = start(command, None);
    let is_ready = |thread: &AgentThread| thread.status() == &ConnectionStatus::Ready;
    thread.wait_until(is_ready).await;
    thread.update(|thread| thread.send("hello".into()));
    thread
        .wait_until(|thread| !thread.is_working() && last_agent_message(thread).is_some())
        .await;
    thread.update(|thread| thread.send("network-error".into()));
    let has_failed_message =
        |thread: &AgentThread| thread.failed_message().is_some() && !thread.is_working();
    thread.wait_until(has_failed_message).await;

    let mut thread = hand_to_new_thread(thread).await;
    thread.wait_until(is_ready).await;
    let pid = thread.thread.agent_pid().expect("its agent runs");
    // SAFETY: only ends the test's own agent.
    unsafe { libc::kill(pid as libc::pid_t, libc::SIGKILL) };
    thread.wait_until(AgentThread::has_failed).await;
    assert!(has_failed_message(&thread.thread));
    thread.update(AgentThread::retry_message);
    // The mock's connection is lost once for each of its processes.
    thread
        .wait_until(|thread| is_ready(thread) && has_failed_message(thread))
        .await;
    assert_ne!(thread.thread.agent_pid(), Some(pid));
    thread.update(AgentThread::retry_message);
    thread
        .wait_until(|thread| {
            !thread.is_working()
                && last_agent_message(thread).as_deref() == Some("Echo: network-error")
        })
        .await;
    assert_eq!(user_messages(&thread.thread), ["hello", "network-error"]);
}
