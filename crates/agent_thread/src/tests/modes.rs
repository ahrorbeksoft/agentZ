//! Tests of modes and the YOLO mode agentZ offers for Antigravity.

use super::*;

/// Waits for the turn to end with `reply`. The mock's replies end the same tool call, so
/// one can go on with the message before it.
async fn wait_for_reply(thread: &mut TestThread, reply: &str) {
    thread
        .wait_until(|thread| {
            !thread.is_working()
                && last_agent_message(thread).is_some_and(|message| message.ends_with(reply))
        })
        .await;
}

/// Sends a prompt and waits for the turn it starts to end with `reply`.
async fn finish_turn(thread: &mut TestThread, prompt: &str, reply: &str) {
    thread.update(|thread| thread.send(prompt.into()));
    wait_for_reply(thread, reply).await;
}

fn mode_option_choices(thread: &AgentThread) -> Vec<String> {
    thread
        .config_options()
        .iter()
        .filter(|option| is_mode_option(option))
        .flat_map(|option| match &option.kind {
            acp::SessionConfigKind::Select(select) => match &select.options {
                acp::SessionConfigSelectOptions::Ungrouped(options) => options
                    .iter()
                    .map(|choice| choice.value.0.to_string())
                    .collect(),
                _ => Vec::new(),
            },
            _ => Vec::new(),
        })
        .collect()
}

fn current_mode(thread: &AgentThread) -> Option<String> {
    thread
        .modes()
        .map(|modes| modes.current_mode_id.0.to_string())
}

#[test]
fn reads_antigravity_versions() {
    assert_eq!(antigravity_version("1.5.2"), Some([1, 5, 2]));
    assert_eq!(antigravity_version(" v1.5.0-beta.1 "), Some([1, 5, 0]));
    assert_eq!(
        antigravity_version("agy_acp_server_1.4.10"),
        Some([1, 4, 10])
    );
    assert_eq!(antigravity_version("1.5"), None);
    assert_eq!(antigravity_version("+1.5.0"), None);
    assert_eq!(antigravity_version("unknown"), None);
    for name in ANTIGRAVITY_AGENT_NAMES {
        let agy = |version: &str| acp::Implementation::new(name, version);
        assert!(is_antigravity(Some(&agy("1.3.0"))));
        assert!(antigravity_steers_with_prompt(Some(&agy("1.5.0"))));
        assert!(antigravity_steers_with_prompt(Some(&agy(
            "agy_acp_server_2.0.0"
        ))));
        assert!(!antigravity_steers_with_prompt(Some(&agy("1.4.9"))));
        assert!(!antigravity_steers_with_prompt(Some(&agy(
            "agy_acp_server_1.1.1"
        ))));
    }
    let mock = acp::Implementation::new("mock-agent", "1.5.0");
    assert!(!is_antigravity(Some(&mock)));
    assert!(!antigravity_steers_with_prompt(Some(&mock)));
    assert!(!antigravity_steers_with_prompt(None));
}

/// Agents write files themselves: `agy acp` sends its edits as diffs only to a client that
/// doesn't write them (t3code keeps `writeTextFile` off for it too).
#[test]
fn leaves_writing_files_to_the_agent() {
    assert!(!client_capabilities(true, false).fs.write_text_file);
}

/// `agy acp` has no YOLO mode, so agentZ offers one: the agent stays in `default`, which
/// asks before acting, and agentZ allows what it asks, but not its questions.
#[tokio::test(flavor = "multi_thread")]
async fn offers_yolo_to_antigravity() {
    let Some(command) = antigravity_mock_agent("1.5.2") else {
        return;
    };
    let mut thread = start(command, None);
    thread
        .wait_until(|thread| thread.status() == &ConnectionStatus::Ready)
        .await;
    let modes: Vec<String> = thread
        .thread
        .modes()
        .map(|modes| {
            modes
                .available_modes
                .iter()
                .map(|mode| mode.id.0.to_string())
                .collect()
        })
        .unwrap_or_default();
    assert_eq!(modes, ["default", "accept-edits", "auto", "plan", "yolo"]);
    assert_eq!(
        mode_option_choices(&thread.thread),
        ["default", "accept-edits", "auto", "plan", "yolo"]
    );

    thread.update(|thread| thread.set_mode(acp::SessionModeId::new("yolo")));
    assert!(thread.events.iter().any(|event| matches!(
        event,
        AgentThreadEvent::ModeChanged(mode) if &*mode.0 == "yolo"
    )));
    // The agent's reports of its `default` mode leave YOLO shown.
    finish_turn(&mut thread, "mode", "Mode: default").await;
    assert!(thread.thread.synthetic_yolo);
    assert_eq!(current_mode(&thread.thread).as_deref(), Some("yolo"));
    assert_eq!(
        chosen_mode(thread.thread.config_options()).as_deref(),
        Some("yolo")
    );
    assert_eq!(thread.thread.mode_name().as_deref(), Some("YOLO"));

    finish_turn(&mut thread, "permission", " (chose allow)").await;
    assert!(thread.thread.state.permission_requests.is_empty());
    // Auto-approvals by agentZ's YOLO don't record a user answer ("You allowed it once").
    let auto_approved = thread
        .thread
        .entries()
        .iter()
        .rev()
        .find_map(|entry| match entry {
            Entry::ToolCall(tool_call) => Some(tool_call),
            _ => None,
        })
        .expect("the auto-approved tool call");
    assert!(
        auto_approved.answer.is_none(),
        "auto-approved tool call should not record a user answer: {:?}",
        auto_approved.answer
    );

    // Antigravity's own question is the user's to answer.
    thread.update(|thread| thread.send("interaction".into()));
    let question = acp::ToolCallId::new("interaction_1");
    thread
        .wait_until(|thread| thread.permission_request(&question).is_some())
        .await;
    thread.update(|thread| {
        thread.respond_to_permission(&question, acp::PermissionOptionId::new("sqlite"))
    });
    wait_for_reply(&mut thread, " (chose sqlite)").await;

    // A mode of the agent's own ends YOLO.
    thread.update(|thread| thread.set_mode(acp::SessionModeId::new("plan")));
    finish_turn(&mut thread, "mode", "Mode: plan").await;
    assert!(!thread.thread.synthetic_yolo);
    assert_eq!(current_mode(&thread.thread).as_deref(), Some("plan"));
    assert_eq!(
        chosen_mode(thread.thread.config_options()).as_deref(),
        Some("plan")
    );
    thread.update(|thread| thread.send("permission".into()));
    let tool_call_id = acp::ToolCallId::new("call-2");
    thread
        .wait_until(|thread| thread.permission_request(&tool_call_id).is_some())
        .await;
    thread.update(|thread| {
        thread.respond_to_permission(&tool_call_id, acp::PermissionOptionId::new("deny"))
    });
    wait_for_reply(&mut thread, " (chose deny)").await;

    // And so does its mode selector.
    thread.update(|thread| {
        thread.set_config_option(
            acp::SessionConfigId::new("mode"),
            acp::SessionConfigOptionValue::value_id("yolo"),
        )
    });
    finish_turn(&mut thread, "mode", "Mode: default").await;
    assert!(thread.thread.synthetic_yolo);
    assert_eq!(current_mode(&thread.thread).as_deref(), Some("yolo"));
    assert_eq!(
        chosen_mode(thread.thread.config_options()).as_deref(),
        Some("yolo")
    );
    thread.update(|thread| {
        thread.set_config_option(
            acp::SessionConfigId::new("mode"),
            acp::SessionConfigOptionValue::value_id("accept-edits"),
        )
    });
    finish_turn(&mut thread, "mode", "Mode: accept-edits").await;
    assert!(!thread.thread.synthetic_yolo);
    assert_eq!(
        current_mode(&thread.thread).as_deref(),
        Some("accept-edits")
    );

    // One a tool picks is the thread's alone: nothing says to start the next in it.
    let before = thread.events.len();
    thread.update(|thread| {
        thread.choosing_for_this_thread(|thread| {
            thread.set_mode(acp::SessionModeId::new("plan"));
        });
    });
    assert_eq!(current_mode(&thread.thread).as_deref(), Some("plan"));
    let made_default = |event: &AgentThreadEvent| {
        matches!(
            event,
            AgentThreadEvent::ModeChanged(_) | AgentThreadEvent::ConfigOptionChanged(..)
        )
    };
    assert!(!thread.events[before..].iter().any(made_default));
}

/// A saved YOLO default applies to a new session of `agy acp`, as agentZ's own mode.
#[tokio::test(flavor = "multi_thread")]
async fn applies_a_yolo_default_to_antigravity() {
    for defaults in [
        SessionDefaults {
            mode: Some(acp::SessionModeId::new("yolo")),
            config_options: Vec::new(),
        },
        SessionDefaults {
            mode: None,
            config_options: vec![(
                acp::SessionConfigId::new("mode"),
                acp::SessionConfigOptionValue::value_id("yolo"),
            )],
        },
    ] {
        let Some(command) = antigravity_mock_agent("1.5.2") else {
            return;
        };
        let mut thread = start(command, None);
        thread.update(|thread| thread.set_defaults(defaults));
        thread
            .wait_until(|thread| {
                thread.status() == &ConnectionStatus::Ready && thread.synthetic_yolo
            })
            .await;
        finish_turn(&mut thread, "mode", "Mode: default").await;
        assert_eq!(current_mode(&thread.thread).as_deref(), Some("yolo"));
        finish_turn(&mut thread, "permission", " (chose allow)").await;
    }
}

/// agentZ's YOLO isn't sent with `session/new`, as the agent doesn't know it; it goes on once
/// the session is open.
#[tokio::test(flavor = "multi_thread")]
async fn opens_no_antigravity_session_on_agentzs_yolo() {
    let Some(command) = antigravity_mock_agent("1.5.2") else {
        return;
    };
    let mut thread = start(command, None);
    thread
        .wait_until(|thread| thread.status() == &ConnectionStatus::Ready)
        .await;
    let choose = |mode: &str| SessionDefaults {
        mode: None,
        config_options: vec![(
            acp::SessionConfigId::new("mode"),
            acp::SessionConfigOptionValue::value_id(mode.to_string()),
        )],
    };
    thread.update(|thread| {
        thread
            .view
            .state
            .capabilities
            .session_capabilities
            .options
            .get_or_insert_default();
        thread.choices = Some(choose("yolo"));
        assert_eq!(thread.initial_config_options(), []);
        thread.choices = Some(choose("plan"));
        assert_eq!(thread.initial_config_options().len(), 1);
    });
}

/// Only `agy acp` gets agentZ's YOLO.
#[tokio::test(flavor = "multi_thread")]
async fn offers_no_yolo_to_other_agents() {
    let Some(command) = mock_agent(&[]) else {
        return;
    };
    let mut thread = start(command, None);
    thread
        .wait_until(|thread| thread.status() == &ConnectionStatus::Ready)
        .await;
    assert!(!thread.thread.synthesizes_yolo);
    assert_eq!(mode_option_choices(&thread.thread), ["default", "plan"]);
}
