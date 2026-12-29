//! Tests of the picker starting an agent whose models were never read as its tab opens.

use super::*;

/// Installs Mock and Codex, with Codex's account in the given login state and no known models.
fn install_unread_codex(
    view: &Entity<AgentView>,
    logged_in: Option<bool>,
    cx: &mut VisualTestContext,
) -> Entity<ServerClient> {
    let client = view.read_with(cx, |view, _| view.client.clone());
    cx.update(|_, cx| install_agents(&client, &[("mock", "Mock"), ("codex", "Codex")], cx));
    let mut codex_accounts = first_account(None);
    if let Some(account) = codex_accounts.account_mut(AccountId(1)) {
        account.logged_in = logged_in;
    }
    client.update(cx, |client, cx| {
        client.set_accounts_for_test(
            [
                (AgentId::new("mock"), first_account(None)),
                (AgentId::new("codex"), codex_accounts),
            ]
            .into(),
            cx,
        )
    });
    cx.run_until_parked();
    client
}

fn record_requests(
    client: &Entity<ServerClient>,
    cx: &mut VisualTestContext,
) -> Rc<RefCell<Vec<Request>>> {
    let requests: Rc<RefCell<Vec<Request>>> = Rc::default();
    client.update(cx, |client, _| {
        let recorded = requests.clone();
        client.hold_unanswered_for_test();
        client.answer_for_test(move |request| {
            recorded.borrow_mut().push(request.clone());
            None
        })
    });
    requests
}

fn login_sessions(requests: &Rc<RefCell<Vec<Request>>>) -> Vec<(String, Option<AccountId>)> {
    requests
        .borrow()
        .iter()
        .filter_map(|request| match request {
            Request::OpenLoginSession { agent_id, account } => {
                Some((agent_id.0.to_string(), *account))
            }
            _ => None,
        })
        .collect()
}

/// A tab whose account was never read starts its agent and says its models are loading.
#[gpui::test]
fn a_never_read_accounts_tab_reads_its_models(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    let client = install_unread_codex(&view, None, cx);
    offer_models(&view, mock_models("sonnet", false), cx);
    let requests = record_requests(&client, cx);

    click_on("who-answers", cx);
    click_selector("picker-target-codex-1", cx);
    assert_eq!(
        login_sessions(&requests),
        vec![("codex".to_string(), Some(AccountId(1)))]
    );
    assert!(cx.debug_bounds("picker-models-loading").is_some());
}

/// An account known logged out isn't started for the picker: its agent may log in by itself.
/// Its tab offers to log in instead, by click or Enter, which moves the thread there.
#[gpui::test]
fn a_logged_out_accounts_tab_isnt_read(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    let client = install_unread_codex(&view, Some(false), cx);
    offer_models(&view, mock_models("sonnet", false), cx);
    let requests = record_requests(&client, cx);

    click_on("who-answers", cx);
    click_selector("picker-target-codex-1", cx);
    assert!(login_sessions(&requests).is_empty());
    assert!(cx.debug_bounds("picker-models-loading").is_none());
    assert!(cx.debug_bounds("picker-agent-1").is_some());
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    let switched = requests.borrow().iter().any(|request| {
        matches!(
            request,
            Request::SwitchAgent { agent_id, config_options, .. }
                if agent_id.0.as_ref() == "codex" && config_options.is_empty()
        )
    });
    assert!(switched, "Enter picks the row");
    assert!(cx.debug_bounds("model-picker").is_none());
}

/// An agent that couldn't start to say what it offers says why, under the row that starts it in
/// the thread, and its tab tries again as it's opened again.
#[gpui::test]
fn a_read_that_failed_says_why_and_is_tried_again(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    let client = install_unread_codex(&view, Some(true), cx);
    offer_models(&view, mock_models("sonnet", false), cx);

    click_on("who-answers", cx);
    // The test's client isn't connected, so the request fails.
    click_selector("picker-target-codex-1", cx);
    assert!(cx.debug_bounds("picker-models-loading").is_none());
    assert!(cx.debug_bounds("picker-agent-1").is_some());
    assert!(cx.debug_bounds("picker-read-failure").is_some());

    let requests = record_requests(&client, cx);
    click_selector("picker-tab-favorites", cx);
    click_selector("picker-target-codex-1", cx);
    assert_eq!(login_sessions(&requests).len(), 1);
    assert!(cx.debug_bounds("picker-models-loading").is_some());
}

/// Known models are read again once their tab has been open for a moment, not as it's passed,
/// and the next opening of the picker doesn't start the agent for them again until a while
/// later, or once the account changed.
#[gpui::test]
fn known_models_are_read_again_only_after_a_while(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    let client = install_picker_agents(&view, cx);
    let mut accounts = client.read_with(cx, |client, _| {
        client.agent_accounts(&AgentId::new("codex")).cloned()
    });
    let account = accounts
        .as_mut()
        .and_then(|codex| codex.account_mut(AccountId(1)));
    account.expect("Codex's account").logged_in = Some(true);
    let mut codex = accounts.expect("Codex's accounts");
    let set_codex = |codex: AgentAccounts, cx: &mut VisualTestContext| {
        let accounts = [
            (AgentId::new("mock"), first_account(None)),
            (AgentId::new("codex"), codex),
        ];
        client.update(cx, |client, cx| {
            client.set_accounts_for_test(accounts.into(), cx)
        });
    };
    set_codex(codex.clone(), cx);
    offer_models(&view, mock_models("sonnet", false), cx);
    let requests: Rc<RefCell<Vec<Request>>> = Rc::default();
    client.update(cx, |client, _| {
        let recorded = requests.clone();
        client.hold_unanswered_for_test();
        client.answer_for_test(move |request| {
            recorded.borrow_mut().push(request.clone());
            match request {
                Request::OpenLoginSession { .. } => Some(Response::LoginSessionOpened(100)),
                Request::SubscribeThread(agentz_protocol::ConnectionId::LoginSession(_)) => {
                    let mut session = agentz_protocol::thread::ThreadView::default();
                    session.state.status = ConnectionStatus::Ready;
                    Some(Response::Thread(session.window()))
                }
                _ => None,
            }
        })
    });
    let wait = |time: u64, cx: &mut VisualTestContext| {
        cx.executor().advance_clock(Duration::from_millis(time));
        cx.run_until_parked();
    };
    let started = || login_sessions(&requests).len();

    // On to the next tab before the moment is up.
    click_on("who-answers", cx);
    click_selector("picker-target-codex-1", cx);
    wait(100, cx);
    click_selector("picker-target-mock-1", cx);
    wait(1_000, cx);
    assert_eq!(started(), 0);

    click_selector("picker-target-codex-1", cx);
    wait(400, cx);
    assert_eq!(started(), 1);

    let open_codex_again = |cx: &mut VisualTestContext| {
        cx.simulate_keystrokes("escape");
        cx.run_until_parked();
        assert!(cx.debug_bounds("model-picker").is_none());
        click_on("who-answers", cx);
        click_selector("picker-target-codex-1", cx);
        wait(400, cx);
    };
    open_codex_again(cx);
    assert_eq!(started(), 1, "read a moment ago");
    wait(16 * 60 * 1_000, cx);
    open_codex_again(cx);
    assert_eq!(started(), 2, "read a while ago");
    let account = codex.account_mut(AccountId(1));
    account.expect("Codex's account").status = Some(agentz_protocol::accounts::StatusRead {
        status: agentz_protocol::accounts::AccountStatus {
            plan: Some("Pro".into()),
            ..Default::default()
        },
        read_at: std::time::UNIX_EPOCH,
    });
    set_codex(codex, cx);
    open_codex_again(cx);
    assert_eq!(started(), 3, "another plan may have other models");
}
