//! Tests of a card's menu: Copy as Markdown and Open as Markdown.

use agentz_protocol::{Request, Response};
use gpui::{Modifiers, MouseButton, TestAppContext};
use projects::ThreadId;

use super::view_tests::{bounds, new_sidebar, show, thread};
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
