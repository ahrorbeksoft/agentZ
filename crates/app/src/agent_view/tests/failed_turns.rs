//! Tests of the red box that ends a reply its turn's failure cut short.

use projects::TurnFailure;

use super::*;

const ERROR: &str = "API Error: Connection error.";

fn cut_reply() -> Vec<Entry> {
    vec![
        Entry::UserMessage("Wire the pay button to the API".into()),
        Entry::AgentMessage("I've added the request in `pay.ts`. Next I'll".into()),
    ]
}

/// Has the thread's turn over `entries` fail, the agent still running.
fn fail(
    view: &Entity<AgentView>,
    entries: Vec<Entry>,
    kind: TurnFailure,
    error: &str,
    cx: &mut VisualTestContext,
) {
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    thread.update(cx, |thread, cx| {
        thread.set_entries_for_test(entries, cx);
        thread.set_status_for_test(ConnectionStatus::Ready, cx);
        thread.fail_turn_for_test(kind, error, cx);
    });
    cx.run_until_parked();
}

fn retries(view: &Entity<AgentView>, cx: &mut VisualTestContext) -> usize {
    let client = view.read_with(cx, |view, _| view.client.clone());
    sent(&client, cx)
        .iter()
        .filter(|request| matches!(request, Request::RetryMessage(_)))
        .count()
}

/// The box is right under the reply, one line, with Retry and Copy, on a MacBook and an
/// ultrawide window. Nothing is over the composer or under the user's message.
#[gpui::test]
fn a_failed_reply_ends_in_a_box(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    fail(&view, cut_reply(), TurnFailure::ConnectionLost, ERROR, cx);
    for width in [1440., 3440.] {
        cx.simulate_resize(gpui::size(px(width), px(900.)));
        cx.run_until_parked();
        let reply = cx.debug_bounds("agent-message-1").expect("the reply");
        let failed = cx.debug_bounds("failed-turn-0").expect("the box");
        assert_eq!(failed.size.height, px(40.), "one line at {width}");
        assert_eq!(failed.left(), reply.left() + px(20.));
        assert_eq!(failed.right(), reply.right() - px(20.));
        assert!(failed.top() >= reply.bottom());
        assert!(failed.top() - reply.bottom() <= px(8.), "at {width}");
        let retry = cx.debug_bounds("retry-turn").expect("Retry");
        let copy = cx.debug_bounds("copy-failure-0").expect("Copy");
        assert!(failed.contains(&retry.center()) && failed.contains(&copy.center()));
        assert!(retry.right() < copy.left());
        let footer = cx.debug_bounds("reply-footer-1").expect("the footer");
        assert!(footer.top() >= failed.bottom());
    }
    assert!(cx.debug_bounds("composer-error").is_none());
    assert!(cx.debug_bounds("message-not-sent").is_none());

    click_on("copy-failure-0", cx);
    let copied = cx.read_from_clipboard().and_then(|item| item.text());
    assert_eq!(copied.as_deref(), Some(ERROR));
    cx.executor().advance_clock(Duration::from_secs(3));
    cx.run_until_parked();
    click_on("retry-turn", cx);
    assert_eq!(retries(&view, cx), 1);
}

/// Text too long to stand beside the buttons takes more lines, all of it in the box.
#[gpui::test]
fn a_box_grows_with_its_words(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    let error = "Unable to connect to API: the connection to api.example.com was reset by the \
                 network while the answer was streaming in, after three tries.";
    fail(&view, cut_reply(), TurnFailure::ConnectionLost, error, cx);
    cx.simulate_resize(gpui::size(px(560.), px(900.)));
    cx.run_until_parked();
    let failed = cx.debug_bounds("failed-turn-0").expect("the box");
    let words = cx.debug_bounds("failed-turn-error-0").expect("the error");
    let retry = cx.debug_bounds("retry-turn").expect("Retry");
    assert!(failed.size.height > px(40.));
    assert!(words.top() >= failed.top() && words.bottom() <= failed.bottom());
    assert!(words.right() <= retry.left(), "{words:?} {retry:?}");
    assert!(
        (retry.center().y - failed.top() - px(20.)).abs() <= px(1.),
        "the buttons stay on the first line"
    );
}

/// As a Retry runs, the box stays where it is, without its button, and the new reply comes
/// below it.
#[gpui::test]
fn a_retry_goes_on_below_the_box(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    fail(&view, cut_reply(), TurnFailure::ConnectionLost, ERROR, cx);
    let reply = cx.debug_bounds("agent-message-1").expect("the reply");
    let failed = cx.debug_bounds("failed-turn-0").expect("the box");
    let gap = failed.top() - reply.top();
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    thread.update(cx, |thread, cx| {
        thread.update_state_for_test(
            |state| {
                state.failed_message = None;
                state.turn_error = None;
            },
            cx,
        );
        thread.set_working_for_test(true, cx);
    });
    cx.run_until_parked();
    let reply = cx.debug_bounds("agent-message-1").expect("the reply");
    let failed = cx.debug_bounds("failed-turn-0").expect("the box stays");
    assert_eq!(failed.top() - reply.top(), gap);
    assert_eq!(failed.size.height, px(40.));
    assert!(cx.debug_bounds("retry-turn").is_none());

    let mut entries = cut_reply();
    entries.push(Entry::AgentMessage("call it from the button.".into()));
    thread.update(cx, |thread, cx| thread.set_entries_for_test(entries, cx));
    cx.run_until_parked();
    let failed = cx.debug_bounds("failed-turn-0").expect("the box");
    let more = cx.debug_bounds("agent-message-2").expect("the new reply");
    assert!(more.top() >= failed.bottom());
}

/// A message with no reply at all is "Not sent" with the one Retry, and the box says why.
#[gpui::test]
fn a_message_with_no_reply_is_not_sent(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    let entries = vec![Entry::UserMessage("Build it".into())];
    fail(&view, entries, TurnFailure::ConnectionLost, ERROR, cx);
    assert!(cx.debug_bounds("message-not-sent").is_some());
    assert!(cx.debug_bounds("failed-turn-0").is_some());
    assert!(cx.debug_bounds("copy-failure-0").is_some());
    assert!(cx.debug_bounds("retry-turn").is_none());
    assert!(cx.debug_bounds("composer-error").is_none());
    click_on("retry-message", cx);
    assert_eq!(retries(&view, cx), 1);

    // The login's own notice says it needs one.
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    thread.update(cx, |thread, cx| {
        thread.fail_turn_for_test(TurnFailure::LoginNeeded, "Authentication required", cx)
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("message-not-sent").is_some());
    assert!(cx.debug_bounds("failed-turn-0").is_none());
    assert!(cx.debug_bounds("failed-turn-1").is_none());
}

/// An agent that stopped in the middle of its reply says so there alone, and Retry starts it
/// again. One that never started has its callout.
#[gpui::test]
fn an_agent_that_stopped_is_retried_from_the_box(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    let error = "The agent exited: signal 9";
    fail(&view, cut_reply(), TurnFailure::AgentStopped, error, cx);
    thread.update(cx, |thread, cx| {
        thread.set_status_for_test(ConnectionStatus::Failed(error.into()), cx)
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("composer-error").is_none());
    click_on("retry-turn", cx);
    assert_eq!(retries(&view, cx), 1);

    // Its message waits under the callout, for the same Retry.
    thread.update(cx, |thread, cx| {
        thread.set_entries_for_test(vec![Entry::UserMessage("Build it".into())], cx);
        thread.fail_turn_for_test(TurnFailure::CouldNotStart, "No such file", cx)
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("composer-error").is_some());
    click_on("retry-message", cx);
    assert_eq!(retries(&view, cx), 2);
}

/// At a usage limit the notice over the composer says it, and the box waits for the read
/// that brings the notice rather than showing for a moment. Closed, the box has the Retry.
#[gpui::test]
fn the_limit_notice_stands_for_the_box(cx: &mut TestAppContext) {
    use agentz_protocol::accounts::{AccountStatus, StatusRead};

    let (view, cx) = open(2, false, cx);
    let client = view.read_with(cx, |view, _| view.client.clone());
    let read = |used_percent: f64, read_at| {
        first_account(Some(StatusRead {
            status: AccountStatus {
                windows: vec![LimitWindow {
                    label: "5-hour".into(),
                    used_percent,
                    resets_at: Some(crate::clock::now() + Duration::from_secs(2 * 60 * 60)),
                    length: None,
                }],
                ..AccountStatus::default()
            },
            read_at,
        }))
    };
    let set_read = |accounts: AgentAccounts, cx: &mut VisualTestContext| {
        client.update(cx, |client, cx| {
            client.set_accounts_for_test([(AgentId::new("mock"), accounts)].into(), cx)
        });
        cx.run_until_parked();
    };
    let before = crate::clock::now() - Duration::from_secs(60);
    set_read(read(90., before), cx);
    fail(
        &view,
        cut_reply(),
        TurnFailure::LimitReached,
        "Usage limit reached",
        cx,
    );
    assert!(cx.debug_bounds("limit-notice").is_none());
    assert!(
        cx.debug_bounds("failed-turn-0").is_none(),
        "it waits for the account's read"
    );

    set_read(read(100., crate::clock::now()), cx);
    assert!(cx.debug_bounds("limit-notice").is_some());
    assert!(cx.debug_bounds("failed-turn-0").is_none());
    assert!(cx.debug_bounds("message-not-sent").is_none());

    click_on("limit-notice-dismiss", cx);
    assert!(cx.debug_bounds("limit-notice").is_none());
    assert!(cx.debug_bounds("failed-turn-0").is_some());
    assert!(cx.debug_bounds("retry-turn").is_some());
}
