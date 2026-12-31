//! Tests of the threads' terminals (`design/december-26`, topics 7 A and 8 A): each a tab of its
//! own in the side panel, or in the thread's place with its panel whole; what ⌘J, a row, `exit`
//! and × do; and the tabs of terminals that ended or whose machine is away.

use agentz_protocol::Request;
use agentz_protocol::terminal::TerminalKey;
use gpui::{Modifiers, MouseButton, TestAppContext, VisualTestContext, point};
use projects::ThreadId;

use super::full_place::tests::{
    bounds, click, is_shown, key, open_file, open_five, press, resize, settle, view,
};
use super::panel_tests::{open, set_panel};
use super::*;
use crate::tabbed_panel::{PanelState, PanelTab};
use crate::terminal_view::TerminalView;
use crate::thread_terminals::list_for_test;
use crate::{ToggleSidePanel, ToggleTerminal};

pub(super) fn terminal(thread: u64, number: u32) -> PanelTab {
    PanelTab::terminal(key(thread), number)
}

/// This Mac's server lists these terminals of the thread's, as once the app has heard from it.
pub(super) fn list(thread: u64, terminals: &[(u32, Option<&str>)], cx: &mut VisualTestContext) {
    cx.update(|_, cx| {
        let client = Machines::local(cx);
        client.update(cx, |client, cx| client.set_session_loaded_for_test(cx));
        list_for_test(&client, ThreadId(thread), terminals, cx);
    });
    cx.run_until_parked();
    settle(cx);
}

/// Each group's tabs, in order.
fn groups(shell: &Entity<Shell>, cx: &mut VisualTestContext) -> Vec<Vec<PanelTab>> {
    shell.read_with(cx, |shell, cx| {
        let Some((_, tabs)) = shell.side_panel(cx) else {
            return Vec::new();
        };
        let tabs_of = |id| tabs.group(id).map(|group| group.tabs.clone());
        let mut groups: Vec<_> = tabs
            .visible_groups()
            .into_iter()
            .filter_map(tabs_of)
            .collect();
        for group in &mut groups {
            group.retain(|tab| *tab != PanelTab::Own);
        }
        groups
    })
}

/// What's on screen, in the panel or the thread's place.
fn shown(shell: &Entity<Shell>, cx: &mut VisualTestContext) -> Vec<PanelTab> {
    shell.read_with(cx, |shell, cx| {
        shell
            .shown_panel(cx)
            .map(|(_, tabs)| tabs.shown_tabs().into_iter().cloned().collect())
            .unwrap_or_default()
    })
}

/// The numbers of 5's terminals whose rows are lit.
fn lit(shell: &Entity<Shell>, cx: &mut VisualTestContext) -> Vec<u32> {
    view(shell, cx).read_with(cx, |view, _| {
        (1..=9).filter(|n| view.is_terminal_shown(*n)).collect()
    })
}

fn terminal_view(
    shell: &Entity<Shell>,
    tab: &PanelTab,
    cx: &mut VisualTestContext,
) -> Option<Entity<TerminalView>> {
    shell.read_with(cx, |shell, _| shell.terminal_view_of(tab).cloned())
}

fn has_focus(shell: &Entity<Shell>, tab: &PanelTab, cx: &mut VisualTestContext) -> bool {
    let view = terminal_view(shell, tab, cx).expect("the terminal's view");
    cx.update(|window, cx| view.focus_handle(cx).is_focused(window))
}

fn thread_has_focus(shell: &Entity<Shell>, cx: &mut VisualTestContext) -> bool {
    let view = view(shell, cx);
    cx.update(|window, cx| view.focus_handle(cx).is_focused(window))
}

fn is_streaming(shell: &Entity<Shell>, tab: &PanelTab, cx: &mut VisualTestContext) -> Option<bool> {
    let view = terminal_view(shell, tab, cx)?;
    Some(view.read_with(cx, |view, cx| view.terminal().read(cx).is_streaming()))
}

/// The requests the app sent that `matches`.
fn sent(matches: impl Fn(&Request) -> bool, cx: &mut VisualTestContext) -> usize {
    cx.update(|_, cx| {
        let sent = Machines::local(cx).read(cx).sent_for_test();
        sent.iter().filter(|request| matches(request)).count()
    })
}

fn closes(cx: &mut VisualTestContext) -> usize {
    sent(|request| matches!(request, Request::CloseTerminal(_)), cx)
}

fn close_tab(tab: &'static str, cx: &mut VisualTestContext) {
    // Its × shows under the mouse.
    let center = bounds(tab, cx).center();
    cx.simulate_mouse_move(center, None, Modifiers::none());
    click(&*format!("{tab}-close").leak(), cx);
}

const FIRST: &str = "panel-tab-terminal-5-1";
const SECOND: &str = "panel-tab-terminal-5-2";

/// Beside the thread a click on a terminal's row goes to its tab, named by what runs there with
/// a dot while it does, and its row is lit. Its tab's × leaves it running, its row's ends it.
#[gpui::test]
fn each_terminal_is_a_tab(cx: &mut TestAppContext) {
    let (shell, cx) = open_five(cx);
    crate::agent_view::show_every_block(cx);
    // Wide enough for the thread's panel beside the side panel.
    resize(2000., cx);
    list(5, &[(1, None), (2, Some("npm run dev"))], cx);
    set_panel(&shell, PanelState::Open, cx);
    click("panel-terminal-1", cx);
    click("panel-terminal-2", cx);
    assert_eq!(groups(&shell, cx), [[terminal(5, 1), terminal(5, 2)]]);
    assert_eq!(shown(&shell, cx), [terminal(5, 2)]);
    assert!(has_focus(&shell, &terminal(5, 2), cx));
    assert_eq!(lit(&shell, cx), [2]);
    let names = shell.read_with(cx, |shell, cx| {
        [1, 2].map(|n| shell.panel_tab_label(&terminal(5, n), cx).title.to_string())
    });
    assert_eq!(names, ["Terminal", "npm run dev"]);
    assert!(is_shown("panel-tab-terminal-5-2-state", cx));
    assert!(!is_shown("panel-tab-terminal-5-1-state", cx));
    // No drawer under the conversation, and no strip of tabs in the tab.
    assert!(!is_shown("terminal-drawer", cx));
    assert!(!is_shown("drawer-tab-1", cx));

    click("panel-terminal-1", cx);
    assert_eq!(groups(&shell, cx), [[terminal(5, 1), terminal(5, 2)]]);
    assert_eq!(shown(&shell, cx), [terminal(5, 1)]);
    assert!(has_focus(&shell, &terminal(5, 1), cx));

    close_tab(FIRST, cx);
    assert_eq!(groups(&shell, cx), [[terminal(5, 2)]]);
    assert_eq!(closes(cx), 0, "it runs on");
    assert!(is_shown("panel-terminal-1", cx));

    let row = bounds("panel-terminal-1", cx).center();
    cx.simulate_mouse_move(row, None, Modifiers::none());
    click("panel-terminal-close-1", cx);
    assert_eq!(closes(cx), 1);
    // A busy one asks first, and its tab goes with the answer, before the list says so.
    let row = bounds("panel-terminal-2", cx).center();
    cx.simulate_mouse_move(row, None, Modifiers::none());
    click("panel-terminal-close-2", cx);
    assert_eq!(groups(&shell, cx), [[terminal(5, 2)]]);
    cx.simulate_prompt_answer("Close");
    cx.run_until_parked();
    assert_eq!(closes(cx), 2);
    assert_eq!(groups(&shell, cx), Vec::<Vec<PanelTab>>::new());
}

/// A shell that exits closes its tab, beside the others or in the thread's place, and the
/// thread has the focus, where the app's shortcuts work.
#[gpui::test]
fn focus_leaves_an_ended_terminal(cx: &mut TestAppContext) {
    let (shell, cx) = open_five(cx);
    for state in [PanelState::Closed, PanelState::Open] {
        set_panel(&shell, state, cx);
        list(5, &[(1, None), (2, None)], cx);
        for number in [1, 2] {
            shell.update(cx, |shell, cx| {
                shell.open_terminal(key(5), Some(number), cx)
            });
            cx.run_until_parked();
            settle(cx);
        }
        assert!(has_focus(&shell, &terminal(5, 2), cx), "{state:?}");

        list(5, &[(1, None)], cx);
        assert!(!is_shown(SECOND, cx), "{state:?}");
        assert!(thread_has_focus(&shell, cx), "{state:?}");
        // Beside the thread the other stays.
        let left = match state {
            PanelState::Open => vec![terminal(5, 1)],
            _ => Vec::new(),
        };
        assert_eq!(shown(&shell, cx), left);
    }
}

/// ⌘J goes to the terminal shown last and, there already, puts its tab away, the terminal
/// running on; the first one starts by itself.
#[gpui::test]
fn cmd_j_goes_to_the_terminal_shown_last(cx: &mut TestAppContext) {
    let (shell, cx) = open_five(cx);
    list(5, &[], cx);
    set_panel(&shell, PanelState::Open, cx);
    press(ToggleTerminal, cx);
    assert_eq!(shown(&shell, cx), [terminal(5, 1)]);
    assert!(has_focus(&shell, &terminal(5, 1), cx));
    let first = |request: &Request| matches!(request, Request::SubscribeTerminal(key) if *key == TerminalKey::Drawer(ThreadId(5)));
    assert_eq!(sent(first, cx), 1, "which starts it");
    // The server hasn't listed it yet, which leaves the tab.
    list(6, &[], cx);
    assert_eq!(shown(&shell, cx), [terminal(5, 1)]);

    list(5, &[(1, None), (2, None), (3, None)], cx);
    for number in [2, 3] {
        shell.update(cx, |shell, cx| {
            shell.open_terminal(key(5), Some(number), cx)
        });
        cx.run_until_parked();
    }
    click(SECOND, cx);
    let view = terminal_view(&shell, &terminal(5, 2), cx);
    press(ToggleTerminal, cx);
    assert_eq!(groups(&shell, cx), [[terminal(5, 1), terminal(5, 3)]]);
    press(ToggleTerminal, cx);
    assert_eq!(shown(&shell, cx), [terminal(5, 2)]);
    assert_eq!(
        terminal_view(&shell, &terminal(5, 2), cx),
        view,
        "as it was"
    );
    assert_eq!(closes(cx), 0);
}

/// A terminal's own keys leave the app one that puts it away, where the shell has Ctrl-J.
#[gpui::test]
fn a_terminal_has_a_key_back_to_the_thread(cx: &mut TestAppContext) {
    let (shell, cx) = open_five(cx);
    list(5, &[(1, None)], cx);
    set_panel(&shell, PanelState::Open, cx);
    press(ToggleTerminal, cx);
    assert!(has_focus(&shell, &terminal(5, 1), cx));
    cx.simulate_keystrokes("ctrl-`");
    cx.run_until_parked();
    settle(cx);
    assert_eq!(shown(&shell, cx), Vec::<PanelTab>::new());
    assert!(thread_has_focus(&shell, cx));
    cx.simulate_keystrokes("ctrl-`");
    cx.run_until_parked();
    settle(cx);
    assert!(has_focus(&shell, &terminal(5, 1), cx));
}

/// New Terminal says why nothing opened, by the composer, until one is asked for again.
#[gpui::test]
fn a_terminal_that_cannot_start_says_why(cx: &mut TestAppContext) {
    let (shell, cx) = open_five(cx);
    list(5, &[(1, None)], cx);
    set_panel(&shell, PanelState::Open, cx);
    cx.update(|_, cx| {
        Machines::local(cx).update(cx, |client, _| client.answer_for_test(|_| None));
    });
    for _ in 0..2 {
        shell.update(cx, |shell, cx| shell.open_terminal(key(5), None, cx));
        cx.run_until_parked();
        settle(cx);
        assert!(is_shown("composer-error", cx));
        // Dismissed, the same failure shows again the next time.
        click("dismiss-error", cx);
        assert!(!is_shown("composer-error", cx));
    }
    assert_eq!(shown(&shell, cx), Vec::<PanelTab>::new());
}

/// Two terminals split are both on screen, their rows lit, and only what's on screen streams.
#[gpui::test]
fn only_terminals_on_screen_stream(cx: &mut TestAppContext) {
    let (shell, cx) = open_five(cx);
    crate::agent_view::show_every_block(cx);
    resize(2000., cx);
    list(5, &[(1, None), (2, None)], cx);
    set_panel(&shell, PanelState::Open, cx);
    click("panel-terminal-1", cx);
    click("panel-terminal-2", cx);
    assert_eq!(is_streaming(&shell, &terminal(5, 1), cx), Some(false));
    assert_eq!(is_streaming(&shell, &terminal(5, 2), cx), Some(true));

    // Dragged to the right edge of its own group.
    let group = bounds("panel-group-1", cx);
    let from = bounds(SECOND, cx).center();
    let to = point(group.right() - px(20.), group.center().y);
    let none = Modifiers::none();
    cx.simulate_mouse_down(from, MouseButton::Left, none);
    cx.simulate_mouse_move(from + point(px(0.), px(4.)), MouseButton::Left, none);
    for _ in 0..2 {
        cx.simulate_mouse_move(to, MouseButton::Left, none);
    }
    cx.simulate_mouse_up(to, MouseButton::Left, none);
    cx.run_until_parked();
    assert_eq!(groups(&shell, cx), [[terminal(5, 1)], [terminal(5, 2)]]);
    assert_eq!(lit(&shell, cx), [1, 2]);
    for number in [1, 2] {
        let tab = terminal(5, number);
        assert_eq!(is_streaming(&shell, &tab, cx), Some(true), "{number}");
    }

    open(&shell, 6, cx);
    for number in [1, 2] {
        let tab = terminal(5, number);
        assert_eq!(is_streaming(&shell, &tab, cx), Some(false), "{number}");
    }
}

/// With the panel closed a terminal has the thread's place: the thread's panel is whole beside
/// it, its row lit, and over it are the project, the thread, whose title goes back, and its
/// name. Escape stays its program's.
#[gpui::test]
fn a_terminal_takes_the_threads_place(cx: &mut TestAppContext) {
    let (shell, cx) = open_five(cx);
    crate::agent_view::show_every_block(cx);
    list(5, &[(1, None), (2, Some("cargo"))], cx);
    let panel = bounds("thread-inspector", cx);
    let sidebar = bounds("sidebar", cx);
    let header = [
        bounds("thread-header-project", cx),
        bounds("thread-header-details", cx),
    ];
    let of_panel = |cx: &mut VisualTestContext| {
        [
            "panel-terminal-1",
            "panel-terminal-new",
            "thread-panel-foot",
        ]
        .map(|part| bounds(part, cx))
    };
    let parts = of_panel(cx);

    click("panel-terminal-2", cx);
    assert!(!is_shown("agent-conversation", cx));
    assert!(!is_shown("tabbed-panel", cx));
    assert!(has_focus(&shell, &terminal(5, 2), cx));
    assert_eq!(lit(&shell, cx), [2]);
    assert_eq!(bounds("thread-inspector", cx), panel);
    assert_eq!(of_panel(cx), parts, "the panel stays as it is");
    assert!(!is_shown("back-line", cx));
    let place = bounds("terminal-place", cx);
    assert_eq!(
        (place.left(), place.right()),
        (sidebar.right(), panel.left())
    );
    assert_eq!(
        [
            bounds("thread-header-project", cx),
            bounds("thread-header-details", cx),
        ],
        header
    );
    let back = bounds("terminal-place-back", cx);
    assert!(back.left() > header[0].right());
    assert!(bounds("terminal-place-name", cx).left() > back.right());

    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert_eq!(shown(&shell, cx), [terminal(5, 2)], "Escape is cargo's");
    // From one terminal to another, and back by the title.
    click("panel-terminal-1", cx);
    assert_eq!(shown(&shell, cx), [terminal(5, 1)]);
    assert_eq!(lit(&shell, cx), [1]);
    click("terminal-place-back", cx);
    assert!(is_shown("agent-conversation", cx));
    assert!(!is_shown("terminal-place", cx));
    assert!(thread_has_focus(&shell, cx));
    assert_eq!(lit(&shell, cx), Vec::<u32>::new());

    // ⌘J goes there and back, and the header's button puts the panel away as over the thread.
    press(ToggleTerminal, cx);
    assert_eq!(shown(&shell, cx), [terminal(5, 1)]);
    click("thread-header-details", cx);
    assert!(!is_shown("thread-inspector", cx));
    assert_eq!(bounds("terminal-place", cx).right(), px(1440.));
    press(ToggleTerminal, cx);
    assert!(is_shown("agent-conversation", cx));
    assert!(thread_has_focus(&shell, cx));
}

/// New Terminal and `/terminal` show another one there, and its own ⋯ too, which also ends it.
#[gpui::test]
fn a_new_terminal_takes_the_threads_place(cx: &mut TestAppContext) {
    let (shell, cx) = open_five(cx);
    crate::agent_view::show_every_block(cx);
    list(5, &[(1, None)], cx);
    click("panel-terminal-new", cx);
    assert_eq!(shown(&shell, cx), [terminal(5, 2)]);
    assert!(has_focus(&shell, &terminal(5, 2), cx));
    click("terminal-place-back", cx);
    view(&shell, cx).update(cx, |view, cx| view.run_command_for_test("terminal", cx));
    cx.run_until_parked();
    settle(cx);
    assert_eq!(shown(&shell, cx), [terminal(5, 3)]);

    let choose = |entry: &'static str, cx: &mut VisualTestContext| {
        click("terminal-menu", cx);
        for _ in 0..3 {
            cx.update(|window, _| window.refresh());
            cx.run_until_parked();
        }
        click(entry, cx);
    };
    choose("MENU_ITEM-New Terminal", cx);
    assert_eq!(shown(&shell, cx), [terminal(5, 4)]);
    choose("MENU_ITEM-Close Terminal", cx);
    assert_eq!(closes(cx), 1);
    assert!(is_shown("agent-conversation", cx));
    assert!(thread_has_focus(&shell, cx));
}

/// What's typed over a terminal isn't the thread's: a request it has can't be answered unseen.
#[gpui::test]
fn the_threads_keys_rest_under_a_terminal(cx: &mut TestAppContext) {
    let (shell, cx) = open_five(cx);
    crate::agent_view::show_every_block(cx);
    list(5, &[(1, None)], cx);
    let in_thread = |cx: &mut VisualTestContext| {
        cx.update(|window, _| {
            window
                .context_stack()
                .iter()
                .any(|context| context.contains("AgentThread"))
        })
    };
    shell.update_in(cx, |shell, window, cx| shell.focus_main(window, cx));
    cx.run_until_parked();
    assert!(in_thread(cx));
    click("panel-terminal-1", cx);
    assert!(has_focus(&shell, &terminal(5, 1), cx));
    assert!(!in_thread(cx));
}

/// The icon moves the terminal in the thread's place beside the thread, the same view with the
/// focus, sized to where it is, and closing the panel gives the thread its place alone.
#[gpui::test]
fn the_icon_moves_a_terminal_beside(cx: &mut TestAppContext) {
    let (shell, cx) = open_five(cx);
    crate::agent_view::show_every_block(cx);
    list(5, &[(1, None)], cx);
    click("panel-terminal-1", cx);
    let place = bounds("thread-terminal", cx);
    let view = terminal_view(&shell, &terminal(5, 1), cx);
    assert!(view.is_some());
    press(ToggleSidePanel, cx);
    assert_eq!(groups(&shell, cx), [[terminal(5, 1)]]);
    assert!(is_shown("agent-conversation", cx));
    assert_eq!(terminal_view(&shell, &terminal(5, 1), cx), view);
    assert!(has_focus(&shell, &terminal(5, 1), cx));
    let beside = bounds("thread-terminal", cx);
    let group = bounds("panel-group-1", cx);
    assert!(beside.left() > group.left() && beside.right() < group.right());
    assert_ne!(beside.size, place.size);
    let sized = view.is_some_and(|view| {
        view.read_with(cx, |view, cx| {
            view.terminal().read(cx).is_sized_by(view_id(&shell, cx))
        })
    });
    assert!(sized, "it takes the size it has there");
    press(ToggleSidePanel, cx);
    assert!(is_shown("agent-conversation", cx));
    assert!(!is_shown("terminal-place", cx));
}

fn view_id(shell: &Entity<Shell>, cx: &App) -> gpui::EntityId {
    shell
        .read(cx)
        .terminal_view_of(&terminal(5, 1))
        .map(|view| view.entity_id())
        .expect("the terminal's view")
}

/// The tab of a terminal that ended while the app was closed goes once its server's list is
/// here, and nothing starts one in its place. Until then, or while its machine is away, the tab
/// is there and closes as any other.
#[gpui::test]
fn a_tab_kept_from_before_waits_for_the_servers_list(cx: &mut TestAppContext) {
    let (shell, cx) = open_five(cx);
    let client = cx.update(|_, cx| Machines::local(cx));
    client.update(cx, |client, cx| {
        client.set_status_for_test(crate::server_client::MachineStatus::Connecting, cx)
    });
    let subscribes = |cx: &mut VisualTestContext| {
        sent(
            |request| matches!(request, Request::SubscribeTerminal(_)),
            cx,
        )
    };
    cx.update(|_, cx| {
        PanelLayouts::update_tabs(
            key(6),
            |tabs| {
                for number in [1, 2, 3] {
                    tabs.open(terminal(6, number));
                }
            },
            cx,
        );
    });
    set_panel(&shell, PanelState::Open, cx);
    open(&shell, 6, cx);
    assert_eq!(
        groups(&shell, cx),
        [[terminal(6, 1), terminal(6, 2), terminal(6, 3)]]
    );
    assert_eq!(subscribes(cx), 0, "asking for its screen would start it");
    close_tab("panel-tab-terminal-6-3", cx);
    assert_eq!(groups(&shell, cx), [[terminal(6, 1), terminal(6, 2)]]);

    list(6, &[(1, None)], cx);
    assert_eq!(groups(&shell, cx), [[terminal(6, 1)]]);
    assert_eq!(subscribes(cx), 1);
    assert_eq!(is_streaming(&shell, &terminal(6, 1), cx), Some(true));
}

/// Until a machine that's back says what runs there, what's known of it closes no tab.
#[gpui::test]
fn tabs_stay_while_their_machine_connects(cx: &mut TestAppContext) {
    let (shell, cx) = open_five(cx);
    list(5, &[(1, None)], cx);
    set_panel(&shell, PanelState::Open, cx);
    press(ToggleTerminal, cx);
    let client = cx.update(|_, cx| Machines::local(cx));
    client.update(cx, |client, cx| {
        client.set_status_for_test(crate::server_client::MachineStatus::Connecting, cx)
    });
    cx.update(|_, cx| list_for_test(&client, ThreadId(5), &[], cx));
    cx.run_until_parked();
    assert_eq!(shown(&shell, cx), [terminal(5, 1)]);
    list(5, &[], cx);
    assert_eq!(shown(&shell, cx), Vec::<PanelTab>::new());
}

/// A terminal that ends closes its own tab in its own thread's panel, whichever is open.
#[gpui::test]
fn a_hidden_threads_terminal_closes_its_own_tab(cx: &mut TestAppContext) {
    let (shell, cx) = open_five(cx);
    set_panel(&shell, PanelState::Open, cx);
    for thread in [5, 6] {
        list(thread, &[(1, None)], cx);
        open(&shell, thread, cx);
        shell.update(cx, |shell, cx| {
            shell.open_terminal(key(thread), Some(1), cx)
        });
        cx.run_until_parked();
    }
    list(5, &[], cx);
    let has_tab = |thread: u64, cx: &mut VisualTestContext| {
        cx.update(|_, cx| {
            PanelLayouts::tabs(key(thread), cx)
                .find(&terminal(thread, 1))
                .is_some()
        })
    };
    assert!(has_tab(6, cx));
    assert!(!has_tab(5, cx));
}

/// `/terminal` in a subthread's tab opens the subthread's terminal as a tab there too. ⌘J stays
/// the thread's own.
#[gpui::test]
fn a_subthreads_terminal_is_a_tab_beside_it(cx: &mut TestAppContext) {
    let (shell, cx) = open_five(cx);
    list(5, &[], cx);
    set_panel(&shell, PanelState::Open, cx);
    shell.update_in(cx, |shell, window, cx| {
        shell.open_in_panel(PanelTab::thread(key(7)), window, cx)
    });
    cx.run_until_parked();
    let subthread = shell.read_with(cx, |shell, _| match &shell.panel_views[&key(7)].view {
        ThreadView::Agent(view) => view.clone(),
        ThreadView::Terminal(_) => panic!("7 has an agent"),
    });
    subthread.update(cx, |view, cx| view.run_command_for_test("terminal", cx));
    cx.run_until_parked();
    let tabs = [PanelTab::thread(key(7)), terminal(7, 1)];
    assert_eq!(groups(&shell, cx), std::slice::from_ref(&tabs));
    assert!(has_focus(&shell, &terminal(7, 1), cx));
    assert!(!is_shown("terminal-drawer", cx));
    assert_eq!(lit(&shell, cx), Vec::<u32>::new(), "it isn't one of 5's");

    press(ToggleTerminal, cx);
    assert_eq!(shown(&shell, cx), [terminal(5, 1)]);
    // Its tab outlives the subthread's, and goes with the terminal.
    close_tab("panel-tab-local-7", cx);
    assert_eq!(groups(&shell, cx), [[terminal(7, 1), terminal(5, 1)]]);
    list(7, &[(1, None)], cx);
    list(7, &[], cx);
    assert_eq!(groups(&shell, cx), [[terminal(5, 1)]]);
}

/// Where the thread's panel has no room beside the terminal, its Details float over it: a click
/// in the terminal puts them away, and one on a row there is the row's.
#[gpui::test]
fn the_details_float_over_a_terminal(cx: &mut TestAppContext) {
    let (shell, cx) = open_five(cx);
    crate::agent_view::show_every_block(cx);
    list(5, &[(1, None)], cx);
    resize(1000., cx);
    press(ToggleTerminal, cx);
    assert!(!is_shown("thread-inspector", cx));
    click("thread-header-details", cx);
    let details = bounds("thread-inspector", cx);
    let place = bounds("terminal-place", cx);
    assert!(details.left() > place.left() && details.right() < place.right());
    let screen = bounds("thread-terminal", cx);
    let at = point(screen.left() + px(30.), screen.bottom() - px(20.));
    cx.simulate_click(at, Modifiers::none());
    cx.run_until_parked();
    assert!(!is_shown("thread-inspector", cx));
    assert!(is_shown("terminal-place", cx));

    click("thread-header-details", cx);
    click("panel-terminal-new", cx);
    assert_eq!(shown(&shell, cx), [terminal(5, 2)]);
    assert!(!is_shown("thread-inspector", cx));
}

/// It fades in over the conversation and out again, in the one view, and a file from under it.
#[gpui::test]
fn a_terminal_fades_in_and_out(cx: &mut TestAppContext) {
    let (shell, cx) = open_five(cx);
    list(5, &[(1, None)], cx);
    let panel = bounds("thread-inspector", cx);
    for _ in 0..2 {
        // There, then back.
        cx.dispatch_action(ToggleTerminal);
        cx.run_until_parked();
        assert!(is_shown("agent-conversation", cx));
        assert!(is_shown("terminal-place", cx));
        assert!(!is_shown("full-place-fade", cx), "its view is drawn once");
        assert_eq!(bounds("thread-inspector", cx), panel);
        settle(cx);
        assert_ne!(
            is_shown("agent-conversation", cx),
            is_shown("terminal-place", cx)
        );
    }
    press(ToggleTerminal, cx);
    open_file(&shell, "/tmp/demo/src/pay.ts", cx);
    assert!(is_shown("full-place", cx));
    assert!(!is_shown("terminal-place", cx));
    cx.dispatch_action(ToggleTerminal);
    cx.run_until_parked();
    assert!(is_shown("full-place-fade", cx));
    assert!(is_shown("terminal-place", cx) && !is_shown("agent-conversation", cx));
    settle(cx);
    assert!(!is_shown("full-place", cx));
    assert!(is_shown("terminal-place", cx));
}

/// Narrowed to a phone's width, what a terminal covered shows, and a terminal fills the
/// page there; widened again it's gone, and the next has the thread's place.
#[gpui::test]
fn a_phone_has_them_in_its_page(cx: &mut TestAppContext) {
    let (shell, cx) = open_five(cx);
    list(5, &[(1, None), (2, None)], cx);
    press(ToggleTerminal, cx);
    assert!(is_shown("terminal-place", cx));
    shell.update(cx, |shell, _| shell.mobile_showing_thread = true);
    // As a phone's sheet does: there's no keyboard.
    let toggle = |cx: &mut VisualTestContext| {
        shell.update_in(cx, |shell, window, cx| {
            shell.toggle_terminal(&ToggleTerminal, window, cx)
        });
        cx.run_until_parked();
        settle(cx);
    };
    resize(390., cx);
    settle(cx);
    assert!(!is_shown("terminal-place", cx));
    assert!(is_shown("agent-conversation", cx));
    toggle(cx);
    assert!(is_shown("terminal-drawer", cx));
    assert!(!is_shown("agent-conversation", cx));
    assert!(is_shown("drawer-tab-1", cx) && is_shown("drawer-tab-2", cx));
    toggle(cx);
    assert!(!is_shown("terminal-drawer", cx));

    toggle(cx);
    resize(1440., cx);
    settle(cx);
    assert!(!is_shown("terminal-drawer", cx));
    assert!(thread_has_focus(&shell, cx), "it had been in the drawer");
    toggle(cx);
    assert!(is_shown("terminal-place", cx));
}
