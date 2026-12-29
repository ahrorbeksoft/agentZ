//! Tests of an account's usage limit: the limit notice, its reset, snoozing, limit resets and
//! going on with another account.

use super::*;

/// A thread that stopped while its account's last read has a window used up shows the limit
/// notice in place of the agent's error. Another account is picked in the composer, not
/// there, and once closed it stays closed until the next turn.
#[gpui::test]
fn a_thread_stopped_at_its_accounts_limit_shows_the_limit_notice(cx: &mut TestAppContext) {
    use agentz_protocol::accounts::{AccountStatus, StatusRead};

    let (view, cx) = open(2, false, cx);
    let mock = AgentId::new("mock");
    let now = crate::clock::now();
    let read = |used_percent: f64| StatusRead {
        status: AccountStatus {
            windows: vec![LimitWindow {
                label: "5-hour".into(),
                used_percent,
                resets_at: Some(now + Duration::from_secs(2 * 60 * 60)),
                length: None,
            }],
            ..AccountStatus::default()
        },
        read_at: now,
    };
    let mut accounts = first_account(Some(read(60.)));
    let work = accounts.add();
    let side = accounts.add();
    for (id, label, used_percent) in [(work, "Work", 100.), (side, "Side", 3.)] {
        if let Some(account) = accounts.account_mut(id) {
            account.choices.label = Some(label.into());
            account.logged_in = Some(true);
            account.status = Some(read(used_percent));
        }
    }
    let store = view.read_with(cx, |view, _| view.store.clone());
    let mut on_work = snapshot(None);
    on_work.threads[1].account = Some(work);
    store.update(cx, |store, cx| store.set_snapshot(on_work, cx));
    let client = view.read_with(cx, |view, _| view.client.clone());
    client.update(cx, |client, cx| {
        client.set_accounts_for_test([(mock.clone(), accounts.clone())].into(), cx);
    });
    cx.run_until_parked();
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    let at_limit = |view: &Entity<AgentView>, cx: &mut VisualTestContext| {
        view.read_with(cx, |view, cx| {
            view.limit_reached(crate::clock::now(), cx).is_some()
        })
    };

    // A used-up account alone isn't a stop.
    thread.update(cx, |thread, cx| {
        thread.set_entries_for_test(vec![Entry::UserMessage("Fix the login".into())], cx)
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("limit-notice").is_none());
    thread.update(cx, |thread, cx| {
        thread.set_turn_error_for_test("Usage limit reached", cx)
    });
    cx.run_until_parked();
    assert!(at_limit(&view, cx));
    assert!(cx.debug_bounds("limit-notice").is_some());
    assert!(cx.debug_bounds("limit-continue-at-reset").is_some());
    assert!(cx.debug_bounds("who-answers").is_some());

    // Closed, it comes back with the next turn's stop.
    let dismiss = cx
        .debug_bounds("limit-notice-dismiss")
        .expect("the notice can be closed");
    cx.simulate_click(dismiss.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    assert!(cx.debug_bounds("limit-notice").is_none());
    // Also in the view the thread gets after a restart of the app.
    let reopened = cx.update(|_, cx| {
        let thread = thread.clone();
        cx.new(|cx| {
            AgentView::new(
                ThreadId(2),
                thread,
                "New thread".into(),
                Some(mock.clone()),
                cx,
            )
        })
    });
    assert!(at_limit(&reopened, cx));
    assert!(!reopened.read_with(cx, |view, cx| view.shows_limit_notice(cx)));
    drop(reopened);
    for working in [true, false] {
        thread.update(cx, |thread, cx| thread.set_working_for_test(working, cx));
        cx.run_until_parked();
    }
    assert!(cx.debug_bounds("limit-notice").is_some());

    // Once a read finds room again, the error is the agent's own.
    if let Some(account) = accounts.account_mut(work) {
        account.status = Some(read(40.));
    }
    client.update(cx, |client, cx| {
        client.set_accounts_for_test([(mock, accounts)].into(), cx)
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("limit-notice").is_none());
    assert!(!at_limit(&view, cx));
}

/// The limit notice offers to continue at the reset, and once the server waits for it, to
/// cancel that.
#[gpui::test]
fn the_limit_notice_continues_at_the_reset(cx: &mut TestAppContext) {
    use agentz_protocol::accounts::{AccountStatus, StatusRead};
    use std::cell::RefCell;

    let (view, cx) = open(2, false, cx);
    let mock = AgentId::new("mock");
    let now = crate::clock::now();
    let resets_at = now + Duration::from_secs(2 * 60 * 60);
    let accounts = first_account(Some(StatusRead {
        status: AccountStatus {
            windows: vec![LimitWindow {
                label: "5-hour".into(),
                used_percent: 100.,
                resets_at: Some(resets_at),
                length: None,
            }],
            ..AccountStatus::default()
        },
        read_at: now,
    }));
    let requests: Rc<RefCell<Vec<Request>>> = Rc::default();
    let client = view.read_with(cx, |view, _| view.client.clone());
    client.update(cx, |client, cx| {
        let requests = requests.clone();
        client.answer_for_test(move |request| {
            requests.borrow_mut().push(request.clone());
            matches!(request, Request::ContinueAtReset { .. }).then_some(Response::Ok)
        });
        client.set_accounts_for_test([(mock, accounts)].into(), cx);
    });
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    thread.update(cx, |thread, cx| {
        thread.set_entries_for_test(vec![Entry::UserMessage("Fix the login".into())], cx);
        thread.set_turn_error_for_test("Usage limit reached", cx);
    });
    cx.run_until_parked();
    let asked = |requests: &RefCell<Vec<Request>>| {
        requests
            .borrow()
            .iter()
            .filter_map(|request| match request {
                Request::ContinueAtReset { thread_id, on } => Some((*thread_id, *on)),
                _ => None,
            })
            .collect::<Vec<_>>()
    };

    let button = cx
        .debug_bounds("limit-continue-at-reset")
        .expect("Continue at the reset is offered");
    cx.simulate_click(button.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    assert_eq!(asked(&requests), [(ThreadId(2), true)]);

    let store = view.read_with(cx, |view, _| view.store.clone());
    let mut waiting = snapshot(None);
    waiting.threads[1].continues_at = Some(resets_at);
    store.update(cx, |store, cx| store.set_snapshot(waiting, cx));
    cx.run_until_parked();
    let body = view.read_with(cx, |view, cx| {
        let reached = view
            .limit_reached(crate::clock::now(), cx)
            .expect("at the limit");
        limit_notice_text(
            None,
            "Mock",
            &reached.window,
            None,
            reached.continues_at,
            now,
        )
        .1
    });
    assert!(body.contains("agentZ sends “Continue.”"), "{body}");
    let button = cx
        .debug_bounds("limit-continue-at-reset")
        .expect("the wait can be cancelled");
    cx.simulate_click(button.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    assert_eq!(
        asked(&requests),
        [(ThreadId(2), true), (ThreadId(2), false)]
    );
}

/// Stops the thread at its account's limit, which resets in two hours.
pub(super) fn stop_at_the_limit(
    view: &Entity<AgentView>,
    cx: &mut VisualTestContext,
) -> std::time::SystemTime {
    use agentz_protocol::accounts::{AccountStatus, StatusRead};

    let now = crate::clock::now();
    let resets_at = now + Duration::from_secs(2 * 60 * 60);
    let accounts = first_account(Some(StatusRead {
        status: AccountStatus {
            windows: vec![LimitWindow {
                label: "5-hour".into(),
                used_percent: 100.,
                resets_at: Some(resets_at),
                length: None,
            }],
            ..AccountStatus::default()
        },
        read_at: now,
    }));
    let client = view.read_with(cx, |view, _| view.client.clone());
    client.update(cx, |client, cx| {
        client.set_accounts_for_test([(AgentId::new("mock"), accounts)].into(), cx);
    });
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    thread.update(cx, |thread, cx| {
        thread.set_entries_for_test(vec![Entry::UserMessage("Fix the login".into())], cx);
        thread.set_turn_error_for_test("Usage limit reached", cx);
    });
    cx.run_until_parked();
    resets_at
}

/// t3code's Snooze Until Reset on the limit notice: the thread is snoozed until the limit
/// resets, and the button gives way to the snoozed thread's notice, whose Wake Now wakes it.
#[gpui::test]
fn the_limit_notice_snoozes_until_the_reset(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    let resets_at = stop_at_the_limit(&view, cx);
    let client = view.read_with(cx, |view, _| view.client.clone());
    cx.run_until_parked();
    assert!(cx.debug_bounds("snooze-notice").is_none());

    click_on("limit-snooze-until-reset", cx);
    assert!(sent(&client, cx).contains(&Request::SnoozeThread {
        thread_id: ThreadId(2),
        until: resets_at,
    }));
    assert!(cx.debug_bounds("limit-snooze-until-reset").is_none());
    assert!(cx.debug_bounds("snooze-notice").is_some());
    // Continuing at the reset can be asked for too.
    assert!(cx.debug_bounds("limit-continue-at-reset").is_some());

    click_on("snooze-notice-wake", cx);
    assert!(sent(&client, cx).contains(&Request::WakeThread(ThreadId(2))));
    assert!(cx.debug_bounds("snooze-notice").is_none());
    assert!(cx.debug_bounds("limit-snooze-until-reset").is_some());
}
/// Codex's way on: Use Reset, from the notice or the gauge's popover, asks first. From the
/// notice, the thread's last message goes again once it's used.
#[gpui::test]
fn limit_resets_are_used_from_the_notice_and_the_gauge(cx: &mut TestAppContext) {
    use agentz_protocol::accounts::{AccountStatus, LimitResets, StatusRead};
    use std::cell::RefCell;

    let (view, cx) = open(2, false, cx);
    let mock = AgentId::new("mock");
    let now = crate::clock::now();
    let hour = Duration::from_secs(60 * 60);
    let accounts = |used_percent| {
        first_account(Some(StatusRead {
            status: AccountStatus {
                email: Some("alex@hey.com".into()),
                windows: vec![
                    LimitWindow {
                        label: "5-hour".into(),
                        used_percent,
                        resets_at: Some(now + 2 * hour),
                        length: Some(5 * hour),
                    },
                    LimitWindow {
                        label: "Weekly".into(),
                        used_percent: 40.,
                        resets_at: Some(now + 72 * hour),
                        length: Some(168 * hour),
                    },
                ],
                limit_resets: Some(LimitResets {
                    available: 2,
                    next_expires_at: Some(now + 27 * 24 * hour),
                }),
                ..AccountStatus::default()
            },
            read_at: now,
        }))
    };
    let requests: Rc<RefCell<Vec<Request>>> = Rc::default();
    let confirms: Rc<RefCell<Vec<ConfirmRequest>>> = Rc::default();
    let client = view.read_with(cx, |view, _| view.client.clone());
    client.update(cx, |client, cx| {
        let requests = requests.clone();
        client.answer_for_test(move |request| {
            requests.borrow_mut().push(request.clone());
            matches!(
                request,
                Request::UseLimitReset { .. } | Request::Prompt { .. }
            )
            .then_some(Response::Ok)
        });
        client.set_accounts_for_test([(mock.clone(), accounts(100.))].into(), cx);
    });
    cx.update(|_, cx| {
        let confirms = confirms.clone();
        cx.subscribe(&view, move |_, event: &AgentViewEvent, _| {
            if let AgentViewEvent::Confirm(request) = event {
                confirms.borrow_mut().push(request.clone());
            }
        })
        .detach();
    });
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    thread.update(cx, |thread, cx| {
        thread.set_entries_for_test(vec![Entry::UserMessage("Fix the login".into())], cx);
        thread.set_turn_error_for_test("Usage limit reached", cx);
    });
    cx.run_until_parked();
    let sent = || -> Vec<Request> {
        requests
            .borrow()
            .iter()
            .filter(|request| {
                matches!(
                    request,
                    Request::UseLimitReset { .. } | Request::Prompt { .. }
                )
            })
            .cloned()
            .collect()
    };

    let button = cx
        .debug_bounds("limit-use-reset")
        .expect("the notice offers the reset");
    cx.simulate_click(button.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    assert!(sent().is_empty());
    let confirm = confirms
        .borrow_mut()
        .pop()
        .expect("using a reset asks first");
    assert_eq!(
        confirm.message.as_ref(),
        "This clears alex@hey.com's 5-hour and weekly limits now (mock). It uses one of \
         your 2 resets and can't be undone."
    );
    cx.update(|window, cx| (confirm.on_confirm)(window, cx));
    cx.run_until_parked();
    let reset = Request::UseLimitReset {
        agent_id: mock.clone(),
        account: Some(AccountId(1)),
    };
    assert!(
        matches!(&sent()[..], [
            used,
            Request::Prompt { prompt, .. },
        ] if *used == reset && *prompt == PromptPart::text("Fix the login")),
        "{:?}",
        sent()
    );

    // With room left, the gauge's popover offers it too, and closes for the question.
    client.update(cx, |client, cx| {
        client.set_accounts_for_test([(mock.clone(), accounts(10.))].into(), cx);
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("limit-notice").is_none());
    let gauge = cx
        .debug_bounds("panel-usage-0")
        .expect("the panel has the account's windows");
    cx.simulate_click(gauge.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    assert!(cx.debug_bounds("limit-resets-gauge").is_some());
    let button = cx
        .debug_bounds("use-limit-reset-gauge")
        .expect("the popover offers the reset");
    let popover = cx
        .debug_bounds("usage-gauge-popover")
        .expect("the popover is open");
    assert!(
        button.right() <= popover.right(),
        "{button:?} in {popover:?}"
    );
    cx.simulate_click(button.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    assert!(cx.debug_bounds("usage-gauge-popover").is_none());
    let confirm = confirms
        .borrow_mut()
        .pop()
        .expect("using a reset asks first");
    cx.update(|window, cx| (confirm.on_confirm)(window, cx));
    cx.run_until_parked();
    // Not at the limit, nothing goes again.
    assert_eq!(sent().len(), 3);
    assert_eq!(sent()[2], reset);
}

/// The composer's gauge shows the thread's account's window the usage setting picks; the
/// panel's foot shows each of its windows, and opens them all. A logged-out account's last
/// read isn't gauged.
#[gpui::test]
fn the_panel_gauges_the_threads_account(cx: &mut TestAppContext) {
    use agentz_protocol::accounts::{AccountStatus, StatusRead};

    let (view, cx) = open(2, false, cx);
    let mock = AgentId::new("mock");
    let now = crate::clock::now();
    let hour = Duration::from_secs(60 * 60);
    let window = |label: &str, used_percent: f64, length: Duration| LimitWindow {
        label: label.into(),
        used_percent,
        resets_at: Some(now + 2 * hour),
        length: Some(length),
    };
    let read = |windows: Vec<LimitWindow>| StatusRead {
        status: AccountStatus {
            plan: Some("Team".into()),
            windows,
            ..AccountStatus::default()
        },
        read_at: now,
    };
    let mut accounts = first_account(Some(read(vec![window("5-hour", 10., 5 * hour)])));
    let work = accounts.add();
    if let Some(account) = accounts.account_mut(work) {
        account.choices.label = Some("Work".into());
        account.logged_in = Some(true);
        account.status = Some(read(vec![
            window("5-hour", 38., 5 * hour),
            window("Weekly", 91., 168 * hour),
        ]));
    }
    let store = view.read_with(cx, |view, _| view.store.clone());
    let mut on_work = snapshot(None);
    on_work.threads[1].account = Some(work);
    store.update(cx, |store, cx| store.set_snapshot(on_work, cx));
    let client = view.read_with(cx, |view, _| view.client.clone());
    client.update(cx, |client, cx| {
        client.set_accounts_for_test([(mock.clone(), accounts.clone())].into(), cx)
    });
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    thread.update(cx, |thread, cx| {
        thread.set_entries_for_test(vec![Entry::UserMessage("Fix the login".into())], cx)
    });
    cx.run_until_parked();

    let gauged = |cx: &mut VisualTestContext| {
        view.read_with(cx, |view, cx| {
            view.gauged_window(cx)
                .map(|window| (window.label.clone(), window.left_percent()))
        })
    };
    // The current session shows, though the weekly window has less left.
    assert_eq!(gauged(cx), Some(("5-hour".into(), 62)));
    let session_fill = cx
        .debug_bounds("panel-usage-0-fill")
        .expect("the 5-hour row fills proportionally to what's left")
        .size
        .width;
    let app_settings = cx.update(|_, cx| crate::app_settings::AppSettingsStore::global(cx));
    app_settings.update(cx, |store, cx| {
        store.update(
            |settings| settings.usage_window = crate::app_settings::UsageWindow::Tightest,
            cx,
        )
    });
    cx.run_until_parked();
    assert_eq!(gauged(cx), Some(("Weekly".into(), 9)));
    let tight_fill = cx
        .debug_bounds("panel-usage-1-fill")
        .expect("the weekly row fills proportionally to what's left")
        .size
        .width;
    assert!(tight_fill < session_fill);
    app_settings.update(cx, |store, cx| {
        store.update(
            |settings| settings.usage_window = crate::app_settings::UsageWindow::Session,
            cx,
        )
    });
    // A used-up weekly window shows in its place, nothing working till it resets.
    if let Some(account) = accounts.account_mut(work) {
        account.status = Some(read(vec![
            window("5-hour", 38., 5 * hour),
            window("Weekly", 100., 168 * hour),
        ]));
    }
    client.update(cx, |client, cx| {
        client.set_accounts_for_test([(mock.clone(), accounts.clone())].into(), cx)
    });
    cx.run_until_parked();
    assert_eq!(gauged(cx), Some(("Weekly".into(), 0)));
    if let Some(account) = accounts.account_mut(work) {
        account.status = Some(read(vec![
            window("5-hour", 38., 5 * hour),
            window("Weekly", 91., 168 * hour),
        ]));
    }
    client.update(cx, |client, cx| {
        client.set_accounts_for_test([(mock.clone(), accounts.clone())].into(), cx)
    });
    cx.run_until_parked();
    let gauge = cx
        .debug_bounds("panel-usage-1")
        .expect("the panel has the weekly row");
    cx.simulate_click(gauge.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    assert!(cx.debug_bounds("usage-gauge-popover").is_some());
    assert!(cx.debug_bounds("limit-gauge-window-0").is_some());
    assert!(cx.debug_bounds("limit-gauge-window-1").is_some());
    // Escape closes it without stopping the thread. The popover takes focus once drawn.
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();
    thread.update(cx, |thread, cx| thread.set_working_for_test(true, cx));
    cx.run_until_parked();
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert!(cx.debug_bounds("usage-gauge-popover").is_none());
    assert!(thread.read_with(cx, |thread, _| thread.is_working()));
    thread.update(cx, |thread, cx| thread.set_working_for_test(false, cx));

    if let Some(account) = accounts.account_mut(work) {
        account.logged_in = Some(false);
    }
    client.update(cx, |client, cx| {
        client.set_accounts_for_test([(mock, accounts)].into(), cx)
    });
    cx.run_until_parked();
    assert_eq!(gauged(cx), None);
    assert!(cx.debug_bounds("panel-usage-0").is_none());
    assert!(cx.debug_bounds("panel-usage-unknown").is_some());
}

/// A sent thread's agent picker has, with several, the agent's accounts in a submenu:
/// another account picked there goes on with the thread, between turns, and so does another
/// agent's, with that agent, while the agent's own row picks it on its default. The message
/// that brought what the new account hadn't seen has the Context handoff divider over it.
#[gpui::test]
fn a_sent_thread_goes_on_with_another_account(cx: &mut TestAppContext) {
    use agentz_protocol::thread::HandoffMark;
    use std::cell::RefCell;

    let options = || {
        serde_json::from_value::<Vec<acp::SessionConfigOption>>(serde_json::json!([
            {"id": "model", "name": "Model", "category": "model", "type": "select",
             "currentValue": "sonnet",
             "options": [{"value": "sonnet", "name": "Sonnet 4.6"},
                         {"value": "opus", "name": "Opus 5.5"}]},
        ]))
        .expect("options")
    };
    let (view, cx) = open(2, false, cx);
    let mock = AgentId::new("mock");
    let mut accounts = first_account(None);
    if let Some(account) = accounts.account_mut(AccountId(1)) {
        account.settings.known_config_options = options();
    }
    let work = accounts.add();
    if let Some(account) = accounts.account_mut(work) {
        account.choices.label = Some("Work".into());
        account.logged_in = Some(true);
        account.settings.known_config_options = options();
    }
    let codex = AgentId::new("codex");
    let mut codex_accounts = first_account(None);
    if let Some(account) = codex_accounts.account_mut(AccountId(1)) {
        account.settings.known_config_options = options();
    }
    let side = codex_accounts.add();
    if let Some(account) = codex_accounts.account_mut(side) {
        account.logged_in = Some(true);
        account.settings.known_config_options = options();
    }
    let requests: Rc<RefCell<Vec<Request>>> = Rc::default();
    let client = view.read_with(cx, |view, _| view.client.clone());
    cx.update(|_, cx| install_agents(&client, &[("mock", "Mock"), ("codex", "Codex")], cx));
    client.update(cx, |client, cx| {
        let requests = requests.clone();
        client.answer_for_test(move |request| {
            requests.borrow_mut().push(request.clone());
            matches!(request, Request::SwitchAgent { .. }).then_some(Response::Ok)
        });
        client.set_accounts_for_test(
            [(mock.clone(), accounts), (codex.clone(), codex_accounts)].into(),
            cx,
        );
    });
    let agent = |account| ThreadAgent {
        agent_id: "mock".into(),
        name: "Mock".into(),
        account,
    };
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    thread.update(cx, |thread, cx| {
        thread.set_entries_for_test(
            vec![
                Entry::UserMessage("Fix the login".into()),
                Entry::AgentMessage("Fixed it.".into()),
                Entry::UserMessage("Add a test".into()),
            ],
            cx,
        );
        thread.update_state_for_test(
            |state| {
                state.config_options = options();
                state.handoffs.push(HandoffMark {
                    entry: 2,
                    source: HandoffSource::Agent {
                        from: agent(Some(work)),
                        to: agent(Some(AccountId(1))),
                        since: 0,
                    },
                    made_at: crate::clock::now(),
                })
            },
            cx,
        );
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("new-thread").is_none());
    assert!(cx.debug_bounds("handoff-divider-2").is_some());
    assert!(cx.debug_bounds("handoff-divider-0").is_none());
    assert!(cx.debug_bounds("who-answers").is_some());

    let click = |selector: &'static str, cx: &mut VisualTestContext| {
        let bounds = cx
            .debug_bounds(selector)
            .unwrap_or_else(|| panic!("{selector} is shown"));
        cx.simulate_click(bounds.center(), gpui::Modifiers::none());
        cx.run_until_parked();
    };
    let switched = |requests: &RefCell<Vec<Request>>| {
        requests
            .borrow()
            .iter()
            .filter_map(|request| match request {
                Request::SwitchAgent {
                    thread_id,
                    agent_id,
                    account,
                    ..
                } => Some((*thread_id, agent_id.clone(), *account)),
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    // The thread's own account changes no agent: the model pick goes to its session, and
    // picking the model it's on already sends nothing.
    let model_sets = |cx: &mut VisualTestContext| {
        sent(&client, cx)
            .iter()
            .filter(|request| {
                matches!(
                    request,
                    Request::SetConfigOption { config_id, .. } if &*config_id.0 == "model"
                )
            })
            .count()
    };
    click("who-answers", cx);
    click("picker-target-mock-1", cx);
    click("picker-model-0-sonnet", cx);
    assert!(switched(&requests).is_empty());
    assert_eq!(model_sets(cx), 0);
    // The picker stays open after a pick.
    click("picker-target-mock-1", cx);
    click("picker-model-0-opus", cx);
    assert!(switched(&requests).is_empty());
    assert_eq!(model_sets(cx), 1);

    // Work is the second account tab, and picking its model switches to Work with it.
    click("picker-target-mock-2", cx);
    click("picker-model-1-sonnet", cx);
    assert_eq!(
        switched(&requests),
        vec![(ThreadId(2), mock.clone(), AccountChoice::Account(work))]
    );

    // The accounts keep their order in the first menu.
    let top = |selector: &'static str, cx: &mut VisualTestContext| {
        cx.debug_bounds(selector)
            .unwrap_or_else(|| panic!("{selector} is shown"))
            .top()
    };
    requests.borrow_mut().clear();
    let store = view.read_with(cx, |view, _| view.store.clone());
    let mut on_work = snapshot(Some("Fix the login"));
    on_work.threads[1].account = Some(work);
    store.update(cx, |store, cx| store.set_snapshot(on_work, cx));
    cx.run_until_parked();
    // Still open, it follows the thread to Work.
    assert!(top("picker-target-mock-1", cx) < top("picker-target-mock-2", cx));
    dismiss_menu(cx);
    assert!(cx.debug_bounds("picker-target-mock-1").is_none());

    // Another agent's account goes on with that agent on it.
    click("who-answers", cx);
    click("picker-target-codex-2", cx);
    click("picker-model-3-sonnet", cx);
    assert_eq!(
        switched(&requests),
        vec![(ThreadId(2), codex.clone(), AccountChoice::Account(side))]
    );

    // Also while the agent works: picking another agent's model schedules it for the next message.
    requests.borrow_mut().clear();
    thread.update(cx, |thread, cx| thread.set_working_for_test(true, cx));
    cx.run_until_parked();
    click("picker-target-codex-1", cx);
    click("picker-model-2-sonnet", cx);
    assert_eq!(
        switched(&requests),
        vec![(ThreadId(2), codex, AccountChoice::Account(AccountId(1)))]
    );
}

/// After a reset, the message that failed goes as Retry sends it, whole and shown once. One the
/// server didn't keep goes with what it mentions, and one that isn't loaded here is said not to
/// have gone.
#[gpui::test]
fn a_reset_sends_the_whole_message_again(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    let (thread, client) = view.read_with(cx, |view, _| (view.thread.clone(), view.client.clone()));
    let send_again = |cx: &mut VisualTestContext| -> Vec<Request> {
        let before = sent(&client, cx).len();
        view.update(cx, |view, cx| view.send_last_message_again(cx));
        cx.run_until_parked();
        sent(&client, cx).split_off(before)
    };
    let message = vec![Entry::UserMessage(
        "Fix [@total.ts](file:///tmp/demo/total.ts)".into(),
    )];
    thread.update(cx, |thread, cx| {
        thread.set_entries_for_test(message.clone(), cx);
        thread.set_status_for_test(ConnectionStatus::Ready, cx);
        thread.set_turn_error_for_test("Usage limit reached", cx);
    });
    cx.run_until_parked();
    let requests = send_again(cx);
    assert!(
        requests
            .iter()
            .any(|request| matches!(request, Request::RetryMessage(_)))
    );
    assert!(
        !requests
            .iter()
            .any(|request| matches!(request, Request::Prompt { .. }))
    );

    thread.update(cx, |thread, cx| {
        thread.update_state_for_test(|state| state.failed_message = None, cx);
        thread.set_entries_for_test(vec![Entry::AgentMessage("Looking".into())], cx);
    });
    let requests = send_again(cx);
    assert!(
        !requests
            .iter()
            .any(|request| matches!(request, Request::Prompt { .. }))
    );
    assert!(view.read_with(cx, |view, _| view.continue_error.is_some()));

    thread.update(cx, |thread, cx| thread.set_entries_for_test(message, cx));
    let requests = send_again(cx);
    assert!(requests.iter().any(|request| matches!(
        request,
        Request::Prompt { prompt, .. } if *prompt == [
            PromptPart::Text("Fix ".into()),
            PromptPart::Path("/tmp/demo/total.ts".into()),
        ]
    )));
}
