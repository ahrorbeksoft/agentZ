//! Tests that the window draws again only what changed (`view_part.rs`), and that nothing it
//! keeps shows something old: after each kind of change, the frame drawn is the one that
//! drawing everything gives.

use std::collections::BTreeMap;

use agentz_protocol::Request;
use agentz_protocol::terminal::TerminalInput;
use agentz_protocol::thread::Entry;
use gpui::{EntityId, Modifiers, MouseButton, TestAppContext, VisualTestContext, point};

use super::frame_cost_tests::{open_full, views};
use super::full_place::tests::{bounds, click, key, open_file, open_five, view};
use super::panel_tests::set_panel;
use super::terminal_tests::list;
use super::*;
use crate::app_settings::ThemeMode;
use crate::server_client::MachineStatus;
use crate::tabbed_panel::PanelState;

/// All of the window's parts, with Changes beside the thread.
struct Drawn {
    shell: Entity<Shell>,
    views: BTreeMap<&'static str, EntityId>,
}

impl Drawn {
    fn open(cx: &mut TestAppContext) -> (Self, &mut VisualTestContext) {
        let (shell, cx) = open_full(cx);
        // A scrollbar fades by the computer's clock, so it would look different in each frame.
        cx.update(|_, cx| {
            let store = AppSettingsStore::global(cx);
            store.update(cx, |store, cx| {
                store.update(|settings| settings.reduce_motion = true, cx)
            });
        });
        cx.simulate_resize(gpui::size(px(2200.), px(1000.)));
        click("toggle-side-panel", cx);
        assert!(cx.debug_bounds("thread-inspector").is_some());
        let views = views(&shell, cx);
        for part in [
            "sidebar",
            "title bar",
            "toolbar",
            "conversation",
            "thread panel",
            "changes",
        ] {
            assert!(views.contains_key(part), "{part}");
        }
        (Self { shell, views }, cx)
    }

    fn counts(&self, cx: &mut VisualTestContext) -> Vec<(&'static str, usize)> {
        cx.update(|window, _| {
            self.views
                .iter()
                .map(|(name, id)| (*name, window.view_render_count(*id)))
                .collect()
        })
    }

    /// The parts that `change` has drawn again. What shows after it has to be what drawing
    /// everything shows.
    fn after(
        &self,
        what: &str,
        cx: &mut VisualTestContext,
        change: impl FnOnce(&mut VisualTestContext),
    ) -> Vec<&'static str> {
        // From a frame of its own, with every part's drawing kept.
        for _ in 0..2 {
            self.shell.update(cx, |_, cx| cx.notify());
            cx.run_until_parked();
        }
        let before = self.counts(cx);
        change(cx);
        cx.run_until_parked();
        let drawn = self
            .counts(cx)
            .into_iter()
            .zip(before)
            .filter(|((_, now), (_, before))| now > before)
            .map(|((name, _), _)| name)
            .filter(|name| !["shell", "thread", "composer"].contains(name))
            .collect();
        assert_nothing_old_shows(what, cx);
        drawn
    }
}

/// What shows is what drawing everything shows.
fn assert_nothing_old_shows(what: &str, cx: &mut VisualTestContext) {
    let shown = cx.update(|window, _| window.painted_frame());
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();
    let fresh = cx.update(|window, _| window.painted_frame());
    let old: Vec<_> = shown.iter().filter(|item| !fresh.contains(item)).collect();
    let missing: Vec<_> = fresh.iter().filter(|item| !shown.contains(item)).collect();
    assert!(
        old.is_empty() && missing.is_empty(),
        "after {what}, shown: {old:#?}\nin place of: {missing:#?}"
    );
}

const ALL: [&str; 6] = [
    "changes",
    "conversation",
    "sidebar",
    "thread panel",
    "title bar",
    "toolbar",
];

/// The cursor's blink and a letter typed draw the message box and nothing beside it; a scroll,
/// a streamed chunk and a hover only what they're in.
#[gpui::test]
fn only_what_changed_is_drawn_again(cx: &mut TestAppContext) {
    let (drawn, cx) = Drawn::open(cx);
    let agent_view = view(&drawn.shell, cx);
    let (thread, composer) = agent_view.read_with(cx, |view, _| {
        (view.thread_for_test(), view.composer_for_test())
    });

    let blink = drawn.after("a blink", cx, |cx| composer.update(cx, |_, cx| cx.notify()));
    assert_eq!(blink, [""; 0]);
    let typed = drawn.after("a letter", cx, |cx| {
        agent_view.update(cx, |view, cx| view.type_for_test("a", cx))
    });
    assert_eq!(typed, [""; 0]);
    let over = bounds("agent-conversation", cx).center();
    cx.simulate_mouse_move(over, None, Modifiers::none());
    let scroll = |cx: &mut VisualTestContext| {
        cx.simulate_event(gpui::ScrollEvent {
            position: over,
            delta: gpui::ScrollDelta::Pixels(point(px(0.), px(300.))),
            ..Default::default()
        })
    };
    // Leaving the end shows Scroll to End.
    drawn.after("a scroll from the end", cx, scroll);
    assert_eq!(drawn.after("a scroll", cx, scroll), ["conversation"]);

    let last = thread.read_with(cx, |thread, _| thread.entries().len() - 1);
    let chunk = drawn.after("a chunk", cx, |cx| {
        thread.update(cx, |thread, cx| {
            thread.replace_entry_for_test(last, Entry::AgentMessage("One more thing".into()), cx)
        })
    });
    assert!(chunk.contains(&"conversation"));
    for part in ["sidebar", "title bar", "changes"] {
        assert!(!chunk.contains(&part), "{part} drew a chunk");
    }

    let card = bounds("sidebar", cx).center();
    cx.simulate_mouse_move(card, None, Modifiers::none());
    let hovered = drawn.after("a hover", cx, |cx| {
        let other = card + point(px(0.), px(80.));
        cx.simulate_mouse_move(other, None, Modifiers::none())
    });
    assert_eq!(hovered, ["sidebar"]);
}

/// The theme, a setting, the text size, the window's size and whether it's active, and the
/// time, reach every part; what a machine says of a thread reaches the parts that show it.
#[gpui::test]
fn every_change_is_drawn(cx: &mut TestAppContext) {
    let (drawn, cx) = Drawn::open(cx);
    let set = |cx: &mut VisualTestContext, update: fn(&mut crate::app_settings::AppSettings)| {
        cx.update(|_, cx| {
            AppSettingsStore::global(cx).update(cx, |store, cx| store.update(update, cx))
        })
    };
    let for_all: [(&str, &dyn Fn(&mut VisualTestContext)); 6] = [
        ("another theme", &|cx| {
            set(cx, |settings| {
                settings.theme_mode = match settings.theme_mode {
                    ThemeMode::Light => ThemeMode::Dark,
                    _ => ThemeMode::Light,
                }
            })
        }),
        ("larger text", &|cx| {
            cx.dispatch_action(text_size::IncreaseFontSize)
        }),
        ("another window size", &|cx| {
            cx.simulate_resize(gpui::size(px(2100.), px(900.)))
        }),
        ("another window in front", &|cx| {
            cx.update(|window, _| window.activate_window());
            cx.run_until_parked();
            cx.deactivate_window()
        }),
        ("its focus", &|cx| {
            drawn
                .shell
                .update_in(cx, |shell, window, cx| shell.focus_main(window, cx))
        }),
        ("the time passing", &|cx| {
            cx.executor().advance_clock(CLOCK_INTERVAL)
        }),
    ];
    for (what, change) in for_all {
        assert_eq!(drawn.after(what, cx, change), ALL, "{what}");
    }

    let client = cx.update(|_, cx| Machines::local(cx));
    let store = client.read_with(cx, |client, _| client.projects().clone());
    let renamed = drawn.after("a rename", cx, |cx| {
        store.update(cx, |store, cx| {
            let mut snapshot = store.snapshot();
            for thread in &mut snapshot.threads {
                if [5, 6].contains(&thread.id.0) {
                    thread.title = "Renamed elsewhere".into();
                }
            }
            store.set_snapshot(snapshot, cx);
        })
    });
    for part in ["sidebar", "toolbar"] {
        assert!(renamed.contains(&part), "{part} shows the old title");
    }
    let offline = drawn.after("the machine going", cx, |cx| {
        client.update(cx, |client, cx| {
            client.set_status_for_test(MachineStatus::Connecting, cx)
        })
    });
    assert!(offline.contains(&"sidebar"));
    let agent_view = view(&drawn.shell, cx);
    let thread = agent_view.read_with(cx, |view, _| view.thread_for_test());
    let working = drawn.after("a turn starting", cx, |cx| {
        thread.update(cx, |thread, cx| thread.set_working_for_test(true, cx))
    });
    assert!(working.contains(&"conversation"));
}

/// A menu over a part stays while the part is drawn from what it was, its rows still answer
/// the pointer, and it goes as it's used; a card held from the list is drawn as it moves.
#[gpui::test]
fn menus_and_drags_over_a_still_part_work(cx: &mut TestAppContext) {
    let (drawn, cx) = Drawn::open(cx);
    let agent_view = view(&drawn.shell, cx);
    let composer = agent_view.read_with(cx, |view, _| view.composer_for_test());
    let blink = |cx: &mut VisualTestContext| {
        for _ in 0..3 {
            composer.update(cx, |_, cx| cx.notify());
            cx.run_until_parked();
        }
    };
    let cards = |cx: &mut VisualTestContext| {
        (100..180)
            .map(|id| -> &'static str { format!("thread-card-{id}").leak() })
            .filter(|card| cx.debug_bounds(card).is_some())
            .collect::<Vec<_>>()
    };
    let archived = cards(cx)[1];
    let card = bounds(archived, cx).center();
    drawn.after("a menu opening", cx, |cx| {
        cx.simulate_mouse_down(card, MouseButton::Right, Modifiers::none());
        cx.simulate_mouse_up(card, MouseButton::Right, Modifiers::none());
        blink(cx);
    });
    let archive = bounds("MENU_ITEM-Archive", cx).center();
    drawn.after("a menu's row under the pointer", cx, |cx| {
        cx.simulate_mouse_move(archive, None, Modifiers::none());
        blink(cx);
    });
    drawn.after("a menu's row clicked", cx, |cx| {
        cx.simulate_click(archive, Modifiers::none());
        blink(cx);
    });
    assert!(cx.debug_bounds("MENU_ITEM-Archive").is_none());
    let sent = cx.update(|_, cx| Machines::local(cx).read(cx).sent_for_test());
    let asked = |request: &Request| matches!(request, Request::ArchiveThread(_));
    assert!(sent.iter().any(asked), "the row did what it says");

    let held = cards(cx)[1];
    let card = bounds(held, cx).center();
    let conversation = bounds("agent-conversation", cx).center();
    cx.simulate_mouse_down(card, MouseButton::Left, Modifiers::none());
    for to in [card + point(px(0.), px(6.)), card + point(px(0.), px(120.))] {
        drawn.after("a card held", cx, |cx| {
            cx.simulate_mouse_move(to, MouseButton::Left, Modifiers::none());
            blink(cx);
        });
    }
    drawn.after("a card held over the thread", cx, |cx| {
        cx.simulate_mouse_move(conversation, MouseButton::Left, Modifiers::none());
        blink(cx);
    });
    drawn.after("a card let go", cx, |cx| {
        cx.simulate_mouse_up(conversation, MouseButton::Left, Modifiers::none());
        blink(cx);
    });
}

/// What the shell tells a part as it draws shows in that frame, though nothing may draw
/// another: the explorer beside a file opens to the one that takes its place.
#[gpui::test]
fn what_a_part_is_told_as_it_draws_shows(cx: &mut TestAppContext) {
    let (shell, cx) = open_five(cx);
    cx.simulate_resize(gpui::size(px(2000.), px(900.)));
    open_file(&shell, "/tmp/demo/README.md", cx);
    let pay = "file-row-src/pay.ts";
    assert!(cx.debug_bounds(pay).is_none(), "its folder is folded");
    cx.update(|window, cx| {
        shell.update(cx, |shell, cx| {
            let pay = std::path::Path::new("/tmp/demo/src/pay.ts");
            shell.open_file_in_panel(MachineId::Local, pay, None, window, cx)
        });
        // Before the file is there, which draws another.
        window.draw(cx).clear(cx);
    });
    assert!(cx.debug_bounds(pay).is_some());
}

/// So does the focus the shell moves as it draws: a terminal beside the thread that's given the
/// keys while the message box has them takes what's typed next.
#[gpui::test]
fn focus_moved_as_the_window_is_drawn_shows(cx: &mut TestAppContext) {
    let (shell, cx) = open_five(cx);
    cx.simulate_resize(gpui::size(px(2000.), px(900.)));
    list(5, &[(1, None)], cx);
    set_panel(&shell, PanelState::Open, cx);
    click("panel-terminal-1", cx);
    click("composer", cx);
    // The first key after the mouse draws everything again.
    cx.simulate_input("a");
    shell.update(cx, |shell, cx| shell.open_terminal(key(5), Some(1), cx));
    cx.run_until_parked();
    cx.simulate_input("l");
    let sent = cx.update(|_, cx| Machines::local(cx).read(cx).sent_for_test());
    let typed: Vec<_> = sent
        .into_iter()
        .filter_map(|request| match request {
            Request::TerminalInput {
                input: TerminalInput::Bytes(bytes),
                ..
            } => Some(bytes),
            _ => None,
        })
        .collect();
    assert_eq!(typed, [b"l".to_vec()]);
}
