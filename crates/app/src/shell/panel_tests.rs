//! Tests of the panels' widths (`design/panels`, topics 3 to 5): the sidebar's and Changes'
//! edges, double-clicks that put them back, shrinking before hiding, widths kept per thread
//! or shared, and Reset Layout.
pub(super) mod support;

use gpui::{Modifiers, MouseButton, TestAppContext, VisualTestContext, point};
use projects::{ProjectsSnapshot, ThreadId};

use super::modal_tests::demo_project;
use super::*;
use crate::ToggleDiff;
use crate::panel_layouts::{DEFAULT_SIDEBAR_WIDTH, MIN_SIDEBAR_WIDTH};
use crate::server_client::ServerClient;
use crate::tabbed_panel::PanelState;

/// Half of what the sidebar and the thread panel leave in [`open_shell`]'s window, as
/// [`width`] rounds it.
const DIFF_PANEL_WIDTH: Pixels = px(716.);

pub(super) fn open_shell(cx: &mut TestAppContext) -> (Entity<Shell>, &mut VisualTestContext) {
    cx.update(|cx| {
        crate::init_for_test(cx);
        let client = ServerClient::new_for_test(MachineId::Local, "This Mac".into(), cx);
        client.update(cx, |client, cx| client.set_online_for_test(cx));
        let projects = client.read(cx).projects().clone();
        let thread = |id: u64, title: &str| -> projects::Thread {
            serde_json::from_value(serde_json::json!({
                "id": id,
                "project_id": 1,
                "title": title,
                "agent_id": "mock",
            }))
            .expect("a thread")
        };
        projects.update(cx, |store, cx| {
            store.set_snapshot(
                ProjectsSnapshot {
                    projects: vec![demo_project(1, "/tmp/demo")],
                    threads: vec![thread(5, "Fix the login"), thread(6, "Add a test")],
                    ..Default::default()
                },
                cx,
            )
        });
        crate::machines::init_for_test(vec![client], cx);
        crate::sidebar::init(cx);
    });
    let (shell, cx) = cx.add_window_view(|window, cx| Shell::new(window, cx));
    // Room for the sidebar, Changes dragged wider, the conversation and the thread panel.
    cx.simulate_resize(gpui::size(px(2002.), px(800.)));
    (shell, cx)
}

pub(super) fn open(shell: &Entity<Shell>, thread: u64, cx: &mut VisualTestContext) {
    shell.update_in(cx, |shell, window, cx| {
        let key = ThreadKey {
            machine: MachineId::Local,
            thread: ThreadId(thread),
        };
        shell.open_thread(key, window, cx);
        window.focus(&shell.focus_handle, cx);
    });
    cx.run_until_parked();
}

/// Opens the thread with the side panel open and nothing in it yet: what's opened next is
/// beside the thread.
pub(super) fn open_beside(shell: &Entity<Shell>, thread: u64, cx: &mut VisualTestContext) {
    open(shell, thread, cx);
    set_panel(shell, PanelState::Open, cx);
}

pub(super) fn set_panel(shell: &Entity<Shell>, state: PanelState, cx: &mut VisualTestContext) {
    shell.update(cx, |shell, cx| shell.set_panel_state(state, cx));
    cx.run_until_parked();
}

/// The element's width, to the nearest 2 px: a drag lands within a pixel of the pointer.
pub(super) fn width(selector: &'static str, cx: &mut VisualTestContext) -> Option<Pixels> {
    cx.debug_bounds(selector)
        .map(|bounds| px((f32::from(bounds.size.width) / 2.).round() * 2.))
}

/// Drags the edge `by` px to the right.
pub(super) fn drag(edge: &'static str, by: f32, cx: &mut VisualTestContext) {
    let edge = cx
        .debug_bounds(edge)
        .unwrap_or_else(|| panic!("{edge} drags"));
    let none = Modifiers::none();
    cx.simulate_mouse_down(edge.center(), MouseButton::Left, none);
    // The first move picks the edge up; the next ones move it.
    let picked_up = edge.center() + point(px(by.signum() * 2.), px(0.));
    cx.simulate_mouse_move(picked_up, MouseButton::Left, none);
    let dragged = edge.center() + point(px(by), px(0.));
    cx.simulate_mouse_move(dragged, MouseButton::Left, none);
    cx.simulate_mouse_move(dragged, MouseButton::Left, none);
    cx.simulate_mouse_up(dragged, MouseButton::Left, none);
    cx.run_until_parked();
}

pub(super) fn double_click(edge: &'static str, cx: &mut VisualTestContext) {
    let edge = cx
        .debug_bounds(edge)
        .unwrap_or_else(|| panic!("{edge} is shown"));
    cx.simulate_event(gpui::MouseDownEvent {
        button: MouseButton::Left,
        position: edge.center(),
        modifiers: Modifiers::none(),
        click_count: 2,
        first_mouse: false,
    });
    cx.simulate_event(gpui::MouseUpEvent {
        button: MouseButton::Left,
        position: edge.center(),
        modifiers: Modifiers::none(),
        click_count: 2,
    });
    cx.run_until_parked();
}

/// The sidebar's edge drags its width, never under its minimum, and a double-click puts it
/// back.
#[gpui::test]
fn the_sidebar_edge_drags_and_double_clicks_back(cx: &mut TestAppContext) {
    let (shell, cx) = open_shell(cx);
    open(&shell, 5, cx);
    assert_eq!(width("sidebar", cx), Some(DEFAULT_SIDEBAR_WIDTH));
    drag("sidebar-resize-edge", 60., cx);
    assert_eq!(width("sidebar", cx), Some(DEFAULT_SIDEBAR_WIDTH + px(60.)));
    drag("sidebar-resize-edge", -400., cx);
    assert_eq!(width("sidebar", cx), Some(MIN_SIDEBAR_WIDTH));
    double_click("sidebar-resize-edge", cx);
    assert_eq!(width("sidebar", cx), Some(DEFAULT_SIDEBAR_WIDTH));
}

/// A narrower window shrinks Changes toward its 360 px before the sidebar gives anything, and
/// both grow back to the widths set.
#[gpui::test]
fn changes_shrinks_before_the_sidebar(cx: &mut TestAppContext) {
    let (shell, cx) = open_shell(cx);
    open_beside(&shell, 5, cx);
    cx.dispatch_action(ToggleDiff);
    cx.run_until_parked();
    assert_eq!(width("tabbed-panel", cx), Some(DIFF_PANEL_WIDTH));
    drag("tabbed-panel-resize-edge", -100., cx);
    let set = DIFF_PANEL_WIDTH + px(100.);
    assert_eq!(width("tabbed-panel", cx), Some(set));
    // Changes gives 100 px first. The conversation keeps 560 px beside the thread panel's 280.
    let wide = DEFAULT_SIDEBAR_WIDTH + set + px(560. + 280.);
    cx.simulate_resize(gpui::size(wide - px(100.), px(800.)));
    cx.run_until_parked();
    assert_eq!(width("tabbed-panel", cx), Some(set - px(100.)));
    assert_eq!(width("sidebar", cx), Some(DEFAULT_SIDEBAR_WIDTH));
    cx.simulate_resize(gpui::size(wide + px(200.), px(800.)));
    cx.run_until_parked();
    assert_eq!(width("tabbed-panel", cx), Some(set));
}

/// Changes' width is each thread's own by default, and with Panel widths' "The same for every
/// thread" one width shows everywhere. A double-click on its edge puts it back.
#[gpui::test]
fn changes_widths_are_per_thread_or_shared(cx: &mut TestAppContext) {
    let (shell, cx) = open_shell(cx);
    open_beside(&shell, 5, cx);
    cx.dispatch_action(ToggleDiff);
    cx.run_until_parked();
    drag("tabbed-panel-resize-edge", -100., cx);
    assert_eq!(width("tabbed-panel", cx), Some(DIFF_PANEL_WIDTH + px(100.)));

    open(&shell, 6, cx);
    assert_eq!(width("tabbed-panel", cx), Some(DIFF_PANEL_WIDTH));

    cx.update(|_, cx| {
        AppSettingsStore::global(cx).update(cx, |store, cx| {
            store.update(
                |settings| settings.panel_widths = crate::app_settings::PanelWidths::Shared,
                cx,
            )
        })
    });
    cx.run_until_parked();
    drag("tabbed-panel-resize-edge", -40., cx);
    assert_eq!(width("tabbed-panel", cx), Some(DIFF_PANEL_WIDTH + px(40.)));
    open(&shell, 5, cx);
    assert_eq!(width("tabbed-panel", cx), Some(DIFF_PANEL_WIDTH + px(40.)));

    double_click("tabbed-panel-resize-edge", cx);
    assert_eq!(width("tabbed-panel", cx), Some(DIFF_PANEL_WIDTH));
}

/// View › Reset Layout puts every width dragged back to its default.
#[gpui::test]
fn reset_layout_puts_every_width_back(cx: &mut TestAppContext) {
    let (shell, cx) = open_shell(cx);
    open_beside(&shell, 5, cx);
    cx.dispatch_action(ToggleDiff);
    cx.run_until_parked();
    drag("sidebar-resize-edge", 60., cx);
    drag("tabbed-panel-resize-edge", -100., cx);
    assert_eq!(width("sidebar", cx), Some(DEFAULT_SIDEBAR_WIDTH + px(60.)));
    cx.dispatch_action(crate::ResetLayout);
    cx.run_until_parked();
    assert_eq!(width("sidebar", cx), Some(DEFAULT_SIDEBAR_WIDTH));
    assert_eq!(width("tabbed-panel", cx), Some(DIFF_PANEL_WIDTH));
}

/// Once a machine's threads are there, what was kept for its deleted ones goes. An archived
/// thread keeps its widths, and so does one of a machine that hasn't answered.
#[gpui::test]
fn a_deleted_threads_widths_go_once_its_machine_answers(cx: &mut TestAppContext) {
    use super::draft_tests::{demo_snapshot, init_for_drafts};
    use crate::panel_layouts::ThreadPanel;

    let (store, _) = init_for_drafts(cx);
    let key = |machine, id| ThreadKey {
        machine,
        thread: ThreadId(id),
    };
    let archived = key(MachineId::Local, 5);
    let deleted = key(MachineId::Local, 7);
    let elsewhere = key(MachineId::Remote(1), 7);
    cx.update(|cx| {
        for thread in [archived, deleted, elsewhere] {
            PanelLayouts::set_width(thread, ThreadPanel::Tabbed, Some(px(500.)), cx);
        }
    });
    let (_shell, cx) = cx.add_window_view(|window, cx| Shell::new(window, cx));
    cx.run_until_parked();
    let kept = |thread, cx: &mut VisualTestContext| {
        cx.update(|_, cx| PanelLayouts::width(thread, ThreadPanel::Tabbed, cx))
    };
    assert_eq!(kept(deleted, cx), Some(px(500.)));

    store.update(cx, |store, cx| {
        store.set_snapshot(demo_snapshot(&[7], &[5]), cx)
    });
    cx.run_until_parked();
    assert_eq!(kept(archived, cx), Some(px(500.)));
    assert_eq!(kept(deleted, cx), None);
    assert_eq!(kept(elsewhere, cx), Some(px(500.)));
}
