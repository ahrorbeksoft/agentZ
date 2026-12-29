//! Tests of Settings › Activity: what agents changed, newest first, each linking to the
//! setting it changed.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::{Duration, SystemTime};

use agentz_protocol::setup::{Activity, SettingsPlace};
use projects::ThreadId;

use super::*;
use crate::settings_page::activity::activity_details;
use crate::settings_page::sharing::MachineScope;

fn activity(id: u64, at_secs: u64, summary: &str, place: Option<SettingsPlace>) -> Activity {
    Activity {
        id,
        at: SystemTime::UNIX_EPOCH + Duration::from_secs(at_secs),
        thread_id: ThreadId(4),
        thread_title: "Set up the agents".into(),
        agent: "mock".into(),
        tool: "agentz_skill_create".into(),
        summary: summary.into(),
        allowed: false,
        machine: "test-host".into(),
        place,
    }
}

#[gpui::test]
fn the_activity_page_lists_changes_and_links_to_their_setting(cx: &mut TestAppContext) {
    cx.update(|cx| {
        crate::init_for_test(cx);
        let client = ServerClient::new_for_test(MachineId::Local, "This Mac".into(), cx);
        client.update(cx, |client, cx| {
            client.set_online_for_test(cx);
            client.set_hostname_for_test("test-host");
            client.answer_for_test(|request| match request {
                Request::Activity { .. } => Some(Response::Activity(vec![
                    activity(
                        1,
                        100,
                        "Created the skill \"review\"",
                        Some(SettingsPlace::Skills),
                    ),
                    activity(2, 200, "Log Mock's account sam@example.com out", None),
                ])),
                _ => None,
            });
        });
        let registry = client.read(cx).registry().clone();
        registry.update(cx, |registry, cx| {
            registry.set_snapshot(
                RegistrySnapshot {
                    agents: vec![listing(
                        "mock",
                        "Mock",
                        InstallState::Installed {
                            version: "2.0.0".into(),
                            update_available: false,
                        },
                    )],
                    is_fetching: false,
                    fetch_error: None,
                },
                cx,
            )
        });
        crate::machines::init_for_test(vec![client], cx);
    });
    let (page, cx) = cx.add_window_view(|_, cx| SettingsPage::new(cx));
    page.update_in(cx, |page, window, cx| {
        page.select(Section::Activity, window, cx)
    });
    cx.run_until_parked();

    let older = cx
        .debug_bounds("activity-local-1")
        .expect("the skill's change");
    let newer = cx.debug_bounds("activity-local-2").expect("the logout");
    assert!(newer.top() < older.top(), "newest first");
    assert!(
        cx.debug_bounds("activity-open-local-2").is_none(),
        "a change with no setting links nowhere"
    );
    let details = cx.update(|_, cx| {
        let machines = crate::machines::Machines::global(cx);
        let machines = machines.read(cx);
        let change = activity(1, 100, "Created the skill \"review\"", None);
        activity_details(
            machines,
            MachineId::Local,
            &change,
            "This Mac",
            SystemTime::UNIX_EPOCH + Duration::from_secs(100),
            cx,
        )
    });
    assert_eq!(details, "Set up the agents · Mock · This Mac · just now");

    // An account goes by its email, which privacy mode blurs.
    cx.update(|_, cx| {
        crate::app_settings::AppSettingsStore::global(cx).update(cx, |store, cx| {
            store.update(|settings| settings.privacy_mode = true, cx)
        })
    });
    cx.run_until_parked();
    let email = "privacy-email-activity-local-2-0";
    assert!(cx.debug_bounds(email).is_some());

    let open = cx
        .debug_bounds("activity-open-local-1")
        .expect("a link to Settings › Skills");
    cx.simulate_click(open.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    assert_eq!(shown_section(&page, cx), Section::Skills);
    assert!(
        !page.read_with(cx, |page, _| page.lists_shared),
        "the machine's own skills, where the change was made"
    );
}

/// A change sent to another machine is in the log of the one it was asked on; its link opens
/// the setting of the machine it changed, not Shared's.
#[gpui::test]
fn a_relayed_changes_link_opens_the_changed_machines_setting(cx: &mut TestAppContext) {
    let devbox = MachineId::Remote(1);
    cx.update(|cx| {
        crate::init_for_test(cx);
        let local = ServerClient::new_for_test(MachineId::Local, "This Mac".into(), cx);
        let remote = ServerClient::new_for_test(devbox, "devbox".into(), cx);
        for client in [&local, &remote] {
            let is_log = client == &local;
            client.update(cx, |client, cx| {
                client.set_online_for_test(cx);
                client.set_hostname_for_test(if is_log { "test-host" } else { "ubuntu" });
                client.answer_for_test(move |request| match request {
                    Request::Activity { .. } if is_log => Some(Response::Activity(vec![
                        Activity {
                            machine: "devbox".into(),
                            ..activity(1, 100, "Changed titles", Some(SettingsPlace::ThreadTitles))
                        },
                        activity(2, 200, "Changed the limit", Some(SettingsPlace::Subthreads)),
                    ])),
                    Request::Activity { .. } => Some(Response::Activity(Vec::new())),
                    _ => None,
                });
            });
        }
        crate::machines::init_for_test(vec![local, remote], cx);
    });
    let (page, cx) = cx.add_window_view(|_, cx| SettingsPage::new(cx));
    for (link, section, machine) in [
        ("activity-open-local-1", Section::ThreadTitles, devbox),
        (
            "activity-open-local-2",
            Section::Subthreads,
            MachineId::Local,
        ),
    ] {
        page.update_in(cx, |page, window, cx| {
            page.select(Section::Activity, window, cx)
        });
        cx.run_until_parked();
        let open = cx.debug_bounds(link).expect("a link to the setting");
        cx.simulate_click(open.center(), gpui::Modifiers::none());
        cx.run_until_parked();
        assert_eq!(shown_section(&page, cx), section);
        page.read_with(cx, |page, cx| {
            let shown = match section {
                Section::ThreadTitles => page.titles_view(cx),
                _ => page.behavior_view(cx),
            };
            assert_eq!(shown, MachineScope::Machine(machine), "{link}");
        });
    }
}

/// Always Allow's switch for a tool that asks sets it on the machine, and shows it on.
#[gpui::test]
fn a_change_that_asks_can_be_always_allowed(cx: &mut TestAppContext) {
    let sent: Rc<RefCell<Vec<Vec<String>>>> = Rc::default();
    let client = cx.update(|cx| {
        crate::init_for_test(cx);
        let client = ServerClient::new_for_test(MachineId::Local, "This Mac".into(), cx);
        let sent = sent.clone();
        client.update(cx, |client, cx| {
            client.set_online_for_test(cx);
            client.answer_for_test(move |request| match request {
                Request::Activity { .. } => Some(Response::Activity(Vec::new())),
                Request::SetAlwaysAllowedTools(tools) => {
                    sent.borrow_mut().push(tools.clone());
                    Some(Response::Ok)
                }
                _ => None,
            });
        });
        crate::machines::init_for_test(vec![client.clone()], cx);
        client
    });
    let (page, cx) = cx.add_window_view(|_, cx| SettingsPage::new(cx));
    page.update_in(cx, |page, window, cx| {
        page.select(Section::Activity, window, cx)
    });
    cx.run_until_parked();
    let selector = "always-allow-agentz_workspace_remove";
    // Tall enough for every row.
    cx.simulate_resize(gpui::size(px(1000.), px(4000.)));
    cx.run_until_parked();
    let switch = cx.debug_bounds(selector).expect("its switch");
    cx.simulate_click(switch.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    assert_eq!(
        *sent.borrow(),
        vec![vec!["agentz_workspace_remove".to_string()]]
    );
    assert!(client.read_with(cx, |client, _| {
        client.always_allowed_tools() == ["agentz_workspace_remove"]
    }));
}
