//! Selecting by dragging, past the input's edges too, and Linux's selection clipboard.

use super::*;

fn press(position: Point<Pixels>, cx: &mut VisualTestContext) {
    cx.simulate_mouse_down(position, MouseButton::Left, gpui::Modifiers::none());
}

fn drag(position: Point<Pixels>, cx: &mut VisualTestContext) {
    cx.simulate_mouse_move(position, Some(MouseButton::Left), gpui::Modifiers::none());
}

#[gpui::test]
fn a_drag_that_leaves_one_line_goes_on_by_where_it_is_along_it(cx: &mut TestAppContext) {
    let (input, cx) = input(false, cx);
    cx.simulate_input("one two three");
    let from = position_of(&input, 4, cx);
    let to = position_of(&input, 7, cx);
    press(from, cx);
    drag(to + point(px(0.), px(60.)), cx);
    assert_eq!(selection(&input, cx), "two");
    let to = position_of(&input, 2, cx);
    drag(to - point(px(0.), px(60.)), cx);
    assert_eq!(selection(&input, cx), "e ");

    // A move with no button down, its release unheard, ends the drag.
    let end = position_of(&input, 13, cx);
    cx.simulate_mouse_move(end, None, gpui::Modifiers::none());
    drag(end, cx);
    assert_eq!(selection(&input, cx), "e ");
}

#[gpui::test]
fn a_drag_above_several_lines_scrolls_to_them(cx: &mut TestAppContext) {
    let (input, cx) = input(true, cx);
    input.update(cx, |input, cx| input.set_text("1\n2\n3\n4\n5\n6", cx));
    let from = position_of(&input, 11, cx);
    assert!(input.read_with(cx, |input, _| input.scroll_top) > px(0.));
    press(from, cx);
    drag(from - point(px(0.), px(400.)), cx);
    cx.run_until_parked();
    assert_eq!(selection(&input, cx), "\n2\n3\n4\n5\n6");
    assert_eq!(input.read_with(cx, |input, _| input.scroll_top), px(0.));
}

#[cfg(any(target_os = "linux", target_os = "freebsd"))]
mod selection_clipboard {
    use super::*;

    fn primary(cx: &mut VisualTestContext) -> Option<String> {
        cx.update(|_, cx| cx.read_from_primary().and_then(|item| item.text()))
    }

    fn middle_click(position: Point<Pixels>, cx: &mut VisualTestContext) {
        cx.simulate_mouse_down(position, MouseButton::Middle, gpui::Modifiers::none());
        cx.simulate_mouse_up(position, MouseButton::Middle, gpui::Modifiers::none());
    }

    #[gpui::test]
    fn a_mouse_selection_is_there_to_middle_click(cx: &mut TestAppContext) {
        let (input, cx) = input(true, cx);
        cx.simulate_input("one two three");
        let two = position_of(&input, 5, cx);
        click(two, 1, cx);
        assert_eq!(primary(cx), None);
        click(two, 2, cx);
        assert_eq!(primary(cx).as_deref(), Some("two"));

        let start = position_of(&input, 0, cx);
        middle_click(start, cx);
        assert_eq!(text(&input, cx), "twoone two three");
        assert_eq!(input.read_with(cx, |input, _| input.selection()), 3..3);
    }

    #[gpui::test]
    fn a_masked_inputs_text_never_goes_there(cx: &mut TestAppContext) {
        let (input, cx) = input_with(|input| input.masked(), cx);
        cx.simulate_input("secret");
        let start = position_of(&input, 0, cx);
        click(start, 4, cx);
        assert_eq!(selection(&input, cx), "secret");
        assert_eq!(primary(cx), None);
    }

    #[gpui::test]
    fn a_middle_click_leaves_the_paste_to_an_owner_that_pastes(cx: &mut TestAppContext) {
        let (input, cx) = input_with(|input| input.multi_line(3).handles_paste(), cx);
        cx.simulate_input("one");
        let pasted = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
        cx.update(|_, cx| {
            cx.write_to_primary(ClipboardItem::new_string("two".into()));
            let pasted = pasted.clone();
            cx.subscribe(&input, move |_, event: &TextInputEvent, _| {
                if let TextInputEvent::Paste { item, plain: false } = event {
                    pasted.borrow_mut().push(item.text());
                }
            })
            .detach();
        });
        let start = position_of(&input, 0, cx);
        middle_click(start, cx);
        assert_eq!(*pasted.borrow(), [Some("two".to_string())]);
        assert_eq!(text(&input, cx), "one");
    }
}
