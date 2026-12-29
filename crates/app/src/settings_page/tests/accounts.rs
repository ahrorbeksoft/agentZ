//! Tests of an agent's accounts: adding one in its dialog, their lines and cards, and how
//! they're named.

use super::*;

/// Add Account is a dialog: how to log in and Copy settings from, the login's progress or
/// why it failed, then the account added. An account that's already there is refused, and
/// Cancel removes the empty account.
#[gpui::test]
fn adding_an_account_is_a_dialog_from_login_to_result(cx: &mut TestAppContext) {
    let hour = Duration::from_secs(3600);
    let mock = AgentId::new("mock");
    let mut mock_listing = listing(
        "mock",
        "Mock",
        InstallState::Installed {
            version: "2.0.0".into(),
            update_available: false,
        },
    );
    mock_listing.accounts = Some(AccountSupport {
        folder: "/tmp/agentz-test/accounts/mock".into(),
        reads_usage: true,
        ..AccountSupport::default()
    });
    let mut accounts = AgentAccounts {
        accounts: vec![account(
            1,
            None,
            Some(AccountStatus {
                email: Some("alex@hey.com".into()),
                windows: vec![limit("5-hour", 38., 2 * hour, 5 * hour)],
                ..AccountStatus::default()
            }),
        )],
        last_id: 1,
        ..AgentAccounts::default()
    };
    let requests: Rc<RefCell<Vec<Request>>> = Rc::default();
    let next_id = Rc::new(std::cell::Cell::new(3));
    let client = cx.update(|cx| {
        crate::init_for_test(cx);
        super::init(cx);
        let client = ServerClient::new_for_test(MachineId::Local, "This Mac".into(), cx);
        let registry = client.read(cx).registry().clone();
        registry.update(cx, |registry, cx| {
            registry.set_snapshot(
                RegistrySnapshot {
                    agents: vec![mock_listing],
                    is_fetching: false,
                    fetch_error: None,
                },
                cx,
            )
        });
        let requests = requests.clone();
        let next_id = next_id.clone();
        let accounts = accounts.clone();
        client.update(cx, |client, cx| {
            client.answer_for_test(move |request| {
                requests.borrow_mut().push(request.clone());
                match request {
                    Request::OpenLoginSession { account, .. } => {
                        Some(Response::LoginSessionOpened(account.map_or(100, |id| id.0)))
                    }
                    Request::SubscribeThread(ConnectionId::LoginSession(id)) => {
                        Some(Response::Thread(login_session(*id == 1).window()))
                    }
                    Request::AddAccount(_) => {
                        let id = next_id.get();
                        next_id.set(id + 1);
                        Some(Response::AccountAdded(AccountId(id)))
                    }
                    Request::RemoveAccount { .. } | Request::Authenticate { .. } => {
                        Some(Response::Ok)
                    }
                    _ => None,
                }
            });
            client.set_accounts_for_test([(mock.clone(), accounts)].into(), cx);
        });
        crate::machines::init_for_test(vec![client.clone()], cx);
        client
    });
    let (page, cx) = open_page_with_dialogs(cx);
    page.update_in(cx, |page, window, cx| {
        page.show_agent_accounts(MachineId::Local, &mock, window, cx)
    });
    cx.run_until_parked();
    let click = |selector: &'static str, cx: &mut gpui::VisualTestContext| {
        let bounds = cx
            .debug_bounds(selector)
            .unwrap_or_else(|| panic!("{selector} is shown"));
        cx.simulate_click(bounds.center(), gpui::Modifiers::none());
        cx.run_until_parked();
    };
    let sent = |request: &Request| requests.borrow().contains(request);
    let removed = |id: u64| Request::RemoveAccount {
        agent_id: mock.clone(),
        account: AccountId(id),
    };
    // The server adds the account it was asked for, which then has its login session.
    let publish = |accounts: &AgentAccounts, cx: &mut gpui::VisualTestContext| {
        client.update(cx, |client, cx| {
            client.set_accounts_for_test([(mock.clone(), accounts.clone())].into(), cx)
        });
        cx.run_until_parked();
    };
    let list =
        |accounts: &mut AgentAccounts, account: Account, cx: &mut gpui::VisualTestContext| {
            accounts.last_id = account.id.0;
            accounts.accounts.push(account);
            publish(accounts, cx);
        };
    let connection = |id: u64, cx: &mut gpui::VisualTestContext| {
        page.read_with(cx, |page, _| {
            page.agent_panel()
                .and_then(|panel| panel.session(Some(AccountId(id))))
                .map(|session| session.connection.clone())
                .expect("the account has its login session")
        })
    };

    // One account is its card, with no lines.
    assert!(cx.debug_bounds("account-card-1").is_some());
    assert!(cx.debug_bounds("account-lines").is_none());
    click("account-add", cx);
    assert!(sent(&Request::AddAccount(mock.clone())));
    assert!(cx.debug_bounds("add-account-dialog").is_some());
    let mut new_account = account(3, None, None);
    new_account.settings_from = SettingsSource::Account(AccountId(1));
    list(&mut accounts, new_account, cx);

    // 1: how to log in, and Copy settings from. The account isn't on the page yet.
    assert!(cx.debug_bounds("add-account-dialog").is_some());
    assert!(cx.debug_bounds("copy-settings-3").is_some());
    assert!(cx.debug_bounds("add-account-back").is_none());
    assert!(cx.debug_bounds("account-lines").is_none());
    assert!(cx.debug_bounds("account-card-3").is_none());
    click("login-method-login", cx);
    assert!(requests.borrow().iter().any(|request| matches!(
        request,
        Request::Authenticate {
            connection: ConnectionId::LoginSession(3),
            ..
        }
    )));

    // 2: its progress, with Back; then why it failed, with Retry.
    let thread = connection(3, cx);
    thread.update(cx, |thread, cx| {
        thread.update_state_for_test(
            |state| state.authenticating = Some(acp::AuthMethodId::new("login")),
            cx,
        )
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("copy-settings-3").is_none());
    assert!(cx.debug_bounds("add-account-back").is_some());
    thread.update(cx, |thread, cx| {
        thread.update_state_for_test(
            |state| {
                state.authenticating = None;
                state.auth_error = Some("The code expired.".into());
            },
            cx,
        )
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("login-try-again").is_some());
    click("add-account-back", cx);
    assert!(cx.debug_bounds("login-method-login").is_some());
    assert!(cx.debug_bounds("login-try-again").is_none());

    // 3: logged in, its first read; then why that failed, with Retry.
    click("login-method-login", cx);
    thread.update(cx, |thread, cx| {
        thread.update_state_for_test(
            |state| {
                state.auth_error = None;
                state.status = ConnectionStatus::Ready;
                state.logged_in = Some(true);
            },
            cx,
        )
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("add-account-reading").is_some());
    assert!(cx.debug_bounds("add-account-added").is_none());
    accounts.accounts[1].read_error = Some("Anthropic didn't answer".into());
    publish(&accounts, cx);
    assert!(cx.debug_bounds("add-account-reading").is_none());
    assert!(cx.debug_bounds("add-account-read-failed").is_some());
    click("add-account-read-retry", cx);
    assert!(sent(&Request::RefreshUsage {
        agent_id: mock.clone(),
        account: Some(AccountId(3)),
    }));

    // 4: read, the account added, with its limits, and Done.
    accounts.accounts[1] = Account {
        settings_from: SettingsSource::Account(AccountId(1)),
        ..account(
            3,
            None,
            Some(AccountStatus {
                email: Some("work@acme.co".into()),
                plan: Some("Pro".into()),
                windows: vec![limit("5-hour", 10., 2 * hour, 5 * hour)],
                ..AccountStatus::default()
            }),
        )
    };
    publish(&accounts, cx);
    assert!(cx.debug_bounds("add-account-added").is_some());
    assert!(cx.debug_bounds("limit-added-3-window-0").is_some());
    click("add-account-done", cx);
    assert!(cx.debug_bounds("add-account-dialog").is_none());
    assert!(!sent(&removed(3)));
    // It sits in the list, which is lines now.
    assert!(cx.debug_bounds("account-line-1").is_some());
    assert!(cx.debug_bounds("account-line-3").is_some());

    // A login that's an account already there adds nothing, and says so.
    click("account-add", cx);
    list(&mut accounts, account(4, None, None), cx);
    assert!(cx.debug_bounds("login-method-login").is_some());
    accounts
        .accounts
        .retain(|account| account.id != AccountId(4));
    accounts.duplicate = Some(DuplicateLogin {
        account: AccountId(4),
        email: "work@acme.co".into(),
    });
    publish(&accounts, cx);
    assert!(cx.debug_bounds("add-account-duplicate").is_some());
    click("add-account-done", cx);
    assert!(cx.debug_bounds("add-account-dialog").is_none());
    assert!(!sent(&removed(4)));

    // Cancel, or closing the dialog, removes the account added for it.
    click("account-add", cx);
    list(&mut accounts, account(5, None, None), cx);
    click("add-account-cancel", cx);
    assert!(cx.debug_bounds("add-account-dialog").is_none());
    assert!(sent(&removed(5)));
    click("account-add", cx);
    list(&mut accounts, account(6, None, None), cx);
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert!(cx.debug_bounds("add-account-dialog").is_none());
    assert!(sent(&removed(6)));

    // The keys do it too: ↓ or Tab to a way to log in, and Enter picks it.
    let authenticated = |id: u64| {
        requests.borrow().iter().any(|request| {
            matches!(
                request,
                Request::Authenticate {
                    connection: ConnectionId::LoginSession(session),
                    ..
                } if *session == id
            )
        })
    };
    let opened = |id: u64| {
        requests
            .borrow()
            .iter()
            .filter(|request| {
                matches!(request, Request::OpenLoginSession { account, .. }
                    if *account == Some(AccountId(id)))
            })
            .count()
    };
    click("account-add", cx);
    list(&mut accounts, account(7, None, None), cx);
    cx.simulate_keystrokes("down enter");
    cx.run_until_parked();
    assert!(authenticated(7));

    // The machine's connection ends the login session, and it opens again on the next one:
    // the agent didn't fail to start.
    assert_eq!(opened(7), 1);
    let session = connection(7, cx);
    client.update(cx, |client, cx| client.reconnect_for_test(cx));
    session.update(cx, |session, cx| session.closed(cx));
    cx.run_until_parked();
    assert_eq!(opened(7), 2);
    assert!(cx.debug_bounds("add-account-retry").is_none());
    assert!(cx.debug_bounds("login-method-login").is_some());

    // A failed change says so in the dialog, over the page it would be hidden on.
    click("copy-settings-7", cx);
    click("copy-settings-from-3", cx);
    assert!(cx.debug_bounds("add-account-error").is_some());

    // A login that went through keeps the account, though nothing has checked it yet and
    // the connection drops: closing the dialog doesn't take the login with it.
    click("login-method-login", cx);
    let session = connection(7, cx);
    session.update(cx, |session, cx| {
        session.update_state_for_test(
            |state| {
                state.authenticating = Some(acp::AuthMethodId::new("login"));
                state.logged_in = Some(false);
            },
            cx,
        )
    });
    cx.run_until_parked();
    session.update(cx, |session, cx| {
        session.update_state_for_test(
            |state| {
                state.authenticating = None;
                state.logged_in = None;
                state.status = ConnectionStatus::Connecting;
            },
            cx,
        )
    });
    cx.run_until_parked();
    session.update(cx, |session, cx| session.closed(cx));
    cx.run_until_parked();
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert!(cx.debug_bounds("add-account-dialog").is_none());
    assert!(!sent(&removed(7)));
}

#[gpui::test]
fn several_accounts_are_lines_whose_cards_open_in_a_dialog(cx: &mut TestAppContext) {
    let hour = Duration::from_secs(3600);
    let mock = AgentId::new("mock");
    let mut mock_listing = listing(
        "mock",
        "Mock",
        InstallState::Installed {
            version: "2.0.0".into(),
            update_available: false,
        },
    );
    mock_listing.accounts = Some(AccountSupport {
        folder: "/tmp/agentz-test/accounts/mock".into(),
        reads_usage: true,
        usage_page: Some("https://example.com/usage".into()),
        copies_settings_files: true,
        loads_skills: false,
        ..AccountSupport::default()
    });
    let work = AccountStatus {
        email: Some("alex@acme.co".into()),
        plan: Some("Team".into()),
        windows: vec![
            limit("5-hour", 100., 2 * hour, 5 * hour),
            limit("Weekly", 56., 72 * hour, 168 * hour),
        ],
        // Codex-like: a reset it was granted.
        limit_resets: Some(LimitResets {
            available: 1,
            next_expires_at: Some(crate::clock::now() + 27 * 24 * hour),
        }),
        extra_usage: Some(ExtraUsage {
            label: "Credits".into(),
            summary: "1,240 left".into(),
        }),
        ..AccountStatus::default()
    };
    // Antigravity-like: pools of limits.
    let pooled = AccountStatus {
        email: Some("alex@hey.com".into()),
        plan: Some("Max 5x".into()),
        windows: vec![limit("5-hour", 38., 2 * hour, 5 * hour)],
        pool: Some("Gemini Models".into()),
        other_pools: vec![LimitPool {
            label: "Claude Models".into(),
            windows: vec![
                limit("5-hour", 3., 2 * hour, 5 * hour),
                limit("Weekly", 4., 72 * hour, 168 * hour),
            ],
        }],
        ..AccountStatus::default()
    };
    let mut accounts = AgentAccounts {
        accounts: vec![
            account(1, Some("Work"), Some(work)),
            account(2, None, None),
            account(3, None, Some(pooled)),
        ],
        default_account: Some(AccountId(1)),
        last_id: 3,
        ..AgentAccounts::default()
    };
    let requests: Rc<RefCell<Vec<Request>>> = Rc::default();
    let client = cx.update(|cx| {
        crate::init_for_test(cx);
        super::init(cx);
        let client = ServerClient::new_for_test(MachineId::Local, "This Mac".into(), cx);
        let registry = client.read(cx).registry().clone();
        registry.update(cx, |registry, cx| {
            registry.set_snapshot(
                RegistrySnapshot {
                    agents: vec![mock_listing],
                    is_fetching: false,
                    fetch_error: None,
                },
                cx,
            )
        });
        let requests = requests.clone();
        let accounts = accounts.clone();
        client.update(cx, |client, cx| {
            client.answer_for_test(move |request| {
                requests.borrow_mut().push(request.clone());
                match request {
                    // Each account's session is its id.
                    Request::OpenLoginSession { account, .. } => {
                        Some(Response::LoginSessionOpened(account.map_or(100, |id| id.0)))
                    }
                    Request::SubscribeThread(ConnectionId::LoginSession(id)) => Some(
                        Response::Thread(login_session(*id == 1 || *id == 3).window()),
                    ),
                    Request::AddAccount(_) => Some(Response::AccountAdded(AccountId(4))),
                    Request::RemoveAccount { .. }
                    | Request::UpdateAccount { .. }
                    | Request::RefreshUsage { .. }
                    | Request::UseLimitReset { .. } => Some(Response::Ok),
                    _ => None,
                }
            });
            client.set_accounts_for_test([(AgentId::new("mock"), accounts)].into(), cx);
        });
        crate::machines::init_for_test(vec![client.clone()], cx);
        client
    });
    let (page, cx) = open_page_with_dialogs(cx);
    let confirms: Rc<RefCell<Vec<ConfirmRequest>>> = Rc::default();
    cx.update(|_, cx| {
        let confirms = confirms.clone();
        cx.subscribe(&page, move |_, event: &SettingsPageEvent, _| {
            if let SettingsPageEvent::Confirm(request) = event {
                confirms.borrow_mut().push(request.clone());
            }
        })
        .detach();
    });
    page.update_in(cx, |page, window, cx| page.show_agents(window, cx));
    cx.run_until_parked();
    let click = |selector: &'static str, cx: &mut gpui::VisualTestContext| {
        let bounds = cx
            .debug_bounds(selector)
            .unwrap_or_else(|| panic!("{selector} is shown"));
        cx.simulate_click(bounds.center(), gpui::Modifiers::none());
        cx.run_until_parked();
    };
    click("agent-row-mock", cx);
    let sent = |request: &Request| requests.borrow().contains(request);

    // Several accounts are lines, in the order they were added, each with a cell per
    // window. Their cards open in a dialog.
    let work = cx
        .debug_bounds("account-line-1")
        .expect("an account is listed");
    let new = cx
        .debug_bounds("account-line-2")
        .expect("a new account is listed");
    let personal = cx
        .debug_bounds("account-line-3")
        .expect("another account is listed");
    assert!(work.top() < new.top() && new.top() < personal.top());
    assert!(cx.debug_bounds("account-card-1").is_none());
    assert!(cx.debug_bounds("limit-line-1-bar-0").is_some());
    assert!(cx.debug_bounds("limit-line-1-bar-1").is_some());
    assert!(cx.debug_bounds("limit-line-3-bar-1").is_none());
    assert!(cx.debug_bounds("limit-line-2-bar-0").is_none());
    assert!(cx.debug_bounds("account-dialog").is_none());

    // In a narrow window the limits give way before the name does, and nothing leaves the line.
    for (window_width, name_width) in [(760., 198.), (680., 140.)] {
        cx.simulate_resize(gpui::size(px(window_width), px(900.)));
        cx.run_until_parked();
        let line = cx.debug_bounds("account-line-1").expect("the line");
        let bars = ["limit-line-1-bar-0", "limit-line-1-bar-1"]
            .map(|bar| cx.debug_bounds(bar).expect("the limit's bar"));
        // Between the line's 16 px at its left and the 16 px before the first limit.
        let name = bars[0].left() - line.left() - px(32.);
        assert!(name >= px(name_width), "{bars:?} in {line:?}");
        assert!(bars[1].right() < line.right(), "{bars:?} in {line:?}");
    }
    cx.simulate_resize(gpui::size(px(1920.), px(1080.)));
    cx.run_until_parked();

    click("account-line-3", cx);
    assert!(cx.debug_bounds("account-dialog").is_some());
    assert!(cx.debug_bounds("account-card-3").is_some());
    assert!(cx.debug_bounds("account-tag-default-3").is_none());
    // The head says when the limits were read, before the ⋯ menu and ×.
    let read = cx
        .debug_bounds("account-read-3")
        .expect("the read's time is shown");
    let menu = cx
        .debug_bounds("account-menu-3")
        .expect("the account has a menu");
    let close = cx
        .debug_bounds("account-dialog-close")
        .expect("the dialog has ×");
    assert!(read.right() <= menu.left() && menu.right() <= close.left());

    // A row per window, with a line where even spending would be: 2 hours of 5 are left.
    assert!(cx.debug_bounds("limit-3-window-0").is_some());
    assert!(cx.debug_bounds("limit-3-window-1").is_none());
    let bar = cx
        .debug_bounds("limit-3-bar-0")
        .expect("the window has a bar");
    let hairline = cx
        .debug_bounds("limit-3-hairline-0")
        .expect("the bar has its line");
    let share = f32::from(hairline.left() - bar.left()) / f32::from(bar.size.width);
    assert!((share - 0.4).abs() < 0.02, "the line is at {share}");

    // An account with pools has a tab for each.
    let tabs = cx.debug_bounds("limit-tabs-3").expect("its pools are tabs");
    assert!(tabs.bottom() <= bar.top());
    assert!(cx.debug_bounds("limit-3-1-window-1").is_none());
    cx.simulate_click(
        gpui::point(tabs.right() - px(4.), tabs.center().y),
        gpui::Modifiers::none(),
    );
    cx.run_until_parked();
    assert!(cx.debug_bounds("limit-3-1-window-1").is_some());
    assert!(cx.debug_bounds("limit-3-window-0").is_none());

    assert!(cx.debug_bounds("at-limit-3").is_some());
    assert!(cx.debug_bounds("limit-resets-3").is_none());
    assert!(cx.debug_bounds("extra-usage-3").is_none());
    click("account-dialog-close", cx);
    assert!(cx.debug_bounds("account-dialog").is_none());

    // An account with limit resets has a line for them under its limits, whose Use Reset
    // asks first.
    click("account-line-1", cx);
    assert!(cx.debug_bounds("account-tag-default-1").is_some());
    assert!(cx.debug_bounds("limit-tabs-1").is_none());
    let resets = cx
        .debug_bounds("limit-resets-1")
        .expect("Work's resets are under its limits");
    let weekly = cx
        .debug_bounds("limit-1-window-1")
        .expect("Work has a weekly window");
    assert!(resets.top() >= weekly.bottom());
    // Its credits are under them, with the vendor's page to manage them.
    let extra_usage = cx
        .debug_bounds("extra-usage-1")
        .expect("Work's credits are under its limits");
    assert!(extra_usage.top() >= resets.bottom());
    assert!(cx.debug_bounds("extra-usage-manage-1").is_some());
    click("use-limit-reset-1", cx);
    assert!(
        !requests
            .borrow()
            .iter()
            .any(|request| matches!(request, Request::UseLimitReset { .. }))
    );
    let confirm = confirms
        .borrow_mut()
        .pop()
        .expect("using a reset asks first");
    assert_eq!(confirm.title.as_ref(), "Use a limit reset?");
    assert_eq!(
        confirm.message.as_ref(),
        "This clears Work's 5-hour and weekly limits now (alex@acme.co, Mock). It uses your \
         only reset and can't be undone."
    );
    cx.update(|window, cx| (confirm.on_confirm)(window, cx));
    cx.run_until_parked();
    assert!(sent(&Request::UseLimitReset {
        agent_id: mock.clone(),
        account: Some(AccountId(1)),
    }));

    // The ⋯ menu refreshes the usage.
    click("account-menu-1", cx);
    click("account-menu-refresh", cx);
    assert!(sent(&Request::RefreshUsage {
        agent_id: mock.clone(),
        account: Some(AccountId(1)),
    }));
    assert!(cx.debug_bounds("account-menu-refresh").is_none());

    // "When a limit is reached" offers Stop and Continue at reset, under the limits.
    let at_limit = cx
        .debug_bounds("at-limit-1")
        .expect("the account has the choice");
    assert!(at_limit.top() > extra_usage.bottom());
    cx.simulate_click(at_limit.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    assert!(cx.debug_bounds("at-limit-1-Stop").is_some());
    click("at-limit-1-ContinueAtReset", cx);
    assert!(sent(&Request::UpdateAccount {
        agent_id: mock.clone(),
        account: Some(AccountId(1)),
        change: AccountChange::SetAtLimit(AtLimit::ContinueAtReset),
    }));

    // Rename edits the name in place: Enter keeps it, Escape doesn't.
    let rename = |cx: &mut gpui::VisualTestContext| {
        page.update_in(cx, |page, window, cx| {
            page.start_account_rename(Some(AccountId(1)), window, cx);
            page.focus_account_rename(window, cx);
        });
        cx.run_until_parked();
    };
    rename(cx);
    page.read_with(cx, |page, cx| {
        let rename = page
            .agent_panel()
            .and_then(|panel| panel.renaming.as_ref())
            .expect("the name is being edited");
        assert_eq!(rename.input.read(cx).text().as_ref(), "Work");
    });
    cx.simulate_input("Job");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert!(sent(&Request::UpdateAccount {
        agent_id: mock.clone(),
        account: Some(AccountId(1)),
        change: AccountChange::Rename(Some("Job".into())),
    }));
    assert!(page.read_with(cx, |page, _| {
        page.agent_panel()
            .is_some_and(|panel| panel.renaming.is_none())
    }));
    requests.borrow_mut().clear();
    rename(cx);
    cx.simulate_input("Side");
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert!(
        !requests
            .borrow()
            .iter()
            .any(|request| matches!(request, Request::UpdateAccount { .. }))
    );
    assert!(page.read_with(cx, |page, _| {
        page.agent_panel()
            .is_some_and(|panel| panel.renaming.is_none())
    }));
    // Focus is back in the dialog, which Escape closes.
    assert!(cx.debug_bounds("account-dialog").is_some());
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert!(cx.debug_bounds("account-dialog").is_none());

    // An account that hasn't logged in yet is the New account card, which Cancel removes
    // without asking.
    click("account-line-2", cx);
    assert!(cx.debug_bounds("account-menu-2").is_none());
    assert!(cx.debug_bounds("limit-2-window-0").is_none());
    click("account-cancel-2", cx);
    assert!(sent(&Request::RemoveAccount {
        agent_id: mock.clone(),
        account: AccountId(2),
    }));
    assert!(confirms.borrow().is_empty());
    accounts
        .accounts
        .retain(|account| account.id != AccountId(2));
    client.update(cx, |client, cx| {
        client.set_accounts_for_test([(mock.clone(), accounts.clone())].into(), cx)
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("account-dialog").is_none());
    assert!(cx.debug_bounds("account-line-2").is_none());

    // Removing an account asks first.
    page.update(cx, |page, cx| {
        page.confirm_remove_account(AccountId(1), "Work".into(), cx)
    });
    let confirm = confirms.borrow_mut().pop().expect("removing asks first");
    assert_eq!(confirm.title.as_ref(), "Remove Work?");
    cx.update(|window, cx| (confirm.on_confirm)(window, cx));
    cx.run_until_parked();
    assert!(sent(&Request::RemoveAccount {
        agent_id: mock,
        account: AccountId(1),
    }));
}

/// agentZ runs an agent only on its own accounts, so an agent with none is logged out and
/// offers Add Account, though the server refuses to run it on its own login.
#[gpui::test]
fn an_agent_without_accounts_asks_for_one(cx: &mut TestAppContext) {
    let mut mock_listing = listing(
        "mock",
        "Mock",
        InstallState::Installed {
            version: "2.0.0".into(),
            update_available: false,
        },
    );
    mock_listing.accounts = Some(AccountSupport {
        folder: "/tmp/agentz-test/accounts/mock".into(),
        ..AccountSupport::default()
    });
    cx.update(|cx| {
        crate::init_for_test(cx);
        super::init(cx);
        let client = ServerClient::new_for_test(MachineId::Local, "This Mac".into(), cx);
        let registry = client.read(cx).registry().clone();
        registry.update(cx, |registry, cx| {
            registry.set_snapshot(
                RegistrySnapshot {
                    agents: vec![mock_listing],
                    is_fetching: false,
                    fetch_error: None,
                },
                cx,
            )
        });
        // Unanswered, the agent's own login session fails, as the server refuses it.
        client.update(cx, |client, _| client.answer_for_test(|_| None));
        crate::machines::init_for_test(vec![client], cx);
    });
    let (page, cx) = cx.add_window_view(|_, cx| SettingsPage::new(cx));
    page.update_in(cx, |page, window, cx| {
        page.show_agent_accounts(MachineId::Local, &AgentId::new("mock"), window, cx)
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("account-card-none").is_some());
    assert!(cx.debug_bounds("account-retry").is_none());
    assert!(cx.debug_bounds("account-add").is_some());
    let state = page.read_with(cx, |page, cx| {
        page.agent_panel().map(|panel| panel.agent_state(true, cx))
    });
    assert!(state == Some(AccountState::LoggedOut));
}

/// Scrolling lays the page out every frame, so laying out every account's line made a
/// scroll lag.
#[gpui::test]
fn an_agents_page_lays_out_only_the_account_lines_in_view(cx: &mut TestAppContext) {
    let mut mock_listing = listing(
        "mock",
        "Mock",
        InstallState::Installed {
            version: "2.0.0".into(),
            update_available: false,
        },
    );
    mock_listing.accounts = Some(AccountSupport {
        folder: "/tmp/agentz-test/accounts/mock".into(),
        reads_usage: true,
        usage_page: None,
        copies_settings_files: false,
        loads_skills: false,
        ..AccountSupport::default()
    });
    let accounts = AgentAccounts {
        accounts: (1..=100).map(|id| account(id, None, None)).collect(),
        last_id: 100,
        ..AgentAccounts::default()
    };
    cx.update(|cx| {
        crate::init_for_test(cx);
        super::init(cx);
        let client = ServerClient::new_for_test(MachineId::Local, "This Mac".into(), cx);
        let registry = client.read(cx).registry().clone();
        registry.update(cx, |registry, cx| {
            registry.set_snapshot(
                RegistrySnapshot {
                    agents: vec![mock_listing],
                    is_fetching: false,
                    fetch_error: None,
                },
                cx,
            )
        });
        client.update(cx, |client, cx| {
            client.answer_for_test(|request| match request {
                Request::OpenLoginSession { account, .. } => {
                    Some(Response::LoginSessionOpened(account.map_or(100, |id| id.0)))
                }
                Request::SubscribeThread(ConnectionId::LoginSession(_)) => {
                    Some(Response::Thread(login_session(false).window()))
                }
                _ => None,
            });
            client.set_accounts_for_test([(AgentId::new("mock"), accounts)].into(), cx);
        });
        crate::machines::init_for_test(vec![client], cx);
    });
    let (page, cx) = cx.add_window_view(|_, cx| SettingsPage::new(cx));
    page.update_in(cx, |page, window, cx| {
        page.show_agent_accounts(MachineId::Local, &AgentId::new("mock"), window, cx)
    });
    cx.run_until_parked();

    let first = cx
        .debug_bounds("account-line-1")
        .expect("the first account is in view");
    assert!(cx.debug_bounds("account-line-100").is_none());

    cx.simulate_event(gpui::ScrollEvent {
        position: first.center(),
        delta: gpui::ScrollDelta::Pixels(gpui::point(px(0.), px(-100_000.))),
        ..Default::default()
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("account-line-100").is_some());
    assert!(cx.debug_bounds("account-line-1").is_none());
}

#[test]
fn login_method_subjects() {
    assert_eq!(
        login_method_subject("Log in with Google").as_deref(),
        Some("Google")
    );
    assert_eq!(
        login_method_subject("Login with opencode").as_deref(),
        Some("opencode")
    );
    assert_eq!(login_method_subject("ChatGPT").as_deref(), Some("ChatGPT"));
    assert_eq!(login_method_subject("API Key").as_deref(), Some("API Key"));
    assert_eq!(
        login_method_subject("Use an API key").as_deref(),
        Some("an API key")
    );
    assert_eq!(login_method_subject("Log In"), None);
    assert_eq!(login_method_subject("Login"), None);
}

/// A long account name in a bounded menu ellipsizes instead of wrapping the row taller.
#[gpui::test]
fn long_account_names_in_menus_stay_one_line(cx: &mut TestAppContext) {
    cx.update(crate::init_for_test);
    let (_, cx) = cx.add_window_view(|_, _| AccountMenuRows);
    cx.run_until_parked();

    let short = cx
        .debug_bounds("short-account-menu-row")
        .expect("the short row");
    let long = cx
        .debug_bounds("long-account-menu-row")
        .expect("the long row");
    assert_eq!(long.size.height, short.size.height);
}

struct AccountMenuRows;

impl Render for AccountMenuRows {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let entry = |name: &'static str| AccountEntry {
            account: Some(AccountId(1)),
            name: name.into(),
            is_named: true,
            color: None,
            plan: None,
            email: None,
            windows: Vec::new(),
            limit_resets: None,
            is_logged_out: false,
            is_paused: false,
        };
        v_flex()
            .child(
                div()
                    .debug_selector(|| "short-account-menu-row".into())
                    .w(px(160.))
                    .child(render_account_entry(&entry("Work"), true, cx)),
            )
            .child(
                div()
                    .debug_selector(|| "long-account-menu-row".into())
                    .w(px(160.))
                    .child(render_account_entry(
                        &entry("A very long account name that must not wrap in the menu"),
                        true,
                        cx,
                    )),
            )
    }
}
