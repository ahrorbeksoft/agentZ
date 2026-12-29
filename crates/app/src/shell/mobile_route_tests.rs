//! The phone's route navigation, headless (`design/mobile-view`, audit item 11): Back from a
//! pushed thread closes it and the route is Home again, `show_route` pushes and pops, and no
//! blank draft opens over the phone's list.

use gpui::{TestAppContext, px, size};
use projects::ThreadId;

use super::draft_tests::{demo_snapshot, init_for_drafts, install_mock_agent};
use super::mobile_tests::init_shell_with_thread;
use super::*;
use crate::web_routes::Route;

fn phone_size(cx: &mut gpui::VisualTestContext) {
    cx.simulate_window_resize(cx.window_handle(), size(px(390.), px(844.)));
    cx.run_until_parked();
}

#[gpui::test]
fn phone_back_from_thread_routes_to_the_list(cx: &mut TestAppContext) {
    let key = init_shell_with_thread(cx);
    let (shell, cx) = cx.add_window_view(|window, cx| Shell::new(window, cx));
    phone_size(cx);

    shell.update_in(cx, |shell, window, cx| {
        shell.open_thread(key, window, cx);
    });
    cx.run_until_parked();
    shell.update_in(cx, |shell, window, _| {
        assert_eq!(shell.current_route(window), Route::Thread(key));
    });

    let back = cx
        .debug_bounds("mobile-back-button")
        .expect("back button in the pushed thread's header");
    cx.simulate_click(back.center(), gpui::Modifiers::none());
    cx.run_until_parked();

    shell.update_in(cx, |shell, window, cx| {
        assert_eq!(shell.current_route(window), Route::Home);
        assert_eq!(shell.route_title(Route::Home, cx), "agentZ");
        assert_eq!(shell.active_thread, None);
        assert!(!shell.mobile_showing_thread);
    });
    assert!(cx.debug_bounds("mobile-home").is_some());
    assert!(cx.debug_bounds("mobile-thread-header").is_none());
}

#[gpui::test]
fn phone_show_route_pushes_and_pops(cx: &mut TestAppContext) {
    let key = init_shell_with_thread(cx);
    let (shell, cx) = cx.add_window_view(|window, cx| Shell::new(window, cx));
    phone_size(cx);
    assert!(cx.debug_bounds("mobile-thread-header").is_none());

    shell.update_in(cx, |shell, window, cx| {
        shell.show_route(Route::Thread(key), window, cx);
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("mobile-thread-header").is_some());
    assert!(cx.debug_bounds("mobile-home").is_none());

    // As the browser's Back does: the thread's URL goes to the list's, and the list shows.
    shell.update_in(cx, |shell, window, cx| {
        shell.show_route(Route::Home, window, cx);
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("mobile-home").is_some());
    assert!(cx.debug_bounds("mobile-thread-header").is_none());
    shell.update(cx, |shell, _| {
        assert_eq!(shell.active_thread, None);
    });
}

#[gpui::test]
fn phone_never_opens_a_blank_draft(cx: &mut TestAppContext) {
    let (store, created) = init_for_drafts(cx);
    cx.update(install_mock_agent);
    let (shell, cx) = cx.add_window_view(|window, cx| Shell::new(window, cx));
    phone_size(cx);
    store.update(cx, |store, cx| {
        store.set_snapshot(demo_snapshot(&[], &[]), cx)
    });
    cx.run_until_parked();

    // The list is the landing: no draft opens over it, none is even asked for.
    assert!(created.borrow().is_empty());
    shell.update(cx, |shell, _| {
        assert_eq!(shell.active_thread, None);
        assert!(shell._starting_draft.is_none());
    });
    assert!(cx.debug_bounds("mobile-home").is_some());

    // Going to Settings and back doesn't open one either.
    shell.update_in(cx, |shell, window, cx| {
        shell.show_route(Route::Settings, window, cx);
    });
    cx.run_until_parked();
    shell.update_in(cx, |shell, window, cx| {
        shell.show_route(Route::Home, window, cx);
    });
    cx.run_until_parked();
    assert!(created.borrow().is_empty());
    shell.update(cx, |shell, _| {
        assert_eq!(shell.active_thread, None);
    });
    assert!(cx.debug_bounds("mobile-home").is_some());
}

#[gpui::test]
fn desktop_still_opens_its_draft(cx: &mut TestAppContext) {
    let (store, created) = init_for_drafts(cx);
    cx.update(install_mock_agent);
    let (_shell, cx) = cx.add_window_view(|window, cx| Shell::new(window, cx));
    cx.simulate_window_resize(cx.window_handle(), size(px(1280.), px(800.)));
    cx.run_until_parked();
    store.update(cx, |store, cx| {
        store.set_snapshot(demo_snapshot(&[], &[]), cx)
    });
    cx.run_until_parked();
    assert!(!created.borrow().is_empty());
}

#[gpui::test]
fn phone_archiving_the_open_thread_returns_to_the_list(cx: &mut TestAppContext) {
    let key = init_shell_with_thread(cx);
    let (shell, cx) = cx.add_window_view(|window, cx| Shell::new(window, cx));
    phone_size(cx);
    shell.update_in(cx, |shell, window, cx| {
        shell.open_thread(key, window, cx);
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("mobile-thread-header").is_some());

    cx.update(|_, cx| {
        let store = Machines::local(cx).read(cx).projects().clone();
        store.update(cx, |store, cx| store.archive_thread(ThreadId(10), cx));
    });
    cx.run_until_parked();

    shell.update(cx, |shell, _| {
        assert_eq!(shell.active_thread, None);
        assert!(!shell.mobile_showing_thread);
    });
    assert!(cx.debug_bounds("mobile-home").is_some());
}

/// On a thread's page, away from the list, its sheet changes nothing while its machine is
/// offline, and a change asked for another way is said to be refused at the bottom.
#[gpui::test]
fn an_offline_threads_page_says_what_it_refuses(cx: &mut TestAppContext) {
    let key = init_shell_with_thread(cx);
    let (shell, cx) = cx.add_window_view(|window, cx| Shell::new(window, cx));
    phone_size(cx);
    shell.update_in(cx, |shell, window, cx| shell.open_thread(key, window, cx));
    let client = cx.update(|_, cx| Machines::local(cx));
    client.update(cx, |client, cx| {
        let status = crate::server_client::MachineStatus::Reconnecting("no route".into());
        client.set_status_for_test(status, cx)
    });
    cx.run_until_parked();
    for selector in ["mobile-thread-menu", "thread-menu-archive"] {
        let target = cx.debug_bounds(selector).expect(selector);
        cx.simulate_click(target.center(), gpui::Modifiers::none());
        cx.run_until_parked();
    }
    assert!(
        cx.debug_bounds("thread-menu-archive").is_some(),
        "still open"
    );
    assert!(cx.debug_bounds("refusal-notice").is_none());

    let store = client.read_with(cx, |client, _| client.projects().clone());
    store.update(cx, |store, cx| store.archive_thread(ThreadId(10), cx));
    cx.run_until_parked();
    let notice = cx.debug_bounds("refusal-notice").expect("the notice");
    assert!(
        notice.bottom() <= px(844.) && notice.top() > px(700.),
        "{notice:?}"
    );
}
