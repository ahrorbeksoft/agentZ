use agentz_protocol::spaces::SpacesSnapshot;
use gpui::{TestAppContext, VisualTestContext};

use super::*;
use crate::machines::MachineId;
use crate::thread_terminals::{list_for_test, numbers_from};

/// The drawer of thread 1, whose server lists `listed`.
fn open_with<'a>(
    listed: &[(u32, Option<&str>)],
    cx: &'a mut TestAppContext,
) -> (
    Entity<ServerClient>,
    Entity<TerminalDrawer>,
    &'a mut VisualTestContext,
) {
    let client = cx.update(|cx| {
        crate::init_for_test(cx);
        let client = ServerClient::new_for_test(
            MachineId::Local,
            "This Mac".into(),
            SpacesSnapshot::default(),
            cx,
        );
        list(&client, listed, cx);
        client.update(cx, |client, _| client.answer_for_test(numbers_from(2)));
        client
    });
    let (drawer, cx) = cx.add_window_view({
        let client = client.clone();
        |_, cx| TerminalDrawer::new(client, ThreadId(1), cx)
    });
    (client, drawer, cx)
}

fn open(
    cx: &mut TestAppContext,
) -> (
    Entity<ServerClient>,
    Entity<TerminalDrawer>,
    &mut VisualTestContext,
) {
    open_with(&[], cx)
}

fn list(client: &Entity<ServerClient>, terminals: &[(u32, Option<&str>)], cx: &mut App) {
    list_for_test(client, ThreadId(1), terminals, cx);
}

/// What the server says of its terminals changes.
fn relist(
    client: &Entity<ServerClient>,
    terminals: &[(u32, Option<&str>)],
    cx: &mut VisualTestContext,
) {
    cx.update(|_, cx| list(client, terminals, cx));
    cx.run_until_parked();
}

fn add(drawer: &Entity<TerminalDrawer>, count: usize, cx: &mut VisualTestContext) {
    for _ in 0..count {
        drawer.update(cx, |drawer, cx| drawer.new_terminal(cx));
        cx.run_until_parked();
    }
}

fn numbers(drawer: &TerminalDrawer) -> Vec<u32> {
    drawer
        .terminals
        .iter()
        .map(|terminal| terminal.number)
        .collect()
}

/// Its tabs and the one in front.
fn tabs(drawer: &Entity<TerminalDrawer>, cx: &mut VisualTestContext) -> (Vec<u32>, u32) {
    drawer.read_with(cx, |drawer, _| (numbers(drawer), drawer.active))
}

fn closes(client: &Entity<ServerClient>, cx: &mut VisualTestContext) -> usize {
    client.read_with(cx, |client, _| {
        client
            .sent_for_test()
            .into_iter()
            .filter(|request| matches!(request, Request::CloseTerminal(_)))
            .count()
    })
}

/// How often the drawer said that it has no terminals left.
fn count_emptied(
    drawer: &Entity<TerminalDrawer>,
    cx: &mut VisualTestContext,
) -> std::rc::Rc<std::cell::Cell<usize>> {
    let emptied = std::rc::Rc::new(std::cell::Cell::new(0));
    cx.update(|_, cx| {
        let emptied = emptied.clone();
        cx.subscribe(drawer, move |_, event, _| {
            if matches!(event, TerminalDrawerEvent::Empty) {
                emptied.set(emptied.get() + 1);
            }
        })
        .detach();
    });
    emptied
}

/// A new shell is the last tab and shows; closing the one in front shows the next along,
/// and closing the last empties the drawer.
#[gpui::test]
fn shells_are_tabs(cx: &mut TestAppContext) {
    let (_, drawer, cx) = open(cx);
    let emptied = count_emptied(&drawer, cx);
    assert_eq!(tabs(&drawer, cx), (vec![1], 1));
    add(&drawer, 2, cx);
    assert_eq!(tabs(&drawer, cx), (vec![1, 2, 3], 3));
    drawer.update(cx, |drawer, cx| {
        drawer.active = 2;
        drawer.close_terminal(2, cx);
        assert_eq!(numbers(drawer), vec![1, 3]);
        assert_eq!(drawer.active, 3);
        drawer.close_terminal(3, cx);
        assert_eq!(drawer.active, 1);
    });
    assert_eq!(emptied.get(), 0);
    drawer.update(cx, |drawer, cx| drawer.close_terminal(1, cx));
    assert_eq!(emptied.get(), 1);
}

/// The tabs follow the server's list: a shell started elsewhere gets one behind the shell in
/// front, one that ended loses its own, and one closed here doesn't come back while the list
/// still has it. The last to end empties the drawer, unless another is on its way.
#[gpui::test]
fn the_tabs_follow_the_servers_list(cx: &mut TestAppContext) {
    let (client, drawer, cx) = open(cx);
    let emptied = count_emptied(&drawer, cx);
    // The first isn't listed until the server has started it.
    relist(&client, &[], cx);
    assert_eq!(tabs(&drawer, cx), (vec![1], 1));
    relist(&client, &[(1, None), (2, None), (4, Some("cargo"))], cx);
    assert_eq!(tabs(&drawer, cx), (vec![1, 2, 4], 1));
    relist(&client, &[(2, None), (4, None)], cx);
    assert_eq!(tabs(&drawer, cx), (vec![2, 4], 2));

    drawer.update(cx, |drawer, cx| drawer.close_terminal(4, cx));
    relist(&client, &[(2, None), (4, None)], cx);
    assert_eq!(tabs(&drawer, cx), (vec![2], 2));
    // All of them in one change: what came stays.
    relist(&client, &[(5, None)], cx);
    assert_eq!(tabs(&drawer, cx), (vec![5], 5));
    assert_eq!(emptied.get(), 0);
    relist(&client, &[], cx);
    assert_eq!(emptied.get(), 1);
}

#[gpui::test]
fn a_shell_on_its_way_keeps_the_drawer(cx: &mut TestAppContext) {
    let (_, drawer, cx) = open(cx);
    let emptied = count_emptied(&drawer, cx);
    drawer.update(cx, |drawer, cx| {
        drawer.new_terminal(cx);
        drawer.close_terminal(1, cx);
    });
    cx.run_until_parked();
    assert_eq!(emptied.get(), 0);
    assert_eq!(tabs(&drawer, cx), (vec![2], 2));
}

/// Each tab names what runs in its shell, and a click on one shows it.
#[gpui::test]
fn tabs_name_what_runs_and_switch_shells(cx: &mut TestAppContext) {
    let (_, drawer, cx) = open_with(&[(1, None), (2, Some("npm run dev"))], cx);
    let tab = |cx: &mut VisualTestContext, number: u32| {
        cx.debug_bounds(&*format!("drawer-tab-{number}").leak())
            .expect("a tab")
    };
    assert!(tab(cx, 1).size.width < tab(cx, 2).size.width);
    let names = drawer.read_with(cx, |drawer, cx| {
        [1, 2].map(|number| drawer.listed_terminal(number, cx).name().to_string())
    });
    assert_eq!(names, ["Shell", "npm run dev"]);

    let second = tab(cx, 2);
    cx.simulate_click(second.center(), gpui::Modifiers::none());
    assert_eq!(tabs(&drawer, cx).1, 2);
}

/// With more shells than the strip has room for, a new one's tab scrolls into view.
#[gpui::test]
fn a_new_shells_tab_scrolls_into_view(cx: &mut TestAppContext) {
    let (_, drawer, cx) = open(cx);
    cx.simulate_resize(gpui::size(px(400.), px(300.)));
    add(&drawer, 12, cx);
    let strip = drawer.read_with(cx, |drawer, _| drawer.tab_scroll.bounds());
    let last = cx.debug_bounds("drawer-tab-13").expect("the new tab");
    assert!(last.right() <= strip.right() + px(1.), "{last:?} {strip:?}");
    assert!(strip.right() < px(400.));
}

/// An idle shell's × ends it at once; while a program runs, it asks first.
#[gpui::test]
fn closing_a_busy_shell_asks_first(cx: &mut TestAppContext) {
    let (client, drawer, cx) = open_with(&[(1, None), (2, Some("npm run dev")), (3, None)], cx);
    cx.update(|window, cx| drawer.update(cx, |drawer, cx| drawer.request_close(3, window, cx)));
    cx.run_until_parked();
    assert!(!cx.has_pending_prompt());
    assert_eq!(closes(&client, cx), 1);

    cx.update(|window, cx| drawer.update(cx, |drawer, cx| drawer.request_close(2, window, cx)));
    assert_eq!(
        cx.pending_prompt(),
        Some((
            "Close “npm run dev”?".to_string(),
            "It's still running, and closing the terminal ends it.".to_string()
        ))
    );
    cx.simulate_prompt_answer("Cancel");
    cx.run_until_parked();
    assert_eq!(tabs(&drawer, cx).0, vec![1, 2]);
    cx.update(|window, cx| drawer.update(cx, |drawer, cx| drawer.request_close(2, window, cx)));
    cx.simulate_prompt_answer("Close");
    cx.run_until_parked();
    assert_eq!(tabs(&drawer, cx).0, vec![1]);
    assert_eq!(closes(&client, cx), 2);
}

/// Opened again, it shows the shells still running, and no first one that was closed.
#[gpui::test]
fn only_running_shells_come_back(cx: &mut TestAppContext) {
    for (running, expected) in [(vec![(2, None), (3, None)], vec![2, 3]), (vec![], vec![1])] {
        let (_, drawer, cx) = open_with(&running, cx);
        drawer.update_in(cx, |drawer, window, cx| {
            window.focus(&drawer.focus_handle(cx), cx)
        });
        cx.run_until_parked();
        assert_eq!(tabs(&drawer, cx), (expected.clone(), expected[0]));
        assert!(shell_has_focus(&drawer, cx));
    }
}

fn shell_has_focus(drawer: &Entity<TerminalDrawer>, cx: &mut VisualTestContext) -> bool {
    drawer.update_in(cx, |drawer, window, cx| {
        drawer
            .terminal(drawer.active)
            .is_some_and(|terminal| terminal.view.focus_handle(cx).is_focused(window))
    })
}

/// A new shell takes the focus, and the shell that shows as the focused one closes takes it,
/// and only then.
#[gpui::test]
fn the_next_shell_takes_the_focus(cx: &mut TestAppContext) {
    let (_, drawer, cx) = open(cx);
    assert!(!shell_has_focus(&drawer, cx));
    add(&drawer, 2, cx);
    assert!(shell_has_focus(&drawer, cx));
    drawer.update(cx, |drawer, cx| drawer.close_terminal(3, cx));
    cx.run_until_parked();
    assert_eq!(tabs(&drawer, cx).1, 2);
    assert!(shell_has_focus(&drawer, cx));
    drawer.update_in(cx, |drawer, window, cx| {
        window.blur(cx);
        drawer.close_terminal(2, cx);
    });
    cx.run_until_parked();
    assert_eq!(tabs(&drawer, cx).1, 1);
    assert!(!shell_has_focus(&drawer, cx));
}
