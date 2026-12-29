//! Tests of the notices in the conversation: the agent's notices and compactions (with the
//! panel's context row, which compacts), failed and lost messages, logins, and archived and
//! starting threads.

use super::*;

/// The agent's notices stack above the composer until each is dismissed, which only the
/// server hears. A compaction is a divider that opens what the agent kept in place, and
/// hides "Working for…" while it runs. The panel's context bar sends the agent's compact
/// command.
#[gpui::test]
fn shows_the_agents_notices_and_compactions(cx: &mut TestAppContext) {
    use agentz_protocol::thread::{Compaction, ContextUsage, SessionNotice};

    let (view, cx) = open(1, false, cx);
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    let client = view.read_with(cx, |view, _| view.client.clone());
    thread.update(cx, |thread, cx| {
        thread.set_entries_for_test(vec![Entry::UserMessage("Fix the login".into())], cx);
        thread.update_state_for_test(
            |state| {
                state.notices = vec![
                    SessionNotice {
                        id: 3,
                        severity: acp::NoticeSeverity::Warning,
                        title: "MCP server unavailable".into(),
                        description: Some("Continuing without it.".into()),
                    },
                    SessionNotice {
                        id: 4,
                        severity: acp::NoticeSeverity::Other("maintenance".into()),
                        title: "Scheduled maintenance".into(),
                        description: None,
                    },
                ]
            },
            cx,
        )
    });
    cx.run_until_parked();
    let first = cx.debug_bounds("session-notice-3").expect("the first");
    let second = cx.debug_bounds("session-notice-4").expect("the second");
    assert!(first.bottom() <= second.top(), "oldest first");
    click_on("dismiss-session-notice-3", cx);
    assert!(
        sent(&client, cx)
            .iter()
            .any(|request| matches!(request, Request::DismissNotice { notice: 3, .. }))
    );

    let mut compaction = Compaction::new(acp::CompactionId::new("compaction-1"));
    thread.update(cx, |thread, cx| {
        thread.set_entries_for_test(
            vec![
                Entry::UserMessage("/compact".into()),
                Entry::Compaction(compaction.clone()),
            ],
            cx,
        );
        thread.set_working_for_test(true, cx);
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("compaction-1").is_some());
    assert!(view.read_with(cx, |view, _| !view.rows.contains(&Row::Thinking)));

    compaction.status = acp::CompactionStatus::Completed;
    compaction.summary = "Kept the plan.".into();
    thread.update(cx, |thread, cx| {
        thread.set_working_for_test(false, cx);
        thread.set_entries_for_test(
            vec![
                Entry::UserMessage("/compact".into()),
                Entry::Compaction(compaction),
            ],
            cx,
        );
    });
    cx.run_until_parked();
    click_on("compaction-line-1", cx);
    assert!(view.read_with(cx, |view, _| view.expanded_compactions.contains(&1)));
    // The completed summary appends to the empty markdown made while the compaction ran.
    cx.executor()
        .advance_clock(super::super::entries::MARKDOWN_APPEND_DELAY);
    cx.run_until_parked();
    let line = cx.debug_bounds("compaction-line-1").expect("the line");
    let card = cx.debug_bounds("compaction-card-1").expect("the summary");
    assert!(card.top() >= line.bottom(), "{card:?} under {line:?}");
    assert!(
        cx.debug_bounds("compaction-show-less-1").is_none(),
        "a short summary closes by its line alone"
    );
    // The line closes it again.
    click_on("compaction-line-1", cx);
    assert!(cx.debug_bounds("compaction-card-1").is_none());

    thread.update(cx, |thread, cx| {
        thread.update_state_for_test(
            |state| {
                state.usage = Some(ContextUsage {
                    used: 174_000,
                    size: 200_000,
                });
                state.available_commands = vec![acp::AvailableCommand::new(
                    "compact",
                    "Summarize the conversation",
                )];
            },
            cx,
        )
    });
    cx.simulate_resize(gpui::size(px(1200.), px(800.)));
    cx.run_until_parked();
    // The context is a bar in the details card, and with the agent's compact command, a
    // click on it opens a menu that compacts.
    let bar = cx
        .debug_bounds("inspector-context")
        .expect("the context bar");
    let card = cx
        .debug_bounds("thread-inspector")
        .expect("the details card");
    assert!(card.contains(&bar.center()));
    click_on("inspector-context", cx);
    let compactions = |client: &Entity<ServerClient>, cx: &mut VisualTestContext| {
        sent(client, cx)
            .iter()
            .filter(|request| {
                matches!(
                    request,
                    Request::Prompt { prompt, .. } if *prompt == PromptPart::text("/compact")
                )
            })
            .count()
    };
    assert_eq!(compactions(&client, cx), 0, "a click alone doesn't compact");
    click_on("MENU_ITEM-Compact Context", cx);
    assert_eq!(compactions(&client, cx), 1);

    // While the agent compacts, the bar says so.
    let mut compaction = Compaction::new(acp::CompactionId::new("compaction-now"));
    compaction.status = acp::CompactionStatus::InProgress;
    thread.update(cx, |thread, cx| {
        let mut entries = thread.entries().to_vec();
        entries.push(Entry::Compaction(compaction));
        thread.set_entries_for_test(entries, cx)
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("inspector-context-compacting").is_some());
}

/// Hovering the panel's context row says what the thread has cost, a fraction of a cent too,
/// where the agent reports it.
#[gpui::test]
fn the_context_row_says_what_the_thread_has_cost(cx: &mut TestAppContext) {
    use agentz_protocol::thread::ContextUsage;

    let (view, cx) = open(2, false, cx);
    cx.simulate_resize(gpui::size(px(1200.), px(800.)));
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    for (amount, cost) in [
        (1.254, "inspector-context-cost-1.25 USD"),
        (0.0042, "inspector-context-cost-0.0042 USD"),
    ] {
        thread.update(cx, |thread, cx| {
            thread.set_entries_for_test(vec![Entry::UserMessage("Fix the login".into())], cx);
            thread.update_state_for_test(
                |state| {
                    state.usage = Some(ContextUsage {
                        used: 20_000,
                        size: 200_000,
                    });
                    state.cost = Some(acp::Cost::new(amount, "USD"));
                },
                cx,
            )
        });
        cx.simulate_mouse_move(gpui::point(px(4.), px(4.)), None, gpui::Modifiers::none());
        cx.run_until_parked();
        assert!(cx.debug_bounds(cost).is_none());
        hover("inspector-context", cx);
        cx.executor().advance_clock(Duration::from_secs(1));
        cx.run_until_parked();
        assert!(cx.debug_bounds(cost).is_some(), "{cost}");
    }
}

/// Opening a compaction at the end of a conversation taller than the view scrolls its
/// summary into view instead of leaving it clipped under "Scroll to End".
#[gpui::test]
fn an_opened_compaction_scrolls_into_view(cx: &mut TestAppContext) {
    use agentz_protocol::thread::Compaction;

    let (view, cx) = open(2, false, cx);
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    let mut entries = Vec::new();
    for index in 0..20 {
        entries.push(Entry::UserMessage(format!("Fix part {index}")));
        entries.push(Entry::AgentMessage(format!("Fixed part {index}.")));
    }
    entries.push(Entry::UserMessage("/compact".into()));
    let compaction_index = entries.len();
    let mut compaction = Compaction::new(acp::CompactionId::new("compaction-tall"));
    compaction.status = acp::CompactionStatus::Completed;
    compaction.summary = "Kept the plan.

- The cart tests still fail.
- The checkout copy is done.
- Next, fix the discount rounding."
        .into();
    entries.push(Entry::Compaction(compaction));
    thread.update(cx, |thread, cx| thread.set_entries_for_test(entries, cx));
    cx.simulate_resize(gpui::size(px(1200.), px(500.)));
    cx.run_until_parked();

    assert_eq!(compaction_index, 41);
    click_on("compaction-line-41", cx);
    cx.executor()
        .advance_clock(super::super::entries::MARKDOWN_APPEND_DELAY);
    cx.run_until_parked();
    let card = cx.debug_bounds("compaction-card-41").expect("the summary");
    let conversation = cx
        .debug_bounds("agent-conversation")
        .expect("the conversation");
    assert!(
        card.bottom() <= conversation.bottom(),
        "{card:?} outside {conversation:?}"
    );
    assert!(cx.debug_bounds("scroll-to-end").is_none());
}

/// A compaction's summary taller than the conversation's view ends in Show Less, so it can be
/// closed from its end.
#[gpui::test]
fn a_summary_taller_than_the_view_closes_from_its_end(cx: &mut TestAppContext) {
    use agentz_protocol::thread::Compaction;

    let (view, cx) = open(2, false, cx);
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    let mut compaction = Compaction::new(acp::CompactionId::new("compaction-tall"));
    compaction.status = acp::CompactionStatus::Completed;
    compaction.summary = "- Kept a part of the plan.\n".repeat(60);
    let mut entries = vec![
        Entry::UserMessage("/compact".into()),
        Entry::Compaction(compaction),
    ];
    for index in 0..20 {
        entries.push(Entry::UserMessage(format!("Fix part {index}")));
        entries.push(Entry::AgentMessage(format!("Fixed part {index}.")));
    }
    thread.update(cx, |thread, cx| thread.set_entries_for_test(entries, cx));
    cx.simulate_resize(gpui::size(px(1200.), px(500.)));
    cx.run_until_parked();
    // The conversation opens at its end.
    view.update(cx, |view, cx| {
        view.list_state.scroll_to(gpui::ListOffset {
            item_ix: 0,
            offset_in_item: px(0.),
        });
        cx.notify();
    });
    cx.run_until_parked();
    click_on("compaction-line-1", cx);
    cx.run_until_parked();
    let height = cx
        .debug_bounds("compaction-1")
        .expect("the compaction")
        .size
        .height;
    view.update(cx, |view, cx| {
        view.list_state.scroll_to(gpui::ListOffset {
            item_ix: view.entry_row(1),
            offset_in_item: height - px(200.),
        });
        cx.notify();
    });
    cx.run_until_parked();
    click_on("compaction-show-less-1", cx);
    assert!(cx.debug_bounds("compaction-card-1").is_none());
    // Its line stays in view, not what comes after it.
    let line = cx.debug_bounds("compaction-line-1").expect("the line");
    let conversation = cx
        .debug_bounds("agent-conversation")
        .expect("the conversation");
    assert!(conversation.contains(&line.center()), "{line:?}");
}

/// An archived thread takes no messages, so there's nothing to start.
#[gpui::test]
fn an_archived_thread_shows_its_conversation(cx: &mut TestAppContext) {
    let (_, cx) = open(2, true, cx);
    assert!(cx.debug_bounds("new-thread").is_none());
}

/// An error callout copies its error and closes for this view, coming back when the error changes.
#[gpui::test]
fn an_error_callout_copies_and_dismisses(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    thread.update(cx, |thread, cx| {
        thread.set_entries_for_test(vec![Entry::UserMessage("Build it".into())], cx);
        thread.set_status_for_test(ConnectionStatus::Failed("No such file".into()), cx);
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("copy-error").is_some());
    assert!(cx.debug_bounds("dismiss-error").is_some());

    click_on("copy-error", cx);
    let copied = cx.read_from_clipboard().and_then(|item| item.text());
    assert_eq!(copied.as_deref(), Some("No such file"));
    cx.executor().advance_clock(Duration::from_secs(3));
    cx.run_until_parked();

    click_on("dismiss-error", cx);
    assert!(cx.debug_bounds("copy-error").is_none());
    assert!(cx.debug_bounds("dismiss-error").is_none());

    thread.update(cx, |thread, cx| {
        thread.set_status_for_test(ConnectionStatus::Failed("Permission denied".into()), cx)
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("copy-error").is_some());
    assert!(cx.debug_bounds("dismiss-error").is_some());

    // Tried again, the same failure shows again.
    click_on("dismiss-error", cx);
    assert!(cx.debug_bounds("copy-error").is_none());
    for status in [
        ConnectionStatus::Connecting,
        ConnectionStatus::Failed("Permission denied".into()),
    ] {
        thread.update(cx, |thread, cx| thread.set_status_for_test(status, cx));
        cx.run_until_parked();
    }
    assert!(cx.debug_bounds("copy-error").is_some());
}

/// A closed error uncovers the one behind it, and one that happens again after it was closed
/// shows again.
#[gpui::test]
fn a_dismissed_error_hides_no_other(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    thread.update(cx, |thread, cx| {
        thread.set_entries_for_test(vec![Entry::UserMessage("Build it".into())], cx);
        thread.set_status_for_test(ConnectionStatus::Failed("No such file".into()), cx);
    });
    let opening_failed = |cx: &mut VisualTestContext| {
        view.update(cx, |view, cx| {
            view.continue_error = Some("Couldn't open in Zed: it isn't running".into());
            cx.notify();
        });
        cx.run_until_parked();
    };
    let copied = |cx: &mut VisualTestContext| {
        click_on("copy-error", cx);
        let copied = cx.read_from_clipboard().and_then(|item| item.text());
        cx.executor().advance_clock(Duration::from_secs(3));
        cx.run_until_parked();
        copied
    };
    opening_failed(cx);
    view.update(cx, |view, cx| {
        view.attachment_error = Some("The picture is too big".into());
        cx.notify();
    });
    cx.run_until_parked();
    for error in [
        "No such file",
        "Couldn't open in Zed: it isn't running",
        "The picture is too big",
    ] {
        assert_eq!(copied(cx).as_deref(), Some(error));
        click_on("dismiss-error", cx);
    }
    assert!(cx.debug_bounds("composer-error").is_none());

    opening_failed(cx);
    assert_eq!(
        copied(cx).as_deref(),
        Some("Couldn't open in Zed: it isn't running")
    );
}

/// A JSON error shows its message and status, cut to that until Show Full Error opens the
/// rest, and Show Less closes it; Copy copies all of it. A short error has nothing to open.
#[gpui::test]
fn a_long_error_is_cut_until_opened(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    let error = "API Error: 529 {\"type\":\"error\",\"error\":{\"type\":\"overloaded_error\",\
                 \"message\":\"Overloaded\"},\"request_id\":\"req_011CX4qJ7v2bNfQ8sTzK1mPa\"}\n\
                 \x20 at APIClient.makeStatusError (node_modules/@anthropic-ai/sdk/core.js:312:21)\n\
                 \x20 at APIClient.makeRequest (node_modules/@anthropic-ai/sdk/core.js:376:24)\n\
                 \x20 at process.processTicksAndRejections (node:internal/process/task_queues:95:5)";
    thread.update(cx, |thread, cx| {
        thread.set_entries_for_test(vec![Entry::UserMessage("Build it".into())], cx);
        thread.set_status_for_test(ConnectionStatus::Ready, cx);
        thread.set_turn_error_for_test(error, cx);
    });
    cx.run_until_parked();
    let line = cx
        .debug_bounds("error-text")
        .expect("the error")
        .size
        .height;
    assert!(cx.debug_bounds("toggle-full-error").is_some());

    click_on("toggle-full-error", cx);
    let opened = cx
        .debug_bounds("error-text")
        .expect("the error")
        .size
        .height;
    assert!(opened > line * 3., "{opened:?} opened, {line:?} cut");
    click_on("toggle-full-error", cx);
    assert_eq!(
        cx.debug_bounds("error-text")
            .expect("the error")
            .size
            .height,
        line
    );

    click_on("copy-failure-0", cx);
    let copied = cx.read_from_clipboard().and_then(|item| item.text());
    assert_eq!(copied.as_deref(), Some(error));
    cx.executor().advance_clock(Duration::from_secs(3));
    cx.run_until_parked();

    thread.update(cx, |thread, cx| {
        thread.set_turn_error_for_test("API Error: Connection error.", cx)
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("failed-turn-error-1").is_some());
    assert!(cx.debug_bounds("toggle-full-error").is_none());
}

/// A message the agent wanted a login for is marked "Not sent" under it, with Log In, which
/// opens the login's dialog, and Retry once the agent is ready. A message whose turn failed before any reply has it too.
#[gpui::test]
fn failed_messages_have_retry(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    cx.update(|window, cx| {
        let view = view.clone();
        window.replace_root(cx, |_, cx| LoginHost::new(view, cx));
    });
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    let client = view.read_with(cx, |view, _| view.client.clone());
    let retries = |cx: &mut VisualTestContext| {
        sent(&client, cx)
            .iter()
            .filter(|request| matches!(request, Request::RetryMessage(_)))
            .count()
    };
    thread.update(cx, |thread, cx| {
        thread.set_entries_for_test(vec![Entry::UserMessage("Build it".into())], cx);
        thread.update_state_for_test(
            |state| {
                state.status = ConnectionStatus::AuthRequired;
                state.failed_message = Some(FailedMessage::NeedsLogin);
            },
            cx,
        );
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("retry-message").is_none());
    click("log-in-to-send", cx);
    assert!(cx.debug_bounds("login-dialog").is_some());
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert!(cx.debug_bounds("login-dialog").is_none());
    assert_eq!(retries(cx), 0, "not before the agent is logged in");

    thread.update(cx, |thread, cx| {
        thread.set_status_for_test(ConnectionStatus::Ready, cx)
    });
    cx.run_until_parked();
    let retry = cx.debug_bounds("retry-message").expect("Retry");
    cx.simulate_click(retry.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    assert_eq!(retries(cx), 1);

    thread.update(cx, |thread, cx| {
        thread.update_state_for_test(
            |state| {
                state.failed_message = None;
            },
            cx,
        );
        thread.fail_turn_for_test(
            projects::TurnFailure::ConnectionLost,
            "API Error: Connection error.",
            cx,
        );
    });
    cx.run_until_parked();
    let retry = cx.debug_bounds("retry-message").expect("Retry");
    cx.simulate_click(retry.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    assert_eq!(retries(cx), 2);

    // An error with nothing to send again has no Retry.
    thread.update(cx, |thread, cx| {
        thread.update_state_for_test(|state| state.failed_message = None, cx)
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("retry-message").is_none());

    thread.update(cx, |thread, cx| {
        thread.update_state_for_test(|state| state.turn_error = None, cx)
    });
    view.update(cx, |view, cx| {
        view.continue_error = Some("Couldn't continue it".into());
        cx.notify();
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("composer-error").is_some());
    assert!(cx.debug_bounds("retry-turn").is_none());
}

/// An Antigravity `VALIDATION_REQUIRED` turn failure shows a "Verify Google Account" button
/// in its box, and the message keeps its Retry.
#[gpui::test]
fn verification_error_shows_verify_google_account_action(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    thread.update(cx, |thread, cx| {
        thread.set_entries_for_test(vec![Entry::UserMessage("Continue".into())], cx);
        thread.fail_turn_for_test(
            projects::TurnFailure::VerificationNeeded,
            "Verify your Google account, then retry this turn.",
            cx,
        );
        thread.update_state_for_test(
            |state| {
                state.status = ConnectionStatus::Ready;
                let url =
                    "https://accounts.google.com/v3/signin/continue?dsh=S123&flowName=GlifWebSignIn";
                state.verification_url = Some(url.into());
                if let Some(failure) = state
                    .finished_turns
                    .last_mut()
                    .and_then(|turn| turn.failure.as_mut())
                {
                    failure.verification_url = Some(url.into());
                }
            },
            cx,
        );
    });
    cx.run_until_parked();
    assert!(
        cx.debug_bounds("verify-google-account").is_some(),
        "Verify Google Account button should render when verification_url is set"
    );
    assert!(
        cx.debug_bounds("retry-message").is_some(),
        "Retry should stay available under the unsent message"
    );
}

/// A thread whose conversation didn't load says why over the composer, and its message waits
/// for Resend with Context.
#[gpui::test]
fn a_lost_conversation_waits_to_resend_with_context(cx: &mut TestAppContext) {
    use std::cell::RefCell;

    let (view, cx) = open(2, false, cx);
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    let client = view.read_with(cx, |view, _| view.client.clone());
    let requests: Rc<RefCell<Vec<Request>>> = Rc::default();
    client.update(cx, |client, _| {
        let requests = requests.clone();
        client.answer_for_test(move |request| {
            requests.borrow_mut().push(request.clone());
            None
        });
    });
    thread.update(cx, |thread, cx| {
        thread.set_entries_for_test(vec![Entry::UserMessage("Go on".into())], cx);
        thread.update_state_for_test(
            |state| {
                state.status = ConnectionStatus::Ready;
                state.session_restore = Some(SessionRestore::Unavailable);
                state.lost_history = Some(LostHistory::AccountChanged);
                state.failed_message = Some(FailedMessage::LostHistory);
            },
            cx,
        );
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("lost-history-notice").is_some());

    click("retry-message", cx);
    assert!(
        requests
            .borrow()
            .iter()
            .any(|request| matches!(request, Request::RetryMessage(_)))
    );
    thread.update(cx, |thread, cx| {
        thread.update_state_for_test(
            |state| {
                state.lost_history = None;
                state.failed_message = None;
            },
            cx,
        )
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("lost-history-notice").is_none());
}

fn login_methods() -> Vec<acp::AuthMethod> {
    vec![
        acp::AuthMethod::Agent(acp::AuthMethodAgent::new("login", "Log In")),
        acp::AuthMethod::Agent(acp::AuthMethodAgent::new("key", "Use an API key").meta(
            acp::Meta::from_iter([("api-key".to_string(), serde_json::json!({}))]),
        )),
    ]
}

/// The thread's view with the login dialog it opens over it, as the shell shows it.
struct LoginHost {
    view: Entity<AgentView>,
    dialog: Option<(Entity<crate::agent_login::LoginDialog>, Subscription)>,
    _opens: Subscription,
}

impl LoginHost {
    fn new(view: Entity<AgentView>, cx: &mut Context<Self>) -> Self {
        let opens = cx.subscribe(&view, |_, _, event, cx| {
            if let AgentViewEvent::OpenLogin(dialog) = event {
                let host = cx.entity();
                cx.defer({
                    let dialog = dialog.clone();
                    move |cx| host.update(cx, |host, cx| host.show(dialog, cx))
                });
            }
        });
        Self {
            view,
            dialog: None,
            _opens: opens,
        }
    }

    fn show(&mut self, dialog: Entity<crate::agent_login::LoginDialog>, cx: &mut Context<Self>) {
        let dismissed = cx.subscribe(&dialog, |this, _, _: &gpui::DismissEvent, cx| {
            this.dialog = None;
            cx.notify();
        });
        self.dialog = Some((dialog, dismissed));
        cx.notify();
    }
}

impl Render for LoginHost {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let dialog = self.dialog.as_ref().map(|(dialog, _)| dialog.clone());
        div()
            .size_full()
            .child(self.view.clone())
            .children(dialog.map(|dialog| {
                crate::form_fields::keyboard_scope(
                    div().absolute().inset_0().occlude().child(dialog),
                    cx,
                )
            }))
    }
}

fn authenticated_with(
    client: &Entity<ServerClient>,
    method: &str,
    cx: &mut VisualTestContext,
) -> bool {
    sent(client, cx).iter().any(|request| {
        matches!(request, Request::Authenticate { method_id, .. } if method_id.0.as_ref() == method)
    })
}

/// An empty thread's login is a card in its middle: the usual way as its button, the others
/// folded under it, and the one picked shows its step in their place, with Back to them.
#[gpui::test]
fn an_empty_threads_login_is_a_card(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    let client = view.read_with(cx, |view, _| view.client.clone());
    thread.update(cx, |thread, cx| {
        thread.update_state_for_test(
            |state| {
                state.status = ConnectionStatus::AuthRequired;
                state.auth_methods = login_methods();
            },
            cx,
        )
    });
    cx.run_until_parked();
    let card = cx.debug_bounds("login-card").expect("the card");
    assert_eq!(card.size.width, crate::agent_login::CARD_WIDTH);
    cx.simulate_resize(gpui::size(px(400.), px(800.)));
    cx.run_until_parked();
    let narrow = cx.debug_bounds("login-card").expect("the card");
    assert!(
        narrow.left() > px(0.) && narrow.right() < px(400.),
        "{narrow:?}"
    );
    cx.simulate_resize(gpui::size(px(1000.), px(800.)));
    cx.run_until_parked();
    assert!(cx.debug_bounds("login-notice").is_none());
    assert!(cx.debug_bounds("login-back").is_none());
    assert!(cx.debug_bounds("login-method-login").is_some());
    assert!(
        cx.debug_bounds("login-method-key").is_none(),
        "folded until it's asked for"
    );

    // Tab goes from the message box to the card's button and on, and Escape back.
    let composer = view.read_with(cx, |view, cx| view.composer.focus_handle(cx));
    cx.update(|window, cx| window.focus(&composer, cx));
    cx.simulate_keystrokes("tab tab");
    crate::form_fields::press_focused(cx);
    assert!(cx.debug_bounds("login-method-key").is_some());
    cx.simulate_keystrokes("escape");
    cx.update(|window, _| assert!(composer.is_focused(window)));

    click("login-method-key", cx);
    assert!(
        cx.debug_bounds("login-method-login").is_none(),
        "the step takes the methods' place"
    );
    assert!(cx.debug_bounds("login-back").is_some());
    cx.simulate_input("sk-test");
    click("login-submit", cx);
    assert!(authenticated_with(&client, "key", cx));

    click("login-back", cx);
    assert!(cx.debug_bounds("login-method-login").is_some());
    assert!(
        cx.debug_bounds("login-method-key").is_some(),
        "still unfolded, where Back came from"
    );
    assert!(cx.debug_bounds("login-back").is_none());
}

/// In a window too short for it, an empty thread's login scrolls over the composer, from the
/// card's top to its last line.
#[gpui::test]
fn a_login_taller_than_its_room_scrolls(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    thread.update(cx, |thread, cx| {
        thread.update_state_for_test(
            |state| {
                state.status = ConnectionStatus::AuthRequired;
                state.auth_methods = (0..8)
                    .map(|index| {
                        acp::AuthMethod::Agent(acp::AuthMethodAgent::new(
                            format!("way-{index}"),
                            format!("Way {index}"),
                        ))
                    })
                    .collect();
            },
            cx,
        )
    });
    cx.simulate_resize(gpui::size(px(1000.), px(1400.)));
    cx.run_until_parked();
    click("login-other-ways", cx);
    let room = cx.debug_bounds("agent-conversation").expect("its room");
    let card = cx.debug_bounds("login-card").expect("the login");
    assert!(
        (card.center().y - room.center().y).abs() < px(12.),
        "in the middle where it fits: {card:?} in {room:?}"
    );

    cx.simulate_resize(gpui::size(px(1000.), px(420.)));
    cx.run_until_parked();
    let room = cx.debug_bounds("agent-conversation").expect("its room");
    let card = cx.debug_bounds("login-card").expect("the login");
    assert!(card.size.height > room.size.height, "{card:?} in {room:?}");
    assert!(card.top() >= room.top(), "its top shows first: {card:?}");
    cx.simulate_event(gpui::ScrollEvent {
        position: room.center(),
        delta: gpui::ScrollDelta::Pixels(gpui::point(px(0.), px(-10_000.))),
        ..Default::default()
    });
    cx.run_until_parked();
    let card = cx.debug_bounds("login-card").expect("the login");
    assert!(card.bottom() <= room.bottom(), "{card:?} in {room:?}");
}

/// After a message, the login is a notice over the composer, and the message that didn't go is
/// marked under it. Log In opens the login dialog on its ways to log in. Logged in, the dialog says as whom, with Done, and
/// only the mark stays.
#[gpui::test]
fn a_login_after_a_message_opens_in_a_dialog(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    cx.update(|window, cx| {
        let view = view.clone();
        window.replace_root(cx, |_, cx| LoginHost::new(view, cx));
    });
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    let client = view.read_with(cx, |view, _| view.client.clone());
    thread.update(cx, |thread, cx| {
        thread.set_entries_for_test(vec![Entry::UserMessage("Build it".into())], cx);
        thread.update_state_for_test(
            |state| {
                state.status = ConnectionStatus::AuthRequired;
                state.auth_methods = login_methods();
                state.failed_message = Some(FailedMessage::NeedsLogin);
            },
            cx,
        );
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("login-card").is_none());
    assert!(cx.debug_bounds("message-not-sent").is_some());
    assert!(
        cx.debug_bounds("login-dialog").is_none(),
        "it doesn't open by itself"
    );
    let placeholder = view.read_with(cx, |view, cx| {
        view.composer.read(cx).placeholder().to_string()
    });
    assert_eq!(
        placeholder, "Message the agent…",
        "one placeholder in every state"
    );

    click("login-notice-log-in", cx);
    assert!(cx.debug_bounds("login-dialog").is_some());
    assert!(cx.debug_bounds("login-dialog-back").is_none());
    // Tab goes from the button to Other ways, then through what it unfolds.
    cx.simulate_keystrokes("tab tab");
    crate::form_fields::press_focused(cx);
    cx.run_until_parked();
    assert!(cx.debug_bounds("login-method-key").is_some());
    cx.simulate_keystrokes("tab");
    crate::form_fields::press_focused(cx);
    cx.run_until_parked();
    assert!(cx.debug_bounds("login-dialog-log-in").is_some());
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert!(cx.debug_bounds("login-dialog").is_none());

    click("login-notice-log-in", cx);
    click("login-other-ways", cx);
    click("login-method-key", cx);
    click("login-dialog-back", cx);
    assert!(cx.debug_bounds("login-method-key").is_some());
    // The key's field is gone, and Escape still closes the dialog.
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert!(cx.debug_bounds("login-dialog").is_none());

    click("login-notice-log-in", cx);
    click("login-dialog-cancel", cx);
    assert!(cx.debug_bounds("login-dialog").is_none());

    click("login-notice-log-in", cx);
    click("login-method-login", cx);
    assert!(authenticated_with(&client, "login", cx));
    assert!(cx.debug_bounds("login-dialog-back").is_some());
    thread.update(cx, |thread, cx| {
        thread.update_state_for_test(
            |state| {
                state.status = ConnectionStatus::Ready;
                state.auth_status = Some(agentz_protocol::thread::AuthStatus {
                    kind: "account".into(),
                    account: Some(agentz_protocol::thread::AuthAccount {
                        email: Some("alex@hey.com".into()),
                        ..Default::default()
                    }),
                    ..Default::default()
                });
            },
            cx,
        )
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("login-dialog-logged-in").is_some());
    assert!(cx.debug_bounds("login-notice").is_none());
    assert!(cx.debug_bounds("message-not-sent").is_some());
    click("login-dialog-done", cx);
    assert!(cx.debug_bounds("login-dialog").is_none());
}

/// The notice a turn's new skill leaves under it (design/skills-sharing topic 2 B): the card
/// says who loads it, and Dismiss and Add to agentZ send their requests.
#[gpui::test]
fn a_skill_the_turn_made_is_offered(cx: &mut TestAppContext) {
    use agentz_protocol::skills::{FoundKind, FoundSkill};
    use agentz_protocol::thread::MadeSkill;
    use std::path::PathBuf;

    let (view, cx) = open(1, false, cx);
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    let client = view.read_with(cx, |view, _| view.client.clone());
    let requests: Rc<std::cell::RefCell<Vec<Request>>> = Rc::default();
    let sent = requests.clone();
    client.update(cx, |client, _| {
        client.answer_for_test(move |request| {
            sent.borrow_mut().push(request.clone());
            Some(Response::Ok)
        })
    });
    let path = PathBuf::from("/tmp/agentz-test/accounts/mock/1/.mock/skills/pdf");
    thread.update(cx, |thread, cx| {
        thread.update_state_for_test(
            |state| {
                state.agent_name = "Mock".into();
                state.made_skills = vec![MadeSkill {
                    entry: 2,
                    skill: FoundSkill {
                        name: "pdf".into(),
                        description: "Makes PDFs.".into(),
                        path: path.clone(),
                        agents: vec![AgentId::new("mock")],
                        account: Some(AccountId(1)),
                        kind: FoundKind::Skill,
                        already_added: false,
                    },
                }];
            },
            cx,
        );
        thread.set_entries_for_test(
            vec![
                Entry::UserMessage("make a pdf skill".into()),
                Entry::AgentMessage("Made the skill pdf".into()),
            ],
            cx,
        );
    });
    cx.run_until_parked();
    open_work(&view, cx);
    assert!(cx.debug_bounds("made-skill-0").is_some());
    click_on("made-skill-dismiss", cx);
    let dismissed = path.clone();
    assert!(
        requests.borrow().iter().any(|request| matches!(
            request,
            Request::DismissSkill { thread_id, path: skill }
                if *thread_id == ThreadId(1) && *skill == dismissed
        )),
        "Dismiss sent DismissSkill"
    );
    click_on("made-skill-add", cx);
    assert!(
        requests.borrow().iter().any(|request| matches!(
            request,
            Request::AdoptSkill { path: skill } if *skill == path
        )),
        "Add to agentZ sent AdoptSkill"
    );
}
