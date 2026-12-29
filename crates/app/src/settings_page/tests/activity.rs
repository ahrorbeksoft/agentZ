//! Tests of Settings › Activity: what agents changed, newest first, each linking to the
//! setting it changed.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::{Duration, SystemTime};

use agentz_protocol::setup::{Activity, SettingsPlace};
use projects::ThreadId;

use super::*;
use crate::server_client::ServerClientEvent;
use crate::settings_page::activity::activity_details;
use crate::settings_page::sharing::MachineScope;

fn activity(id: u64, at_secs: u64, summary: &str, place: Option<SettingsPlace>) -> Activity {
    Activity {
        id,
        at: SystemTime::UNIX_EPOCH + Duration::from_secs(at_secs),
        thread_id: Some(ThreadId(4)),
        app: None,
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
                    agents: vec![listing("mock", "Mock", InstallState::installed("2.0.0"))],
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
        !page.read_with(cx, |page, _| page.shows_shared),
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
            assert_eq!(
                page.behavior_view(cx),
                MachineScope::Machine(machine),
                "{link}"
            );
        });
    }
}

/// A machine whose log is `log`, answered as its server does: only what's after `since`.
fn client_with_log(
    machine: MachineId,
    label: &'static str,
    log: Rc<RefCell<Vec<Activity>>>,
    cx: &mut gpui::App,
) -> Entity<ServerClient> {
    let client = ServerClient::new_for_test(machine, label.into(), cx);
    client.update(cx, |client, _| {
        client.answer_for_test(move |request| match request {
            Request::Activity { since } => Some(Response::Activity(
                log.borrow()
                    .iter()
                    .filter(|activity| since.is_none_or(|since| activity.id > since))
                    .cloned()
                    .collect(),
            )),
            _ => None,
        })
    });
    client
}

fn open_activity(cx: &mut TestAppContext) -> (Entity<SettingsPage>, &mut gpui::VisualTestContext) {
    let (page, cx) = cx.add_window_view(|_, cx| SettingsPage::new(cx));
    page.update_in(cx, |page, window, cx| {
        page.select(Section::Activity, window, cx)
    });
    cx.run_until_parked();
    (page, cx)
}

/// Only the changes in view are drawn of a long log, and the search still finds them all by
/// their card's title.
#[gpui::test]
fn a_long_log_draws_only_the_changes_in_view(cx: &mut TestAppContext) {
    cx.update(|cx| {
        crate::init_for_test(cx);
        let log = (1..=300).map(|id| activity(id, id * 10, "Renamed the thread", None));
        let log = Rc::new(RefCell::new(log.collect()));
        let client = client_with_log(MachineId::Local, "This Mac", log, cx);
        client.update(cx, |client, cx| client.set_online_for_test(cx));
        crate::machines::init_for_test(vec![client], cx);
    });
    let (page, cx) = open_activity(cx);
    cx.simulate_resize(gpui::size(px(1000.), px(700.)));
    cx.run_until_parked();
    assert!(cx.debug_bounds("activity-local-300").is_some());
    assert!(cx.debug_bounds("activity-local-1").is_none());

    let always_allow = "always-allow-agentz_workspace_remove";
    page.update_in(cx, |page, window, cx| {
        page.search_input
            .update(cx, |input, cx| input.set_text("agents did", cx));
        page.update_search(window, cx);
        page.select(Section::Activity, window, cx);
    });
    cx.run_until_parked();
    page.update(cx, |page, cx| {
        page.content_list.scroll_to(ListOffset {
            item_ix: 300,
            offset_in_item: px(0.),
        });
        cx.notify();
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("activity-local-1").is_some());
    assert!(cx.debug_bounds(always_allow).is_none());
}

/// A change is read by itself, with those read before it kept; over another connection, whose
/// server may count its changes from 1 again, the log is read whole in place of the old one.
#[gpui::test]
fn only_what_is_new_is_read_until_the_machine_reconnects(cx: &mut TestAppContext) {
    let log = Rc::new(RefCell::new(vec![
        activity(1, 100, "Created the skill", None),
        activity(2, 200, "Renamed the thread", None),
    ]));
    let client = cx.update(|cx| {
        crate::init_for_test(cx);
        let client = client_with_log(MachineId::Local, "This Mac", log.clone(), cx);
        client.update(cx, |client, cx| client.set_online_for_test(cx));
        crate::machines::init_for_test(vec![client.clone()], cx);
        client
    });
    let (page, cx) = open_activity(cx);
    let asked = |cx: &mut gpui::VisualTestContext| -> Vec<Option<u64>> {
        client.read_with(cx, |client, _| {
            client
                .sent_for_test()
                .into_iter()
                .filter_map(|request| match request {
                    Request::Activity { since } => Some(since),
                    _ => None,
                })
                .collect()
        })
    };

    log.borrow_mut()
        .push(activity(3, 300, "Archived the thread", None));
    client.update(cx, |_, cx| cx.emit(ServerClientEvent::ActivityChanged));
    cx.run_until_parked();
    assert!(cx.debug_bounds("activity-local-3").is_some());
    assert!(cx.debug_bounds("activity-local-1").is_some());
    // The machines tell of every change of theirs, which reads nothing again.
    client.update(cx, |_, cx| cx.notify());
    cx.run_until_parked();
    assert_eq!(asked(cx), [None, Some(2)]);

    *log.borrow_mut() = vec![activity(1, 400, "Deleted the skill", None)];
    page.update(cx, |page, _| {
        let log = page.activity.logs.get_mut(&MachineId::Local);
        log.expect("the machine is followed").connection = Some(u64::MAX);
    });
    client.update(cx, |_, cx| cx.notify());
    cx.run_until_parked();
    assert_eq!(asked(cx), [None, Some(2), None]);
    assert!(cx.debug_bounds("activity-local-1").is_some());
    assert!(cx.debug_bounds("activity-local-3").is_none());
}

/// A machine that isn't connected is named, and its changes show as it connects, without
/// waiting for one that's slow to answer.
#[gpui::test]
fn a_machine_that_connects_later_shows_its_changes(cx: &mut TestAppContext) {
    let devbox = cx.update(|cx| {
        crate::init_for_test(cx);
        let local = ServerClient::new_for_test(MachineId::Local, "This Mac".into(), cx);
        local.update(cx, |local, cx| {
            local.hold_unanswered_for_test();
            local.set_online_for_test(cx);
        });
        let log = Rc::new(RefCell::new(vec![activity(1, 100, "Made a skill", None)]));
        let devbox = client_with_log(MachineId::Remote(1), "Devbox 1", log, cx);
        crate::machines::init_for_test(vec![local, devbox.clone()], cx);
        devbox
    });
    let (_page, cx) = open_activity(cx);
    assert!(cx.debug_bounds("activity-not-connected").is_some());
    assert!(cx.debug_bounds("activity-remote-1-1").is_none());

    devbox.update(cx, |devbox, cx| devbox.set_online_for_test(cx));
    cx.run_until_parked();
    assert!(cx.debug_bounds("activity-remote-1-1").is_some());
    assert!(cx.debug_bounds("activity-not-connected").is_none());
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
