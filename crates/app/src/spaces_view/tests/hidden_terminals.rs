//! Terminal panes not on screen: they don't redraw the window, and stream no frames until
//! they're shown again.

use std::cell::RefCell;
use std::rc::Rc;

use agentz_protocol::Response;
use agentz_protocol::terminal::{TerminalFrame, TerminalKey};

use super::*;

/// A workspace of two tabs, a shell in each.
fn two_tabs() -> SpacesSnapshot {
    let shell = |id: u64| {
        let mut pane = pane(id, None);
        pane.content = PaneContent::Terminal(PaneTerminal {
            folder: PathBuf::from("/tmp/demo"),
            command: None,
        });
        pane
    };
    let tab = |id: u64, pane_id: u64| Tab {
        id: TabId(id),
        name: None,
        root: Node::Pane(PaneId(pane_id)),
        panes: vec![shell(pane_id)],
    };
    SpacesSnapshot {
        spaces: vec![Space {
            id: SpaceId(1),
            name: None,
            folder: PathBuf::from("/tmp/demo"),
            project_id: None,
            tabs: vec![tab(2, 10), tab(3, 20)],
            git: None,
            current: None,
        }],
    }
}

#[gpui::test]
fn a_terminal_in_a_tab_not_shown_stops_streaming_until_shown(cx: &mut TestAppContext) {
    let subscribed = Rc::new(RefCell::new(Vec::new()));
    let (view, client, cx) = workspace_with(two_tabs(), cx);
    client.update(cx, |client, _| {
        let subscribed = subscribed.clone();
        client.answer_for_test(move |request| match request {
            Request::SubscribeTerminal(key) => {
                subscribed.borrow_mut().push(key.clone());
                Some(Response::TerminalFrame(TerminalFrame {
                    full: true,
                    ..TerminalFrame::default()
                }))
            }
            _ => None,
        })
    });
    let space = SpaceKey {
        machine: MachineId::Local,
        space: SpaceId(1),
    };
    let show_tab = |tab: u64, cx: &mut gpui::VisualTestContext| {
        view.update(cx, |view, cx| {
            view.active_tabs.insert(space, TabId(tab));
            cx.notify();
        });
        cx.run_until_parked();
    };
    let terminal = |pane: u64, cx: &mut gpui::VisualTestContext| {
        client
            .read_with(cx, |client, _| {
                client.terminal(&TerminalKey::Pane(PaneId(pane)))
            })
            .expect("the pane's terminal")
    };
    // Each pane's view is made as its tab first shows.
    show_tab(2, cx);
    show_tab(3, cx);
    show_tab(2, cx);
    let hidden = terminal(20, cx);
    let shown = terminal(10, cx);
    assert!(!hidden.read_with(cx, |terminal, _| terminal.is_streaming()));
    assert!(shown.read_with(cx, |terminal, _| terminal.is_streaming()));
    let unsubscribed = |cx: &gpui::VisualTestContext| {
        client.read_with(cx, |client, _| {
            client
                .sent_for_test()
                .into_iter()
                .filter_map(|request| match request {
                    Request::UnsubscribeTerminal(key) => Some(key),
                    _ => None,
                })
                .collect::<Vec<_>>()
        })
    };
    // The window draws once before the view is shown, hiding the first tab's shell then.
    assert_eq!(
        unsubscribed(cx).last(),
        Some(&TerminalKey::Pane(PaneId(20)))
    );

    // Frames on their way for the hidden terminal redraw nothing.
    let notifications = Rc::new(RefCell::new(0));
    let _observer = cx.update(|_, cx| {
        let notifications = notifications.clone();
        cx.observe(&view, move |_, _| *notifications.borrow_mut() += 1)
    });
    for _ in 0..100 {
        hidden.update(cx, |terminal, cx| {
            terminal.apply_frame(TerminalFrame::default(), cx)
        });
        cx.run_until_parked();
    }
    assert_eq!(*notifications.borrow(), 0);
    // Not even the shown terminal's frames redraw the workspaces: its view draws them.
    shown.update(cx, |terminal, cx| {
        terminal.apply_frame(TerminalFrame::default(), cx)
    });
    cx.run_until_parked();
    assert_eq!(*notifications.borrow(), 0);

    // Shown again, it subscribes again, for a whole frame.
    subscribed.borrow_mut().clear();
    show_tab(3, cx);
    assert!(hidden.read_with(cx, |terminal, _| terminal.is_streaming()));
    assert!(!shown.read_with(cx, |terminal, _| terminal.is_streaming()));
    assert_eq!(*subscribed.borrow(), vec![TerminalKey::Pane(PaneId(20))]);

    // Behind the Threads view, none streams.
    view.update_in(cx, |view, window, cx| view.set_visible(false, window, cx));
    cx.run_until_parked();
    assert!(!hidden.read_with(cx, |terminal, _| terminal.is_streaming()));
}
