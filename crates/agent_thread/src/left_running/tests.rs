//! Which processes an agent left running are its to end, from process tables as each system
//! gives them.

use std::collections::{BTreeSet, HashMap};

use super::launch_arguments::{is_app, parse};
use super::{Launch, Process, left_by, started_since};

const MARK: &str = "the-agents";
const VARIABLE: &str = "AGENTZ_AGENT_LAUNCH";

fn process(parent: u32, launch: Launch) -> Process {
    Process {
        parent,
        group: parent,
        started: 100,
        launch,
        is_app: false,
    }
}

fn app(parent: u32, launch: Launch) -> Process {
    Process {
        is_app: true,
        ..process(parent, launch)
    }
}

fn marked() -> Launch {
    Launch::Marked(MARK.into())
}

fn left(processes: &HashMap<u32, Process>) -> Vec<u32> {
    let mut left = left_by(processes, &BTreeSet::from([MARK.to_string()]));
    left.sort_unstable();
    left
}

/// Only what carries the ended agent's own mark goes: not another agent's, not the user's, not
/// what the agent started with a clean environment, even under a job of its own.
#[test]
fn only_what_carries_the_agents_mark_is_left_by_it() {
    let processes = HashMap::from([
        (10, process(1, marked())),
        (11, process(10, marked())),
        (12, process(10, Launch::Unmarked)),
        (20, process(1, Launch::Marked("another-agents".into()))),
        (30, process(1, Launch::Unmarked)),
    ]);
    assert_eq!(left(&processes), [10, 11]);
}

/// The apps an agent opened are the user's, with everything under them: the launcher that
/// waited for the editor goes, the editor and a dev server in its terminal stay. A program of
/// the desktop's that adopted a job doesn't make it the desktop's.
#[test]
fn apps_the_agent_opened_stay() {
    let processes = HashMap::from([
        (10, process(1, marked())),
        (11, app(10, marked())),
        (12, app(11, Launch::Unmarked)),
        (13, process(12, Launch::Hidden)),
        (14, process(13, marked())),
        (40, app(1, Launch::Unmarked)),
        (41, process(40, marked())),
    ]);
    assert_eq!(left(&processes), [10, 41]);
}

/// macOS hides the environment of its own programs: one a job waits on goes with the job, but
/// one whose parent is gone can't be told from the user's. In a terminal app the agent opened,
/// the shell runs under root's `login`, past which nothing can be read.
#[test]
fn hidden_programs_go_with_the_job_that_started_them() {
    let processes = HashMap::from([
        (10, process(1, marked())),
        (11, process(10, Launch::Hidden)),
        (12, process(11, Launch::Hidden)),
        (20, process(1, Launch::Hidden)),
        (30, process(0, Launch::Unreadable)),
        (31, process(30, Launch::Hidden)),
        (32, process(31, marked())),
    ]);
    assert_eq!(left(&processes), [10, 11, 12]);
}

/// What an idle agent still runs of its turns: a command under it or away from it, but not what
/// it started before its first message, another's, or an app it opened. The agent's own program
/// may come in an app's bundle.
#[test]
fn a_command_of_a_turn_still_runs() {
    let since = 50;
    let early = Process {
        started: 40,
        ..process(10, marked())
    };
    let idle = HashMap::from([
        (10, app(9, marked())),
        (11, early),
        (12, app(10, marked())),
        (20, process(1, Launch::Marked("another-agents".into()))),
    ]);
    let runs = |processes: &HashMap<u32, Process>| {
        started_since(processes, 10, MARK, since).next().is_some()
    };
    assert!(!runs(&idle));
    for command in [
        process(1, marked()),
        process(10, Launch::Hidden),
        process(11, marked()),
    ] {
        let mut processes = idle.clone();
        processes.insert(30, command);
        assert!(runs(&processes), "{:?}", processes[&30]);
    }
}

/// A `KERN_PROCARGS2` buffer: the number of arguments, the executable's path and its padding,
/// the arguments and the environment.
fn arguments_buffer(executable: &str, arguments: &[&str], environment: &[&str]) -> Vec<u8> {
    let mut buffer = i32::try_from(arguments.len())
        .unwrap_or_default()
        .to_ne_bytes()
        .to_vec();
    buffer.extend(executable.as_bytes());
    buffer.extend([0; 5]);
    for field in arguments.iter().chain(environment) {
        buffer.extend(field.as_bytes());
        buffer.push(0);
    }
    buffer
}

#[test]
fn the_mark_is_read_from_the_environment_never_from_an_argument() {
    let argument = format!("{VARIABLE}=argument");
    let variable = format!("{VARIABLE}=marked");
    let launch = |arguments: &[&str], environment: &[&str]| {
        parse(
            &arguments_buffer("/usr/local/bin/job", arguments, environment),
            VARIABLE,
        )
    };
    let read = |launch: Launch| Some(("/usr/local/bin/job".to_string(), launch));
    assert_eq!(
        launch(&["job", &argument, ""], &["HOME=/", &variable, "LANG=C"]),
        read(Launch::Marked("marked".into())),
        "an empty argument is one too"
    );
    assert_eq!(
        launch(&["job", &argument], &["HOME=/"]),
        read(Launch::Unmarked)
    );
    assert_eq!(launch(&["job", &argument], &[]), read(Launch::Hidden));
    assert_eq!(parse(&[1, 0], VARIABLE), None);
}

#[test]
fn an_app_is_told_from_a_job_by_its_path() {
    for path in [
        "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome",
        "/Applications/Visual Studio Code.app/Contents/MacOS/Electron",
        "/Applications/agentZ.app/Contents/MacOS/agentz",
    ] {
        assert!(is_app(path), "{path}");
    }
    for path in [
        "/Applications/Xcode.app/Contents/Developer/Library/Frameworks/Python3.framework/Versions/3.9/Resources/Python.app/Contents/MacOS/Python",
        "/Applications/Xcode.app/Contents/Developer/usr/bin/python3",
        "/Applications/agentZ.app/Contents/Helpers/agentz-server.app/Contents/MacOS/agentz-server",
        "/opt/homebrew/bin/node",
        "node",
    ] {
        assert!(!is_app(path), "{path}");
    }
}

#[cfg(target_os = "linux")]
#[test]
fn a_process_is_read_from_proc() {
    use super::platform::{now, parse_stat, read, shows_windows};

    // The command can hold spaces and parentheses.
    let stat = "4242 (a) job (x) S 17 4240 4239 0 -1 4194560 1 0 0 0 1 2 0 0 20 0 1 0 987654 1 1";
    assert_eq!(parse_stat(stat), Some((17, 4240, 987654)));
    let ended = stat.replacen(") S ", ") Z ", 1);
    assert_eq!(parse_stat(&ended), None, "nobody waited for it yet");
    let own = read(std::process::id()).expect("this process");
    assert!(own.started <= now(), "{} {}", own.started, now());

    let desktop = b"HOME=/root\0DISPLAY=:0\0";
    let maps = "7f10-7f20 r-xp 0 fe:01 1 /usr/lib/x86_64-linux-gnu/libX11.so.6.4.0\n";
    assert!(shows_windows(desktop, maps));
    assert!(!shows_windows(
        desktop,
        "7f10-7f20 r-xp 0 fe:01 1 /lib/libc.so.6"
    ));
    assert!(
        !shows_windows(b"HOME=/root\0DISPLAY=\0", maps),
        "no display to show them on"
    );
}

/// The file system an AppImage runs from is served by a process of its own, away from the app:
/// ending it would end the app.
#[cfg(target_os = "linux")]
#[allow(
    clippy::disallowed_methods,
    reason = "a plain test, with no executor to block"
)]
#[test]
fn what_serves_an_apps_files_stays() {
    let start = |input: std::process::Stdio| {
        std::process::Command::new("sleep")
            .arg("60")
            .env(VARIABLE, MARK)
            .stdin(input)
            .spawn()
            .expect("sleep")
    };
    let Ok(fuse) = std::fs::File::open("/dev/fuse") else {
        eprintln!("skipping: /dev/fuse can't be opened");
        return;
    };
    let mut serving = start(fuse.into());
    let mut job = start(std::process::Stdio::null());
    let read = || -> HashMap<u32, Process> {
        [&serving, &job]
            .into_iter()
            .filter_map(|child| Some((child.id(), super::platform::read(child.id())?)))
            .filter(|(_, process)| process.launch == marked())
            .collect()
    };
    // A program that's only just starting shows no environment yet.
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    let mut processes = read();
    while processes.len() < 2 && std::time::Instant::now() < deadline {
        std::thread::sleep(std::time::Duration::from_millis(5));
        processes = read();
    }
    let left = left(&processes);
    let expected = [job.id()];
    for child in [&mut serving, &mut job] {
        child.kill().expect("ends it");
        child.wait().expect("waits for it");
    }
    assert_eq!(processes.len(), 2);
    assert_eq!(left, expected);
}
