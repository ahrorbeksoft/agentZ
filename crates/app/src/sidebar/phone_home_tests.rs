//! The phone home's sections, rows and search, headless (`design/mobile-view` topic 4 C,
//! the `thread-list-C` mock): Needs you, Working and Recent in order, rows flat at phone
//! width, and none of it on the desktop.

use gpui::{Modifiers, TestAppContext, VisualContext as _, size};
use projects::ProjectsSnapshot;

use super::view_tests::{
    archived, bounds, new_sidebar, pinned, show, show_snapshot, snoozed, thread,
};
use crate::machines::{MachineId, ThreadKey};
use projects::ThreadId;

fn phone(cx: &mut gpui::VisualTestContext) {
    cx.simulate_window_resize(cx.window_handle(), size(px(390.), px(844.)));
    cx.run_until_parked();
}

use gpui::px;

#[gpui::test]
fn sections_stack_in_order_and_a_row_tap_opens_its_thread(cx: &mut TestAppContext) {
    let (sidebar, store, cx) = new_sidebar(cx);
    // Thread 1 works, thread 2 is blocked on a permission, the rest are at rest.
    show_snapshot(
        &store,
        ProjectsSnapshot {
            threads: vec![
                thread(1, false, None),
                thread(2, false, None),
                thread(3, false, None),
                pinned(thread(4, false, None), "a"),
            ],
            working_threads: vec![ThreadId(1)],
            blocked_threads: vec![ThreadId(2)],
            ..Default::default()
        },
        cx,
    );
    phone(cx);

    for selector in [
        "phone-section-needs-you",
        "phone-section-working",
        "phone-section-recent",
        "phone-row-status-1-Working",
        "phone-row-status-2-Pending approval",
    ] {
        bounds(cx, selector);
    }
    let needs_you = bounds(cx, "phone-section-needs-you");
    let working = bounds(cx, "phone-section-working");
    let recent = bounds(cx, "phone-section-recent");
    assert!(needs_you.top() < working.top(), "Needs you above Working");
    assert!(working.top() < recent.top(), "Working above Recent");

    // The blocked thread's row sits inside Needs you, the working one inside Working.
    let blocked_row = bounds(cx, "phone-row-local-2");
    assert!(blocked_row.top() >= needs_you.bottom());
    assert!(blocked_row.top() < working.top());
    let working_row = bounds(cx, "phone-row-local-1");
    assert!(working_row.top() >= working.bottom());
    assert!(working_row.top() < recent.top());
    // A thread at rest is Recent.
    let plain_row = bounds(cx, "phone-row-local-3");
    assert!(plain_row.top() >= recent.bottom());

    // Tapping a row emits OpenThread for it.
    let opened = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    let opened_in = opened.clone();
    cx.update(|_, cx| {
        cx.subscribe(&sidebar, move |_, event: &super::SidebarEvent, _| {
            if let super::SidebarEvent::OpenThread(key) = event {
                opened_in.borrow_mut().push(*key);
            }
        })
        .detach();
    });
    cx.simulate_click(blocked_row.center(), Modifiers::none());
    cx.run_until_parked();
    assert_eq!(
        opened.borrow().as_slice(),
        [ThreadKey {
            machine: MachineId::Local,
            thread: ThreadId(2),
        }]
    );
}

#[gpui::test]
fn phone_search_leaves_only_matching_rows(cx: &mut TestAppContext) {
    let (sidebar, store, cx) = new_sidebar(cx);
    show_snapshot(
        &store,
        ProjectsSnapshot {
            threads: vec![thread(1, false, None), thread(2, false, None)],
            ..Default::default()
        },
        cx,
    );
    phone(cx);
    assert!(cx.debug_bounds("phone-row-local-1").is_some());
    assert!(cx.debug_bounds("phone-row-local-2").is_some());

    sidebar.update(cx, |sidebar, cx| {
        sidebar.search.update(cx, |search, cx| {
            search.set_text("Thread 1", cx);
        });
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("phone-row-local-1").is_some());
    assert!(cx.debug_bounds("phone-row-local-2").is_none());

    sidebar.update(cx, |sidebar, cx| {
        sidebar.search.update(cx, |search, cx| {
            search.set_text("nothing matches this", cx);
        });
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("phone-row-local-1").is_none());
}

/// Only the rows in view are made, in the sections and in the search, which a letter fills with
/// most of the archive; the rest come as they're scrolled to.
#[gpui::test]
fn only_the_rows_in_view_are_made(cx: &mut TestAppContext) {
    let (sidebar, store, cx) = new_sidebar(cx);
    show_snapshot(
        &store,
        ProjectsSnapshot {
            threads: (1..=200).map(|id| thread(id, false, None)).collect(),
            ..Default::default()
        },
        cx,
    );
    phone(cx);
    let drawn = |cx: &mut gpui::VisualTestContext| {
        (1..=200)
            .filter_map(|id| cx.debug_bounds(format!("phone-row-local-{id}").leak()))
            .collect::<Vec<_>>()
    };
    for query in ["", "thread"] {
        sidebar.update(cx, |sidebar, cx| {
            sidebar.phone_home_scroll.set_offset(Default::default());
            sidebar
                .search
                .update(cx, |search, cx| search.set_text(query, cx));
        });
        cx.run_until_parked();
        let rows = drawn(cx);
        assert!((8..=14).contains(&rows.len()), "{} rows", rows.len());
        assert!(rows.iter().all(|row| row.size == size(px(390.), px(68.))));

        sidebar.update(cx, |sidebar, cx| {
            sidebar.phone_home_scroll.scroll_to_bottom();
            cx.notify();
        });
        cx.run_until_parked();
        let rows = drawn(cx);
        assert!((8..=14).contains(&rows.len()), "{} rows", rows.len());
        assert!(rows.iter().any(|row| row.bottom() <= px(844.)));
    }
}

#[gpui::test]
fn desktop_width_has_no_phone_home(cx: &mut TestAppContext) {
    let (_sidebar, store, cx) = new_sidebar(cx);
    show_snapshot(
        &store,
        ProjectsSnapshot {
            threads: vec![thread(1, false, None)],
            ..Default::default()
        },
        cx,
    );
    cx.simulate_window_resize(cx.window_handle(), size(px(1280.), px(800.)));
    cx.run_until_parked();

    assert!(cx.debug_bounds("mobile-home").is_none());
    assert!(cx.debug_bounds("phone-search").is_none());
    assert!(cx.debug_bounds("phone-section-recent").is_none());
    assert!(cx.debug_bounds("sidebar-search").is_some());
}

/// Return with nothing typed opened the first thread. With something typed it opens the
/// result and ends the search, as a tap on one does.
#[gpui::test]
fn return_and_a_tap_in_the_phones_search(cx: &mut TestAppContext) {
    let (sidebar, store, cx) = new_sidebar(cx);
    show_snapshot(
        &store,
        ProjectsSnapshot {
            threads: vec![thread(1, false, None), thread(2, false, None)],
            ..Default::default()
        },
        cx,
    );
    phone(cx);
    let opened = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    cx.update(|_, cx| {
        let opened = opened.clone();
        cx.subscribe(&sidebar, move |_, event: &super::SidebarEvent, _| {
            if let super::SidebarEvent::OpenThread(key) = event {
                opened.borrow_mut().push(key.thread.0);
            }
        })
        .detach();
    });
    let search = sidebar.read_with(cx, |sidebar, _| sidebar.search.clone());
    let focus = search.read_with(cx, |search, cx| gpui::Focusable::focus_handle(search, cx));
    cx.update(|window, cx| window.focus(&focus, cx));
    cx.simulate_keystrokes("enter");
    assert!(opened.borrow().is_empty());

    for id in [1, 2] {
        cx.update(|window, cx| window.focus(&focus, cx));
        cx.simulate_input(&format!("Thread {id}"));
        if id == 1 {
            cx.simulate_keystrokes("enter");
        } else {
            let row = bounds(cx, "phone-row-local-2");
            cx.simulate_click(row.center(), Modifiers::none());
        }
        cx.run_until_parked();
        assert_eq!(opened.borrow().last(), Some(&id));
        search.read_with(cx, |search, _| assert_eq!(search.text(), ""));
    }
}

/// A pinned thread leads the ones at rest, however long ago it was active, and shows its pin.
#[gpui::test]
fn a_pinned_thread_leads_recent(cx: &mut TestAppContext) {
    let (_, store, cx) = new_sidebar(cx);
    let mut latest = thread(1, false, None);
    latest.last_activity_at = Some(crate::clock::now());
    show_snapshot(
        &store,
        ProjectsSnapshot {
            threads: vec![latest, pinned(thread(2, false, None), "a")],
            ..Default::default()
        },
        cx,
    );
    phone(cx);
    assert!(bounds(cx, "phone-row-local-2").top() < bounds(cx, "phone-row-local-1").top());
    bounds(cx, "phone-pin-2");
    assert!(cx.debug_bounds("phone-pin-1").is_none());
}

/// Snoozed and Archived end the list, folded with how many they have; opened, their rows show.
#[gpui::test]
fn snoozed_and_archived_end_the_list_folded(cx: &mut TestAppContext) {
    let (_sidebar, store, cx) = new_sidebar(cx);
    let later = crate::clock::now() + std::time::Duration::from_secs(60 * 60);
    show(
        &store,
        vec![
            thread(1, false, None),
            snoozed(thread(2, false, None), later),
            archived(thread(3, false, None)),
            archived(thread(4, false, None)),
        ],
        cx,
    );
    phone(cx);

    let last_card = bounds(cx, "phone-row-local-1");
    let snoozed_shelf = bounds(cx, "phone-shelf-snoozed");
    let archived_shelf = bounds(cx, "phone-shelf-archived");
    assert!(last_card.bottom() <= snoozed_shelf.top());
    assert!(snoozed_shelf.bottom() <= archived_shelf.top());
    bounds(cx, "phone-shelf-snoozed-count-1");
    bounds(cx, "phone-shelf-archived-count-2");
    for folded in [2, 3, 4] {
        let selector: &'static str = format!("phone-row-local-{folded}").leak();
        assert!(cx.debug_bounds(selector).is_none(), "{selector} is folded");
    }

    cx.simulate_click(archived_shelf.center(), Modifiers::none());
    cx.run_until_parked();
    bounds(cx, "phone-row-local-3");
    bounds(cx, "phone-row-local-4");
    assert!(cx.debug_bounds("phone-row-local-2").is_none());
    cx.simulate_click(snoozed_shelf.center(), Modifiers::none());
    cx.run_until_parked();
    let snoozed_row = bounds(cx, "phone-row-local-2");
    assert!(snoozed_row.bottom() <= bounds(cx, "phone-shelf-archived").top());
}
