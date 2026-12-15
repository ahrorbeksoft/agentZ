//! Settings as a sheet over the window: what opens it, what closes it (×, Escape, a click on
//! the dimmed app), and the focus it gives back.

use std::time::Duration;

use agentz_protocol::spaces::SpacesSnapshot;
use gpui::{Modifiers, TestAppContext, VisualTestContext, point};
use projects::{Project, ProjectId, ProjectsSnapshot, ThreadId};

use super::*;
use crate::server_client::ServerClient;

/// A shell with a terminal thread open and focused, which holds the focus Settings gives back.
pub(super) fn shell_with_a_terminal(
    cx: &mut TestAppContext,
) -> (Entity<Shell>, &mut VisualTestContext) {
    cx.update(|cx| {
        crate::init_for_test(cx);
        let client = ServerClient::new_for_test(
            MachineId::Local,
            "This Mac".into(),
            SpacesSnapshot::default(),
            cx,
        );
        let terminal: projects::Thread = serde_json::from_value(serde_json::json!({
            "id": 6,
            "project_id": 1,
            "title": "demo shell",
            "terminal": {},
        }))
        .expect("a terminal thread");
        client.read(cx).projects().clone().update(cx, |store, cx| {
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
                    threads: vec![terminal],
                    ..Default::default()
                },
                cx,
            )
        });
        crate::machines::init_for_test(vec![client], cx);
        crate::sidebar::init(cx);
        crate::settings_page::init(cx);
    });
    let (shell, cx) = cx.add_window_view(|window, cx| Shell::new(window, cx));
    shell.update_in(cx, |shell, window, cx| {
        shell.open_thread(
            ThreadKey {
                machine: MachineId::Local,
                thread: ThreadId(6),
            },
            window,
            cx,
        )
    });
    cx.run_until_parked();
    assert!(terminal_is_focused(&shell, cx));
    (shell, cx)
}

pub(super) fn terminal_is_focused(shell: &Entity<Shell>, cx: &mut VisualTestContext) -> bool {
    shell.update_in(cx, |shell, window, cx| {
        let view = shell
            .active_thread
            .and_then(|thread| shell.open_threads.get(&thread))
            .map(|open_thread| open_thread.view.clone());
        let Some(view) = view else {
            return false;
        };
        view.focus_handle(cx).is_focused(window)
    })
}

fn is_open(shell: &Entity<Shell>, cx: &mut VisualTestContext) -> bool {
    shell.read_with(cx, |shell, _| shell.settings_page.is_some())
}

/// Cmd-, opens a sheet over the window but its title bar, 24 px in from its edges, over the sidebar and the thread,
/// which stay drawn behind it, with focus in its search; Escape closes it and gives the
/// terminal its focus back.
#[gpui::test]
fn settings_open_as_a_sheet_over_the_window(cx: &mut TestAppContext) {
    let (shell, cx) = shell_with_a_terminal(cx);

    cx.simulate_keystrokes("secondary-,");
    cx.run_until_parked();
    assert!(is_open(&shell, cx));
    let sheet = cx
        .debug_bounds("settings-sheet")
        .expect("the sheet is drawn");
    let backdrop = cx
        .debug_bounds("settings-backdrop")
        .expect("the window is dimmed");
    super::sheets_tests::assert_fills_the_window(sheet, backdrop);
    assert!(backdrop.top() >= super::title_bar::TITLE_BAR_HEIGHT);
    let dim = cx
        .debug_bounds("sheet-title-bar-dim")
        .expect("the title bar is dimmed");
    let width = cx.update(|window, _| window.viewport_size().width);
    assert_eq!(dim.origin, gpui::point(px(0.), px(0.)));
    assert_eq!(dim.size.width, width);
    assert_eq!(dim.size.height, super::title_bar::TITLE_BAR_HEIGHT);
    assert!(cx.debug_bounds("sidebar-search").is_some());
    assert!(cx.debug_bounds("settings-nav-general").is_some());
    shell.update_in(cx, |shell, window, cx| {
        let (page, _) = shell.settings_page.as_ref().expect("Settings is open");
        assert!(page.read(cx).search_focus_handle(cx).is_focused(window));
    });

    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert!(!is_open(&shell, cx));
    assert!(cx.debug_bounds("settings-sheet").is_none());
    assert!(cx.debug_bounds("sheet-title-bar-dim").is_none());
    assert!(terminal_is_focused(&shell, cx));
}

/// A tooltip already waiting when Settings opens never shows over the sheet.
#[gpui::test]
fn a_waiting_tooltip_does_not_open_over_the_sheet(cx: &mut TestAppContext) {
    let (_shell, cx) = shell_with_a_terminal(cx);
    let settings = cx
        .debug_bounds("sidebar-foot-settings")
        .expect("the sidebar's Settings button");
    cx.simulate_mouse_move(settings.center(), None, Modifiers::none());
    cx.simulate_click(settings.center(), Modifiers::none());
    cx.executor().advance_clock(Duration::from_secs(1));
    cx.run_until_parked();
    assert!(cx.debug_bounds("settings-sheet").is_some());
    assert!(cx.debug_bounds("tooltip-Settings").is_none());
}

/// A click inside the sheet keeps it; one on the dimmed app around it, or on ×, closes it.
#[gpui::test]
fn the_close_button_and_a_click_outside_close_settings(cx: &mut TestAppContext) {
    let (shell, cx) = shell_with_a_terminal(cx);
    let open = |cx: &mut VisualTestContext| {
        shell.update_in(cx, |shell, window, cx| {
            shell.open_settings(&OpenSettings, window, cx)
        });
        cx.run_until_parked();
    };

    open(cx);
    let sheet = cx
        .debug_bounds("settings-sheet")
        .expect("the sheet is drawn");
    cx.simulate_click(sheet.center(), Modifiers::none());
    cx.run_until_parked();
    assert!(is_open(&shell, cx));

    let backdrop = cx
        .debug_bounds("settings-backdrop")
        .expect("the window is dimmed");
    cx.simulate_click(
        point(backdrop.left() + px(4.), backdrop.bottom() - px(4.)),
        Modifiers::none(),
    );
    cx.run_until_parked();
    assert!(!is_open(&shell, cx));
    assert!(terminal_is_focused(&shell, cx));

    open(cx);
    let close = cx.debug_bounds("close-settings").expect("the sheet has ×");
    assert!(sheet.contains(&close.center()));
    cx.simulate_click(close.center(), Modifiers::none());
    cx.run_until_parked();
    assert!(!is_open(&shell, cx));
    assert!(terminal_is_focused(&shell, cx));
}

/// What opens Settings at a section opens the sheet there, and opening it again while it's
/// open keeps the focus it gives back.
#[gpui::test]
fn links_to_a_section_open_the_sheet_there(cx: &mut TestAppContext) {
    let (shell, cx) = shell_with_a_terminal(cx);
    shell.update_in(cx, |shell, window, cx| {
        shell.open_machine_settings(window, cx)
    });
    cx.run_until_parked();
    assert!(is_open(&shell, cx));
    assert!(cx.debug_bounds("settings-sheet").is_some());
    let page_title = |cx: &mut VisualTestContext| {
        shell.read_with(cx, |shell, cx| {
            let (page, _) = shell.settings_page.as_ref().expect("Settings is open");
            page.read(cx).shown_page_title(cx)
        })
    };
    assert_eq!(page_title(cx), "Machines");

    shell.update_in(cx, |shell, window, cx| {
        shell.open_agent_settings(window, cx)
    });
    cx.run_until_parked();
    assert_eq!(page_title(cx), "Agents");

    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert!(!is_open(&shell, cx));
    assert!(terminal_is_focused(&shell, cx));
}
