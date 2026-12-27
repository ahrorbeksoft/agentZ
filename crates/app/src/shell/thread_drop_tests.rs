//! A thread dragged from the sidebar onto a composer: the composer shows where it would land
//! while it's held there, and letting go mentions it, as picking it from the @ menu does,
//! without pinning, archiving or moving it in the list. The open thread is offered no place
//! of its own, and a drag that ends without the sidebar hearing it leaves nothing held.

use agentz_protocol::{PromptPart, Request};
use gpui::{Modifiers, MouseButton, Pixels, Point, TestAppContext, VisualTestContext, point, px};
use projects::ThreadId;
use std::cell::RefCell;
use std::rc::Rc;

use super::draft_tests::{active_thread, demo_snapshot, install_mock_agent};
use super::panel_tests::{open_beside, open_shell, set_panel};
use super::*;
use crate::server_client::ServerClient;
use crate::tabbed_panel::{PanelState, PanelTab};

#[gpui::test]
fn a_thread_dropped_on_the_composer_is_mentioned(cx: &mut TestAppContext) {
    let requests: Rc<RefCell<Vec<Request>>> = Rc::default();
    let store = cx.update(|cx| {
        crate::init_for_test(cx);
        let client = ServerClient::new_for_test(MachineId::Local, "This Mac".into(), cx);
        let requests = requests.clone();
        client.update(cx, |client, cx| {
            client.set_online_for_test(cx);
            client.answer_for_test(move |request| {
                requests.borrow_mut().push(request.clone());
                match request {
                    Request::CreateThread { project_id, .. } => Some(
                        agentz_protocol::Response::ThreadCreated(ThreadId(7 + project_id.0)),
                    ),
                    _ => None,
                }
            });
        });
        let store = client.read(cx).projects().clone();
        crate::machines::init_for_test(vec![client], cx);
        crate::sidebar::init(cx);
        install_mock_agent(cx);
        store
    });
    let (shell, cx) = cx.add_window_view(|window, cx| Shell::new(window, cx));
    cx.simulate_resize(gpui::size(px(1400.), px(1000.)));
    store.update(cx, |store, cx| {
        store.set_snapshot(demo_snapshot(&[], &[]), cx)
    });
    cx.run_until_parked();
    // The draft in api, beside the sidebar's cards.
    assert_eq!(active_thread(&shell, cx), Some(9));
    let card = cx
        .debug_bounds("thread-card-5")
        .expect("demo's thread is in the sidebar");
    let composer = cx.debug_bounds("composer").expect("the draft's composer");
    assert!(cx.debug_bounds("composer-drop-highlight").is_none());
    requests.borrow_mut().clear();

    cx.simulate_mouse_down(card.center(), MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_move(
        card.center() + point(px(0.), px(4.)),
        MouseButton::Left,
        Modifiers::none(),
    );
    for _ in 0..2 {
        cx.simulate_mouse_move(composer.center(), MouseButton::Left, Modifiers::none());
    }
    assert!(
        cx.debug_bounds("composer-drop-highlight").is_some(),
        "the composer shows where it lands"
    );
    cx.simulate_mouse_up(composer.center(), MouseButton::Left, Modifiers::none());
    cx.run_until_parked();

    assert!(cx.debug_bounds("composer-drop-highlight").is_none());
    let prompt = shell.read_with(cx, |shell, cx| {
        let key = ThreadKey {
            machine: MachineId::Local,
            thread: ThreadId(9),
        };
        match shell.open_threads.get(&key).map(|open| &open.view) {
            Some(ThreadView::Agent(view)) => view.read(cx).composer_prompt_for_test(cx),
            _ => panic!("the draft's view"),
        }
    });
    assert!(
        prompt.contains(&PromptPart::Thread(ThreadId(5))),
        "{prompt:?}"
    );
    // Letting go there doesn't also move the thread in the sidebar.
    let organizing: Vec<_> = requests
        .borrow()
        .iter()
        .filter(|request| {
            matches!(
                request,
                Request::PinThread { .. }
                    | Request::UnpinThread(_)
                    | Request::ArchiveThread(_)
                    | Request::ReorderThreads { .. }
            )
        })
        .cloned()
        .collect();
    assert!(organizing.is_empty(), "{organizing:?}");
}

fn key(thread: u64) -> ThreadKey {
    ThreadKey {
        machine: MachineId::Local,
        thread: ThreadId(thread),
    }
}

fn center(selector: &'static str, cx: &mut VisualTestContext) -> Point<Pixels> {
    cx.debug_bounds(selector)
        .unwrap_or_else(|| panic!("{selector} is shown"))
        .center()
}

/// The shell with demo's threads 5, open, and 6 on a machine that reads as connected, so the
/// conversation has its composer. The side panel is open, with nothing in it.
fn open_five(cx: &mut TestAppContext) -> (Entity<Shell>, &mut VisualTestContext) {
    let (shell, cx) = open_shell(cx);
    cx.update(|_, cx| Machines::local(cx).update(cx, |client, cx| client.set_online_for_test(cx)));
    open_beside(&shell, 5, cx);
    (shell, cx)
}

/// Picks up a thread's card and holds it at `at`.
fn hold_card(card: &'static str, at: Point<Pixels>, cx: &mut VisualTestContext) {
    let start = center(card, cx);
    cx.simulate_mouse_down(start, MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_move(
        start + point(px(0.), px(4.)),
        MouseButton::Left,
        Modifiers::none(),
    );
    for _ in 0..2 {
        cx.simulate_mouse_move(at, MouseButton::Left, Modifiers::none());
    }
}

fn let_go(at: Point<Pixels>, cx: &mut VisualTestContext) {
    cx.simulate_mouse_up(at, MouseButton::Left, Modifiers::none());
    cx.run_until_parked();
}

/// The requests that pin, unpin, archive, unarchive or reorder threads.
fn moves(cx: &mut VisualTestContext) -> Vec<Request> {
    cx.update(|_, cx| {
        let client = Machines::global(cx)
            .read(cx)
            .client(MachineId::Local, cx)
            .expect("this Mac");
        client
            .read(cx)
            .sent_for_test()
            .into_iter()
            .filter(|request| {
                matches!(
                    request,
                    Request::PinThread { .. }
                        | Request::UnpinThread(_)
                        | Request::ArchiveThread(_)
                        | Request::UnarchiveThread(_)
                        | Request::ReorderThreads { .. }
                )
            })
            .collect()
    })
}

fn prompt(shell: &Entity<Shell>, thread: u64, cx: &mut VisualTestContext) -> Vec<PromptPart> {
    shell.read_with(cx, |shell, cx| {
        match shell
            .open_threads
            .get(&key(thread))
            .or_else(|| shell.panel_views.get(&key(thread)))
            .map(|open| &open.view)
        {
            Some(ThreadView::Agent(view)) => view.read(cx).composer_prompt_for_test(cx),
            _ => panic!("{thread}'s view"),
        }
    })
}

/// Let go over the conversation at Archived's height, where nothing takes it, a thread stays
/// where it is, though the sidebar says Archive at that height.
#[gpui::test]
fn a_thread_let_go_over_the_conversation_is_not_archived(cx: &mut TestAppContext) {
    let (_, cx) = open_five(cx);
    let sidebar = cx.debug_bounds("sidebar").expect("the sidebar");
    let start = center("thread-card-6", cx);
    hold_card("thread-card-6", start, cx);
    let archived = center("archived-shelf-toggle", cx);
    let composer = cx.debug_bounds("composer").expect("the composer");
    cx.simulate_mouse_move(archived, MouseButton::Left, Modifiers::none());
    assert!(cx.debug_bounds("drop-badge-Archive").is_some());

    // Between the sidebar and the composer, past the slack.
    let over_conversation = point(sidebar.right() + px(40.), archived.y);
    assert!(!composer.contains(&over_conversation));
    cx.simulate_mouse_move(over_conversation, MouseButton::Left, Modifiers::none());
    assert!(cx.debug_bounds("drop-badge-Archive").is_none());
    let_go(over_conversation, cx);
    assert_eq!(moves(cx), []);
    assert!(cx.debug_bounds("thread-card-6").is_some());
    assert!(cx.debug_bounds("side-drop").is_none());
}

/// Escape puts a held thread back, in the list and over a place that takes it, and the button
/// still down neither picks it up again nor drops it.
#[gpui::test]
fn escape_cancels_a_held_thread(cx: &mut TestAppContext) {
    let (shell, cx) = open_five(cx);
    cx.update(|_, cx| cx.set_reduce_motion(true));
    let card = cx.debug_bounds("thread-card-6").expect("6's card");
    let start = center("thread-card-6", cx);
    hold_card("thread-card-6", start, cx);
    let archived = center("archived-shelf-toggle", cx);
    let composer = center("composer", cx);
    cx.simulate_keystrokes("escape");
    let_go(start, cx);
    for at in [archived, composer] {
        hold_card("thread-card-6", at, cx);
        assert!(cx.update(|_, cx| cx.has_active_drag()));
        cx.simulate_keystrokes("escape");
        cx.run_until_parked();
        assert!(!cx.update(|_, cx| cx.has_active_drag()));
        cx.simulate_mouse_move(
            at + point(px(12.), px(0.)),
            MouseButton::Left,
            Modifiers::none(),
        );
        assert!(!cx.update(|_, cx| cx.has_active_drag()));
        let_go(at, cx);
        assert_eq!(cx.debug_bounds("thread-card-6"), Some(card));
    }
    assert_eq!(moves(cx), []);
    assert!(
        !prompt(&shell, 5, cx)
            .iter()
            .any(|part| matches!(part, PromptPart::Thread(_)))
    );
    assert_eq!(
        shell.read_with(cx, |shell, _| shell.active_thread),
        Some(key(5)),
        "letting go isn't a click"
    );
}

/// A panel filling the thread's area starts at the sidebar's edge, within the slack: there the
/// panel alone has the thread.
#[gpui::test]
fn a_panel_by_the_sidebars_edge_takes_the_thread(cx: &mut TestAppContext) {
    let (shell, cx) = open_five(cx);
    shell.update_in(cx, |shell, window, cx| {
        shell.open_in_panel(PanelTab::Changes, window, cx);
    });
    set_panel(&shell, PanelState::FullScreen, cx);
    let start = center("thread-card-6", cx);
    hold_card("thread-card-6", start, cx);
    let archived = center("archived-shelf-toggle", cx);
    let panel = cx.debug_bounds("tabbed-panel").expect("the panel");
    let sidebar = cx.debug_bounds("sidebar").expect("the sidebar");
    let near = point(panel.left() + px(10.), archived.y);
    assert!(near.x < sidebar.right() + px(24.));
    cx.simulate_mouse_move(near, MouseButton::Left, Modifiers::none());
    assert!(cx.debug_bounds("panel-thread-drop").is_some());
    assert!(cx.debug_bounds("drop-badge-Archive").is_none());
    let_go(near, cx);
    assert!(cx.debug_bounds("panel-tab-local-6").is_some());
    assert_eq!(moves(cx), []);
}

/// The open thread is offered neither its own composer nor a place beside itself, and letting
/// it go on either does nothing.
#[gpui::test]
fn the_open_thread_is_offered_no_place_of_its_own(cx: &mut TestAppContext) {
    let (shell, cx) = open_five(cx);
    let composer = center("composer", cx);
    let right = point(px(1950.), px(400.));
    for at in [composer, right] {
        hold_card("thread-card-5", at, cx);
        assert!(cx.debug_bounds("composer-drop").is_none());
        assert!(cx.debug_bounds("composer-drop-highlight").is_none());
        assert!(cx.debug_bounds("side-drop").is_none());
        assert!(cx.debug_bounds("side-room").is_none());
        assert!(cx.debug_bounds("drop-badge-Archive").is_none());
        let_go(at, cx);
        assert_eq!(prompt(&shell, 5, cx), []);
        assert!(cx.debug_bounds("tabbed-panel").is_none());
        assert_eq!(moves(cx), []);
        assert_eq!(
            shell.read_with(cx, |shell, _| shell.active_thread),
            Some(key(5))
        );
    }

    // Nor does the panel, open with another thread in it.
    shell.update_in(cx, |shell, window, cx| {
        shell.open_in_panel(PanelTab::thread(key(6)), window, cx)
    });
    cx.run_until_parked();
    let tab = center("panel-group-1", cx);
    hold_card("thread-card-5", tab, cx);
    assert!(cx.debug_bounds("panel-thread-drop").is_none());
    let_go(tab, cx);
    assert!(cx.debug_bounds("panel-tab-local-5").is_none());
    assert!(cx.debug_bounds("panel-tab-local-6").is_some());
    assert_eq!(moves(cx), []);

    // Another thread still has both.
    hold_card("thread-card-6", composer, cx);
    assert!(cx.debug_bounds("panel-thread-drop").is_some());
    let_go(composer, cx);
}

/// A composer in a tab doesn't take its own thread either.
#[gpui::test]
fn a_tabs_composer_does_not_take_its_own_thread(cx: &mut TestAppContext) {
    let (shell, cx) = open_five(cx);
    shell.update_in(cx, |shell, window, cx| {
        shell.open_in_panel(PanelTab::thread(key(6)), window, cx)
    });
    cx.run_until_parked();
    let view = shell.read_with(cx, |shell, _| {
        match shell.panel_views.get(&key(6)).map(|open| &open.view) {
            Some(ThreadView::Agent(view)) => view.clone(),
            _ => panic!("the tab's view"),
        }
    });
    let own = view.read_with(cx, |view, cx| view.takes_dropped_thread(key(6), cx));
    let other = view.read_with(cx, |view, cx| view.takes_dropped_thread(key(5), cx));
    assert_eq!((own, other), (false, true));
}

/// The sidebar hidden while a thread is held: the thread let go of meanwhile is held nowhere,
/// and the sidebar comes back with no drag.
#[gpui::test]
fn a_drag_ended_with_the_sidebar_away_leaves_nothing_held(cx: &mut TestAppContext) {
    let (_, cx) = open_five(cx);
    let hide_sidebar = |cx: &mut VisualTestContext| {
        cx.update(|_, cx| {
            crate::app_settings::AppSettingsStore::global(cx).update(cx, |store, cx| {
                store.update(
                    |settings| settings.is_sidebar_hidden = !settings.is_sidebar_hidden,
                    cx,
                )
            })
        });
        cx.run_until_parked();
    };
    let start = center("thread-card-6", cx);
    hold_card("thread-card-6", start, cx);
    let at = center("archived-shelf-toggle", cx);
    cx.simulate_mouse_move(at, MouseButton::Left, Modifiers::none());
    // Still in the sidebar: nothing outside is offered.
    assert!(cx.debug_bounds("side-drop").is_none());
    hide_sidebar(cx);
    assert!(cx.debug_bounds("sidebar").is_none());
    let_go(at, cx);
    assert!(cx.debug_bounds("side-drop").is_none());
    hide_sidebar(cx);
    assert!(cx.debug_bounds("sidebar").is_some());
    assert!(cx.debug_bounds("side-drop").is_none());
    assert!(cx.debug_bounds("drag-label-Pinned").is_none());
    assert!(cx.debug_bounds("held-thread").is_none());
    assert_eq!(moves(cx), []);
}

/// The slides and fades over, as a frame drawn after them shows it.
fn settle(cx: &mut VisualTestContext) {
    for _ in 0..3 {
        cx.executor()
            .advance_clock(crate::slide_drag::SLIDE_DURATION);
        cx.update(|window, _| window.refresh());
        cx.run_until_parked();
    }
}

fn hold(at: Point<Pixels>, cx: &mut VisualTestContext) {
    for _ in 0..2 {
        cx.simulate_mouse_move(at, MouseButton::Left, Modifiers::none());
    }
}

/// A MacBook's window and an ultrawide's.
const WINDOWS: [f32; 2] = [1440., 3440.];

fn resize(width: f32, cx: &mut VisualTestContext) {
    cx.simulate_resize(gpui::size(px(width), px(900.)));
    cx.run_until_parked();
    settle(cx);
}

/// In the sidebar nothing outside is offered. Out of it both places get their outline, with
/// the window as it was, and the label names the one it's over.
#[gpui::test]
fn the_places_come_up_as_the_thread_leaves_the_sidebar(cx: &mut TestAppContext) {
    let (_, cx) = open_five(cx);
    for width in WINDOWS {
        resize(width, cx);
        let start = center("thread-card-6", cx);
        let composer = cx.debug_bounds("composer").expect("the composer");
        let sidebar = cx.debug_bounds("sidebar").expect("the sidebar");
        hold_card("thread-card-6", start, cx);
        assert!(cx.debug_bounds("composer-drop").is_none());
        assert!(cx.debug_bounds("side-drop").is_none());
        assert!(cx.debug_bounds("held-thread-label").is_none());

        let nowhere = point(sidebar.right() + px(60.), px(300.));
        hold(nowhere, cx);
        settle(cx);
        assert!(cx.debug_bounds("composer-drop").is_some());
        let side = cx.debug_bounds("side-drop").expect("the right side");
        assert_eq!(side.right(), px(width - 8.));
        assert_eq!(cx.debug_bounds("composer"), Some(composer));
        let label = cx.debug_bounds("held-thread-label").expect("the label");
        assert_eq!(label.origin, nowhere + point(px(16.), px(16.)));
        assert!(cx.debug_bounds("held-thread-does-Mention").is_none());

        hold(composer.center(), cx);
        assert!(cx.debug_bounds("composer-drop-highlight").is_some());
        assert!(cx.debug_bounds("held-thread-does-Mention").is_some());
        assert!(cx.debug_bounds("side-drop").is_some());
        hold(nowhere, cx);
        let_go(nowhere, cx);
        settle(cx);
        assert_eq!(moves(cx), []);
        assert!(cx.debug_bounds("held-thread").is_none());
        assert!(cx.debug_bounds("composer-drop").is_none());
    }
}

/// Held at the window's right edge, a column opens after the thread as wide as the panel that
/// will be there, the label staying in the window. Once open, the pointer leaves it only past
/// its own edge, so nothing flickers at the outline's.
#[gpui::test]
fn room_opens_where_the_thread_will_be(cx: &mut TestAppContext) {
    let (shell, cx) = open_five(cx);
    for width in WINDOWS {
        resize(width, cx);
        let composer = cx.debug_bounds("composer").expect("the composer");
        let edge = point(px(width - 4.), px(400.));
        hold_card("thread-card-6", edge, cx);
        // It grows from nothing rather than jumping open.
        let opening = cx.debug_bounds("side-room").expect("the room");
        assert!(opening.size.width < px(100.), "{opening:?}");
        settle(cx);
        let room = cx.debug_bounds("side-room").expect("the room");
        assert!(room.size.width >= px(360.));
        assert_eq!(room.right(), px(width));
        assert!(cx.debug_bounds("side-drop").is_none());
        assert!(cx.debug_bounds("held-thread-does-Open in Panel").is_some());
        let label = cx.debug_bounds("held-thread-label").expect("the label");
        assert!(label.right() <= px(width - 8.));
        let narrowed = cx.debug_bounds("composer").expect("the composer");
        assert!(narrowed.right() <= room.left());

        // Back and forth over where the outline was, it stays as it is.
        for x in [width - 80., width - 100., width - 90., width - 350.] {
            hold(point(px(x), px(400.)), cx);
            settle(cx);
            assert_eq!(cx.debug_bounds("side-room"), Some(room), "at {x}");
        }
        // Past the room's edge it closes, and the outline there doesn't open it again.
        for by in [1., 2.] {
            hold(point(room.left() - px(by), px(400.)), cx);
            settle(cx);
            assert!(cx.debug_bounds("side-room").is_none());
            assert!(cx.debug_bounds("side-drop").is_some());
        }
        assert_eq!(cx.debug_bounds("composer"), Some(composer));

        // Let go there, the panel takes the room's place, to the pixel.
        hold(edge, cx);
        settle(cx);
        assert_eq!(cx.debug_bounds("side-room"), Some(room));
        let_go(edge, cx);
        assert!(cx.debug_bounds("side-room").is_none());
        assert_eq!(cx.debug_bounds("tabbed-panel"), Some(room));
        assert!(cx.debug_bounds("panel-tab-local-6").is_some());
        assert_eq!(moves(cx), []);
        shell.update(cx, |shell, cx| {
            shell.update_panel(|tabs| tabs.remove(&PanelTab::thread(key(6))), cx);
        });
        cx.run_until_parked();
    }
}

/// Held over the message box's end at the window's right, the room that opens moves the box
/// away; back out of the room, the box is under the pointer again, and has the thread once
/// it's drawn there, with no move of the mouse.
#[gpui::test]
fn the_message_box_takes_the_thread_as_the_room_closes_under_it(cx: &mut TestAppContext) {
    let (shell, cx) = open_five(cx);
    resize(1440., cx);
    // Without the agent panel, the message box is wide enough to reach where the room opens.
    let composer = cx.debug_bounds("composer").expect("the composer");
    let edge = point(px(1436.), composer.center().y);
    hold_card("thread-card-6", edge, cx);
    settle(cx);
    let room = cx.debug_bounds("side-room").expect("the room");
    let beside = point(room.left() - px(4.), composer.center().y);
    hold(beside, cx);
    settle(cx);
    assert!(cx.debug_bounds("side-room").is_none());
    let mentions = composer.contains(&beside);
    assert_eq!(
        cx.debug_bounds("held-thread-does-Mention").is_some(),
        mentions
    );
    let_go(beside, cx);
    assert_eq!(
        prompt(&shell, 5, cx).contains(&PromptPart::Thread(ThreadId(6))),
        mentions
    );
    assert!(cx.debug_bounds("tabbed-panel").is_none());
}

/// With the panel open, it's the right side: outlined, and over it, it says what lands there.
/// The message box still takes a mention.
#[gpui::test]
fn an_open_panel_is_the_right_side(cx: &mut TestAppContext) {
    let (shell, cx) = open_five(cx);
    for width in WINDOWS {
        resize(width, cx);
        shell.update_in(cx, |shell, window, cx| {
            shell.open_in_panel(PanelTab::Changes, window, cx)
        });
        cx.run_until_parked();
        let panel = cx.debug_bounds("tabbed-panel").expect("the panel");
        let composer = center("composer", cx);
        hold_card("thread-card-6", composer, cx);
        assert!(cx.debug_bounds("panel-thread-drop").is_some());
        assert!(cx.debug_bounds("side-landing").is_none());
        assert!(cx.debug_bounds("composer-drop-highlight").is_some());
        hold(panel.center(), cx);
        settle(cx);
        assert!(cx.debug_bounds("side-landing").is_some());
        assert_eq!(
            cx.debug_bounds("tabbed-panel"),
            Some(panel),
            "nothing moves"
        );
        let_go(panel.center(), cx);
        assert!(cx.debug_bounds("panel-tab-local-6").is_some());
        shell.update(cx, |shell, cx| {
            shell.update_panel(|tabs| tabs.remove(&PanelTab::thread(key(6))), cx);
        });
        cx.run_until_parked();
    }
}

/// Full screen, the panel takes a thread as it does beside the thread, and the thread's own
/// message box, while its tab shows, still takes a mention. Another tab over it covers the box.
#[gpui::test]
fn a_full_screen_panel_takes_a_thread_around_the_message_box(cx: &mut TestAppContext) {
    let (shell, cx) = open_five(cx);
    resize(1440., cx);
    shell.update_in(cx, |shell, window, cx| {
        shell.open_in_panel(PanelTab::Changes, window, cx)
    });
    set_panel(&shell, PanelState::FullScreen, cx);
    let panel = center("tabbed-panel", cx);
    hold_card("thread-card-6", panel, cx);
    assert!(cx.debug_bounds("side-landing").is_some());
    assert!(cx.debug_bounds("composer-drop").is_none());
    let_go(panel, cx);
    assert!(cx.debug_bounds("panel-tab-local-6").is_some());

    shell.update(cx, |shell, cx| shell.show_own_thread(cx));
    cx.run_until_parked();
    let composer = center("composer", cx);
    hold_card("thread-card-6", composer, cx);
    assert!(cx.debug_bounds("panel-thread-drop").is_some());
    assert!(cx.debug_bounds("side-landing").is_none());
    assert!(cx.debug_bounds("composer-drop-highlight").is_some());
    let_go(composer, cx);
    assert!(prompt(&shell, 5, cx).contains(&PromptPart::Thread(ThreadId(6))));
}

/// Closed, the panel opens for nothing that's dropped: only the message box takes a thread, and
/// none does while something has the thread's place.
#[gpui::test]
fn a_closed_panel_takes_no_thread(cx: &mut TestAppContext) {
    let (shell, cx) = open_five(cx);
    resize(1440., cx);
    set_panel(&shell, PanelState::Closed, cx);
    let composer = center("composer", cx);
    let edge = point(px(1436.), px(400.));
    hold_card("thread-card-6", edge, cx);
    settle(cx);
    assert!(cx.debug_bounds("composer-drop").is_some());
    assert!(cx.debug_bounds("side-drop").is_none());
    assert!(cx.debug_bounds("side-room").is_none());
    let_go(edge, cx);
    assert!(cx.debug_bounds("tabbed-panel").is_none());

    shell.update_in(cx, |shell, window, cx| {
        shell.open_in_panel(PanelTab::Changes, window, cx)
    });
    settle(cx);
    hold_card("thread-card-6", composer, cx);
    assert!(cx.debug_bounds("composer-drop").is_none());
    let_go(composer, cx);
    assert_eq!(prompt(&shell, 5, cx), []);
}
