use agentz_protocol::browser_files::{BrowserFilesRequest, BrowserFilesResponse};
use agentz_protocol::spaces::SpacesSnapshot;
use agentz_protocol::{Request, Response};
use base64::Engine as _;
use gpui::{Entity, Modifiers, TestAppContext, VisualTestContext};

use super::find::find_matches;
use super::*;
use crate::machines::MachineId;

#[test]
fn a_file_splits_into_its_lines_and_binary_isnt_text() {
    let encode = |bytes: &[u8]| base64::engine::general_purpose::STANDARD.encode(bytes);
    assert_eq!(
        decode(&encode(b"one\r\n\ttwo\n")).ok(),
        Some(Content::Text(vec!["one".into(), "\ttwo".into()]))
    );
    assert_eq!(decode(&encode(b"PNG\0\x01")).ok(), Some(Content::Binary));
    assert_eq!(
        decode(&encode(&[0xff, 0xfe, b'a'])).ok(),
        Some(Content::Binary)
    );
}

#[test]
fn find_ignores_case_and_finds_each_match() {
    let lines: Vec<SharedString> = vec!["let Total = total;".into(), "none".into()];
    assert_eq!(find_matches(&lines, "total"), [(0, 4..9), (0, 12..17)]);
    assert!(find_matches(&lines, "").is_empty());
}

fn open_viewer<'a>(
    path: &str,
    text: &'static str,
    cx: &'a mut TestAppContext,
) -> (Entity<FileViewer>, &'a mut VisualTestContext) {
    let client = cx.update(|cx| {
        crate::init_for_test(cx);
        let client = ServerClient::new_for_test(
            MachineId::Local,
            "This Mac".into(),
            SpacesSnapshot::default(),
            cx,
        );
        client.update(cx, |client, cx| {
            client.set_online_for_test(cx);
            client.answer_for_test(move |request| match request {
                Request::BrowserFiles(BrowserFilesRequest::ReadFile(path)) => {
                    Some(Response::BrowserFiles(BrowserFilesResponse::File {
                        name: path.display().to_string(),
                        data: base64::engine::general_purpose::STANDARD.encode(text),
                    }))
                }
                _ => None,
            })
        });
        crate::machines::init_for_test(vec![client.clone()], cx);
        client
    });
    let path = PathBuf::from(path);
    let (viewer, cx) = cx.add_window_view(|_, cx| FileViewer::new(client, None, path, cx));
    let focus = viewer.read_with(cx, |viewer, cx| viewer.focus_handle(cx));
    cx.update(|window, cx| window.focus(&focus, cx));
    cx.run_until_parked();
    (viewer, cx)
}

fn click_line(line: usize, modifiers: Modifiers, cx: &mut VisualTestContext) {
    let selector = format!("file-line-{line}");
    let bounds = cx
        .debug_bounds(Box::leak(selector.into_boxed_str()))
        .unwrap_or_else(|| panic!("line {line} is shown"));
    cx.simulate_click(bounds.center(), modifiers);
    cx.run_until_parked();
}

/// A click and a shift-click select lines; ⌘L sends them, counted from 1, with their text.
#[gpui::test]
fn selected_lines_go_to_the_prompt(cx: &mut TestAppContext) {
    let (viewer, cx) = open_viewer("/tmp/demo/pay.ts", "a\nb\nc\nd\n", cx);
    let sent = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    cx.update(|_, cx| {
        let sent = sent.clone();
        cx.subscribe(&viewer, move |_, event: &FileViewerEvent, _| {
            let FileViewerEvent::AddToPrompt { path, lines, text } = event;
            sent.borrow_mut()
                .push((path.clone(), lines.clone(), text.clone()));
        })
        .detach();
    });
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
    cx.simulate_keystrokes("enter");
    assert_eq!(current(&viewer, cx), Some((2, 1)));
    cx.simulate_keystrokes("escape");
    assert!(viewer.read_with(cx, |viewer, _| viewer.find.is_none()));
}
