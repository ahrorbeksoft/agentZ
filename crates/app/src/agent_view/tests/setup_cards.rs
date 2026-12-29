//! Tests of the cards agentZ's server raises for agents' setup calls
//! (`design/agent-control-everything`): a change to allow, signing in here and pairing.

use std::cell::RefCell;
use std::rc::Rc;

use agentz_protocol::network::{NetworkResponse, PairingOffer};
use agentz_protocol::thread::{SetupAnswer, SetupCard, SetupKind};

use super::*;

fn card(id: u64, machine: &str, kind: SetupKind) -> SetupCard {
    SetupCard {
        id,
        after_entry: 1,
        machine: machine.into(),
        because: "Install Codex".into(),
        kind,
        outcome: None,
    }
}

fn confirm(id: u64, machine: &str) -> SetupCard {
    card(
        id,
        machine,
        SetupKind::Confirm {
            title: "Install Codex?".into(),
            lines: vec!["Installs Codex 0.40 from the ACP Registry".into()],
            can_always_allow: true,
        },
    )
}

fn raise(
    view: &Entity<AgentView>,
    cards: Vec<SetupCard>,
    cx: &mut VisualTestContext,
) -> Entity<AgentThread> {
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    thread.update(cx, |thread, cx| {
        thread.set_entries_for_test(
            vec![
                Entry::UserMessage("Install Codex".into()),
                Entry::AgentMessage("Installing it.".into()),
            ],
            cx,
        );
        thread.set_working_for_test(true, cx);
        thread.update_state_for_test(|state| state.setup_cards = cards, cx);
    });
    cx.run_until_parked();
    thread
}

type Answers = Rc<RefCell<Vec<(u64, SetupAnswer)>>>;

/// Answers the cards' answers as the server would, a pairing's Allow with its code, and
/// keeps them in order.
fn answer_cards(client: &Entity<ServerClient>, cx: &mut VisualTestContext) -> Answers {
    let answers = Answers::default();
    let kept = answers.clone();
    client.update(cx, |client, _| {
        client.answer_for_test(move |request| match request {
            Request::AnswerSetupCard { id, answer, .. } => {
                kept.borrow_mut().push((*id, *answer));
                Some(if *id == 5 && *answer == SetupAnswer::Allow {
                    Response::Network(NetworkResponse::Pairing(PairingOffer {
                        id: 1,
                        code: "482913".into(),
                        secret: "secret".into(),
                        address: "10.0.0.2:7000".into(),
                        link: "https://agent.1lc.uz/pair#10.0.0.2:7000/secret".into(),
                        only_here: Some("Tailscale isn't installed.".into()),
                        expires_at: 0,
                    }))
                } else {
                    Response::Ok
                })
            }
            _ => None,
        })
    });
    answers
}

/// A change to allow shows what it changes and what the user said, and Zed's Allow and Deny
/// keys answer it when no permission request waits; answered, it folds to a line under the
/// row that raised it.
#[gpui::test]
fn a_change_to_allow_answers_on_the_keys(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    let client = view.read_with(cx, |view, _| view.client.clone());
    let answers = answer_cards(&client, cx);
    let thread = raise(&view, vec![confirm(7, "")], cx);
    assert!(cx.debug_bounds("setup-card-7").is_some());
    assert!(cx.debug_bounds("setup-card-because-7").is_some());
    assert!(
        cx.debug_bounds("setup-card-machine-7").is_none(),
        "a card on the thread's own machine doesn't name it"
    );

    let focus = view.read_with(cx, |view, cx| view.composer.focus_handle(cx));
    cx.update(|window, cx| window.focus(&focus, cx));
    cx.simulate_keystrokes(if cfg!(target_os = "macos") {
        "cmd-y"
    } else {
        "shift-alt-a"
    });
    cx.run_until_parked();
    assert_eq!(*answers.borrow(), vec![(7, SetupAnswer::Allow)]);

    thread.update(cx, |thread, cx| {
        thread.update_state_for_test(
            |state| state.setup_cards[0].outcome = Some("You allowed it".into()),
            cx,
        );
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("setup-card-7").is_none());
    assert!(cx.debug_bounds("setup-card-outcome-7").is_some());
}

/// A card that acts on another machine names it, and Zed's Deny key answers it.
#[gpui::test]
fn a_card_names_another_machine(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    let client = view.read_with(cx, |view, _| view.client.clone());
    let answers = answer_cards(&client, cx);
    raise(&view, vec![confirm(3, "devbox")], cx);
    assert!(cx.debug_bounds("setup-card-machine-3").is_some());
    let focus = view.read_with(cx, |view, cx| view.composer.focus_handle(cx));
    cx.update(|window, cx| window.focus(&focus, cx));
    cx.simulate_keystrokes(if cfg!(target_os = "macos") {
        "cmd-alt-z"
    } else {
        "shift-alt-x"
    });
    cx.run_until_parked();
    assert_eq!(*answers.borrow(), vec![(3, SetupAnswer::Deny)]);
}

/// Always Allow answers on its button and on Zed's Allow Always key.
#[gpui::test]
fn a_change_can_be_always_allowed(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    let client = view.read_with(cx, |view, _| view.client.clone());
    let answers = answer_cards(&client, cx);
    raise(&view, vec![confirm(7, ""), confirm(8, "")], cx);
    let button = cx
        .debug_bounds("setup-card-always-allow-7")
        .expect("Always Allow");
    cx.simulate_click(button.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    assert_eq!(*answers.borrow(), vec![(7, SetupAnswer::AlwaysAllow)]);

    let focus = view.read_with(cx, |view, cx| view.composer.focus_handle(cx));
    cx.update(|window, cx| window.focus(&focus, cx));
    cx.simulate_keystrokes(if cfg!(target_os = "macos") {
        "cmd-alt-y"
    } else {
        "shift-alt-q"
    });
    cx.run_until_parked();
    assert_eq!(answers.borrow().len(), 2);
    assert_eq!(answers.borrow()[1].1, SetupAnswer::AlwaysAllow);
}

/// The server names an account by its email: a card, which stays until it's answered, blurs it
/// in privacy mode as the rest of the app does.
#[gpui::test]
fn privacy_mode_blurs_a_cards_emails(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    cx.update(|_, cx| {
        crate::app_settings::AppSettingsStore::global(cx).update(cx, |store, cx| {
            store.update(|settings| settings.privacy_mode = true, cx)
        })
    });
    let kind = SetupKind::Confirm {
        title: "Log Codex's account sam@example.com out".into(),
        lines: Vec::new(),
        can_always_allow: true,
    };
    raise(&view, vec![card(4, "", kind)], cx);
    let email = cx
        .debug_bounds("privacy-email-setup-card-title-4-0")
        .expect("the email, blurred");
    let card = cx.debug_bounds("setup-card-4").expect("the card");
    assert!(email.left() > card.left() && email.right() < card.right());
}

/// The yes is the last answer, with the no at its left and Always Allow between them, each
/// inside the card also where it's narrow. With their keys they take a second line there; a
/// phone shows none, so tapping the message doesn't make the card jump.
#[gpui::test]
fn a_cards_answers_fit_it_with_the_yes_last(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    let client = view.read_with(cx, |view, _| view.client.clone());
    let answers = answer_cards(&client, cx);
    raise(&view, vec![confirm(7, "")], cx);
    let answer = |selector: &'static str, cx: &mut VisualTestContext| {
        let card = cx.debug_bounds("setup-card-7").expect("the card");
        let button = cx.debug_bounds(selector).expect("the answer");
        assert!(
            button.left() > card.left()
                && button.right() < card.right()
                && button.bottom() < card.bottom(),
            "{selector}: {button:?} in {card:?}"
        );
        button
    };
    let answers_on_one_line = |cx: &mut VisualTestContext| {
        let deny = answer("setup-card-deny-7", cx);
        let always = answer("setup-card-always-allow-7", cx);
        let allow = answer("setup-card-allow-7", cx);
        if deny.top() == allow.top() {
            assert!(deny.right() <= always.left() && always.right() <= allow.left());
        }
        deny.top() == allow.top()
    };
    cx.simulate_resize(gpui::size(px(1200.), px(800.)));
    cx.run_until_parked();
    assert!(answers_on_one_line(cx));

    cx.simulate_window_resize(cx.window_handle(), gpui::size(px(320.), px(700.)));
    cx.run_until_parked();
    assert!(answers_on_one_line(cx));
    click("phone-composer-pill", cx);
    assert!(
        answers_on_one_line(cx),
        "no keys while the message is typed in"
    );

    crate::responsive::stand_in_for_a_desktop_pane();
    view.update(cx, |_, cx| cx.notify());
    cx.run_until_parked();
    assert!(!answers_on_one_line(cx), "the keys show where they work");
    click("setup-card-allow-7", cx);
    assert_eq!(*answers.borrow(), vec![(7, SetupAnswer::Allow)]);
}

/// An agent's permission, a card of agentZ's own and an MCP server's sign-in leave their
/// lines one under the other, at the words of the row that asked.
#[gpui::test]
fn every_answer_leaves_its_line_at_the_same_place(cx: &mut TestAppContext) {
    use agentz_protocol::mcp_sign_in::McpSignInCard;
    use agentz_protocol::thread::ToolAnswer;

    let (view, cx) = open(2, false, cx);
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    let Entry::ToolCall(mut call) = tool_call(acp::ToolCallStatus::Completed) else {
        panic!("a tool call");
    };
    call.answer = Some(ToolAnswer::Chose(
        agentz_protocol::thread::PermissionOption {
            id: acp::PermissionOptionId::new("allow"),
            name: "Allow".into(),
            kind: acp::PermissionOptionKind::AllowOnce,
        },
    ));
    let mut answered = confirm(7, "");
    answered.outcome = Some("You allowed it".into());
    thread.update(cx, |thread, cx| {
        thread.set_entries_for_test(
            vec![Entry::UserMessage("Go on".into()), Entry::ToolCall(call)],
            cx,
        );
        thread.update_state_for_test(
            |state| {
                state.setup_cards = vec![answered];
                state.mcp_sign_in_cards = vec![McpSignInCard {
                    entry: 1,
                    server: "linear".into(),
                    url: "https://mcp.linear.app/mcp".into(),
                    requested_by: Some("call-1".into()),
                    turn_started_at: None,
                    waiting: false,
                    signed_in: true,
                    notify_on_sign_in: false,
                    url_fingerprint: String::new(),
                }];
            },
            cx,
        );
    });
    cx.run_until_parked();
    open_work(&view, cx);
    let left = |selector: &'static str, cx: &mut VisualTestContext| {
        cx.debug_bounds(selector)
            .unwrap_or_else(|| panic!("{selector} is shown"))
            .left()
    };
    let permission = left("tool-call-answer-1", cx);
    assert_eq!(left("setup-card-outcome-7", cx), permission);
    assert_eq!(left("mcp-sign-in-settled-0", cx), permission);
}

/// A change that asks every time (relayed from another machine) has no Always Allow, on its
/// footer or its key.
#[gpui::test]
fn a_change_that_always_asks_has_no_always_allow(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    let client = view.read_with(cx, |view, _| view.client.clone());
    let answers = answer_cards(&client, cx);
    let mut relayed = confirm(7, "devbox1");
    relayed.kind = SetupKind::Confirm {
        title: "Remove the workspace?".into(),
        lines: Vec::new(),
        can_always_allow: false,
    };
    raise(&view, vec![relayed], cx);
    assert!(cx.debug_bounds("setup-card-always-allow-7").is_none());
    let focus = view.read_with(cx, |view, cx| view.composer.focus_handle(cx));
    cx.update(|window, cx| window.focus(&focus, cx));
    cx.simulate_keystrokes(if cfg!(target_os = "macos") {
        "cmd-alt-y"
    } else {
        "shift-alt-q"
    });
    cx.run_until_parked();
    assert!(answers.borrow().is_empty());
}

/// Signing in here asks first, with Not Now and Sign In.
#[gpui::test]
fn a_login_card_asks_before_signing_in(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    let client = view.read_with(cx, |view, _| view.client.clone());
    let answers = answer_cards(&client, cx);
    raise(
        &view,
        vec![card(
            4,
            "",
            SetupKind::Login {
                agent_id: AgentId::new("mock"),
                account: AccountId(1),
                name: "Mock".into(),
                account_name: "Work".into(),
                session: None,
                error: None,
            },
        )],
        cx,
    );
    assert!(cx.debug_bounds("setup-card-4").is_some());
    let focus = view.read_with(cx, |view, cx| view.composer.focus_handle(cx));
    cx.update(|window, cx| window.focus(&focus, cx));
    cx.simulate_keystrokes(if cfg!(target_os = "macos") {
        "cmd-y"
    } else {
        "shift-alt-a"
    });
    cx.run_until_parked();
    assert!(
        answers.borrow().is_empty(),
        "Zed's keys answer only a change to allow"
    );
}

/// A pairing's code shows only in the app whose Allow came back with it.
#[gpui::test]
fn a_pairing_shows_its_code_after_allow(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    let client = view.read_with(cx, |view, _| view.client.clone());
    let answers = answer_cards(&client, cx);
    let thread = raise(
        &view,
        vec![card(
            5,
            "",
            SetupKind::Pairing {
                browsers: false,
                started: false,
                error: None,
            },
        )],
        cx,
    );
    assert!(cx.debug_bounds("setup-card-code-5").is_none());
    let card = view.read_with(cx, |view, _| view.setup_cards[0].clone());
    card.update(cx, |card, cx| card.answer(SetupAnswer::Allow, cx));
    cx.run_until_parked();
    thread.update(cx, |thread, cx| {
        thread.update_state_for_test(
            |state| {
                state.setup_cards[0].kind = SetupKind::Pairing {
                    browsers: false,
                    started: true,
                    error: None,
                }
            },
            cx,
        );
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("setup-card-code-5").is_some());
    // A code only the machine's own browser can use says so.
    assert!(cx.debug_bounds("setup-card-only-here-5").is_some());
    assert_eq!(*answers.borrow(), vec![(5, SetupAnswer::Allow)]);
}
