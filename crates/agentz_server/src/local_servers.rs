//! The local servers threads started, as t3code's port discovery finds them
//! (`apps/server/src/preview/PortScanner.ts`): the processes listening on a loopback or
//! wildcard TCP port whose environment names a thread of this server, as every agent and
//! terminal the server starts has it (`AGENTZ_THREAD_ID`, with `AGENTZ_SOCKET` naming this
//! server) and what they start inherits it. On macOS `lsof` lists the listeners and `ps -E`
//! their environments; on Linux, `/proc` has both; on Windows, its TCP table and each
//! process's parameters ([`crate::windows_processes`]). An agent or a terminal's shell itself, the
//! server's own child, isn't a server, nor is the server.
//!
//! Stopping one signals its process group, the job its shell or agent tool started, unless the
//! group holds the server, an ancestor of it, or one of its children (an agent or a terminal's
//! shell): then only the process (t3code's `stoppableProcessGroup`, which refuses there).

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::time::{Duration, Instant};

use anyhow::{Context as _, Result, bail};
use projects::{LocalServer, ThreadId};

/// How long a stopped server has to end before it's killed (t3code's `STOP_GRACE_MS`).
const STOP_GRACE: Duration = Duration::from_secs(3);

/// A process listening on a local port.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Listener {
    pid: u32,
    port: u16,
}

/// What a process's environment says of it.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Owner {
    parent: u32,
    thread: Option<ThreadId>,
}

/// The servers listening now, by the thread that started them.
pub(crate) async fn scan(
    server_pid: u32,
    agents: HashSet<u32>,
    socket: String,
) -> Result<BTreeMap<ThreadId, Vec<LocalServer>>> {
    let (listeners, owners) = read_listeners(&socket).await?;
    Ok(by_thread(listeners, &owners, server_pid, &agents))
}

fn by_thread(
    listeners: Vec<Listener>,
    owners: &HashMap<u32, Owner>,
    server_pid: u32,
    agents: &HashSet<u32>,
) -> BTreeMap<ThreadId, Vec<LocalServer>> {
    let mut servers: BTreeMap<ThreadId, BTreeSet<LocalServer>> = BTreeMap::new();
    for listener in listeners {
        let Some(thread) = started_by(listener.pid, owners, server_pid, agents) else {
            continue;
        };
        let entry = servers.entry(thread).or_default();
        // A server listening on IPv4 and IPv6 is one.
        if entry.iter().any(|server| server.port == listener.port) {
            continue;
        }
        entry.insert(LocalServer {
            port: listener.port,
            pid: listener.pid,
        });
    }
    servers
        .into_iter()
        .map(|(thread, servers)| (thread, servers.into_iter().collect()))
        .collect()
}

/// The thread that started the listening process `pid` as a server.
fn started_by(
    pid: u32,
    owners: &HashMap<u32, Owner>,
    server_pid: u32,
    agents: &HashSet<u32>,
) -> Option<ThreadId> {
    let owner = owners.get(&pid)?;
    let is_agentz = pid == server_pid || owner.parent == server_pid || agents.contains(&pid);
    owner.thread.filter(|_| !is_agentz)
}

/// Stops the server `pid`, if it's still one a thread started: an app's list can be older than
/// the process, whose number another program may have by now.
pub(crate) async fn stop(
    pid: u32,
    server_pid: u32,
    agents: HashSet<u32>,
    socket: String,
) -> Result<()> {
    let (listeners, owners) = read_listeners(&socket).await?;
    let is_server = listeners.iter().any(|listener| listener.pid == pid)
        && started_by(pid, &owners, server_pid, &agents).is_some();
    if !is_server {
        bail!("This server is no longer running.");
    }
    end(pid, server_pid).await
}

#[cfg(target_os = "macos")]
async fn read_listeners(socket: &str) -> Result<(Vec<Listener>, HashMap<u32, Owner>)> {
    let output = child_process::output(tokio::process::Command::new("lsof").args([
        "-iTCP",
        "-sTCP:LISTEN",
        "-P",
        "-n",
        "-F",
        "pn",
    ]))
    .await
    .context("running lsof")?;
    // It exits with 1 when nothing listens.
    let listeners = parse_lsof(&String::from_utf8_lossy(&output.stdout));
    if listeners.is_empty() {
        return Ok((listeners, HashMap::new()));
    }
    let pids: BTreeSet<String> = listeners
        .iter()
        .map(|listener| listener.pid.to_string())
        .collect();
    let output = child_process::output(tokio::process::Command::new("ps").args([
        "-E",
        "-ww",
        "-o",
        "pid=,ppid=,command=",
        "-p",
        &pids.into_iter().collect::<Vec<_>>().join(","),
    ]))
    .await
    .context("running ps")?;
    let owners = parse_ps(&String::from_utf8_lossy(&output.stdout), socket);
    Ok((listeners, owners))
}

#[cfg(target_os = "linux")]
async fn read_listeners(socket: &str) -> Result<(Vec<Listener>, HashMap<u32, Owner>)> {
    let socket = socket.to_string();
    tokio::task::spawn_blocking(move || proc_listeners(&socket))
        .await
        .context("reading /proc")?
}

/// `lsof -F pn`'s listeners on a loopback or wildcard address: a `p` line starts each
/// process, and an `n` line each of its sockets.
#[cfg(any(target_os = "macos", test))]
fn parse_lsof(output: &str) -> Vec<Listener> {
    let mut listeners = Vec::new();
    let mut pid = None;
    for line in output.lines() {
        let (field, value) = line.split_at(line.len().min(1));
        match field {
            "p" => pid = value.parse::<u32>().ok(),
            "n" => {
                let Some(pid) = pid else { continue };
                let Some((host, port)) = value.rsplit_once(':') else {
                    continue;
                };
                let Ok(port) = port.parse::<u16>() else {
                    continue;
                };
                if is_local_host(host) {
                    listeners.push(Listener { pid, port });
                }
            }
            _ => {}
        }
    }
    listeners
}

#[cfg(any(target_os = "macos", test))]
fn is_local_host(host: &str) -> bool {
    let host = host.trim_start_matches('[').trim_end_matches(']');
    matches!(host, "*" | "localhost" | "::" | "::1" | "0.0.0.0") || host.starts_with("127.")
}

/// `ps -E -o pid=,ppid=,command=`: each process's parent, and the thread its environment,
/// which macOS appends to the command with spaces, names for this server.
#[cfg(any(target_os = "macos", test))]
fn parse_ps(output: &str, socket: &str) -> HashMap<u32, Owner> {
    output
        .lines()
        .filter_map(|line| {
            let mut words = line.split_whitespace();
            let pid = words.next()?.parse::<u32>().ok()?;
            let parent = words.next()?.parse::<u32>().ok()?;
            // The path can hold spaces, so it's matched whole rather than as a word.
            let ours = line.split(" AGENTZ_SOCKET=").skip(1).any(|rest| {
                rest.strip_prefix(socket)
                    .is_some_and(|after| after.is_empty() || after.starts_with(' '))
            });
            let thread = ours
                .then(|| {
                    line.split_whitespace()
                        .find_map(|word| word.strip_prefix("AGENTZ_THREAD_ID="))
                        .and_then(|id| id.parse::<u64>().ok())
                        .map(ThreadId)
                })
                .flatten();
            Some((pid, Owner { parent, thread }))
        })
        .collect()
}

/// The listeners in `/proc/net/tcp` and `tcp6` owned by processes whose environment names a
/// thread of this server, found by their sockets' inodes among those processes' descriptors.
#[cfg(target_os = "linux")]
fn proc_listeners(socket: &str) -> Result<(Vec<Listener>, HashMap<u32, Owner>)> {
    let mut ports = HashMap::new();
    for table in ["/proc/net/tcp", "/proc/net/tcp6"] {
        // A kernel without IPv6 has no tcp6.
        if let Ok(text) = std::fs::read_to_string(table) {
            ports.extend(parse_proc_net_tcp(&text));
        }
    }
    let mut listeners = Vec::new();
    let mut owners = HashMap::new();
    if ports.is_empty() {
        return Ok((listeners, owners));
    }
    for entry in std::fs::read_dir("/proc").context("listing /proc")? {
        let Ok(entry) = entry else { continue };
        let Some(pid) = entry
            .file_name()
            .to_str()
            .and_then(|name| name.parse::<u32>().ok())
        else {
            continue;
        };
        // Another user's processes can't be read, and aren't ours.
        let Ok(environment) = std::fs::read(format!("/proc/{pid}/environ")) else {
            continue;
        };
        let Some(thread) = environment_thread(&environment, socket) else {
            continue;
        };
        let Ok(descriptors) = std::fs::read_dir(format!("/proc/{pid}/fd")) else {
            continue;
        };
        let mut listens = false;
        for descriptor in descriptors.flatten() {
            let Ok(link) = std::fs::read_link(descriptor.path()) else {
                continue;
            };
            let Some(inode) = link
                .to_str()
                .and_then(|link| link.strip_prefix("socket:["))
                .and_then(|link| link.strip_suffix(']'))
            else {
                continue;
            };
            if let Some(port) = ports.get(inode) {
                listens = true;
                listeners.push(Listener { pid, port: *port });
            }
        }
        if listens {
            let parent = std::fs::read_to_string(format!("/proc/{pid}/stat"))
                .ok()
                .and_then(|stat| stat_parent(&stat))
                .unwrap_or(0);
            owners.insert(
                pid,
                Owner {
                    parent,
                    thread: Some(thread),
                },
            );
        }
    }
    Ok((listeners, owners))
}

/// The thread a NUL-separated environment names, when it's of this server.
#[cfg(any(not(target_os = "macos"), test))]
fn environment_thread(environment: &[u8], socket: &str) -> Option<ThreadId> {
    let mut thread = None;
    let mut ours = false;
    for variable in environment.split(|byte| *byte == 0) {
        let variable = String::from_utf8_lossy(variable);
        if let Some(id) = variable.strip_prefix("AGENTZ_THREAD_ID=") {
            thread = id.parse::<u64>().ok().map(ThreadId);
        } else if let Some(path) = variable.strip_prefix("AGENTZ_SOCKET=") {
            ours = path == socket;
        }
    }
    thread.filter(|_| ours)
}

/// The parent in `/proc/<pid>/stat`, after the command in parentheses, which can hold spaces.
#[cfg(any(target_os = "linux", test))]
fn stat_parent(stat: &str) -> Option<u32> {
    let (_, rest) = stat.rsplit_once(')')?;
    rest.split_whitespace().nth(1)?.parse().ok()
}

/// The listening sockets of `/proc/net/tcp` or `tcp6` on a loopback or wildcard address, by
/// inode: state `0A`, and the address in the kernel's byte order.
#[cfg(any(target_os = "linux", test))]
fn parse_proc_net_tcp(table: &str) -> HashMap<String, u16> {
    table
        .lines()
        .skip(1)
        .filter_map(|line| {
            let fields: Vec<&str> = line.split_whitespace().collect();
            let (address, state, inode) = (fields.get(1)?, fields.get(3)?, fields.get(9)?);
            if *state != "0A" {
                return None;
            }
            let (host, port) = address.split_once(':')?;
            let port = u16::from_str_radix(port, 16).ok()?;
            let local = match host.len() {
                // 127.0.0.0/8, its first byte last; or 0.0.0.0.
                8 => host.ends_with("7F") || host == "00000000",
                // ::, ::1, or IPv4's mapped into IPv6 (::ffff:127.x, ::ffff:0.0.0.0).
                32 => {
                    host == "00000000000000000000000000000000"
                        || host == "00000000000000000000000001000000"
                        || (host.starts_with("0000000000000000FFFF0000")
                            && (host.ends_with("7F") || host.ends_with("00000000")))
                }
                _ => false,
            };
            local.then(|| (inode.to_string(), port))
        })
        .collect()
}

#[cfg(windows)]
async fn read_listeners(socket: &str) -> Result<(Vec<Listener>, HashMap<u32, Owner>)> {
    let socket = socket.to_string();
    tokio::task::spawn_blocking(move || windows_listeners(&socket))
        .await
        .context("reading the listeners")?
}

/// Windows' own table of listeners with their pids, and each listener's environment read from
/// its process parameters ([`crate::windows_processes`]), as Linux reads `/proc`.
#[cfg(windows)]
fn windows_listeners(socket: &str) -> Result<(Vec<Listener>, HashMap<u32, Owner>)> {
    use crate::windows_processes;

    let table = windows_processes::local_tcp_listeners().context("reading the TCP table")?;
    let mut listeners = Vec::new();
    let mut owners = HashMap::new();
    if table.is_empty() {
        return Ok((listeners, owners));
    }
    let tree = windows_processes::process_tree();
    let mut not_ours = HashSet::new();
    for (pid, port) in table {
        if not_ours.contains(&pid) {
            continue;
        }
        if let std::collections::hash_map::Entry::Vacant(owner) = owners.entry(pid) {
            // Another user's processes, and the system's, can't be read, and aren't ours.
            let thread = windows_processes::details(pid, true).and_then(|details| {
                let mut environment = Vec::new();
                for variable in &details.environment {
                    environment.extend_from_slice(variable.to_string_lossy().as_bytes());
                    environment.push(0);
                }
                environment_thread(&environment, socket)
            });
            let Some(thread) = thread else {
                not_ours.insert(pid);
                continue;
            };
            let parent = tree.get(&pid).and_then(|entry| entry.parent).unwrap_or(0);
            owner.insert(Owner {
                parent,
                thread: Some(thread),
            });
        }
        listeners.push(Listener { pid, port });
    }
    Ok((listeners, owners))
}

/// A process: its parent and group.
#[cfg(unix)]
#[derive(Clone, Copy, Debug)]
struct ProcessRow {
    pid: u32,
    parent: u32,
    group: u32,
}

/// Ends the server `pid`: its job, unless that holds agentZ's own processes, then the
/// process alone. It's killed if it hasn't ended after a grace.
#[cfg(unix)]
async fn end(pid: u32, server_pid: u32) -> Result<()> {
    let table = process_table().await?;
    let Some(row) = table.get(&pid) else {
        bail!("This server is no longer running.");
    };
    let target = match stoppable_group(&table, row, server_pid) {
        Some(group) => nix::unistd::Pid::from_raw(-(group as i32)),
        None => nix::unistd::Pid::from_raw(pid as i32),
    };
    signal(target, nix::sys::signal::Signal::SIGTERM)?;
    let deadline = Instant::now() + STOP_GRACE;
    while Instant::now() < deadline {
        tokio::time::sleep(Duration::from_millis(250)).await;
        if !is_running(pid) {
            return Ok(());
        }
    }
    signal(target, nix::sys::signal::Signal::SIGKILL)
}

#[cfg(windows)]
async fn end(pid: u32, _server_pid: u32) -> Result<()> {
    // Asking only reaches programs with a window: a console one, as dev servers are, can
    // only be ended.
    if let Err(error) = taskkill(pid, false).await {
        log::debug!("asking {pid} to close: {error:#}");
        return taskkill(pid, true).await;
    }
    let deadline = Instant::now() + STOP_GRACE;
    while Instant::now() < deadline {
        tokio::time::sleep(Duration::from_millis(250)).await;
        if !windows_process_running(pid).await? {
            return Ok(());
        }
    }
    taskkill(pid, true).await
}

#[cfg(windows)]
async fn taskkill(pid: u32, force: bool) -> Result<()> {
    let mut command = tokio::process::Command::new("taskkill");
    command.args(["/PID", &pid.to_string(), "/T"]);
    if force {
        command.arg("/F");
    }
    let output = child_process::output(&mut command)
        .await
        .context("running taskkill")?;
    let stderr = String::from_utf8_lossy(&output.stderr).to_lowercase();
    if output.status.success() || stderr.contains("not found") {
        Ok(())
    } else {
        bail!("{}", String::from_utf8_lossy(&output.stderr).trim());
    }
}

#[cfg(windows)]
async fn windows_process_running(pid: u32) -> Result<bool> {
    let output = child_process::output(tokio::process::Command::new("tasklist").args([
        "/FI",
        &format!("PID eq {pid}"),
        "/FO",
        "CSV",
        "/NH",
    ]))
    .await
    .context("running tasklist")?;
    Ok(String::from_utf8_lossy(&output.stdout).contains(&format!(",\"{pid}\",")))
}

#[cfg(unix)]
fn signal(target: nix::unistd::Pid, signal: nix::sys::signal::Signal) -> Result<()> {
    match nix::sys::signal::kill(target, signal) {
        Ok(()) | Err(nix::errno::Errno::ESRCH) => Ok(()),
        Err(error) => Err(error).context("signaling the server's processes"),
    }
}

#[cfg(unix)]
fn is_running(pid: u32) -> bool {
    nix::sys::signal::kill(nix::unistd::Pid::from_raw(pid as i32), None).is_ok()
}

#[cfg(unix)]
async fn process_table() -> Result<HashMap<u32, ProcessRow>> {
    let output = child_process::output(tokio::process::Command::new("ps").args([
        "-A",
        "-o",
        "pid=,ppid=,pgid=",
    ]))
    .await
    .context("running ps")?;
    Ok(parse_process_table(&String::from_utf8_lossy(
        &output.stdout,
    )))
}

#[cfg(unix)]
fn parse_process_table(output: &str) -> HashMap<u32, ProcessRow> {
    output
        .lines()
        .filter_map(|line| {
            let mut numbers = line.split_whitespace().map(|word| word.parse::<u32>().ok());
            let (pid, parent, group) = (numbers.next()??, numbers.next()??, numbers.next()??);
            Some((pid, ProcessRow { pid, parent, group }))
        })
        .collect()
}

/// The group stopping `row` signals, unless it holds the server, an ancestor of it, or a child
/// of it (an agent, a terminal's shell).
#[cfg(unix)]
fn stoppable_group(
    table: &HashMap<u32, ProcessRow>,
    row: &ProcessRow,
    server_pid: u32,
) -> Option<u32> {
    if row.group <= 1 {
        return None;
    }
    let mut guarded = BTreeSet::from([server_pid]);
    let mut parent = table.get(&server_pid).map(|row| row.parent);
    while let Some(pid) = parent.filter(|pid| *pid > 1 && !guarded.contains(pid)) {
        guarded.insert(pid);
        parent = table.get(&pid).map(|row| row.parent);
    }
    let shared = table.values().any(|other| {
        other.group == row.group && (guarded.contains(&other.pid) || other.parent == server_pid)
    });
    (!shared).then_some(row.group)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_lsof_listeners_on_local_addresses() {
        let output = "p501\nn*:3000\nn127.0.0.1:9229\np502\nn192.168.1.4:5432\np503\nn[::1]:5173\n";
        assert_eq!(
            parse_lsof(output),
            [
                Listener {
                    pid: 501,
                    port: 3000,
                },
                Listener {
                    pid: 501,
                    port: 9229,
                },
                Listener {
                    pid: 503,
                    port: 5173,
                },
            ]
        );
    }

    #[test]
    fn reads_the_thread_of_this_server_from_ps() {
        let socket = "/Users/me/Library/Application Support/agentZ/server.sock";
        let output = format!(
            "  501   400 node server.js PATH=/bin AGENTZ_SOCKET={socket} AGENTZ_THREAD_ID=42 HOME=/Users/me\n\
             \x20 502   400 node other.js AGENTZ_SOCKET=/tmp/az.1/server.sock AGENTZ_THREAD_ID=7\n\
             \x20 503     1 nginx\n"
        );
        let owners = parse_ps(&output, socket);
        assert_eq!(owners[&501].thread, Some(ThreadId(42)));
        assert_eq!(owners[&501].parent, 400);
        assert_eq!(owners[&502].thread, None, "another server's thread");
        assert_eq!(owners[&503].thread, None);
    }

    #[test]
    fn lists_a_threads_servers_but_not_its_agent() {
        let listeners = vec![
            Listener {
                pid: 10,
                port: 3000,
            },
            Listener {
                pid: 10,
                port: 3000,
            },
            Listener {
                pid: 11,
                port: 8123,
            },
            // An agent taken over from an older server, which launchd adopted.
            Listener {
                pid: 12,
                port: 62094,
            },
        ];
        let owners = HashMap::from([
            (
                10,
                Owner {
                    parent: 50,
                    thread: Some(ThreadId(4)),
                },
            ),
            (
                11,
                Owner {
                    parent: 1000,
                    thread: Some(ThreadId(4)),
                },
            ),
            (
                12,
                Owner {
                    parent: 1,
                    thread: Some(ThreadId(4)),
                },
            ),
        ]);
        let servers = by_thread(listeners, &owners, 1000, &HashSet::from([12]));
        assert_eq!(
            servers,
            BTreeMap::from([(
                ThreadId(4),
                vec![LocalServer {
                    port: 3000,
                    pid: 10,
                }]
            )])
        );
    }

    #[test]
    fn reads_proc_net_tcp_listeners() {
        let table = "  sl  local_address rem_address   st tx_queue rx_queue tr tm->when retrnsmt   uid  timeout inode\n\
            \x20  0: 0100007F:0BB8 00000000:0000 0A 00000000:00000000 00:00000000 00000000  1000        0 12345 1\n\
            \x20  1: 00000000:1F90 00000000:0000 0A 00000000:00000000 00:00000000 00000000  1000        0 12346 1\n\
            \x20  2: 0401A8C0:1538 00000000:0000 0A 00000000:00000000 00:00000000 00000000  1000        0 12347 1\n\
            \x20  3: 0100007F:0BB9 0100007F:D431 01 00000000:00000000 00:00000000 00000000  1000        0 12348 1\n";
        let ports = parse_proc_net_tcp(table);
        assert_eq!(ports.len(), 2);
        assert_eq!(ports["12345"], 3000);
        assert_eq!(ports["12346"], 8080);
    }

    #[test]
    fn reads_the_thread_from_proc_environ() {
        let environment = b"PATH=/bin\0AGENTZ_SOCKET=/s.sock\0AGENTZ_THREAD_ID=9\0";
        assert_eq!(
            environment_thread(environment, "/s.sock"),
            Some(ThreadId(9))
        );
        assert_eq!(environment_thread(environment, "/other.sock"), None);
        assert_eq!(stat_parent("123 (my server) S 77 123 123 0"), Some(77));
    }

    #[cfg(unix)]
    #[test]
    fn stops_a_job_but_never_agentzs_own_group() {
        let table = parse_process_table(
            "  1 0 1\n 900 1 900\n 1000 900 900\n 1100 1000 1100\n 1200 1100 1200\n 1300 1100 1100\n",
        );
        // The server (1000) started a shell (1100); the shell's job (1200) has its own group.
        assert_eq!(stoppable_group(&table, &table[&1200], 1000), Some(1200));
        // A process left in the shell's group would take the shell with it.
        assert_eq!(stoppable_group(&table, &table[&1300], 1000), None);
        // And one in the server's group, the server.
        assert_eq!(stoppable_group(&table, &table[&1000], 1000), None);
    }
}

/// A real server on this machine: found by its thread while it listens, and stopped.
#[cfg(test)]
mod scan_tests {
    use std::time::{Duration, Instant};

    use super::*;

    #[tokio::test(flavor = "multi_thread")]
    async fn finds_and_stops_a_server_a_thread_started() {
        // A server's socket is its own, or another run of this test would count as this one.
        let socket = format!("/tmp/agentz-local-servers-test-{}.sock", std::process::id());
        let python = if cfg!(windows) { "python" } else { "python3" };
        let mut command = tokio::process::Command::new(python);
        command
            .args(["-m", "http.server", "0", "--bind", "127.0.0.1"])
            .env("AGENTZ_SOCKET", &socket)
            .env("AGENTZ_THREAD_ID", "77")
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .kill_on_drop(true);
        #[cfg(unix)]
        command.process_group(0);
        let Ok(mut child) = command.spawn() else {
            return;
        };
        let pid = child.id().expect("a pid");
        // As the agent's own child, which isn't the server, it's found.
        let deadline = Instant::now() + Duration::from_secs(10);
        let server = loop {
            let servers = scan(1, HashSet::new(), socket.clone())
                .await
                .expect("a scan");
            if let Some(found) = servers.get(&ThreadId(77)) {
                break found[0].clone();
            }
            assert!(Instant::now() < deadline, "the server is found");
            tokio::time::sleep(Duration::from_millis(200)).await;
        };
        assert_eq!(server.pid, pid);
        assert!(server.port > 0);
        // Another server's threads aren't this one's.
        let other = scan(1, HashSet::new(), "/tmp/other.sock".to_string())
            .await
            .expect("a scan");
        assert!(!other.contains_key(&ThreadId(77)));
        // Nor its to stop, or an agent's process, or one that's no server at all.
        let own = std::process::id();
        for (pid, agents, socket) in [
            (pid, HashSet::new(), "/tmp/other.sock".to_string()),
            (pid, HashSet::from([pid]), socket.clone()),
            (own, HashSet::new(), socket.clone()),
        ] {
            let refused = stop(pid, 1, agents, socket).await;
            assert!(refused.is_err(), "{refused:?}");
        }
        assert!(child.try_wait().expect("its status").is_none());

        // Reaped as it's stopped: until then it counts as running, for the whole grace.
        let (stopped, status) = tokio::join!(
            stop(pid, 1, HashSet::new(), socket),
            tokio::time::timeout(Duration::from_secs(5), child.wait()),
        );
        stopped.expect("stops");
        let status = status.expect("it ends").expect("its status");
        assert!(!status.success());
    }
}
