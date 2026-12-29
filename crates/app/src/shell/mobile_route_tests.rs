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

/// Back closes what's on top, one thing at a time, and there's nothing left to close at the
/// list, where the browser leaves the app.
#[gpui::test]
fn phone_back_goes_through_what_is_open(cx: &mut TestAppContext) {
    use super::back_stack::{BackEntry, Layer};

    let key = init_shell_with_thread(cx);
    let (shell, cx) = cx.add_window_view(|window, cx| Shell::new(window, cx));
    phone_size(cx);
    let top = |cx: &mut gpui::VisualTestContext| {
        shell.update_in(cx, |shell, window, cx| {
            let stack = shell.back_stack(window, cx);
            assert_eq!(stack[0], BackEntry::Page(Route::Home));
            stack[stack.len() - 1]
        })
    };
    let back = |cx: &mut gpui::VisualTestContext| {
        let went = shell.update_in(cx, |shell, window, cx| shell.go_back(window, cx));
        cx.run_until_parked();
        went
    };
    let tap = |cx: &mut gpui::VisualTestContext, selector: &'static str| {
        let target = cx.debug_bounds(selector).expect(selector);
        cx.simulate_click(target.center(), gpui::Modifiers::none());
        cx.run_until_parked();
    };

    tap(cx, "phone-search");
    cx.simulate_input("deploy");
    cx.run_until_parked();
    assert_eq!(top(cx), BackEntry::Layer(Layer::Search));
    assert!(back(cx));
    assert_eq!(top(cx), BackEntry::Page(Route::Home));
    shell.update_in(cx, |shell, window, cx| {
        assert!(!shell.sidebar.read(cx).is_searching_on_phone(window, cx));
    });

    shell.update_in(cx, |shell, window, cx| shell.open_thread(key, window, cx));
    cx.run_until_parked();
    tap(cx, "mobile-thread-menu");
    assert_eq!(top(cx), BackEntry::Layer(Layer::ThreadSheet));
    assert!(back(cx));
    assert!(cx.debug_bounds("phone-sheet").is_none());
    assert_eq!(top(cx), BackEntry::Page(Route::Thread(key)));

    shell.update_in(cx, |shell, window, cx| {
        shell.open_account_settings(window, cx);
    });
    cx.run_until_parked();
    shell.update_in(cx, |shell, window, cx| {
        shell.toggle_shortcuts(&crate::ShowShortcuts, window, cx);
    });
    cx.run_until_parked();
    assert_eq!(top(cx), BackEntry::Layer(Layer::Dialog));
    assert!(back(cx));
    assert_eq!(top(cx), BackEntry::Layer(Layer::SettingsPage));
    assert!(back(cx));
    assert_eq!(top(cx), BackEntry::Page(Route::Settings));
    assert!(back(cx));
    // Settings opened over the thread, which shows again.
    assert_eq!(top(cx), BackEntry::Page(Route::Thread(key)));
    assert!(back(cx));
    assert_eq!(top(cx), BackEntry::Page(Route::Home));
    assert!(!back(cx));
}

/// Opened to read, a thread leaves its message box without the focus, which would bring up the
/// keyboard, and scrolling back through it takes the focus from the box again.
#[gpui::test]
fn phone_threads_open_and_scroll_without_the_keyboard(cx: &mut TestAppContext) {
    let key = init_shell_with_thread(cx);
    let (shell, cx) = cx.add_window_view(|window, cx| Shell::new(window, cx));
    phone_size(cx);
    shell.update_in(cx, |shell, window, cx| shell.open_thread(key, window, cx));
    cx.run_until_parked();
    let is_typing = |cx: &mut gpui::VisualTestContext| {
        cx.update(|window, _| {
            window
                .context_stack()
                .iter()
                .any(|context| context.contains("TextInput"))
        })
    };
    assert!(!is_typing(cx));

    let pill = cx.debug_bounds("phone-composer-pill").expect("the box");
    cx.simulate_click(pill.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    assert!(is_typing(cx));
    let conversation = cx.debug_bounds("agent-conversation").expect("the thread");
    cx.simulate_event(gpui::ScrollEvent {
        position: conversation.center(),
        delta: gpui::ScrollDelta::Pixels(gpui::point(px(0.), px(12.))),
        touch_phase: gpui::TouchPhase::Started,
        source: gpui::ScrollSource::Touch,
        modifiers: gpui::Modifiers::none(),
    });
    cx.run_until_parked();
    assert!(!is_typing(cx));
}
