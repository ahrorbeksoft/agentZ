//! What the integration tests ask of the server's processes, on every system: whether one
//! runs, ending one, which run from a folder, and whether a data directory's server listens.
//! Included by each test binary that needs it (`#[path]`), as tests share no crate.

#![allow(dead_code, reason = "each test binary uses some of these")]

use std::path::Path;

use sysinfo::{Pid, ProcessRefreshKind, ProcessStatus, ProcessesToUpdate, System, UpdateKind};

fn pid_of(pid: &str) -> Pid {
    Pid::from_u32(pid.trim().parse().expect("a pid"))
}

/// Whether the process `pid` runs (a zombie, ended but not yet reaped, doesn't).
pub fn is_running(pid: &str) -> bool {
    let pid = pid_of(pid);
    let mut system = System::new();
    system.refresh_processes_specifics(ProcessesToUpdate::Some(&[pid]), ProcessRefreshKind::new());
    system
        .process(pid)
        .is_some_and(|process| process.status() != ProcessStatus::Zombie)
}

/// Ends `pid` at once, as a crash would: `SIGKILL`, or `TerminateProcess` on Windows.
pub fn kill(pid: &str) {
    let pid = pid_of(pid);
    let mut system = System::new();
    system.refresh_processes_specifics(ProcessesToUpdate::Some(&[pid]), ProcessRefreshKind::new());
    let process = system.process(pid).expect("the process runs");
    assert!(process.kill(), "couldn't kill {pid}");
}

/// The servers (`… run`, `… run --restarted`) running from the binaries in `bin_dir`, the
/// one renamed aside included.
pub fn servers_running_from(bin_dir: &Path) -> Vec<String> {
    let bin_dir = dunce::canonicalize(bin_dir).expect("the folder");
    let mut system = System::new();
    system.refresh_processes_specifics(
        ProcessesToUpdate::All,
        ProcessRefreshKind::new()
            .with_cmd(UpdateKind::Always)
            .with_exe(UpdateKind::Always),
    );
    system
        .processes()
        .values()
        .filter(|process| process.status() != ProcessStatus::Zombie)
        .filter(|process| {
            process
                .exe()
                .and_then(Path::parent)
                .and_then(|folder| dunce::canonicalize(folder).ok())
                .is_some_and(|folder| folder == bin_dir)
        })
        .filter(|process| {
            let arguments: Vec<String> = process
                .cmd()
                .iter()
                .skip(1)
                .map(|argument| argument.to_string_lossy().into_owned())
                .collect();
            arguments == ["run"] || arguments == ["run", "--restarted"]
        })
        .map(|process| process.pid().to_string())
        .collect()
}

/// Whether the server of `data_dir` listens: its socket is there, or on Windows its pipe,
/// listed by name so that looking doesn't connect to it.
pub fn listening(data_dir: &Path) -> bool {
    let socket = paths::server_socket_in(data_dir);
    #[cfg(windows)]
    {
        let name = socket
            .file_name()
            .expect("the pipe's name")
            .to_string_lossy()
            .to_lowercase();
        std::fs::read_dir(r"\\.\pipe\")
            .expect("lists the pipes")
            .flatten()
            .any(|pipe| pipe.file_name().to_string_lossy().to_lowercase() == name)
    }
    #[cfg(not(windows))]
    socket.exists()
}
