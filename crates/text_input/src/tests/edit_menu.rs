//! The edit menu's entries, the right-click that opens it and the long press that opens
//! it on a touch screen.

use std::time::Duration;

use gpui::{
    GestureTuning, MouseButton, MouseDownEvent, MouseUpEvent, Point, TestAppContext, TouchEvent,
    TouchId, TouchPhase, VisualTestContext, point, px,
};

use super::*;

fn right_click(position: Point<Pixels>, cx: &mut VisualTestContext) {
    cx.simulate_event(MouseDownEvent {
        button: MouseButton::Right,
        position,
        modifiers: gpui::Modifiers::none(),
        click_count: 1,
        first_mouse: false,
    });
    cx.simulate_event(MouseUpEvent {
        button: MouseButton::Right,
        position,
        modifiers: gpui::Modifiers::none(),
        click_count: 1,
    });
}

fn touch(phase: TouchPhase, position: Point<Pixels>, cx: &mut VisualTestContext) {
    cx.simulate_event(TouchEvent {
        id: TouchId(1),
        phase,
        position,
        predicted_position: None,
        force: None,
    });
}

/// A long press at the position: touch down, the press recognized once its duration
/// passes, touch up.
fn long_press(position: Point<Pixels>, cx: &mut VisualTestContext) {
    touch(TouchPhase::Started, position, cx);
    cx.executor()
        .advance_clock(GestureTuning::default().long_press_duration + Duration::from_millis(1));
    cx.run_until_parked();
}

fn has_menu(input: &Entity<TextInput>, cx: &mut VisualTestContext) -> bool {
    input.read_with(cx, |input, _| input.has_edit_menu())
}

fn menu_is_touch(input: &Entity<TextInput>, cx: &mut VisualTestContext) -> bool {
    input.read_with(cx, |input, _| {
        input.edit_menu.as_ref().is_some_and(|menu| menu.from_touch)
    })
}

#[gpui::test]
fn edit_menu_items_follow_the_selection(cx: &mut TestAppContext) {
    let (input, cx) = input(false, cx);
    // Empty: everything greyed but Paste.
    let items = input.read_with(cx, |input, _| input.edit_menu_items());
    assert_eq!(
        items,
        crate::edit_menu::EditMenuItems {
            can_cut: false,
            can_copy: false,
            can_select_all: false,
            paste_as_plain_text: false,
        }
    );
    cx.simulate_input("hello");
    // No selection: Select All comes on, Cut and Copy stay greyed.
    let items = input.read_with(cx, |input, _| input.edit_menu_items());
    assert!(!items.can_cut && !items.can_copy && items.can_select_all);
    // A selection: Cut and Copy too.
    cx.simulate_keystrokes("shift-left");
    let items = input.read_with(cx, |input, _| input.edit_menu_items());
    assert!(items.can_cut && items.can_copy && items.can_select_all);
}

#[gpui::test]
fn edit_menu_items_hide_copy_in_a_masked_input_and_offer_plain_paste(cx: &mut TestAppContext) {
    let (input, cx) = input_with(|input| input.masked().handles_paste(), cx);
    cx.simulate_input("secret");
    cx.simulate_keystrokes("shift-left");
    let items = input.read_with(cx, |input, _| input.edit_menu_items());
    assert!(!items.can_cut && !items.can_copy);
    assert!(items.can_select_all);
    assert!(items.paste_as_plain_text);
}

#[gpui::test]
fn a_right_click_opens_the_menu_in_a_single_line_input(cx: &mut TestAppContext) {
    let (input, cx) = input(false, cx);
    cx.simulate_input("hello");
    let at = position_of(&input, 2, cx);
    assert!(!has_menu(&input, cx));
    right_click(at, cx);
    cx.run_until_parked();
    assert!(has_menu(&input, cx));
    assert!(!menu_is_touch(&input, cx));
}

#[gpui::test]
fn a_long_press_selects_the_word_and_opens_the_menu(cx: &mut TestAppContext) {
    let (input, cx) = input(true, cx);
    cx.simulate_input("fix total.ts now");
    let total = position_of(&input, 6, cx);
    long_press(total, cx);
    assert_eq!(selection(&input, cx), "total");
    touch(TouchPhase::Ended, total, cx);
    cx.run_until_parked();
    // The tap the same touch completes doesn't collapse the selection back to a caret.
    assert_eq!(selection(&input, cx), "total");
    assert!(has_menu(&input, cx));
    assert!(menu_is_touch(&input, cx));
}

#[gpui::test]
fn a_long_press_drag_extends_the_selection_by_whole_words(cx: &mut TestAppContext) {
    let (input, cx) = input(true, cx);
    cx.simulate_input("one two three");
    let two = position_of(&input, 5, cx);
    let three = position_of(&input, 10, cx);
    long_press(two, cx);
    assert_eq!(selection(&input, cx), "two");
    touch(TouchPhase::Moved, three, cx);
    cx.run_until_parked();
    assert_eq!(selection(&input, cx), "two three");
    let one = position_of(&input, 1, cx);
    touch(TouchPhase::Moved, one, cx);
    cx.run_until_parked();
    assert_eq!(selection(&input, cx), "one two");
    touch(TouchPhase::Ended, one, cx);
    cx.run_until_parked();
    assert!(has_menu(&input, cx));
}

#[gpui::test]
fn a_long_press_in_an_empty_input_only_places_the_caret(cx: &mut TestAppContext) {
    let (input, cx) = input(false, cx);
    let bounds = cx.debug_bounds("input").expect("the input");
    let at = point(bounds.left() + px(4.), bounds.center().y);
    long_press(at, cx);
    touch(TouchPhase::Ended, at, cx);
    cx.run_until_parked();
    assert_eq!(selection(&input, cx), "");
    assert!(has_menu(&input, cx));
}

#[gpui::test]
fn the_input_action_reaches_the_text_input_configuration(cx: &mut TestAppContext) {
    let (input, cx) = input_with(|input| input.input_action(gpui::TextInputAction::Send), cx);
    let configuration = input.update_in(cx, |input, window, cx| {
        use gpui::EntityInputHandler as _;
        input.text_input_configuration(window, cx)
    });
    assert_eq!(configuration.input_action, gpui::TextInputAction::Send);
}

fn click_menu_item(label: &'static str, cx: &mut VisualTestContext) {
    let bounds = cx
        .debug_bounds(format!("MENU_ITEM-{label}").leak())
        .unwrap_or_else(|| panic!("{label} is shown"));
    cx.simulate_click(bounds.center(), gpui::Modifiers::none());
    cx.run_until_parked();
}

#[gpui::test]
fn a_left_click_requests_the_virtual_keyboard_and_a_right_click_does_not(cx: &mut TestAppContext) {
    let (input, cx) = input(false, cx);
    cx.simulate_input("hello");
    let window = cx.windows()[0];
    let before = cx.test_window(window).virtual_keyboard_requests();
    let at = position_of(&input, 2, cx);
    cx.simulate_mouse_down(at, MouseButton::Left, gpui::Modifiers::none());
    cx.run_until_parked();
    assert_eq!(
        cx.test_window(window).virtual_keyboard_requests(),
        before + 1,
        "the tap asks for the software keyboard"
    );
    let before = cx.test_window(window).virtual_keyboard_requests();
    right_click(at, cx);
    cx.run_until_parked();
    assert_eq!(
        cx.test_window(window).virtual_keyboard_requests(),
        before,
        "a right-click opens the menu without re-asking for the keyboard"
    );
}

#[gpui::test]
fn select_all_reopens_the_menu_with_cut_enabled_and_cut_empties_the_input(cx: &mut TestAppContext) {
    let (input, cx) = input(false, cx);
    cx.simulate_input("hello world");
    // No selection: the menu's Cut starts greyed. Opened directly — a long press on a
    // selection-free spot can't be aimed at a word there isn't.
    input.update_in(cx, |input, window, cx| {
        input.open_edit_menu(point(px(40.), px(40.)), true, window, cx);
    });
    cx.run_until_parked();
    assert!(has_menu(&input, cx));
    assert_eq!(selection(&input, cx), "");

    click_menu_item("Select All", cx);
    assert_eq!(selection(&input, cx), "hello world");
    assert!(has_menu(&input, cx), "the menu reopened over the selection");
    assert!(
        input.read_with(cx, |input, _| input.edit_menu_items().can_cut),
        "Cut is enabled in the reopened menu"
    );

    click_menu_item("Cut", cx);
    assert_eq!(input.read_with(cx, |input, _| input.text().to_string()), "");
    assert_eq!(
        cx.read_from_clipboard()
            .and_then(|item| item.text())
            .as_deref(),
        Some("hello world")
    );
}
