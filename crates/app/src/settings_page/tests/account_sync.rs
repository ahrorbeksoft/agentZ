//! Account sync on the cards (design/account-sync): the “Synced to” row and its picker on a
//! local account, none for an agent whose login never leaves its machine, the synced
//! account's tag, row and Remove from <machine>…, the list's tags, Sharing's machines using
//! this one, and the app pushing a changed login to the machine it's synced to.

use agentz_protocol::account_sync::{
    AccountSyncRequest, AccountSyncResponse, LoginCopy, LoginSyncSupport, SyncTarget, SyncedFrom,
    SyncedIdentity, SyncedLogin,
};

use super::*;

pub(super) const SOURCE_ID: &str = "source-machine";
pub(super) const PROTON_ID: &str = "proton-machine";

pub(super) type Sent = Rc<RefCell<Vec<Request>>>;

pub(super) fn support(login_sync: LoginSyncSupport) -> AccountSupport {
    AccountSupport {
        folder: "/tmp/agentz-test/accounts/mock".into(),
        reads_usage: true,
        login_sync,
        ..AccountSupport::default()
    }
}

pub(super) fn email(address: &str) -> Option<AccountStatus> {
    Some(AccountStatus {
        email: Some(address.into()),
        plan: Some("Max".into()),
        ..AccountStatus::default()
    })
}

/// A test machine whose server records what it's asked, and answers `answer`'s.
pub(super) fn machine(
    machine: MachineId,
    label: &str,
    machine_id: &str,
    listing: AgentListing,
    accounts: AgentAccounts,
    sent: &Sent,
    answer: impl Fn(&Request) -> Option<Response> + 'static,
    cx: &mut App,
) -> Entity<ServerClient> {
    let client = ServerClient::new_for_test(machine, label.to_string().into(), cx);
    let registry = client.read(cx).registry().clone();
    registry.update(cx, |registry, cx| {
        registry.set_snapshot(
            RegistrySnapshot {
                agents: vec![listing],
                is_fetching: false,
                fetch_error: None,
            },
            cx,
        )
    });
    let sent = sent.clone();
    client.update(cx, |client, cx| {
        client.answer_for_test(move |request| {
            sent.borrow_mut().push(request.clone());
            answer(request).or(Some(Response::Ok))
        });
        client.set_machine_id(Some(machine_id.into()));
        client.set_online_for_test(cx);
        client.set_session_loaded_for_test(cx);
        client.set_accounts_for_test([(AgentId::new("mock"), accounts)].into(), cx);
    });
    client
}

pub(super) fn mock_listing(login_sync: LoginSyncSupport) -> AgentListing {
    let mut listing = listing(
        "mock",
        "Mock",
        InstallState::Installed {
            version: "2.0.0".into(),
            update_available: false,
        },
    );
    listing.accounts = Some(support(login_sync));
    listing
}

pub(super) fn click(selector: &'static str, cx: &mut gpui::VisualTestContext) {
    let bounds = cx
        .debug_bounds(selector)
        .unwrap_or_else(|| panic!("{selector} is shown"));
    cx.simulate_click(bounds.center(), gpui::Modifiers::none());
    cx.run_until_parked();
}

pub(super) fn synced_from(error: Option<&str>) -> SyncedFrom {
    SyncedFrom {
        machine_id: SOURCE_ID.into(),
        machine_name: "studio".into(),
        account: AccountId(1),
        revision: 1,
        last_synced: Some(crate::clock::now() - Duration::from_secs(3 * 3600)),
        error: error.map(str::to_string),
        stopped: false,
        identity: SyncedIdentity::default(),
        route_through_source: false,
    }
}

/// On This Mac, an account synced to proton shows “Synced to proton” on its card, and its
/// line in the list has proton's tag. The picker checks a machine to sync to it, and
/// unchecking stops it there at once. An agent whose login stays put has no such row.
#[gpui::test]
fn a_local_accounts_card_picks_the_machines_it_syncs_to(cx: &mut TestAppContext) {
    let mock = AgentId::new("mock");
    let mut synced = account(1, None, email("dana@northwind.dev"));
    synced.sync_targets = vec![SyncTarget {
        machine_id: PROTON_ID.into(),
        machine_name: "proton".into(),
        route_through_source: false,
        last_synced: Some(crate::clock::now() - Duration::from_secs(120)),
    }];
    let accounts = AgentAccounts {
        accounts: vec![synced, account(2, None, email("alex@hey.com"))],
        last_id: 2,
        ..AgentAccounts::default()
    };
    let on_mac: Sent = Rc::default();
    let on_proton: Sent = Rc::default();
    let (mac, _proton) = cx.update(|cx| {
        crate::init_for_test(cx);
        super::init(cx);
        let mac = machine(
            MachineId::Local,
            "This Mac",
            SOURCE_ID,
            mock_listing(LoginSyncSupport::Always),
            accounts.clone(),
            &on_mac,
            |_| None,
            cx,
        );
        let proton = machine(
            MachineId::Remote(1),
            "proton",
            PROTON_ID,
            mock_listing(LoginSyncSupport::Always),
            AgentAccounts::default(),
            &on_proton,
            |_| None,
            cx,
        );
        crate::machines::init_for_test(vec![mac.clone(), proton.clone()], cx);
        (mac, proton)
    });
    let (page, cx) = open_page_with_dialogs(cx);
    page.update_in(cx, |page, window, cx| {
        page.show_agent_accounts(MachineId::Local, &mock, window, cx)
    });
    cx.run_until_parked();

    // Two accounts are lines: the synced one carries proton's tag.
    assert!(cx.debug_bounds("account-tag-target-1-proton").is_some());
    assert!(cx.debug_bounds("account-tag-target-2-proton").is_none());
    click("account-line-1", cx);
    assert!(cx.debug_bounds("synced-to-1").is_some());

    click("synced-to-1", cx);
    assert!(cx.debug_bounds("sync-targets-picker").is_some());
    assert!(
        cx.debug_bounds("sync-route-0").is_some(),
        "proton is checked"
    );
    click("sync-target-0", cx);
    let stopped = Request::AccountSync(AccountSyncRequest::RemoveTarget {
        agent_id: mock.clone(),
        account: AccountId(1),
        machine_id: PROTON_ID.into(),
    });
    assert!(on_mac.borrow().contains(&stopped));
    assert!(
        on_proton
            .borrow()
            .contains(&Request::AccountSync(AccountSyncRequest::SourceStopped {
                machine_id: SOURCE_ID.into(),
                agent_id: Some(mock.clone()),
                account: Some(AccountId(1)),
            })),
        "proton deletes its copy at once"
    );

    // Its server dropped proton: checking it again syncs it there.
    let mut unsynced = accounts;
    unsynced.accounts[0].sync_targets.clear();
    mac.update(cx, |client, cx| {
        client.set_accounts_for_test([(mock.clone(), unsynced)].into(), cx)
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("sync-route-0").is_none());
    click("sync-target-0", cx);
    assert!(
        on_mac
            .borrow()
            .contains(&Request::AccountSync(AccountSyncRequest::AddTarget {
                agent_id: mock.clone(),
                account: AccountId(1),
                machine_id: PROTON_ID.into(),
                machine_name: "proton".into(),
                route_through_source: false,
            }))
    );
    assert!(cx.debug_bounds("account-dialog-error").is_none());

    // Refused, the box stays as it was, and the account says why.
    mac.update(cx, |client, _| client.fail_requests_for_test());
    click("sync-target-0", cx);
    assert!(cx.debug_bounds("account-dialog-error").is_some());
}

#[gpui::test]
fn logins_that_never_leave_their_machine_have_no_synced_to_row(cx: &mut TestAppContext) {
    let mock = AgentId::new("mock");
    let accounts = AgentAccounts {
        accounts: vec![account(1, None, email("dana@northwind.dev"))],
        last_id: 1,
        ..AgentAccounts::default()
    };
    let sent: Sent = Rc::default();
    cx.update(|cx| {
        crate::init_for_test(cx);
        super::init(cx);
        let mac = machine(
            MachineId::Local,
            "This Mac",
            SOURCE_ID,
            mock_listing(LoginSyncSupport::Never),
            accounts,
            &sent,
            |_| None,
            cx,
        );
        crate::machines::init_for_test(vec![mac], cx);
    });
    let (page, cx) = open_page_with_dialogs(cx);
    page.update_in(cx, |page, window, cx| {
        page.show_agent_accounts(MachineId::Local, &mock, window, cx)
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("account-card-1").is_some());
    assert!(cx.debug_bounds("synced-to-1").is_none());
}

/// On proton, the synced account says where it's from, why it couldn't sync, and Sync Now
/// asks its source, which the app doesn't have here, through proton's server.
#[gpui::test]
fn a_synced_accounts_card_says_where_its_login_is_from(cx: &mut TestAppContext) {
    let mock = AgentId::new("mock");
    let mut synced = account(4, None, email("dana@northwind.dev"));
    synced.synced_from = Some(synced_from(Some("studio isn't reachable")));
    let accounts = AgentAccounts {
        accounts: vec![synced],
        last_id: 4,
        ..AgentAccounts::default()
    };
    let sent: Sent = Rc::default();
    cx.update(|cx| {
        crate::init_for_test(cx);
        super::init(cx);
        let proton = machine(
            MachineId::Local,
            "proton",
            PROTON_ID,
            mock_listing(LoginSyncSupport::Always),
            accounts,
            &sent,
            |_| None,
            cx,
        );
        crate::machines::init_for_test(vec![proton], cx);
    });
    let (page, cx) = open_page_with_dialogs(cx);
    page.update_in(cx, |page, window, cx| {
        page.show_agent_accounts(MachineId::Local, &mock, window, cx)
    });
    cx.run_until_parked();

    assert!(cx.debug_bounds("account-tag-synced-4").is_some());
    assert!(cx.debug_bounds("synced-from-4").is_none(), "no picker here");
    assert!(cx.debug_bounds("synced-to-4").is_none());
    assert!(cx.debug_bounds("synced-state-4").is_some());
    click("sync-now-4", cx);
    assert!(
        sent.borrow()
            .contains(&Request::AccountSync(AccountSyncRequest::Pull {
                agent_id: mock.clone(),
                account: AccountId(4),
            }))
    );
}

/// The app sends a changed login on: the source exports it for proton, and proton stores
/// it. Settings › Sharing on the source lists proton with the account, and Revoke stops it.
#[gpui::test]
fn the_app_pushes_changed_logins_and_sharing_revokes_them(cx: &mut TestAppContext) {
    let mock = AgentId::new("mock");
    let mut synced = account(1, None, email("dana@northwind.dev"));
    synced.credential_revision = 2;
    synced.credential_sha256 = Some("abc".into());
    synced.sync_targets = vec![SyncTarget {
        machine_id: PROTON_ID.into(),
        machine_name: "proton".into(),
        route_through_source: false,
        last_synced: None,
    }];
    let accounts = AgentAccounts {
        accounts: vec![synced],
        last_id: 1,
        ..AgentAccounts::default()
    };
    let login = SyncedLogin {
        agent_id: mock.clone(),
        machine_id: SOURCE_ID.into(),
        machine_name: "studio".into(),
        account: AccountId(1),
        revision: 2,
        login: LoginCopy::Token("mock-oat01-token".into()),
        identity: SyncedIdentity::default(),
        status: None,
        route_through_source: false,
        pull: None,
    };
    let on_mac: Sent = Rc::default();
    let on_proton: Sent = Rc::default();
    let mac = cx.update(|cx| {
        crate::init_for_test(cx);
        super::init(cx);
        let exported = login.clone();
        let mac = machine(
            MachineId::Local,
            "This Mac",
            SOURCE_ID,
            mock_listing(LoginSyncSupport::Always),
            accounts,
            &on_mac,
            move |request| match request {
                Request::AccountSync(AccountSyncRequest::Export { .. }) => Some(
                    Response::AccountSync(AccountSyncResponse::Login(Box::new(exported.clone()))),
                ),
                _ => None,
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
            |_| None,
            cx,
        );
        crate::machines::init_for_test(vec![mac.clone(), proton], cx);
        mac
    });
    cx.run_until_parked();
    assert!(
        on_mac
            .borrow()
            .contains(&Request::AccountSync(AccountSyncRequest::Export {
                agent_id: mock,
                account: AccountId(1),
                machine_id: PROTON_ID.into(),
            }))
    );
    assert!(
        on_proton
            .borrow()
            .contains(&Request::AccountSync(AccountSyncRequest::Store(Box::new(
                login
            ))))
    );

    let (page, cx) = cx.add_window_view(|_, cx| SettingsPage::new(cx));
    cx.simulate_resize(gpui::size(px(1100.), px(1600.)));
    page.update_in(cx, |page, window, cx| {
        page.select(Section::Sharing, window, cx)
    });
    mac.update(cx, |client, cx| {
        client.set_network_for_test(Default::default(), cx)
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("sharing-machine-0").is_some());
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
