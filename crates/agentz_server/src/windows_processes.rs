//! Other processes on Windows, which has no `/proc`, no process groups and no controlling
//! terminal: the process tree (parents, names, start times) and a process's command line,
//! environment and folder, read from its process parameters (its PEB) through `sysinfo`, as
//! Linux reads `/proc/<pid>/cmdline`, `environ` and `cwd`. Only the user's own processes can
//! be read, which is all agentZ looks at.
//!
//! In place of a terminal's foreground process group, a shell's job is the process it started
//! that isn't itself a shell: the shell's newest child, through nested shells and launchers
//! (`cmd /c` running npm's `.cmd` shim, Git Bash's `bash.exe`), as herdr's process-tree
//! detection finds the agent in a Windows pane.

use std::collections::HashMap;
use std::ffi::OsString;
use std::path::PathBuf;

use parking_lot::Mutex;
use sysinfo::{Pid, ProcessRefreshKind, ProcessesToUpdate, System, UpdateKind};

/// One process of the tree.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ProcessEntry {
    pub pid: u32,
    pub parent: Option<u32>,
    /// Its executable's name, without `.exe`, in lower case.
    pub name: String,
    /// When it started, in seconds since the epoch.
    pub start_time: u64,
}

/// Kept between reads, so each one only opens the processes that started since.
static SYSTEM: Mutex<Option<System>> = Mutex::new(None);

/// Every process running now.
pub(crate) fn process_tree() -> HashMap<u32, ProcessEntry> {
    let mut system = SYSTEM.lock();
    let system = system.get_or_insert_with(System::new);
    system.refresh_processes_specifics(ProcessesToUpdate::All, ProcessRefreshKind::new());
    system
        .processes()
        .iter()
        .map(|(pid, process)| {
            let pid = pid.as_u32();
            let entry = ProcessEntry {
                pid,
                parent: process.parent().map(Pid::as_u32),
                name: executable_name(&process.name().to_string_lossy()),
                start_time: process.start_time(),
            };
            (pid, entry)
        })
        .collect()
}

/// What a process's parameters hold: its command line, split as Windows splits it, its
/// environment and its folder.
#[derive(Clone, Debug, Default)]
pub(crate) struct ProcessDetails {
    pub name: String,
    pub argv: Vec<String>,
    pub environment: Vec<OsString>,
    pub folder: Option<PathBuf>,
}

/// Reads `pid`'s parameters; `None` for a process that's gone or isn't the user's.
pub(crate) fn details(pid: u32, environment: bool) -> Option<ProcessDetails> {
    let mut system = System::new();
    let mut kind = ProcessRefreshKind::new()
        .with_cmd(UpdateKind::Always)
        .with_cwd(UpdateKind::Always);
    if environment {
        kind = kind.with_environ(UpdateKind::Always);
    }
    let pid = Pid::from_u32(pid);
    system.refresh_processes_specifics(ProcessesToUpdate::Some(&[pid]), kind);
    let process = system.process(pid)?;
    Some(ProcessDetails {
        name: executable_name(&process.name().to_string_lossy()),
        argv: process
            .cmd()
            .iter()
            .map(|argument| argument.to_string_lossy().into_owned())
            .collect(),
        environment: process.environ().to_vec(),
        folder: folder(process),
    })
}

fn folder(process: &sysinfo::Process) -> Option<PathBuf> {
    process
        .cwd()
        .filter(|folder| !folder.as_os_str().is_empty())
        .map(PathBuf::from)
}

/// The job in front of a terminal's shell, or the shell itself when it runs none.
#[derive(Clone, Debug)]
pub(crate) struct Foreground {
    pub pid: u32,
    pub folder: Option<PathBuf>,
}

/// What's in front of each of `shells` ([`foreground`]), from one list of the machine's
/// processes and one read of those in front: Windows gives either only by listing them all.
pub(crate) fn foregrounds(shells: &[u32]) -> HashMap<u32, Foreground> {
    if shells.is_empty() {
        return HashMap::new();
    }
    let tree = process_tree();
    let in_front: Vec<(u32, u32)> = shells
        .iter()
        .filter_map(|shell| Some((*shell, foreground(&tree, *shell)?)))
        .collect();
    let pids: Vec<Pid> = in_front
        .iter()
        .map(|(_, pid)| Pid::from_u32(*pid))
        .collect();
    let mut system = System::new();
    system.refresh_processes_specifics(
        ProcessesToUpdate::Some(&pids),
        ProcessRefreshKind::new().with_cwd(UpdateKind::Always),
    );
    in_front
        .into_iter()
        .map(|(shell, pid)| {
            let folder = system.process(Pid::from_u32(pid)).and_then(folder);
            (shell, Foreground { pid, folder })
        })
        .collect()
}

/// The value of `name` in `pid`'s environment. Windows' variable names ignore case.
pub(crate) fn environment_variable(pid: u32, name: &str) -> Option<String> {
    details(pid, true)?
        .environment
        .iter()
        .find_map(|variable| variable_value(&variable.to_string_lossy(), name))
}

/// `NAME=value`'s value when `NAME` is `name` in any case.
pub(crate) fn variable_value(variable: &str, name: &str) -> Option<String> {
    // A name may start with `=` (cmd's per-drive folders, `=C:=C:\`), so the `=` that ends
    // it is looked for after its first character.
    let end = variable.get(1..)?.find('=')? + 1;
    let (key, value) = (&variable[..end], &variable[end + 1..]);
    key.eq_ignore_ascii_case(name).then(|| value.to_string())
}

/// `node.exe`'s `node`, in lower case, as Windows' names compare.
fn executable_name(name: &str) -> String {
    let name = name.to_lowercase();
    name.strip_suffix(".exe")
        .map(str::to_string)
        .unwrap_or(name)
}

/// Programs that start the one the user asked for rather than being it: shells, and the
/// console host that runs beside every console program.
fn is_shell_or_launcher(name: &str) -> bool {
    matches!(
        name,
        "pwsh"
            | "powershell"
            | "cmd"
            | "bash"
            | "sh"
            | "zsh"
            | "fish"
            | "dash"
            | "nu"
            | "wsl"
            | "conhost"
            | "openconsole"
    )
}

fn is_console_host(name: &str) -> bool {
    matches!(name, "conhost" | "openconsole")
}

/// The process in front of the shell `shell`: its newest child, through nested shells and
/// launchers, or the innermost shell itself when it runs nothing.
pub(crate) fn foreground(tree: &HashMap<u32, ProcessEntry>, shell: u32) -> Option<u32> {
    tree.get(&shell)?;
    let mut current = shell;
    // A process's parent id may name a later process that reused it, so no loop runs away.
    for _ in 0..32 {
        let newest = tree
            .values()
            .filter(|entry| {
                entry.parent == Some(current)
                    && entry.pid != current
                    && !is_console_host(&entry.name)
                    && entry.start_time >= tree[&current].start_time
            })
            .max_by_key(|entry| (entry.start_time, entry.pid));
        let Some(child) = newest else {
            return Some(current);
        };
        if !is_shell_or_launcher(&child.name) {
            return Some(child.pid);
        }
        current = child.pid;
    }
    Some(current)
}

/// The job `pid` belongs to, as [`foreground`] would name it: the outermost of its ancestors
/// (itself included) that isn't a shell, below the nearest shell.
pub(crate) fn job_of(tree: &HashMap<u32, ProcessEntry>, pid: u32) -> Option<u32> {
    let mut current = tree.get(&pid)?;
    if is_shell_or_launcher(&current.name) {
        return Some(pid);
    }
    for _ in 0..64 {
        let Some(parent) = current.parent.and_then(|parent| tree.get(&parent)) else {
            return Some(current.pid);
        };
        if is_shell_or_launcher(&parent.name) || parent.start_time > current.start_time {
            return Some(current.pid);
        }
        current = parent;
    }
    Some(current.pid)
}

/// The processes listening on TCP ports on a loopback or wildcard address, by pid, from
/// Windows' own table of them (`netstat -ano`'s).
pub(crate) fn local_tcp_listeners() -> std::io::Result<Vec<(u32, u16)>> {
    use std::net::{Ipv4Addr, Ipv6Addr};
    use windows_sys::Win32::Foundation::{ERROR_INSUFFICIENT_BUFFER, NO_ERROR};
    use windows_sys::Win32::NetworkManagement::IpHelper::{
        GetExtendedTcpTable, MIB_TCP6ROW_OWNER_PID, MIB_TCPROW_OWNER_PID,
        TCP_TABLE_OWNER_PID_LISTENER,
    };
    use windows_sys::Win32::Networking::WinSock::{AF_INET, AF_INET6};

    /// The table for one address family, as the rows' bytes after the count.
    fn table(family: u16) -> std::io::Result<(u32, Vec<u64>)> {
        let mut size = 0u32;
        let mut buffer: Vec<u64> = Vec::new();
        for _ in 0..8 {
            // SAFETY: the buffer holds `size` bytes, or is null with a size of zero to ask.
            let result = unsafe {
                GetExtendedTcpTable(
                    if buffer.is_empty() {
                        std::ptr::null_mut()
                    } else {
                        buffer.as_mut_ptr().cast()
                    },
                    &mut size,
                    0,
                    u32::from(family),
                    TCP_TABLE_OWNER_PID_LISTENER,
                    0,
                )
            };
            match result {
                NO_ERROR => {
                    // SAFETY: a table starts with its row count.
                    let count = unsafe { *buffer.as_ptr().cast::<u32>() };
                    return Ok((count, buffer));
                }
                ERROR_INSUFFICIENT_BUFFER => {
                    // Room for listeners opened meanwhile, in 8-byte units for the rows'
                    // alignment.
                    buffer = vec![0; (size as usize + 1024).div_ceil(8)];
                    size = (buffer.len() * 8) as u32;
                }
                error => return Err(std::io::Error::from_raw_os_error(error as i32)),
            }
        }
        Err(std::io::Error::other("the TCP table kept growing"))
    }

    let port = |raw: u32| u16::from_be(raw as u16);
    let mut listeners = Vec::new();
    let (count, buffer) = table(AF_INET)?;
    // SAFETY: the rows follow the count, `count` of them, within the buffer Windows filled.
    let rows = unsafe {
        std::slice::from_raw_parts(
            buffer
                .as_ptr()
                .cast::<u8>()
                .add(4)
                .cast::<MIB_TCPROW_OWNER_PID>(),
            count as usize,
        )
    };
    for row in rows {
        let address = Ipv4Addr::from(u32::from_be(row.dwLocalAddr));
        if address.is_loopback() || address.is_unspecified() {
            listeners.push((row.dwOwningPid, port(row.dwLocalPort)));
        }
    }
    // A machine without IPv6 has no table for it.
    if let Ok((count, buffer)) = table(AF_INET6) {
        // SAFETY: as above.
        let rows = unsafe {
            std::slice::from_raw_parts(
                buffer
                    .as_ptr()
                    .cast::<u8>()
                    .add(4)
                    .cast::<MIB_TCP6ROW_OWNER_PID>(),
                count as usize,
            )
        };
        for row in rows {
            let address = Ipv6Addr::from(row.ucLocalAddr);
            let local = address.is_loopback()
                || address.is_unspecified()
                || address
                    .to_ipv4_mapped()
                    .is_some_and(|address| address.is_loopback() || address.is_unspecified());
            if local {
                listeners.push((row.dwOwningPid, port(row.dwLocalPort)));
            }
        }
    }
    Ok(listeners)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(pid: u32, parent: u32, name: &str, start_time: u64) -> (u32, ProcessEntry) {
        (
            pid,
            ProcessEntry {
                pid,
                parent: Some(parent),
                name: name.into(),
                start_time,
            },
        )
    }

    #[test]
    fn the_foreground_is_the_first_program_below_the_shells() {
        let tree: HashMap<u32, ProcessEntry> = [
            entry(10, 1, "pwsh", 100),
            entry(11, 10, "conhost", 100),
            // `claude` from npm's shim: cmd /c, then node running Claude.
            entry(20, 10, "cmd", 105),
            entry(21, 20, "node", 106),
            // What Claude runs belongs to its job.
            entry(22, 21, "bash", 107),
            entry(23, 22, "git", 108),
            // An older child, finished with but not yet reaped.
            entry(15, 10, "git", 101),
        ]
        .into_iter()
        .collect();
        assert_eq!(foreground(&tree, 10), Some(21));
        assert_eq!(job_of(&tree, 21), Some(21));
        assert_eq!(job_of(&tree, 23), Some(23));
        assert_eq!(job_of(&tree, 10), Some(10));

        let idle: HashMap<u32, ProcessEntry> =
            [entry(10, 1, "pwsh", 100), entry(11, 10, "conhost", 100)]
                .into_iter()
                .collect();
        assert_eq!(foreground(&idle, 10), Some(10));
        assert_eq!(foreground(&idle, 99), None);
    }

    #[test]
    fn variables_are_matched_in_any_case() {
        assert_eq!(variable_value("Path=C:\\x", "PATH"), Some("C:\\x".into()));
        assert_eq!(
            variable_value("=C:=C:\\work", "=C:"),
            Some("C:\\work".into())
        );
        assert_eq!(variable_value("HOME=x", "HOMEPATH"), None);
    }

    #[test]
    fn this_process_is_read() {
        let pid = std::process::id();
        let tree = process_tree();
        assert!(tree.contains_key(&pid));
        let details = details(pid, true).expect("this process");
        assert!(!details.argv.is_empty());
        assert_eq!(
            environment_variable(pid, "path"),
            std::env::var("PATH").ok()
        );
        assert!(details.folder.is_some());
        assert!(foregrounds(&[pid]).contains_key(&pid));
        assert!(foregrounds(&[]).is_empty());
    }

    #[test]
    fn a_listener_is_found_with_its_pid() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("listening");
        let port = listener.local_addr().expect("its address").port();
        let listeners = local_tcp_listeners().expect("the table");
        assert!(listeners.contains(&(std::process::id(), port)));
    }
}
