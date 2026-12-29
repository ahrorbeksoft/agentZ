//! Tests of the phone composer (`design/mobile-view`, topic 8, mock composer-A): the resting
//! pill, growing on its tap, collapsing on a tap of the conversation, and the desktop keeping
//! its own composer.

use super::*;

/// Resizes the window to a phone's, which the view reads as the phone layout.
fn phone_size(cx: &mut VisualTestContext) {
    cx.simulate_window_resize(cx.window_handle(), gpui::size(px(390.), px(844.)));
    cx.run_until_parked();
}

/// A sent message, so the thread shows its conversation and bottom composer rather than the
/// centered new-thread screen an empty thread gets, connected as a finished turn leaves it.
fn finish_thread(view: &Entity<AgentView>, cx: &mut VisualTestContext) {
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    thread.update(cx, |thread, cx| {
        thread.set_entries_for_test(
            vec![
                Entry::UserMessage("Fix the login".into()),
                Entry::AgentMessage("Fixed.".into()),
            ],
            cx,
        );
        thread.set_status_for_test(ConnectionStatus::Ready, cx);
    });
    cx.run_until_parked();
}

#[gpui::test]
fn the_pill_grows_and_the_conversation_collapses_it(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    finish_thread(&view, cx);
    phone_size(cx);

    // At rest: the one-line pill, no card (44 px high, the + circle 44×44, a finger's size).
    let pill = cx
        .debug_bounds("phone-composer-pill")
        .expect("the pill is shown");
    assert_eq!(pill.size.height, px(44.));
    let add = cx.debug_bounds("phone-add").expect("the + circle is shown");
    assert_eq!(add.size.width, px(44.));
    assert_eq!(add.size.height, px(44.));
    assert!(cx.debug_bounds("phone-composer-card").is_none());
    assert!(cx.debug_bounds("composer-footer").is_none());

    // A tap of the pill grows the full card.
    click_on("phone-composer-pill", cx);
    assert!(cx.debug_bounds("phone-composer-card").is_some());
    assert!(cx.debug_bounds("phone-composer-pill").is_none());
    let chip = cx
        .debug_bounds("phone-model-chip")
        .expect("the model chip is shown");
    assert_eq!(chip.size.height, px(40.));
    let add = cx.debug_bounds("phone-add").expect("the + circle is shown");
    assert_eq!(add.size.height, px(40.));
    // The composer's text input is focused (the keyboard request went with it).
    let focused = cx.update(|window, cx| {
        let handle = view.read(cx).composer.read(cx).focus_handle(cx);
        handle.is_focused(window)
    });
    assert!(focused);

    // A tap of the conversation collapses it back to the pill.
    let conversation = cx
        .debug_bounds("agent-conversation")
        .expect("the conversation is shown");
    cx.simulate_click(conversation.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    assert!(cx.debug_bounds("phone-composer-pill").is_some());
    assert!(cx.debug_bounds("phone-composer-card").is_none());
}

#[gpui::test]
fn typed_text_keeps_the_card_open(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    finish_thread(&view, cx);
    phone_size(cx);
    click_on("phone-composer-pill", cx);
    assert!(cx.debug_bounds("phone-composer-card").is_some());
    cx.simulate_input("hello");
    cx.run_until_parked();
    // Even collapse clicks don't fold a composer with text.
    let conversation = cx
        .debug_bounds("agent-conversation")
        .expect("the conversation is shown");
    cx.simulate_click(conversation.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    assert!(cx.debug_bounds("phone-composer-card").is_some());
}

/// The keyboard goes with the tap on Send, and the card with it.
#[gpui::test]
fn sending_folds_the_card(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    finish_thread(&view, cx);
    phone_size(cx);
    click_on("phone-composer-pill", cx);
    cx.simulate_input("hello");
    cx.run_until_parked();
    let client = view.read_with(cx, |view, _| view.client.clone());
    client.update(cx, |client, cx| client.set_online_for_test(cx));
    view.update_in(cx, |view, window, cx| {
        view.send(&menu::Confirm, window, cx);
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("phone-composer-card").is_none());
    assert!(cx.debug_bounds("phone-composer-pill").is_some());
}

#[gpui::test]
fn the_desktop_keeps_its_composer(cx: &mut TestAppContext) {
    let (_view, cx) = open(2, false, cx);
    cx.simulate_window_resize(cx.window_handle(), gpui::size(px(1280.), px(800.)));
    cx.run_until_parked();
    // The desktop thread composer, none of the phone's.
    assert!(cx.debug_bounds("phone-composer-pill").is_none());
    assert!(cx.debug_bounds("phone-composer-card").is_none());
    assert!(cx.debug_bounds("phone-composer-dock").is_none());
    assert!(cx.debug_bounds("composer").is_some());
}
