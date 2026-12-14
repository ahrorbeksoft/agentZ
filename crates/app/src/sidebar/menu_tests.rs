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
