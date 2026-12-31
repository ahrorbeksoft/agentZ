//! A phone's sheets and menus as a finger works them (`design/phone`): dragged down by their top,
//! with what opens from them over them, and closed by Back.

use gpui::{
    Modifiers, ScrollDelta, ScrollEvent, ScrollSource, TestAppContext, TouchPhase,
    VisualTestContext, point, size,
};

use super::back_stack::{BackEntry, Layer};
use super::mobile_tests::init_shell_with_thread;
use super::*;
use crate::machines::Scope;
use crate::web_routes::Route;

fn phone_with_thread(cx: &mut TestAppContext) -> (gpui::Entity<Shell>, &mut VisualTestContext) {
    let key = init_shell_with_thread(cx);
    let (shell, cx) = cx.add_window_view(|window, cx| Shell::new(window, cx));
    cx.simulate_window_resize(cx.window_handle(), size(px(390.), px(844.)));
    cx.run_until_parked();
    shell.update_in(cx, |shell, window, cx| shell.open_thread(key, window, cx));
    cx.run_until_parked();
    (shell, cx)
}

fn tap(cx: &mut VisualTestContext, selector: &'static str) {
    let target = cx.debug_bounds(selector).expect(selector);
    cx.simulate_click(target.center(), Modifiers::none());
    cx.run_until_parked();
}

/// The sheet risen into its place.
fn settle(cx: &mut VisualTestContext) {
    cx.executor()
        .advance_clock(std::time::Duration::from_millis(300));
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();
}

/// A finger on the sheet's grabber going down by `deltas`, the page drawn after each: its
/// events keep the place it started at, as GPUI's do.
fn drag_grabber(cx: &mut VisualTestContext, deltas: &[f32]) {
    settle(cx);
    let start = cx.debug_bounds("sheet-grabber").expect("a sheet").center();
    let last = deltas.len() - 1;
    for (index, delta) in deltas.iter().enumerate() {
        // It rests before it lifts, so how far it went decides rather than a fling.
        if index == last {
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
        cx.simulate_event(ScrollEvent {
            position: start,
            delta: ScrollDelta::Pixels(point(px(0.), px(*delta))),
            touch_phase: match index {
                0 => TouchPhase::Started,
                _ if index == last => TouchPhase::Ended,
                _ => TouchPhase::Moved,
            },
            source: ScrollSource::Touch,
            modifiers: Modifiers::none(),
        });
        cx.run_until_parked();
    }
}

#[gpui::test]
fn a_threads_sheet_is_dragged_away_by_its_top(cx: &mut TestAppContext) {
    let (_shell, cx) = phone_with_thread(cx);
    tap(cx, "mobile-thread-menu");
    settle(cx);
    let place = cx.debug_bounds("phone-sheet").expect("the sheet").top();

    // Not far enough: it goes back to its place.
    drag_grabber(cx, &[5., 40., 40., 0.]);
    assert_eq!(cx.debug_bounds("phone-sheet").map(|b| b.top()), Some(place));

    drag_grabber(cx, &[5., 50., 50., 50., 50., 0.]);
    assert!(cx.debug_bounds("phone-sheet").is_none());
}

#[gpui::test]
fn a_dialogs_sheet_is_dragged_away_by_its_top(cx: &mut TestAppContext) {
    let (shell, cx) = phone_with_thread(cx);
    shell.update_in(cx, |shell, window, cx| {
        shell.open_new_thread_modal(window, cx)
    });
    cx.run_until_parked();
    assert!(shell.read_with(cx, |shell, cx| shell.shown_modal(cx).is_some()));
    drag_grabber(cx, &[5., 50., 50., 50., 50., 0.]);
    assert!(shell.read_with(cx, |shell, cx| shell.shown_modal(cx).is_none()));
}

/// Back closes a menu before it leaves anything: the project switcher, whose field has the
/// focus, and a row's own menu.
#[gpui::test]
fn back_closes_an_open_menu_first(cx: &mut TestAppContext) {
    let (shell, cx) = phone_with_thread(cx);
    shell.update_in(cx, |shell, window, cx| shell.mobile_back(window, cx));
    cx.run_until_parked();
    let top = |cx: &mut VisualTestContext| {
        shell.update_in(cx, |shell, window, cx| {
            shell.back_stack(window, cx).last().copied()
        })
    };
    let go_back = |cx: &mut VisualTestContext| {
        shell.update_in(cx, |shell, window, cx| assert!(shell.go_back(window, cx)));
        cx.run_until_parked();
    };

    tap(cx, "mobile-project-switcher");
    assert_eq!(top(cx), Some(BackEntry::Layer(Layer::Menu)));
    go_back(cx);
    assert_eq!(top(cx), Some(BackEntry::Page(Route::Home)));

    let row = cx.debug_bounds("phone-row-local-10").expect("the row");
    cx.simulate_event(gpui::LongPressEvent {
        phase: TouchPhase::Started,
        start_position: row.center(),
        position: row.center(),
    });
    cx.run_until_parked();
    assert_eq!(top(cx), Some(BackEntry::Layer(Layer::Menu)));
    go_back(cx);
    assert_eq!(top(cx), Some(BackEntry::Page(Route::Home)));
}

/// What a row of the details opens is over the sheet, not under it.
#[gpui::test]
fn a_menu_opened_from_the_details_takes_its_taps(cx: &mut TestAppContext) {
    let (_shell, cx) = phone_with_thread(cx);
    crate::agent_view::show_every_block(cx);
    tap(cx, "mobile-thread-menu");
    tap(cx, "thread-menu-details");
    tap(cx, "panel-open-menu");
    tap(cx, "MENU_ITEM-Copy Path");
    let copied = cx.read_from_clipboard().and_then(|item| item.text());
    assert_eq!(copied.as_deref(), Some("/tmp/demo"));
    assert!(cx.debug_bounds("phone-sheet").is_some(), "the sheet stays");
}

/// The files' field keeps the focus a tap gives it.
#[gpui::test]
fn files_are_searched_from_the_sheet(cx: &mut TestAppContext) {
    let (shell, cx) = phone_with_thread(cx);
    tap(cx, "mobile-thread-menu");
    tap(cx, "thread-menu-files");
    tap(cx, "file-explorer-field");
    shell.update(cx, |_, cx| cx.notify());
    cx.run_until_parked();
    let has_keys = cx.update(|window, _| {
        window
            .context_stack()
            .iter()
            .any(|context| context.contains("FileExplorer"))
    });
    assert!(has_keys);
}

/// Back closes the find bar before the thread, and a rename before the app.
#[gpui::test]
fn back_closes_find_and_a_rename(cx: &mut TestAppContext) {
    let (shell, cx) = phone_with_thread(cx);
    let go_back = |cx: &mut VisualTestContext| {
        let went = shell.update_in(cx, |shell, window, cx| shell.go_back(window, cx));
        cx.run_until_parked();
        went
    };
    tap(cx, "mobile-thread-menu");
    tap(cx, "thread-menu-find");
    let is_finding = |cx: &mut VisualTestContext| {
        shell.read_with(cx, |shell, cx| {
            let view = shell.active_agent_view().expect("the thread's view");
            view.read(cx).is_finding()
        })
    };
    assert!(is_finding(cx));
    assert!(go_back(cx));
    assert!(!is_finding(cx));
    assert!(cx.debug_bounds("mobile-thread-header").is_some());
    assert!(go_back(cx));

    let row = cx.debug_bounds("phone-row-local-10").expect("the row");
    cx.simulate_event(gpui::LongPressEvent {
        phase: TouchPhase::Started,
        start_position: row.center(),
        position: row.center(),
    });
    cx.run_until_parked();
    tap(cx, "MENU_ITEM-Rename");
    assert!(cx.debug_bounds("sidebar-rename").is_some());
    assert!(
        cx.debug_bounds("mobile-new-button").is_none(),
        "New is out of the name's way"
    );
    assert!(go_back(cx));
    assert!(cx.debug_bounds("sidebar-rename").is_none());
    assert!(!go_back(cx));
}

/// A search is still there after one of its results was opened.
#[gpui::test]
fn a_search_keeps_its_results_behind_an_opened_one(cx: &mut TestAppContext) {
    let (shell, cx) = phone_with_thread(cx);
    shell.update_in(cx, |shell, window, cx| shell.mobile_back(window, cx));
    cx.run_until_parked();
    tap(cx, "phone-search");
    cx.simulate_input("layout");
    cx.run_until_parked();
    tap(cx, "phone-row-local-10");
    assert!(cx.debug_bounds("mobile-thread-header").is_some());
    shell.update_in(cx, |shell, window, cx| shell.mobile_back(window, cx));
    cx.run_until_parked();
    let searching = shell.update_in(cx, |shell, window, cx| {
        shell.sidebar.read(cx).is_searching_on_phone(window, cx)
    });
    assert!(searching);
    assert!(cx.debug_bounds("phone-row-local-10").is_some());
}

/// Back from a picked project's list goes to every project's before it leaves the app.
#[gpui::test]
fn back_from_a_project_goes_to_all_of_them(cx: &mut TestAppContext) {
    let (shell, cx) = phone_with_thread(cx);
    cx.update(|_, cx| {
        let groups = Machines::global(cx).read(cx).project_groups(cx);
        Machines::set_scope(Scope::Group(groups[0].key.clone()), cx);
    });
    cx.run_until_parked();
    let go_back = |cx: &mut VisualTestContext| {
        let went = shell.update_in(cx, |shell, window, cx| shell.go_back(window, cx));
        cx.run_until_parked();
        went
    };
    let scope =
        |cx: &mut VisualTestContext| cx.update(|_, cx| Machines::global(cx).read(cx).scope(cx));

    assert!(go_back(cx), "the thread first");
    assert_ne!(scope(cx), Scope::All);
    assert!(go_back(cx));
    assert_eq!(scope(cx), Scope::All);
    assert!(!go_back(cx));
}

/// Nothing else on a phone shows that a thread was copied.
#[gpui::test]
fn a_copied_thread_is_said_over_the_message_box(cx: &mut TestAppContext) {
    let (_shell, cx) = phone_with_thread(cx);
    assert!(cx.debug_bounds("refusal-notice").is_none());
    cx.update(|_, cx| cx.set_global(crate::thread_markdown::CopiedThread));
    cx.run_until_parked();
    let note = cx.debug_bounds("refusal-notice").expect("the note");
    assert!(note.bottom() <= px(844. - 60.), "{note:?}");
}
