//! Tests of Settings › Account's connected apps, Sharing's switch for them and their rows in
//! Activity.

use std::rc::Rc;
use std::time::SystemTime;

use agentz_protocol::network::{NetworkRequest, NetworkStatus, RelayStatus};
use agentz_protocol::setup::{A_THREAD, Activity};
use gpui::VisualTestContext;
use projects::ThreadId;

use super::*;
use crate::user_account::UserAccountStore;
use crate::user_account::apps_server::{self, AppsServer, app};

fn client(cx: &mut App) -> Entity<ServerClient> {
    crate::init_for_test(cx);
    let client = ServerClient::new_for_test(MachineId::Local, "This Mac".into(), cx);
    client.update(cx, |client, cx| client.set_online_for_test(cx));
    crate::machines::init_for_test(vec![client.clone()], cx);
    client
}

fn click(selector: &'static str, cx: &mut VisualTestContext) {
    let bounds = cx
        .debug_bounds(selector)
        .unwrap_or_else(|| panic!("{selector} is shown"));
    cx.simulate_click(bounds.center(), gpui::Modifiers::none());
    cx.run_until_parked();
}

fn open(
    section: Section,
    width: f32,
    cx: &mut TestAppContext,
) -> (Entity<SettingsPage>, &mut VisualTestContext) {
    let (page, cx) = cx.add_window_view(|_, cx| SettingsPage::new(cx));
    cx.simulate_resize(gpui::size(px(width), px(1600.)));
    page.update_in(cx, |page, window, cx| page.select(section, window, cx));
    cx.run_until_parked();
    (page, cx)
}

fn sign_in(store: &Entity<UserAccountStore>, cx: &mut App) {
    store.update(cx, |store, cx| {
        store.sign_in_for_test("alex", cx);
        store.refresh_sessions(cx);
    });
}

/// The apps are listed with Remove, which takes one off once the server did, and says so
/// where it couldn't, keeping the app, as it still works then.
#[gpui::test]
fn connected_apps_are_listed_and_removed(cx: &mut TestAppContext) {
    let (server, store) = cx.update(|cx| {
        client(cx);
        apps_server::start(
            AppsServer {
                offers: true,
                machines: 1,
                apps: vec![
                    app("a", "Claude Code", "localhost"),
                    app("b", "claude.ai", "claude.ai"),
                ],
                ..Default::default()
            },
            cx,
        )
    });
    cx.update(|cx| sign_in(&store, cx));
    let (page, cx) = open(Section::Account, 1100., cx);
    assert!(cx.debug_bounds("connected-app-1").is_some());
    assert!(cx.debug_bounds("connected-apps-empty").is_none());
    click("connected-apps-copy", cx);
    assert_eq!(
        cx.read_from_clipboard().and_then(|item| item.text()),
        Some(apps_server::ADDRESS.to_string())
    );

    let asked = Rc::new(std::cell::Cell::new(false));
    cx.update(|_, cx| {
        let asked = asked.clone();
        cx.subscribe(&page, move |_, event, _| {
            asked.set(asked.get() || matches!(event, SettingsPageEvent::ConnectApp))
        })
        .detach();
    });
    click("connect-an-app", cx);
    assert!(asked.get(), "Connect an App… opens its dialog");

    server.lock().expect("the server").fails_with = Some("Try again.");
    click("remove-connected-app-0", cx);
    assert!(cx.debug_bounds("connected-apps-error").is_some());
    let left = |cx: &mut VisualTestContext| {
        store.read_with(cx, |store, _| {
            store
                .connected_apps()
                .expect("the apps")
                .apps
                .iter()
                .map(|app| app.id.clone())
                .collect::<Vec<_>>()
        })
    };
    assert_eq!(left(cx), ["a", "b"]);

    server.lock().expect("the server").fails_with = None;
    click("remove-connected-app-0", cx);
    assert!(cx.debug_bounds("connected-apps-error").is_none());
    assert_eq!(left(cx), ["b"]);
    assert_eq!(server.lock().expect("the server").apps.len(), 1);
    click("remove-connected-app-0", cx);
    assert!(cx.debug_bounds("connected-apps-empty").is_some());
}

/// What Remove answers after another account signed in says nothing of that one's apps.
#[gpui::test]
fn another_accounts_answer_is_dropped(cx: &mut TestAppContext) {
    let (_, store) = cx.update(|cx| {
        client(cx);
        let server = AppsServer {
            offers: true,
            machines: 1,
            apps: vec![app("a", "Claude Code", "localhost")],
            fails_with: Some("Try again."),
            ..Default::default()
        };
        apps_server::start(server, cx)
    });
    cx.update(|cx| sign_in(&store, cx));
    cx.run_until_parked();
    store.update(cx, |store, cx| {
        store.remove_connected_app("a".into(), cx);
        store.sign_in_for_test("kim", cx);
    });
    cx.run_until_parked();
    store.read_with(cx, |store, _| {
        assert_eq!(store.connected_apps_error(), None);
        assert_eq!(store.username(), Some("kim"));
    });
}

/// At a phone's width a row's Remove and the address's copy button stay on the page, however
/// long the name an app gave itself is.
#[gpui::test]
fn connected_apps_fit_a_phone(cx: &mut TestAppContext) {
    let (_, store) = cx.update(|cx| {
        client(cx);
        apps_server::start(
            AppsServer {
                offers: true,
                machines: 1,
                apps: vec![app(
                    "a",
                    &"A very long name ".repeat(5),
                    "a-long-host.example",
                )],
                ..Default::default()
            },
            cx,
        )
    });
    cx.update(|cx| sign_in(&store, cx));
    let (_, cx) = open(Section::Account, 390., cx);
    for selector in [
        "remove-connected-app-0",
        "connected-apps-copy",
        "connect-an-app",
    ] {
        let bounds = cx
            .debug_bounds(selector)
            .unwrap_or_else(|| panic!("{selector} is shown"));
        assert!(
            bounds.left() >= px(0.) && bounds.right() <= px(390.) && bounds.size.width > px(10.),
            "{selector} is at {bounds:?}"
        );
    }
}

/// A first read that fails says so, in place of leaving the section out.
#[gpui::test]
fn a_failed_first_read_is_said(cx: &mut TestAppContext) {
    let (_, store) = cx.update(|cx| {
        client(cx);
        let server = AppsServer {
            offers: true,
            list_fails: true,
            ..Default::default()
        };
        apps_server::start(server, cx)
    });
    cx.update(|cx| sign_in(&store, cx));
    let (_, cx) = open(Section::Account, 1100., cx);
    assert!(cx.debug_bounds("connected-apps-error").is_some());
    assert!(cx.debug_bounds("connect-an-app").is_none());
}

/// An account's server that lets no apps in shows nothing of them, on either page.
#[gpui::test]
fn nothing_of_apps_shows_before_they_are_let_in(cx: &mut TestAppContext) {
    let (client, store) = cx.update(|cx| {
        let client = client(cx);
        let (_, store) = apps_server::start(AppsServer::default(), cx);
        (client, store)
    });
    cx.update(|cx| {
        sign_in(&store, cx);
        client.update(cx, |client, cx| {
            client.set_network_for_test(NetworkStatus::default(), cx)
        });
    });
    let (page, cx) = open(Section::Account, 1100., cx);
    assert!(cx.debug_bounds("connect-an-app").is_none());
    page.update_in(cx, |page, window, cx| {
        page.select(Section::Sharing, window, cx)
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("sharing-connected-apps").is_none());
}

/// Sharing's switch keeps the apps off this one machine, and does nothing while Cloud Relay,
/// which they come through, is off.
#[gpui::test]
fn a_machine_can_keep_connected_apps_out(cx: &mut TestAppContext) {
    let requests: Rc<RefCell<Vec<NetworkRequest>>> = Rc::default();
    let (client, store) = cx.update(|cx| {
        let client = client(cx);
        client.update(cx, |client, _| {
            client.hold_unanswered_for_test();
            let requests = requests.clone();
            client.answer_for_test(move |request| {
                let Request::Network(request) = request else {
                    return None;
                };
                requests.borrow_mut().push(request.clone());
                Some(Response::Ok)
            });
        });
        let (_, store) = apps_server::start(
            AppsServer {
                offers: true,
                ..Default::default()
            },
            cx,
        );
        (client, store)
    });
    let status = |enabled| NetworkStatus {
        relay: RelayStatus {
            enabled,
            ..Default::default()
        },
        ..Default::default()
    };
    cx.update(|cx| {
        // Signed in only: Sharing asks for the apps itself.
        store.update(cx, |store, cx| store.sign_in_for_test("alex", cx));
        client.update(cx, |client, cx| {
            client.set_network_for_test(status(false), cx)
        });
    });
    let (_, cx) = open(Section::Sharing, 1100., cx);
    let sets = || {
        requests
            .borrow()
            .iter()
            .filter_map(|request| match request {
                NetworkRequest::Set(settings) => Some(settings.connected_apps),
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    click("sharing-connected-apps", cx);
    assert!(sets().is_empty(), "greyed while Cloud Relay is off");
    client.update(cx, |client, cx| {
        client.set_network_for_test(status(true), cx)
    });
    cx.run_until_parked();
    click("sharing-connected-apps", cx);
    assert_eq!(sets(), [false]);
}

/// What an app did shows in Activity under its name, and leads to the thread it did it to.
#[gpui::test]
fn activity_leads_to_the_thread_an_app_started(cx: &mut TestAppContext) {
    cx.update(|cx| {
        let client = client(cx);
        client.update(cx, |client, _| {
            client.answer_for_test(|request| {
                let Request::Activity { .. } = request else {
                    return None;
                };
                let did = |id, thread| Activity {
                    id,
                    at: SystemTime::now(),
                    thread_id: thread,
                    app: Some("Codex".into()),
                    thread_title: String::new(),
                    agent: String::new(),
                    tool: "agentz_agentz_thread_launch_many".into(),
                    summary: format!("Started {A_THREAD}"),
                    allowed: false,
                    machine: "test-host".into(),
                    place: None,
                };
                Some(Response::Activity(vec![
                    did(1, Some(ThreadId(10))),
                    // Deleted since.
                    did(2, Some(ThreadId(11))),
                    did(3, None),
                ]))
            });
        });
        let projects = client.read(cx).projects().clone();
        projects.update(cx, |store, cx| {
            store.set_snapshot(
                ProjectsSnapshot {
                    projects: vec![Project {
                        share_project_skills: false,
                        kept_off_skills: Vec::new(),
                        id: ProjectId(1),
                        path: "/tmp/shop".into(),
                        custom_name: None,
                        icon: None,
                        workspaces: Vec::new(),
                        repository: None,
                    }],
                    threads: vec![
                        serde_json::from_value(serde_json::json!({
                            "id": 10, "project_id": 1, "title": "Fix the login"
                        }))
                        .expect("a thread"),
                    ],
                    ..Default::default()
                },
                cx,
            )
        });
    });
    let (page, cx) = open(Section::Activity, 1100., cx);
    assert!(cx.debug_bounds("activity-local-3").is_some());
    assert!(cx.debug_bounds("activity-thread-local-2").is_none());
    assert!(cx.debug_bounds("activity-thread-local-3").is_none());
    let opened = Rc::new(std::cell::Cell::new(None));
    cx.update(|_, cx| {
        let opened = opened.clone();
        cx.subscribe(&page, move |_, event, _| {
            if let SettingsPageEvent::OpenThread(thread) = event {
                opened.set(Some(thread.thread));
            }
        })
        .detach();
    });
    click("activity-thread-local-1", cx);
    assert_eq!(opened.get(), Some(ThreadId(10)));
}
