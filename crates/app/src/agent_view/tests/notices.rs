//! Tests of the notices in the conversation: the agent's notices and compactions, failed and
//! lost messages, logins, and archived and starting threads.

use super::*;

/// The agent's notices stack above the composer until each is dismissed, which only the
/// server hears. A compaction is a divider that opens what the agent kept in place, and
/// hides "Working for…" while it runs. The context ring sends the agent's compact command.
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
    assert!(cx.debug_bounds("session-notices").is_some());
    cx.simulate_resize(gpui::size(px(1200.), px(800.)));
    cx.run_until_parked();
    let notices = cx.debug_bounds("session-notices").expect("the notices");
    let canvas = cx.debug_bounds("thread-canvas").expect("the canvas");
    assert!(notices.size.width <= MAX_CONTENT_WIDTH, "{notices:?}");
    assert!(
        (notices.center().x - canvas.center().x).abs() <= px(1.),
        "{notices:?} in {canvas:?}"
    );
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
    // Tall enough that opening the summary keeps its collapse button inside the window.
    cx.simulate_resize(gpui::size(px(1200.), px(1000.)));
    cx.run_until_parked();
    click_on("compaction-1", cx);
    assert!(view.read_with(cx, |view, _| view.expanded_compactions.contains(&1)));

    // The expanded summary's full-width icon button says it collapses it.
    let compaction = cx.debug_bounds("compaction-1").expect("the compaction");
    assert!(cx.debug_bounds("tooltip-Collapse Summary").is_none());
    // The completed summary appends to the empty markdown made while the compaction ran.
    // Let that coalesced append and parse finish before pointing at the strip it moves.
    cx.executor()
        .advance_clock(super::super::entries::MARKDOWN_APPEND_DELAY);
    cx.run_until_parked();
    let collapse = cx
        .debug_bounds("compaction-summary-collapse-1")
        .expect("the collapse button")
        .center();
    cx.simulate_mouse_move(collapse, None, gpui::Modifiers::none());
    cx.executor().advance_clock(Duration::from_secs(1));
    cx.run_until_parked();
    assert!(cx.debug_bounds("tooltip-Collapse Summary").is_some());
    cx.simulate_mouse_move(compaction.center(), None, gpui::Modifiers::none());
    cx.run_until_parked();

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
    // The context is a bar in the details card and a ring in the composer's footer, and
    // with the agent's compact command, a click on either opens a menu that compacts.
    let bar = cx
        .debug_bounds("inspector-context")
        .expect("the context bar");
    let card = cx
        .debug_bounds("thread-inspector")
        .expect("the details card");
    assert!(card.contains(&bar.center()));
    let ring = cx.debug_bounds("context-usage").expect("the context ring");
    let footer = cx
        .debug_bounds("composer-footer")
        .expect("the composer's footer");
    assert!(footer.contains(&ring.center()));
    let controls = cx
        .debug_bounds("composer-controls")
        .expect("the footer's right");
    let send = cx.debug_bounds("send-box").expect("the action button");
    assert!(
        controls.contains(&ring.center()) && ring.right() <= send.left(),
        "the ring sits right before the action button"
    );
    click_on("context-usage", cx);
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

    click_on("inspector-context", cx);
    assert_eq!(compactions(&client, cx), 1, "a click alone doesn't compact");
    click_on("MENU_ITEM-Compact Context", cx);
    assert_eq!(compactions(&client, cx), 2);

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

/// The context ring shows once the context is half full: a shorter arc reads as a spinner.
#[gpui::test]
fn the_context_ring_shows_once_half_full(cx: &mut TestAppContext) {
    use agentz_protocol::thread::ContextUsage;

    let (view, cx) = open(1, false, cx);
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    for (used, shows) in [(20_000, false), (100_000, true)] {
        thread.update(cx, |thread, cx| {
            thread.update_state_for_test(
                |state| {
                    state.usage = Some(ContextUsage {
                        used,
                        size: 200_000,
                    })
                },
                cx,
            )
        });
        cx.run_until_parked();
        assert_eq!(cx.debug_bounds("context-usage").is_some(), shows, "{used}");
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
    click_on("compaction-41", cx);
    cx.executor()
        .advance_clock(super::super::entries::MARKDOWN_APPEND_DELAY);
    cx.run_until_parked();
    let collapse = cx
        .debug_bounds("compaction-summary-collapse-41")
        .expect("the collapse button");
    let conversation = cx
        .debug_bounds("agent-conversation")
        .expect("the conversation");
    assert!(
        collapse.bottom() <= conversation.bottom(),
        "{collapse:?} outside {conversation:?}"
    );
    assert!(cx.debug_bounds("scroll-to-end").is_none());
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
        thread.set_status_for_test(ConnectionStatus::Ready, cx);
        thread.set_turn_error_for_test("API Error: Connection error.", cx);
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("copy-error").is_some());
    assert!(cx.debug_bounds("dismiss-error").is_some());

    click_on("copy-error", cx);
    let copied = cx.read_from_clipboard().and_then(|item| item.text());
    assert_eq!(copied.as_deref(), Some("API Error: Connection error."));
    cx.executor().advance_clock(Duration::from_secs(3));
    cx.run_until_parked();

    click_on("dismiss-error", cx);
    assert!(cx.debug_bounds("copy-error").is_none());
    assert!(cx.debug_bounds("dismiss-error").is_none());

    thread.update(cx, |thread, cx| {
        thread.set_turn_error_for_test("API Error: Rate limited.", cx)
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("copy-error").is_some());
    assert!(cx.debug_bounds("dismiss-error").is_some());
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

    click_on("copy-error", cx);
    let copied = cx.read_from_clipboard().and_then(|item| item.text());
    assert_eq!(copied.as_deref(), Some(error));
    cx.executor().advance_clock(Duration::from_secs(3));
    cx.run_until_parked();

    thread.update(cx, |thread, cx| {
        thread.set_turn_error_for_test("API Error: Connection error.", cx)
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("error-text").is_some());
    assert!(cx.debug_bounds("toggle-full-error").is_none());
}

/// A message the agent wanted a login for is marked "Not sent" under it, with Retry, which
/// works once the agent is ready. A failed turn's message has it too.
#[gpui::test]
fn failed_messages_have_retry(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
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
    let retry = cx.debug_bounds("retry-message").expect("Retry");
    cx.simulate_click(retry.center(), gpui::Modifiers::none());
    cx.run_until_parked();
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
                state.failed_message = Some(FailedMessage::TurnFailed);
                state.turn_error = Some("API Error: Connection error.".into());
            },
            cx,
        );
    });
    cx.run_until_parked();
    let retry = cx.debug_bounds("retry-message").expect("Retry");
    cx.simulate_click(retry.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    assert_eq!(retries(cx), 2);

    // The failed turn's callout retries it too.
    let callout = cx
        .debug_bounds("composer-error")
        .expect("the turn's error callout");
    let retry = cx.debug_bounds("retry-turn").expect("Retry in the callout");
    assert!(callout.contains(&retry.center()));
    cx.simulate_click(retry.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    assert_eq!(retries(cx), 3);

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
/// alongside Retry in the error banner.
#[gpui::test]
fn verification_error_shows_verify_google_account_action(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    thread.update(cx, |thread, cx| {
        thread.set_entries_for_test(vec![Entry::UserMessage("Continue".into())], cx);
        thread.update_state_for_test(
            |state| {
                state.status = ConnectionStatus::Ready;
                state.failed_message = Some(FailedMessage::TurnFailed);
                state.turn_error = Some("Verify your Google account, then retry this turn.".into());
                state.verification_url = Some(
                    "https://accounts.google.com/v3/signin/continue?dsh=S123&flowName=GlifWebSignIn"
                        .into(),
                );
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

fn authenticated_with(
    client: &Entity<ServerClient>,
    method: &str,
    cx: &mut VisualTestContext,
) -> bool {
    sent(client, cx).iter().any(|request| {
        matches!(request, Request::Authenticate { method_id, .. } if method_id.0.as_ref() == method)
    })
}

/// An empty thread's login is a card in its middle: the methods as rows, and the one picked
/// shows its step in their place, with Back to them.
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
    assert!(cx.debug_bounds("login-card").is_some());
    assert!(cx.debug_bounds("login-notice").is_none());
    assert!(cx.debug_bounds("login-back").is_none());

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
    assert!(cx.debug_bounds("login-back").is_none());
}

/// After a message, the login is a line over the composer offering each way to log in,
/// the first filled and last, and the message that didn't go is marked under it. Each
/// opens the login dialog on its step. Logged in, the dialog says as whom, with Done, and
/// only the mark stays.
#[gpui::test]
fn a_login_after_a_message_opens_in_a_dialog(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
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
    let first = cx
        .debug_bounds("login-notice-method-login")
        .expect("the first way to log in");
    let other = cx
        .debug_bounds("login-notice-method-key")
        .expect("the other way to log in");
    assert!(other.right() <= first.left(), "the first one comes last");
    let placeholder = view.read_with(cx, |view, cx| {
        view.composer.read(cx).placeholder().to_string()
    });
    assert_eq!(
        placeholder, "Message the agent…",
        "one placeholder in every state"
    );

    click("login-notice-method-key", cx);
    assert!(cx.debug_bounds("login-dialog").is_some());
    assert!(
        cx.debug_bounds("login-dialog-log-in").is_some(),
        "it opens on the key's step"
    );
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert!(cx.debug_bounds("login-dialog").is_none());

    click("login-notice-method-key", cx);
    click("login-dialog-back", cx);
    assert!(cx.debug_bounds("login-method-key").is_some());
    click("login-dialog-cancel", cx);
    assert!(cx.debug_bounds("login-dialog").is_none());

    click("login-notice-method-login", cx);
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

/// A thread drawn from the local copy while the app first connects says it's connecting,
/// not offline; once a connection is lost, it's offline.
#[test]
fn the_composers_notice_says_connecting_before_offline() {
    use crate::agent_view::notices::offline_notice_text;
    use crate::server_client::MachineStatus;

    let (title, description) = offline_notice_text("devbox", &MachineStatus::Connecting);
    assert_eq!(title, "Connecting to devbox…");
    assert_eq!(description, "New messages can be sent once it's connected.");
    let (title, _) = offline_notice_text(
        "devbox",
        &MachineStatus::Reconnecting("the connection closed".into()),
    );
    assert_eq!(title, "devbox is offline");
}
