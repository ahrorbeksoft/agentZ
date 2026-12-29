//! Tests of the user's answers: to permission requests, questions and forms, and retrying a
//! failed turn.

use super::*;

/// A turn that fails, as on a lost connection, keeps its message and error, and Retry sends
/// the message again. A reload keeps the message but not the error, which was the old
/// agent's.
#[tokio::test(flavor = "multi_thread")]
async fn a_failed_turn_is_retried() {
    let history_dir = tempfile::tempdir().expect("temp dir");
    let history_file = history_dir
        .path()
        .join("history.json")
        .to_string_lossy()
        .into_owned();
    // The reloaded agent loads the session.
    let Some(command) = mock_agent(&[history_file]) else {
        return;
    };
    let mut thread = start(command, None);
    thread
        .wait_until(|thread| thread.status() == &ConnectionStatus::Ready)
        .await;
    thread.update(|thread| thread.send("network-error".into()));
    thread
        .wait_until(|thread| {
            !thread.is_working() && thread.failed_message() == Some(FailedMessage::TurnFailed)
        })
        .await;
    assert_eq!(
        thread.thread.turn_error().map(|error| error.as_ref()),
        Some("API Error: Connection error.")
    );

    thread.update(AgentThread::reload);
    thread
        .wait_until(|thread| thread.status() == &ConnectionStatus::Ready)
        .await;
    assert_eq!(
        thread.thread.failed_message(),
        Some(FailedMessage::TurnFailed)
    );
    assert_eq!(thread.thread.turn_error(), None);

    // The restarted mock fails it once more, then takes it.
    thread.update(AgentThread::retry_message);
    assert_eq!(thread.thread.turn_error(), None);
    assert_eq!(thread.thread.failed_message(), None);
    thread
        .wait_until(|thread| {
            !thread.is_working() && thread.failed_message() == Some(FailedMessage::TurnFailed)
        })
        .await;
    thread.update(AgentThread::retry_message);
    thread
        .wait_until(|thread| {
            !thread.is_working()
                && last_agent_message(thread).is_some_and(|text| text.contains("Echo"))
        })
        .await;
    assert_eq!(thread.thread.failed_message(), None);
    assert_eq!(thread.thread.turn_error(), None);
    assert_eq!(user_messages(&thread.thread), ["network-error"]);
    // Each try's reply is its own.
    assert_eq!(
        agent_messages(&thread.thread),
        ["Let me", "Let me", "Echo: network-error"]
    );
}

/// A form the agent asks to fill in during a turn.
#[tokio::test(flavor = "multi_thread")]
async fn answers_a_form_elicitation() {
    let Some(command) = mock_agent(&[]) else {
        return;
    };
    let mut thread = start(command, None);
    thread
        .wait_until(|thread| thread.status() == &ConnectionStatus::Ready)
        .await;
    thread.update(|thread| thread.send("form".into()));
    thread
        .wait_until(|thread| !thread.elicitations().is_empty())
        .await;
    let elicitation = thread.thread.elicitations()[0].clone();
    let acp::ElicitationMode::Form(form) = &elicitation.request.mode else {
        panic!("expected a form, got {:?}", elicitation.request.mode);
    };
    assert_eq!(form.requested_schema.properties.len(), 4);
    let content: std::collections::BTreeMap<_, _> = [
        (
            "name".to_string(),
            acp::ElicitationContentValue::String("Ada".into()),
        ),
        (
            "times".to_string(),
            acp::ElicitationContentValue::Integer(2),
        ),
    ]
    .into_iter()
    .collect();
    thread.update(|thread| {
        thread.respond_to_elicitation(
            elicitation.id,
            acp::ElicitationAction::Accept(acp::ElicitationAcceptAction::new().content(content)),
        )
    });
    thread.wait_until(|thread| !thread.is_working()).await;
    assert!(thread.thread.elicitations().is_empty());
    assert_eq!(
        agent_text(&thread.thread),
        r#"Form: accept {"name": "Ada", "times": 2}"#
    );
}

fn tool_call_answer(thread: &ThreadView, title: &str) -> Option<ToolAnswer> {
    thread.entries().iter().find_map(|entry| match entry {
        Entry::ToolCall(tool_call) if tool_call.title == title => tool_call.answer.clone(),
        _ => None,
    })
}

/// Claude Agent's question, a form tied to its "Asking for your input" tool call: the
/// answer stays on the tool call, naming the question by its header, as the user's choice
/// and their own words.
#[tokio::test(flavor = "multi_thread")]
async fn a_questions_answer_stays_on_its_tool_call() {
    let Some(command) = mock_agent(&[]) else {
        return;
    };
    let mut thread = start(command, None);
    thread
        .wait_until(|thread| thread.status() == &ConnectionStatus::Ready)
        .await;
    thread.update(|thread| thread.send("question".into()));
    thread
        .wait_until(|thread| !thread.elicitations().is_empty())
        .await;
    let elicitation = thread.thread.elicitations()[0].clone();
    assert!(elicitation.tool_call_id().is_some());
    let content: std::collections::BTreeMap<_, _> = [
        (
            "question_0".to_string(),
            acp::ElicitationContentValue::String("Design round first (Recommended)".into()),
        ),
        (
            "question_0_custom".to_string(),
            acp::ElicitationContentValue::String("keep Zed's icons".into()),
        ),
    ]
    .into_iter()
    .collect();
    thread.update(|thread| {
        thread.respond_to_elicitation(
            elicitation.id,
            acp::ElicitationAction::Accept(acp::ElicitationAcceptAction::new().content(content)),
        )
    });
    thread.wait_until(|thread| !thread.is_working()).await;
    assert_eq!(
        tool_call_answer(&thread.thread, "Asking for your input"),
        Some(ToolAnswer::Answered {
            asked: Some("Approach".into()),
            answers: vec!["Design round first, keep Zed's icons".into()],
        })
    );
}

/// Both of an agent's questions are answered: a choice for one, the cases ticked for the
/// other, and the reply the agent sees carries both fields.
#[tokio::test(flavor = "multi_thread")]
async fn two_questions_keep_both_answers() {
    let Some(command) = mock_agent(&[]) else {
        return;
    };
    let mut thread = start(command, None);
    thread
        .wait_until(|thread| thread.status() == &ConnectionStatus::Ready)
        .await;
    thread.update(|thread| thread.send("questions".into()));
    thread
        .wait_until(|thread| !thread.elicitations().is_empty())
        .await;
    let elicitation = thread.thread.elicitations()[0].clone();
    let content: std::collections::BTreeMap<_, _> = [
        (
            "question_0".to_string(),
            acp::ElicitationContentValue::String("Jest".into()),
        ),
        (
            "question_1".to_string(),
            acp::ElicitationContentValue::StringArray(vec!["Discounts".into(), "Rounding".into()]),
        ),
    ]
    .into_iter()
    .collect();
    thread.update(|thread| {
        thread.respond_to_elicitation(
            elicitation.id,
            acp::ElicitationAction::Accept(acp::ElicitationAcceptAction::new().content(content)),
        )
    });
    thread.wait_until(|thread| !thread.is_working()).await;
    assert_eq!(
        tool_call_answer(&thread.thread, "Asking for your input"),
        Some(ToolAnswer::Answered {
            asked: Some("Test runner, Cases".into()),
            answers: vec!["Jest".into(), "Discounts, Rounding".into()],
        })
    );
    let reply = agent_text(&thread.thread);
    assert!(reply.contains("question_0"), "{reply}");
    assert!(reply.contains("question_1"), "{reply}");
}

/// A tool call the agent shows only to ask permission for, and says nothing more of, ends with
/// its turn rather than counting on under it: done, or failed once denied.
#[tokio::test(flavor = "multi_thread")]
async fn a_call_shown_only_to_ask_ends_with_its_turn() {
    for (option, status) in [
        ("allow", acp::ToolCallStatus::Completed),
        ("deny", acp::ToolCallStatus::Failed),
    ] {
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
        let tool_call_id = thread.thread.state.permission_requests[0]
            .tool_call_id
            .clone();
        thread.update(|thread| {
            thread.respond_to_permission(&tool_call_id, acp::PermissionOptionId::new(option))
        });
        thread.wait_until(|thread| !thread.is_working()).await;
        let tool_call = thread
            .thread
            .entries()
            .iter()
            .find_map(|entry| match entry {
                Entry::ToolCall(tool_call) if tool_call.id == tool_call_id => Some(tool_call),
                _ => None,
            })
            .expect("the tool call");
        assert_eq!(tool_call.status, status, "{option}");
        assert_eq!(tool_call.duration, None);
    }
}

/// The permission option chosen stays on its tool call, and a No ends it failed.
#[tokio::test(flavor = "multi_thread")]
async fn a_permissions_answer_stays_on_its_tool_call() {
    let Some(command) = mock_agent(&[]) else {
        return;
    };
    let mut thread = start(command, None);
    thread
        .wait_until(|thread| thread.status() == &ConnectionStatus::Ready)
        .await;
    for (option, kind) in [
        ("allow-with-updates", acp::PermissionOptionKind::AllowAlways),
        ("reject", acp::PermissionOptionKind::RejectOnce),
    ] {
        thread.update(|thread| thread.send("run-tests".into()));
        thread
            .wait_until(|thread| !thread.state.permission_requests.is_empty())
            .await;
        let tool_call_id = thread.thread.state.permission_requests[0]
            .tool_call_id
            .clone();
        thread.update(|thread| {
            thread.respond_to_permission(&tool_call_id, acp::PermissionOptionId::new(option))
        });
        thread.wait_until(|thread| !thread.is_working()).await;
        let tool_call = thread
            .thread
            .entries()
            .iter()
            .find_map(|entry| match entry {
                Entry::ToolCall(tool_call) if tool_call.id == tool_call_id => Some(tool_call),
                _ => None,
            })
            .expect("the tool call");
        let Some(ToolAnswer::Chose(chosen)) = &tool_call.answer else {
            panic!("expected a choice, got {:?}", tool_call.answer);
        };
        assert_eq!(chosen.kind, kind);
        assert_eq!(
            tool_call.answer.as_ref().is_some_and(ToolAnswer::is_denied),
            tool_call.status == acp::ToolCallStatus::Failed
        );
    }
}
