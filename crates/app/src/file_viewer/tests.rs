use std::cell::RefCell;
use std::rc::Rc;

use agentz_protocol::browser_files::{BrowserFilesRequest, BrowserFilesResponse};
use agentz_protocol::{Request, Response};
use base64::Engine as _;
use gpui::{Entity, Modifiers, MouseButton, Point, TestAppContext, VisualTestContext, point};

use super::find::find_matches;
use super::*;
use crate::machines::MachineId;

#[test]
fn a_file_splits_into_its_lines_and_binary_isnt_text() {
    let content = |bytes: &[u8]| {
        let encoded = base64::engine::general_purpose::STANDARD.encode(bytes);
        decode(&encoded).ok().map(|(content, _)| content)
    };
    assert_eq!(
        content(b"one\r\n\ttwo\n"),
        Some(Content::Text(FileText::new("one\r\n\ttwo\n".into())))
    );
    assert_eq!(content(b"PNG\0\x01"), Some(Content::Binary));
    assert_eq!(content(&[0xff, 0xfe, b'a']), Some(Content::Binary));
}

#[test]
fn find_ignores_case_and_finds_each_match() {
    let text = FileText::new("let Total = total;\nnone".into());
    assert_eq!(find_matches(&text, "total"), [(0, 4..9), (0, 12..17)]);
    assert!(find_matches(&text, "").is_empty());
    let text = FileText::new("Привет\nGröße".into());
    assert_eq!(find_matches(&text, "привет"), [(0, 0..12)]);
    assert_eq!(find_matches(&text, "GRÖßE"), [(1, 0..7)]);
}

pub(super) fn open_viewer<'a>(
    path: &str,
    text: &'static str,
    cx: &'a mut TestAppContext,
) -> (Entity<FileViewer>, &'a mut VisualTestContext) {
    open_changing_viewer(path, &Rc::new(RefCell::new(text.to_string())), cx)
}

/// A viewer of a file that reads as `text` is at the time.
fn open_changing_viewer<'a>(
    path: &str,
    text: &Rc<RefCell<String>>,
    cx: &'a mut TestAppContext,
) -> (Entity<FileViewer>, &'a mut VisualTestContext) {
    let text = text.clone();
    let client = cx.update(|cx| {
        crate::init_for_test(cx);
        let client = ServerClient::new_for_test(MachineId::Local, "This Mac".into(), cx);
        client.update(cx, |client, cx| {
            client.set_online_for_test(cx);
            client.answer_for_test(move |request| match request {
                Request::BrowserFiles(BrowserFilesRequest::ReadFile { path, known }) => {
                    let text = text.borrow();
                    Some(Response::BrowserFiles(
                        if known.as_deref() == Some(&content_hash(text.as_bytes())) {
                            BrowserFilesResponse::Unchanged
                        } else {
                            BrowserFilesResponse::File {
                                name: path.display().to_string(),
                                data: base64::engine::general_purpose::STANDARD
                                    .encode(text.as_bytes()),
                            }
                        },
                    ))
                }
                _ => None,
            })
        });
        crate::machines::init_for_test(vec![client.clone()], cx);
        client
    });
    let path = PathBuf::from(path);
    let (viewer, cx) = cx.add_window_view(|_, cx| FileViewer::new(client, None, path, None, cx));
    let focus = viewer.read_with(cx, |viewer, cx| viewer.focus_handle(cx));
    cx.update(|window, cx| window.focus(&focus, cx));
    cx.run_until_parked();
    (viewer, cx)
}

fn line_center(line: usize, cx: &mut VisualTestContext) -> Point<Pixels> {
    let selector = format!("file-line-{line}");
    cx.debug_bounds(Box::leak(selector.into_boxed_str()))
        .unwrap_or_else(|| panic!("line {line} is shown"))
        .center()
}

fn click_line(line: usize, modifiers: Modifiers, cx: &mut VisualTestContext) {
    let center = line_center(line, cx);
    cx.simulate_click(center, modifiers);
    cx.run_until_parked();
}

type SentLines = Rc<RefCell<Vec<(PathBuf, RangeInclusive<usize>, String)>>>;

/// What the viewer sends to the composer.
fn sent_lines(viewer: &Entity<FileViewer>, cx: &mut VisualTestContext) -> SentLines {
    let sent = SentLines::default();
    cx.update(|_, cx| {
        let sent = sent.clone();
        cx.subscribe(viewer, move |_, event: &FileViewerEvent, _| {
            let FileViewerEvent::AddToPrompt { path, lines, text } = event else {
                return;
            };
            sent.borrow_mut()
                .push((path.clone(), lines.clone(), text.clone()));
        })
        .detach();
    });
    sent
}

/// Opens the menu there and waits the frames after which it has the focus.
fn right_click(position: Point<Pixels>, cx: &mut VisualTestContext) {
    cx.simulate_mouse_down(position, MouseButton::Right, Modifiers::none());
    cx.simulate_mouse_up(position, MouseButton::Right, Modifiers::none());
    for _ in 0..3 {
        cx.update(|window, cx| window.simulate_next_frame(cx));
        cx.run_until_parked();
    }
}

fn choose(entry: &'static str, cx: &mut VisualTestContext) {
    let entry = cx.debug_bounds(entry).expect("the menu's entry");
    cx.simulate_click(entry.center(), Modifiers::none());
    cx.run_until_parked();
}

fn copied(cx: &mut VisualTestContext) -> Option<String> {
    cx.read_from_clipboard().and_then(|item| item.text())
}

/// A click and a shift-click select lines; ⌘L sends them, counted from 1, with their text.
#[gpui::test]
fn selected_lines_go_to_the_prompt(cx: &mut TestAppContext) {
    let (viewer, cx) = open_viewer("/tmp/demo/pay.ts", "a\nb\nc\nd\n", cx);
    let sent = sent_lines(&viewer, cx);
    click_line(2, Modifiers::none(), cx);
    click_line(3, Modifiers::shift(), cx);
    assert_eq!(
        viewer.read_with(cx, |viewer, _| viewer.selection().map(|s| s.range())),
        Some(1..=2)
    );
    assert!(cx.debug_bounds("file-viewer-add-to-prompt").is_some());
    cx.simulate_keystrokes(text_input::secondary!("l"));
    assert_eq!(
        *sent.borrow(),
        [(PathBuf::from("/tmp/demo/pay.ts"), 2..=3, "b\nc".to_string())]
    );
}

/// A right click opens a menu of what the keys do: over the selected lines for them, over
/// another line for that one. What there's nothing for does nothing, and the menu gives the
/// keys back.
#[gpui::test]
fn a_right_click_has_what_the_keys_do(cx: &mut TestAppContext) {
    let (viewer, cx) = open_viewer("/tmp/demo/pay.ts", "a\nb\nc\nd\n", cx);
    let sent = sent_lines(&viewer, cx);
    let page = cx.debug_bounds("file-viewer").expect("the viewer");
    let blank = point(page.center().x, page.bottom() - px(10.));
    for entry in ["MENU_ITEM-Copy", "MENU_ITEM-Add to Prompt"] {
        right_click(blank, cx);
        choose(entry, cx);
        cx.simulate_keystrokes("escape");
        cx.run_until_parked();
    }
    assert_eq!(copied(cx), None);
    assert!(sent.borrow().is_empty());
    let has_focus = viewer.update_in(cx, |viewer, window, _| {
        viewer.menu.is_none() && viewer.focus_handle.is_focused(window)
    });
    assert!(has_focus);

    click_line(2, Modifiers::none(), cx);
    click_line(3, Modifiers::shift(), cx);
    right_click(line_center(3, cx), cx);
    choose("MENU_ITEM-Copy", cx);
    assert_eq!(copied(cx).as_deref(), Some("b\nc"));

    right_click(line_center(1, cx), cx);
    choose("MENU_ITEM-Add to Prompt", cx);
    let first = (PathBuf::from("/tmp/demo/pay.ts"), 1..=1, "a".to_string());
    assert_eq!(*sent.borrow(), [first]);
    // As in a terminal's thread.
    viewer.update(cx, |viewer, _| viewer.set_has_composer(false));
    right_click(line_center(1, cx), cx);
    choose("MENU_ITEM-Add to Prompt", cx);
    assert_eq!(sent.borrow().len(), 1);

    right_click(line_center(1, cx), cx);
    choose("MENU_ITEM-Go to Line…", cx);
    cx.simulate_input("4");
    cx.simulate_keystrokes("enter");
    assert_eq!(
        viewer.read_with(cx, |viewer, _| viewer.selection().map(|s| s.range())),
        Some(3..=3)
    );
}

/// In a preview the menu copies the text selected there, and Go to Line shows its lines.
#[gpui::test]
fn a_right_click_in_a_preview_copies_its_text(cx: &mut TestAppContext) {
    let (viewer, cx) = open_viewer("/tmp/demo/README.md", "alpha beta gamma\n", cx);
    let page = cx.debug_bounds("file-viewer").expect("the viewer");
    let header = cx.debug_bounds("file-viewer-header").expect("its header");
    let word = point(page.left() + px(26.), header.bottom() + px(26.));
    cx.simulate_event(gpui::MouseDownEvent {
        button: MouseButton::Left,
        position: word,
        modifiers: Modifiers::none(),
        click_count: 2,
        first_mouse: false,
    });
    cx.simulate_event(gpui::MouseUpEvent {
        button: MouseButton::Left,
        position: word,
        modifiers: Modifiers::none(),
        click_count: 2,
    });
    cx.run_until_parked();
    right_click(word, cx);
    choose("MENU_ITEM-Copy", cx);
    assert_eq!(copied(cx).as_deref(), Some("alpha"));

    right_click(word, cx);
    choose("MENU_ITEM-Go to Line…", cx);
    assert!(!viewer.read_with(cx, |viewer, _| viewer.is_preview()));
    assert!(cx.debug_bounds("file-viewer-find").is_some());
}

/// Where there's no right button a long press on a line opens the menu.
#[gpui::test]
fn a_long_press_opens_the_menu(cx: &mut TestAppContext) {
    let (viewer, cx) = open_viewer("/tmp/demo/pay.ts", "a\nb\nc\n", cx);
    cx.simulate_resize(gpui::size(px(390.), px(800.)));
    cx.run_until_parked();
    let position = line_center(2, cx);
    let touch = |phase: gpui::TouchPhase, cx: &mut VisualTestContext| {
        cx.simulate_event(gpui::TouchEvent {
            id: gpui::TouchId(1),
            phase,
            position,
            predicted_position: None,
            force: None,
        });
    };
    touch(gpui::TouchPhase::Started, cx);
    let duration = gpui::GestureTuning::default().long_press_duration;
    cx.executor()
        .advance_clock(duration + Duration::from_millis(1));
    cx.run_until_parked();
    touch(gpui::TouchPhase::Ended, cx);
    cx.run_until_parked();
    let from_touch = viewer.read_with(cx, |viewer, _| {
        viewer.menu.as_ref().map(|menu| menu.from_touch)
    });
    assert_eq!(from_touch, Some(true));
    choose("MENU_ITEM-Copy", cx);
    assert_eq!(copied(cx).as_deref(), Some("b"));
}

/// Markdown opens as its preview; the toggle shows its lines, and a line asked for shows
/// them too.
#[gpui::test]
fn markdown_opens_as_its_preview(cx: &mut TestAppContext) {
    let (viewer, cx) = open_viewer("/tmp/demo/README.md", "# Title\n\nSome text\n", cx);
    assert!(viewer.read_with(cx, |viewer, _| viewer.is_preview()));
    assert!(cx.debug_bounds("file-line-1").is_none());
    cx.simulate_keystrokes(text_input::secondary!("shift-v"));
    assert!(!viewer.read_with(cx, |viewer, _| viewer.is_preview()));
    cx.run_until_parked();
    assert!(cx.debug_bounds("file-line-1").is_some());

    cx.simulate_keystrokes(text_input::secondary!("shift-v"));
    viewer.update(cx, |viewer, cx| viewer.go_to_line(3, cx));
    cx.run_until_parked();
    assert!(!viewer.read_with(cx, |viewer, _| viewer.is_preview()));
    assert_eq!(
        viewer.read_with(cx, |viewer, _| viewer.selection().map(|s| s.range())),
        Some(2..=2)
    );
}

/// ⌘F finds as it's typed, Enter goes on to the next match, and Escape closes it.
#[gpui::test]
fn find_steps_through_matches(cx: &mut TestAppContext) {
    let (viewer, cx) = open_viewer("/tmp/demo/a.txt", "pay\nno\nPay here\n", cx);
    cx.simulate_keystrokes(text_input::secondary!("f"));
    cx.simulate_input("pay");
    cx.run_until_parked();
    let current = |viewer: &Entity<FileViewer>, cx: &mut VisualTestContext| {
        viewer.read_with(cx, |viewer, _| {
            let find = viewer.find.as_ref()?;
            Some((find.matches.len(), find.current?))
        })
    };
    assert_eq!(current(&viewer, cx), Some((2, 0)));
    viewer.read_with(cx, |viewer, _| {
        let find = viewer.find.as_ref().expect("the field");
        assert_eq!(find.count("pay"), "1/2");
        assert_eq!(find.count(""), "", "nothing is missing before it's typed");
    });
    cx.simulate_keystrokes("enter");
    assert_eq!(current(&viewer, cx), Some((2, 1)));
    // ‹ goes back, as the other find bars' does.
    let previous = cx
        .debug_bounds("file-viewer-find-previous")
        .expect("the previous match's button");
    cx.simulate_click(previous.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    assert_eq!(current(&viewer, cx), Some((2, 0)));
    cx.simulate_keystrokes("escape");
    assert!(viewer.read_with(cx, |viewer, _| viewer.find.is_none()));
}

/// The file read again keeps the match shown, though lines came before it.
#[gpui::test]
fn find_stays_at_its_match_as_the_file_is_read_again(cx: &mut TestAppContext) {
    let text = Rc::new(RefCell::new("pay\npay\npay\n".to_string()));
    let (viewer, cx) = open_changing_viewer("/tmp/demo/a.txt", &text, cx);
    cx.simulate_keystrokes(text_input::secondary!("f"));
    cx.simulate_input("pay");
    cx.simulate_keystrokes("enter enter");
    let current = |cx: &mut VisualTestContext| {
        viewer.read_with(cx, |viewer, _| viewer.find.as_ref()?.current)
    };
    assert_eq!(current(cx), Some(2));
    text.borrow_mut().push_str("more\n");
    viewer.update(cx, |viewer, cx| viewer.reload(cx));
    cx.run_until_parked();
    assert_eq!(current(cx), Some(2));
    // As it was, it isn't sent again, and stays.
    viewer.update(cx, |viewer, cx| viewer.reload(cx));
    cx.run_until_parked();
    viewer.read_with(cx, |viewer, _| {
        assert_eq!(viewer.text().map(FileText::line_count), Some(4));
        assert!(viewer.colors.is_some() && !viewer.is_loading);
    });
    assert_eq!(current(cx), Some(2));
}

/// A link to a line the file has only since it was last read lands there.
#[gpui::test]
fn a_line_the_file_grew_to_shows(cx: &mut TestAppContext) {
    let text = Rc::new(RefCell::new("one\n".to_string()));
    let (viewer, cx) = open_changing_viewer("/tmp/demo/a.txt", &text, cx);
    text.borrow_mut().push_str("two\nthree\n");
    viewer.update(cx, |viewer, cx| {
        viewer.reload(cx);
        viewer.go_to_line(3, cx);
    });
    cx.run_until_parked();
    assert_eq!(
        viewer.read_with(cx, |viewer, _| viewer.selection().map(|s| s.range())),
        Some(2..=2)
    );
}

/// Read again once its machine is back, and once its tab shows again, but not while hidden.
#[gpui::test]
fn it_reads_again_when_it_can_be_seen(cx: &mut TestAppContext) {
    let text = Rc::new(RefCell::new("one\n".to_string()));
    let (viewer, cx) = open_changing_viewer("/tmp/demo/a.txt", &text, cx);
    let client = viewer.read_with(cx, |viewer, _| viewer.client.clone());
    let reconnect = |cx: &mut VisualTestContext| {
        client.update(cx, |client, cx| {
            client.set_status_for_test(crate::server_client::MachineStatus::Connecting, cx)
        });
        cx.run_until_parked();
        client.update(cx, |client, cx| client.set_online_for_test(cx));
        cx.run_until_parked();
    };
    let count = |cx: &mut VisualTestContext| viewer.read_with(cx, |viewer, _| viewer.line_count());

    text.borrow_mut().push_str("two\n");
    reconnect(cx);
    assert_eq!(count(cx), 2);

    text.borrow_mut().push_str("three\n");
    viewer.update(cx, |viewer, cx| viewer.set_shown(false, cx));
    reconnect(cx);
    assert_eq!(count(cx), 2);
    viewer.update(cx, |viewer, cx| viewer.set_shown(true, cx));
    cx.run_until_parked();
    assert_eq!(count(cx), 3);
}

/// An error, which names the file's path, stays inside a narrow panel.
#[gpui::test]
fn an_error_stays_inside_a_narrow_panel(cx: &mut TestAppContext) {
    let (viewer, cx) = open_viewer("/tmp/demo/a.txt", "one\n", cx);
    let bounds = |width: f32, cx: &mut VisualTestContext| {
        cx.simulate_resize(gpui::size(px(width), px(600.)));
        cx.run_until_parked();
        cx.debug_bounds("file-viewer-message").expect("the error")
    };
    viewer.update(cx, |viewer, cx| {
        let error = "Couldn't read the file: reading /tmp/demo/a.txt: No such file or directory";
        viewer.set_content(Content::Error(error.into()), cx);
    });
    let wide = bounds(1200., cx);
    let narrow = bounds(300., cx);
    assert!(narrow.left() >= px(0.) && narrow.right() <= px(300.));
    assert!(narrow.size.height > wide.size.height, "it wraps");
}

/// Lines grow with the text size, so larger text isn't cut off between them.
#[gpui::test]
fn lines_are_as_tall_as_their_text(cx: &mut TestAppContext) {
    let (_, cx) = open_viewer("/tmp/demo/a.txt", "one\ntwo\n", cx);
    let height =
        |cx: &mut VisualTestContext| cx.debug_bounds("file-line-1").map(|line| line.size.height);
    assert_eq!(height(cx), Some(px(21.)));
    cx.update(|window, _| {
        window.set_rem_size(px(32.));
        window.refresh();
    });
    cx.run_until_parked();
    assert_eq!(height(cx), Some(px(42.)));
}

/// A preview scrolled down is still there after another tab showed in its place.
#[gpui::test]
fn a_preview_keeps_its_place(cx: &mut TestAppContext) {
    let paragraphs = "Some text\n\n".repeat(200);
    let text = Rc::new(RefCell::new(paragraphs));
    let (viewer, cx) = open_changing_viewer("/tmp/demo/README.md", &text, cx);
    let place = |cx: &mut VisualTestContext| {
        viewer.read_with(cx, |viewer, _| viewer.preview_scroll.offset().y)
    };
    let middle = cx.debug_bounds("file-viewer").expect("the viewer").center();
    cx.simulate_event(gpui::ScrollEvent {
        position: middle,
        delta: gpui::ScrollDelta::Pixels(gpui::point(px(0.), px(-500.))),
        ..Default::default()
    });
    cx.run_until_parked();
    assert_eq!(place(cx), px(-500.));
    // Its lines take the preview's place for a while.
    for _ in 0..2 {
        cx.simulate_keystrokes(text_input::secondary!("shift-v"));
        cx.run_until_parked();
    }
    assert!(viewer.read_with(cx, |viewer, _| viewer.is_preview()));
    assert_eq!(place(cx), px(-500.));
}
