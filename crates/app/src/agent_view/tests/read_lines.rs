//! Tests of what an opened read shows under its row, whatever its agent sent of it.

use agentz_protocol::browser_files::{BrowserFilesRequest, BrowserFilesResponse};
use base64::Engine as _;

use super::tool_calls::completed_call;
use super::*;

fn read(id: &str, text: Option<&str>) -> Entry {
    let mut read = completed_call(id, "Read", acp::ToolKind::Read, None);
    read.locations = vec!["/tmp/demo/cart.rs".into()];
    read.location_lines = vec![Some(2)];
    read.raw_input = Some("{\"offset\": 2, \"limit\": 2}".into());
    read.text = text.map(String::from).into_iter().collect();
    Entry::ToolCall(read)
}

/// Shows the read, with the machine's file answering, and counts the panel tabs it asks for.
fn show(entry: Entry, cx: &mut TestAppContext) -> (Rc<RefCell<usize>>, &mut VisualTestContext) {
    let (view, cx) = open(2, false, cx);
    let client = view.read_with(cx, |view, _| view.client.clone());
    client.update(cx, |client, _| {
        client.answer_for_test(|request| match request {
            Request::BrowserFiles(BrowserFilesRequest::ReadFile { path, .. }) => {
                assert_eq!(path, &PathBuf::from("/tmp/demo/cart.rs"));
                Some(Response::BrowserFiles(BrowserFilesResponse::File {
                    name: "cart.rs".into(),
                    data: base64::engine::general_purpose::STANDARD
                        .encode("one\ntwo\nthree\nfour\n"),
                }))
            }
            _ => None,
        })
    });
    let opened = Rc::new(RefCell::new(0));
    cx.update(|_, cx| {
        let opened = opened.clone();
        cx.subscribe(&view, move |_, event: &AgentViewEvent, _| {
            if matches!(event, AgentViewEvent::OpenFile { .. }) {
                *opened.borrow_mut() += 1;
            }
        })
        .detach();
    });
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    thread.update(cx, |thread, cx| {
        thread.set_entries_for_test(
            vec![
                Entry::UserMessage("Look".into()),
                entry,
                Entry::AgentMessage("Done.".into()),
            ],
            cx,
        )
    });
    cx.run_until_parked();
    open_work(&view, cx);
    (opened, cx)
}

/// A read opens to the lines the agent sent, in place, and never in the panel.
#[gpui::test]
fn a_read_opens_to_the_lines_the_agent_sent(cx: &mut TestAppContext) {
    let (opened, cx) = show(read("sent", Some("2→two\n3→three")), cx);
    click("tool-call-row-1", cx);
    assert!(cx.debug_bounds("read-line-1-1").is_some());
    assert!(cx.debug_bounds("read-line-1-2").is_none());
    assert!(cx.debug_bounds("read-from-file-1").is_none());
    assert_eq!(*opened.borrow(), 0);
    click("tool-call-row-1", cx);
    assert!(cx.debug_bounds("read-lines-1").is_none());
}

/// An agent that says only how much it read has its lines read from the file, saying so.
#[gpui::test]
fn a_read_without_lines_shows_the_files(cx: &mut TestAppContext) {
    let (opened, cx) = show(read("counted", Some("2 lines")), cx);
    click("tool-call-row-1", cx);
    assert!(cx.debug_bounds("read-line-1-1").is_some());
    assert!(cx.debug_bounds("read-line-1-2").is_none());
    assert!(cx.debug_bounds("read-from-file-1").is_some());
    assert_eq!(*opened.borrow(), 0);
}
