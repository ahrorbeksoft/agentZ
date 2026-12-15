//! Headless GPUI tests for the adaptive mobile view (`design/mobile-view`).

use agentz_protocol::spaces::SpacesSnapshot;
use gpui::{Modifiers, TestAppContext, size};
use projects::{Project, ProjectId, ProjectsSnapshot, ThreadId};

use super::*;
use crate::OpenSettings;
use crate::server_client::ServerClient;

pub(super) fn init_shell_with_thread(cx: &mut TestAppContext) -> ThreadKey {
    let thread_id = ThreadId(10);
    cx.update(|cx| {
        crate::init_for_test(cx);
        let client = ServerClient::new_for_test(
            MachineId::Local,
            "This Mac".into(),
            SpacesSnapshot::default(),
            cx,
        );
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

    // Home screen: two-row mobile header + Needs you/Running/Recent list; no desktop sidebar.
    assert!(cx.debug_bounds("mobile-two-row-header").is_some());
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

    assert!(cx.debug_bounds("mobile-two-row-header").is_none());
    assert!(cx.debug_bounds("mobile-home").is_none());
}
