//! The phone home list's gestures, headless: row swipe-archive, pull-to-refresh and the
//! long-press thread menu (`design/mobile-view`, topic 14 B–D).

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use agentz_protocol::Request;
use gpui::{
    LongPressEvent, Modifiers, ScrollDelta, ScrollEvent, ScrollSource, TestAppContext, TouchPhase,
    VisualContext as _, VisualTestContext, point, px, size,
};
use projects::{ProjectsSnapshot, ThreadId};

use super::view_tests::{
    archived, bounds, new_sidebar, organizing_requests, show, show_snapshot, thread,
};

fn phone(cx: &mut VisualTestContext) {
    cx.simulate_window_resize(cx.window_handle(), size(px(390.), px(844.)));
    cx.run_until_parked();
}

fn scroll(
    cx: &mut VisualTestContext,
    phase: TouchPhase,
    position: gpui::Point<gpui::Pixels>,
    x: f32,
    y: f32,
) {
    cx.simulate_event(ScrollEvent {
        position,
        delta: ScrollDelta::Pixels(point(px(x), px(y))),
        touch_phase: phase,
        source: ScrollSource::Touch,
        modifiers: Modifiers::none(),
    });
    cx.run_until_parked();
}

fn horizontal_pan(cx: &mut VisualTestContext, position: gpui::Point<gpui::Pixels>, total: f32) {
    scroll(cx, TouchPhase::Started, position, total * 0.2, 0.);
    scroll(cx, TouchPhase::Moved, position, total * 0.8, 0.);
    scroll(cx, TouchPhase::Ended, position, 0., 0.);
}

fn vertical_pan(cx: &mut VisualTestContext, position: gpui::Point<gpui::Pixels>, total: f32) {
    scroll(cx, TouchPhase::Started, position, 0., total * 0.5);
    scroll(cx, TouchPhase::Moved, position, 0., total * 0.5);
    scroll(cx, TouchPhase::Ended, position, 0., 0.);
}

fn one_thread(
    cx: &mut TestAppContext,
) -> (
    gpui::Entity<super::Sidebar>,
    gpui::Entity<crate::project_store::ProjectStore>,
    &mut VisualTestContext,
) {
    let (sidebar, store, cx) = new_sidebar(cx);
    show_snapshot(
        &store,
        ProjectsSnapshot {
            threads: vec![thread(1, false, None)],
            ..Default::default()
        },
        cx,
    );
    phone(cx);
    (sidebar, store, cx)
}

#[gpui::test]
fn a_row_swiped_open_archives_from_its_archive_tile(cx: &mut TestAppContext) {
    let (_sidebar, _store, cx) = one_thread(cx);
    let row = bounds(cx, "phone-row-local-1");
    horizontal_pan(cx, row.center(), -100.);

    let archive = bounds(cx, "phone-row-archive");
    cx.simulate_click(archive.center(), Modifiers::none());
    cx.run_until_parked();

    assert!(
        organizing_requests(cx)
            .iter()
            .any(|request| matches!(request, Request::ArchiveThread(id) if *id == ThreadId(1))),
        "the row's Archive tile archives the thread"
    );
    assert!(cx.debug_bounds("undo-notice").is_some());
    assert!(cx.debug_bounds("phone-row-local-1").is_none());
}

#[gpui::test]
fn a_full_row_swipe_archives_right_away(cx: &mut TestAppContext) {
    let (_sidebar, _store, cx) = one_thread(cx);
    let row = bounds(cx, "phone-row-local-1");
    horizontal_pan(cx, row.center(), -300.);

    assert!(
        organizing_requests(cx)
            .iter()
            .any(|request| matches!(request, Request::ArchiveThread(id) if *id == ThreadId(1))),
        "the full swipe archives the thread"
    );
    assert!(cx.debug_bounds("undo-notice").is_some());
}

#[gpui::test]
fn a_short_row_swipe_closes(cx: &mut TestAppContext) {
    let (_sidebar, _store, cx) = one_thread(cx);
    let row = bounds(cx, "phone-row-local-1");
    horizontal_pan(cx, row.center(), -20.);
    cx.executor().advance_clock(Duration::from_millis(200));
    cx.run_until_parked();

    assert!(cx.debug_bounds("phone-row-archive").is_none());
    assert!(cx.debug_bounds("phone-row-local-1").is_some());
    assert!(organizing_requests(cx).is_empty());
}

#[gpui::test]
fn pulling_the_list_down_far_enough_refreshes(cx: &mut TestAppContext) {
    let (sidebar, _store, cx) = one_thread(cx);
    let refreshes = Rc::new(RefCell::new(0usize));
    let refreshes_in = refreshes.clone();
    cx.update(|_, cx| {
        cx.subscribe(&sidebar, move |_, event: &super::SidebarEvent, _| {
            if matches!(event, super::SidebarEvent::Refresh) {
                *refreshes_in.borrow_mut() += 1;
            }
        })
        .detach();
    });

    let row = bounds(cx, "phone-row-local-1");
    vertical_pan(cx, row.center(), 140.);
    assert_eq!(*refreshes.borrow(), 1);
    assert!(cx.debug_bounds("phone-pull-band").is_some());
}

#[gpui::test]
fn a_pull_starting_scrolled_down_measures_from_the_top(cx: &mut TestAppContext) {
    let (sidebar, _store, cx) = one_thread(cx);
    let row = bounds(cx, "phone-row-local-1");
    sidebar.update_in(cx, |sidebar, _, _| {
        sidebar
            .phone_home_scroll
            .set_offset(point(px(0.), px(-100.)));
    });

    scroll(cx, TouchPhase::Started, row.center(), 0., 50.);
    scroll(cx, TouchPhase::Moved, row.center(), 0., 50.);
    sidebar.update_in(cx, |sidebar, _, _| {
        sidebar.phone_home_scroll.set_offset(point(px(0.), px(0.)));
    });
    scroll(cx, TouchPhase::Moved, row.center(), 0., 40.);

    assert_eq!(bounds(cx, "phone-pull-band").size.height, px(20.));
    scroll(cx, TouchPhase::Ended, row.center(), 0., 0.);
}

/// The band opens over the point the pull started at, where the lift is still sent.
#[gpui::test]
fn a_pull_from_the_lists_top_edge_lets_go(cx: &mut TestAppContext) {
    let (_sidebar, _store, cx) = one_thread(cx);
    let top = bounds(cx, "phone-search").origin + point(px(40.), px(4.));
    scroll(cx, TouchPhase::Started, top, 0., 60.);
    for _ in 0..3 {
        scroll(cx, TouchPhase::Moved, top, 0., 60.);
    }
    assert!(bounds(cx, "phone-pull-band").contains(&top));
    scroll(cx, TouchPhase::Ended, top, 0., 0.);
    cx.executor().advance_clock(Duration::from_secs(5));
    cx.run_until_parked();
    assert!(cx.debug_bounds("phone-pull-band").is_none());
}

#[gpui::test]
fn a_short_pull_does_not_refresh(cx: &mut TestAppContext) {
    let (sidebar, _store, cx) = one_thread(cx);
    let refreshes = Rc::new(RefCell::new(0usize));
    let refreshes_in = refreshes.clone();
    cx.update(|_, cx| {
        cx.subscribe(&sidebar, move |_, event: &super::SidebarEvent, _| {
            if matches!(event, super::SidebarEvent::Refresh) {
                *refreshes_in.borrow_mut() += 1;
            }
        })
        .detach();
    });

    let row = bounds(cx, "phone-row-local-1");
    vertical_pan(cx, row.center(), 40.);
    assert_eq!(*refreshes.borrow(), 0);
    assert!(cx.debug_bounds("phone-pull-band").is_none());
}

#[gpui::test]
fn long_pressing_a_row_raises_it_with_the_thread_menu(cx: &mut TestAppContext) {
    let (_sidebar, _store, cx) = one_thread(cx);
    let row = bounds(cx, "phone-row-local-1");
    cx.simulate_event(LongPressEvent {
        phase: TouchPhase::Started,
        start_position: row.center(),
        position: row.center(),
    });
    cx.run_until_parked();

    assert!(cx.debug_bounds("phone-raised-row").is_some());
    assert!(cx.debug_bounds("phone-thread-menu").is_some());
    assert_eq!(bounds(cx, "phone-row-local-1"), row);
    assert_eq!(
        bounds(cx, "phone-thread-menu-scrim"),
        gpui::Bounds::new(point(px(0.), px(0.)), size(px(390.), px(844.)))
    );

    cx.simulate_click(gpui::point(px(20.), px(820.)), Modifiers::none());
    cx.run_until_parked();
    assert!(cx.debug_bounds("phone-thread-menu").is_none());
    assert!(cx.debug_bounds("phone-raised-row").is_none());
}

#[gpui::test]
fn desktop_chrome_at_phone_width_has_no_phone_gestures(cx: &mut TestAppContext) {
    let _desktop = crate::responsive::desktop_chrome_for_test();
    let (_sidebar, _store, cx) = one_thread(cx);

    assert!(cx.debug_bounds("phone-row-local-1").is_none());
    assert!(cx.debug_bounds("phone-pull-band").is_none());
    assert!(cx.debug_bounds("sidebar-search").is_some());
}

/// An archived thread's row swipes to the way back, all the way across too, never to archiving
/// it again.
#[gpui::test]
fn an_archived_row_swiped_across_comes_back(cx: &mut TestAppContext) {
    let (_sidebar, store, cx) = new_sidebar(cx);
    show(&store, vec![archived(thread(1, false, None))], cx);
    phone(cx);
    let shelf = bounds(cx, "phone-shelf-archived");
    cx.simulate_click(shelf.center(), Modifiers::none());
    cx.run_until_parked();
    let row = bounds(cx, "phone-row-local-1");
    horizontal_pan(cx, row.center(), -300.);
    let requests = organizing_requests(cx);
    assert!(
        matches!(
            requests.as_slice(),
            [agentz_protocol::Request::UnarchiveThread(ThreadId(1))]
        ),
        "{requests:?}"
    );
}
