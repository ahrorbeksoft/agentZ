//! A cloud machine's page's tests: opening it from its row, When idle, replacing SSH keys and
//! the tabs each provider has.

use std::cell::{Cell, RefCell};
use std::time::Duration;

use agentz_protocol::cloud::{CloudMachine, CloudSnapshot, CloudState, ProviderStatus};
use agentz_protocol::spaces::SpacesSnapshot;
use gpui::{Entity, TestAppContext, VisualTestContext};

use super::super::Section;
use super::super::tests::{cloud_machine, provider_state};
use super::*;
use crate::machines::MachineId;
use crate::server_client::ServerClient;

/// The test server's client, what it was asked, and whether what it's asked fails.
struct Served {
    client: Entity<ServerClient>,
    requests: Rc<RefCell<Vec<Request>>>,
    fails: Rc<Cell<bool>>,
}

/// Proton's account, signed in, with `machines`.
fn listing(listed_at: Option<SystemTime>, machines: Vec<CloudMachine>) -> CloudSnapshot {
    let mut proton = provider_state(
        Provider::Proton,
        ProviderStatus::SignedIn {
            version: "1.0.0".into(),
            account: "me@example.com".into(),
        },
    );
    proton.machines = machines;
    proton.listed_at = listed_at;
    CloudSnapshot {
        providers: vec![proton],
        ..Default::default()
    }
}

fn devbox() -> CloudMachine {
    cloud_machine("c-1", "devbox-3", CloudState::Running)
}

/// This Mac's server, listing `devbox-3` (`c-1`) running. Its reads and actions are done
/// unless `fails` is set, when they fail as an unreachable server's do.
fn serve(cx: &mut TestAppContext) -> Served {
    let requests: Rc<RefCell<Vec<Request>>> = Rc::default();
    let fails = Rc::new(Cell::new(false));
    let client = cx.update(|cx| {
        crate::init_for_test(cx);
        super::super::init(cx);
        let client = ServerClient::new_for_test(
            MachineId::Local,
            "This Mac".into(),
            SpacesSnapshot::default(),
            cx,
        );
        client.update(cx, |client, cx| {
            let requests = requests.clone();
            let fails = fails.clone();
            client.answer_for_test(move |request| {
                requests.borrow_mut().push(request.clone());
                match request {
                    _ if fails.get() => None,
                    Request::CloudMachineDetails { .. } => {
                        Some(Response::CloudMachineDetails(MachineDetails::default()))
                    }
                    Request::CloudMachineAction { .. } => Some(Response::Ok),
                    _ => None,
                }
            });
            client.set_cloud_for_test(listing(None, vec![devbox()]), cx);
        });
        crate::machines::init_for_test(vec![client.clone()], cx);
        client
    });
    Served {
        client,
        requests,
        fails,
    }
}

fn actions(requests: &RefCell<Vec<Request>>) -> Vec<MachineAction> {
    requests
        .borrow()
        .iter()
        .filter_map(|request| match request {
            Request::CloudMachineAction { action, .. } => Some(action.clone()),
            _ => None,
        })
        .collect()
}

fn reads(requests: &RefCell<Vec<Request>>, machine: &str) -> usize {
    requests
        .borrow()
        .iter()
        .filter(|request| {
            matches!(request, Request::CloudMachineDetails { machine: read, .. } if read == machine)
        })
        .count()
}

fn click(selector: &'static str, cx: &mut VisualTestContext) {
    let bounds = cx
        .debug_bounds(selector)
        .unwrap_or_else(|| panic!("{selector} is shown"));
    cx.simulate_click(bounds.center(), gpui::Modifiers::none());
    cx.run_until_parked();
}

fn page_error(page: &Entity<SettingsPage>, cx: &mut VisualTestContext) -> Option<String> {
    page.read_with(cx, |page, _| {
        page.machine_page
            .as_ref()
            .and_then(|machine_page| machine_page.error.as_ref())
            .map(|error| error.to_string())
    })
}

/// The confirmations the page asks for.
fn confirms(
    page: &Entity<SettingsPage>,
    cx: &mut VisualTestContext,
) -> Rc<RefCell<Vec<ConfirmRequest>>> {
    let confirms: Rc<RefCell<Vec<ConfirmRequest>>> = Rc::default();
    cx.update(|_, cx| {
        let confirms = confirms.clone();
        cx.subscribe(page, move |_, event: &SettingsPageEvent, _| {
            if let SettingsPageEvent::Confirm(request) = event {
                confirms.borrow_mut().push(request.clone());
            }
        })
        .detach();
    });
    confirms
}

/// A machine's mark and name open its page, with Overview and SSH Keys, and Machines goes
/// back. Each new listing reads it again, keeping what it showed when that fails, and a
/// listing without it closes its page.
#[gpui::test]
fn a_cloud_machines_page_opens_from_its_row(cx: &mut TestAppContext) {
    let Served {
        client,
        requests,
        fails,
    } = serve(cx);
    let (page, cx) = cx.add_window_view(|_, cx| SettingsPage::new(cx));
    page.update_in(cx, |page, window, cx| {
        page.select(Section::Machines, window, cx)
    });
    cx.run_until_parked();

    click("cloud-open-proton-c-1", cx);
    assert!(cx.debug_bounds("machine-page-heading").is_some());
    assert_eq!(reads(&requests, "c-1"), 1);
    for shown in [
        "machine-tab-overview",
        "machine-tab-ssh-keys",
        "machine-page-main",
        "machine-stop-when-idle",
    ] {
        assert!(cx.debug_bounds(shown).is_some(), "{shown} is shown");
    }
    click("machine-tab-ssh-keys", cx);
    assert!(cx.debug_bounds("machine-ssh-keys-replace").is_some());
    assert!(cx.debug_bounds("machine-stop-when-idle").is_none());
    click("machine-tab-overview", cx);

    fails.set(true);
    client.update(cx, |client, cx| {
        client.set_cloud_for_test(listing(Some(SystemTime::now()), vec![devbox()]), cx)
    });
    cx.run_until_parked();
    assert_eq!(reads(&requests, "c-1"), 2);
    assert!(
        cx.debug_bounds("machine-stop-when-idle").is_some(),
        "what it read before stays"
    );
    let error = page_error(&page, cx).unwrap_or_default();
    assert!(error.starts_with("Couldn't read it again: "), "{error}");
    assert!(cx.debug_bounds("machine-page-errors").is_some());
    fails.set(false);

    click("machines-back", cx);
    assert!(cx.debug_bounds("machine-page-heading").is_none());
    assert!(cx.debug_bounds("cloud-row-proton-c-1").is_some());

    click("cloud-open-proton-c-1", cx);
    client.update(cx, |client, cx| {
        client.set_cloud_for_test(listing(Some(SystemTime::now()), Vec::new()), cx)
    });
    cx.run_until_parked();
    assert!(page.read_with(cx, |page, _| page.machine_page.is_none()));
}

/// When idle tells this Mac's server when to stop the machine, and what fails shows on its
/// page.
#[gpui::test]
fn when_idle_sets_when_its_stopped(cx: &mut TestAppContext) {
    let Served {
        requests, fails, ..
    } = serve(cx);
    let (page, cx) = cx.add_window_view(|_, cx| SettingsPage::new(cx));
    page.update_in(cx, |page, window, cx| {
        page.select(Section::Machines, window, cx);
        page.open_machine_page(Provider::Proton, "c-1".into(), MachineTab::Overview, cx)
    });
    cx.run_until_parked();
    let stop_after = |after: Option<Duration>, cx: &mut VisualTestContext| {
        page.update(cx, |page, cx| {
            page.send_machine_action(
                Provider::Proton,
                "c-1".into(),
                MachineAction::StopWhenIdle(after),
                cx,
            )
        });
        cx.run_until_parked();
    };

    let hour = Some(Duration::from_secs(3600));
    stop_after(hour, cx);
    assert_eq!(actions(&requests), [MachineAction::StopWhenIdle(hour)]);
    assert_eq!(page_error(&page, cx), None);

    fails.set(true);
    stop_after(None, cx);
    assert_eq!(
        page_error(&page, cx).as_deref(),
        Some("Couldn't change when it stops: not connected to This Mac")
    );
    assert!(cx.debug_bounds("machine-page-errors").is_some());
}

/// Replace Keys… takes public keys only, and says agentZ's own stays.
#[gpui::test]
fn replacing_ssh_keys_takes_public_keys_and_keeps_agentzs(cx: &mut TestAppContext) {
    let Served { requests, .. } = serve(cx);
    let (page, cx) = cx.add_window_view(|_, cx| SettingsPage::new(cx));
    let confirms = confirms(&page, cx);
    page.update(cx, |page, cx| {
        page.open_machine_page(Provider::Proton, "c-1".into(), MachineTab::SshKeys, cx)
    });
    cx.run_until_parked();
    let replace = |keys: Vec<PathBuf>, cx: &mut VisualTestContext| {
        page.update(cx, |page, cx| {
            page.confirm_replace_ssh_keys(Provider::Proton, "c-1".into(), keys, cx)
        });
        cx.run_until_parked();
    };

    replace(vec![PathBuf::from("/tmp/keys/deploy")], cx);
    assert!(confirms.borrow().is_empty());
    let error = page_error(&page, cx).unwrap_or_default();
    assert!(error.contains("isn't a public key"), "{error}");

    let deploy = PathBuf::from("/tmp/keys/deploy.pub");
    replace(vec![deploy.clone()], cx);
    let confirm = confirms.borrow_mut().pop().expect("it asks first");
    assert_eq!(confirm.title.as_ref(), "Replace the SSH keys of devbox-3?");
    assert_eq!(
        confirm.message.as_ref(),
        "From now on, only these keys and agentZ's own reach it: deploy.pub."
    );
    cx.update(|window, cx| (confirm.on_confirm)(window, cx));
    cx.run_until_parked();
    assert_eq!(
        actions(&requests),
        [MachineAction::ReplaceSshKeys(vec![deploy])]
    );
}

#[test]
fn proton_computers_have_overview_and_ssh_keys() {
    assert_eq!(
        MachineTab::of(Provider::Proton),
        [MachineTab::Overview, MachineTab::SshKeys]
    );
}
