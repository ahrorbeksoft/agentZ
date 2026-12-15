//! Tests of the thread panel as t3code's card (`design/panels`, topics 1 A and 2 A): over the
//! conversation's top right, staying open, with the conversation's column clear of it.

use super::*;

fn use_card(cx: &mut VisualTestContext) {
    cx.update(|_, cx| {
        crate::app_settings::AppSettingsStore::global(cx).update(cx, |store, cx| {
            store.update(
                |settings| settings.thread_panel = crate::app_settings::ThreadPanelStyle::Card,
                cx,
            )
        })
    });
    cx.run_until_parked();
}

/// The card sits 12 px in from the conversation's top right and stays open on a click in the
/// conversation, whose centered column keeps 32 px clear of it; too narrow even for that, it's
/// the popover from the header's button, as docked.
#[gpui::test]
fn the_card_stays_open_over_the_conversation(cx: &mut TestAppContext) {
    crate::responsive::stand_in_for_a_desktop_pane();
    let (view, cx) = open_in(snapshot(Some("Fix the login")), 2, false, cx);
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    thread.update(cx, |thread, cx| {
        thread.set_entries_for_test(vec![Entry::UserMessage("Fix the login".into())], cx)
    });
    use_card(cx);
    cx.simulate_resize(gpui::size(px(1300.), px(700.)));
    cx.run_until_parked();

    let card = cx.debug_bounds("thread-inspector").expect("the card");
    let conversation = cx
        .debug_bounds("agent-conversation")
        .expect("the conversation");
    // Over the conversation, not beside it.
    assert!(conversation.right() > card.left());
    assert_eq!(card.right(), px(1300. - 12.));
    // The composer's column, centered in what's left, keeps 32 px clear of the card.
    let composer = cx.debug_bounds("composer").expect("the composer");
    assert!(
        composer.right() + px(32.) <= card.left() + px(1.),
        "{composer:?} {card:?}"
    );
    assert!(
        composer.right() + px(64.) > card.left(),
        "the column moved only as far as needed: {composer:?} {card:?}"
    );

    cx.simulate_click(
        gpui::point(conversation.left() + px(20.), conversation.top() + px(20.)),
        gpui::Modifiers::none(),
    );
    cx.run_until_parked();
    assert!(cx.debug_bounds("thread-inspector").is_some());

    // The header's button hides it and shows it again.
    let details = cx
        .debug_bounds("thread-header-details")
        .expect("the panel's button");
    cx.simulate_click(details.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    assert!(cx.debug_bounds("thread-inspector").is_none());
    cx.simulate_click(details.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    assert!(cx.debug_bounds("thread-inspector").is_some());

    // Too narrow for the card beside a 560 px conversation: the popover, as docked.
    cx.simulate_resize(gpui::size(px(800.), px(700.)));
    cx.run_until_parked();
    assert!(cx.debug_bounds("thread-inspector").is_none());
}
