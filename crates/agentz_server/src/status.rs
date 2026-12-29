//! `agentz-server status` (herdr's `herdr status`, t3code's `t3 service status`): whether the
//! server runs, since when, its version and binary, what runs in it, the boot service and the
//! log, read without starting anything, then each problem by name with the command that fixes
//! it. Exits 0 when it runs with no problems, 1 when it isn't running, 2 when it runs with
//! problems.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use agentz_protocol::server_status::{ConnectedClient, Problem, ServerStatus, ServiceStatus};
use agentz_protocol::{ClientKind, Request, Response, ServerWelcome};
use agentz_server::service::{self, ServiceDefinition};
use anyhow::{Context as _, Result};
use serde::Serialize;

use crate::server_requests::{NotAnswering, connect_cli, end_process_command, request_once};
use crate::service_commands::{describe, print_problems};

/// `--json`'s object.
#[derive(Serialize)]
struct Status {
    running: bool,
    pid: Option<u32>,
    version: Option<String>,
    /// When the server started, in RFC 3339.
    up_since: Option<String>,
    /// The binary the server runs, or this one while none runs.
    binary: PathBuf,
    /// The version of that binary on disk now.
    installed_version: Option<String>,
    work: Option<Work>,
    clients: Vec<ConnectedClient>,
    service: ServiceStatus,
    log: PathBuf,
    problems: Vec<Problem>,
}

#[derive(Serialize)]
struct Work {
    turns: usize,
    terminals: usize,
    agents: usize,
}

pub(crate) async fn run(json: bool) -> Result<()> {
    let socket = paths::server_socket();
    let definition = ServiceDefinition::current()?;
    let (connected, not_answering) = match connect_cli(&socket).await {
        Ok(connected) => (connected, None),
        Err(error) => (None, error.downcast::<NotAnswering>().ok()),
    };
    let (welcome, server_status) = match connected {
        Some((mut reader, mut writer, welcome)) => {
            let server_status = if welcome.error.is_none() {
                let asked = tokio::time::timeout(
                    agentz_client::LOCAL_WELCOME_TIMEOUT,
                    request_once(&mut reader, &mut writer, Request::ServerStatus),
                );
                match asked.await {
                    Ok(Ok(Some(Ok(Response::ServerStatus(status))))) => Some(status),
                    _ => None,
                }
            } else {
                None
            };
            (Some(welcome), server_status)
        }
        None => (None, None),
    };
    let service_status = service::status(&definition, paths::data_dir()).await;
    let binary = welcome
        .as_ref()
        .and_then(|welcome| welcome.executable.clone())
        .unwrap_or_else(|| definition.program.clone());
    let installed_version = service::binary_version(&binary).await;
    let mut problems = server_problems(
        &socket,
        welcome.as_ref(),
        not_answering.as_ref(),
        &binary,
        installed_version.as_deref(),
    );
    problems.extend(service_status.problems.iter().cloned());
    let status = Status {
        running: welcome.is_some() || not_answering.is_some(),
        pid: match &not_answering {
            Some(not_answering) => not_answering.pid,
            None => welcome.as_ref().map(|welcome| welcome.pid),
        },
        version: welcome
            .as_ref()
            .map(|welcome| welcome.server_version.clone()),
        up_since: server_status
            .as_ref()
            .and_then(|status| started_at(status.started_at))
            .map(|started| started.to_rfc3339()),
        binary,
        installed_version,
        work: server_status.as_ref().map(|status| Work {
            turns: status.turns,
            terminals: status.terminals,
            agents: status.agents,
        }),
        clients: server_status
            .as_ref()
            .map(|status| status.clients.clone())
            .unwrap_or_default(),
        service: service_status,
        log: paths::server_log_file(),
        problems,
    };
    if json {
        let text = serde_json::to_string_pretty(&status).context("encoding the status")?;
        println!("{text}");
    } else {
        print(&status, server_status.as_ref(), &definition);
    }
    let code = match (status.running, status.problems.is_empty()) {
        (true, true) => 0,
        (false, _) => 1,
        (true, false) => 2,
    };
    if code != 0 {
        std::process::exit(code);
    }
    Ok(())
}

fn server_problems(
    socket: &Path,
    welcome: Option<&ServerWelcome>,
    not_answering: Option<&NotAnswering>,
    binary: &Path,
    installed_version: Option<&str>,
) -> Vec<Problem> {
    if let Some(not_answering) = not_answering {
        return vec![Problem {
            name: "not-answering".into(),
            text: format!("{not_answering} Ending it ends its terminals and turns."),
            fix: not_answering.pid.map(end_process_command),
        }];
    }
    let Some(welcome) = welcome else {
        return vec![if socket.exists() {
            Problem {
                name: "socket-stale".into(),
                text: format!(
                    "{} is there, but no server answers on it.",
                    socket.display()
                ),
                fix: Some("agentz-server start".into()),
            }
        } else {
            Problem {
                name: "not-running".into(),
                text: "The server isn't running.".into(),
                fix: Some("agentz-server start".into()),
            }
        }];
    };
    let mut problems = Vec::new();
    if let Some(error) = &welcome.error {
        problems.push(Problem {
            name: "protocol-mismatch".into(),
            text: format!(
                "The running server refuses this binary: {error}. Stopping it ends its \
                 terminals and turns; the next start runs the binary installed now."
            ),
            fix: Some("agentz-server stop".into()),
        });
    } else if binary_changed(welcome, binary) {
        let running = &welcome.server_version;
        let installed = installed_version.unwrap_or("another build");
        problems.push(Problem {
            name: "update-installed".into(),
            text: format!(
                "{} changed since the server started: {installed} is installed, the server \
                 runs {running}.",
                binary.display()
            ),
            fix: Some("agentz-server update".into()),
        });
    }
    problems
}

/// Whether the binary the server runs from was replaced since it started: by its SHA-256 where
/// it was installed with one, else by its modification time.
fn binary_changed(welcome: &ServerWelcome, binary: &Path) -> bool {
    if let Some(build) = &welcome.build {
        let now = std::fs::read_to_string(binary.with_file_name("agentz-server.sha256"))
            .ok()
            .map(|hash| hash.trim().to_string());
        return now.is_some_and(|now| &now != build);
    }
    let Some(started_from) = welcome.binary_modified else {
        return false;
    };
    std::fs::metadata(binary)
        .ok()
        .and_then(|metadata| metadata.modified().ok())
        .and_then(|modified| modified.duration_since(std::time::UNIX_EPOCH).ok())
        .and_then(|modified| u64::try_from(modified.as_millis()).ok())
        .is_some_and(|modified| modified != started_from)
}

fn started_at(milliseconds: u64) -> Option<chrono::DateTime<chrono::Local>> {
    let milliseconds = i64::try_from(milliseconds).ok()?;
    chrono::DateTime::from_timestamp_millis(milliseconds)
        .map(|started| started.with_timezone(&chrono::Local))
}

fn print(status: &Status, server_status: Option<&ServerStatus>, definition: &ServiceDefinition) {
    match (&status.pid, &status.version) {
        (Some(pid), Some(version)) => {
            let since = server_status
                .and_then(|server_status| started_at(server_status.started_at))
                .map(|started| {
                    let elapsed = chrono::Local::now().signed_duration_since(started);
                    format!(
                        ", up since {} ({})",
                        started.format("%Y-%m-%d %H:%M"),
                        duration(elapsed.num_seconds())
                    )
                })
                .unwrap_or_default();
            println!("Server:   running (pid {pid}), {version}{since}");
        }
        (Some(pid), None) => println!("Server:   not answering (pid {pid})"),
        _ if status.running => println!("Server:   not answering"),
        _ => println!("Server:   not running"),
    }
    let installed = status
        .installed_version
        .as_deref()
        .map(|version| format!(" ({version})"))
        .unwrap_or_default();
    println!("Binary:   {}{installed}", status.binary.display());
    if let Some(work) = &status.work {
        println!(
            "Running:  {}, {}, {}",
            count(work.turns, "turn"),
            count(work.terminals, "terminal"),
            count(work.agents, "agent")
        );
    }
    if status.running {
        let clients = status
            .clients
            .iter()
            .map(|client| {
                let kind = match client.kind {
                    ClientKind::App => "app",
                    ClientKind::Cli => "cli",
                    ClientKind::Mcp => "mcp",
                };
                match &client.machine {
                    Some(machine) => format!("{kind} {} on {machine}", client.version),
                    None => format!("{kind} {}", client.version),
                }
            })
            .collect::<Vec<_>>();
        if !clients.is_empty() {
            println!("Clients:  {}", clients.join(", "));
        }
    }
    println!("Service:  {}", describe(&status.service, definition));
    println!("Log:      {}", status.log.display());
    print_problems(&status.problems);
}

fn count(count: usize, noun: &str) -> String {
    if count == 1 {
        format!("1 {noun}")
    } else {
        format!("{count} {noun}s")
    }
}

/// "3d 4h", "2h 5m", "4m" or "12s".
fn duration(seconds: i64) -> String {
    let seconds = seconds.max(0);
    let (days, hours, minutes) = (seconds / 86400, seconds / 3600 % 24, seconds / 60 % 60);
    if days > 0 {
        format!("{days}d {hours}h")
    } else if hours > 0 {
        format!("{hours}h {minutes}m")
    } else if minutes > 0 {
        format!("{minutes}m")
    } else {
        format!("{seconds}s")
    }
}

/// The pid of the server once one answers, within a while.
pub(crate) async fn wait_for_server(socket: &Path) -> Option<u32> {
    let deadline = Instant::now() + crate::START_TIMEOUT + service::launcher::RESTART_DELAY;
    loop {
        if let Some(pid) = service::launcher::answering_pid(socket).await {
            return Some(pid);
        }
        if Instant::now() >= deadline {
            return None;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}
