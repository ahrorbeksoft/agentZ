//! Settings › Machines' tests: machines grouped by cloud provider, and providers not set up.

use super::*;

/// Settings › Machines lists SSH machines under This Mac and SSH, and each signed-in
/// provider's machines under its account, saved or not (design/cloud topics 1 C, 6 B,
/// 10 B). Starting a machine that charges asks first, until the account says not to
/// (topic 5 C), and switching on one that isn't saved saves it. The group's New Computer
/// opens Proton's dialog, a computer being made shows until it's listed (topic 4 C), and
/// Remove… can delete the computer too, once its name is typed (topic 9 B).
#[gpui::test]
fn machines_are_grouped_by_their_cloud_provider(cx: &mut TestAppContext) {
    let account = "me@example.com";
    let requests: Rc<RefCell<Vec<Request>>> = Rc::default();
    let client = cx.update(|cx| {
        crate::init_for_test(cx);
        AppSettingsStore::global(cx).update(cx, |store, cx| {
            store.update(
                |settings| {
                    settings.add_machine(String::new(), "devbox1".into());
                    settings.add_cloud_machine(
                        "proton-cloud".into(),
                        CloudLink {
                            provider: Provider::Proton,
                            machine: "c-1".into(),
                        },
                    );
                    settings.add_cloud_machine(
                        "old".into(),
                        CloudLink {
                            provider: Provider::Proton,
                            machine: "c-gone".into(),
                        },
                    );
                },
                cx,
            )
        });
        let client = ServerClient::new_for_test(
            MachineId::Local,
            "This Mac".into(),
            SpacesSnapshot::default(),
            cx,
        );
        client.update(cx, |client, cx| {
            let requests = requests.clone();
            client.answer_for_test(move |request| {
                requests.borrow_mut().push(request.clone());
                matches!(
                    request,
                    Request::CheckCloud | Request::ChangeCloudMachine { .. }
                )
                .then_some(Response::Ok)
            });
            let mut proton = provider_state(
                Provider::Proton,
                ProviderStatus::SignedIn {
                    version: "0.4.0".into(),
                    account: account.into(),
                },
            );
            proton.machines = vec![
                cloud_machine("c-1", "devbox-3", CloudState::Running),
                cloud_machine("c-2", "scratch", CloudState::Stopped),
            ];
            proton.usage = Some(CloudUsage::Balance {
                balance_micro_usd: Some(24_270_000),
                running_hours: 26.78,
                charged_micro_usd: 733_600,
            });
            client.set_cloud_for_test(
                CloudSnapshot {
                    providers: vec![proton],
                    ..Default::default()
                },
                cx,
            );
        });
        crate::machines::init_for_test(vec![client.clone()], cx);
        client
    });
    let (page, cx) = cx.add_window_view(|_, cx| SettingsPage::new(cx));
    let confirms: Rc<RefCell<Vec<ConfirmRequest>>> = Rc::default();
    let new_machine_dialogs = Rc::new(std::cell::Cell::new(0));
    cx.update(|_, cx| {
        let confirms = confirms.clone();
        let new_machine_dialogs = new_machine_dialogs.clone();
        cx.subscribe(&page, move |_, event: &SettingsPageEvent, _| match event {
            SettingsPageEvent::Confirm(request) => confirms.borrow_mut().push(request.clone()),
            SettingsPageEvent::NewCloudMachine(_) => {
                new_machine_dialogs.set(new_machine_dialogs.get() + 1)
            }
            _ => {}
        })
        .detach();
    });
    page.update_in(cx, |page, window, cx| {
        page.select(Section::Machines, window, cx)
    });
    cx.run_until_parked();
    let click = |selector: &'static str, cx: &mut gpui::VisualTestContext| {
        let bounds = cx
            .debug_bounds(selector)
            .unwrap_or_else(|| panic!("{selector} is shown"));
        cx.simulate_click(bounds.center(), gpui::Modifiers::none());
        cx.run_until_parked();
    };
    let checks = |cx: &mut gpui::VisualTestContext| {
        client.read_with(cx, |client, _| {
            client
                .sent_for_test()
                .iter()
                .filter(|request| matches!(request, Request::CheckCloud))
                .count()
        })
    };
    let starts = || {
        let start = Request::ChangeCloudMachine {
            provider: Provider::Proton,
            machine: "c-2".into(),
            change: Lifecycle::Start,
        };
        requests
            .borrow()
            .iter()
            .filter(|request| **request == start)
            .count()
    };

    // Opening Machines looks for the providers' CLIs again.
    assert_eq!(checks(cx), 1);

    // The SSH machine is under This Mac and SSH; the cloud machines are under their
    // account, those it lists first, then the saved one it doesn't list anymore.
    let ssh = cx
        .debug_bounds("machine-row-remote-1")
        .expect("the SSH machine is listed");
    for saved_cloud_machine in ["machine-row-remote-2", "machine-row-remote-3"] {
        assert!(
            cx.debug_bounds(saved_cloud_machine).is_none(),
            "{saved_cloud_machine} is only under its provider"
        );
    }
    let proton = cx
        .debug_bounds("cloud-provider-proton")
        .expect("Proton's account is a group");
    let devbox = cx
        .debug_bounds("cloud-row-proton-c-1")
        .expect("its saved machine is listed");
    let scratch = cx
        .debug_bounds("cloud-row-proton-c-2")
        .expect("the machine that isn't saved is listed");
    let gone = cx
        .debug_bounds("cloud-row-proton-c-gone")
        .expect("a saved machine it doesn't list anymore stays");
    assert!(ssh.top() < proton.top());
    assert!(proton.top() < devbox.top() && devbox.top() < scratch.top());
    assert!(scratch.top() < gone.top());

    // Starting a Proton computer charges, so it asks first.
    click("cloud-main-proton-c-2", cx);
    assert_eq!(starts(), 0);
    let confirm = confirms
        .borrow_mut()
        .pop()
        .expect("starting a machine that charges asks first");
    assert!(confirm.is_charge);
    let checkbox = confirm
        .checkbox
        .clone()
        .expect("it offers not to ask again for the account");
    cx.update(|window, cx| {
        (checkbox.on_confirm_ticked)(cx);
        (confirm.on_confirm)(window, cx);
    });
    cx.run_until_parked();
    assert_eq!(starts(), 1);

    // Once ticked, it doesn't ask again for that account.
    click("cloud-main-proton-c-2", cx);
    assert!(confirms.borrow().is_empty());
    assert_eq!(starts(), 2);

    // Switching on the machine that isn't saved saves it, by its provider's name.
    click("cloud-switch-proton-c-2", cx);
    let saved = cx.update(|_, cx| {
        AppSettingsStore::global(cx)
            .read(cx)
            .settings()
            .cloud_machine(Provider::Proton, "c-2")
            .cloned()
    });
    let saved = saved.expect("switching it on saves it");
    assert!(saved.enabled);
    assert_eq!(saved.label, "scratch");
    assert!(saved.target.is_empty());

    // The group makes computers; one being made shows by its name until it's listed.
    click("cloud-new-machine-proton", cx);
    assert_eq!(new_machine_dialogs.get(), 1);
    client.update(cx, |client, cx| {
        let mut cloud = client.cloud().clone();
        if let Some(proton) = cloud
            .providers
            .iter_mut()
            .find(|state| state.provider == Provider::Proton)
        {
            proton.changing.push(MachineChange {
                machine: "agents-9".into(),
                change: Change::Create,
            });
        }
        client.set_cloud_for_test(cloud, cx);
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("cloud-creating-proton-agents-9").is_some());

    // Remove… forgets it, and with the box ticked deletes it at Proton too, by the name it
    // has there.
    let profile = cx.update(|_, cx| {
        AppSettingsStore::global(cx)
            .read(cx)
            .settings()
            .cloud_machine(Provider::Proton, "c-1")
            .map(|profile| profile.id)
    });
    let profile = profile.expect("proton-cloud is saved");
    page.update(cx, |page, cx| {
        page.confirm_remove_cloud_machine(
            Provider::Proton,
            profile,
            "proton-cloud".into(),
            Some(("c-1".into(), "devbox-3".into())),
            cx,
        )
    });
    let confirm = confirms.borrow_mut().pop().expect("Remove… asks");
    assert!(!confirm.is_charge);
    assert_eq!(confirm.title.as_ref(), "Remove proton-cloud from agentZ?");
    let checkbox = confirm
        .checkbox
        .clone()
        .expect("it offers to delete it too");
    assert_eq!(checkbox.type_to_confirm.as_deref(), Some("devbox-3"));
    cx.update(|window, cx| {
        (checkbox.on_confirm_ticked)(cx);
        (confirm.on_confirm)(window, cx);
    });
    cx.run_until_parked();
    assert!(requests.borrow().contains(&Request::ChangeCloudMachine {
        provider: Provider::Proton,
        machine: "c-1".into(),
        change: Lifecycle::Delete,
    }));
    let removed = cx.update(|_, cx| {
        AppSettingsStore::global(cx)
            .read(cx)
            .settings()
            .cloud_machine(Provider::Proton, "c-1")
            .is_none()
    });
    assert!(removed);
}

/// A provider that isn't set up is under More Providers, with how to set it up, and Check
/// Again looks for its CLI again (design/cloud topic 2 A).
#[gpui::test]
fn providers_not_set_up_are_under_more_providers(cx: &mut TestAppContext) {
    let client = cx.update(|cx| {
        crate::init_for_test(cx);
        let client = ServerClient::new_for_test(
            MachineId::Local,
            "This Mac".into(),
            SpacesSnapshot::default(),
            cx,
        );
        client.update(cx, |client, cx| {
            client.answer_for_test(|request| {
                matches!(request, Request::CheckCloud).then_some(Response::Ok)
            });
            client.set_cloud_for_test(
                CloudSnapshot {
                    providers: vec![provider_state(
                        Provider::Proton,
                        ProviderStatus::NotInstalled,
                    )],
                    ..Default::default()
                },
                cx,
            );
        });
        crate::machines::init_for_test(vec![client.clone()], cx);
        client
    });
    let (page, cx) = cx.add_window_view(|_, cx| SettingsPage::new(cx));
    page.update_in(cx, |page, window, cx| {
        page.select(Section::Machines, window, cx)
    });
    cx.run_until_parked();
    let checks = |cx: &mut gpui::VisualTestContext| {
        client.read_with(cx, |client, _| {
            client
                .sent_for_test()
                .iter()
                .filter(|request| matches!(request, Request::CheckCloud))
                .count()
        })
    };

    assert!(cx.debug_bounds("cloud-provider-proton").is_none());
    assert!(
        cx.debug_bounds("cloud-setup-proton").is_some(),
        "Proton is under More Providers"
    );
    assert_eq!(checks(cx), 1);
    let check_again = cx
        .debug_bounds("cloud-check-again")
        .expect("Check Again is shown");
    cx.simulate_click(check_again.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    assert_eq!(checks(cx), 2);
}
