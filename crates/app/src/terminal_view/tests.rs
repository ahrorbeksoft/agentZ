//! Tests of the terminal view: the app's keys in it, links, the find bar, the menu a right click
//! opens, and what the server hears of the theme and a restart.
use agentz_protocol::terminal::{
    TerminalFrame, TerminalInput, TerminalKey, TerminalLine, TerminalLink, TerminalMatches,
    TerminalModes, TerminalPoint, TerminalRun, TerminalSelection, TerminalStyle,
};
use agentz_protocol::{Request, Response};
use gpui::{
    ClipboardItem, Modifiers, MouseButton, MouseDownEvent, TestAppContext, VisualTestContext,
};
use projects::ThreadId;

use super::*;
use crate::machines::MachineId;
use crate::server_client::ServerClient;

/// A terminal inside the shell's key context, where the app's font size keys are bound.
struct InShell {
    terminal: Entity<TerminalView>,
}

impl Render for InShell {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .key_context(crate::shell::KEY_CONTEXT)
            .on_action(crate::text_size::increase)
            .on_action(crate::text_size::decrease)
            .on_action(crate::text_size::reset)
            .size_full()
            .child(self.terminal.clone())
    }
}

/// The app's font size keys reach the shell from a focused terminal, which doesn't send them to
/// its program, and every terminal follows the text size in step.
#[gpui::test]
fn the_text_size_keys_size_terminals_in_step(cx: &mut TestAppContext) {
    let terminal = cx.update(|cx| {
        crate::init_for_test(cx);
        let client = ServerClient::new_for_test(MachineId::Local, "This Mac".into(), cx);
        Terminal::shared(&client, TerminalKey::Drawer(ThreadId(1)), cx)
    });
    let (host, cx) = cx.add_window_view(|_, cx| InShell {
        terminal: cx.new(|cx| TerminalView::new(terminal, TerminalMode::Scrollable, cx)),
    });
    let view = host.read_with(cx, |host, _| host.terminal.clone());
    view.update_in(cx, |view, window, cx| {
        window.focus(&view.focus_handle(cx), cx)
    });
    let size = |cx: &mut VisualTestContext| {
        cx.update(|_, cx| f32::from(crate::text_size::terminal_font_size(cx)))
    };
    assert_eq!(size(cx), 12.);
    cx.simulate_keystrokes(crate::platform_keys("cmd-=", "ctrl-="));
    assert_eq!(size(cx), 13.);
    cx.simulate_keystrokes(crate::platform_keys(
        "cmd-- cmd-- cmd--",
        "ctrl-- ctrl-- ctrl--",
    ));
    assert_eq!(size(cx), 10.);
    assert_eq!(cx.update(|_, cx| crate::text_size::text_size(cx)), 12.);
    cx.simulate_keystrokes(crate::platform_keys("cmd-0", "ctrl-0"));
    assert_eq!(size(cx), 12.);
}

#[gpui::test]
fn cmd_click_opens_a_link_and_a_plain_click_one_the_program_set(cx: &mut TestAppContext) {
    let line = |text: &str, link: TerminalLink| TerminalLine {
        runs: vec![TerminalRun {
            column: 0,
            text: text.into(),
            style: TerminalStyle::default(),
        }],
        links: vec![link],
    };
    let frame = TerminalFrame {
        full: true,
        columns: 40,
        screen_lines: 4,
        lines: vec![
            (
                0,
                line(
                    "Local: http://localhost:5173/",
                    TerminalLink {
                        start: 7,
                        end: 29,
                        url: "http://localhost:5173/".into(),
                        explicit: false,
                    },
                ),
            ),
            (
                1,
                line(
                    "docs",
                    TerminalLink {
                        start: 0,
                        end: 4,
                        url: "https://zed.dev/docs".into(),
                        explicit: true,
                    },
                ),
            ),
        ],
        ..TerminalFrame::default()
    };
    let terminal = cx.update(|cx| {
        crate::init_for_test(cx);
        let client = ServerClient::new_for_test(MachineId::Local, "This Mac".into(), cx);
        client.update(cx, |client, _| {
            client.answer_for_test(move |request| match request {
                Request::SubscribeTerminal(_) => Some(Response::TerminalFrame(frame.clone())),
                _ => None,
            })
        });
        Terminal::shared(&client, TerminalKey::Drawer(ThreadId(1)), cx)
    });
    let (view, cx) =
        cx.add_window_view(|_, cx| TerminalView::new(terminal, TerminalMode::Scrollable, cx));
    view.update_in(cx, |view, window, cx| {
        window.focus(&view.focus_handle(cx), cx)
    });
    cx.run_until_parked();
    let cell = |cx: &mut VisualTestContext, row: f32, column: f32| {
        view.read_with(cx, |view, _| {
            let bounds = view.grid.expect("the grid is drawn").bounds;
            bounds.bounds.origin
                + gpui::point(
                    bounds.cell_width * (column + 0.5),
                    bounds.line_height * (row + 0.5),
                )
        })
    };
    let hovered = |cx: &mut VisualTestContext| {
        view.read_with(cx, |view, _| {
            view.hovered_link().map(|link| link.url.clone())
        })
    };
    let secondary = cx.update(|_, cx| Modifiers::secondary_key(cx));

    // Over a link, holding Cmd (Ctrl) shows it.
    let url = cell(cx, 0., 10.);
    cx.simulate_mouse_move(url, None, Modifiers::none());
    assert_eq!(hovered(cx), None);
    cx.simulate_modifiers_change(secondary);
    assert_eq!(hovered(cx).as_deref(), Some("http://localhost:5173/"));
    cx.simulate_modifiers_change(Modifiers::none());
    assert_eq!(hovered(cx), None);

    // A plain click on a URL in the text doesn't open it; Cmd-click (Ctrl-click) does.
    cx.simulate_click(url, Modifiers::none());
    assert_eq!(cx.opened_url(), None);
    cx.simulate_click(url, secondary);
    assert_eq!(cx.opened_url().as_deref(), Some("http://localhost:5173/"));

    // A link the program set opens with a plain click.
    let docs = cell(cx, 1., 1.);
    cx.simulate_click(docs, Modifiers::none());
    assert_eq!(cx.opened_url().as_deref(), Some("https://zed.dev/docs"));
}

/// Whether Alt is Meta follows the keyboard's system, not the build's: a Mac's browser types with
/// Option too.
#[gpui::test]
fn option_types_characters_in_a_macs_browser(cx: &mut TestAppContext) {
    let (client, terminal) = cx.update(|cx| {
        crate::init_for_test(cx);
        let client = ServerClient::new_for_test(MachineId::Local, "This Mac".into(), cx);
        let terminal = Terminal::shared(&client, TerminalKey::Drawer(ThreadId(1)), cx);
        (client, terminal)
    });
    let (view, cx) =
        cx.add_window_view(|_, cx| TerminalView::new(terminal, TerminalMode::Scrollable, cx));
    view.update_in(cx, |view, window, cx| {
        window.focus(&view.focus_handle(cx), cx)
    });
    let meta_l_was_sent = |cx: &mut VisualTestContext, os| {
        cx.set_platform_info(gpui::PlatformInfo {
            os,
            target: gpui::PlatformTarget::Web,
        });
        let sent = client.read_with(cx, |client, _| client.sent_for_test().len());
        cx.simulate_keystrokes("alt-l");
        client.read_with(cx, |client, _| {
            client.sent_for_test()[sent..].iter().any(|request| {
                matches!(
                    request,
                    Request::TerminalInput { input: TerminalInput::Bytes(bytes), .. }
                        if bytes == b"\x1bl"
                )
            })
        })
    };
    assert!(!meta_l_was_sent(cx, gpui::OperatingSystem::Mac));
    assert!(meta_l_was_sent(cx, gpui::OperatingSystem::Linux));
}

#[gpui::test]
fn cmd_f_finds_in_the_terminal_and_enter_steps_through_the_matches(cx: &mut TestAppContext) {
    let range = |line, column| TerminalRange {
        start: TerminalPoint { line, column },
        end: TerminalPoint {
            line,
            column: column + 2,
        },
    };
    // The server found five, and sent the three nearest the prompt.
    let matches = vec![range(-2, 0), range(0, 4), range(2, 1)];
    let frame = TerminalFrame {
        full: true,
        columns: 20,
        screen_lines: 4,
        ..TerminalFrame::default()
    };
    let (client, terminal) = cx.update(|cx| {
        crate::init_for_test(cx);
        let client = ServerClient::new_for_test(MachineId::Local, "This Mac".into(), cx);
        let answer_matches = matches.clone();
        client.update(cx, |client, _| {
            client.answer_for_test(move |request| match request {
                Request::SubscribeTerminal(_) => Some(Response::TerminalFrame(frame.clone())),
                Request::FindInTerminal { query, .. } => {
                    Some(Response::TerminalMatches(match query.as_str() {
                        "x" => TerminalMatches {
                            matches: answer_matches.clone(),
                            total: 5,
                        },
                        _ => TerminalMatches::default(),
                    }))
                }
                Request::TerminalSelectionText(_) => Some(Response::Message("x".into())),
                _ => None,
            })
        });
        let terminal = Terminal::shared(&client, TerminalKey::Drawer(ThreadId(1)), cx);
        (client, terminal)
    });
    let (view, cx) = cx
        .add_window_view(|_, cx| TerminalView::new(terminal.clone(), TerminalMode::Scrollable, cx));
    view.update_in(cx, |view, window, cx| {
        window.focus(&view.focus_handle(cx), cx)
    });
    cx.run_until_parked();
    let count = |cx: &mut VisualTestContext| {
        view.read_with(cx, |view, cx| {
            view.find_bar.as_ref().map(|bar| bar.count(cx))
        })
    };
    let shown = |cx: &mut VisualTestContext| {
        client.read_with(cx, |client, _| {
            client
                .sent_for_test()
                .into_iter()
                .filter_map(|request| match request {
                    Request::TerminalInput {
                        input: TerminalInput::ShowMatch(range),
                        ..
                    } => Some(range),
                    Request::TerminalInput {
                        input: TerminalInput::Bytes(bytes),
                        ..
                    } => panic!("the shell got {bytes:?}"),
                    _ => None,
                })
                .collect::<Vec<_>>()
        })
    };

    cx.simulate_keystrokes(crate::platform_keys("cmd-f", "ctrl-shift-f"));
    cx.run_until_parked();
    assert!(cx.debug_bounds("terminal-find").is_some());
    assert_eq!(count(cx), Some(String::new()));

    // Typing searches, and shows the match nearest the prompt, as the fifth of five.
    cx.simulate_input("x");
    cx.run_until_parked();
    assert_eq!(count(cx), Some("5/5".into()));
    assert_eq!(shown(cx), [matches[2]]);
    view.read_with(cx, |view, _| assert_eq!(view.find_matches(), matches));

    // Enter goes on to the next, wrapping to the top; Shift-Enter comes back.
    cx.simulate_keystrokes("enter");
    assert_eq!(count(cx), Some("3/5".into()));
    cx.simulate_keystrokes("shift-enter");
    assert_eq!(count(cx), Some("5/5".into()));
    assert_eq!(shown(cx), [matches[2], matches[0], matches[2]]);

    // Its arrows step too, and keep the cursor in the query.
    for (button, at) in [("next", "3/5"), ("previous", "5/5")] {
        let button = cx
            .debug_bounds(format!("terminal-find-{button}").leak())
            .expect("the arrow");
        cx.simulate_click(button.center(), gpui::Modifiers::none());
        cx.run_until_parked();
        assert_eq!(count(cx), Some(at.into()));
    }

    // Nothing found reads 0/0.
    cx.simulate_input("y");
    cx.run_until_parked();
    assert_eq!(count(cx), Some("0/0".into()));

    // Escape closes the bar and gives the terminal its keys back.
    cx.simulate_keystrokes("escape");
    assert_eq!(count(cx), None);
    assert!(cx.debug_bounds("terminal-find").is_none());
    view.update_in(cx, |view, window, cx| {
        assert!(view.focus_handle(cx).is_focused(window));
        assert!(view.find_matches().is_empty());
    });

    // With a selection, Cmd-F searches for it.
    terminal.update(cx, |terminal, cx| {
        terminal.apply_frame(
            TerminalFrame {
                full: true,
                columns: 20,
                screen_lines: 4,
                selection: Some(TerminalSelection {
                    start: matches[1].start,
                    end: matches[1].end,
                    is_block: false,
                }),
                ..TerminalFrame::default()
            },
            cx,
        )
    });
    cx.simulate_keystrokes(crate::platform_keys("cmd-f", "ctrl-shift-f"));
    cx.run_until_parked();
    view.read_with(cx, |view, cx| {
        let find_bar = view.find_bar.as_ref().expect("the find bar is open");
        assert_eq!(find_bar.input.read(cx).text(), "x");
    });
    // The selected match is the one shown.
    assert_eq!(count(cx), Some("4/5".into()));
}

/// A focused terminal in the shell's key context, and what the server got for it.
fn open_in_shell(
    frame: TerminalFrame,
    cx: &mut TestAppContext,
) -> (
    Entity<ServerClient>,
    Entity<TerminalView>,
    &mut VisualTestContext,
) {
    let (client, terminal) = cx.update(|cx| {
        crate::init_for_test(cx);
        let client = ServerClient::new_for_test(MachineId::Local, "This Mac".into(), cx);
        client.update(cx, |client, _| {
            client.answer_for_test(move |request| match request {
                Request::SubscribeTerminal(_) => Some(Response::TerminalFrame(frame.clone())),
                Request::TerminalSelectionText(_) => Some(Response::Message("npm test".into())),
                _ => None,
            })
        });
        let terminal = Terminal::shared(&client, TerminalKey::Drawer(ThreadId(1)), cx);
        (client, terminal)
    });
    let (host, cx) = cx.add_window_view(|_, cx| InShell {
        terminal: cx.new(|cx| TerminalView::new(terminal, TerminalMode::Scrollable, cx)),
    });
    let view = host.read_with(cx, |host, _| host.terminal.clone());
    view.update_in(cx, |view, window, cx| {
        window.focus(&view.focus_handle(cx), cx)
    });
    cx.run_until_parked();
    (client, view, cx)
}

fn inputs(client: &Entity<ServerClient>, cx: &mut VisualTestContext) -> Vec<TerminalInput> {
    client.read_with(cx, |client, _| {
        client
            .sent_for_test()
            .into_iter()
            .filter_map(|request| match request {
                Request::TerminalInput { input, .. } => Some(input),
                _ => None,
            })
            .collect()
    })
}

fn right_click(view: &Entity<TerminalView>, modifiers: Modifiers, cx: &mut VisualTestContext) {
    let position = view.read_with(cx, |view, _| {
        view.grid.expect("the grid is drawn").bounds.bounds.center()
    });
    cx.simulate_event(MouseDownEvent {
        position,
        modifiers,
        button: MouseButton::Right,
        click_count: 1,
        first_mouse: false,
    });
    cx.run_until_parked();
}

fn choose(entry: &'static str, cx: &mut VisualTestContext) {
    let entry = cx.debug_bounds(entry).expect("the menu has it");
    cx.simulate_click(entry.center(), Modifiers::none());
    cx.run_until_parked();
}

/// A right click opens the menu, whose entries do what their keys do, and what can't be done
/// does nothing: Copy without a selection, Paste with nothing to paste.
#[gpui::test]
fn a_right_click_opens_the_menu(cx: &mut TestAppContext) {
    let frame = TerminalFrame {
        full: true,
        columns: 40,
        screen_lines: 4,
        ..TerminalFrame::default()
    };
    let (client, view, cx) = open_in_shell(frame.clone(), cx);
    let is_open = |cx: &mut VisualTestContext| view.read_with(cx, |view, _| view.menu.is_some());
    let has_focus = |cx: &mut VisualTestContext| {
        view.update_in(cx, |view, window, _| view.focus_handle.is_focused(window))
    };
    let pasted = |cx: &mut VisualTestContext| {
        let inputs = inputs(&client, cx).into_iter();
        inputs
            .filter(|input| matches!(input, TerminalInput::Paste(text) if text == "ls"))
            .count()
    };

    right_click(&view, Modifiers::none(), cx);
    assert!(is_open(cx));
    choose("MENU_ITEM-Copy", cx);
    choose("MENU_ITEM-Paste", cx);
    assert!(is_open(cx), "neither can be done");
    cx.simulate_keystrokes("escape");
    assert!(!is_open(cx));
    assert!(has_focus(cx));

    cx.write_to_clipboard(ClipboardItem::new_string("ls".into()));
    right_click(&view, Modifiers::none(), cx);
    choose("MENU_ITEM-Paste", cx);
    assert!(!is_open(cx));
    assert!(has_focus(cx));
    assert_eq!(pasted(cx), 1);

    for (entry, input) in [
        ("MENU_ITEM-Select All", TerminalInput::SelectAll),
        ("MENU_ITEM-Clear", TerminalInput::Clear),
    ] {
        right_click(&view, Modifiers::none(), cx);
        choose(entry, cx);
        assert!(inputs(&client, cx).contains(&input), "{entry}");
    }

    let point = |column| TerminalPoint { line: 0, column };
    let terminal = view.read_with(cx, |view, _| view.terminal.clone());
    terminal.update(cx, |terminal, cx| {
        let selection = Some(TerminalSelection {
            start: point(0),
            end: point(7),
            is_block: false,
        });
        terminal.apply_frame(TerminalFrame { selection, ..frame }, cx)
    });
    right_click(&view, Modifiers::none(), cx);
    choose("MENU_ITEM-Copy", cx);
    let copied = cx.read_from_clipboard().and_then(|item| item.text());
    assert_eq!(copied.as_deref(), Some("npm test"));
}

/// While the program takes the mouse a right click is its own; with Shift the menu opens and
/// the program hears nothing.
#[gpui::test]
fn a_program_with_the_mouse_gets_the_right_click(cx: &mut TestAppContext) {
    let frame = TerminalFrame {
        full: true,
        columns: 40,
        screen_lines: 4,
        modes: TerminalModes(TerminalModes::MOUSE_REPORT_CLICK.0 | TerminalModes::SGR_MOUSE.0),
        ..TerminalFrame::default()
    };
    let (client, view, cx) = open_in_shell(frame, cx);
    let reports = |cx: &mut VisualTestContext| {
        let inputs = inputs(&client, cx).into_iter();
        inputs
            .filter(|input| matches!(input, TerminalInput::Bytes(_)))
            .count()
    };
    right_click(&view, Modifiers::none(), cx);
    view.read_with(cx, |view, _| assert!(view.menu.is_none()));
    assert_eq!(reports(cx), 1);
    right_click(&view, Modifiers::shift(), cx);
    view.read_with(cx, |view, _| assert!(view.menu.is_some()));
    assert_eq!(reports(cx), 1);
}

/// On a touch screen a long press opens the menu, also over a program that takes the mouse, and
/// what it does leaves the focus, and so the software keyboard, as it was.
#[gpui::test]
fn a_long_press_opens_the_menu(cx: &mut TestAppContext) {
    let frame = TerminalFrame {
        full: true,
        columns: 40,
        screen_lines: 4,
        modes: TerminalModes(TerminalModes::MOUSE_REPORT_CLICK.0 | TerminalModes::SGR_MOUSE.0),
        ..TerminalFrame::default()
    };
    let (client, view, cx) = open_in_shell(frame, cx);
    cx.update(|window, cx| window.blur(cx));
    cx.simulate_resize(gpui::size(px(390.), px(800.)));
    cx.run_until_parked();
    cx.write_to_clipboard(ClipboardItem::new_string("ls".into()));
    let position = view.read_with(cx, |view, _| {
        view.grid.expect("the grid is drawn").bounds.bounds.center()
    });
    let touch = |phase: gpui::TouchPhase, cx: &mut VisualTestContext| {
        cx.simulate_event(gpui::TouchEvent {
            id: gpui::TouchId(1),
            phase,
            position,
            predicted_position: None,
            force: None,
        });
        cx.run_until_parked();
    };
    touch(gpui::TouchPhase::Started, cx);
    let duration = gpui::GestureTuning::default().long_press_duration;
    cx.executor()
        .advance_clock(duration + std::time::Duration::from_millis(1));
    cx.run_until_parked();
    touch(gpui::TouchPhase::Ended, cx);
    choose("MENU_ITEM-Paste", cx);
    view.update_in(cx, |view, window, _| {
        assert!(view.menu.is_none());
        assert!(!view.focus_handle.is_focused(window));
    });
    let inputs = inputs(&client, cx);
    assert!(inputs.contains(&TerminalInput::Paste("ls".into())));
    let reported = |input: &TerminalInput| matches!(input, TerminalInput::Bytes(_));
    assert!(!inputs.iter().any(reported), "the program hears nothing");
}

/// Off a Mac Ctrl-Q is the shell's while a terminal has the keys, though it quits the app
/// everywhere else.
#[gpui::test]
#[cfg(not(target_os = "macos"))]
fn ctrl_q_goes_to_the_shell(cx: &mut TestAppContext) {
    let (client, _, cx) = open_in_shell(TerminalFrame::default(), cx);
    cx.simulate_keystrokes("ctrl-q");
    assert!(inputs(&client, cx).contains(&TerminalInput::Bytes(vec![0x11])));
}

/// The server answers a program's questions about colors from what it was last sent, so a new
/// theme is sent at once, and the same one set again isn't.
#[gpui::test]
fn a_new_theme_reaches_the_server(cx: &mut TestAppContext) {
    let (client, _, cx) = open_in_shell(TerminalFrame::default(), cx);
    let palettes = |cx: &mut VisualTestContext| {
        let inputs = inputs(&client, cx).into_iter();
        inputs
            .filter(|input| matches!(input, TerminalInput::Palette(_)))
            .count()
    };
    assert_eq!(palettes(cx), 1);
    let set_background = |background: gpui::Hsla, cx: &mut VisualTestContext| {
        cx.update(|_, cx| {
            let mut theme = (**cx.theme()).clone();
            theme.styles.colors.terminal_background = background;
            theme::GlobalTheme::update_theme(cx, std::sync::Arc::new(theme));
        });
        cx.run_until_parked();
    };
    set_background(gpui::red(), cx);
    assert_eq!(palettes(cx), 2);
    set_background(gpui::red(), cx);
    assert_eq!(palettes(cx), 2);
}

/// A shell that couldn't start shows once Restart started it: until then the app isn't among
/// those the server streams it to. One that still can't start says why.
#[gpui::test]
fn restart_shows_a_shell_that_could_not_start(cx: &mut TestAppContext) {
    let works = std::rc::Rc::new(std::cell::Cell::new(false));
    let terminal = cx.update(|cx| {
        crate::init_for_test(cx);
        let client = ServerClient::new_for_test(MachineId::Local, "This Mac".into(), cx);
        client.update(cx, |client, _| {
            let works = works.clone();
            client.answer_for_test(move |request| {
                works.get().then(|| match request {
                    Request::SubscribeTerminal(_) => {
                        Response::TerminalFrame(TerminalFrame::default())
                    }
                    _ => Response::Ok,
                })
            })
        });
        Terminal::shared(&client, TerminalKey::Drawer(ThreadId(1)), cx)
    });
    let state = |cx: &mut TestAppContext| {
        cx.run_until_parked();
        terminal.read_with(cx, |terminal, _| {
            (terminal.frame().is_some(), terminal.error().is_some())
        })
    };
    assert_eq!(state(cx), (false, true));
    terminal.update(cx, |terminal, cx| terminal.restart(cx));
    assert_eq!(state(cx), (false, true));
    works.set(true);
    terminal.update(cx, |terminal, cx| terminal.restart(cx));
    assert_eq!(state(cx), (true, false));
    // A finished one's folder went: the reason shows over its last screen.
    works.set(false);
    terminal.update(cx, |terminal, cx| terminal.restart(cx));
    assert_eq!(state(cx), (true, true));
}

/// The key bar's Esc presses the key, and its Ctrl lasts for the next letter alone, whether the
/// keyboard types it or composes it as a word, as Android's do.
#[gpui::test]
fn the_key_bar_presses_what_a_phones_keyboard_lacks(cx: &mut TestAppContext) {
    let (client, terminal) = cx.update(|cx| {
        crate::init_for_test(cx);
        ui::utils::set_touch_sizes(true, cx);
        let client = ServerClient::new_for_test(MachineId::Local, "This Mac".into(), cx);
        let terminal = Terminal::shared(&client, TerminalKey::Drawer(ThreadId(1)), cx);
        (client, terminal)
    });
    let (view, cx) =
        cx.add_window_view(|_, cx| TerminalView::new(terminal, TerminalMode::Scrollable, cx));
    view.update_in(cx, |view, window, cx| {
        window.focus(&view.focus_handle(cx), cx)
    });
    cx.run_until_parked();
    let press = |selector: &'static str, cx: &mut VisualTestContext| {
        let key = cx.debug_bounds(selector).expect("a key of the bar");
        cx.simulate_click(key.center(), Modifiers::none());
        cx.run_until_parked();
    };
    let typed = |cx: &mut VisualTestContext| -> Vec<Vec<u8>> {
        client.read_with(cx, |client, _| {
            client
                .sent_for_test()
                .iter()
                .filter_map(|request| match request {
                    Request::TerminalInput {
                        input: TerminalInput::Bytes(bytes),
                        ..
                    } => Some(bytes.clone()),
                    _ => None,
                })
                .collect()
        })
    };
    press("terminal-key-Escape", cx);
    assert_eq!(typed(cx), [b"\x1b".to_vec()]);
    press("terminal-key-Control", cx);
    view.update(cx, |view, cx| {
        view.commit_text("r", cx);
        view.commit_text("r", cx);
    });
    assert_eq!(typed(cx)[1..], [vec![0x12], b"r".to_vec()]);
    press("terminal-key-Control", cx);
    view.update(cx, |view, cx| view.set_marked_text("c".into(), cx));
    assert_eq!(typed(cx).last(), Some(&vec![0x03]));
    view.update_in(cx, |view, window, cx| {
        assert_eq!(view.marked_text(), None);
        assert!(
            view.focus_handle(cx).is_focused(window),
            "the keyboard stays up"
        );
    });
}
