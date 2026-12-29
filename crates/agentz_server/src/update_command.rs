//! `agentz-server update`: has the running server hand off to the binary installed at its
//! path, or with `--latest [version]` download that release's server itself first (round
//! topic 8 A in `design/updates/`), printing each step. It speaks the bare protocol, so a
//! newer binary can update an older server whatever their protocol versions. A server that
//! can't hand off restarts into the new binary instead, continuing its turns (round topic 8 A
//! in `design/windows/`).

use std::time::{Duration, Instant};

use agentz_client::bare::{BareConnection, BareResult};
use agentz_protocol::ClientKind;
use agentz_protocol::bare::{BareResponse, UpdateFailure, UpdateStage, UpdateStep};
use agentz_server::restart_update::{self, RestartOutcome};
use agentz_server::service;
use anyhow::{Context as _, Result, bail};
use reqwest_client::ReqwestClient;

use crate::VERSION;
use crate::server_requests::server_still_up;

/// How long the new server has to answer once the old one handed off.
const TAKEOVER_TIMEOUT: Duration = Duration::from_secs(10);
/// How many servers in a row an update goes after, each on its way out as it was asked.
const UPDATE_ATTEMPTS: u32 = 5;
/// How long a restart may take to say how it went: the server stopping, the new one starting
/// (30 seconds at most), and when that fails, the one before put back (20) and started (30).
const RESTART_TIMEOUT: Duration = Duration::from_secs(120);

/// `latest` is `Some` with `--latest`, holding the version asked for, if any.
pub(crate) async fn update(stop_running_turns: bool, latest: Option<Option<String>>) -> Result<()> {
    let socket = paths::server_socket();
    let mut went = None;
    for _ in 0..UPDATE_ATTEMPTS {
        let Some(connection) = connect(&socket).await? else {
            if let Some(pid) = went {
                println!(
                    "The server (pid {pid}) was stopping, so it wasn't updated, and none runs \
                     now. `agentz-server start` starts it again."
                );
            } else if latest.is_none() {
                println!("No server is running on {}.", socket.display());
            }
            return match latest {
                Some(version) => install_without_server(version).await,
                None => Ok(()),
            };
        };
        let pid = connection.welcome().pid;
        if update_server(connection, &socket, stop_running_turns, latest.clone()).await?
            == Asked::Answered
        {
            return Ok(());
        }
        // Another may listen on its socket already, which it handed off to or that was
        // started since: that one is asked then.
        let deadline = Instant::now() + service::STOP_TIMEOUT;
        while server_still_up(&socket, pid) {
            if Instant::now() >= deadline {
                bail!("the server (pid {pid}) is stopping, but hasn't exited");
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        went = Some(pid);
    }
    bail!("each server asked was stopping; try again")
}

#[derive(PartialEq)]
enum Asked {
    Answered,
    /// The server was on its way out, so it did nothing.
    Stopping,
}

/// Has the server at the other end update, and says how it went.
async fn update_server(
    mut connection: BareConnection,
    socket: &std::path::Path,
    stop_running_turns: bool,
    latest: Option<Option<String>>,
) -> Result<Asked> {
    let old_pid = connection.welcome().pid;
    let result = match latest {
        Some(version) => {
            let mut printer = StepPrinter::default();
            connection
                .update_to(version, stop_running_turns, &mut |step| printer.print(step))
                .await
        }
        None => connection.hand_off(stop_running_turns).await,
    };
    let result = result.with_context(|| {
        format!(
            "the server (pid {old_pid}) closed the connection before it answered; see {}",
            paths::server_log_file().display()
        )
    })?;
    // Hung up at once: a restarting server can't make its pipe again while a client holds
    // it.
    drop(connection);
    if matches!(&result, Err(failure) if failure.stopping) {
        return Ok(Asked::Stopping);
    }
    match outcome(result, old_pid)? {
        Outcome::Done(message) => println!("{message}"),
        Outcome::HandedOff => wait_for_new_server(socket, old_pid).await?,
        Outcome::Restarting => wait_for_restart(socket, old_pid).await?,
    }
    Ok(Asked::Answered)
}

/// What became of the update the server answered.
enum Outcome {
    /// Nothing to wait for: what to print.
    Done(String),
    /// The new server took over.
    HandedOff,
    /// The server stopped and starts the new binary (round topic 8 A in `design/windows/`).
    Restarting,
}

async fn connect(socket: &std::path::Path) -> Result<Option<BareConnection>> {
    agentz_client::bare::connect_local(socket, ClientKind::Cli, VERSION.to_string()).await
}

/// What became of the update, or why it failed.
fn outcome(result: BareResult, old_pid: u32) -> Result<Outcome> {
    match result {
        Ok(BareResponse::HandedOff) => Ok(Outcome::HandedOff),
        Ok(BareResponse::Restarting) => Ok(Outcome::Restarting),
        Ok(BareResponse::AlreadyCurrent(version)) => Ok(Outcome::Done(format!(
            "The server (pid {old_pid}) already runs agentZ {version}."
        ))),
        Ok(BareResponse::TurnsRunning(threads)) => bail!(
            "the server (pid {old_pid}) wasn't updated: turns that can't be handed over are \
             running in {}. `agentz-server update --stop-running-turns` stops them and updates",
            threads.join(", ")
        ),
        Ok(BareResponse::WouldRestart { turns, terminals }) => bail!(
            "the server (pid {old_pid}) wasn't updated: it can't hand off, so updating restarts \
             it, which stops {}. Turns continue once it's back, agent CLIs in terminals resume \
             their sessions and shells start fresh. `agentz-server update \
             --stop-running-turns` restarts it",
            restart_stops(&turns, terminals)
        ),
        Ok(response) => bail!("unexpected response: {response:?}"),
        Err(failure) if failure.stage == UpdateStage::Restart => bail!(
            "the server (pid {old_pid}) stopped to update, but {}",
            failure.message
        ),
        Err(failure) => Err(failure_message(&failure, Some(old_pid))),
    }
}

/// What a restart stops, in words: "the turns in Fix the build and Tidy up, and 3 terminals".
fn restart_stops(turns: &[String], terminals: u32) -> String {
    let mut stops = Vec::new();
    if !turns.is_empty() {
        let threads = turns.join(", ");
        stops.push(if turns.len() == 1 {
            format!("the turn in {threads}")
        } else {
            format!("the turns in {threads}")
        });
    }
    if terminals > 0 {
        stops.push(format!(
            "{terminals} terminal{}",
            if terminals == 1 { "" } else { "s" }
        ));
    }
    stops.join(" and ")
}

fn failure_message(failure: &UpdateFailure, old_pid: Option<u32>) -> anyhow::Error {
    let what = match failure.stage {
        UpdateStage::Download => "downloading the server failed",
        UpdateStage::Checksum => "the download didn't match the release's checksums",
        UpdateStage::Install => "installing the server failed",
        UpdateStage::HandOff => "handing off failed",
        UpdateStage::Restart => "restarting failed",
    };
    match old_pid {
        Some(pid) => anyhow::anyhow!(
            "{what}, so the server (pid {pid}) keeps running: {}",
            failure.message
        ),
        None => anyhow::anyhow!("{what}: {}", failure.message),
    }
}

/// The new server listens on the same socket; the old one may still accept a connection as it
/// exits.
async fn wait_for_new_server(socket: &std::path::Path, old_pid: u32) -> Result<()> {
    let deadline = Instant::now() + TAKEOVER_TIMEOUT;
    loop {
        if let Some(connection) = connect(socket).await.ok().flatten()
            && connection.welcome().pid != old_pid
        {
            let new_pid = connection.welcome().pid;
            let version = &connection.welcome().server_version;
            println!(
                "Updated the server: pid {old_pid} handed its terminals and agents to pid \
                 {new_pid} ({version})."
            );
            return Ok(());
        }
        if Instant::now() >= deadline {
            bail!(
                "the server (pid {old_pid}) handed off, but the new one doesn't answer; see {}",
                paths::server_log_file().display()
            );
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

/// A restarting server closed the connection before the new one started, so how it went is
/// what it recorded ([`restart_update::read_outcome`]); the new server is then asked who it
/// is.
async fn wait_for_restart(socket: &std::path::Path, old_pid: u32) -> Result<()> {
    let data_dir = paths::data_dir();
    let deadline = Instant::now() + RESTART_TIMEOUT;
    let outcome = loop {
        if let Some(outcome) = restart_update::read_outcome(data_dir, old_pid) {
            break outcome;
        }
        if Instant::now() >= deadline {
            bail!(
                "the server (pid {old_pid}) stopped to update, but hasn't said how restarting \
                 went after {} seconds; see {}",
                RESTART_TIMEOUT.as_secs(),
                paths::server_log_file().display()
            );
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    };
    match outcome {
        RestartOutcome {
            failure: Some(failure),
            ..
        } => bail!("the server (pid {old_pid}) stopped to update, but {failure}"),
        RestartOutcome { pid, .. } => {
            let welcome = connect(socket)
                .await
                .ok()
                .flatten()
                .map(|connection| connection.welcome().clone());
            match welcome {
                Some(welcome) => println!(
                    "Updated the server: pid {old_pid} restarted as pid {} ({}), which \
                     continues its turns.",
                    welcome.pid, welcome.server_version
                ),
                // Stopped since by someone else.
                None => println!(
                    "Updated the server: pid {old_pid} restarted{}, which continues its turns.",
                    pid.map(|pid| format!(" as pid {pid}")).unwrap_or_default()
                ),
            }
            Ok(())
        }
    }
}

/// With no server running, `--latest` installs the release's server over this binary, for
/// the next start.
async fn install_without_server(version: Option<String>) -> Result<()> {
    let executable = crate::own_executable()?;
    let http_client = ReqwestClient::user_agent(&format!("agentZ/{VERSION}"))?;
    let printer = std::sync::Mutex::new(StepPrinter::default());
    let installed = agentz_server::self_update::install_release(
        &http_client,
        &releases::releases_url(),
        VERSION,
        &executable,
        &agentz_server::self_update::MachineApp::installed(paths::data_dir()),
        version.as_deref(),
        &|step| {
            if let Ok(mut printer) = printer.lock() {
                printer.print(step);
            }
        },
    )
    .await
    .map_err(|failure| failure_message(&failure, None))?;
    match installed {
        agentz_server::self_update::Installed::Version(version) => println!(
            "No server is running; installed agentz-server {version} at {}.",
            executable.display()
        ),
        agentz_server::self_update::Installed::AlreadyCurrent(version) => {
            println!("No server is running, and this one is agentZ {version} already.")
        }
    }
    Ok(())
}

/// Prints each step once as it starts, and the download every 25%.
#[derive(Default)]
struct StepPrinter {
    last: Option<UpdateStep>,
    downloaded_quarter: Option<u64>,
}

impl StepPrinter {
    fn print(&mut self, step: UpdateStep) {
        match step {
            UpdateStep::Downloading { received, total } => {
                let quarter = total
                    .filter(|total| *total > 0)
                    .map(|total| received.saturating_mul(4) / total);
                if !matches!(self.last, Some(UpdateStep::Downloading { .. })) {
                    match total {
                        Some(total) => println!("Downloading agentz-server ({} KB)…", total / 1024),
                        None => println!("Downloading agentz-server…"),
                    }
                } else if let Some(quarter) = quarter
                    && self.downloaded_quarter != Some(quarter)
                    && quarter > 0
                {
                    println!("  {}%", quarter * 25);
                }
                self.downloaded_quarter = quarter;
            }
            step if self.last == Some(step) => {}
            UpdateStep::Checking => println!("Reading the release…"),
            UpdateStep::Verifying => println!("Checking it against the release's SHA256SUMS…"),
            UpdateStep::Installing => println!("Installing it over the server's binary…"),
            UpdateStep::HandingOff => println!("Handing the terminals and agents to it…"),
            UpdateStep::Restarting => {
                println!("Restarting into it, since the server can't hand off…")
            }
        }
        self.last = Some(step);
    }
}
