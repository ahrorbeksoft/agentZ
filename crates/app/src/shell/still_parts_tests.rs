//! Tests that the window draws again only what changed (`view_part.rs`), and that nothing it
//! keeps shows something old: after each kind of change, the frame drawn is the one that
//! drawing everything gives.

use std::collections::BTreeMap;

use agentz_protocol::Request;
use agentz_protocol::terminal::TerminalInput;
use agentz_protocol::thread::{Entry, SetupCard, SetupKind};
use agentz_protocol::workspace::{SetupStepState, WorkspaceSetup};
use gpui::{
    EntityId, Modifiers, MouseButton, TestAppContext, TouchEvent, TouchId, TouchPhase,
    VisualTestContext, point,
};
use projects::{ThreadId, Unreadable, UnreadableFile, WorkspaceKind};

use super::frame_cost_tests::{open_full, views};
use super::full_place::tests::{bounds, click, key, open_file, open_five, view};
use super::panel_tests::set_panel;
use super::terminal_tests::list;
use super::*;
use crate::app_settings::{ReduceMotion, ThemeMode};
use crate::server_client::MachineStatus;
use crate::settings_page::Section;
use crate::tabbed_panel::PanelState;
use crate::user_account::apps_server::{self, AppsServer, app};

/// All of the window's parts, with Changes beside the thread.
struct Drawn {
    shell: Entity<Shell>,
    views: BTreeMap<&'static str, EntityId>,
}

impl Drawn {
    fn open(cx: &mut TestAppContext) -> (Self, &mut VisualTestContext) {
        let (shell, cx) = open_full(cx);
        reduce_motion(cx);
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

/// A scrollbar fades by the computer's clock, so it would look different in each frame.
fn reduce_motion(cx: &mut VisualTestContext) {
    cx.update(|_, cx| {
        let store = AppSettingsStore::global(cx);
        store.update(cx, |store, cx| {
            store.update(|settings| settings.reduce_motion = ReduceMotion::On, cx)
        });
    });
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

type Change<'a> = &'a dyn Fn(&mut VisualTestContext);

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
    let for_all: [(&str, Change); 7] = [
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
        ("the system's reduced motion", &|cx| {
            set(cx, |settings| settings.reduce_motion = ReduceMotion::System);
            cx.run_until_parked();
            cx.simulate_system_reduce_motion(true);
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

fn card_of(thread: u64) -> &'static str {
    format!("thread-card-{thread}").leak()
}

/// The threads whose cards are in view, from the top.
fn cards(cx: &mut VisualTestContext) -> Vec<u64> {
    let mut shown: Vec<_> = (100..180)
        .filter_map(|thread| Some((f32::from(cx.debug_bounds(card_of(thread))?.top()), thread)))
        .collect();
    shown.sort_by(|(one, _), (other, _)| one.total_cmp(other));
    shown.into_iter().map(|(_, thread)| thread).collect()
}

/// What the sidebar says of threads beside the open one is drawn as it changes: a snooze and the
/// shelf it waits on, a pin, the notices over its foot, and a change its machine is away for.
#[gpui::test]
fn the_sidebars_sections_and_notices_are_drawn(cx: &mut TestAppContext) {
    let (drawn, cx) = Drawn::open(cx);
    let client = cx.update(|_, cx| Machines::local(cx));
    let store = client.read_with(cx, |client, _| client.projects().clone());
    // Few enough for the shelves to be in view.
    store.update(cx, |store, cx| {
        let mut snapshot = store.snapshot();
        snapshot.threads.retain(|thread| thread.id.0 < 104);
        store.set_snapshot(snapshot, cx);
    });
    cx.run_until_parked();
    let listed = cards(cx);
    let (snoozed, pinned) = (ThreadId(listed[1]), ThreadId(listed[2]));
    let later = crate::clock::now() + Duration::from_secs(60 * 60);
    let after_a_notice = |cx: &mut VisualTestContext| {
        cx.executor().advance_clock(Duration::from_secs(6));
    };
    let changes: [(&str, &'static str, bool, Change); 7] = [
        ("a snooze", "undo-notice", true, &|cx| {
            store.update(cx, |store, cx| {
                store.snooze_thread(snoozed, later, cx).expect("a snooze")
            })
        }),
        ("the notice going", "undo-notice", false, &after_a_notice),
        (
            "a shelf opening",
            format!("snoozed-row-{}", snoozed.0).leak(),
            true,
            &|cx| click("snoozed-shelf-toggle", cx),
        ),
        (
            "a pin",
            format!("pin-mark-{}", pinned.0).leak(),
            true,
            &|cx| store.update(cx, |store, cx| store.pin_thread(pinned, None, cx)),
        ),
        ("a wake", card_of(snoozed.0), true, &|cx| {
            store.update(cx, |store, cx| store.wake_thread(snoozed, cx))
        }),
        ("a refused change", "refusal-notice", true, &|cx| {
            client.update(cx, |client, cx| {
                client.set_status_for_test(MachineStatus::Connecting, cx)
            });
            store.update(cx, |store, cx| store.archive_thread(pinned, cx))
        }),
        ("its notice going", "refusal-notice", false, &after_a_notice),
    ];
    for (what, shown, shows, change) in changes {
        let drew = drawn.after(what, cx, change);
        assert!(drew.contains(&"sidebar"), "{what}");
        assert_eq!(cx.debug_bounds(shown).is_some(), shows, "{what}");
    }
}

/// So are the cards of the thread itself: one an agent's setup call raised and what it was
/// answered, and the steps that make its worktree.
#[gpui::test]
fn a_threads_cards_are_drawn(cx: &mut TestAppContext) {
    let (drawn, cx) = Drawn::open(cx);
    let agent_view = view(&drawn.shell, cx);
    let thread = agent_view.read_with(cx, |view, _| view.thread_for_test());
    let last = thread.read_with(cx, |thread, _| thread.entries().len() - 1);
    let raised = SetupCard {
        id: 1,
        after_entry: last,
        machine: "This Mac".into(),
        because: "Install Codex".into(),
        kind: SetupKind::Confirm {
            title: "Install Codex?".into(),
            lines: vec!["Installs Codex 0.40 from the ACP Registry".into()],
            can_always_allow: true,
        },
        outcome: None,
    };
    let answered = SetupCard {
        outcome: Some("You allowed it".into()),
        ..raised.clone()
    };
    let making = WorkspaceSetup::new(
        WorkspaceKind::Worktree,
        "main".into(),
        "And the docs".into(),
        false,
    );
    let mut made = making.clone();
    made.steps[0].state = SetupStepState::Done;
    made.steps[0].took = Some(Duration::from_secs(2));
    let set = |cx: &mut VisualTestContext, cards: &SetupCard, setup: Option<&WorkspaceSetup>| {
        thread.update(cx, |thread, cx| {
            thread.update_state_for_test(
                |state| {
                    state.setup_cards = vec![cards.clone()];
                    state.workspace_setup = setup.cloned();
                },
                cx,
            )
        })
    };
    let changes: [(&str, Option<&'static str>, Change); 4] = [
        ("a card", Some("setup-card-1"), &|cx| set(cx, &raised, None)),
        ("its answer", None, &|cx| set(cx, &answered, None)),
        ("a worktree being made", Some("workspace-setup"), &|cx| {
            set(cx, &answered, Some(&making))
        }),
        ("its first step done", Some("workspace-setup"), &|cx| {
            set(cx, &answered, Some(&made))
        }),
    ];
    for (what, shown, change) in changes {
        let drew = drawn.after(what, cx, change);
        assert!(drew.contains(&"conversation"), "{what}");
        if let Some(shown) = shown {
            assert!(cx.debug_bounds(shown).is_some(), "{what}");
        }
    }
}

/// The side panel shows the tab picked, by a click, its key or a menu, and what the menu closes
/// goes.
#[gpui::test]
fn the_tab_picked_is_drawn(cx: &mut TestAppContext) {
    const PAY_TAB: &str = "panel-tab-file-/tmp/demo/src/pay.ts";
    let (drawn, cx) = Drawn::open(cx);
    let changes: [(&str, &'static str, bool, Change); 7] = [
        ("a file opening", "panel-tab-changes", true, &|cx| {
            open_file(&drawn.shell, "/tmp/demo/src/pay.ts", cx)
        }),
        // Its button names its key, which is looked up in the frame before.
        ("a line picked", "file-viewer-add-to-prompt", true, &|cx| {
            click("file-line-2", cx)
        }),
        ("another", PAY_TAB, true, &|cx| {
            open_file(&drawn.shell, "/tmp/demo/README.md", cx)
        }),
        ("a click on a tab", PAY_TAB, true, &|cx| {
            click("panel-tab-changes", cx)
        }),
        ("a tab's key", PAY_TAB, true, &|cx| {
            cx.simulate_keystrokes(crate::platform_keys("cmd-}", "ctrl-pagedown"))
        }),
        ("a tab's menu", "MENU_ITEM-Close Others", true, &|cx| {
            let tab = bounds(PAY_TAB, cx).center();
            cx.simulate_mouse_down(tab, MouseButton::Right, Modifiers::none());
            cx.simulate_mouse_up(tab, MouseButton::Right, Modifiers::none());
        }),
        ("Close Others", "panel-tab-changes", false, &|cx| {
            click("MENU_ITEM-Close Others", cx)
        }),
    ];
    for (what, shown, shows, change) in changes {
        drawn.after(what, cx, change);
        assert_eq!(cx.debug_bounds(shown).is_some(), shows, "{what}");
    }
}

/// A sheet over the window is a part too: the apps connected to the account are listed as its
/// server names them, and the sidebar's foot has who signed in.
#[gpui::test]
fn a_sheet_and_the_foot_show_the_account(cx: &mut TestAppContext) {
    let (drawn, cx) = Drawn::open(cx);
    let (server, account) = cx.update(|_, cx| {
        apps_server::start(
            AppsServer {
                offers: true,
                machines: 1,
                ..Default::default()
            },
            cx,
        )
    });
    // The app has it before its window.
    cx.update(|window, _| window.refresh());
    drawn.shell.update_in(cx, |shell, window, cx| {
        shell.open_settings(&OpenSettings, window, cx);
        let (page, _) = shell.settings_page.as_ref().expect("Settings");
        page.update(cx, |page, cx| {
            page.show_section(Section::Account, window, cx)
        });
    });
    drawn.after("signing in", cx, |cx| {
        account.update(cx, |account, cx| {
            account.sign_in_for_test("alex", cx);
            account.refresh_sessions(cx);
        })
    });
    let picture = bounds("title-bar-account-menu", cx);
    let foot = bounds("sidebar-foot", cx);
    assert!(foot.contains(&picture.center()));
    assert!(foot.right() - picture.right() <= px(12.), "at its end");
    assert!(cx.debug_bounds("connected-apps-empty").is_some());
    server.lock().expect("the server").apps = vec![app("a", "Claude Code", "localhost")];
    drawn.after("an app connecting", cx, |cx| {
        account.update(cx, |account, cx| account.refresh_connected_apps(cx))
    });
    assert!(cx.debug_bounds("connected-app-0").is_some());

    // The notice of a file that couldn't be read comes and goes over it.
    cx.update(|_, cx| crate::ui_prompt::init(cx));
    drawn.after("a notice", cx, |cx| {
        drawn.shell.update_in(cx, |shell, window, cx| {
            let unread = UnreadableFile {
                file: "/data/settings.json".into(),
                kept_as: None,
                what: Unreadable::Parts(vec!["accent_color".into()]),
            };
            shell.tell_of_unreadable_files(None, vec![unread], window, cx)
        })
    });
    assert!(cx.debug_bounds("prompt").is_some());
    drawn.after("its answer", cx, |cx| cx.simulate_keystrokes("enter"));
    assert!(cx.debug_bounds("prompt").is_none());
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
    let archived = cards(cx)[1];
    let card = bounds(card_of(archived), cx).center();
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
    let card = bounds(card_of(held), cx).center();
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
    crate::agent_view::show_every_block(cx);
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

/// A long message cut to its first lines opens and closes, and the open thread is snoozed,
/// wakes, and is archived, which leaves it its message box.
#[gpui::test]
fn a_long_message_and_what_becomes_of_the_open_thread_are_drawn(cx: &mut TestAppContext) {
    let (drawn, cx) = Drawn::open(cx);
    let agent_view = view(&drawn.shell, cx);
    let thread = agent_view.read_with(cx, |view, _| view.thread_for_test());
    let store = cx.update(|_, cx| Machines::local(cx).read(cx).projects().clone());
    let open = ThreadId(5);
    let later = crate::clock::now() + Duration::from_secs(60 * 60);
    let of_the_message: [(&str, Change); 3] = [
        ("a long message", &|cx| {
            thread.update(cx, |thread, cx| {
                thread.update_state_for_test(|state| state.finished_turns.clear(), cx);
                thread.set_entries_for_test(
                    vec![
                        Entry::UserMessage("One more line of it.\n\n".repeat(30)),
                        Entry::AgentMessage("Done.".into()),
                    ],
                    cx,
                )
            })
        }),
        ("all of it", &|cx| click("show-full-message-0", cx)),
        ("less of it", &|cx| click("show-full-message-0", cx)),
    ];
    for (what, change) in of_the_message {
        assert!(
            drawn.after(what, cx, change).contains(&"conversation"),
            "{what}"
        );
    }
    let of_the_thread: [(&str, Change); 4] = [
        ("a snooze", &|cx| {
            store.update(cx, |store, cx| {
                store.snooze_thread(open, later, cx).expect("a snooze")
            })
        }),
        ("a wake", &|cx| {
            store.update(cx, |store, cx| store.wake_thread(open, cx))
        }),
        ("archiving", &|cx| {
            store.update(cx, |store, cx| store.archive_thread(open, cx))
        }),
        ("taking it back", &|cx| {
            store.update(cx, |store, cx| store.unarchive_thread(open, cx))
        }),
    ];
    for (what, change) in of_the_thread {
        assert!(drawn.after(what, cx, change).contains(&"sidebar"), "{what}");
    }
}

/// On a phone the list of threads is the kept part: a row a finger rests on lights up until it
/// moves, the list pulled down shows its spinner, and a row says how its thread is called.
#[gpui::test]
fn a_phones_list_is_drawn(cx: &mut TestAppContext) {
    let (shell, cx) = open_full(cx);
    reduce_motion(cx);
    cx.simulate_resize(gpui::size(px(390.), px(844.)));
    shell.update_in(cx, |shell, window, cx| shell.mobile_back(window, cx));
    cx.run_until_parked();
    let store = cx.update(|_, cx| Machines::local(cx).read(cx).projects().clone());
    let row = (100..180)
        .filter_map(|thread| cx.debug_bounds(format!("phone-row-local-{thread}").leak()))
        .find(|row| (px(200.)..px(600.)).contains(&row.center().y))
        .expect("a row in view");
    let touch = |phase, y: f32, cx: &mut VisualTestContext| {
        cx.simulate_event(TouchEvent {
            id: TouchId(1),
            phase,
            position: row.center() + point(px(0.), px(y)),
            predicted_position: None,
            force: None,
        });
        cx.executor().advance_clock(Duration::from_millis(60));
        cx.run_until_parked();
    };
    let painted = |cx: &mut VisualTestContext| cx.update(|window, _| window.painted_frame());
    assert_nothing_old_shows("the list", cx);
    let at_rest = painted(cx);
    touch(TouchPhase::Started, 0., cx);
    assert_ne!(painted(cx), at_rest, "the row is pressed");
    assert_nothing_old_shows("a finger resting", cx);
    for y in [30., 80., 160.] {
        touch(TouchPhase::Moved, y, cx);
        assert_nothing_old_shows("a pull", cx);
    }
    assert!(cx.debug_bounds("phone-pull-band").is_some());
    touch(TouchPhase::Ended, 160., cx);
    assert_nothing_old_shows("the pull let go", cx);
    store.update(cx, |store, cx| {
        let mut snapshot = store.snapshot();
        for thread in &mut snapshot.threads {
            thread.title = format!("Renamed {}", thread.id.0);
        }
        store.set_snapshot(snapshot, cx);
    });
    cx.run_until_parked();
    assert_nothing_old_shows("a rename", cx);
}
