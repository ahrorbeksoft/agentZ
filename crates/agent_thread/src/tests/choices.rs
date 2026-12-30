//! Tests of the settings a session opens with: the defaults for a thread's first, its own
//! choices for the ones after.

use super::*;

fn slow_model_agent(args: &[String]) -> Option<AgentCommand> {
    let mut command = mock_agent(args)?;
    command
        .env
        .insert("MOCK_SLOW_MODEL".to_string(), "1".to_string());
    Some(command)
}

fn current(thread: &AgentThread, id: &str) -> Option<String> {
    thread
        .config_options()
        .iter()
        .find(|option| option.id.0.as_ref() == id)
        .and_then(|option| match &option.kind {
            acp::SessionConfigKind::Select(select) => Some(select.current_value.0.to_string()),
            acp::SessionConfigKind::Boolean(boolean) => Some(boolean.current_value.to_string()),
            _ => None,
        })
}

fn choose(model: &str, effort: &str) -> Vec<(acp::SessionConfigId, acp::SessionConfigOptionValue)> {
    vec![
        (
            acp::SessionConfigId::new("model"),
            acp::SessionConfigOptionValue::value_id(model.to_string()),
        ),
        (
            acp::SessionConfigId::new("effort"),
            acp::SessionConfigOptionValue::value_id(effort.to_string()),
        ),
    ]
}

async fn reply_to(thread: &mut TestThread, prompt: &str) -> String {
    let turns = thread.thread.view.state.finished_turns.len();
    thread.update(|thread| thread.send(prompt.into()));
    thread
        .wait_until(|thread| !thread.is_working() && thread.view.state.finished_turns.len() > turns)
        .await;
    last_agent_message(&thread.thread).unwrap_or_default()
}

/// The defaults go one at a time, and the first message waits for them: an agent that answers
/// a quick change before a slow one it got first (Claude Agent's model) left the thread on
/// its own model, and the turn ran there.
#[tokio::test(flavor = "multi_thread")]
async fn a_new_session_has_every_default_before_its_first_turn() {
    let Some(command) = slow_model_agent(&[]) else {
        return;
    };
    let mut thread = start(command, None);
    thread.update(|thread| {
        let mut config_options = choose("opus", "high");
        config_options.push((
            acp::SessionConfigId::new("fast"),
            acp::SessionConfigOptionValue::boolean(true),
        ));
        thread.set_defaults(SessionDefaults {
            mode: None,
            config_options,
        });
    });
    // Sent while the agent starts, so it waits for the session and then for the defaults.
    assert_eq!(
        reply_to(&mut thread, "settings").await,
        "Settings: opus high"
    );
    assert_eq!(current(&thread.thread, "model").as_deref(), Some("opus"));
    assert_eq!(current(&thread.thread, "effort").as_deref(), Some("high"));
    assert_eq!(current(&thread.thread, "fast").as_deref(), Some("true"));
}

/// From before the session opens until every setting is in, the thread says what it's being set
/// to, so nothing shows the agent's own model or effort on the way: the composer flashed them
/// as a new thread opened.
#[tokio::test(flavor = "multi_thread")]
async fn an_opening_session_always_says_what_its_being_set_to() {
    let Some(command) = slow_model_agent(&[]) else {
        return;
    };
    let target = choose("opus", "high");
    let mut thread = start(command, None);
    thread.update(|thread| {
        thread.set_defaults(SessionDefaults {
            mode: None,
            config_options: target.clone(),
        });
    });
    let mut saw_the_agents_own = false;
    loop {
        let shown = &thread.thread;
        let set = current(shown, "model").as_deref() == Some("opus")
            && current(shown, "effort").as_deref() == Some("high");
        match shown.opening_choices() {
            Some(choices) => {
                assert_eq!(choices.config_options, target);
                saw_the_agents_own |= !shown.config_options().is_empty() && !set;
            }
            None => {
                assert!(set, "the settings aren't in: {:?}", shown.config_options());
                break;
            }
        }
        let message = tokio::time::timeout(Duration::from_secs(5), thread.inbox.next())
            .await
            .expect("the session never settled")
            .expect("the inbox closed");
        thread.thread.handle(message);
    }
    assert!(
        saw_the_agents_own,
        "the mock opened on the thread's settings"
    );
}

/// A model picked before its session exists joins the defaults the account already had, so
/// picking only the model keeps the effort the thread would have started with. A switch goes
/// as one, and a mode of an agent whose modes are ACP's as the mode.
#[tokio::test(flavor = "multi_thread")]
async fn choices_picked_before_a_session_merge_with_its_defaults() {
    let Some(command) = slow_model_agent(&[]) else {
        return;
    };
    let mut thread = start(command, None);
    thread.update(|thread| {
        let mut config_options = choose("opus", "high");
        config_options.push((
            acp::SessionConfigId::new("fast"),
            acp::SessionConfigOptionValue::boolean(true),
        ));
        thread.set_defaults(SessionDefaults {
            mode: None,
            config_options,
        });
        thread.choose_for_next_session(vec![
            ("model".to_string(), "haiku".into()),
            ("fast".to_string(), projects::ConfigValue::Switch(false)),
            (
                projects::SESSION_MODE.to_string(),
                projects::ConfigValue::SessionMode {
                    mode: "plan".into(),
                },
            ),
        ]);
        let mode = thread
            .choices
            .as_ref()
            .and_then(|choices| choices.mode.clone());
        assert_eq!(mode, Some(acp::SessionModeId::new("plan")));
    });
    assert_eq!(
        reply_to(&mut thread, "settings").await,
        "Settings: haiku high"
    );
    assert_eq!(current(&thread.thread, "fast").as_deref(), Some("false"));
}

/// A session loaded again, by a new process of the agent, goes on with the thread's own
/// choices, not the agent's defaults nor agentZ's, as they're kept with its transcript.
#[tokio::test(flavor = "multi_thread")]
async fn a_loaded_session_goes_on_with_the_threads_choices() {
    let history_dir = tempfile::tempdir().expect("temp dir");
    let history_file = history_dir
        .path()
        .join("history.json")
        .to_string_lossy()
        .into_owned();
    let Some(command) = slow_model_agent(&[history_file]) else {
        return;
    };
    let mut first = start(command.clone(), None);
    first.update(|thread| {
        thread.set_defaults(SessionDefaults {
            mode: None,
            config_options: choose("opus", "high"),
        })
    });
    // Until the agent answered the defaults, not just until they show: the model shows as
    // soon as it's sent.
    first
        .wait_until(|thread| {
            thread.status() == &ConnectionStatus::Ready
                && thread.choices_run.is_none()
                && current(thread, "model").as_deref() == Some("opus")
        })
        .await;
    // One at a time, as the user picks them: the mock answers the model late.
    for (config_id, value) in choose("haiku", "low") {
        first.update(|thread| thread.set_config_option(config_id, value));
        first.handle_messages_for(Duration::from_millis(500)).await;
    }
    assert_eq!(
        reply_to(&mut first, "settings").await,
        "Settings: haiku low"
    );
    let transcript = Transcript::from(first.thread.transcript().expect("the conversation"));
    let choices = transcript.choices.clone().expect("the thread's choices");
    assert!(choices.config_options.contains(&choose("haiku", "low")[0]));
    assert!(choices.config_options.contains(&choose("haiku", "low")[1]));
    drop(first);

    let mut second = start(command, Some(acp::SessionId::new("session-1")));
    second.update(|thread| {
        thread.set_defaults(SessionDefaults {
            mode: None,
            config_options: choose("opus", "high"),
        });
        thread.restore_transcript(transcript);
    });
    second
        .wait_until(|thread| thread.status() == &ConnectionStatus::Ready)
        .await;
    assert_eq!(
        second.thread.session_restore(),
        Some(SessionRestore::Loaded)
    );
    assert_eq!(
        reply_to(&mut second, "settings").await,
        "Settings: haiku low"
    );
    assert_eq!(current(&second.thread, "model").as_deref(), Some("haiku"));
}

/// A thread kept from before its choices were (one with no transcript's choices) opens on
/// the defaults, not on what the agent loads its session with.
#[tokio::test(flavor = "multi_thread")]
async fn a_thread_without_choices_loads_on_the_defaults() {
    let history_dir = tempfile::tempdir().expect("temp dir");
    let history_file = history_dir
        .path()
        .join("history.json")
        .to_string_lossy()
        .into_owned();
    let Some(command) = mock_agent(&[history_file]) else {
        return;
    };
    let mut first = start(command.clone(), None);
    assert_eq!(reply_to(&mut first, "hello").await, "Echo: hello");
    let mut transcript = Transcript::from(first.thread.transcript().expect("the conversation"));
    transcript.choices = None;
    drop(first);

    let mut second = start(command, Some(acp::SessionId::new("session-1")));
    second.update(|thread| {
        thread.set_defaults(SessionDefaults {
            mode: None,
            config_options: choose("opus", "high"),
        });
        thread.restore_transcript(transcript);
    });
    assert_eq!(
        reply_to(&mut second, "settings").await,
        "Settings: opus high"
    );
}

/// The context's fill shows from the transcript until the agent says again: a thread whose
/// agent was stopped showed none.
#[tokio::test(flavor = "multi_thread")]
async fn keeps_the_context_usage_with_the_transcript() {
    let history_dir = tempfile::tempdir().expect("temp dir");
    let history_file = history_dir
        .path()
        .join("history.json")
        .to_string_lossy()
        .into_owned();
    let Some(command) = mock_agent(&[history_file]) else {
        return;
    };
    let mut first = start(command.clone(), None);
    assert_eq!(reply_to(&mut first, "hello").await, "Echo: hello");
    let mut transcript = Transcript::from(first.thread.transcript().expect("the conversation"));
    let usage = ContextUsage {
        used: 170_000,
        size: 1_000_000,
    };
    transcript.usage = Some(usage);
    drop(first);

    let mut second = start(command, Some(acp::SessionId::new("session-1")));
    second.update(|thread| thread.restore_transcript(transcript));
    assert_eq!(second.thread.context_usage(), Some(usage));
    second
        .wait_until(|thread| thread.status() == &ConnectionStatus::Ready)
        .await;
    assert_eq!(second.thread.context_usage(), Some(usage));
    assert_eq!(
        second
            .thread
            .transcript()
            .and_then(|transcript| transcript.usage),
        Some(usage)
    );
}

/// A turn is named by the model and effort it started on, and the user's changes while it
/// runs go into its record (`design/composer-subthreads`, topic 5 A).
#[tokio::test(flavor = "multi_thread")]
async fn a_turn_records_what_it_started_on_and_mid_turn_changes() {
    use agentz_protocol::thread::{ModelChoice, TurnModelChange};

    let choice = |model: &str, effort: &str| ModelChoice {
        model: Some(model.into()),
        effort: Some(effort.into()),
    };
    let Some(command) = mock_agent(&[]) else {
        return;
    };
    let mut thread = start(command, None);
    thread
        .wait_until(|thread| thread.status() == &ConnectionStatus::Ready)
        .await;
    thread.update(|thread| thread.send("permission".into()));
    let tool_call_id = acp::ToolCallId::new("call-2");
    thread
        .wait_until(|thread| thread.permission_request(&tool_call_id).is_some())
        .await;
    assert_eq!(
        thread.thread.state.turn_started_on,
        Some(choice("Sonnet", "Medium"))
    );

    let entry = thread.thread.entries().len();
    for (config_id, value) in choose("opus", "high") {
        thread.update(|thread| thread.set_config_option(config_id, value));
    }
    let change = TurnModelChange {
        entry,
        from: choice("Sonnet", "Medium"),
        to: choice("Opus", "High"),
    };
    assert_eq!(
        thread.thread.state.turn_model_changes,
        std::slice::from_ref(&change)
    );

    thread.update(|thread| {
        thread.respond_to_permission(&tool_call_id, acp::PermissionOptionId::new("allow"))
    });
    thread
        .wait_until(|thread| !thread.is_working() && thread.state.finished_turns.len() == 1)
        .await;
    let turn = thread.thread.state.finished_turns.last().expect("the turn");
    assert_eq!(turn.model.as_deref(), Some("Sonnet"));
    assert_eq!(turn.effort.as_deref(), Some("Medium"));
    assert_eq!(turn.model_changes, [change]);
    assert!(thread.thread.state.turn_model_changes.is_empty());
    assert!(thread.thread.state.turn_started_on.is_none());
}

/// A thread's first message, sent while its session opens, starts its turn before the session
/// names its model; the turn is named by what it ran on, the thread's defaults, so its reply's
/// footer names the model (a launched thread's or a subthread's only turn showed none).
#[tokio::test(flavor = "multi_thread")]
async fn a_first_message_sent_while_connecting_names_its_turns_model() {
    let Some(command) = mock_agent(&[]) else {
        return;
    };
    let mut thread = start(command, None);
    thread.update(|thread| {
        thread.set_defaults(SessionDefaults {
            mode: None,
            config_options: choose("opus", "high"),
        })
    });
    assert_eq!(
        reply_to(&mut thread, "settings").await,
        "Settings: opus high"
    );
    let turn = thread.thread.state.finished_turns.last().expect("the turn");
    assert_eq!(turn.model.as_deref(), Some("Opus"));
    assert_eq!(turn.effort.as_deref(), Some("High"));
    assert!(turn.model_changes.is_empty());
}

/// A loaded session opens on the agent's own settings (Claude Agent's "Default" effort), and a
/// message sent once it's ready, while the thread's choices still go back (the server's
/// continuation after a restart), waits for them: its turn runs on them, and is named by them
/// rather than by the agent's own, which showed as a change of effort between two turns.
#[tokio::test(flavor = "multi_thread")]
async fn a_message_sent_while_choices_go_back_names_its_turn_by_them() {
    let history_dir = tempfile::tempdir().expect("temp dir");
    let history_file = history_dir
        .path()
        .join("history.json")
        .to_string_lossy()
        .into_owned();
    let Some(command) = slow_model_agent(&[history_file]) else {
        return;
    };
    let mut first = start(command.clone(), None);
    first.update(|thread| {
        thread.set_defaults(SessionDefaults {
            mode: None,
            config_options: choose("opus", "high"),
        })
    });
    assert_eq!(
        reply_to(&mut first, "settings").await,
        "Settings: opus high"
    );
    let transcript = Transcript::from(first.thread.transcript().expect("the conversation"));
    drop(first);

    let mut second = start(command, Some(acp::SessionId::new("session-1")));
    second.update(|thread| thread.restore_transcript(transcript));
    second
        .wait_until(|thread| {
            thread.status() == &ConnectionStatus::Ready && thread.choices_run.is_some()
        })
        .await;
    assert_eq!(
        reply_to(&mut second, "settings").await,
        "Settings: opus high"
    );
    let turn = second.thread.state.finished_turns.last().expect("the turn");
    assert_eq!(turn.model.as_deref(), Some("Opus"));
    assert_eq!(turn.effort.as_deref(), Some("High"));
    let message = second.thread.entries().len() - 2;
    assert_eq!(second.thread.model_switch(message), None);
}

/// An agent that declines a model change mid-turn and keeps its own answers with it: the
/// thread shows the model it kept, the turn doesn't record a switch that didn't happen, and
/// the declined model isn't asked for again with the next turn (t3code's c0caa190c).
#[tokio::test(flavor = "multi_thread")]
async fn a_declined_model_change_shows_the_model_kept() {
    let asks_dir = tempfile::tempdir().expect("temp dir");
    let asks = asks_dir.path().join("model-asks");
    let Some(mut command) = mock_agent(&[]) else {
        return;
    };
    command.env.insert(
        "MOCK_KEEPS_MODEL".to_string(),
        asks.to_string_lossy().into_owned(),
    );
    let mut thread = start(command, None);
    thread
        .wait_until(|thread| thread.status() == &ConnectionStatus::Ready)
        .await;
    thread.update(|thread| thread.send("permission".into()));
    let tool_call_id = acp::ToolCallId::new("call-2");
    thread
        .wait_until(|thread| thread.permission_request(&tool_call_id).is_some())
        .await;

    thread.update(|thread| {
        thread.set_config_option(
            acp::SessionConfigId::new("model"),
            acp::SessionConfigOptionValue::value_id("opus".to_string()),
        )
    });
    assert_eq!(current(&thread.thread, "model").as_deref(), Some("opus"));
    thread
        .wait_until(|thread| current(thread, "model").as_deref() == Some("sonnet"))
        .await;
    assert!(thread.thread.state.turn_model_changes.is_empty());

    thread.update(|thread| {
        thread.respond_to_permission(&tool_call_id, acp::PermissionOptionId::new("allow"))
    });
    thread
        .wait_until(|thread| !thread.is_working() && thread.state.finished_turns.len() == 1)
        .await;
    let turn = thread.thread.state.finished_turns.last().expect("the turn");
    assert_eq!(turn.model.as_deref(), Some("Sonnet"));
    assert!(turn.model_changes.is_empty());

    assert_eq!(
        reply_to(&mut thread, "settings").await,
        "Settings: sonnet medium"
    );
    let turn = thread.thread.state.finished_turns.last().expect("the turn");
    assert_eq!(turn.model.as_deref(), Some("Sonnet"));
    assert_eq!(
        std::fs::read_to_string(&asks).expect("the model asks"),
        "opus\n"
    );
}

/// An agent that takes settings with `session/new` opens on the thread's, sent in the order it
/// last listed its options: its model resets the effort, so an effort sent first wouldn't
/// hold. What it hasn't listed, such as another agent's setting, isn't sent.
#[tokio::test(flavor = "multi_thread")]
async fn a_new_session_opens_on_the_threads_settings() {
    for acp_v2 in [false, true] {
        let folder = tempfile::tempdir().expect("temp dir");
        let notes = folder.path().join("options");
        let command = if acp_v2 {
            v2_mock_agent(&[])
        } else {
            mock_agent(&[])
        };
        let Some(mut command) = command else {
            return;
        };
        command.env.insert(
            "MOCK_SESSION_OPTIONS".to_string(),
            notes.to_string_lossy().into_owned(),
        );
        let mut thread = start(command, None);
        thread.update(|thread| {
            let mut config_options = choose("opus", "high");
            config_options.reverse();
            config_options.extend([
                (
                    acp::SessionConfigId::new("speed"),
                    acp::SessionConfigOptionValue::value_id("fastest".to_string()),
                ),
                (
                    acp::SessionConfigId::new("fast"),
                    acp::SessionConfigOptionValue::boolean(true),
                ),
            ]);
            thread.set_defaults(SessionDefaults {
                mode: None,
                config_options,
            });
            let select = |id: &str, value: &str| {
                let choice = acp::SessionConfigSelectOption::new(value.to_string(), value);
                acp::SessionConfigOption::select(
                    id.to_string(),
                    id,
                    value.to_string(),
                    vec![choice],
                )
            };
            thread.set_listed_options(vec![
                select("model", "sonnet"),
                select("effort", "medium"),
                acp::SessionConfigOption::boolean("fast", "Fast", false),
            ]);
        });
        assert_eq!(
            reply_to(&mut thread, "settings").await,
            "Settings: opus high"
        );
        assert_eq!(thread.thread.is_v2(), acp_v2);
        assert_eq!(
            std::fs::read_to_string(&notes).expect("the settings it took"),
            "new model=opus\nnew effort=high\nnew fast=True\n",
            "nothing is left to set once the session is open"
        );
    }
}
