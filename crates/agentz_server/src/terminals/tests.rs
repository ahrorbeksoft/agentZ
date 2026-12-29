use std::time::Duration;

use agentz_protocol::terminal::{
    TerminalColor, TerminalInput, TerminalLine, TerminalPoint, TerminalScroll,
    TerminalSelectionKind, TerminalStyle,
};
use alacritty_terminal::index::{Column, Line, Point as AlacPoint};
use alacritty_terminal::term::cell::Cell;
use alacritty_terminal::vte::ansi::CursorShape;

use super::pty::process_exists;
use super::screen::{recent_text, rows_text};
use super::*;

/// A terminal running `sh`, whose events arrive on a channel.
fn start_sh(
    size: TerminalSize,
) -> (
    Terminal,
    futures::channel::mpsc::UnboundedReceiver<AlacEvent>,
) {
    let (events, inbox) = futures::channel::mpsc::unbounded();
    let terminal = Terminal::start(
        TerminalSpawn {
            program: Some(("/bin/sh".into(), Vec::new())),
            cwd: std::env::temp_dir(),
            env: HashMap::from_iter([("PS1".to_string(), "$ ".to_string())]),
            env_remove: Vec::new(),
        },
        size,
        None,
        Arc::new(move |event| {
            events.unbounded_send(event).ok();
        }),
    )
    .expect("starting sh");
    (terminal, inbox)
}

/// Handles events until the screen satisfies `done`.
async fn wait_for(
    terminal: &mut Terminal,
    inbox: &mut futures::channel::mpsc::UnboundedReceiver<AlacEvent>,
    done: impl Fn(&Terminal) -> bool,
) {
    use futures::StreamExt as _;
    let deadline = tokio::time::Instant::now() + Duration::from_secs(10);
    loop {
        terminal.take_wakeup();
        if done(terminal) {
            return;
        }
        match tokio::time::timeout_at(deadline, inbox.next()).await {
            Ok(Some(event)) => {
                terminal.handle_event(event);
            }
            Ok(None) => panic!("the terminal stopped:\n{}", terminal.text()),
            Err(_) => panic!("timed out; the screen is:\n{}", terminal.screen_text()),
        }
    }
}

/// Every cell of the grid, history included, and the cursor.
fn grid_contents<T>(term: &Term<T>) -> (Vec<Vec<Cell>>, AlacPoint, bool) {
    let grid = term.grid();
    let lines = (-(grid.history_size() as i32)..grid.screen_lines() as i32)
        .map(|line| {
            (0..grid.columns())
                .map(|column| grid[Line(line)][Column(column)].clone())
                .collect()
        })
        .collect();
    (lines, grid.cursor.point, grid.cursor.input_needs_wrap)
}

#[test]
fn screen_replays_draw_the_same_screen() {
    let size = TerminalSize {
        columns: 12,
        screen_lines: 4,
        ..TerminalSize::default()
    };
    let new_term = || {
        Term::new(
            Config {
                scrolling_history: SCROLLBACK_LINES,
                ..Config::default()
            },
            &size,
            alacritty_terminal::event::VoidListener,
        )
    };
    let mut processor: Processor = Processor::new();
    let mut term = new_term();
    processor.advance(
        &mut term,
        "one\r\n\x1b[1;31mred\x1b[0m \x1b[48;5;22mbg\x1b[0m\r\n\x1b[38;2;1;2;3mwide 漢字\x1b[0m\r\n\
         a line long enough to wrap twice\r\n\
         \x1b]8;;https://agentz.example/1;2\x1b\\a link that wraps \x1b]8;id=own;file:///b\x1b\\b\x1b]8;;\x1b\\\r\n\
         \x1b[4mtail\x1b[0m \x1b[?2004h\x1b[?1h\x1b[5 q"
            .as_bytes(),
    );
    let normal = grid_contents(&term);
    let mut replay: Processor = Processor::new();
    let mut copy = new_term();
    replay.advance(&mut copy, screen_replay(&mut term).as_bytes());
    assert_eq!(grid_contents(&copy), normal);
    assert_eq!(copy.mode(), term.mode());
    assert_eq!(copy.cursor_style(), term.cursor_style());
    assert_eq!(copy.cursor_style().shape, CursorShape::Beam);

    // A program on the alternate screen, waiting to wrap at the end of a line.
    processor.advance(&mut term, b"\x1b[?1049h\x1b[2;3Hmenu\x1b[4;9Hlast");
    let alternate = grid_contents(&term);
    assert!(alternate.2);
    let mut replay: Processor = Processor::new();
    let mut copy = new_term();
    replay.advance(&mut copy, screen_replay(&mut term).as_bytes());
    assert_eq!(grid_contents(&term), alternate, "the original is unchanged");
    assert_eq!(grid_contents(&copy), alternate);
    assert_eq!(copy.mode(), term.mode());
    processor.advance(&mut term, b"\x1b[?1049l");
    replay.advance(&mut copy, b"\x1b[?1049l");
    assert_eq!(grid_contents(&copy).0, grid_contents(&term).0);
}

/// The last lines are read without the rest of the scrollback, and are what reading all of it
/// gives: a wrapped line is one, wide characters stay whole, and blank rows at the end don't
/// count.
#[test]
fn recent_lines_are_the_last_of_all_the_text() {
    let size = TerminalSize {
        columns: 7,
        screen_lines: 5,
        ..TerminalSize::default()
    };
    let config = Config {
        scrolling_history: 12,
        ..Config::default()
    };
    let mut term = Term::new(config, &size, alacritty_terminal::event::VoidListener);
    let mut processor: Processor = Processor::new();
    for output in [
        "",
        "one\r\ntwo  \r\n\r\n",
        "a line that wraps twice\r\nabcdef漢字 ends\r\n\r\n   \r\n",
        "漢字漢字漢字漢字\r\ntab\tbed\r\n",
        "one more line, longer than what the history can hold of it all, so its start is gone \
         by the time that this has ended\r\n",
        "\x1b[2J\x1b[Hcleared",
        "\x1b[?1049h\x1b[2;2Hmenu",
    ] {
        processor.advance(&mut term, output.as_bytes());
        let text = rows_text(&term, term.topmost_line(), term.bottommost_line());
        let all: Vec<&str> = text.lines().collect();
        for lines in 0..=all.len() + 1 {
            assert_eq!(
                recent_text(&term, lines),
                all[all.len().saturating_sub(lines)..].join("\n"),
                "{lines} of {all:?}"
            );
        }
    }
}

#[tokio::test]
async fn paused_terminals_are_adopted_with_their_process_and_screen() {
    let (mut terminal, mut inbox) = start_sh(TerminalSize::default());
    // Typed before the prompt, the output lands beside it ("$ before-…") on a slow runner,
    // where neither this wait nor the pid's line below would find it.
    wait_for(&mut terminal, &mut inbox, |terminal| {
        terminal.screen_text().starts_with("$")
    })
    .await;
    terminal.input(TerminalInput::Bytes(b"echo before-$$\n".to_vec()));
    wait_for(&mut terminal, &mut inbox, |terminal| {
        terminal.screen_text().contains("\nbefore-")
    })
    .await;
    let pty = terminal.pty().try_clone_to_owned().expect("the PTY");
    let handoff = terminal.pause().expect("pauses");
    let screen = terminal.screen_text();
    terminal.detach();

    let (events, mut inbox) = futures::channel::mpsc::unbounded();
    let mut adopted = Terminal::adopt(
        handoff,
        pty,
        Arc::new(move |event| {
            events.unbounded_send(event).ok();
        }),
    )
    .expect("adopts");
    assert_eq!(adopted.screen_text(), screen);
    adopted.input(TerminalInput::Bytes(b"echo after-$$\n".to_vec()));
    wait_for(&mut adopted, &mut inbox, |terminal| {
        terminal.screen_text().contains("\nafter-")
    })
    .await;
    let pid = |text: &str, prefix: &str| {
        text.lines()
            .find_map(|line| line.strip_prefix(prefix).map(str::to_string))
    };
    let text = adopted.screen_text();
    assert_eq!(pid(&text, "after-"), pid(&text, "before-"));

    // Its process isn't this one's child to wait for; the PTY hangs up.
    adopted.input(TerminalInput::Bytes(b"exit\n".to_vec()));
    wait_for(&mut adopted, &mut inbox, |terminal| {
        terminal.exit().is_some()
    })
    .await;
}

#[tokio::test]
async fn runs_commands_and_reports_their_output_and_exit() {
    let (mut terminal, mut inbox) = start_sh(TerminalSize::default());
    // Typed before the prompt, the command's echo lands above it and its output beside it.
    wait_for(&mut terminal, &mut inbox, |terminal| {
        terminal.screen_text().starts_with("$")
    })
    .await;
    terminal.input(TerminalInput::Bytes(
        b"printf 'one\\n\\033[1;31mred\\033[0m\\n'\n".to_vec(),
    ));
    wait_for(&mut terminal, &mut inbox, |terminal| {
        terminal.screen_text().contains("red\n$")
    })
    .await;

    let frame = terminal.frame();
    let (row, line) = frame
        .lines
        .iter()
        .find(|(_, line)| line.text() == "red")
        .expect("a line with the red text");
    let run = &line.runs[0];
    assert_eq!(run.style.foreground, TerminalColor::Named(1));
    assert!(run.style.has(TerminalStyle::BOLD));
    assert_eq!(
        frame.line(row - 1).map(TerminalLine::text).as_deref(),
        Some("one")
    );
    assert!(frame.cursor.is_some());
    assert_eq!(terminal.recent_text(2), "red\n$");

    terminal.input(TerminalInput::Bytes(b"exit 3\n".to_vec()));
    let exit = terminal.wait_for_exit();
    wait_for(&mut terminal, &mut inbox, |terminal| {
        terminal.exit().is_some()
    })
    .await;
    assert_eq!(
        exit.await.expect("an exit"),
        TerminalExit {
            code: Some(3),
            signal: None
        }
    );
    assert!(terminal.frame().exited.is_some());
}

/// An ended terminal stays as long as its thread, for its output, so it mustn't keep the
/// event loop's poller: three descriptors for each command an agent ran used up the
/// server's.
#[tokio::test]
async fn ended_terminals_let_go_of_their_event_loops() {
    let (mut ended, mut inbox) = start_sh(TerminalSize::default());
    ended.input(TerminalInput::Bytes(b"exit\n".to_vec()));
    wait_for(&mut ended, &mut inbox, |terminal| terminal.sender.is_none()).await;
    assert!(ended.exit().is_some());
    assert!(ended.event_loop.is_none());

    let (mut killed, _inbox) = start_sh(TerminalSize::default());
    killed.kill();
    assert!(killed.exit().is_some());
    assert!(killed.sender.is_none());
    assert!(killed.event_loop.is_none());
}

/// An ended terminal closed with its thread, long after: its process's number may be another
/// terminal's by then, whose session mustn't end with it.
#[cfg(unix)]
#[tokio::test]
async fn closing_an_ended_terminal_leaves_the_process_with_its_number_alone() {
    let (mut ended, mut inbox) = start_sh(TerminalSize::default());
    ended.input(TerminalInput::Bytes(b"exit\n".to_vec()));
    wait_for(&mut ended, &mut inbox, |terminal| terminal.exit().is_some()).await;
    let (other, _inbox) = start_sh(TerminalSize::default());
    let number = other.child_pid.expect("the other terminal's process");
    ended.child_pid = Some(number);
    assert_eq!(ended.foreground_process_group_id(), None);
    assert_eq!(ended.session_processes(), Vec::<u32>::new());
    drop(ended);
    // `end_processes` signals at once, and harder every 250 ms.
    tokio::time::sleep(Duration::from_millis(400)).await;
    assert!(process_exists(number));
}

/// A killed terminal stays for its output, but its PTY must go: until it does, the PTY's
/// SIGCHLD handler writes to a socket nothing reads anymore, and once that's full every
/// thread that takes a SIGCHLD blocks in the handler, which stopped the whole server.
#[tokio::test]
async fn a_killed_terminal_keeps_its_screen_and_lets_go_of_its_pty() {
    let (mut terminal, mut inbox) = start_sh(TerminalSize::default());
    // Typed before the prompt, it's echoed first, and the prompt then leads the output's line.
    wait_for(&mut terminal, &mut inbox, |terminal| {
        terminal.screen_text().starts_with('$')
    })
    .await;
    terminal.input(TerminalInput::Bytes(b"echo started; sleep 1000\n".to_vec()));
    wait_for(&mut terminal, &mut inbox, |terminal| {
        terminal.screen_text().contains("\nstarted")
    })
    .await;
    let exit = terminal.wait_for_exit();
    let child = terminal.child_pid.expect("the terminal's process");
    terminal.kill();
    tokio::time::timeout(Duration::from_secs(10), exit)
        .await
        .expect("the kill was never reported")
        .expect("an exit");
    assert!(terminal.frame().exited.is_some());
    assert!(terminal.screen_text().contains("\nstarted"));

    // Its process id is another program's to have from here: closing the terminal names none.
    assert_eq!(terminal.child_pid, None);

    // Dropping the PTY removes its handler before it collects the process.
    let deadline = std::time::Instant::now() + Duration::from_secs(10);
    while process_exists(child) {
        assert!(
            std::time::Instant::now() < deadline,
            "the killed terminal kept its PTY"
        );
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

/// An agent is told when a command printed more than the history holds: what it reads then
/// starts somewhere in the middle.
#[tokio::test]
async fn a_full_history_lacks_what_was_printed_first() {
    let (mut terminal, mut inbox) = start_sh(TerminalSize::default());
    terminal.input(TerminalInput::Bytes(b"seq 100; echo so''me\n".to_vec()));
    wait_for(&mut terminal, &mut inbox, |terminal| {
        terminal.screen_text().contains("\nsome")
    })
    .await;
    assert!(!terminal.is_history_full());
    terminal.input(TerminalInput::Bytes(
        format!("seq {}; echo a''ll\n", SCROLLBACK_LINES + 100).into_bytes(),
    ));
    wait_for(&mut terminal, &mut inbox, |terminal| {
        terminal.screen_text().contains("\nall")
    })
    .await;
    assert!(terminal.is_history_full());
    assert!(!terminal.text().contains("some"));
}

#[tokio::test]
async fn frames_carry_only_changed_lines_and_follow_resizes() {
    let (mut terminal, mut inbox) = start_sh(TerminalSize::default());
    wait_for(&mut terminal, &mut inbox, |terminal| {
        terminal.screen_text().starts_with('$')
    })
    .await;
    let first = terminal.frame();
    assert_eq!(frame_changes(&first, &terminal.frame()), None);

    terminal.input(TerminalInput::Bytes(b"echo hello\n".to_vec()));
    wait_for(&mut terminal, &mut inbox, |terminal| {
        terminal.screen_text().contains("hello\n$")
    })
    .await;
    let changes = frame_changes(&first, &terminal.frame()).expect("changes");
    assert!(!changes.full);
    assert!(changes.lines.len() <= 3, "{:?}", changes.lines);
    let mut copy = first.clone();
    copy.apply(changes);
    assert_eq!(copy, terminal.frame());

    terminal.input(TerminalInput::Resize {
        columns: 40,
        screen_lines: 10,
        cell_width: 8,
        cell_height: 16,
    });
    let resized = frame_changes(&copy, &terminal.frame()).expect("a resize");
    assert!(resized.full);
    assert_eq!((resized.columns, resized.screen_lines), (40, 10));
    terminal.input(TerminalInput::Bytes(b"stty size\n".to_vec()));
    wait_for(&mut terminal, &mut inbox, |terminal| {
        terminal.screen_text().contains("10 40")
    })
    .await;
}

#[tokio::test]
async fn selects_scrolls_and_pastes() {
    let (mut terminal, mut inbox) = start_sh(TerminalSize {
        columns: 40,
        screen_lines: 5,
        ..TerminalSize::default()
    });
    // The terminal echoes typed text a character at a time, so the prompt can land inside a
    // line typed before it.
    wait_for(&mut terminal, &mut inbox, |terminal| {
        terminal.screen_text().starts_with('$')
    })
    .await;
    terminal.input(TerminalInput::Bytes(
        b"for i in 1 2 3 4 5 6 7 8; do echo line$i; done\n".to_vec(),
    ));
    wait_for(&mut terminal, &mut inbox, |terminal| {
        terminal.screen_text().contains("line8\n$")
    })
    .await;
    assert!(terminal.frame().history_lines > 0);

    terminal.input(TerminalInput::Scroll(TerminalScroll::Top));
    let frame = terminal.frame();
    assert!(frame.display_offset > 0);
    assert!(frame.cursor.is_none() || frame.display_offset < 5);

    let top = -(frame.display_offset as i32);
    terminal.input(TerminalInput::Select(Some(
        agentz_protocol::terminal::TerminalSelectionUpdate {
            point: TerminalPoint {
                line: top,
                column: 0,
            },
            right_half: false,
            start: Some(TerminalSelectionKind::Lines),
        },
    )));
    assert!(terminal.frame().selection.is_some());
    let selected = terminal.selection_text().expect("selected text");
    assert!(selected.contains("for i in"), "{selected:?}");

    terminal.input(TerminalInput::Paste("echo pasted\n".into()));
    let frame = terminal.frame();
    assert_eq!(frame.display_offset, 0);
    assert_eq!(frame.selection, None);
    wait_for(&mut terminal, &mut inbox, |terminal| {
        terminal.screen_text().contains("\npasted\n")
    })
    .await;
}

#[test]
fn default_colors_follow_xterm() {
    assert_eq!(default_color(1), [205, 0, 0]);
    assert_eq!(default_color(16), [0, 0, 0]);
    assert_eq!(default_color(231), [255, 255, 255]);
    assert_eq!(default_color(244), [128, 128, 128]);
    assert_eq!(default_color(257), [0, 0, 0]);
}

#[test]
fn exit_statuses() {
    use std::os::unix::process::ExitStatusExt as _;
    assert_eq!(
        exit_from_status(std::process::ExitStatus::from_raw(2 << 8)),
        TerminalExit {
            code: Some(2),
            signal: None
        }
    );
    let killed = exit_from_status(std::process::ExitStatus::from_raw(9));
    assert_eq!(killed.signal.as_deref(), Some("SIGKILL"));
}

/// Once its terminal stops reading, a program that keeps writing fills the PTY. Closing the
/// terminal mustn't wait for the program, and the program must still end.
#[test]
fn closing_a_terminal_that_is_still_written_to_neither_waits_nor_leaves_it_running() {
    let directory = tempfile::tempdir().expect("a temporary directory");
    let ready = directory.path().join("ready");
    let script = format!(
        "trap '' HUP TERM; touch '{}'; while :; do echo {}; done",
        ready.display(),
        "x".repeat(200)
    );
    let terminal = Terminal::start(
        TerminalSpawn {
            program: Some(("/bin/sh".into(), vec!["-c".into(), script])),
            cwd: std::env::temp_dir(),
            env: HashMap::default(),
            env_remove: Vec::new(),
        },
        TerminalSize::default(),
        None,
        Arc::new(|_| {}),
    )
    .expect("starting sh");
    let wait_until = |done: &dyn Fn() -> bool, what: &str| {
        let deadline = std::time::Instant::now() + Duration::from_secs(10);
        while !done() {
            assert!(std::time::Instant::now() < deadline, "{what}");
            std::thread::sleep(Duration::from_millis(20));
        }
    };
    wait_until(&|| ready.exists(), "the script didn't start");
    // The loop has stopped and given back the PTY by the time the terminal is dropped.
    terminal.send(Msg::Shutdown);
    wait_until(
        &|| {
            terminal
                .event_loop
                .as_ref()
                .is_some_and(JoinHandle::is_finished)
        },
        "the event loop didn't stop",
    );
    let child = terminal.child_pid.expect("the terminal's process");

    drop(terminal);
    // It ignores the first two signals, so it's still there unless closing waited for its end.
    assert!(process_exists(child), "closing waited for the program");
    wait_until(&|| !process_exists(child), "the program never ended");
}

/// Output that fills a wide screen with what frames are made of: runs of many colors, URLs
/// (some wrapping across rows), hyperlinks the program set, wide and combining characters.
fn busy_output(rows: usize) -> String {
    let mut output = String::new();
    for row in 0..rows {
        for word in 0..12 {
            let color = 31 + (row + word) % 7;
            output.push_str(&format!("\x1b[{color}mword{word:02}\x1b[0m "));
        }
        match row % 5 {
            0 => output.push_str("see https://example.com/some/long/path/that/goes/on/and/on/until/it/wraps/across/the/edge/of/the/screen/{row} done."),
            1 => output.push_str("\x1b]8;;https://example.com/real\x1b\\a hyperlink\x1b]8;;\x1b\\ and http://localhost:5173/ too"),
            2 => output.push_str("wide 漢字 and e\u{301} combined, \x1b[44mblue background\x1b[0m"),
            3 => output.push_str(&"x".repeat(55)),
            _ => output.push_str(&format!("{}漢", "y".repeat(77))),
        }
        output.push_str("\r\n");
    }
    output
}

/// Times building frames of a busy 200×60 screen, and writes them out to compare before and
/// after a change (`FRAME_DUMP`). Run with `--ignored --nocapture`.
#[tokio::test]
#[ignore]
async fn frame_building_benchmark() {
    let (mut terminal, mut inbox) = start_sh(TerminalSize {
        columns: 200,
        screen_lines: 60,
        ..TerminalSize::default()
    });
    wait_for(&mut terminal, &mut inbox, |terminal| {
        terminal.screen_text().starts_with('$')
    })
    .await;
    {
        let mut processor: Processor = Processor::new();
        let mut term = terminal.term.lock();
        processor.advance(&mut *term, busy_output(90).as_bytes());
    }
    let frame = terminal.frame();
    terminal
        .term
        .lock()
        .scroll_display(alacritty_terminal::grid::Scroll::Delta(7));
    let scrolled = terminal.frame();
    if let Ok(path) = std::env::var("FRAME_DUMP") {
        std::fs::write(
            path,
            serde_json::to_string_pretty(&(&frame, &scrolled)).expect("json"),
        )
        .expect("dump");
    }
    let iterations = 300;
    let started = std::time::Instant::now();
    for _ in 0..iterations {
        std::hint::black_box(terminal.frame());
    }
    let per_frame = started.elapsed() / iterations;
    let started = std::time::Instant::now();
    for _ in 0..iterations {
        let term = terminal.term.lock();
        std::hint::black_box(screen::read_screen(&term));
    }
    let per_lock = started.elapsed() / iterations;
    let started = std::time::Instant::now();
    for _ in 0..iterations {
        std::hint::black_box(frame_changes(&frame, &scrolled));
    }
    let per_changes = started.elapsed() / iterations;
    println!(
        "frame(): {per_frame:?} per frame, {per_lock:?} of it under the lock; \
         frame_changes: {per_changes:?}"
    );
}

/// Times building frames of a 200×60 screen painted in a background color, as a full-screen
/// program's is: each row is one run of 200 cells. Run with `--ignored --nocapture`.
#[tokio::test]
#[ignore]
async fn long_run_frame_benchmark() {
    let (mut terminal, mut inbox) = start_sh(TerminalSize {
        columns: 200,
        screen_lines: 60,
        ..TerminalSize::default()
    });
    wait_for(&mut terminal, &mut inbox, |terminal| {
        terminal.screen_text().starts_with('$')
    })
    .await;
    {
        let mut processor: Processor = Processor::new();
        let mut term = terminal.term.lock();
        let row = format!("\x1b[44m{}\x1b[0m", "text in a pane ".repeat(14));
        processor.advance(&mut *term, format!("\x1b[H{}", row.repeat(60)).as_bytes());
    }
    let iterations = 100;
    let started = std::time::Instant::now();
    for _ in 0..iterations {
        std::hint::black_box(terminal.frame());
    }
    println!("long runs: frame(): {:?}", started.elapsed() / iterations);
}
