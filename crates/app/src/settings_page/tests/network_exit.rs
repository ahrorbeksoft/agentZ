//! An account's Network exit row: Direct and each of your other machines, picking one through
//! the credential its server grants, asking first when its exit is off, and saying in red when
//! it can't be reached.

use agentz_protocol::https_exit::{ExitGrant, NetworkExit};
use agentz_protocol::network::{NetworkRequest, NetworkResponse, NetworkStatus};

use super::*;

/// This Mac, with Mock and one account, and devbox1, whose server grants exit credentials.
fn machines(
    requests: &Rc<RefCell<Vec<Request>>>,
    accounts: AgentAccounts,
    cx: &mut App,
) -> (Entity<ServerClient>, Entity<ServerClient>) {
    crate::init_for_test(cx);
    super::init(cx);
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
    let local = ServerClient::new_for_test(
        MachineId::Local,
        "This Mac".into(),
        SpacesSnapshot::default(),
        cx,
    );
    let devbox = ServerClient::new_for_test(
        MachineId::Remote(1),
        "devbox1".into(),
        SpacesSnapshot::default(),
        cx,
    );
    let registry = local.read(cx).registry().clone();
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
    for (client, machine_id) in [(&local, "this-mac"), (&devbox, "devbox")] {
        let requests = requests.clone();
        client.update(cx, |client, cx| {
            client.set_online_for_test(cx);
            client.set_machine_id(Some(machine_id.into()));
            client.answer_for_test(move |request| {
                requests.borrow_mut().push(request.clone());
                match request {
                    Request::Network(NetworkRequest::GrantExit { .. }) => {
                        Some(Response::Network(NetworkResponse::ExitGrant(grant())))
                    }
                    Request::Network(NetworkRequest::Status | NetworkRequest::Set(_)) => {
                        let mut status = NetworkStatus::default();
                        status.settings.https_exit = true;
                        status.exit.listening = vec![agentz_protocol::https_exit::ExitAddress {
                            address: "100.88.0.4:7401".into(),
                            route: agentz_protocol::network::DeviceRoute::Tailscale,
                        }];
                        Some(Response::Network(NetworkResponse::Status(status)))
                    }
                    Request::SetNetworkExit { .. } => Some(Response::Ok),
                    _ => None,
                }
            });
        });
    }
    local.update(cx, |client, cx| {
        client.set_accounts_for_test([(AgentId::new("mock"), accounts)].into(), cx)
    });
    crate::machines::init_for_test(vec![local.clone(), devbox.clone()], cx);
    (local, devbox)
}

fn grant() -> ExitGrant {
    ExitGrant {
        machine_id: "devbox".into(),
        machine_name: "devbox1".into(),
        addresses: vec!["100.88.0.4:7401".into()],
        username: "agentz-1".into(),
        password: "secret".into(),
    }
}

fn mock_accounts(exit: Option<NetworkExit>, exit_error: Option<&str>) -> AgentAccounts {
    let mut work = account(1, Some("Work"), None);
    work.choices.network_exit = exit;
    work.exit_error = exit_error.map(str::to_string);
    AgentAccounts {
        accounts: vec![work],
        default_account: Some(AccountId(1)),
        last_id: 1,
        ..AgentAccounts::default()
    }
}

fn click(selector: &'static str, cx: &mut gpui::VisualTestContext) {
    let bounds = cx
        .debug_bounds(selector)
        .unwrap_or_else(|| panic!("{selector} is shown"));
    cx.simulate_click(bounds.center(), gpui::Modifiers::none());
    cx.run_until_parked();
}

fn open_account(
    cx: &mut TestAppContext,
) -> (
    Entity<SettingsPage>,
    Rc<RefCell<Vec<ConfirmRequest>>>,
    &mut gpui::VisualTestContext,
) {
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
    cx.simulate_resize(gpui::size(px(1100.), px(1400.)));
    page.update_in(cx, |page, window, cx| page.show_agents(window, cx));
    cx.run_until_parked();
    click("agent-row-mock", cx);
    if cx.debug_bounds("account-card-1").is_none() {
        click("account-line-1", cx);
    }
    (page, confirms, cx)
}

fn set_exit_sent(requests: &Rc<RefCell<Vec<Request>>>) -> Option<Option<ExitGrant>> {
    requests
        .borrow()
        .iter()
        .rev()
        .find_map(|request| match request {
            Request::SetNetworkExit { exit, .. } => Some(exit.clone()),
            _ => None,
        })
}

#[gpui::test]
fn picking_a_machine_whose_exit_is_on_routes_the_account_through_it(cx: &mut TestAppContext) {
    let requests: Rc<RefCell<Vec<Request>>> = Rc::default();
    let (_, devbox) = cx.update(|cx| machines(&requests, mock_accounts(None, None), cx));
    devbox.update(cx, |client, cx| client.set_https_exit_for_test(true, cx));
    let (_, confirms, cx) = open_account(cx);

    // Direct until a machine is picked, and no tag says otherwise.
    assert!(cx.debug_bounds("network-exit-1").is_some());
    assert!(cx.debug_bounds("account-tag-exit-1").is_none());
    assert!(cx.debug_bounds("network-exit-error-1").is_none());
    click("network-exit-1", cx);
    assert!(cx.debug_bounds("network-exit-1-direct").is_some());
    click("network-exit-1-remote-1", cx);

    // devbox1's server grants This Mac a credential, which This Mac's server gets.
    assert!(confirms.borrow().is_empty());
    assert!(
        requests
            .borrow()
            .contains(&Request::Network(NetworkRequest::GrantExit {
                machine_id: "this-mac".into(),
                name: "This Mac".into(),
            }))
    );
    assert_eq!(set_exit_sent(&requests), Some(Some(grant())));
}

#[gpui::test]
fn a_machine_whose_exit_is_off_asks_to_turn_it_on_first(cx: &mut TestAppContext) {
    let requests: Rc<RefCell<Vec<Request>>> = Rc::default();
    cx.update(|cx| machines(&requests, mock_accounts(None, None), cx));
    let (_, confirms, cx) = open_account(cx);

    click("network-exit-1", cx);
    click("network-exit-1-remote-1", cx);
    assert_eq!(set_exit_sent(&requests), None);
    let confirm = confirms
        .borrow_mut()
        .pop()
        .expect("an exit that's off asks first");
    assert_eq!(
        confirm.title.as_ref(),
        "Turn on Agent HTTPS exit on devbox1?"
    );
    cx.update(|window, cx| (confirm.on_confirm)(window, cx));
    cx.run_until_parked();

    // Turn On switches devbox1's exit on, then routes the account through it.
    let turned_on = requests.borrow().iter().any(|request| {
        matches!(
            request,
            Request::Network(NetworkRequest::Set(settings)) if settings.https_exit
        )
    });
    assert!(turned_on);
    assert_eq!(set_exit_sent(&requests), Some(Some(grant())));
}

#[gpui::test]
fn an_account_through_an_exit_says_so_and_goes_back_direct(cx: &mut TestAppContext) {
    let requests: Rc<RefCell<Vec<Request>>> = Rc::default();
    let exit = NetworkExit {
        machine_id: "devbox".into(),
        machine_name: "devbox1".into(),
    };
    let unreachable = agentz_protocol::https_exit::unreachable_message("devbox1");
    cx.update(|cx| machines(&requests, mock_accounts(Some(exit), Some(&unreachable)), cx));
    let (_, _, cx) = open_account(cx);

    assert!(cx.debug_bounds("account-tag-exit-1").is_some());
    assert!(cx.debug_bounds("network-exit-error-1").is_some());
    click("network-exit-1", cx);
    click("network-exit-1-direct", cx);
    assert_eq!(set_exit_sent(&requests), Some(None));
    assert!(
        !requests
            .borrow()
            .iter()
            .any(|request| matches!(request, Request::Network(NetworkRequest::GrantExit { .. })))
    );
}
