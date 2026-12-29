use gpui::{
    Entity, MouseDownEvent, MouseUpEvent, Point, ScrollEvent, TestAppContext, TextRun,
    VisualTestContext, point,
};

use super::*;
use crate::element::runs_for;

mod dictation;
mod edit_menu;
mod input_method;
mod mouse;
mod performance;

struct Host(Entity<TextInput>);

impl Render for Host {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().child(
            div()
                .w(px(240.))
                .debug_selector(|| "input".into())
                .child(self.0.clone()),
        )
    }
}

struct Fonts(gpui::Font);

impl theme::ThemeSettingsProvider for Fonts {
    fn ui_font<'a>(&'a self, _: &'a App) -> &'a gpui::Font {
        &self.0
    }

    fn buffer_font<'a>(&'a self, _: &'a App) -> &'a gpui::Font {
        &self.0
    }

    fn ui_font_size(&self, _: &App) -> Pixels {
        px(14.)
    }

    fn buffer_font_size(&self, _: &App) -> Pixels {
        px(14.)
    }

    fn ui_density(&self, _: &App) -> theme::UiDensity {
        theme::UiDensity::default()
    }
}

fn input(multi_line: bool, cx: &mut TestAppContext) -> (Entity<TextInput>, &mut VisualTestContext) {
    input_with(
        move |input| {
            if multi_line {
                input.multi_line(3)
            } else {
                input
            }
        },
        cx,
    )
}

fn input_with(
    build: impl FnOnce(TextInput) -> TextInput + 'static,
    cx: &mut TestAppContext,
) -> (Entity<TextInput>, &mut VisualTestContext) {
    cx.update(|cx| {
        theme::init(theme::LoadThemes::JustBase, cx);
        theme::set_theme_settings_provider(Box::new(Fonts(gpui::font("Helvetica"))), cx);
        init(cx);
    });
    // Drawn only in the host, as a second window's draw would take the input's scroll to
    // the cursor before the host's.
    let (host, cx) = cx.add_window_view(|_, cx| Host(cx.new(|cx| build(TextInput::new("", cx)))));
    let input = host.read_with(cx, |host, _| host.0.clone());
    let focus = input.read_with(cx, |input, cx| input.focus_handle(cx));
    cx.update(|window, _| window.activate_window());
    cx.update(|window, cx| window.focus(&focus, cx));
    cx.run_until_parked();
    (input, cx)
}

fn text(input: &Entity<TextInput>, cx: &mut VisualTestContext) -> String {
    input.read_with(cx, |input, _| input.text().to_string())
}

#[gpui::test]
fn undo_takes_back_a_run_of_typing_then_a_deletion_and_redo_does_them_again(
    cx: &mut TestAppContext,
) {
    let (input, cx) = input(true, cx);
    let undo = if cfg!(target_os = "macos") {
        "cmd-z"
    } else {
        "ctrl-z"
    };
    let redo = if cfg!(target_os = "macos") {
        "cmd-shift-z"
    } else {
        "ctrl-shift-z"
    };
    cx.simulate_input("hello");
    cx.executor().advance_clock(UNDO_GROUP_INTERVAL * 2);
    cx.simulate_input(" world");
    cx.executor().advance_clock(UNDO_GROUP_INTERVAL * 2);
    cx.simulate_keystrokes("backspace backspace");
    assert_eq!(text(&input, cx), "hello wor");

    cx.simulate_keystrokes(undo);
    assert_eq!(text(&input, cx), "hello world");
    assert_eq!(input.read_with(cx, |input, _| input.cursor_offset()), 11);
    assert!(!input.read_with(cx, |input, _| input.has_selection()));
    cx.simulate_keystrokes(undo);
    assert_eq!(text(&input, cx), "hello");
    cx.simulate_keystrokes(undo);
    assert_eq!(text(&input, cx), "");
    // Nothing left to undo.
    cx.simulate_keystrokes(undo);
    assert_eq!(text(&input, cx), "");

    cx.simulate_keystrokes(redo);
    cx.simulate_keystrokes(redo);
    assert_eq!(text(&input, cx), "hello world");
    // A new edit forgets what was undone.
    cx.executor().advance_clock(UNDO_GROUP_INTERVAL * 2);
    cx.simulate_input("!");
    cx.simulate_keystrokes(redo);
    assert_eq!(text(&input, cx), "hello world!");
}

#[gpui::test]
fn undo_brings_back_a_removed_chip_and_text_set_by_the_owner(cx: &mut TestAppContext) {
    let (input, cx) = input(true, cx);
    let undo = if cfg!(target_os = "macos") {
        "cmd-z"
    } else {
        "ctrl-z"
    };
    cx.simulate_input("see ");
    let chip = input.update(cx, |input, cx| {
        input.insert_chip(
            None,
            "Image",
            "icons/image.svg".into(),
            ChipPreview::Text("".into()),
            "@Image".into(),
            cx,
        )
    });
    cx.executor().advance_clock(UNDO_GROUP_INTERVAL * 2);
    // Backspace takes the space after the chip, then the chip whole.
    cx.simulate_keystrokes("backspace");
    cx.executor().advance_clock(UNDO_GROUP_INTERVAL * 2);
    cx.simulate_keystrokes("backspace");
    assert!(input.read_with(cx, |input, _| input.chips().is_empty()));
    cx.simulate_keystrokes(undo);
    let chips: Vec<ChipId> = input.read_with(cx, |input, _| {
        input.chips().iter().map(|chip| chip.id).collect()
    });
    assert_eq!(chips, vec![chip]);

    cx.executor().advance_clock(UNDO_GROUP_INTERVAL * 2);
    let before = text(&input, cx);
    input.update(cx, |input, cx| input.set_text("", cx));
    cx.simulate_keystrokes(undo);
    assert_eq!(text(&input, cx), before);
    assert_eq!(input.read_with(cx, |input, _| input.chips().len()), 1);
}

#[gpui::test]
fn shift_enter_makes_lines_and_the_input_grows_to_its_limit(cx: &mut TestAppContext) {
    let (input, cx) = input(true, cx);
    let height = |cx: &mut VisualTestContext| {
        cx.run_until_parked();
        cx.debug_bounds("input").expect("the input").size.height
    };
    cx.simulate_input("one");
    let one_line = height(cx);
    cx.simulate_keystrokes("shift-enter");
    cx.simulate_input("two");
    assert_eq!(text(&input, cx), "one\ntwo");
    assert_eq!(height(cx), one_line * 2.);
    for line in ["three", "four", "five"] {
        cx.simulate_keystrokes("shift-enter");
        cx.simulate_input(line);
    }
    // Three lines at most; the rest scrolls.
    assert_eq!(height(cx), one_line * 3.);
    // Long text wraps rather than running off the edge.
    input.update_in(cx, |input, _, cx| input.set_text("word ".repeat(20), cx));
    assert_eq!(height(cx), one_line * 3.);
}

#[gpui::test]
fn up_and_down_move_between_lines(cx: &mut TestAppContext) {
    let (input, cx) = input(true, cx);
    cx.simulate_input("abc");
    cx.simulate_keystrokes("shift-enter");
    cx.simulate_input("de");
    cx.run_until_parked();
    cx.simulate_keystrokes("up");
    let cursor = input.read_with(cx, |input, _| input.cursor_offset());
    assert_eq!(cursor, 2);
    cx.simulate_keystrokes("down");
    let cursor = input.read_with(cx, |input, _| input.cursor_offset());
    assert_eq!(cursor, 6);
}

#[gpui::test]
fn pasting_keeps_line_breaks_with_several_lines(cx: &mut TestAppContext) {
    let (input, cx) = input(true, cx);
    cx.write_to_clipboard(ClipboardItem::new_string("a\nb".into()));
    cx.simulate_keystrokes("secondary-v");
    assert_eq!(text(&input, cx), "a\nb");
}

#[gpui::test]
fn pasting_into_one_line_joins_lines(cx: &mut TestAppContext) {
    let (input, cx) = input(false, cx);
    cx.write_to_clipboard(ClipboardItem::new_string("a\nb".into()));
    cx.simulate_keystrokes("secondary-v");
    assert_eq!(text(&input, cx), "a b");
}

/// A secret's one line keeps what's pasted whole, drawn on that line, dots or shown.
#[gpui::test]
fn a_secrets_line_keeps_its_line_breaks(cx: &mut TestAppContext) {
    let (input, cx) = input(false, cx);
    input.update(cx, |input, _| input.keeps_line_breaks = true);
    cx.write_to_clipboard(ClipboardItem::new_string("BEGIN\r\nkey\nEND\n".into()));
    cx.simulate_keystrokes("secondary-v");
    assert_eq!(text(&input, cx), "BEGIN\nkey\nEND\n");
    for masked in [false, true] {
        input.update(cx, |input, cx| input.set_masked(masked, cx));
        cx.run_until_parked();
        input.read_with(cx, |input, _| {
            let layout = input.layout.as_ref().expect("the input's layout");
            assert_eq!(layout.rows.len(), 1, "masked: {masked}");
        });
    }
}

/// Where the cursor is drawn, and the input's bounds.
fn cursor_and_bounds(
    input: &Entity<TextInput>,
    cx: &mut VisualTestContext,
) -> (Point<Pixels>, Bounds<Pixels>) {
    cx.run_until_parked();
    input.read_with(cx, |input, _| {
        let layout = input.layout.as_ref().expect("the input's layout");
        let cursor = input.display_offset(input.cursor_offset());
        (
            layout.text_origin() + layout.position_for_index(cursor),
            layout.bounds,
        )
    })
}

struct ScrollingHost {
    input: Entity<TextInput>,
    page: gpui::ScrollHandle,
}

impl Render for ScrollingHost {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .id("page")
            .h(px(100.))
            .overflow_y_scroll()
            .track_scroll(&self.page)
            .child(
                div()
                    .w(px(240.))
                    .debug_selector(|| "input".into())
                    .child(self.input.clone()),
            )
            .child(div().h(px(400.)))
    }
}

/// Inside a page that scrolls, a scroll gesture over several lines scrolls them to their end
/// and stays with them there; only the next gesture goes on to the page.
#[gpui::test]
fn a_scroll_gesture_over_several_lines_stays_with_them(cx: &mut TestAppContext) {
    cx.update(|cx| {
        theme::init(theme::LoadThemes::JustBase, cx);
        theme::set_theme_settings_provider(Box::new(Fonts(gpui::font("Helvetica"))), cx);
        init(cx);
    });
    let page = gpui::ScrollHandle::new();
    let (host, cx) = cx.add_window_view(|_, cx| ScrollingHost {
        input: cx.new(|cx| TextInput::new("", cx).multi_line(3)),
        page: page.clone(),
    });
    let input = host.read_with(cx, |host, _| host.input.clone());
    input.update(cx, |input, cx| input.set_text("1\n2\n3\n4\n5\n6", cx));
    cx.run_until_parked();
    input.update(cx, |input, cx| {
        input.scroll_top = px(0.);
        cx.notify();
    });
    cx.run_until_parked();

    let over_input = cx.debug_bounds("input").expect("the input").center();
    let scroll = |delta: f32, cx: &mut VisualTestContext| {
        cx.simulate_event(ScrollEvent {
            position: over_input,
            delta: gpui::ScrollDelta::Pixels(point(px(0.), px(delta))),
            ..Default::default()
        });
        cx.run_until_parked();
    };
    let scroll_top = |cx: &mut VisualTestContext| input.read_with(cx, |input, _| input.scroll_top);

    scroll(-1000., cx);
    let at_end = scroll_top(cx);
    assert!(at_end > px(0.), "the lines didn't scroll");
    assert_eq!(page.offset().y, px(0.));
    scroll(-20., cx);
    assert_eq!((scroll_top(cx), page.offset().y), (at_end, px(0.)));

    cx.executor().advance_clock(Duration::from_secs(1));
    scroll(-20., cx);
    assert_eq!((scroll_top(cx), page.offset().y), (at_end, px(-20.)));
}

#[gpui::test]
fn one_line_scrolls_sideways_to_keep_the_cursor_in_view(cx: &mut TestAppContext) {
    let (input, cx) = input(false, cx);
    let text = "a sentence far too long to fit in the input at once";
    cx.simulate_input(text);
    let (cursor, bounds) = cursor_and_bounds(&input, cx);
    assert!(
        bounds.left() < cursor.x && cursor.x + CURSOR_WIDTH <= bounds.right(),
        "{cursor:?} in {bounds:?}"
    );
    let scrolled = input.read_with(cx, |input, _| input.scroll_left);
    assert!(scrolled > px(0.));

    cx.simulate_keystrokes("home");
    let (cursor, bounds) = cursor_and_bounds(&input, cx);
    assert_eq!(cursor.x, bounds.left());
    assert_eq!(input.read_with(cx, |input, _| input.scroll_left), px(0.));

    // A click finds the text drawn under it, scrolled as it is.
    cx.simulate_keystrokes("end");
    let at = text.find("once").expect("the last word");
    click(position_of(&input, at, cx), 1, cx);
    let cursor = input.read_with(cx, |input, _| input.cursor_offset());
    assert!((at..=at + 1).contains(&cursor), "{cursor}");

    // Deleting the end brings the rest back in view.
    input.update(cx, |input, cx| input.set_text("short", cx));
    cx.run_until_parked();
    assert_eq!(input.read_with(cx, |input, _| input.scroll_left), px(0.));
}

#[gpui::test]
fn a_wrapping_input_grows_to_its_limit_without_line_breaks(cx: &mut TestAppContext) {
    let (input, cx) = input_with(|input| input.wrapping(2), cx);
    let height = |cx: &mut VisualTestContext| {
        cx.run_until_parked();
        cx.debug_bounds("input").expect("the input").size.height
    };
    cx.simulate_input("one");
    let one_line = height(cx);
    cx.simulate_keystrokes("shift-enter");
    assert_eq!(text(&input, cx), "one");
    cx.write_to_clipboard(ClipboardItem::new_string(" two\nthree".into()));
    cx.simulate_keystrokes("secondary-v");
    assert_eq!(text(&input, cx), "one two three");
    assert_eq!(height(cx), one_line);
    input.update_in(cx, |input, _, cx| input.set_text("word ".repeat(10), cx));
    assert_eq!(height(cx), one_line * 2.);
    // Two rows at most; the rest scrolls, keeping the cursor in view.
    input.update_in(cx, |input, _, cx| input.set_text("word ".repeat(40), cx));
    assert_eq!(height(cx), one_line * 2.);
    let (cursor, bounds) = cursor_and_bounds(&input, cx);
    assert!(bounds.top() <= cursor.y && cursor.y < bounds.bottom());
}

#[gpui::test]
fn hovering_a_chip_shows_its_preview(cx: &mut TestAppContext) {
    let (input, cx) = input(true, cx);
    input.update(cx, |input, cx| {
        input.insert_chip(
            None,
            "total.ts",
            "icons/file.svg".into(),
            ChipPreview::Text("~/storefront/src/total.ts".into()),
            "@total.ts".into(),
            cx,
        );
    });
    cx.run_until_parked();
    let chip = input.read_with(cx, |input, _| {
        input
            .layout
            .as_ref()
            .and_then(|layout| layout.chip_bounds.first().copied())
    });
    let (_, bounds) = chip.expect("the chip's bounds");
    cx.simulate_mouse_move(bounds.center(), None, gpui::Modifiers::none());
    let hovered = input.read_with(cx, |input, _| input.hovered_chip.map(|(id, _)| id));
    assert_eq!(hovered, Some(0));
    cx.simulate_mouse_move(
        bounds.center() + point(px(200.), px(0.)),
        None,
        gpui::Modifiers::none(),
    );
    let hovered = input.read_with(cx, |input, _| input.hovered_chip);
    assert!(hovered.is_none());
}

/// A reply's chip keeps the whole answer, which would cover the window.
#[gpui::test]
fn a_long_texts_preview_stays_small(cx: &mut TestAppContext) {
    let (input, cx) = input(true, cx);
    input.update(cx, |input, cx| {
        input.insert_chip(
            None,
            "Reply",
            "icons/file.svg".into(),
            ChipPreview::Text("a line of the answer\n".repeat(200).into()),
            "@Reply".into(),
            cx,
        );
    });
    cx.run_until_parked();
    let (_, bounds) = input
        .read_with(cx, |input, _| {
            input
                .layout
                .as_ref()
                .and_then(|layout| layout.chip_bounds.first().copied())
        })
        .expect("the chip's bounds");
    cx.simulate_mouse_move(bounds.center(), None, gpui::Modifiers::none());
    cx.run_until_parked();
    let preview = cx.debug_bounds("chip-preview").expect("the preview");
    assert!(
        preview.size.height > px(100.) && preview.size.height < px(400.),
        "{preview:?}"
    );
}

#[gpui::test]
fn clicking_a_chip_says_so(cx: &mut TestAppContext) {
    let (input, cx) = input(true, cx);
    cx.simulate_input("see ");
    let chip = input.update(cx, |input, cx| {
        input.insert_chip(
            None,
            "Image",
            "icons/image.svg".into(),
            ChipPreview::Text("".into()),
            "@Image".into(),
            cx,
        )
    });
    cx.run_until_parked();
    let clicked = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    cx.update(|_, cx| {
        let clicked = clicked.clone();
        cx.subscribe(&input, move |_, event: &TextInputEvent, _| {
            if let TextInputEvent::ChipClicked(id) = event {
                clicked.borrow_mut().push(*id);
            }
        })
        .detach();
    });
    let (_, bounds) = input
        .read_with(cx, |input, _| {
            input
                .layout
                .as_ref()
                .and_then(|layout| layout.chip_bounds.first().copied())
        })
        .expect("the chip's bounds");
    cx.simulate_click(bounds.center(), gpui::Modifiers::none());
    assert_eq!(*clicked.borrow(), vec![chip]);
    // A click on the text isn't one on the chip.
    cx.simulate_click(
        bounds.origin - point(px(8.), px(0.)) + point(px(0.), bounds.size.height / 2.),
        gpui::Modifiers::none(),
    );
    assert_eq!(*clicked.borrow(), vec![chip]);
}

#[gpui::test]
fn a_removed_chip_takes_its_space(cx: &mut TestAppContext) {
    let (input, cx) = input(true, cx);
    cx.simulate_input("see ");
    let chip = input.update(cx, |input, cx| {
        input.insert_chip(
            None,
            "Image",
            "icons/image.svg".into(),
            ChipPreview::Text("".into()),
            "@Image".into(),
            cx,
        )
    });
    cx.simulate_input("and that");
    input.update(cx, |input, cx| input.remove_chip(chip, cx));
    input.read_with(cx, |input, _| {
        assert_eq!(input.text().as_ref(), "see and that");
        assert!(input.chips().is_empty());
        assert_eq!(input.cursor_offset(), "see and that".len());
    });
}

#[gpui::test]
fn a_chip_is_one_piece(cx: &mut TestAppContext) {
    let (input, cx) = input(true, cx);
    cx.simulate_input("see ");
    input.update(cx, |input, cx| {
        input.insert_chip(
            None,
            "total.ts",
            "icons/file.svg".into(),
            ChipPreview::Text("src/total.ts".into()),
            "@total.ts".into(),
            cx,
        );
    });
    cx.simulate_input("now");
    let plain = input.read_with(cx, |input, _| input.plain_text());
    assert_eq!(plain, "see @total.ts now");
    // Left steps over the space, then the whole chip.
    cx.simulate_keystrokes("left left left left left");
    let cursor = input.read_with(cx, |input, _| input.cursor_offset());
    assert_eq!(cursor, 4);
    // Backspace after it removes it whole.
    cx.simulate_keystrokes("right backspace");
    let (plain, chips) = input.read_with(cx, |input, _| (input.plain_text(), input.chips().len()));
    assert_eq!((plain.as_str(), chips), ("see  now", 0));
}

/// Where the text at `offset` is drawn, a little to its right.
fn position_of(
    input: &Entity<TextInput>,
    offset: usize,
    cx: &mut VisualTestContext,
) -> Point<Pixels> {
    cx.run_until_parked();
    input.read_with(cx, |input, _| {
        let layout = input.layout.as_ref().expect("the input's layout");
        layout.text_origin()
            + layout.position_for_index(offset)
            + point(px(1.), layout.line_height / 2.)
    })
}

fn click(position: Point<Pixels>, click_count: usize, cx: &mut VisualTestContext) {
    cx.simulate_event(MouseDownEvent {
        button: MouseButton::Left,
        position,
        modifiers: gpui::Modifiers::none(),
        click_count,
        first_mouse: false,
    });
    cx.simulate_event(MouseUpEvent {
        button: MouseButton::Left,
        position,
        modifiers: gpui::Modifiers::none(),
        click_count,
    });
}

fn selection(input: &Entity<TextInput>, cx: &mut VisualTestContext) -> String {
    input.read_with(cx, |input, _| {
        input.content[input.selected_range.clone()].to_string()
    })
}

#[gpui::test]
fn double_click_selects_a_word_and_triple_click_its_line(cx: &mut TestAppContext) {
    let (input, cx) = input(true, cx);
    cx.simulate_input("fix total.ts now");
    cx.simulate_keystrokes("shift-enter");
    cx.simulate_input("then test");
    let total = position_of(&input, 6, cx);
    click(total, 1, cx);
    click(total, 2, cx);
    assert_eq!(selection(&input, cx), "total");
    click(total, 3, cx);
    assert_eq!(selection(&input, cx), "fix total.ts now\n");
    click(total, 4, cx);
    assert_eq!(selection(&input, cx), "fix total.ts now\nthen test");
}

#[gpui::test]
fn dragging_after_a_double_click_selects_whole_words(cx: &mut TestAppContext) {
    let (input, cx) = input(true, cx);
    cx.simulate_input("one two three");
    let two = position_of(&input, 5, cx);
    let three = position_of(&input, 9, cx);
    let one = position_of(&input, 1, cx);
    cx.simulate_event(MouseDownEvent {
        button: MouseButton::Left,
        position: two,
        modifiers: gpui::Modifiers::none(),
        click_count: 2,
        first_mouse: false,
    });
    cx.simulate_mouse_move(three, Some(MouseButton::Left), gpui::Modifiers::none());
    assert_eq!(selection(&input, cx), "two three");
    cx.simulate_mouse_move(one, Some(MouseButton::Left), gpui::Modifiers::none());
    assert_eq!(selection(&input, cx), "one two");
    cx.simulate_mouse_up(one, MouseButton::Left, gpui::Modifiers::none());
}

#[gpui::test]
fn double_clicking_a_chip_selects_it_whole(cx: &mut TestAppContext) {
    let (input, cx) = input(true, cx);
    cx.simulate_input("see ");
    input.update(cx, |input, cx| {
        input.insert_chip(
            None,
            "total.ts",
            "icons/file.svg".into(),
            ChipPreview::Text("src/total.ts".into()),
            "@total.ts".into(),
            cx,
        );
    });
    cx.simulate_input("now");
    cx.run_until_parked();
    let (chip_range, chip_bounds) = input.read_with(cx, |input, _| {
        let layout = input.layout.as_ref().expect("the input's layout");
        (input.chips[0].range.clone(), layout.chip_bounds[0].1)
    });
    for position in [
        chip_bounds.origin + point(px(1.), chip_bounds.size.height / 2.),
        chip_bounds.center(),
    ] {
        click(position, 2, cx);
        let selected = input.read_with(cx, |input, _| input.selected_range.clone());
        assert_eq!(selected, chip_range);
    }
}

fn chip(id: ChipId, range: Range<usize>) -> Chip {
    Chip {
        id,
        range,
        icon: "icons/file.svg".into(),
        preview: ChipPreview::Text("".into()),
        copy_text: "@a".into(),
        payload: None,
    }
}

/// A copy has its chips as text, and takes along those with a payload, where they are in it,
/// for the owner to bring back.
#[gpui::test]
fn copying_chips_takes_their_payloads_along(cx: &mut TestAppContext) {
    let (input, cx) = input(true, cx);
    cx.simulate_input("see ");
    input.update(cx, |input, cx| {
        let image = input.insert_chip(
            None,
            "Image",
            "icons/image.svg".into(),
            ChipPreview::Text("".into()),
            "@Image".into(),
            cx,
        );
        input.set_chip_payload(image, "image 1");
        input.insert_chip(
            None,
            "total.ts",
            "icons/file.svg".into(),
            ChipPreview::Text("src/total.ts".into()),
            "@total.ts".into(),
            cx,
        );
    });
    cx.simulate_input("now");
    cx.simulate_keystrokes("secondary-a secondary-c");
    let item = cx.read_from_clipboard().expect("what was copied");
    assert_eq!(item.text().as_deref(), Some("see @Image @total.ts now"));
    let (copied, chips) = CopiedChip::from_clipboard(&item).expect("its chips");
    // Only the chip that has a payload comes back.
    assert_eq!(
        chips,
        vec![CopiedChip {
            range: 4..10,
            payload: "image 1".into()
        }]
    );
    assert_eq!(&copied[chips[0].range.clone()], "@Image");

    // Cutting does too, and a copy with none is plain text.
    cx.simulate_keystrokes("secondary-x");
    assert_eq!(text(&input, cx), "");
    let cut = cx.read_from_clipboard().expect("what was cut");
    assert!(CopiedChip::from_clipboard(&cut).is_some());
    input.update(cx, |input, cx| input.insert("plain", cx));
    cx.simulate_keystrokes("secondary-a secondary-c");
    let plain = cx.read_from_clipboard().expect("what was copied");
    assert!(CopiedChip::from_clipboard(&plain).is_none());
    assert_eq!(plain.text().as_deref(), Some("plain"));
}

#[test]
fn metadata_that_doesnt_fit_its_text_is_ignored() {
    let chips = |range| {
        vec![CopiedChip {
            range,
            payload: "x".into(),
        }]
    };
    let item = |text: &str, range| {
        ClipboardItem::new_string_with_json_metadata(text.to_string(), chips(range))
    };
    assert!(CopiedChip::from_clipboard(&item("@Image", 0..6)).is_some());
    assert!(CopiedChip::from_clipboard(&item("@Image", 0..9)).is_none());
    assert!(CopiedChip::from_clipboard(&item("é", 0..1)).is_none());
    let not_chips = ClipboardItem::new_string_with_metadata("a".into(), "{\"a\": 1}".into());
    assert!(CopiedChip::from_clipboard(&not_chips).is_none());
}

#[test]
fn chip_runs_use_the_code_font() {
    let base = TextRun {
        len: 10,
        font: gpui::font("Sans"),
        color: gpui::black(),
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    let code = gpui::font("Mono");
    let runs = runs_for(
        "ab\u{a0}cd efgh",
        &base,
        &code,
        &[chip(0, 2..7)],
        None,
        None,
        gpui::black(),
    );
    let lens: Vec<usize> = runs.iter().map(|run| run.len).collect();
    assert_eq!(lens, vec![2, 5, 4]);
    assert_eq!(runs[1].font.family, code.family);
    assert_eq!(runs[0].font.family, base.font.family);
}

#[gpui::test]
fn word_and_line_navigation_deletion_and_input_handler_paste(cx: &mut TestAppContext) {
    let (input, cx) = input(false, cx);
    // InputHandler::paste (used by gpui_web's DOM paste event) inserts plain text cleanly.
    input.update_in(cx, |input, window, cx| {
        gpui::EntityInputHandler::paste(
            input,
            ClipboardItem::new_string("hello world foo".into()),
            window,
            cx,
        );
    });
    assert_eq!(text(&input, cx), "hello world foo");

    // Word jump back and forward, and delete previous word.
    cx.dispatch_action(WordLeft);
    cx.dispatch_action(DeleteToPreviousWordStart);
    assert_eq!(text(&input, cx), "hello foo");

    // Select to beginning of line and replace.
    cx.dispatch_action(End);
    cx.dispatch_action(SelectToBeginningOfLine);
    cx.executor().advance_clock(UNDO_GROUP_INTERVAL * 2);
    cx.simulate_input("replaced");
    assert_eq!(text(&input, cx), "replaced");

    // Delete to beginning of line and undo: the cursor is back, with nothing selected, and
    // the next undo goes on to the edit before.
    cx.dispatch_action(DeleteToBeginningOfLine);
    assert_eq!(text(&input, cx), "");
    cx.dispatch_action(Undo);
    assert_eq!(text(&input, cx), "replaced");
    assert!(!input.read_with(cx, |input, _| input.has_selection()));
    cx.dispatch_action(Undo);
    assert_eq!(text(&input, cx), "hello foo");
    cx.dispatch_action(Redo);
    assert_eq!(text(&input, cx), "replaced");

    // Delete to next word end from start.
    cx.dispatch_action(Home);
    cx.dispatch_action(DeleteToNextWordEnd);
    assert_eq!(text(&input, cx), "");
}

#[gpui::test]
fn cursor_blinks_only_when_focused_and_window_is_active(cx: &mut TestAppContext) {
    let (input, cx) = input(true, cx);
    cx.run_until_parked();
    assert!(input.read_with(cx, |input, _| input.is_blinking && input.cursor_visible));

    // Blurring the input stops blinking and hides the cursor immediately.
    cx.update(|window, cx| window.blur(cx));
    cx.run_until_parked();
    assert!(input.read_with(cx, |input, _| !input.is_blinking && !input.cursor_visible));

    // Refocusing resumes blinking while the window is active.
    let focus = input.read_with(cx, |input, cx| input.focus_handle(cx));
    cx.update(|window, cx| window.focus(&focus, cx));
    cx.run_until_parked();
    assert!(input.read_with(cx, |input, _| input.is_blinking && input.cursor_visible));

    // Deactivating the window stops blinking and hides the cursor even while the handle stays focused.
    cx.deactivate_window();
    cx.run_until_parked();
    assert!(input.read_with(cx, |input, _| !input.is_blinking && !input.cursor_visible));

    // Reactivating resumes blinking automatically.
    cx.update(|window, _| window.activate_window());
    cx.run_until_parked();
    assert!(input.read_with(cx, |input, _| input.is_blinking && input.cursor_visible));
}

#[gpui::test]
fn a_dimmed_range_moves_with_edits_before_it_and_clears_when_touched(cx: &mut TestAppContext) {
    let (input, cx) = input(false, cx);
    input.update(cx, |input, cx| {
        input.set_text("before volatile after", cx);
        input.set_dimmed_range(Some(7..15), cx);
        input.replace_text(0..0, "xx", cx);
        assert_eq!(input.dimmed_range(), Some(9..17));
        input.replace_text(17..17, "!", cx);
        assert_eq!(input.dimmed_range(), Some(9..17));
        input.replace_text(9..10, "V", cx);
        assert_eq!(input.dimmed_range(), None);
    });
}

#[test]
fn dimmed_runs_use_the_dimmed_text_color() {
    let base = TextRun {
        len: 6,
        font: gpui::font("Sans"),
        color: gpui::black(),
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    let runs = runs_for(
        "abcdef",
        &base,
        &gpui::font("Mono"),
        &[],
        None,
        Some(2..4),
        gpui::black().opacity(0.45),
    );
    assert_eq!(
        runs.iter().map(|run| run.len).collect::<Vec<_>>(),
        [2, 2, 2]
    );
    assert_eq!(runs[0].color, gpui::black());
    assert_eq!(runs[1].color, gpui::black().opacity(0.45));
    assert_eq!(runs[2].color, gpui::black());
}
