//! Tests of Settings' search, which narrows the sections list and the page to what matches,
//! and of Reset to Default.

use std::rc::Rc;

use super::*;

fn open_page(cx: &mut TestAppContext) -> (Entity<SettingsPage>, &mut gpui::VisualTestContext) {
    cx.update(|cx| {
        crate::init_for_test(cx);
        let client = ServerClient::new_for_test(MachineId::Local, "This Mac".into(), cx);
        crate::machines::init_for_test(vec![client], cx);
    });
    let (page, cx) = cx.add_window_view(|_, cx| SettingsPage::new(cx));
    cx.run_until_parked();
    (page, cx)
}

fn search(page: &Entity<SettingsPage>, query: &str, cx: &mut gpui::VisualTestContext) {
    page.update_in(cx, |page, window, cx| {
        page.search_input
            .update(cx, |input, cx| input.set_text("", cx));
        window.focus(&page.search_focus_handle(cx), cx);
    });
    cx.simulate_input(query);
    cx.run_until_parked();
}

fn is_drawn(selector: &'static str, cx: &mut gpui::VisualTestContext) -> bool {
    cx.debug_bounds(selector).is_some()
}

/// A search keeps the pages with a setting whose title or description, or whose page's or
/// group's name, has a word beginning with each word of the query, opens the first of them, and
/// leaves out of it the settings that don't match.
#[gpui::test]
fn search_narrows_the_sections_and_the_page(cx: &mut TestAppContext) {
    let (page, cx) = open_page(cx);
    assert!(is_drawn("settings-nav-general", cx));

    search(&page, "thinking", cx);
    assert_eq!(shown_section(&page, cx), Section::Threads);
    assert!(is_drawn("settings-nav-threads", cx));
    for left_out in [
        "settings-nav-general",
        "settings-nav-notifications",
        "settings-nav-subthreads",
    ] {
        assert!(!is_drawn(left_out, cx), "{left_out} is left out");
    }
    // The other rows of Threads don't mention thinking.
    assert!(!is_drawn("auto-archive", cx));
    assert!(!is_drawn("usage-window", cx));

    // Its words may match the group's name and the setting's title together.
    search(&page, "sounds volume", cx);
    assert_eq!(shown_section(&page, cx), Section::Notifications);
    assert!(is_drawn("sound-volume", cx));
    assert!(!is_drawn("sound-when-finished", cx));

    // A page's title keeps the whole page.
    search(&page, "notif", cx);
    assert!(is_drawn("sound-volume", cx));
    assert!(is_drawn("sound-when-finished", cx));

    // Clear puts every page back, and the one open stays.
    let clear = cx
        .debug_bounds("settings-search-clear")
        .expect("a search can be cleared");
    cx.simulate_click(clear.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    assert!(is_drawn("settings-nav-general", cx));
    assert!(!is_drawn("settings-search-clear", cx));
    assert_eq!(shown_section(&page, cx), Section::Notifications);
}

/// Zed's words when nothing matches, in place of the page.
#[gpui::test]
fn a_search_that_matches_nothing_says_so(cx: &mut TestAppContext) {
    let (page, cx) = open_page(cx);
    search(&page, "proxy", cx);
    assert!(is_drawn("settings-no-results", cx));
    assert!(!is_drawn("settings-nav-general", cx));
    assert!(!is_drawn("settings-nav-threads", cx));

    search(&page, "pro", cx);
    assert!(!is_drawn("settings-no-results", cx));
    assert!(
        is_drawn("settings-nav-general", cx),
        "Projects is on General"
    );
}

/// ↶ shows after the title of a setting that differs from its default, and puts the default
/// back; settings at their default show none.
#[gpui::test]
fn reset_to_default_puts_a_changed_setting_back(cx: &mut TestAppContext) {
    let (page, cx) = open_page(cx);
    page.update_in(cx, |page, window, cx| {
        page.select(Section::Subthreads, window, cx)
    });
    cx.run_until_parked();
    assert!(!is_drawn("reset-to-default-Subthreads at once", cx));

    let more = cx
        .debug_bounds("more-subthreads")
        .expect("the limit has a stepper");
    cx.simulate_click(more.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    let limit = |cx: &mut gpui::VisualTestContext| {
        cx.update(|_, cx| {
            crate::machines::Machines::local(cx)
                .read(cx)
                .subthread_limit()
        })
    };
    assert_eq!(
        limit(cx),
        Some(agentz_protocol::DEFAULT_SUBTHREAD_LIMIT + 1)
    );

    let reset = cx
        .debug_bounds("reset-to-default-Subthreads at once")
        .expect("the changed limit can be reset");
    cx.simulate_click(reset.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    assert_eq!(limit(cx), Some(agentz_protocol::DEFAULT_SUBTHREAD_LIMIT));
    assert!(!is_drawn("reset-to-default-Subthreads at once", cx));

    // Settings kept elsewhere, as the threads' order on the server, have theirs too.
    page.update_in(cx, |page, window, cx| {
        page.select(Section::Threads, window, cx)
    });
    cx.run_until_parked();
    assert!(!is_drawn("reset-to-default-Thread order", cx));
    let client = cx.update(|_, cx| Machines::local(cx));
    client.update(cx, |client, cx| client.set_online_for_test(cx));
    cx.update(|_, cx| {
        let store = client.read(cx).projects().clone();
        store.update(cx, |store, cx| {
            let mut snapshot = store.snapshot();
            snapshot.thread_order = projects::ThreadOrder::LastActivity;
            store.set_snapshot(snapshot, cx)
        });
    });
    cx.run_until_parked();
    let reset = cx
        .debug_bounds("reset-to-default-Thread order")
        .expect("the changed order can be reset");
    cx.simulate_click(reset.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    let sent = client.read_with(cx, |client, _| client.sent_for_test());
    assert!(sent.contains(&Request::SetThreadOrder(projects::ThreadOrder::default())));
}

/// On a phone the search is on the root list, which stays while it's typed in: a match opens
/// with a tap, not over the field.
#[gpui::test]
fn a_phones_search_keeps_its_list_while_typing(cx: &mut TestAppContext) {
    let (page, cx) = open_page(cx);
    cx.simulate_resize(gpui::size(px(390.), px(844.)));
    cx.run_until_parked();
    search(&page, "notif", cx);
    let text = page.read_with(cx, |page, cx| page.search_input.read(cx).text().to_string());
    assert_eq!(text, "notif");
    assert!(is_drawn("settings-nav-notifications", cx));
    assert!(!is_drawn("settings-nav-general", cx));
    assert!(!is_drawn("sound-volume", cx));

    cx.simulate_input("zzz");
    cx.run_until_parked();
    assert!(is_drawn("settings-no-results", cx));
}

/// Escape clears the search before it closes Settings.
#[gpui::test]
fn escape_clears_the_search_first(cx: &mut TestAppContext) {
    cx.update(|cx| super::super::init(cx));
    let (page, cx) = open_page(cx);
    let closed = Rc::new(std::cell::Cell::new(false));
    let _subscription = cx.update(|_, cx| {
        let closed = closed.clone();
        cx.subscribe(&page, move |_, event: &SettingsPageEvent, _| {
            closed.set(matches!(event, SettingsPageEvent::Close))
        })
    });
    search(&page, "notif", cx);
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert!(!closed.get());
    assert!(is_drawn("settings-nav-general", cx));
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert!(closed.get());
}

/// The search finds Sharing's settings before the machine has said how it's reached.
#[gpui::test]
fn search_finds_a_page_not_opened_yet(cx: &mut TestAppContext) {
    let (page, cx) = open_page(cx);
    search(&page, "cloud relay", cx);
    assert_eq!(shown_section(&page, cx), Section::Sharing);
    assert!(is_drawn("sharing-unavailable", cx));
}

/// A surface is found by its name, which is only on its card.
#[gpui::test]
fn search_finds_a_surface_by_its_name(cx: &mut TestAppContext) {
    let (page, cx) = open_page(cx);
    search(&page, "ocean light", cx);
    assert!(is_drawn("surface-ocean-light", cx));
    assert!(!is_drawn("surface-ocean", cx), "the dark surfaces");
}
