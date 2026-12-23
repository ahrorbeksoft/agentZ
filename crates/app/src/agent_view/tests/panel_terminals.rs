//! Tests of the panel's Terminals and of `/terminal`: the rows of the thread's shells, what a
//! click, × and New Terminal do, and which threads have them.

use agentz_protocol::terminal::TerminalKey;

use super::*;
use crate::thread_terminals::{list_for_test, numbers_from};

fn open_wide(
    snapshot: ProjectsSnapshot,
    thread_id: u64,
    cx: &mut TestAppContext,
) -> (Entity<AgentView>, &mut VisualTestContext) {
    let (view, cx) = open_in(snapshot, thread_id, false, cx);
    cx.simulate_resize(gpui::size(px(1000.), px(900.)));
    cx.run_until_parked();
    let client = view.read_with(cx, |view, _| view.client.clone());
    client.update(cx, |client, _| client.answer_for_test(numbers_from(4)));
    (view, cx)
}

fn list(view: &Entity<AgentView>, terminals: &[(u32, Option<&str>)], cx: &mut VisualTestContext) {
    view.update(cx, |view, cx| {
        list_for_test(&view.client.clone(), view.thread_id, terminals, cx)
    });
    cx.run_until_parked();
}

fn bounds(selector: &'static str, cx: &mut VisualTestContext) -> gpui::Bounds<Pixels> {
    cx.debug_bounds(selector)
        .unwrap_or_else(|| panic!("{selector} is shown"))
}

/// The terminal in the open drawer, and whether it has the focus.
fn shown(view: &Entity<AgentView>, cx: &mut VisualTestContext) -> Option<(u32, bool)> {
    view.update_in(cx, |view, window, cx| {
        let (drawer, _) = view.drawer.as_ref().filter(|_| view.is_drawer_open)?;
        let is_focused = drawer.focus_handle(cx).is_focused(window);
        Some((drawer.read(cx).active(), is_focused))
    })
}

fn closed(view: &Entity<AgentView>, cx: &mut VisualTestContext) -> Vec<TerminalKey> {
    view.read_with(cx, |view, cx| {
        let sent = view.client.read(cx).sent_for_test();
        sent.into_iter()
            .filter_map(|request| match request {
                Request::CloseTerminal(key) => Some(key),
                _ => None,
            })
            .collect()
    })
}

/// The shells the server lists are rows before the thread's drawer is ever made, idle ones
/// too, then New Terminal. A click shows one in the drawer, focused, its row lit.
#[gpui::test]
fn the_panel_lists_the_threads_terminals(cx: &mut TestAppContext) {
    let (view, cx) = open_wide(snapshot(None), 2, cx);
    assert!(cx.debug_bounds("panel-terminal-new").is_some());
    assert!(cx.debug_bounds("panel-terminal-1").is_none());

    list(&view, &[(1, None), (3, Some("npm run dev"))], cx);
    assert!(view.read_with(cx, |view, _| view.drawer.is_none()));
    let (idle, busy) = (
        bounds("panel-terminal-1", cx),
        bounds("panel-terminal-3", cx),
    );
    assert_eq!(idle.size.height, px(32.), "as the panel's other rows");
    assert_eq!(idle.bottom(), busy.top());
    assert!(busy.bottom() <= bounds("panel-terminal-new", cx).top());
    let lit = |cx: &mut VisualTestContext| {
        view.read_with(cx, |view, cx| {
            [1, 3].map(|number| view.is_terminal_shown(number, cx))
        })
    };
    assert_eq!(lit(cx), [false, false]);

    click_on("panel-terminal-3", cx);
    assert_eq!(shown(&view, cx), Some((3, true)));
    assert_eq!(lit(cx), [false, true]);
    // A click on the one on screen focuses it, and leaves the drawer open.
    let composer = view.read_with(cx, |view, cx| view.composer.focus_handle(cx));
    cx.update(|window, cx| window.focus(&composer, cx));
    assert_eq!(shown(&view, cx), Some((3, false)));
    click_on("panel-terminal-3", cx);
    assert_eq!(shown(&view, cx), Some((3, true)));
    click_on("panel-terminal-1", cx);
    assert_eq!(shown(&view, cx), Some((1, true)));

    list(&view, &[(3, None)], cx);
    assert!(cx.debug_bounds("panel-terminal-1").is_none(), "it ended");
}

/// New Terminal shows another shell, focused: the first of a thread without any.
#[gpui::test]
fn new_terminal_shows_another(cx: &mut TestAppContext) {
    let (view, cx) = open_wide(snapshot(None), 2, cx);
    click_on("panel-terminal-new", cx);
    assert_eq!(shown(&view, cx), Some((1, true)));
    let starts = |cx: &mut VisualTestContext| {
        view.read_with(cx, |view, cx| {
            let sent = view.client.read(cx).sent_for_test();
            sent.iter()
                .filter(|request| matches!(request, Request::StartTerminal(ThreadId(2))))
                .count()
        })
    };
    assert_eq!(starts(cx), 0, "the drawer's first shell is it");
    list(&view, &[(1, None)], cx);
    click_on("panel-terminal-new", cx);
    assert_eq!(starts(cx), 1);
    // The number is the server's.
    assert_eq!(shown(&view, cx), Some((4, true)));
}

/// × under the mouse ends an idle shell at once and asks while a program runs, whether or not
/// the thread's drawer was made.
#[gpui::test]
fn a_row_closes_its_terminal(cx: &mut TestAppContext) {
    let (view, cx) = open_wide(snapshot(None), 2, cx);
    list(&view, &[(1, None), (2, None), (3, Some("cargo test"))], cx);
    let close = |row: &'static str, close: &'static str, cx: &mut VisualTestContext| {
        let row = bounds(row, cx).center();
        cx.simulate_mouse_move(row, None, gpui::Modifiers::none());
        cx.run_until_parked();
        click_on(close, cx);
    };
    let key = |number| TerminalKey::drawer(ThreadId(2), number);
    close("panel-terminal-1", "panel-terminal-close-1", cx);
    assert_eq!(closed(&view, cx), [key(1)]);
    assert!(shown(&view, cx).is_none(), "the row isn't clicked");
    close("panel-terminal-3", "panel-terminal-close-3", cx);
    assert!(cx.has_pending_prompt());
    cx.simulate_prompt_answer("Cancel");
    cx.run_until_parked();
    assert_eq!(closed(&view, cx), [key(1)]);

    list(&view, &[(2, None), (3, Some("cargo test"))], cx);
    click_on("panel-terminal-2", cx);
    close("panel-terminal-2", "panel-terminal-close-2", cx);
    assert_eq!(closed(&view, cx), [key(1), key(2)]);
    assert_eq!(shown(&view, cx).map(|(number, _)| number), Some(3));
    close("panel-terminal-3", "panel-terminal-close-3", cx);
    cx.simulate_prompt_answer("Close");
    cx.run_until_parked();
    assert_eq!(closed(&view, cx), [key(1), key(2), key(3)]);
    assert!(shown(&view, cx).is_none(), "the drawer goes with the last");
}

/// The commands that `/te` lists.
fn terminal_commands(view: &Entity<AgentView>, cx: &mut VisualTestContext) -> Vec<String> {
    view.update(cx, |view, cx| {
        view.composer
            .update(cx, |composer, cx| composer.set_text("/te", cx));
        view.matching_commands(cx)
            .into_iter()
            .map(|command| command.name)
            .collect()
    })
}

/// `/terminal` starts a terminal as it's picked and shows it, also while the agent works. An
/// agent's own wins.
#[gpui::test]
fn slash_terminal_starts_a_terminal(cx: &mut TestAppContext) {
    let (view, cx) = open_wide(snapshot(None), 2, cx);
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    thread.update(cx, |thread, cx| thread.set_working_for_test(true, cx));
    list(&view, &[(1, None)], cx);
    assert_eq!(terminal_commands(&view, cx), ["terminal"]);
    let composer = view.read_with(cx, |view, cx| view.composer.focus_handle(cx));
    cx.update(|window, cx| window.focus(&composer, cx));
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(shown(&view, cx), Some((4, true)));
    let typed = |cx: &mut VisualTestContext| {
        view.read_with(cx, |view, cx| view.composer.read(cx).text().to_string())
    };
    assert_eq!(typed(cx), "");

    thread.update(cx, |thread, cx| {
        thread.update_state_for_test(
            |state| {
                state.available_commands =
                    vec![acp::AvailableCommand::new("terminal", "The agent's")]
            },
            cx,
        )
    });
    assert_eq!(terminal_commands(&view, cx), ["terminal"]);
    cx.update(|window, cx| window.focus(&composer, cx));
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(typed(cx), "/terminal ");
}

/// A chat's folder, where its terminals would run, is never shown: it has none.
#[gpui::test]
fn a_chat_has_no_terminals(cx: &mut TestAppContext) {
    let mut snapshot = snapshot(None);
    let mut chat = thread(6, Some("chat-session"));
    chat.project_id = ProjectId::CHATS;
    chat.workspace = Some("/tmp/chats/chat-session".into());
    snapshot.threads.push(chat);
    let (view, cx) = open_wide(snapshot, 6, cx);
    assert!(cx.debug_bounds("thread-inspector").is_some());
    assert!(cx.debug_bounds("panel-terminals").is_none());
    assert_eq!(terminal_commands(&view, cx), Vec::<String>::new());
}

/// A subthread has its own, also in a tab of its parent's panel, where they open under its
/// conversation.
#[gpui::test]
fn a_subthread_has_terminals(cx: &mut TestAppContext) {
    let (view, cx) = open_wide(subthreads_snapshot(&[]), 11, cx);
    assert_eq!(terminal_commands(&view, cx), ["terminal"]);
    view.update(cx, |view, cx| view.show_in_panel_tab(cx));
    cx.run_until_parked();
    view.update(cx, |view, cx| view.run_command_for_test("terminal", cx));
    cx.run_until_parked();
    assert_eq!(shown(&view, cx), Some((1, true)));
    cx.dispatch_action(ToggleTerminalDrawer);
    cx.run_until_parked();
    assert_eq!(shown(&view, cx), None);
}
