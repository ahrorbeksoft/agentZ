//! Settings › Sharing's tests: watching the machine shown, the switches, Show Code's code
//! and QR code, Revoke, the machine picker, and the Agent HTTPS exit.

use std::cell::RefCell;
use std::rc::Rc;

use agentz_protocol::https_exit::{ExitAccount, ExitAddress, ExitMachine, ExitStatus};
use agentz_protocol::network::{Device, DeviceId, DeviceRoute, PairingOffer};
use agentz_protocol::{Request, Response};
use gpui::{TestAppContext, VisualTestContext};

use super::super::Section;
use super::*;

fn device() -> Device {
    Device {
        id: DeviceId("d1".into()),
        name: "Safari on iPhone".into(),
        kind: DeviceKind::Browser,
        route: Some(DeviceRoute::Tailscale),
        paired_at: 1,
        last_seen: 1,
        connected: true,
    }
}

fn status(this_network: bool, port: Option<u16>) -> NetworkStatus {
    NetworkStatus {
        settings: NetworkSettings {
            this_network,
            ..NetworkSettings::default()
        },
        port,
        addresses: vec!["192.168.1.40".into()],
        error: None,
        fingerprint: "ab".repeat(32),
        devices: vec![device()],
        tailscale: Default::default(),
        exit: Default::default(),
        relay: Default::default(),
    }
}

fn offer() -> PairingOffer {
    offer_at("192.168.1.40:7400")
}

fn offer_at(address: &str) -> PairingOffer {
    PairingOffer {
        id: 3,
        code: "482913".into(),
        secret: "secret".into(),
        address: address.into(),
        link: format!("https://agent.1lc.uz/pair#{address}/secret"),
        only_here: None,
        expires_at: 0,
    }
}

type Requests = Rc<RefCell<Vec<NetworkRequest>>>;

/// A machine whose server answers Sharing's requests, noting them; Wait For Pairing waits.
fn sharing_client(
    machine: MachineId,
    label: &str,
    requests: &Requests,
    paired: Option<Device>,
    cx: &mut App,
) -> Entity<ServerClient> {
    let client = ServerClient::new_for_test(machine, label.to_string().into(), cx);
    let requests = requests.clone();
    client.update(cx, |client, cx| {
        client.set_online_for_test(cx);
        client.hold_unanswered_for_test();
        client.answer_for_test(move |request| {
            let Request::Network(request) = request else {
                return None;
            };
            requests.borrow_mut().push(request.clone());
            match request {
                NetworkRequest::CreatePairing { browsers, .. } => {
                    let offer = if *browsers {
                        offer_at("devbox1.tail4c2e.ts.net")
                    } else {
                        offer()
                    };
                    Some(Response::Network(NetworkResponse::Pairing(offer)))
                }
                NetworkRequest::WaitForPairing(_) => paired
                    .clone()
                    .map(|device| Response::Network(NetworkResponse::Paired(device))),
                NetworkRequest::Set(_) => Some(Response::Network(NetworkResponse::Status(
                    NetworkStatus::default(),
                ))),
                _ => Some(Response::Ok),
            }
        });
    });
    client
}

fn click(selector: &'static str, cx: &mut VisualTestContext) {
    let bounds = cx
        .debug_bounds(selector)
        .unwrap_or_else(|| panic!("{selector} is shown"));
    cx.simulate_click(bounds.center(), gpui::Modifiers::none());
    cx.run_until_parked();
}

#[gpui::test]
fn sharing_pairs_a_device_and_revokes(cx: &mut TestAppContext) {
    use agentz_protocol::network::{TailscaleState, TailscaleStatus};

    let requests: Requests = Rc::default();
    let client = cx.update(|cx| {
        crate::init_for_test(cx);
        let client = sharing_client(MachineId::Local, "This Mac", &requests, None, cx);
        crate::machines::init_for_test(vec![client.clone()], cx);
        client
    });
    let (page, cx) = cx.add_window_view(|_, cx| SettingsPage::new(cx));
    cx.simulate_resize(gpui::size(px(1100.), px(1600.)));
    page.update_in(cx, |page, window, cx| {
        page.select(Section::Sharing, window, cx)
    });
    cx.run_until_parked();
    // The page has the server send its status while it shows it.
    assert_eq!(requests.borrow().as_slice(), [NetworkRequest::Watch(true)]);
    assert!(cx.debug_bounds("sharing-unavailable").is_some());

    client.update(cx, |client, cx| {
        client.set_network_for_test(status(false, None), cx)
    });
    cx.run_until_parked();
    let top = |selector: &'static str, cx: &mut VisualTestContext| {
        cx.debug_bounds(selector)
            .unwrap_or_else(|| panic!("{selector} is shown"))
            .top()
    };
    assert!(top("sharing-pair", cx) < top("sharing-device-0", cx));

    // Nothing listens yet, so Show Code is disabled until a port is bound.
    click("sharing-pair", cx);
    assert!(
        !requests
            .borrow()
            .iter()
            .any(|request| matches!(request, NetworkRequest::CreatePairing { .. }))
    );

    // Without Tailscale Serve, Show Code shows the local code and address, on Cloud Relay
    // too, which takes no codes.
    let mut with_relay = status(true, Some(7400));
    with_relay.relay.hostname = Some("t-0123456789ab.1lc.uz".into());
    client.update(cx, |client, cx| client.set_network_for_test(with_relay, cx));
    cx.run_until_parked();

    click("sharing-pair", cx);
    assert!(requests.borrow().contains(&NetworkRequest::CreatePairing {
        browsers: false,
        tailscale: false,
    }));
    assert!(
        requests
            .borrow()
            .contains(&NetworkRequest::WaitForPairing(3))
    );
    assert!(cx.debug_bounds("sharing-offer").is_some());
    assert!(cx.debug_bounds("sharing-qr").is_none());
    assert!(cx.debug_bounds("sharing-open-link").is_none());

    // Once Tailscale Serve is active, Show Code requests a browser-reachable offer,
    // which shows the agent.1lc.uz link and QR code.
    let mut with_serve = status(true, Some(7400));
    with_serve.tailscale = TailscaleStatus {
        state: TailscaleState::Running,
        dns_name: Some("devbox1.tail4c2e.ts.net".into()),
        address: Some("100.101.7.12".into()),
        magic_dns: true,
        https: true,
        serve_url: Some("https://devbox1.tail4c2e.ts.net".into()),
        ..Default::default()
    };
    client.update(cx, |client, cx| client.set_network_for_test(with_serve, cx));
    cx.run_until_parked();
    click("sharing-pair", cx);
    assert!(requests.borrow().contains(&NetworkRequest::CreatePairing {
        browsers: true,
        tailscale: false,
    }));
    let qr = cx.debug_bounds("sharing-qr").expect("the QR code");
    assert_eq!(qr.size.width, QR_SIZE);
    assert!(cx.debug_bounds("sharing-open-link").is_some());

    click("sharing-revoke-0", cx);
    assert_eq!(
        requests.borrow().last(),
        Some(&NetworkRequest::Revoke(DeviceId("d1".into())))
    );

    // Leaving the page withdraws the code and stops the status.
    page.update_in(cx, |page, window, cx| {
        page.select(Section::General, window, cx)
    });
    cx.run_until_parked();
    let sent = requests.borrow();
    let last = &sent[sent.len() - 2..];
    assert!(last.contains(&NetworkRequest::Watch(false)), "{last:?}");
    assert!(last.contains(&NetworkRequest::CancelPairing(3)), "{last:?}");
}

#[gpui::test]
fn sharing_says_which_device_paired(cx: &mut TestAppContext) {
    let requests: Requests = Rc::default();
    let paired = Device {
        name: "Studio".into(),
        kind: DeviceKind::App,
        ..device()
    };
    let client = cx.update(|cx| {
        crate::init_for_test(cx);
        let client = sharing_client(MachineId::Local, "This Mac", &requests, Some(paired), cx);
        crate::machines::init_for_test(vec![client.clone()], cx);
        client
    });
    let (page, cx) = cx.add_window_view(|_, cx| SettingsPage::new(cx));
    cx.simulate_resize(gpui::size(px(1100.), px(1600.)));
    page.update_in(cx, |page, window, cx| {
        page.select(Section::Sharing, window, cx)
    });
    client.update(cx, |client, cx| {
        client.set_network_for_test(status(true, Some(7400)), cx)
    });
    cx.run_until_parked();
    click("sharing-pair", cx);
    assert!(cx.debug_bounds("sharing-offer").is_none());
    page.read_with(cx, |page, _| {
        assert_eq!(
            page.sharing_page.paired,
            Some((MachineId::Local, "Studio".into()))
        );
    });
}

#[gpui::test]
fn sharing_shows_the_machine_picked(cx: &mut TestAppContext) {
    let local_requests: Requests = Rc::default();
    let remote_requests: Requests = Rc::default();
    let remote = cx.update(|cx| {
        crate::init_for_test(cx);
        let local = sharing_client(MachineId::Local, "This Mac", &local_requests, None, cx);
        let remote = sharing_client(MachineId::Remote(1), "devbox1", &remote_requests, None, cx);
        crate::machines::init_for_test(vec![local, remote.clone()], cx);
        remote
    });
    let (page, cx) = cx.add_window_view(|_, cx| SettingsPage::new(cx));
    cx.simulate_resize(gpui::size(px(1100.), px(1600.)));
    page.update_in(cx, |page, window, cx| {
        page.select(Section::Sharing, window, cx)
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("sharing-machine").is_some());

    page.update(cx, |page, cx| {
        page.set_agents_machine(MachineId::Remote(1), cx)
    });
    remote.update(cx, |client, cx| {
        client.set_network_for_test(status(false, None), cx)
    });
    cx.run_until_parked();
    assert_eq!(
        local_requests.borrow().as_slice(),
        [NetworkRequest::Watch(true), NetworkRequest::Watch(false)]
    );
    assert_eq!(
        remote_requests.borrow().as_slice(),
        [NetworkRequest::Watch(true)]
    );
    assert!(cx.debug_bounds("sharing-device-0").is_some());
}

#[gpui::test]
fn sharing_shows_optional_tailscale_status(cx: &mut TestAppContext) {
    use agentz_protocol::network::{TailscaleState, TailscaleStatus};

    let requests: Requests = Rc::default();
    let client = cx.update(|cx| {
        crate::init_for_test(cx);
        let client = sharing_client(MachineId::Local, "This Mac", &requests, None, cx);
        crate::machines::init_for_test(vec![client.clone()], cx);
        client
    });
    let (page, cx) = cx.add_window_view(|_, cx| SettingsPage::new(cx));
    cx.simulate_resize(gpui::size(px(1100.), px(1600.)));
    page.update_in(cx, |page, window, cx| {
        page.select(Section::Sharing, window, cx)
    });
    // Tailscale is optional: when not installed, show the link to install it with no lock switch.
    let base = status(true, Some(7400));
    client.update(cx, |client, cx| {
        client.set_network_for_test(base.clone(), cx)
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("sharing-tailscale-install").is_some());

    // Running, without HTTPS certificates in the tailnet: point at its DNS settings for browsers.
    let running = TailscaleStatus {
        state: TailscaleState::Running,
        login: Some("dana@northwind.dev".into()),
        dns_name: Some("devbox1.tail4c2e.ts.net".into()),
        address: Some("100.101.7.12".into()),
        magic_dns: true,
        https: false,
        serve_url: None,
        serve_error: None,
    };
    let mut s = base.clone();
    s.tailscale = running.clone();
    client.update(cx, |client, cx| client.set_network_for_test(s, cx));
    cx.run_until_parked();
    assert!(cx.debug_bounds("sharing-tailscale-signed-in").is_some());
    assert!(cx.debug_bounds("sharing-tailscale-install").is_none());
    assert!(cx.debug_bounds("sharing-serve-needs-https").is_some());

    // Served: show the address `tailscale serve` gives browsers and copy buttons.
    let mut s = base;
    s.tailscale = TailscaleStatus {
        https: true,
        serve_url: Some("https://devbox1.tail4c2e.ts.net".into()),
        ..running
    };
    client.update(cx, |client, cx| client.set_network_for_test(s, cx));
    cx.run_until_parked();
    assert!(cx.debug_bounds("sharing-serve-url").is_some());
    assert!(cx.debug_bounds("sharing-serve-needs-https").is_none());
    click("sharing-copy-serve-url", cx);
    assert_eq!(
        cx.update(|_, cx| cx.read_from_clipboard().and_then(|item| item.text())),
        Some("devbox1.tail4c2e.ts.net".into())
    );
    click("sharing-copy-tailscale-address", cx);
    assert_eq!(
        cx.update(|_, cx| cx.read_from_clipboard().and_then(|item| item.text())),
        Some("devbox1.tail4c2e.ts.net".into())
    );
}

#[gpui::test]
fn the_https_exit_turns_on_and_lists_its_machines(cx: &mut TestAppContext) {
    let requests: Requests = Rc::default();
    let client = cx.update(|cx| {
        crate::init_for_test(cx);
        let client = sharing_client(MachineId::Local, "This Mac", &requests, None, cx);
        crate::machines::init_for_test(vec![client.clone()], cx);
        client
    });
    let (page, cx) = cx.add_window_view(|_, cx| SettingsPage::new(cx));
    cx.simulate_resize(gpui::size(px(1100.), px(1600.)));
    page.update_in(cx, |page, window, cx| {
        page.select(Section::Sharing, window, cx)
    });
    client.update(cx, |client, cx| {
        client.set_network_for_test(status(true, Some(7400)), cx)
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("sharing-exit-line").is_none());
    click("sharing-https-exit", cx);
    assert_eq!(
        requests.borrow().last(),
        Some(&NetworkRequest::Set(NetworkSettings {
            this_network: true,
            https_exit: true,
            ..NetworkSettings::default()
        }))
    );

    let mut on = status(true, Some(7400));
    on.settings.https_exit = true;
    on.exit = ExitStatus {
        listening: vec![ExitAddress {
            address: "192.168.1.40:7401".into(),
            route: DeviceRoute::ThisNetwork,
        }],
        error: None,
        machines: vec![ExitMachine {
            machine_id: "devbox".into(),
            name: "devbox1".into(),
            granted_at: 1,
            last_used: Some(1),
            accounts: vec![ExitAccount {
                label: "Claude Agent · Work".into(),
                last_used: 1,
            }],
        }],
    };
    client.update(cx, |client, cx| client.set_network_for_test(on, cx));
    cx.run_until_parked();
    // It says where it listens, and lists the machine given a credential.
    assert!(cx.debug_bounds("sharing-exit-line").is_some());
    assert!(cx.debug_bounds("sharing-machine-0").is_some());
}

#[test]
fn a_machine_using_this_one_says_which_accounts_and_when_it_last_did() {
    use super::machines_using::UsingMachine;
    let now = std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_000);
    let ago = |seconds| Some(now - std::time::Duration::from_secs(seconds));
    let machine = UsingMachine {
        label: "devbox1".into(),
        accounts: vec![
            "Claude Agent dana@northwind.dev (synced)".into(),
            "Claude Agent · Work (exits here)".into(),
        ],
        last_synced: ago(600),
        last_used: ago(120),
    };
    let line = machine.line(now);
    assert!(
        line.starts_with(
            "Claude Agent dana@northwind.dev (synced) · Claude Agent · Work (exits here) · used 2"
        ),
        "{line}"
    );
    let synced_last = UsingMachine {
        last_used: None,
        ..machine
    };
    assert!(
        synced_last.line(now).ends_with("· synced 10m ago"),
        "{}",
        synced_last.line(now)
    );
    let unused = UsingMachine {
        label: "devbox1".into(),
        ..UsingMachine::default()
    };
    assert_eq!(unused.line(now), "Not used yet");
}

/// Turning Cloud Relay off takes its address out of the account and the saved machine, also
/// when Settings is closed before the machine has answered: every device tried the dead route
/// for good otherwise.
#[gpui::test]
fn a_relay_turned_off_goes_with_settings_closed(cx: &mut TestAppContext) {
    use crate::app_settings::{AppSettingsStore, MachineProfile};
    use crate::user_account::fake::FakeAccount;

    let account = FakeAccount::default().device(cx);
    let client = cx.update(|cx| {
        let client = sharing_client(MachineId::Remote(1), "Devbox 1", &Rc::default(), None, cx);
        crate::machines::init_for_test(vec![client.clone()], cx);
        AppSettingsStore::global(cx).update(cx, |store, cx| {
            store.update(
                |settings| {
                    settings.machines = vec![MachineProfile {
                        id: 1,
                        machine_id: Some("devbox".into()),
                        addresses: vec!["t-0123456789ab.1lc.uz".into(), "10.0.0.4:7400".into()],
                        ..MachineProfile::default()
                    }]
                },
                cx,
            )
        });
        client
    });
    account.update(cx, |account, cx| account.sign_in_for_test("alex", cx));
    let page = cx.new(SettingsPage::new);
    page.update(cx, |page, cx| {
        page.toggle_cloud_relay(
            client,
            false,
            Some("devbox".into()),
            Some("t-0123456789ab.1lc.uz".into()),
            cx,
        )
    });
    let gone = page.downgrade();
    drop(page);
    cx.run_until_parked();
    assert!(gone.upgrade().is_none(), "Settings is closed");
    cx.update(|cx| {
        let settings = AppSettingsStore::global(cx).read(cx).settings();
        assert_eq!(settings.machines[0].addresses, ["10.0.0.4:7400"]);
    });
}

/// The device the app is itself is marked, and Revoke asks there first.
#[gpui::test]
fn this_device_is_marked_and_asked_about(cx: &mut TestAppContext) {
    let machine_id = "machine-of-this-test";
    crate::server_client::network::update_tokens(|tokens| {
        tokens.insert(
            machine_id.into(),
            crate::server_client::network::KeptToken {
                device: DeviceId("d2".into()),
                token: "token".into(),
                fingerprint: "ab".repeat(32),
                issued_at: 1,
            },
        );
    })
    .expect("keeps the token");
    let requests: Requests = Rc::default();
    let client = cx.update(|cx| {
        crate::init_for_test(cx);
        let client = sharing_client(MachineId::Local, "devbox1", &requests, None, cx);
        client.update(cx, |client, _| {
            client.set_machine_id(Some(machine_id.into()))
        });
        crate::machines::init_for_test(vec![client.clone()], cx);
        client
    });
    let (page, cx) = cx.add_window_view(|_, cx| SettingsPage::new(cx));
    cx.simulate_resize(gpui::size(px(1100.), px(1600.)));
    let asked: Rc<std::cell::Cell<bool>> = Rc::default();
    cx.update(|_, cx| {
        let asked = asked.clone();
        cx.subscribe(&page, move |_, event, _| {
            if let SettingsPageEvent::Confirm(_) = event {
                asked.set(true);
            }
        })
        .detach();
    });
    page.update_in(cx, |page, window, cx| {
        page.select(Section::Sharing, window, cx)
    });
    let mut status = status(true, Some(7400));
    status.devices.push(Device {
        id: DeviceId("d2".into()),
        ..device()
    });
    client.update(cx, |client, cx| client.set_network_for_test(status, cx));
    cx.run_until_parked();
    assert!(cx.debug_bounds("sharing-this-device-0").is_none());
    assert!(cx.debug_bounds("sharing-this-device-1").is_some());

    let revokes = |requests: &Requests| {
        requests
            .borrow()
            .iter()
            .filter(|request| matches!(request, NetworkRequest::Revoke(_)))
            .count()
    };
    click("sharing-revoke-1", cx);
    assert!(asked.get());
    assert_eq!(revokes(&requests), 0);
    asked.set(false);
    click("sharing-revoke-0", cx);
    assert!(!asked.get());
    assert_eq!(revokes(&requests), 1);
}
