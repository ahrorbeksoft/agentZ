//! Tests of the panel's Terminals and of `/terminal`: the rows of the thread's shells, what a
//! click, × and New Terminal do, and which threads have them.

use std::cell::RefCell;
use std::rc::Rc;

use agentz_protocol::terminal::TerminalKey;

use super::*;
use crate::thread_terminals::{list_for_test, numbers_from};

fn open_wide(
    snapshot: ProjectsSnapshot,
    thread_id: u64,
    cx: &mut TestAppContext,
) -> (Entity<AgentView>, &mut VisualTestContext) {
    let (view, cx) = open_in(snapshot, thread_id, false, cx);
    crate::agent_view::show_every_block(cx);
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

/// What the view has the shell show from now on: a terminal by its number, or a new one.
fn asked_for(
    view: &Entity<AgentView>,
    cx: &mut VisualTestContext,
) -> Rc<RefCell<Vec<Option<u32>>>> {
    let asked = Rc::new(RefCell::new(Vec::new()));
    cx.update(|_, cx| {
        let asked = asked.clone();
        cx.subscribe(view, move |_, event, _| {
            if let AgentViewEvent::OpenTerminal(number) = event {
                asked.borrow_mut().push(*number);
            }
        })
        .detach();
    });
    asked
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

/// The shells the server lists are rows, idle ones too, then New Terminal. A click has the shell
/// show one, and those on screen are lit.
#[gpui::test]
fn the_panel_lists_the_threads_terminals(cx: &mut TestAppContext) {
    let (view, cx) = open_wide(snapshot(None), 2, cx);
    let asked = asked_for(&view, cx);
    assert!(cx.debug_bounds("panel-terminal-new").is_some());
    assert!(cx.debug_bounds("panel-terminal-1").is_none());

    list(&view, &[(1, None), (3, Some("npm run dev"))], cx);
    let (idle, busy) = (
        bounds("panel-terminal-1", cx),
        bounds("panel-terminal-3", cx),
    );
    assert_eq!(idle.size.height, px(32.), "as the panel's other rows");
    assert_eq!(idle.bottom(), busy.top());
    assert!(busy.bottom() <= bounds("panel-terminal-new", cx).top());

    click_on("panel-terminal-3", cx);
    click_on("panel-terminal-new", cx);
    assert_eq!(*asked.borrow(), [Some(3), None]);

    list(&view, &[(3, None)], cx);
    assert!(cx.debug_bounds("panel-terminal-1").is_none(), "it ended");
}

/// × under the mouse ends an idle shell at once and asks while a program runs.
#[gpui::test]
fn a_row_closes_its_terminal(cx: &mut TestAppContext) {
    let (view, cx) = open_wide(snapshot(None), 2, cx);
    let asked = asked_for(&view, cx);
    list(&view, &[(1, None), (3, Some("cargo test"))], cx);
    let close = |row: &'static str, close: &'static str, cx: &mut VisualTestContext| {
        let row = bounds(row, cx).center();
        cx.simulate_mouse_move(row, None, gpui::Modifiers::none());
        cx.run_until_parked();
        click_on(close, cx);
    };
    let key = |number| TerminalKey::drawer(ThreadId(2), number);
    close("panel-terminal-1", "panel-terminal-close-1", cx);
    assert_eq!(closed(&view, cx), [key(1)]);
    assert!(asked.borrow().is_empty(), "the row isn't clicked");
    close("panel-terminal-3", "panel-terminal-close-3", cx);
    assert!(cx.has_pending_prompt());
    cx.simulate_prompt_answer("Cancel");
    cx.run_until_parked();
    assert_eq!(closed(&view, cx), [key(1)]);
    close("panel-terminal-3", "panel-terminal-close-3", cx);
    cx.simulate_prompt_answer("Close");
    cx.run_until_parked();
    assert_eq!(closed(&view, cx), [key(1), key(3)]);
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
    let asked = asked_for(&view, cx);
    assert_eq!(terminal_commands(&view, cx), ["terminal"]);
    let composer = view.read_with(cx, |view, cx| view.composer.focus_handle(cx));
    cx.update(|window, cx| window.focus(&composer, cx));
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(*asked.borrow(), [None]);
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

/// A subthread has its own, also in a tab of its parent's panel.
#[gpui::test]
fn a_subthread_has_terminals(cx: &mut TestAppContext) {
    let (view, cx) = open_wide(subthreads_snapshot(&[]), 11, cx);
    assert_eq!(terminal_commands(&view, cx), ["terminal"]);
    view.update(cx, |view, cx| view.show_in_panel_tab(cx));
    cx.run_until_parked();
    let asked = asked_for(&view, cx);
    view.update(cx, |view, cx| view.run_command_for_test("terminal", cx));
    cx.run_until_parked();
    assert_eq!(*asked.borrow(), [None]);
}

/// A phone has them in the conversation's place, which `/terminal` and its sheet's Open
/// Terminal open, over a keyboard too: half a page of each left neither any room.
#[gpui::test]
fn a_phones_terminals_fill_its_page(cx: &mut TestAppContext) {
    let (view, cx) = open_wide(snapshot(None), 2, cx);
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    thread.update(cx, |thread, cx| {
        thread.set_entries_for_test(vec![Entry::UserMessage("Fix the login".into())], cx)
    });
    cx.simulate_resize(gpui::size(px(390.), px(844.)));
    cx.run_until_parked();
    let asked = asked_for(&view, cx);
    let height = |cx: &mut VisualTestContext| {
        cx.debug_bounds("terminal-drawer")
            .map(|drawer| drawer.size.height)
    };
    view.update(cx, |view, cx| view.run_command_for_test("terminal", cx));
    cx.run_until_parked();
    assert_eq!(height(cx), Some(px(844.)));
    assert!(cx.debug_bounds("agent-conversation").is_none());
    assert!(asked.borrow().is_empty());
    // Over a keyboard too.
    cx.simulate_resize(gpui::size(px(390.), px(400.)));
    cx.run_until_parked();
    assert_eq!(height(cx), Some(px(400.)));

    list(&view, &[(1, None)], cx);
    view.update(cx, |view, cx| view.run_command_for_test("terminal", cx));
    cx.run_until_parked();
    assert!(cx.debug_bounds("drawer-tab-4").is_some(), "another one");

    // Only the shell in front streams its screen over the phone's connection, and none while
    // the drawer is closed.
    let streaming = |cx: &mut VisualTestContext| {
        view.read_with(cx, |view, cx| {
            let (drawer, _) = view.drawer.as_ref().expect("the drawer");
            drawer.read(cx).streaming_for_test(cx)
        })
    };
    assert_eq!(streaming(cx), [4]);
    click("drawer-tab-1", cx);
    assert_eq!(streaming(cx), [1]);
    for expected in [&[][..], &[1]] {
        view.update_in(cx, |view, window, cx| {
            view.toggle_terminal_drawer(window, cx)
        });
        cx.run_until_parked();
        assert_eq!(streaming(cx), expected);
    }
    // Its last shells end.
    list(&view, &[(1, None), (4, None)], cx);
    list(&view, &[], cx);
    view.update_in(cx, |view, window, cx| {
        assert!(!view.is_drawer_open);
        view.toggle_terminal_drawer(window, cx);
    });
    cx.run_until_parked();
    assert!(height(cx).is_some());
    view.update_in(cx, |view, window, cx| {
        view.toggle_terminal_drawer(window, cx)
    });
    cx.run_until_parked();
    assert_eq!(height(cx), None);
}
