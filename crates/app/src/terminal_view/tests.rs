//! Tests of the terminal view: the app's font size keys in it, links, and the find bar.
use agentz_protocol::terminal::{
    TerminalFrame, TerminalInput, TerminalKey, TerminalLine, TerminalLink, TerminalMatches,
    TerminalPoint, TerminalRun, TerminalSelection, TerminalStyle,
};
use agentz_protocol::{Request, Response};
use gpui::{Modifiers, TestAppContext, VisualTestContext};
use projects::ThreadId;

use super::*;
use crate::machines::MachineId;
use crate::server_client::ServerClient;
use crate::terminal_element;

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
    let size =
        |cx: &mut VisualTestContext| cx.update(|_, cx| f32::from(terminal_element::font_size(cx)));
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
        view.read_with(cx, |view, _| view.find_bar.as_ref().map(FindBar::count))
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
    assert_eq!(count(cx), Some("0/0".into()));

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
