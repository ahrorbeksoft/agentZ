//! What the integration tests ask of the server's processes, on every system: whether one
//! runs, ending one, which run from a folder, whether a data directory's server listens, and a
//! copy of the server to run.
//! Included by each test binary that needs it (`#[path]`), as tests share no crate.

#![allow(dead_code, reason = "each test binary uses some of these")]

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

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
        // Linux lists a process' threads too.
        .filter(|process| process.thread_kind().is_none())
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

/// A copy of the server in a folder of its own.
pub fn server_copy() -> (tempfile::TempDir, PathBuf) {
    let bin_dir = tempfile::tempdir().expect("temp dir");
    let installed = bin_dir.path().join(if cfg!(windows) {
        "agentz-server.exe"
    } else {
        "agentz-server"
    });
    std::fs::copy(env!("CARGO_BIN_EXE_agentz-server"), &installed).expect("copies the server");
    (bin_dir, installed)
}

/// The server's name in a release, for this machine.
pub fn release_asset() -> String {
    let platform = agentz_client::ssh::RemotePlatform::current().expect("a published platform");
    releases::server_asset_name(platform.rust_target())
}

/// Runs a binary a test just wrote. On Linux a child another test's thread forks while the
/// file is still open for writing keeps that descriptor until it execs, and running the file
/// meanwhile fails with "Text file busy".
pub fn when_not_busy<T>(mut run: impl FnMut() -> std::io::Result<T>) -> std::io::Result<T> {
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        match run() {
            Err(error)
                if error.kind() == std::io::ErrorKind::ExecutableFileBusy
                    && Instant::now() < deadline =>
            {
                std::thread::sleep(Duration::from_millis(20));
            }
            result => return result,
        }
    }
}
