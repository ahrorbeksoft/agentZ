//! Tests of a card's menu: Copy as Markdown and Open as Markdown.

use agentz_protocol::{Request, Response};
use gpui::{Modifiers, MouseButton, TestAppContext};
use projects::ThreadId;

use super::view_tests::{bounds, hover_on, new_sidebar, show, thread};
use crate::machines::{MachineId, Machines};

/// A card's menu copies its thread as Markdown, and has Open as Markdown, as the title menu
/// does.
#[gpui::test]
fn a_cards_menu_copies_the_thread_as_markdown(cx: &mut TestAppContext) {
    let (_sidebar, store, cx) = new_sidebar(cx);
    show(&store, vec![thread(1, false, None)], cx);
    let client = cx.update(|_, cx| {
        Machines::global(cx)
            .read(cx)
            .client(MachineId::Local, cx)
            .expect("this Mac's client")
    });
    let markdown = "## User\n\nhello\n\n## Assistant\n\nEcho: hello\n\n";
    client.update(cx, |client, _| {
        client.answer_for_test(move |request| match request {
            Request::ThreadMarkdown(ThreadId(1)) => {
                Some(Response::ThreadMarkdown(markdown.to_string()))
            }
            _ => None,
        });
    });
    let card = bounds(cx, "thread-card-1");
    cx.simulate_mouse_down(card.center(), MouseButton::Right, Modifiers::none());
    cx.simulate_mouse_up(card.center(), MouseButton::Right, Modifiers::none());
    cx.run_until_parked();
    assert!(cx.debug_bounds("MENU_ITEM-Open as Markdown").is_some());
    let copy = bounds(cx, "MENU_ITEM-Copy as Markdown");
    cx.simulate_click(copy.center(), Modifiers::none());
    cx.run_until_parked();
    let copied = cx.read_from_clipboard().and_then(|item| item.text());
    assert_eq!(copied.as_deref(), Some(markdown));
}

/// The clock's tooltip goes away once its menu opens, rather than lingering over it.
#[gpui::test]
fn the_snooze_tooltip_goes_away_once_its_menu_opens(cx: &mut TestAppContext) {
    let (_sidebar, store, cx) = new_sidebar(cx);
    show(&store, vec![thread(1, false, None)], cx);

    hover_on("thread-card-1", cx);
    hover_on("snooze-thread-1", cx);
    cx.executor()
        .advance_clock(std::time::Duration::from_secs(1));
    cx.run_until_parked();
    assert!(cx.debug_bounds("tooltip-Snooze Thread").is_some());

    let clock = bounds(cx, "snooze-thread-1");
    cx.simulate_click(clock.center(), Modifiers::none());
    cx.run_until_parked();
    assert!(cx.debug_bounds("snooze-custom").is_some());

    let clock = bounds(cx, "snooze-thread-1");
    let nudged = clock.center() + gpui::point(gpui::px(1.), gpui::px(0.));
    cx.simulate_mouse_move(nudged, None, Modifiers::none());
    cx.executor()
        .advance_clock(std::time::Duration::from_secs(1));
    cx.run_until_parked();
    assert!(cx.debug_bounds("tooltip-Snooze Thread").is_none());
}

fn right_click(selector: &'static str, cx: &mut gpui::VisualTestContext) {
    let target = bounds(cx, selector);
    cx.simulate_mouse_down(target.center(), MouseButton::Right, Modifiers::none());
    cx.simulate_mouse_up(target.center(), MouseButton::Right, Modifiers::none());
    cx.run_until_parked();
}

fn search(sidebar: &gpui::Entity<super::Sidebar>, text: &str, cx: &mut gpui::VisualTestContext) {
    sidebar.update(cx, |sidebar, cx| {
        sidebar
            .search
            .update(cx, |search, cx| search.set_text(text.to_string(), cx))
    });
    cx.run_until_parked();
}

/// A search result has its thread's menu: an archived one comes back from there, and one
/// renamed stays until its new title is in, though the search no longer finds it.
#[gpui::test]
fn a_search_result_has_its_threads_menu(cx: &mut TestAppContext) {
    let (sidebar, store, cx) = new_sidebar(cx);
    let mut archived = thread(2, false, None);
    archived.archived_at = Some(std::time::SystemTime::UNIX_EPOCH);
    show(&store, vec![thread(1, false, None), archived], cx);

    search(&sidebar, "Thread 2", cx);
    right_click("search-result-2", cx);
    assert!(cx.debug_bounds("MENU_ITEM-Archive").is_none());
    let unarchive = bounds(cx, "MENU_ITEM-Unarchive");
    cx.simulate_click(unarchive.center(), Modifiers::none());
    cx.run_until_parked();
    assert_eq!(
        super::view_tests::organizing_requests(cx),
        [Request::UnarchiveThread(ThreadId(2))]
    );

    search(&sidebar, "Thread 1", cx);
    right_click("search-result-1", cx);
    let rename = bounds(cx, "MENU_ITEM-Rename");
    cx.simulate_click(rename.center(), Modifiers::none());
    cx.run_until_parked();
    cx.simulate_input("Fix");
    cx.run_until_parked();
    assert!(cx.debug_bounds("sidebar-rename").is_some());
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert!(cx.debug_bounds("search-result-1").is_none());
    store.read_with(cx, |store, _| {
        let title = store.thread(ThreadId(1)).map(|thread| thread.title.clone());
        assert_eq!(title.as_deref(), Some("Fix"));
    });
}

/// A draft has nothing to rename or archive: its own menu discards it.
#[gpui::test]
fn a_drafts_menu_discards_it(cx: &mut TestAppContext) {
    let (_sidebar, store, cx) = new_sidebar(cx);
    show(&store, vec![thread(1, true, Some("Try the new"))], cx);
    right_click("draft-row-1", cx);
    assert!(cx.debug_bounds("MENU_ITEM-Rename").is_none());
    assert!(cx.debug_bounds("MENU_ITEM-Project Settings").is_some());
    let discard = bounds(cx, "MENU_ITEM-Discard Draft");
    cx.simulate_click(discard.center(), Modifiers::none());
    cx.run_until_parked();
    let sent = cx.update(|_, cx| {
        let client = Machines::global(cx)
            .read(cx)
            .client(MachineId::Local, cx)
            .expect("this Mac's client");
        client.read(cx).sent_for_test()
    });
    assert!(sent.iter().any(|request| matches!(
        request,
        Request::SetUnsentText {
            thread_id: ThreadId(1),
            text: None,
            ..
        }
    )));
}

/// Beside an open menu no other card's details open, until it closes.
#[gpui::test]
fn an_open_menu_keeps_other_cards_details_closed(cx: &mut TestAppContext) {
    let (sidebar, store, cx) = new_sidebar(cx);
    show(
        &store,
        vec![thread(1, false, None), thread(2, false, None)],
        cx,
    );
    let details = |cx: &mut gpui::VisualTestContext| {
        hover_on("thread-card-2", cx);
        // As narrow as in the app: the test's is as wide as the window, with no room beside it.
        sidebar.update(cx, |sidebar, _| {
            sidebar.bounds.set(Some(gpui::Bounds::new(
                gpui::Point::default(),
                gpui::size(super::SIDEBAR_WIDTH, gpui::px(600.)),
            )))
        });
        hover_on("thread-card-1", cx);
        cx.executor().advance_clock(super::DETAILS_DELAY);
        cx.run_until_parked();
        sidebar.read_with(cx, |sidebar, _| sidebar.details_thread.is_some())
    };
    right_click("thread-card-2", cx);
    assert!(!details(cx));
    let pin = bounds(cx, "MENU_ITEM-Pin");
    cx.simulate_click(pin.center(), Modifiers::none());
    cx.run_until_parked();
    assert!(details(cx));
}

/// In a window as narrow as the sidebar over it, the details would cover the cards.
#[gpui::test]
fn details_need_room_beside_the_sidebar(cx: &mut TestAppContext) {
    let (sidebar, store, cx) = new_sidebar(cx);
    show(&store, vec![thread(1, false, None)], cx);
    // The test's sidebar is as wide as the window.
    let width = cx.update(|window, _| window.viewport_size().width);
    for (sidebar_width, opens) in [(width - gpui::px(200.), false), (gpui::px(290.), true)] {
        sidebar.update(cx, |sidebar, _| {
            sidebar.bounds.set(Some(gpui::Bounds::new(
                gpui::Point::default(),
                gpui::size(sidebar_width, gpui::px(600.)),
            )))
        });
        cx.update(|window, cx| {
            sidebar.update(cx, |sidebar, cx| {
                let key = crate::machines::ThreadKey {
                    machine: MachineId::Local,
                    thread: ThreadId(1),
                };
                sidebar.thread_hovered(key, false, window, cx);
                sidebar.thread_hovered(key, true, window, cx);
                assert_eq!(sidebar.details_delay.is_some(), opens);
            })
        });
    }
}
