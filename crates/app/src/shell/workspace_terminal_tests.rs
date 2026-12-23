//! Tests of threads' terminals in Workspace mode: their lines under the threads' cards, the
//! panes that hold them, and starting one from a thread's pane.

use agentz_protocol::Request;
use agentz_protocol::layout::PaneId;
use agentz_protocol::spaces::{PaneContent, PaneDrawerTerminal, PanePlace, SpaceId, SpaceRequest};
use agentz_protocol::terminal::TerminalKey;
use gpui::{Modifiers, MouseButton, TestAppContext, VisualTestContext};
use projects::{ProjectsSnapshot, ThreadId};

use super::workspace_tests::{
    bounds, carry, change, click, focus, focused, is_drawn, key, open_workspace, requests,
    shell_content, switch, tab,
};
use super::*;
use crate::layout_mode::LayoutMode;
use crate::server_client::ServerClient;
use crate::spaces_view::PaneItem;
use crate::thread_terminals::{ThreadTerminalKey, numbers_from};

fn content(thread: u64, number: u32) -> PaneContent {
    PaneContent::DrawerTerminal(PaneDrawerTerminal {
        machine: None,
        thread: ThreadId(thread),
        number,
    })
}

fn item(thread: u64, number: u32) -> PaneItem {
    PaneItem::ThreadTerminal(ThreadTerminalKey {
        thread: key(thread),
        number,
    })
}

/// What the server lists: an idle shell and one running something in thread 5, and one in its
/// subthread 10.
fn list(snapshot: &mut ProjectsSnapshot) {
    snapshot.drawer_terminals = vec![
        (ThreadId(5), 1, None),
        (ThreadId(5), 2, Some("npm run dev".into())),
        (ThreadId(10), 1, None),
    ];
}

fn closed(client: &Entity<ServerClient>, cx: &mut VisualTestContext) -> Vec<TerminalKey> {
    client.read_with(cx, |client, _| {
        let sent = client.sent_for_test();
        sent.into_iter()
            .filter_map(|request| match request {
                Request::CloseTerminal(key) => Some(key),
                _ => None,
            })
            .collect()
    })
}

/// A thread's terminals are lines after its subthreads and chats, a subthread's own under it,
/// folded and counted with them. A click opens one in a tab of its own.
#[gpui::test]
fn the_sidebar_lists_the_threads_terminals(cx: &mut TestAppContext) {
    let tabs = vec![tab(2, 3, &[PaneContent::Thread(ThreadId(5))])];
    let (shell, client, cx) = open_workspace(tabs, cx);
    change(&client, list, cx);
    switch(&shell, LayoutMode::Workspace, cx);
    let order = [
        "sub-row-11",
        "sub-row-10",
        "sub-terminal-10-1",
        "sub-row-12",
        "sub-terminal-5-1",
        "sub-terminal-5-2",
    ]
    .map(|line| bounds(line, cx));
    for pair in order.windows(2) {
        assert_eq!(pair[0].bottom(), pair[1].top());
        assert_eq!(pair[0].size.height, pair[1].size.height);
    }

    click("sub-terminal-5-2", cx);
    assert_eq!(
        requests(&client, cx),
        [SpaceRequest::OpenPane {
            content: content(5, 2),
            at: PanePlace::Tab {
                space: SpaceId(1),
                index: Some(1),
            },
        }]
    );
    click("sub-rows-fold-5", cx);
    assert!(!is_drawn("sub-terminal-5-2", cx));

    // A thread with nothing but a terminal folds too.
    change(
        &client,
        |snapshot| {
            snapshot.threads.retain(|thread| thread.id != ThreadId(13));
            snapshot.drawer_terminals.push((ThreadId(6), 1, None));
        },
        cx,
    );
    click("sub-rows-fold-6", cx);
    assert!(is_drawn("sub-terminal-6-1", cx));
    switch(&shell, LayoutMode::Side, cx);
    assert!(!is_drawn("sub-terminal-6-1", cx), "only in Workspace mode");
}

/// A terminal with a pane has the mark, lights up only its own line with the focus, and a click
/// there goes to its pane, whose header names it. Its row in the thread's panel is lit while
/// the pane is on screen.
#[gpui::test]
fn a_pane_shows_a_threads_terminal(cx: &mut TestAppContext) {
    let tabs = vec![tab(
        2,
        3,
        &[PaneContent::Thread(ThreadId(5)), content(5, 2)],
    )];
    let (shell, client, cx) = open_workspace(tabs, cx);
    change(&client, list, cx);
    switch(&shell, LayoutMode::Workspace, cx);
    focus(&shell, 3, cx);
    click("sub-terminal-5-2", cx);
    assert_eq!(focused(&shell, cx), Some(item(5, 2)));
    assert!(requests(&client, cx).is_empty());
    let (marked, terminal) = shell.read_with(cx, |shell, cx| {
        let sidebar = shell.sidebar.read(cx);
        (
            sidebar.marked_thread_for_test(),
            sidebar.focused_terminal_for_test(),
        )
    });
    assert_eq!(marked, None, "not its thread");
    assert_eq!(
        terminal,
        Some(ThreadTerminalKey {
            thread: key(5),
            number: 2,
        })
    );
    assert!(is_drawn("pane-header-4", cx));

    // Its thread's panel stays open over the panes.
    click("status-agent-panel", cx);
    assert!(is_drawn("panel-terminal-2", cx));
    let view = shell
        .read_with(cx, |shell, cx| shell.pane_view(key(5), cx))
        .expect("its pane's view");
    let lit = view.read_with(cx, |view, cx| {
        [1, 2].map(|number| view.is_terminal_shown(number, cx))
    });
    assert_eq!(lit, [false, true]);
}

/// × ends the shell, asking first while something runs in it.
#[gpui::test]
fn a_line_closes_its_terminal(cx: &mut TestAppContext) {
    let tabs = vec![tab(2, 3, &[PaneContent::Thread(ThreadId(5))])];
    let (shell, client, cx) = open_workspace(tabs, cx);
    change(&client, list, cx);
    switch(&shell, LayoutMode::Workspace, cx);
    let close = |line: &'static str, close: &'static str, cx: &mut VisualTestContext| {
        let line = bounds(line, cx).center();
        cx.simulate_mouse_move(line, None, Modifiers::none());
        cx.run_until_parked();
        click(close, cx);
    };
    close("sub-terminal-5-1", "sub-terminal-5-close-1", cx);
    assert_eq!(closed(&client, cx), [TerminalKey::drawer(ThreadId(5), 1)]);
    close("sub-terminal-5-2", "sub-terminal-5-close-2", cx);
    cx.simulate_prompt_answer("Cancel");
    cx.run_until_parked();
    assert_eq!(closed(&client, cx).len(), 1);
    assert!(requests(&client, cx).is_empty(), "the line isn't clicked");
}

/// A terminal's line is carried into the panes as a subthread's is.
#[gpui::test]
fn a_terminal_is_carried_into_a_pane(cx: &mut TestAppContext) {
    let tabs = vec![tab(
        2,
        3,
        &[
            PaneContent::Thread(ThreadId(5)),
            PaneContent::Empty,
            shell_content(),
        ],
    )];
    let (shell, client, cx) = open_workspace(tabs, cx);
    change(&client, list, cx);
    switch(&shell, LayoutMode::Workspace, cx);
    let empty = bounds("pane-4", cx).center();
    carry("sub-terminal-5-2", empty, cx);
    assert!(is_drawn("held-thread-label", cx));
    assert!(is_drawn("held-thread-does-Open Here", cx));
    cx.simulate_mouse_up(empty, MouseButton::Left, Modifiers::none());
    cx.run_until_parked();
    assert_eq!(
        requests(&client, cx),
        [SpaceRequest::OpenPane {
            content: content(5, 2),
            at: PanePlace::InPlaceOf(PaneId(4)),
        }]
    );
}

/// `/terminal` in a thread's pane starts a terminal in a tab of its own.
#[gpui::test]
fn slash_terminal_opens_a_tab(cx: &mut TestAppContext) {
    let tabs = vec![tab(2, 3, &[PaneContent::Thread(ThreadId(5))])];
    let (shell, client, cx) = open_workspace(tabs, cx);
    switch(&shell, LayoutMode::Workspace, cx);
    client.update(cx, |client, _| client.answer_for_test(numbers_from(7)));
    let view = shell
        .read_with(cx, |shell, cx| shell.pane_view(key(5), cx))
        .expect("its pane's view");
    view.update(cx, |view, cx| view.run_command_for_test("terminal", cx));
    cx.run_until_parked();
    let opened = requests(&client, cx);
    assert!(
        matches!(&opened[..], [SpaceRequest::OpenPane { content: opened, at: PanePlace::Tab { .. } }]
            if *opened == content(5, 7)),
        "{opened:?}"
    );
}
