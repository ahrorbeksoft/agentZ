//! Tests of secret requests in the conversation (design/secrets): the card in place of its
//! tool call's row, the row once answered, and a subthread's card in its parent.

use std::cell::RefCell;

use agentz_protocol::thread::{SecretRequest, SecretStatus};

use super::*;

const TITLE: &str = "mcp__agentz__agentz_secret_request";

fn secret_call(status: acp::ToolCallStatus) -> Entry {
    Entry::ToolCall(ToolCall {
        raw_input: Some(
            "```json\n{\"label\": \"GitHub token\", \"reason\": \"To push\"}\n```".into(),
        ),
        ..ToolCall::new(
            acp::ToolCallId::new("secret-1"),
            TITLE.into(),
            acp::ToolKind::Other,
            status,
        )
    })
}

fn request(status: SecretStatus) -> SecretRequest {
    SecretRequest {
        id: 1,
        tool_call_id: Some(acp::ToolCallId::new("secret-1")),
        label: "GitHub token".into(),
        reason: "To push the release".into(),
        url: None,
        placeholder: None,
        fields: Vec::new(),
        status,
        asked_at: SystemTime::UNIX_EPOCH,
        answered_at: None,
        files: Vec::new(),
        setting: None,
    }
}

/// Notes every request the client sends and answers it as done.
fn record_requests(
    client: &Entity<ServerClient>,
    cx: &mut VisualTestContext,
) -> Rc<RefCell<Vec<Request>>> {
    let requests: Rc<RefCell<Vec<Request>>> = Rc::default();
    client.update(cx, |client, _| {
        let requests = requests.clone();
        client.answer_for_test(move |request| {
            requests.borrow_mut().push(request.clone());
            Some(Response::Ok)
        })
    });
    requests
}

fn hover(selector: &'static str, cx: &mut VisualTestContext) {
    let bounds = cx
        .debug_bounds(selector)
        .unwrap_or_else(|| panic!("{selector} is shown"));
    cx.simulate_mouse_move(bounds.center(), None, gpui::Modifiers::none());
    cx.run_until_parked();
}

/// While its card waits, the tool call has no row, and what's typed in the card stays out
/// of the composer; Save sends the answer over the thread's client. Answered, the row says
/// "Asked for GitHub token" with how it ended under it, and a saved one's Delete Now
/// deletes its file.
#[gpui::test]
fn a_secret_card_stands_for_its_row_until_answered(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    let client = view.read_with(cx, |view, _| view.client.clone());
    let requests = record_requests(&client, cx);
    thread.update(cx, |thread, cx| {
        thread.set_entries_for_test(
            vec![
                Entry::UserMessage("Ship it".into()),
                secret_call(acp::ToolCallStatus::InProgress),
            ],
            cx,
        );
        thread.set_working_for_test(true, cx);
        thread.update_state_for_test(
            |state| state.secret_requests = vec![request(SecretStatus::Pending)],
            cx,
        );
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("secret-card-1").is_some());
    assert!(cx.debug_bounds("tool-call-row-1").is_none());
    assert!(cx.debug_bounds("work-live-1").is_none());
    assert!(cx.debug_bounds("thinking-live").is_none());

    click("secret-field-1-0", cx);
    cx.simulate_input("ghp_secret");
    let composer = view.read_with(cx, |view, cx| view.composer.read(cx).text().to_string());
    assert_eq!(composer, "", "the composer takes none of it");
    click("secret-save-1", cx);
    let saved = requests
        .borrow()
        .iter()
        .any(|request| matches!(request, Request::AnswerSecretRequest { request: 1, .. }));
    assert!(saved, "{:?}", requests.borrow());

    let deleted_at = crate::clock::now() + Duration::from_secs(60 * 60);
    thread.update(cx, |thread, cx| {
        thread.set_entries_for_test(
            vec![
                Entry::UserMessage("Ship it".into()),
                secret_call(acp::ToolCallStatus::Completed),
            ],
            cx,
        );
        thread.update_state_for_test(
            |state| state.secret_requests = vec![request(SecretStatus::Saved { deleted_at })],
            cx,
        );
    });
    cx.run_until_parked();
    open_work(&view, cx);
    assert!(cx.debug_bounds("secret-card-1").is_none());
    assert!(cx.debug_bounds("tool-call-row-1").is_some());
    let label = view.read_with(cx, |view, cx| {
        let thread = view.thread.read(cx);
        let Some(Entry::ToolCall(tool_call)) = thread.entries().get(1) else {
            return String::new();
        };
        let (kind, sentence) = view.tool_call_kind(tool_call, cx);
        view.tool_call_line(tool_call, &kind, sentence.as_ref(), cx)
            .plain_text()
    });
    assert_eq!(label, "Asked for GitHub token");
    hover("secret-outcome-1", cx);
    click("secret-delete-1", cx);
    let deletes = requests
        .borrow()
        .iter()
        .filter(|request| matches!(request, Request::DeleteSecretFiles { request: 1, .. }))
        .count();
    assert_eq!(deletes, 1);

    for status in [
        SecretStatus::Set,
        SecretStatus::Declined,
        SecretStatus::Cancelled,
        SecretStatus::Deleted,
    ] {
        thread.update(cx, |thread, cx| {
            thread.update_state_for_test(|state| state.secret_requests = vec![request(status)], cx)
        });
        cx.run_until_parked();
        hover("secret-outcome-1", cx);
        assert!(
            cx.debug_bounds("secret-delete-1").is_none(),
            "nothing is kept to delete"
        );
    }
}

/// A setup tool that asked for a setting's secret says under its own row how that ended, with
/// no file to delete.
#[gpui::test]
fn a_settings_secret_shows_under_the_tool_that_asked(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    let call = acp::ToolCallId::new("setting-1");
    let mut asked = request(SecretStatus::Set);
    asked.tool_call_id = Some(call.clone());
    asked.setting = Some(agentz_protocol::thread::SecretSetting {
        tool: "agentz_mcp_server_save".into(),
        arguments: serde_json::json!({"name": "docs"}),
        changes_existing: false,
        kept_in: "Settings › MCP Servers".into(),
        failed: false,
        result: None,
    });
    thread.update(cx, |thread, cx| {
        thread.set_entries_for_test(
            vec![
                Entry::UserMessage("Add the docs server".into()),
                Entry::ToolCall(ToolCall {
                    raw_input: Some(
                        "```json\n{\"name\": \"docs\", \"command\": \"docs-server\"}\n```".into(),
                    ),
                    ..ToolCall::new(
                        call,
                        "mcp__agentz__agentz_mcp_server_save".into(),
                        acp::ToolKind::Other,
                        acp::ToolCallStatus::Completed,
                    )
                }),
            ],
            cx,
        );
        thread.update_state_for_test(|state| state.secret_requests = vec![asked], cx);
    });
    cx.run_until_parked();
    open_work(&view, cx);
    hover("secret-outcome-1", cx);
    assert!(cx.debug_bounds("secret-delete-1").is_none());
}

/// A subthread's secret request shows in its parent too, headed by the subthread, and is
/// answered over the subthread's own thread.
#[gpui::test]
fn a_subthreads_secret_request_shows_in_its_parent(cx: &mut TestAppContext) {
    let mut snapshot = subthreads_snapshot(&[10]);
    snapshot.awaiting_input_threads = vec![ThreadId(10)];
    let (view, cx) = open_in(snapshot, 2, false, cx);
    let client = view.read_with(cx, |view, _| view.client.clone());
    let requests = record_requests(&client, cx);
    let subthread = cx.update(|_, cx| AgentThread::shared(&client, ThreadId(10), cx));
    subthread.update(cx, |thread, cx| {
        thread.update_state_for_test(
            |state| state.secret_requests = vec![request(SecretStatus::Pending)],
            cx,
        )
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("secret-card-1").is_some());
    click("secret-decline-1", cx);
    let declined = requests.borrow().iter().any(|request| {
        matches!(
            request,
            Request::AnswerSecretRequest {
                connection: agentz_protocol::ConnectionId::Thread(ThreadId(10)),
                answer: agentz_protocol::thread::SecretAnswer::Decline,
                ..
            }
        )
    });
    assert!(declined, "{:?}", requests.borrow());
}
