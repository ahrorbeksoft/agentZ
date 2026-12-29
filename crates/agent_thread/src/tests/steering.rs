//! Tests of messages sent into a running turn, on v1, v2 and Antigravity.

use super::*;

fn has_tool_call(thread: &AgentThread, id: &acp::ToolCallId) -> bool {
    thread
        .entries()
        .iter()
        .any(|entry| matches!(entry, Entry::ToolCall(tool_call) if &tool_call.id == id))
}

/// A message the agent doesn't take into its turn goes as the next prompt once the turn
/// ends.
#[tokio::test(flavor = "multi_thread")]
async fn a_steering_message_on_v1_goes_after_the_turn() {
    let Some(command) = mock_agent(&[]) else {
        return;
    };
    let mut thread = start(command, None);
    thread
        .wait_until(|thread| thread.status() == &ConnectionStatus::Ready)
        .await;
    assert!(!thread.thread.state.supports_steering);
    thread.update(|thread| thread.send("permission".into()));
    let tool_call_id = acp::ToolCallId::new("call-2");
    thread
        .wait_until(|thread| thread.permission_request(&tool_call_id).is_some())
        .await;
    thread.update(|thread| {
        thread.show_steering(QueuedMessage {
            id: 1,
            prompt: agentz_protocol::PromptPart::text("later"),
            message_id: None,
        });
        thread.steer(1, "later".into());
    });
    thread
        .wait_until(|thread| !thread.after_turn.is_empty())
        .await;
    // It shows once it's sent, and as steering until then.
    assert_eq!(user_messages(&thread.thread), ["permission"]);
    assert_eq!(thread.thread.state.steering_messages.len(), 1);
    thread.update(|thread| {
        let allow = acp::PermissionOptionId::new("allow");
        thread.respond_to_permission(&tool_call_id, allow);
    });
    thread
        .wait_until(|thread| {
            !thread.is_working() && last_agent_message(thread).as_deref() == Some("Echo: later")
        })
        .await;
    assert_eq!(user_messages(&thread.thread), ["permission", "later"]);
    assert!(thread.thread.state.steering_messages.is_empty());
    // It went as a turn of its own.
    assert!(thread.thread.steered_messages().is_empty());
}

/// On v2 a message sent into the turn is a prompt of its own, which the agent takes in when
/// it's ready (the mock, as Claude Agent, once the turn ends). It shows then, and the
/// thread works on until the agent is done with it.
#[tokio::test(flavor = "multi_thread")]
async fn steers_a_message_into_a_v2_turn() {
    let Some(command) = v2_mock_agent(&[]) else {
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
    thread.update(|thread| {
        thread.show_steering(QueuedMessage {
            id: 1,
            prompt: agentz_protocol::PromptPart::text("use tabs"),
            message_id: None,
        });
        thread.steer(1, "use tabs".into());
    });
    thread.handle_messages_for(Duration::from_millis(300)).await;
    assert_eq!(user_messages(&thread.thread), ["permission"]);
    assert!(thread.thread.after_turn.is_empty());
    assert_eq!(
        thread.thread.state.steering_messages.len(),
        1,
        "it shows as steering until the agent takes it in"
    );

    thread.update(|thread| {
        let allow = acp::PermissionOptionId::new("allow");
        thread.respond_to_permission(&tool_call_id, allow);
    });
    thread
        .wait_until(|thread| {
            !thread.is_working() && last_agent_message(thread).as_deref() == Some("Echo: use tabs")
        })
        .await;
    assert_eq!(user_messages(&thread.thread), ["permission", "use tabs"]);
    assert!(thread.thread.state.steering_messages.is_empty());
    assert_eq!(
        agent_messages(&thread.thread),
        ["Echo: permission", " (chose allow)", "Echo: use tabs"]
    );
    thread.handle_messages_for(Duration::from_millis(300)).await;
    assert!(thread.thread.steered_prompts.is_empty());
    assert!(!thread.thread.is_working());
    // It joined the turn, which the timeline folds as one.
    let steered = thread
        .thread
        .entries()
        .iter()
        .position(|entry| matches!(entry, Entry::UserMessage(text) if text == "use tabs"));
    assert_eq!(thread.thread.steered_messages(), Vec::from_iter(steered));
}

/// Claude Agent's case on v2: a message steered while its command runs is taken in at once,
/// the command goes on in the background, and the agent answers the message without waiting
/// for the command.
#[tokio::test(flavor = "multi_thread")]
async fn a_steered_message_reaches_a_running_v2_turn_at_once() {
    let Some(command) = v2_mock_agent(&[]) else {
        return;
    };
    let mut thread = start(command, None);
    thread
        .wait_until(|thread| thread.status() == &ConnectionStatus::Ready)
        .await;
    thread.update(|thread| thread.send("running".into()));
    let running = acp::ToolCallId::new("running-1");
    thread
        .wait_until(|thread| has_tool_call(thread, &running))
        .await;

    thread.update(|thread| {
        thread.show_steering(QueuedMessage {
            id: 1,
            prompt: agentz_protocol::PromptPart::text("use tabs"),
            message_id: None,
        });
        thread.steer(1, "use tabs".into());
    });
    thread
        .wait_up_to(Duration::from_secs(1), |thread| {
            user_messages(thread) == ["running", "use tabs"]
        })
        .await;
    assert!(thread.thread.state.steering_messages.is_empty());
    assert!(thread.thread.after_turn.is_empty());
    thread
        .wait_until(|thread| {
            !thread.is_working() && last_agent_message(thread).as_deref() == Some("Echo: use tabs")
        })
        .await;
    let tasks = &thread.thread.state.background_tasks;
    assert_eq!(tasks.len(), 1);
    assert_eq!(tasks[0].name.as_ref(), "sleep 60");
    assert_eq!(tasks[0].tool_call_id.as_ref(), Some(&running));
}

/// Of the messages waiting, the one the agent took in shows in the thread, and the others go on
/// showing as steering: with a slash command first, the message sent after it stayed there
/// though the agent had read it. One the agent refused is sent again after the turn, though word
/// of that reaches the thread only after the next one was taken in.
#[tokio::test(flavor = "multi_thread")]
async fn shows_the_steered_message_the_agent_took() {
    let Some(command) = v2_mock_agent(&[]) else {
        return;
    };
    let mut thread = start(command, None);
    thread
        .wait_until(|thread| thread.status() == &ConnectionStatus::Ready)
        .await;
    thread.update(|thread| thread.send("slow".into()));
    thread
        .wait_until(|thread| last_agent_message(thread).is_some())
        .await;
    let session = thread
        .thread
        .session
        .as_ref()
        .map(|session| session.session_id.0.to_string())
        .expect("a session");
    thread.update(|thread| {
        for (id, text) in [
            (1, "/compact"),
            (2, "use tabs"),
            (3, "refused"),
            (4, "and spaces"),
        ] {
            thread.show_steering(QueuedMessage {
                id,
                prompt: agentz_protocol::PromptPart::text(text),
                message_id: None,
            });
            thread.steer(id, text.into());
        }
        for prompt in [2, 4] {
            thread.steered_prompt_taken(session.clone(), Some(prompt));
        }
        thread.steered_prompt_finished(3, Err(agent_client_protocol::Error::internal_error()));
    });
    assert_eq!(
        user_messages(&thread.thread),
        ["slow", "use tabs", "and spaces"]
    );
    let steering: Vec<u64> = thread
        .thread
        .state
        .steering_messages
        .iter()
        .map(|message| message.id)
        .collect();
    assert_eq!(steering, [1, 3]);
    assert_eq!(thread.thread.after_turn.len(), 1);
}

/// A command the agent waited on until a steered message moved it to the background is one it
/// still waits for, so the thread isn't done while it runs; one it started there itself is not,
/// a message sent meanwhile or not.
#[tokio::test(flavor = "multi_thread")]
async fn waits_for_a_command_a_steered_message_moved() {
    let Some(command) = v2_mock_agent(&[]) else {
        return;
    };
    let mut thread = start(command, None);
    thread
        .wait_until(|thread| thread.status() == &ConnectionStatus::Ready)
        .await;
    thread.update(|thread| thread.send("running make build".into()));
    let running = acp::ToolCallId::new("running-1");
    thread
        .wait_until(|thread| has_tool_call(thread, &running))
        .await;
    thread.update(|thread| thread.steer(1, "use tabs".into()));
    thread
        .wait_until(|thread| {
            !thread.is_working() && last_agent_message(thread).as_deref() == Some("Echo: use tabs")
        })
        .await;
    assert_eq!(
        thread.thread.state.background_tasks[0].name.as_ref(),
        "make build"
    );
    assert!(thread.thread.is_waiting(), "it goes on with the build");

    thread.update(|thread| {
        thread.send(
            r#"tool-call {"title": "npm run dev", "kind": "execute", "status": "in_progress",
                "rawInput": {"command": "npm run dev", "run_in_background": true}}"#
                .into(),
        )
    });
    thread
        .wait_until(|thread| {
            !thread.is_working()
                && matches!(thread.entries().last(), Some(Entry::ToolCall(tool_call))
                    if tool_call.title == "npm run dev")
        })
        .await;
    let Some(Entry::ToolCall(dev_server)) = thread.thread.entries().last().cloned() else {
        panic!("the dev server's entry");
    };
    thread.update(|thread| thread.send("hello".into()));
    thread
        .wait_until(|thread| {
            !thread.is_working() && last_agent_message(thread).as_deref() == Some("Echo: hello")
        })
        .await;
    thread.update(|thread| {
        thread.background_reported(&[
            serde_json::json!({"type": "terminal", "toolCallId": dev_server.id}),
        ])
    });
    let tasks = &thread.thread.state.background_tasks;
    assert_eq!(tasks.len(), 1);
    assert!(!tasks[0].holds_turn(), "it only leaves the server on");
}

/// The answer to the prompt a message was steered into reaches the thread after what the
/// agent sent behind it: it waits for the turn's checkpoint, and for its future, which a busy
/// machine runs late. The reply to the steered message, begun by then, stays one message.
#[tokio::test(flavor = "multi_thread")]
async fn a_late_answer_doesnt_split_the_reply_to_a_steered_message() {
    let Some(command) = v2_mock_agent(&[]) else {
        return;
    };
    let mut thread = start(command, None);
    thread
        .wait_until(|thread| thread.status() == &ConnectionStatus::Ready)
        .await;
    // A slow checkpoint at the turn's end, so the answer comes mid-reply.
    thread.update(|thread| {
        thread.set_turn_hook(Arc::new(|point| {
            async move {
                if point == TurnPoint::Ended {
                    tokio::time::sleep(Duration::from_millis(300)).await;
                }
            }
            .boxed()
        }))
    });
    thread.update(|thread| thread.send("running".into()));
    let running = acp::ToolCallId::new("running-1");
    thread
        .wait_until(|thread| has_tool_call(thread, &running))
        .await;
    thread.update(|thread| {
        thread.show_steering(QueuedMessage {
            id: 1,
            prompt: agentz_protocol::PromptPart::text("slow"),
            message_id: None,
        });
        thread.steer(1, "slow".into());
    });
    thread
        .wait_until(|thread| {
            !thread.is_working()
                && last_agent_message(thread).as_deref() == Some("One two three four five")
        })
        .await;
    assert_eq!(user_messages(&thread.thread), ["running", "slow"]);
    assert_eq!(agent_messages(&thread.thread), ["One two three four five"]);
}

/// A task's result sent into a v2 turn isn't the user's: it never shows as steering, and it
/// reaches the agent as a steer does, the command going on in the background. It's marked as
/// a notice.
#[tokio::test(flavor = "multi_thread")]
async fn a_task_notice_reaches_a_running_v2_turn_out_of_the_steering_row() {
    let Some(command) = v2_mock_agent(&[]) else {
        return;
    };
    let mut thread = start(command, None);
    thread
        .wait_until(|thread| thread.status() == &ConnectionStatus::Ready)
        .await;
    thread.update(|thread| thread.send("running".into()));
    let running = acp::ToolCallId::new("running-1");
    thread
        .wait_until(|thread| has_tool_call(thread, &running))
        .await;
    let task = projects::ThreadId(7);
    thread.update(|thread| {
        thread.steer_task_notice(
            "Delegated task 7 [completed]".into(),
            projects::ThreadCreator::Thread(task),
            vec![task],
        );
    });
    assert!(thread.thread.state.steering_messages.is_empty());
    thread
        .wait_up_to(Duration::from_secs(1), |thread| {
            user_messages(thread) == ["running", "Delegated task 7 [completed]"]
        })
        .await;
    assert!(thread.thread.state.steering_messages.is_empty());
    thread
        .wait_until(|thread| {
            !thread.is_working()
                && last_agent_message(thread)
                    .is_some_and(|message| message.starts_with("Echo: Delegated task 7"))
        })
        .await;
    let notice = thread
        .thread
        .entries()
        .iter()
        .position(
            |entry| matches!(entry, Entry::UserMessage(text) if text.starts_with("Delegated task")),
        )
        .expect("the notice's entry");
    assert!(thread.thread.is_task_notice(notice));
    let tasks = &thread.thread.state.background_tasks;
    assert_eq!(tasks.len(), 1);
    assert_eq!(tasks[0].tool_call_id.as_ref(), Some(&running));
}

/// `agy acp` 1.5 steers a running turn on ACP v1 with the next prompt: it answers the
/// running prompt and carries the turn on under the new one. That's one turn, with the
/// message shown where it was taken in.
#[tokio::test(flavor = "multi_thread")]
async fn steers_a_message_into_an_antigravity_turn_on_v1() {
    let Some(command) = antigravity_mock_agent("agy_acp_server_1.5.2") else {
        return;
    };
    let mut thread = start(command, None);
    thread
        .wait_until(|thread| thread.status() == &ConnectionStatus::Ready)
        .await;
    assert!(!thread.thread.is_v2());
    assert!(thread.thread.state.supports_steering);
    thread.update(|thread| thread.send("running".into()));
    let running = acp::ToolCallId::new("running-1");
    thread
        .wait_until(|thread| has_tool_call(thread, &running))
        .await;
    for (id, text) in [(1, "running"), (2, "hello")] {
        thread.update(|thread| {
            thread.show_steering(QueuedMessage {
                id,
                prompt: agentz_protocol::PromptPart::text(text),
                message_id: None,
            });
            thread.steer(id, text.into());
        });
        assert!(thread.thread.after_turn.is_empty());
        let shown = id as usize + 1;
        thread
            .wait_until(|thread| user_messages(thread).len() == shown)
            .await;
    }
    // Without agentZ's mark for v2, which the echo would name.
    thread
        .wait_until(|thread| {
            !thread.is_working() && last_agent_message(thread).as_deref() == Some("Echo: hello")
        })
        .await;
    assert_eq!(
        user_messages(&thread.thread),
        ["running", "running", "hello"]
    );
    assert!(thread.thread.state.steering_messages.is_empty());
    assert!(thread.thread.steered_prompts.is_empty());
    assert_eq!(thread.thread.state.finished_turns.len(), 1);
    assert_eq!(
        thread.thread.last_stop_reason(),
        Some(&acp::StopReason::EndTurn)
    );
    // Each message shows before what the agent did under it.
    let entries = thread.thread.entries();
    let hello = entries
        .iter()
        .position(|entry| matches!(entry, Entry::UserMessage(text) if text == "hello"));
    let echo = entries
        .iter()
        .position(|entry| matches!(entry, Entry::AgentMessage(text) if text == "Echo: hello"));
    assert!(hello < echo, "{hello:?} {echo:?}");
    thread.handle_messages_for(Duration::from_millis(300)).await;
    assert!(!thread.thread.is_working());
}

/// `agy acp` before 1.5 queues a prompt sent into a running turn, so the message goes once
/// the turn ends, as on any agent of v1.
#[tokio::test(flavor = "multi_thread")]
async fn steers_no_message_into_an_older_antigravity_turn() {
    let Some(command) = antigravity_mock_agent("1.4.0") else {
        return;
    };
    let mut thread = start(command, None);
    thread
        .wait_until(|thread| thread.status() == &ConnectionStatus::Ready)
        .await;
    assert!(!thread.thread.state.supports_steering);
    thread.update(|thread| thread.send("running".into()));
    let running = acp::ToolCallId::new("running-1");
    thread
        .wait_until(|thread| has_tool_call(thread, &running))
        .await;
    thread.update(|thread| {
        thread.show_steering(QueuedMessage {
            id: 1,
            prompt: agentz_protocol::PromptPart::text("hello"),
            message_id: None,
        });
        thread.steer(1, "hello".into());
    });
    assert_eq!(thread.thread.after_turn.len(), 1);
    thread.update(AgentThread::cancel);
    thread
        .wait_until(|thread| {
            !thread.is_working() && last_agent_message(thread).as_deref() == Some("Echo: hello")
        })
        .await;
    assert_eq!(user_messages(&thread.thread), ["running", "hello"]);
    assert!(thread.thread.state.steering_messages.is_empty());
}

/// A message steered before the agent works on the turn's prompt (t3code's #57837, where
/// `agy acp` took the steer first while the prompt waited) waits for it: it goes once the
/// agent shows work on the prompt, and shows after it.
#[tokio::test(flavor = "multi_thread")]
async fn a_message_steered_before_the_prompt_starts_goes_after_it() {
    let Some(command) = antigravity_mock_agent("agy_acp_server_1.5.2") else {
        return;
    };
    let mut thread = start(command, None);
    thread
        .wait_until(|thread| thread.status() == &ConnectionStatus::Ready)
        .await;
    thread.update(|thread| {
        thread.send("running".into());
        thread.show_steering(QueuedMessage {
            id: 1,
            prompt: agentz_protocol::PromptPart::text("hello"),
            message_id: None,
        });
        thread.steer(1, "hello".into());
    });
    assert_eq!(thread.thread.steers_before_prompt.len(), 1);
    assert!(thread.thread.steered_prompts.is_empty());
    thread
        .wait_until(|thread| {
            !thread.is_working() && last_agent_message(thread).as_deref() == Some("Echo: hello")
        })
        .await;
    assert_eq!(user_messages(&thread.thread), ["running", "hello"]);
    let entries = thread.thread.entries();
    let running = acp::ToolCallId::new("running-1");
    let command = entries
        .iter()
        .position(|entry| matches!(entry, Entry::ToolCall(tool_call) if tool_call.id == running));
    let hello = entries
        .iter()
        .position(|entry| matches!(entry, Entry::UserMessage(text) if text == "hello"));
    assert!(command < hello, "{command:?} {hello:?}");
    assert!(thread.thread.steers_before_prompt.is_empty());
}

/// A task's notice steered before the agent works on the turn's prompt is held with the
/// steers waiting for it, and counts as held there, so the server doesn't announce the task
/// again on every change (a parent got the same notice sixteen times at once). Forgetting it
/// drops it there too.
#[tokio::test(flavor = "multi_thread")]
async fn a_notice_held_before_the_prompt_starts_counts_as_held() {
    let Some(command) = antigravity_mock_agent("agy_acp_server_1.5.2") else {
        return;
    };
    let mut thread = start(command, None);
    thread
        .wait_until(|thread| thread.status() == &ConnectionStatus::Ready)
        .await;
    let task = projects::ThreadId(7);
    thread.update(|thread| {
        thread.send("running".into());
        thread.steer_task_notice(
            "Delegated task 7 [completed]".into(),
            projects::ThreadCreator::Thread(task),
            vec![task],
        );
    });
    assert_eq!(thread.thread.steers_before_prompt.len(), 1);
    assert!(thread.thread.holds_task_notice(task));
    thread.update(|thread| thread.forget_task_notice(task));
    assert!(thread.thread.steers_before_prompt.is_empty());
    assert!(!thread.thread.holds_task_notice(task));
}

/// The user's messages the agent hadn't taken in when it stopped, or was started again, go back
/// to the server's queue, in order, and another agent's with them. Those it took in don't.
#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn messages_an_agent_never_took_in_go_back_when_its_gone() {
    let runs_a_call = |thread: &TestThread| {
        thread
            .thread
            .entries()
            .iter()
            .any(|entry| matches!(entry, Entry::ToolCall(tool_call) if tool_call.is_running()))
    };
    for reloads in [false, true] {
        let Some(command) = v2_mock_agent(&[]) else {
            return;
        };
        let mut thread = start(command, None);
        thread
            .wait_until(|thread| thread.status() == &ConnectionStatus::Ready)
            .await;
        // It takes in what's sent into this turn only once it ends.
        thread.update(|thread| thread.send("permission".into()));
        thread
            .wait_until(|thread| !thread.state.permission_requests.is_empty())
            .await;
        let agent = projects::ThreadCreator::Thread(projects::ThreadId(9));
        thread.update(|thread| {
            for (id, text) in [(3, "use tabs"), (4, "and spaces")] {
                thread.show_steering(QueuedMessage {
                    id,
                    prompt: agentz_protocol::PromptPart::text(text),
                    message_id: None,
                });
                thread.steer(id, text.into());
            }
            thread.steer_from("the API moved".into(), agent);
        });
        assert_eq!(thread.thread.state.steering_messages.len(), 2);
        assert!(runs_a_call(&thread));

        if reloads {
            thread.update(AgentThread::reload);
        } else {
            kill_agent(&thread);
            thread.wait_until(AgentThread::has_failed).await;
        }
        assert!(thread.thread.state.steering_messages.is_empty());
        // Nor does what the turn ran go on.
        assert!(!runs_a_call(&thread));
        let returned: Vec<&ReturnedMessage> = thread
            .events
            .iter()
            .filter_map(|event| match event {
                AgentThreadEvent::MessagesReturned(messages) => Some(messages),
                _ => None,
            })
            .flatten()
            .collect();
        assert_eq!(
            returned,
            [
                &ReturnedMessage::Queued(3),
                &ReturnedMessage::Queued(4),
                &ReturnedMessage::FromAgent {
                    text: "the API moved".into(),
                    from: agent,
                    notice: false,
                },
            ]
        );
        assert_eq!(user_messages(&thread.thread), ["permission"]);
        let turn = thread.thread.state.finished_turns.last().expect("the turn");
        assert_eq!(
            turn.outcome,
            if reloads {
                TurnOutcome::Stopped
            } else {
                TurnOutcome::Failed
            }
        );
    }
}
