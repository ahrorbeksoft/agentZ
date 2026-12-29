//! Tests of files named in messages (`design/small-and-wide`, topic 26 A).

use std::cell::RefCell;
use std::rc::Rc;

use super::super::AgentViewEvent;
use super::*;

/// Where the message's text starts, on its first row.
fn on_text(x: f32, cx: &mut VisualTestContext) -> gpui::Point<Pixels> {
    let text = cx.debug_bounds("inner").expect("the message's text");
    gpui::point(text.left() + px(x), text.top() + px(10.))
}

fn show_message<'a>(
    message: &str,
    cx: &'a mut TestAppContext,
) -> (Entity<AgentView>, &'a mut VisualTestContext) {
    let (view, cx) = open(2, false, cx);
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    thread.update(cx, |thread, cx| {
        thread.set_entries_for_test(vec![Entry::UserMessage(message.to_string())], cx)
    });
    cx.run_until_parked();
    (view, cx)
}

/// A file's chip opens the file there, at the line the agent gave; its folder shows once the
/// mouse has rested on it, and goes as the mouse does.
#[gpui::test]
fn a_file_chip_shows_its_folder_and_opens_it(cx: &mut TestAppContext) {
    let (view, cx) = show_message(
        "[pay.ts](src/lib/pay.ts:8) is where the request is, and nowhere else.",
        cx,
    );
    let opened = Rc::new(RefCell::new(Vec::new()));
    cx.update(|_, cx| {
        let opened = opened.clone();
        cx.subscribe(&view, move |_, event: &AgentViewEvent, _| {
            if let AgentViewEvent::OpenFile { path, line } = event {
                opened.borrow_mut().push((path.clone(), *line));
            }
        })
        .detach();
    });
    let none = gpui::Modifiers::none();
    // On the icon, on the name, and on the line after it.
    let chip = on_text(30., cx);
    cx.simulate_mouse_move(chip, None, none);
    cx.run_until_parked();
    assert!(cx.debug_bounds("file-hover-folder").is_none());
    cx.executor()
        .advance_clock(std::time::Duration::from_millis(600));
    cx.run_until_parked();
    assert!(cx.debug_bounds("file-hover-folder").is_some());
    let past = on_text(300., cx);
    cx.simulate_mouse_move(past, None, none);
    cx.run_until_parked();
    assert!(cx.debug_bounds("file-hover-folder").is_none());

    for x in [4., 30., 70.] {
        let place = on_text(x, cx);
        cx.simulate_mouse_move(place, None, none);
        cx.executor()
            .advance_clock(std::time::Duration::from_millis(600));
        cx.run_until_parked();
        assert!(cx.debug_bounds("file-hover-folder").is_some());
        cx.simulate_click(place, none);
        cx.run_until_parked();
        assert!(cx.debug_bounds("file-hover-folder").is_none());
    }
    let opened = opened.borrow();
    assert_eq!(opened.len(), 3);
    for (path, line) in opened.iter() {
        assert!(path.ends_with("src/lib/pay.ts"), "{path:?}");
        assert_eq!(*line, Some(8));
    }
}

/// Copying gives a chip as the agent wrote it, and a link that says something else keeps its
/// words, as a folder's does.
#[gpui::test]
fn a_file_chip_copies_as_written(cx: &mut TestAppContext) {
    let (view, cx) = show_message(
        "In `x` and [`src/lib/pay.ts:8`](src/lib/pay.ts:8), [the page](src/page.tsx), [src](src/).",
        cx,
    );
    let markdown = view.read_with(cx, |view, _| view.markdowns[&(0, 0)].clone());
    let start = on_text(1., cx);
    cx.simulate_click(start, gpui::Modifiers::none());
    let focus = markdown.read_with(cx, |markdown, cx| markdown.focus_handle(cx));
    cx.update(|window, cx| window.focus(&focus, cx));
    cx.simulate_mouse_down(start, gpui::MouseButton::Left, gpui::Modifiers::none());
    let end = on_text(700., cx);
    cx.simulate_mouse_move(end, gpui::MouseButton::Left, gpui::Modifiers::none());
    cx.simulate_mouse_up(end, gpui::MouseButton::Left, gpui::Modifiers::none());
    cx.simulate_keystrokes(text_input::secondary!("c"));
    cx.run_until_parked();
    let copied = cx
        .read_from_clipboard()
        .and_then(|item| item.text())
        .unwrap_or_default();
    assert!(
        copied.contains("x and src/lib/pay.ts:8, the page, src."),
        "{copied}"
    );
}

/// A file named in backticks opens as a chip does once its machine says it's there, and one
/// that isn't there yet is asked for again as the turn ends.
#[gpui::test]
fn a_file_in_backticks_opens_once_it_is_there(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    let (thread, client) = view.read_with(cx, |view, _| (view.thread.clone(), view.client.clone()));
    let is_written = Rc::new(std::cell::Cell::new(false));
    client.update(cx, |client, _| {
        let is_written = is_written.clone();
        client.answer_for_test(move |request| {
            let Request::ExistingFiles(paths) = request else {
                return None;
            };
            Some(Response::ExistingFiles(if is_written.get() {
                paths.clone()
            } else {
                Vec::new()
            }))
        })
    });
    let opened = Rc::new(RefCell::new(Vec::new()));
    cx.update(|_, cx| {
        let opened = opened.clone();
        cx.subscribe(&view, move |_, event: &AgentViewEvent, _| {
            if let AgentViewEvent::OpenFile { path, line } = event {
                opened.borrow_mut().push((path.clone(), *line));
            }
        })
        .detach();
    });
    let set_working = |is_working: bool, cx: &mut VisualTestContext| {
        thread.update(cx, |thread, cx| thread.set_working_for_test(is_working, cx));
        cx.executor()
            .advance_clock(std::time::Duration::from_millis(300));
        cx.run_until_parked();
    };
    thread.update(cx, |thread, cx| {
        thread.set_entries_for_test(
            vec![Entry::AgentMessage(
                "`src/lib/pay.ts:8` is where the request will be.".into(),
            )],
            cx,
        )
    });
    set_working(true, cx);
    let on_the_name = |cx: &mut VisualTestContext| {
        let message = cx.debug_bounds("agent-message-0").expect("the message");
        gpui::point(message.left() + px(60.), message.top() + px(16.))
    };
    let place = on_the_name(cx);
    cx.simulate_click(place, gpui::Modifiers::none());
    assert!(opened.borrow().is_empty(), "it isn't there yet");

    is_written.set(true);
    set_working(false, cx);
    let place = on_the_name(cx);
    cx.simulate_click(place, gpui::Modifiers::none());
    cx.run_until_parked();
    let opened = opened.borrow();
    assert_eq!(opened.len(), 1);
    assert!(opened[0].0.ends_with("src/lib/pay.ts"));
    assert_eq!(opened[0].1, Some(8));
}

/// A thread drawn before its machine is there asks once it is, with no turn to wait for.
#[gpui::test]
fn files_in_backticks_wait_for_their_machine(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    let (thread, client) = view.read_with(cx, |view, _| (view.thread.clone(), view.client.clone()));
    let asked = |cx: &mut VisualTestContext| {
        cx.executor()
            .advance_clock(std::time::Duration::from_millis(300));
        cx.run_until_parked();
        client.read_with(cx, |client, _| {
            client
                .sent_for_test()
                .iter()
                .filter(|request| matches!(request, Request::ExistingFiles(_)))
                .count()
        })
    };
    client.update(cx, |client, cx| {
        client.set_status_for_test(crate::server_client::MachineStatus::Connecting, cx)
    });
    thread.update(cx, |thread, cx| {
        thread.set_entries_for_test(vec![Entry::AgentMessage("See `src/pay.ts`.".into())], cx)
    });
    cx.run_until_parked();
    assert_eq!(asked(cx), 0);
    client.update(cx, |client, cx| client.set_online_for_test(cx));
    cx.run_until_parked();
    assert_eq!(asked(cx), 1);
}
