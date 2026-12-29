//! A long thread held as a window (`thread_entity::window`): its older entries come as the
//! conversation is scrolled to its top, and a tool call's body as the call is opened.

use std::cell::RefCell;
use std::rc::Rc;

use agentz_protocol::thread::{ElidedBody, EntryPage, TurnOutline};
use gpui::ListOffset;

use super::*;

/// `turns` turns of a message and its reply.
fn conversation(turns: usize) -> Vec<Entry> {
    (0..turns)
        .flat_map(|turn| {
            [
                Entry::UserMessage(format!("Message {turn}")),
                Entry::AgentMessage(format!("Reply {turn}")),
            ]
        })
        .collect()
}

fn command(text: &str) -> Entry {
    Entry::ToolCall(ToolCall {
        text: vec![text.into()],
        ..ToolCall::new(
            acp::ToolCallId::new("call-1"),
            "`npm test`".into(),
            acp::ToolKind::Execute,
            acp::ToolCallStatus::Completed,
        )
    })
}

/// Scrolled to its top, the conversation fetches the entries above what it holds, and what
/// was at the top stays in view as they come in above it.
#[gpui::test]
fn scrolling_up_fetches_older_entries(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    let (thread, client) = view.read_with(cx, |view, _| (view.thread.clone(), view.client.clone()));
    let all = conversation(200);
    let pages = Rc::new(RefCell::new(Vec::new()));
    client.update(cx, |client, _| {
        let all = all.clone();
        let pages = pages.clone();
        client.answer_for_test(move |request| match request {
            Request::ThreadEntries { before, from, .. } => {
                pages.borrow_mut().push((*before, *from));
                let start = before.saturating_sub(40);
                Some(Response::ThreadEntries(EntryPage {
                    start,
                    entries: all[start..*before].to_vec(),
                    elided: Vec::new(),
                    turns: Vec::new(),
                    revision: 0,
                }))
            }
            _ => None,
        })
    });
    let outline: Vec<TurnOutline> = (0..150)
        .map(|turn| TurnOutline {
            entry: turn * 2,
            message: format!("Message {turn}"),
            reply: Some(format!("Reply {turn}")),
        })
        .collect();
    thread.update(cx, |thread, cx| {
        thread.set_entries_for_test(all.clone(), cx);
        thread.hold_from_for_test(300, outline, Vec::new());
        cx.notify();
    });
    cx.run_until_parked();
    assert!(pages.borrow().is_empty(), "nothing is fetched at the end");
    assert_eq!(thread.read_with(cx, |thread, _| thread.first_loaded()), 300);
    // The rail still has every turn.
    assert_eq!(
        view.read_with(cx, |view, cx| view.user_turns(cx).len()),
        200
    );

    view.update(cx, |view, cx| {
        let first = view.entry_row(300);
        view.list_state.scroll_to(ListOffset {
            item_ix: first,
            offset_in_item: px(0.),
        });
        cx.notify();
    });
    cx.run_until_parked();
    assert_eq!(pages.borrow().first(), Some(&(300, None)));
    let first_loaded = thread.read_with(cx, |thread, _| thread.first_loaded());
    assert!(first_loaded < 300, "{first_loaded}");
    assert_eq!(
        thread.read_with(cx, |thread, _| thread.entries()[first_loaded].clone()),
        all[first_loaded]
    );
    // What was at the top is where it was.
    view.read_with(cx, |view, _| {
        let row = view.entry_row(300);
        assert_eq!(view.list_state.item_is_above_viewport(row), Some(false));
        assert_eq!(view.list_state.item_is_below_viewport(row), Some(false));
    });
}

/// A window says only where the turns above it are: what they say, for the rail's preview,
/// is asked for once, as the rail is drawn.
#[gpui::test]
fn the_rail_asks_once_what_older_turns_say(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    let (thread, client) = view.read_with(cx, |view, _| (view.thread.clone(), view.client.clone()));
    let asked = Rc::new(RefCell::new(Vec::new()));
    client.update(cx, |client, _| {
        let asked = asked.clone();
        client.answer_for_test(move |request| match request {
            Request::ThreadOutline { before, .. } => {
                asked.borrow_mut().push(*before);
                Some(Response::ThreadOutline(vec![TurnOutline {
                    entry: 2,
                    message: "Message 1".into(),
                    reply: Some("Reply 1".into()),
                }]))
            }
            _ => None,
        })
    });
    let without_texts = |entry: usize| TurnOutline {
        entry,
        message: String::new(),
        reply: None,
    };
    thread.update(cx, |thread, cx| {
        thread.set_entries_for_test(conversation(20), cx);
        thread.hold_from_for_test(4, vec![without_texts(0), without_texts(2)], Vec::new());
        cx.notify();
    });
    cx.run_until_parked();
    view.update(cx, |_, cx| cx.notify());
    cx.run_until_parked();
    assert_eq!(*asked.borrow(), [4]);
    view.read_with(cx, |view, cx| {
        let thread = view.thread.read(cx);
        let turns = view.user_turns(cx);
        let preview = |turn| turn_preview(thread.entries(), thread.outline(), &turns, turn);
        assert_eq!(preview(1), ("Message 1".into(), Some("Reply 1".into())));
        assert_eq!(preview(0), ("User message".into(), None));
    });
}

/// Going to a turn above what's held fetches back to it, then shows it.
#[gpui::test]
fn going_to_an_older_turn_fetches_it(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    let (thread, client) = view.read_with(cx, |view, _| (view.thread.clone(), view.client.clone()));
    let all = conversation(60);
    client.update(cx, |client, _| {
        let all = all.clone();
        client.answer_for_test(move |request| match request {
            Request::ThreadEntries {
                before,
                from: Some(from),
                ..
            } => Some(Response::ThreadEntries(EntryPage {
                start: *from,
                entries: all[*from..*before].to_vec(),
                elided: Vec::new(),
                turns: Vec::new(),
                revision: 0,
            })),
            _ => None,
        })
    });
    thread.update(cx, |thread, cx| {
        thread.set_entries_for_test(all.clone(), cx);
        let outline = (0..50)
            .map(|turn| TurnOutline {
                entry: turn * 2,
                message: format!("Message {turn}"),
                reply: None,
            })
            .collect();
        thread.hold_from_for_test(100, outline, Vec::new());
        cx.notify();
    });
    cx.run_until_parked();
    view.update(cx, |view, cx| view.scroll_to_turn(10, cx));
    cx.run_until_parked();
    assert_eq!(thread.read_with(cx, |thread, _| thread.first_loaded()), 10);
    view.read_with(cx, |view, _| {
        assert_eq!(
            view.list_state.logical_scroll_top().item_ix,
            view.entry_row(10)
        );
    });
}

/// A call whose body a window left out reads as it did, collapsed; opened, its body is
/// fetched and shown.
#[gpui::test]
fn opening_a_cut_short_call_fetches_its_body(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    let (thread, client) = view.read_with(cx, |view, _| (view.thread.clone(), view.client.clone()));
    let whole = command("the whole output\nExit code 0");
    let asked = Rc::new(RefCell::new(Vec::new()));
    client.update(cx, |client, _| {
        let whole = whole.clone();
        let asked = asked.clone();
        client.answer_for_test(move |request| match (request, &whole) {
            (Request::ToolCallBodies { entries, .. }, Entry::ToolCall(call)) => {
                asked.borrow_mut().push(entries.clone());
                Some(Response::ToolCallBodies {
                    calls: entries.iter().map(|entry| (*entry, call.clone())).collect(),
                    revision: 0,
                })
            }
            _ => None,
        })
    });
    thread.update(cx, |thread, cx| {
        thread.set_entries_for_test(
            vec![
                Entry::UserMessage("Run the tests".into()),
                command("the whole\n…\nExit code 0"),
            ],
            cx,
        );
        thread.hold_from_for_test(
            0,
            Vec::new(),
            vec![ElidedBody {
                entry: 1,
                bytes: 40_000,
                complete: false,
                sent: 2,
                diff_lines: Vec::new(),
            }],
        );
        cx.notify();
    });
    cx.run_until_parked();
    open_work(&view, cx);
    assert!(
        asked.borrow().is_empty(),
        "nothing is fetched until it's opened"
    );
    let row = cx.debug_bounds("tool-call-row-1").expect("the call's row");
    cx.simulate_click(row.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    settle_motion(cx);
    assert_eq!(*asked.borrow(), vec![vec![1]]);
    assert_eq!(
        thread.read_with(cx, |thread, _| thread.entries()[1].clone()),
        whole
    );
    assert!(thread.read_with(cx, |thread, _| thread.elided(1).is_none()));
    assert!(cx.debug_bounds("tool-call-loading-1").is_none());
    assert!(cx.debug_bounds("tool-call-output-1").is_some());
}

/// Opened while its body is on its way, a call says it's loading.
#[gpui::test]
fn a_call_opened_before_its_body_comes_says_so(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    let (thread, client) = view.read_with(cx, |view, _| (view.thread.clone(), view.client.clone()));
    // Its answer has nothing yet, as one on its way.
    client.update(cx, |client, _| {
        client.answer_for_test(|request| match request {
            Request::ToolCallBodies { .. } => Some(Response::ToolCallBodies {
                calls: Vec::new(),
                revision: 0,
            }),
            _ => None,
        })
    });
    thread.update(cx, |thread, cx| {
        thread.set_entries_for_test(
            vec![
                Entry::UserMessage("Run the tests".into()),
                command("the whole\n…\nExit code 0"),
            ],
            cx,
        );
        thread.hold_from_for_test(
            0,
            Vec::new(),
            vec![ElidedBody {
                entry: 1,
                bytes: 40_000,
                complete: false,
                sent: 0,
                diff_lines: Vec::new(),
            }],
        );
        cx.notify();
    });
    cx.run_until_parked();
    open_work(&view, cx);
    let row = cx.debug_bounds("tool-call-row-1").expect("the call's row");
    cx.simulate_click(row.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    settle_motion(cx);
    assert!(cx.debug_bounds("tool-call-loading-1").is_some());
}
