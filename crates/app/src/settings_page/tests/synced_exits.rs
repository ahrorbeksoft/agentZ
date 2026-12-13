//! Where account sync meets the Network exit (design/account-sync, topics 1 B, 3 C, 5 A and
//! 6 B): the “Synced to” picker's route switch sets the synced account's exit on its machine
//! (asking first while the source's exit is off), the push that adds the account sets it too,
//! the synced card's one Network exit row tells the source, Sharing lists each machine once,
//! and removing a synced account closes the exit it alone used.

use agentz_protocol::account_sync::{
    AccountSyncRequest, AccountSyncResponse, LoginCopy, LoginSyncSupport, SyncTarget,
    SyncedIdentity, SyncedLogin,
};
use agentz_protocol::https_exit::{
    ExitAccount, ExitAddress, ExitGrant, ExitMachine, ExitStatus, NetworkExit,
};
use agentz_protocol::network::{DeviceRoute, NetworkRequest, NetworkResponse, NetworkStatus};

use super::account_sync::{
    PROTON_ID, SOURCE_ID, Sent, click, email, machine, mock_listing, synced_from,
};
use super::*;

fn mock() -> AgentId {
    AgentId::new("mock")
}

/// The source's exit credential for proton.
fn grant() -> ExitGrant {
    ExitGrant {
        machine_id: SOURCE_ID.into(),
        machine_name: "studio".into(),
        addresses: vec!["100.88.0.4:7401".into()],
        username: "agentz-1".into(),
        password: "secret".into(),
    }
}

fn exit_on() -> NetworkStatus {
    let mut status = NetworkStatus::default();
    status.settings.this_network = true;
    status.settings.https_exit = true;
    status.exit.listening = vec![ExitAddress {
        address: "100.88.0.4:7401".into(),
        route: DeviceRoute::Tailscale,
    }];
    status
}

/// The source's server: it grants exit credentials and turns its exit on.
fn source_answers(request: &Request) -> Option<Response> {
    match request {
        Request::Network(NetworkRequest::GrantExit { .. }) => {
            Some(Response::Network(NetworkResponse::ExitGrant(grant())))
        }
        Request::Network(NetworkRequest::Status | NetworkRequest::Set(_)) => {
            Some(Response::Network(NetworkResponse::Status(exit_on())))
        }
        _ => None,
    }
}

fn through_source() -> Option<NetworkExit> {
    Some(NetworkExit {
        machine_id: SOURCE_ID.into(),
        machine_name: "studio".into(),
    })
}

/// The source's account 1, synced to proton.
fn source_accounts(route: bool) -> AgentAccounts {
    let mut synced = account(1, None, email("dana@northwind.dev"));
    synced.credential_revision = 1;
    synced.credential_sha256 = Some("abc".into());
    synced.sync_targets = vec![SyncTarget {
        machine_id: PROTON_ID.into(),
        machine_name: "proton".into(),
        route_through_source: route,
        last_synced: Some(crate::clock::now() - Duration::from_secs(60)),
    }];
    AgentAccounts {
        accounts: vec![synced],
        last_id: 1,
        ..AgentAccounts::default()
    }
}

/// Proton's account 4, synced from the source's account 1, through the source's exit or not,
/// beside `others`.
fn proton_accounts(exit: Option<NetworkExit>, others: Vec<Account>) -> AgentAccounts {
    let mut synced = account(4, None, email("dana@northwind.dev"));
    synced.synced_from = Some(synced_from(None));
    synced.choices.network_exit = exit;
    let mut accounts = vec![synced];
    accounts.extend(others);
    AgentAccounts {
        last_id: 9,
        accounts,
        ..AgentAccounts::default()
    }
}

fn set_exits(sent: &Sent) -> Vec<(AccountId, Option<ExitGrant>)> {
    sent.borrow()
        .iter()
        .filter_map(|request| match request {
            Request::SetNetworkExit { account, exit, .. } => Some((*account, exit.clone())),
            _ => None,
        })
        .collect()
}

fn set_route(on: bool) -> Request {
    Request::AccountSync(AccountSyncRequest::SetRoute {
        agent_id: mock(),
        account: AccountId(1),
        machine_id: PROTON_ID.into(),
        on,
    })
}

/// The settings page on `machine`'s Mock accounts, with the dialogs it asks for collected.
fn open_accounts(
    machine: MachineId,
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
    page.update_in(cx, |page, window, cx| {
        page.show_agent_accounts(machine, &mock(), window, cx)
    });
    cx.run_until_parked();
    (page, confirms, cx)
}

/// This Mac (the source) and proton, each with its Mock accounts.
fn two_machines(
    on_mac: &Sent,
    on_proton: &Sent,
    mac_accounts: AgentAccounts,
    proton: AgentAccounts,
    exit_on_mac: bool,
    cx: &mut App,
) -> (Entity<ServerClient>, Entity<ServerClient>) {
    crate::init_for_test(cx);
    super::init(cx);
    let mac = machine(
        MachineId::Local,
        "This Mac",
        SOURCE_ID,
        mock_listing(LoginSyncSupport::Always),
        mac_accounts,
        on_mac,
        source_answers,
        cx,
    );
    mac.update(cx, |client, cx| {
        client.set_https_exit_for_test(exit_on_mac, cx)
    });
    let proton = machine(
        MachineId::Remote(1),
        "proton",
        PROTON_ID,
        mock_listing(LoginSyncSupport::Always),
        proton,
        on_proton,
        |_| None,
        cx,
    );
    crate::machines::init_for_test(vec![mac.clone(), proton.clone()], cx);
    (mac, proton)
}

/// The route switch under proton sets the synced account's exit there to This Mac, through
/// the credential This Mac's server grants proton, and back to Direct when it's turned off.
/// It shows the exit proton has.
#[gpui::test]
fn the_route_switch_sets_the_synced_accounts_exit_on_its_machine(cx: &mut TestAppContext) {
    let (on_mac, on_proton): (Sent, Sent) = Default::default();
    let (_, proton) = cx.update(|cx| {
        two_machines(
            &on_mac,
            &on_proton,
            source_accounts(false),
            proton_accounts(None, Vec::new()),
            true,
            cx,
        )
    });
    let (_, confirms, cx) = open_accounts(MachineId::Local, cx);
    click("synced-to-1", cx);
    click("sync-route-0", cx);

    assert!(confirms.borrow().is_empty(), "This Mac's exit is on");
    assert!(on_mac.borrow().contains(&set_route(true)));
    assert!(
        on_mac
            .borrow()
            .contains(&Request::Network(NetworkRequest::GrantExit {
                machine_id: PROTON_ID.into(),
                name: "proton".into(),
            }))
    );
    assert_eq!(set_exits(&on_proton), vec![(AccountId(4), Some(grant()))]);

    // Proton's server has it now: the switch shows it, and turning it off goes Direct.
    proton.update(cx, |client, cx| {
        client.set_accounts_for_test(
            [(mock(), proton_accounts(through_source(), Vec::new()))].into(),
            cx,
        )
    });
    cx.run_until_parked();
    if cx.debug_bounds("sync-route-0").is_none() {
        click("synced-to-1", cx);
    }
    click("sync-route-0", cx);
    assert!(on_mac.borrow().contains(&set_route(false)));
    assert_eq!(set_exits(&on_proton).last(), Some(&(AccountId(4), None)));
}

/// With This Mac's exit off, the switch asks first: Turn On turns it on, then routes.
#[gpui::test]
fn turning_the_route_on_asks_first_while_the_exit_is_off(cx: &mut TestAppContext) {
    let (on_mac, on_proton): (Sent, Sent) = Default::default();
    cx.update(|cx| {
        two_machines(
            &on_mac,
            &on_proton,
            source_accounts(false),
            proton_accounts(None, Vec::new()),
            false,
            cx,
        )
    });
    let (_, confirms, cx) = open_accounts(MachineId::Local, cx);
    click("synced-to-1", cx);
    click("sync-route-0", cx);

    assert!(!on_mac.borrow().contains(&set_route(true)));
    assert!(set_exits(&on_proton).is_empty());
    let confirm = confirms.borrow_mut().pop().expect("it asks first");
    assert_eq!(
        confirm.title.as_ref(),
        "Turn on Agent HTTPS exit on This Mac?"
    );
    cx.update(|window, cx| (confirm.on_confirm)(window, cx));
    cx.run_until_parked();

    let turned_on = on_mac.borrow().iter().any(|request| {
        matches!(
            request,
            Request::Network(NetworkRequest::Set(settings)) if settings.https_exit
        )
    });
    assert!(turned_on);
    assert!(on_mac.borrow().contains(&set_route(true)));
    assert_eq!(set_exits(&on_proton), vec![(AccountId(4), Some(grant()))]);
}

/// Checking a machine starts routed only while This Mac's exit is on, so it never asks.
fn check_proton(exit_on: bool, cx: &mut TestAppContext) {
    let (on_mac, on_proton): (Sent, Sent) = Default::default();
    let mut unsynced = source_accounts(false);
    unsynced.accounts[0].sync_targets.clear();
    cx.update(|cx| {
        two_machines(
            &on_mac,
            &on_proton,
            unsynced,
            AgentAccounts::default(),
            exit_on,
            cx,
        )
    });
    let (_, confirms, cx) = open_accounts(MachineId::Local, cx);
    click("synced-to-1", cx);
    click("sync-target-0", cx);
    assert!(confirms.borrow().is_empty());
    assert!(
        on_mac
            .borrow()
            .contains(&Request::AccountSync(AccountSyncRequest::AddTarget {
                agent_id: mock(),
                account: AccountId(1),
                machine_id: PROTON_ID.into(),
                machine_name: "proton".into(),
                route_through_source: exit_on,
            }))
    );
}

#[gpui::test]
fn a_new_target_is_routed_while_the_exit_is_on(cx: &mut TestAppContext) {
    check_proton(true, cx);
}

#[gpui::test]
fn a_new_target_is_direct_while_the_exit_is_off(cx: &mut TestAppContext) {
    check_proton(false, cx);
}

/// The push that adds the synced account to proton sets its exit there when the route is on:
/// it may have been turned on before proton had the account.
#[gpui::test]
fn the_push_that_adds_a_routed_account_sets_its_exit(cx: &mut TestAppContext) {
    let login = SyncedLogin {
        agent_id: mock(),
        machine_id: SOURCE_ID.into(),
        machine_name: "studio".into(),
        account: AccountId(1),
        revision: 1,
        login: LoginCopy::Token("mock-oat01-token".into()),
        identity: SyncedIdentity::default(),
        status: None,
        route_through_source: true,
        pull: None,
    };
    let (on_mac, on_proton): (Sent, Sent) = Default::default();
    cx.update(|cx| {
        crate::init_for_test(cx);
        super::init(cx);
        let exported = login.clone();
        let mac = machine(
            MachineId::Local,
            "This Mac",
            SOURCE_ID,
            mock_listing(LoginSyncSupport::Always),
            source_accounts(true),
            &on_mac,
            move |request| match request {
                Request::AccountSync(AccountSyncRequest::Export { .. }) => Some(
                    Response::AccountSync(AccountSyncResponse::Login(Box::new(exported.clone()))),
                ),
                request => source_answers(request),
            },
            cx,
        );
        let proton = machine(
            MachineId::Remote(1),
            "proton",
            PROTON_ID,
            mock_listing(LoginSyncSupport::Always),
            AgentAccounts::default(),
            &on_proton,
            |request| match request {
                Request::AccountSync(AccountSyncRequest::Store(_)) => Some(Response::AccountSync(
                    AccountSyncResponse::Stored(AccountId(4)),
                )),
                _ => None,
            },
            cx,
        );
        crate::machines::init_for_test(vec![mac, proton], cx);
    });
    cx.run_until_parked();
    assert!(
        on_proton
            .borrow()
            .contains(&Request::AccountSync(AccountSyncRequest::Store(Box::new(
                login
            ))))
    );
    assert_eq!(set_exits(&on_proton), vec![(AccountId(4), Some(grant()))]);
}

/// On proton, the synced account's card has the one Network exit row, and the “via” tag once
/// beside “Synced from”. Picking Direct there turns the source's route switch off too.
#[gpui::test]
fn a_synced_accounts_exit_row_is_its_route_switch(cx: &mut TestAppContext) {
    let (on_proton, on_source): (Sent, Sent) = Default::default();
    cx.update(|cx| {
        crate::init_for_test(cx);
        super::init(cx);
        let proton = machine(
            MachineId::Local,
            "proton",
            PROTON_ID,
            mock_listing(LoginSyncSupport::Always),
            proton_accounts(through_source(), Vec::new()),
            &on_proton,
            |_| None,
            cx,
        );
        let source = machine(
            MachineId::Remote(1),
            "studio",
            SOURCE_ID,
            mock_listing(LoginSyncSupport::Always),
            source_accounts(true),
            &on_source,
            source_answers,
            cx,
        );
        crate::machines::init_for_test(vec![proton, source], cx);
    });
    let (_, _, cx) = open_accounts(MachineId::Local, cx);

    assert!(cx.debug_bounds("account-tag-synced-4").is_some());
    assert!(cx.debug_bounds("account-tag-exit-4").is_some());
    assert!(cx.debug_bounds("network-exit-4").is_some());
    assert!(cx.debug_bounds("synced-to-4").is_none(), "no picker here");
    click("network-exit-4", cx);
    click("network-exit-4-direct", cx);
    assert_eq!(set_exits(&on_proton), vec![(AccountId(4), None)]);
    assert!(on_source.borrow().contains(&set_route(false)));
}

/// Remove from proton… tells the source to stop, and closes its exit to proton when the
/// removed account was the only one there going through it.
fn remove_from_proton(others: Vec<Account>, closes: bool, cx: &mut TestAppContext) {
    let (on_proton, on_source): (Sent, Sent) = Default::default();
    cx.update(|cx| {
        crate::init_for_test(cx);
        super::init(cx);
        let proton = machine(
            MachineId::Local,
            "proton",
            PROTON_ID,
            mock_listing(LoginSyncSupport::Always),
            proton_accounts(through_source(), others),
            &on_proton,
            |_| None,
            cx,
        );
        let source = machine(
            MachineId::Remote(1),
            "studio",
            SOURCE_ID,
            mock_listing(LoginSyncSupport::Always),
            source_accounts(true),
            &on_source,
            source_answers,
            cx,
        );
        crate::machines::init_for_test(vec![proton, source], cx);
    });
    let (page, confirms, cx) = open_accounts(MachineId::Local, cx);
    page.update_in(cx, |page, _, cx| {
        page.confirm_remove_synced(AccountId(4), "dana@northwind.dev".into(), cx)
    });
    let confirm = confirms.borrow_mut().pop().expect("it asks");
    cx.update(|window, cx| (confirm.on_confirm)(window, cx));
    cx.run_until_parked();

    assert!(
        on_source
            .borrow()
            .contains(&Request::AccountSync(AccountSyncRequest::RemoveTarget {
                agent_id: mock(),
                account: AccountId(1),
                machine_id: PROTON_ID.into(),
            }))
    );
    assert_eq!(
        on_source
            .borrow()
            .contains(&Request::Network(NetworkRequest::RevokeExit(
                PROTON_ID.into()
            ))),
        closes
    );
    assert!(on_proton.borrow().contains(&Request::RemoveAccount {
        agent_id: mock(),
        account: AccountId(4),
    }));
}

#[gpui::test]
fn removing_a_synced_account_closes_the_exit_it_alone_used(cx: &mut TestAppContext) {
    remove_from_proton(Vec::new(), true, cx);
}

#[gpui::test]
fn removing_a_synced_account_keeps_an_exit_others_use(cx: &mut TestAppContext) {
    let mut also_through = account(5, Some("Work"), None);
    also_through.choices.network_exit = through_source();
    remove_from_proton(vec![also_through], false, cx);
}

/// Sharing's one list: proton, synced to and going through the exit, is one line, devbox
/// (through the exit only) another, and Revoke stops syncing to proton, deletes its logins
/// there and closes the exit to it.
#[gpui::test]
fn sharing_lists_each_machine_using_this_one_once(cx: &mut TestAppContext) {
    let (on_mac, on_proton): (Sent, Sent) = Default::default();
    let (mac, _) = cx.update(|cx| {
        two_machines(
            &on_mac,
            &on_proton,
            source_accounts(true),
            AgentAccounts::default(),
            true,
            cx,
        )
    });
    let (page, cx) = cx.add_window_view(|_, cx| SettingsPage::new(cx));
    cx.simulate_resize(gpui::size(px(1100.), px(1800.)));
    page.update_in(cx, |page, window, cx| {
        page.select(Section::Sharing, window, cx)
    });
    let mut status = exit_on();
    let now_ms = |ago: u64| {
        (crate::clock::now() - Duration::from_secs(ago))
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |since| since.as_millis() as u64)
    };
    status.exit = ExitStatus {
        machines: vec![
            ExitMachine {
                machine_id: PROTON_ID.into(),
                name: "proton".into(),
                granted_at: 1,
                last_used: Some(now_ms(30)),
                accounts: vec![ExitAccount {
                    label: "Mock · dana@northwind.dev".into(),
                    last_used: now_ms(30),
                }],
            },
            ExitMachine {
                machine_id: "devbox".into(),
                name: "devbox1".into(),
                granted_at: 1,
                last_used: None,
                accounts: Vec::new(),
            },
        ],
        ..status.exit
    };
    mac.update(cx, |client, cx| client.set_network_for_test(status, cx));
    cx.run_until_parked();

    assert!(cx.debug_bounds("sharing-machine-0").is_some());
    assert!(cx.debug_bounds("sharing-machine-1").is_some());
    assert!(cx.debug_bounds("sharing-machine-2").is_none());
    // Proton used it last, so it's first.
    click("sharing-machine-revoke-0", cx);
    assert!(
        on_mac
            .borrow()
            .contains(&Request::AccountSync(AccountSyncRequest::RevokeMachine {
                machine_id: PROTON_ID.into(),
            }))
    );
    assert!(on_proton.borrow().contains(&Request::AccountSync(
        AccountSyncRequest::SourceStopped {
            machine_id: SOURCE_ID.into(),
            agent_id: None,
            account: None,
        }
    )));
}
