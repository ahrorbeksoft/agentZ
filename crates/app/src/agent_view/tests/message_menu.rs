//! Tests of the message text's Copy menu, opened by a right-click or a long press.

use super::*;

/// A right-click on a message's text deploys the menu, and with a selection its Copy puts
/// the selected text on the clipboard.
#[gpui::test]
fn a_right_click_on_a_message_deploys_the_copy_menu(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    thread.update(cx, |thread, cx| {
        thread.set_entries_for_test(
            vec![
                Entry::UserMessage("fix it".into()),
                Entry::AgentMessage("alpha beta gamma delta".into()),
            ],
            cx,
        );
    });
    cx.run_until_parked();
    let row = cx
        .debug_bounds("conversation-row-2")
        .expect("the agent's message row");
    // The row spans the window; its content is centered in a narrow column.
    let first_line = gpui::point(row.center().x - px(300.), row.top() + px(10.));

    // Drag over the first line's words selects them.
    cx.simulate_mouse_down(first_line, gpui::MouseButton::Left, gpui::Modifiers::none());
    cx.simulate_mouse_move(
        first_line + gpui::point(px(60.), px(0.)),
        Some(gpui::MouseButton::Left),
        gpui::Modifiers::none(),
    );
    cx.simulate_mouse_up(
        first_line + gpui::point(px(60.), px(0.)),
        gpui::MouseButton::Left,
        gpui::Modifiers::none(),
    );
    cx.run_until_parked();

    // A right-click deploys the menu at the click.
    cx.simulate_mouse_down(
        first_line,
        gpui::MouseButton::Right,
        gpui::Modifiers::none(),
    );
    cx.run_until_parked();
    let has_menu = view.read_with(cx, |view, _| view.message_menu.is_some());
    assert!(has_menu, "the right-click deploys the menu");
    assert!(cx.debug_bounds("MENU_ITEM-Copy").is_some());

    // Its Copy puts the selection on the clipboard.
    click_on("MENU_ITEM-Copy", cx);
    let copied = cx.read_from_clipboard().and_then(|item| item.text());
    let copied = copied.expect("the selection is copied");
    assert!(!copied.is_empty(), "something was selected");
    assert!(
        "alpha beta gamma delta".contains(&copied),
        "{copied:?} is part of the message"
    );
    cx.run_until_parked();
    let has_menu = view.read_with(cx, |view, _| view.message_menu.is_some());
    assert!(!has_menu, "the menu closed");
}

/// A long press on a word selects it and opens the menu, and Copy puts the word on the
/// clipboard.
#[gpui::test]
fn a_long_press_on_a_word_selects_it_and_opens_the_menu(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    thread.update(cx, |thread, cx| {
        thread.set_entries_for_test(
            vec![
                Entry::UserMessage("fix it".into()),
                Entry::AgentMessage("alpha beta gamma delta".into()),
            ],
            cx,
        );
    });
    cx.run_until_parked();
    let row = cx
        .debug_bounds("conversation-row-2")
        .expect("the agent's message row");
    let word = gpui::point(row.center().x - px(300.), row.top() + px(10.));
    let touch = |phase: gpui::TouchPhase,
                 position: gpui::Point<gpui::Pixels>,
                 cx: &mut VisualTestContext| {
        cx.simulate_event(gpui::TouchEvent {
            id: gpui::TouchId(1),
            phase,
            position,
            predicted_position: None,
            force: None,
        });
    };
    touch(gpui::TouchPhase::Started, word, cx);
    cx.executor().advance_clock(
        gpui::GestureTuning::default().long_press_duration + std::time::Duration::from_millis(1),
    );
    cx.run_until_parked();
    touch(gpui::TouchPhase::Ended, word, cx);
    cx.run_until_parked();
    let has_menu = view.read_with(cx, |view, _| view.message_menu.is_some());
    assert!(has_menu, "the long press opens the menu");
    let from_touch = view.read_with(cx, |view, _| {
        view.message_menu
            .as_ref()
            .map(|menu| menu.2)
            .unwrap_or(false)
    });
    assert!(from_touch, "the menu knows the touch opened it");

    // Tapping Copy puts the selection on the clipboard: the word the press started on or
    // a part of the text around it.
    let copy = cx.debug_bounds("MENU_ITEM-Copy").expect("Copy is shown");
    cx.simulate_click(copy.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    let copied = cx.read_from_clipboard().and_then(|item| item.text());
    let copied = copied.expect("the selection is copied");
    assert!(
        "alpha beta gamma delta".contains(&copied) && !copied.is_empty(),
        "{copied:?} is part of the message"
    );
}
