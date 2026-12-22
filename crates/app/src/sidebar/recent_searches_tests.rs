//! Recent searches in the sidebar search (`design/upstream-features` topic 4 A): which queries
//! are kept, when they show in the list's place, and picking or clearing them.

use gpui::{Entity, Modifiers, TestAppContext, VisualTestContext};

use super::Sidebar;
use super::view_tests::{new_sidebar, show, thread};
use crate::app_settings::AppSettingsStore;

fn recent(cx: &mut VisualTestContext) -> Vec<String> {
    cx.update(|_, cx| {
        AppSettingsStore::global(cx)
            .read(cx)
            .settings()
            .recent_searches
            .clone()
    })
}

fn query(sidebar: &Entity<Sidebar>, cx: &mut VisualTestContext) -> String {
    sidebar.read_with(cx, |sidebar, cx| sidebar.search.read(cx).text().to_string())
}

fn focus_search(sidebar: &Entity<Sidebar>, cx: &mut VisualTestContext) {
    let search = sidebar.read_with(cx, |sidebar, _| sidebar.search.clone());
    let focus = search.read_with(cx, |search, cx| gpui::Focusable::focus_handle(search, cx));
    cx.update(|window, cx| window.focus(&focus, cx));
    cx.run_until_parked();
}

fn shows_recent(cx: &mut VisualTestContext) -> bool {
    cx.debug_bounds("sidebar-recent-searches").is_some()
}

#[gpui::test]
fn the_empty_search_lists_recent_searches_to_pick(cx: &mut TestAppContext) {
    let (sidebar, store, cx) = new_sidebar(cx);
    show(
        &store,
        vec![thread(1, false, None), thread(2, false, None)],
        cx,
    );
    // With none kept, focusing the search leaves the list.
    focus_search(&sidebar, cx);
    assert!(!shows_recent(cx));
    assert!(cx.debug_bounds("thread-card-1").is_some());

    // Escape clears a query and keeps it; Enter keeps one that found nothing.
    cx.simulate_input("promo");
    cx.simulate_keystrokes("enter");
    assert_eq!(recent(cx), ["promo"]);
    cx.simulate_keystrokes("escape");
    cx.simulate_input("Thread 2");
    cx.simulate_keystrokes("escape");
    assert_eq!(recent(cx), ["Thread 2", "promo"]);

    // Focused and empty: the recent searches, newest first, in the list's place.
    assert!(shows_recent(cx));
    assert!(cx.debug_bounds("thread-card-1").is_none());
    assert!(cx.debug_bounds("recent-search-0").is_some());
    assert!(cx.debug_bounds("recent-search-1").is_some());
    assert!(cx.debug_bounds("clear-search-history").is_some());

    // ↓ ↓ highlights the second, Enter fills it in, and typing's results show.
    cx.simulate_keystrokes("down down enter");
    assert_eq!(query(&sidebar, cx), "promo");
    assert!(!shows_recent(cx));
    cx.simulate_keystrokes("escape");
    assert_eq!(recent(cx), ["promo", "Thread 2"]);

    // A click fills one in, and the search keeps the keys.
    let row = cx
        .debug_bounds("recent-search-1")
        .expect("the older is listed");
    cx.simulate_click(row.center(), Modifiers::none());
    cx.run_until_parked();
    assert_eq!(query(&sidebar, cx), "Thread 2");
    assert!(cx.debug_bounds("search-result-2").is_some());
    // Opening a result keeps its query too.
    cx.simulate_keystrokes("enter");
    assert_eq!(recent(cx), ["Thread 2", "promo"]);
    assert_eq!(query(&sidebar, cx), "");

    // Leaving the search brings the list back.
    focus_search(&sidebar, cx);
    assert!(shows_recent(cx));
    cx.update(|window, cx| window.blur(cx));
    cx.run_until_parked();
    assert!(!shows_recent(cx));
    assert!(cx.debug_bounds("thread-card-1").is_some());
}

#[gpui::test]
fn clear_search_history_forgets_them(cx: &mut TestAppContext) {
    let (sidebar, store, cx) = new_sidebar(cx);
    show(&store, vec![thread(1, false, None)], cx);
    focus_search(&sidebar, cx);
    cx.simulate_input("redis");
    cx.simulate_keystrokes("escape");
    assert!(shows_recent(cx));

    let clear = cx
        .debug_bounds("clear-search-history")
        .expect("Clear Search History is drawn");
    cx.simulate_click(clear.center(), Modifiers::none());
    cx.run_until_parked();
    assert!(recent(cx).is_empty());
    assert!(!shows_recent(cx));
    assert!(cx.debug_bounds("thread-card-1").is_some());
}
