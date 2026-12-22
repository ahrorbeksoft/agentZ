//! Headless GPUI tests for a narrow native window keeping its desktop chrome.

use gpui::{Modifiers, Pixels, TestAppContext, VisualTestContext, size};

use super::mobile_tests::init_shell_with_thread;
use super::*;
use crate::OpenSettings;

fn scope_long_project(cx: &mut TestAppContext) {
    cx.update(|cx| {
        let client = Machines::global(cx).read(cx).clients()[0].clone();
        let project_store = client.read(cx).projects().clone();
        project_store.update(cx, |store, cx| {
            store.set_snapshot(
                projects::ProjectsSnapshot {
                    projects: vec![projects::Project {
                        share_project_skills: false,
                        kept_off_skills: Vec::new(),
                        id: projects::ProjectId(1),
                        path: "/tmp/demo".into(),
                        custom_name: Some(
                            "a-project-name-long-enough-to-overflow-the-title-bar".into(),
                        ),
                        icon: None,
                        workspaces: Vec::new(),
                        repository: None,
                    }],
                    threads: vec![
                        serde_json::from_value(serde_json::json!({
                            "id": 10,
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
        Machines::set_scope(
            Scope::Group(crate::machines::GroupKey::of_project(ProjectKey {
                machine: MachineId::Local,
                project: projects::ProjectId(1),
            })),
            cx,
        );
    });
}

fn assert_title_bar_fits(cx: &mut VisualTestContext, width: Pixels) {
    let title_bar = cx.debug_bounds("title-bar").expect("the desktop title bar");
    assert_eq!(title_bar.size.width, width);
    assert_eq!(title_bar.top(), px(0.));
    assert!(cx.debug_bounds("toggle-sidebar").is_some());
    assert!(cx.debug_bounds("mobile-two-row-header").is_none());
    assert!(cx.debug_bounds("mobile-home").is_none());
    let tabs = cx
        .debug_bounds("layout-mode-switch")
        .expect("the mode switch");
    assert!(
        tabs.right() <= width,
        "tabs right {} past width {width:?}",
        tabs.right()
    );
    if let Some(account) = cx.debug_bounds("title-bar-account-signin") {
        assert!(
            account.right() <= width,
            "account right {} past width {width:?}",
            account.right()
        );
    }
    if let Some(switcher) = cx.debug_bounds("project-switcher") {
        assert!(
            switcher.right() <= tabs.left(),
            "the project switcher overlaps the view tabs: {switcher:?} {tabs:?}"
        );
    }
}

#[gpui::test]
fn desktop_window_keeps_its_title_bar_at_480(cx: &mut TestAppContext) {
    let _desktop = crate::responsive::desktop_chrome_for_test();
    let key = init_shell_with_thread(cx);
    let (shell, cx) = cx.add_window_view(|window, cx| Shell::new(window, cx));
    cx.simulate_window_resize(cx.window_handle(), size(px(480.), px(800.)));
    cx.run_until_parked();

    assert_title_bar_fits(cx, px(480.));
    shell.update_in(cx, |shell, window, cx| {
        shell.open_thread(key, window, cx);
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("mobile-thread-header").is_none());
    assert_title_bar_fits(cx, px(480.));
}

#[gpui::test]
fn the_title_bar_fits_the_minimum_and_tablet_widths(cx: &mut TestAppContext) {
    let _desktop = crate::responsive::desktop_chrome_for_test();
    let _key = init_shell_with_thread(cx);
    scope_long_project(cx);
    let (_shell, cx) = cx.add_window_view(|window, cx| Shell::new(window, cx));
    for (width, height) in [
        (px(360.), px(240.)),
        (px(640.), px(800.)),
        (px(800.), px(800.)),
    ] {
        cx.simulate_window_resize(cx.window_handle(), size(width, height));
        cx.run_until_parked();
        assert_title_bar_fits(cx, width);
    }
}

#[gpui::test]
fn narrow_desktop_sidebar_is_a_drawer(cx: &mut TestAppContext) {
    let _desktop = crate::responsive::desktop_chrome_for_test();
    let key = init_shell_with_thread(cx);
    let (shell, cx) = cx.add_window_view(|window, cx| Shell::new(window, cx));
    cx.simulate_window_resize(cx.window_handle(), size(px(480.), px(800.)));
    cx.run_until_parked();
    let hidden_before = cx.update(|_, cx| crate::app_settings::is_sidebar_hidden(cx));
    assert!(cx.debug_bounds("sidebar-drawer").is_none());

    let toggle = cx
        .debug_bounds("toggle-sidebar")
        .expect("the title bar's sidebar toggle");
    cx.simulate_click(toggle.center(), Modifiers::none());
    cx.run_until_parked();
    let drawer = cx
        .debug_bounds("sidebar-drawer")
        .expect("the sidebar drawer");
    assert_eq!(drawer.left(), px(0.));
    assert_eq!(drawer.top(), title_bar::TITLE_BAR_HEIGHT);
    assert_eq!(drawer.size.width, crate::sidebar::SIDEBAR_WIDTH);
    assert_eq!(
        hidden_before,
        cx.update(|_, cx| crate::app_settings::is_sidebar_hidden(cx)),
        "the drawer doesn't change the stored inline-sidebar setting"
    );

    cx.simulate_click(gpui::point(px(470.), px(120.)), Modifiers::none());
    cx.run_until_parked();
    assert!(cx.debug_bounds("sidebar-drawer").is_none());

    let toggle = cx
        .debug_bounds("toggle-sidebar")
        .expect("the title bar's sidebar toggle");
    cx.simulate_click(toggle.center(), Modifiers::none());
    cx.run_until_parked();
    assert!(cx.debug_bounds("sidebar-drawer").is_some());
    shell.update_in(cx, |shell, window, cx| {
        shell.open_thread(key, window, cx);
    });
    cx.run_until_parked();
    assert!(
        cx.debug_bounds("sidebar-drawer").is_none(),
        "opening a thread closes the drawer"
    );

    cx.simulate_window_resize(cx.window_handle(), size(px(700.), px(900.)));
    cx.run_until_parked();
    assert!(cx.debug_bounds("tablet-sidebar-toggle").is_none());
    let toggle = cx
        .debug_bounds("toggle-sidebar")
        .expect("the title bar's sidebar toggle");
    cx.simulate_click(toggle.center(), Modifiers::none());
    cx.run_until_parked();
    assert!(cx.debug_bounds("sidebar-drawer").is_some());
}

#[gpui::test]
fn narrow_desktop_settings_sit_under_the_title_bar(cx: &mut TestAppContext) {
    let _desktop = crate::responsive::desktop_chrome_for_test();
    let _key = init_shell_with_thread(cx);
    let (shell, cx) = cx.add_window_view(|window, cx| Shell::new(window, cx));
    cx.simulate_window_resize(cx.window_handle(), size(px(480.), px(800.)));
    cx.run_until_parked();

    shell.update_in(cx, |shell, window, cx| {
        shell.open_settings(&OpenSettings, window, cx);
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("title-bar").is_some());
    assert!(cx.debug_bounds("mobile-settings-root-header").is_some());
    let sheet = cx
        .debug_bounds("settings-sheet")
        .expect("the settings sheet");
    assert_eq!(sheet.top(), title_bar::TITLE_BAR_HEIGHT);
    assert_eq!(sheet.size.width, px(480.));
}

#[gpui::test]
fn narrow_desktop_workspaces_sidebar_is_a_drawer(cx: &mut TestAppContext) {
    let _desktop = crate::responsive::desktop_chrome_for_test();
    let _key = init_shell_with_thread(cx);
    let (shell, cx) = cx.add_window_view(|window, cx| Shell::new(window, cx));
    cx.simulate_window_resize(cx.window_handle(), size(px(480.), px(800.)));
    cx.run_until_parked();
    shell.update_in(cx, |shell, window, cx| {
        shell.set_view(MainView::Workspaces, window, cx);
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("workspaces-sidebar-drawer").is_none());

    let toggle = cx
        .debug_bounds("toggle-sidebar")
        .expect("the title bar's sidebar toggle");
    cx.simulate_click(toggle.center(), Modifiers::none());
    cx.run_until_parked();
    assert!(cx.debug_bounds("workspaces-sidebar-drawer").is_some());
    cx.simulate_click(gpui::point(px(470.), px(120.)), Modifiers::none());
    cx.run_until_parked();
    assert!(cx.debug_bounds("workspaces-sidebar-drawer").is_none());
}

#[gpui::test]
fn narrow_desktop_changes_take_the_threads_place(cx: &mut TestAppContext) {
    let _desktop = crate::responsive::desktop_chrome_for_test();
    let key = init_shell_with_thread(cx);
    let (shell, cx) = cx.add_window_view(|window, cx| Shell::new(window, cx));
    cx.simulate_window_resize(cx.window_handle(), size(px(480.), px(800.)));
    shell.update_in(cx, |shell, window, cx| {
        shell.open_thread(key, window, cx);
        shell.toggle_diff(&crate::ToggleDiff, window, cx);
    });
    cx.run_until_parked();

    let panel = cx.debug_bounds("tabbed-panel").expect("the changes panel");
    assert_eq!(panel.left(), px(0.));
    assert_eq!(panel.size.width, px(480.));
    assert!(cx.debug_bounds("tabbed-panel-resize-edge").is_none());
    assert!(
        cx.debug_bounds("panel-full-screen-1").is_none(),
        "full screen is the only layout the window leaves, so the button is meaningless"
    );
}
