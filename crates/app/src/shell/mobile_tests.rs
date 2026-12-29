//! Headless GPUI tests for the adaptive mobile view (`design/mobile-view`).
use gpui::{Modifiers, TestAppContext, size};
use projects::{Project, ProjectId, ProjectsSnapshot, ThreadId};

use super::*;
use crate::OpenSettings;
use crate::server_client::ServerClient;

pub(super) fn init_shell_with_thread(cx: &mut TestAppContext) -> ThreadKey {
    let thread_id = ThreadId(10);
    cx.update(|cx| {
        crate::init_for_test(cx);
        let client = ServerClient::new_for_test(MachineId::Local, "This Mac".into(), cx);
        client.update(cx, |client, cx| client.set_online_for_test(cx));
        let projects = client.read(cx).projects().clone();
        projects.update(cx, |store, cx| {
            store.set_snapshot(
                ProjectsSnapshot {
                    projects: vec![Project {
                        share_project_skills: false,
                        kept_off_skills: Vec::new(),
                        id: ProjectId(1),
                        path: "/tmp/demo".into(),
                        custom_name: None,
                        icon: None,
                        workspaces: Vec::new(),
                        repository: None,
                    }],
                    threads: vec![
                        serde_json::from_value(serde_json::json!({
                            "id": thread_id.0,
                            "project_id": 1,
                            "title": "Fix mobile layout"
                        }))
                        .expect("test thread"),
                    ],
                    ..Default::default()
                },
                cx,
            );
        });
        crate::machines::init_for_test(vec![client], cx);
        crate::sidebar::init(cx);
        crate::new_thread_modal::init(cx);
    });
    ThreadKey {
        machine: MachineId::Local,
        thread: thread_id,
    }
}

#[gpui::test]
fn phone_viewport_shows_mobile_home_pushes_thread_and_returns(cx: &mut TestAppContext) {
    let key = init_shell_with_thread(cx);
    let (shell, cx) = cx.add_window_view(|window, cx| Shell::new(window, cx));
    cx.simulate_window_resize(cx.window_handle(), size(px(390.), px(844.)));
    cx.run_until_parked();

    // Home screen: the mobile header + Needs you/Working/Recent list; no desktop sidebar.
    assert!(cx.debug_bounds("mobile-home-header").is_some());
    assert!(cx.debug_bounds("mobile-home").is_some());
    assert!(cx.debug_bounds("mobile-thread-header").is_none());

    // Opening a thread pushes the single-pane thread header with Back button.
    shell.update_in(cx, |shell, window, cx| {
        shell.open_thread(key, window, cx);
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("mobile-thread-header").is_some());
    let back_bounds = cx
        .debug_bounds("mobile-back-button")
        .expect("mobile back button visible in pushed thread");
    assert!(cx.debug_bounds("mobile-home").is_none());

    // Clicking Back pops back to the mobile home list.
    cx.simulate_click(back_bounds.center(), Modifiers::none());
    cx.run_until_parked();
    assert!(cx.debug_bounds("mobile-home").is_some());
    assert!(cx.debug_bounds("mobile-thread-header").is_none());
}

#[gpui::test]
fn phone_settings_opens_root_list_and_pushes_section_page(cx: &mut TestAppContext) {
    let _ = init_shell_with_thread(cx);
    let (shell, cx) = cx.add_window_view(|window, cx| Shell::new(window, cx));
    cx.simulate_window_resize(cx.window_handle(), size(px(390.), px(844.)));
    cx.run_until_parked();

    shell.update_in(cx, |shell, window, cx| {
        shell.open_settings(&OpenSettings, window, cx);
    });
    cx.run_until_parked();

    // Phone Settings opens on the root nav list, not the detail pane.
    assert!(cx.debug_bounds("mobile-settings-root-header").is_some());
    assert!(cx.debug_bounds("mobile-settings-back").is_none());

    // Tapping a section pushes the detail view with a Back to Settings button.
    let account_row = cx
        .debug_bounds("settings-nav-account")
        .expect("Account row visible in phone settings nav");
    cx.simulate_click(account_row.center(), Modifiers::none());
    cx.run_until_parked();
    let back = cx
        .debug_bounds("mobile-settings-back")
        .expect("Settings back button visible on pushed page");
    assert!(cx.debug_bounds("mobile-settings-root-header").is_none());

    // Tapping Back returns to the root nav list.
    cx.simulate_click(back.center(), Modifiers::none());
    cx.run_until_parked();
    assert!(cx.debug_bounds("mobile-settings-root-header").is_some());
}

#[gpui::test]
fn phone_settings_shows_the_account_card_with_an_account_store(cx: &mut TestAppContext) {
    let _ = init_shell_with_thread(cx);
    cx.update(|cx| {
        let http = http_client::FakeHttpClient::create(|_| async {
            Ok(http_client::Response::builder()
                .status(404)
                .body(http_client::AsyncBody::empty())?)
        });
        crate::user_account::init_with_client(
            crate::user_account::AccountApi::with_base_url(http, "https://agent.1lc.uz"),
            cx,
        );
    });
    let (shell, cx) = cx.add_window_view(|window, cx| Shell::new(window, cx));
    cx.simulate_window_resize(cx.window_handle(), size(px(390.), px(844.)));
    cx.run_until_parked();
    shell.update_in(cx, |shell, window, cx| {
        shell.open_settings(&OpenSettings, window, cx);
    });
    cx.run_until_parked();

    assert!(cx.debug_bounds("settings-account-card").is_some());
    let account = cx
        .debug_bounds("settings-nav-account")
        .expect("the account card keeps the Account row's selector");
    cx.simulate_click(account.center(), Modifiers::none());
    cx.run_until_parked();
    assert!(cx.debug_bounds("mobile-settings-back").is_some());
}

#[gpui::test]
fn desktop_viewport_keeps_desktop_header_and_layout(cx: &mut TestAppContext) {
    let _ = init_shell_with_thread(cx);
    let (_shell, cx) = cx.add_window_view(|window, cx| Shell::new(window, cx));
    cx.simulate_window_resize(cx.window_handle(), size(px(1280.), px(800.)));
    cx.run_until_parked();

    assert!(cx.debug_bounds("mobile-home-header").is_none());
    assert!(cx.debug_bounds("mobile-home").is_none());
}

/// Terminals in no project are listed without one, in place of Welcome.
#[gpui::test]
fn phone_lists_terminals_without_a_project(cx: &mut TestAppContext) {
    init_shell_with_thread(cx);
    let (_, cx) = cx.add_window_view(|window, cx| Shell::new(window, cx));
    cx.simulate_window_resize(cx.window_handle(), size(px(390.), px(844.)));
    let show = |threads: Vec<projects::Thread>, cx: &mut gpui::VisualTestContext| {
        cx.update(|_, cx| {
            let client = Machines::local(cx);
            let projects = client.read(cx).projects().clone();
            projects.update(cx, |store, cx| {
                store.set_snapshot(
                    ProjectsSnapshot {
                        threads,
                        ..Default::default()
                    },
                    cx,
                )
            });
        });
        cx.run_until_parked();
    };
    show(Vec::new(), cx);
    assert!(cx.debug_bounds("welcome-Add Project…").is_some());

    let shell = serde_json::from_value(serde_json::json!({
        "id": 11,
        "project_id": ProjectId::WORKSPACES,
        "title": "api",
        "workspace": "/srv/api",
        "terminal": {"command": null},
    }))
    .expect("a terminal thread");
    show(vec![shell], cx);
    assert!(cx.debug_bounds("phone-row-local-11").is_some());
    assert!(cx.debug_bounds("welcome-Add Project…").is_none());
}

/// The header's buttons take a finger anywhere on 44 px, and a long project name gives way to
/// them.
#[gpui::test]
fn phone_header_buttons_stay_in_the_window_at_touch_size(cx: &mut TestAppContext) {
    init_shell_with_thread(cx);
    super::narrow_tests::scope_long_project(cx);
    let (_shell, cx) = cx.add_window_view(|window, cx| Shell::new(window, cx));
    cx.simulate_window_resize(cx.window_handle(), size(px(390.), px(844.)));
    cx.run_until_parked();
    let bounds = |selector: &'static str, cx: &mut gpui::VisualTestContext| {
        cx.debug_bounds(selector)
            .unwrap_or_else(|| panic!("{selector} is shown"))
    };
    let switcher = bounds("mobile-project-switcher", cx);
    let usage = bounds("mobile-usage", cx);
    let settings = bounds("mobile-avatar", cx);
    let new = bounds("mobile-new-button", cx);
    for target in [switcher, usage, settings, new] {
        assert!(target.size.width >= px(44.) && target.size.height >= px(44.));
    }
    assert!(switcher.right() <= usage.left());
    assert!(usage.right() <= settings.left());
    assert!(settings.right() <= px(390.));
    // New Thread is at the page's end, where the thumb is.
    assert!(new.top() > px(700.) && new.bottom() <= px(844.) && new.right() <= px(390.));
}

/// Until its machine answers, the list says it's connecting, or that it can't be reached, in
/// place of Welcome, which is for someone with nothing.
#[gpui::test]
fn phone_waits_for_its_machine_before_welcome(cx: &mut TestAppContext) {
    let client = cx.update(|cx| {
        crate::init_for_test(cx);
        let client = ServerClient::new_for_test(MachineId::Local, "devbox".into(), cx);
        crate::machines::init_for_test(vec![client.clone()], cx);
        crate::sidebar::init(cx);
        client
    });
    let (_shell, cx) = cx.add_window_view(|window, cx| Shell::new(window, cx));
    cx.simulate_window_resize(cx.window_handle(), size(px(390.), px(844.)));
    cx.run_until_parked();
    assert!(cx.debug_bounds("mobile-home-waiting").is_some());
    assert!(cx.debug_bounds("mobile-home-retry").is_none());
    assert!(cx.debug_bounds("welcome-Add Project…").is_none());

    client.update(cx, |client, cx| {
        client.set_status_for_test(
            crate::server_client::MachineStatus::Reconnecting("connection refused".into()),
            cx,
        )
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("mobile-home-retry").is_some());
    assert!(cx.debug_bounds("welcome-Add Project…").is_none());

    let projects = client.read_with(cx, |client, _| client.projects().clone());
    projects.update(cx, |store, cx| {
        store.set_snapshot(ProjectsSnapshot::default(), cx)
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("welcome-Add Project…").is_some());
}

/// A tap beside an open menu closes it, and never opens the thread it landed on.
#[gpui::test]
fn a_tap_beside_an_open_menu_only_closes_it(cx: &mut TestAppContext) {
    init_shell_with_thread(cx);
    let (shell, cx) = cx.add_window_view(|window, cx| Shell::new(window, cx));
    cx.simulate_window_resize(cx.window_handle(), size(px(390.), px(844.)));
    cx.run_until_parked();
    let switcher = cx
        .debug_bounds("mobile-project-switcher")
        .expect("the header has the project switcher");
    let row = cx
        .debug_bounds("phone-row-local-10")
        .expect("the thread is listed");
    cx.simulate_click(switcher.center(), Modifiers::none());
    cx.run_until_parked();

    let beside = row.bottom_right() - gpui::point(px(12.), px(8.));
    cx.simulate_click(beside, Modifiers::none());
    cx.run_until_parked();
    assert!(shell.read_with(cx, |shell, _| shell.active_thread.is_none()));

    // The menu is gone, so the same tap now reaches the row.
    cx.simulate_click(beside, Modifiers::none());
    cx.run_until_parked();
    assert!(shell.read_with(cx, |shell, _| shell.active_thread.is_some()));
}
