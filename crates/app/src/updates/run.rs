//! Running an Update (topics 3 A, 7 A and 10 D, t3code's `useUpdateEverything`): each server
//! in turn, other machines first and this Mac's last, as it goes with the app; then the app
//! restarts into its update. A server with an installed update to move to downloads it
//! itself, the app's copy sent when it can't; one older than the binary installed there hands
//! off to it. Turns that can't be handed over are asked about, as Update Server asks. A server
//! is done once it's back on a new process; download, checksum, install and not-back failures
//! stay on the button's list with Retry, and a failed hand-off asks at once, as today, whether
//! to restart the old server.

// A browser has no copy of a server to send when a machine can't reach its release, so that
// path's helpers go unused there.
#![cfg_attr(
    target_family = "wasm",
    allow(unused_imports, unused_variables, dead_code)
)]

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

#[cfg(not(target_family = "wasm"))]
use agentz_client::ssh::RemotePlatform;
use agentz_protocol::Request;
use agentz_protocol::agents::InstallState;
use agentz_protocol::bare::{BareResponse, UpdateStage, UpdateStep};
use futures::FutureExt as _;
use futures::StreamExt as _;
use futures::channel::mpsc;
use gpui::{
    AnyWindowHandle, AsyncApp, Context, Entity, PromptLevel, SharedString, Task, WeakEntity,
};
use http_client::HttpClient;
use util::ResultExt as _;

use super::plan::{AgentUpdateRow, How, MachineAgentsRow, ServerRow, UpdatePlan};
#[cfg(target_family = "wasm")]
use super::web_check;
use super::{AppUpdate, Updates, UpdatesEvent, install};
use crate::confirm_dialog::ConfirmRequest;
use crate::machines::MachineId;
use crate::server_client::{MachineStatus, ServerClient, ServerUpdate};
#[cfg(not(target_family = "wasm"))]
use crate::server_client::{ServerFallback, release_server_binary};
use crate::settings_page::{RestartStops, handoff_failed_message, restart_update_message};

/// t3code's `HANDOFF_TIMEOUT_MS`: how long a server has to come back after handing off.
pub(super) const HANDOFF_TIMEOUT: Duration = Duration::from_secs(120);
/// How long an agent may show neither an update under way nor its end before it counts as
/// settled at the version it has.
const AGENT_SETTLES_WITHIN: Duration = Duration::from_secs(30);
/// How long an individual agent update on a machine may take before failing.
pub(super) const AGENT_UPDATE_TIMEOUT: Duration = Duration::from_secs(10 * 60);
/// How long a machine may be gone while its agents update. Its server goes on installing
/// through a short drop.
const MACHINE_OFFLINE_TIMEOUT: Duration = Duration::from_secs(30);
const BACK_POLL_INTERVAL: Duration = Duration::from_millis(500);

pub(crate) struct UpdateRun {
    /// The machines' agents, and from `first_server` on the servers.
    pub(crate) rows: Vec<RunRow>,
    first_server: usize,
    /// The app restarts once every server is done.
    pub(crate) restarts_app: bool,
    /// Every server has had its turn; failed ones wait for Retry.
    pub(crate) finished: bool,
    _task: Task<()>,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct RunRow {
    pub(crate) machine: MachineId,
    pub(crate) label: SharedString,
    pub(crate) state: RowState,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum RowState {
    Waiting,
    /// Where it is: "downloading 42%", "handing off".
    Working(SharedString),
    Done,
    Failed(SharedString),
}

/// What asking a server to update came to.
enum Asked {
    /// It handed off; the new server is coming.
    Started,
    TurnsRunning(Vec<String>),
    /// It can't hand off, and restarting would stop these turns and terminals.
    WouldRestart {
        turns: Vec<String>,
        terminals: u32,
    },
    /// It's on that version already.
    Current,
    /// The new server didn't take over, and the old one keeps running.
    HandOffFailed(String),
    Failed(String),
}

impl Updates {
    pub(crate) fn run(&self) -> Option<&UpdateRun> {
        self.run.as_ref()
    }

    pub(crate) fn is_updating(&self) -> bool {
        self.run.as_ref().is_some_and(|run| !run.finished)
    }

    /// What failed and why: the app's own download or install, and each server, for the
    /// button and its list (topic 10 D).
    pub(crate) fn failures(&self) -> Vec<(SharedString, SharedString)> {
        let mut failures = Vec::new();
        if let AppUpdate::Failed { error } = &self.app {
            failures.push(("This app".into(), error.clone().into()));
        }
        if let Some(run) = &self.run {
            failures.extend(run.rows.iter().filter_map(|row| match &row.state {
                RowState::Failed(reason) => Some((row.label.clone(), reason.clone())),
                _ => None,
            }));
        }
        failures
    }

    /// Retry on the button's list: the app's download again, and the Update again for what's
    /// still out of date, the failed servers among it.
    pub(crate) fn retry(&mut self, window: AnyWindowHandle, cx: &mut Context<Self>) {
        if matches!(self.app, AppUpdate::Failed { .. }) {
            self.check(true, cx);
        }
        let failed_servers = self.run.as_ref().is_some_and(|run| {
            run.rows
                .iter()
                .any(|row| matches!(row.state, RowState::Failed(_)))
        });
        if failed_servers {
            self.run = None;
            let plan = UpdatePlan::new(self, cx);
            if plan.can_update() {
                self.start_update(plan, window, cx);
            }
        }
        cx.notify();
    }

    /// Updates agents first (per machine, with per-machine progress), then every server the
    /// plan lists, then restarts the app into its update. On the web, re-checks `/version.json`
    /// before starting so an outdated page never updates a machine.
    pub(crate) fn start_update(
        &mut self,
        plan: UpdatePlan,
        window: AnyWindowHandle,
        cx: &mut Context<Self>,
    ) {
        if self.is_updating() || self.web_reload.is_some() || !plan.can_update() {
            return;
        }
        let mut agents = plan.agents;
        agents.sort_by_key(|row| row.machine == MachineId::Local);
        let mut servers = plan.servers;
        // This Mac's server goes last, with the app.
        servers.sort_by_key(|server| server.machine == MachineId::Local);
        let mut rows: Vec<RunRow> = agents
            .iter()
            .map(|row| RunRow {
                machine: row.machine,
                label: format!("{} · agents", row.label).into(),
                state: RowState::Waiting,
            })
            .collect();
        let first_server = rows.len();
        rows.extend(servers.iter().map(|server| RunRow {
            machine: server.machine,
            label: server.label.clone(),
            state: RowState::Waiting,
        }));
        let restarts_app = plan.app.is_some() && self.ready_version().is_some();
        let fallback = Fallback {
            http_client: self.http_client.clone(),
            own_server: self
                .installed_app
                .as_ref()
                .ok()
                .map(|app| install::server_in(app)),
        };
        let task = cx.spawn(async move |this, cx| {
            #[cfg(target_family = "wasm")]
            if let Some(deployed) = web_check::check_deployed().await {
                this.update(cx, |this, cx| {
                    this.run = None;
                    this.set_web_reload(Some(deployed), cx);
                })
                .ok();
                return;
            }
            let machines = agents
                .into_iter()
                .enumerate()
                .map(|(index, row)| update_machine_agents(this.clone(), index, row, cx.clone()));
            futures::future::join_all(machines).await;
            for (index, server) in servers.into_iter().enumerate() {
                let row_index = first_server + index;
                set_state(&this, row_index, RowState::Working("starting".into()), cx);
                let state = update_server(&this, row_index, server, &fallback, window, cx).await;
                set_state(&this, row_index, state, cx);
            }
            this.update(cx, |this, cx| this.finish(cx)).ok();
        });
        self.run = Some(UpdateRun {
            rows,
            first_server,
            restarts_app,
            finished: false,
            _task: task,
        });
        cx.notify();
    }

    /// Every server has had its turn: with none failed, the app restarts into its update,
    /// whatever became of the agents (one that can't be installed would otherwise keep the app
    /// from its update for good, and is listed again after the restart). Without an update of
    /// the app, the Update is over once nothing failed.
    fn finish(&mut self, cx: &mut Context<Self>) {
        let Some(run) = &mut self.run else { return };
        run.finished = true;
        let is_done = |row: &RunRow| row.state == RowState::Done;
        if run.restarts_app && run.rows.iter().skip(run.first_server).all(is_done) {
            self.restart(cx);
        } else if run.rows.iter().all(is_done) {
            self.run = None;
        }
        cx.notify();
    }
}

fn set_state(this: &WeakEntity<Updates>, index: usize, state: RowState, cx: &mut AsyncApp) {
    this.update(cx, |this, cx| {
        if let Some(row) = this.run.as_mut().and_then(|run| run.rows.get_mut(index)) {
            row.state = state;
            cx.notify();
        }
    })
    .ok();
}

/// Where a server can get the app's copy of its new version when it can't reach the release.
#[derive(Clone)]
struct Fallback {
    http_client: Arc<dyn HttpClient>,
    /// The installed update's own server, for a machine like this one.
    own_server: Option<PathBuf>,
}

#[cfg(not(target_family = "wasm"))]
impl Fallback {
    fn for_version(&self, version: String) -> ServerFallback {
        let this = self.clone();
        Box::new(move |platform| {
            async move {
                let platform =
                    platform.ok_or_else(|| anyhow::anyhow!("the machine didn't say what it is"))?;
                if Some(platform) == RemotePlatform::current()
                    && let Some(own_server) = this.own_server
                {
                    return Ok(own_server);
                }
                release_server_binary(this.http_client, &version, platform).await
            }
            .boxed()
        })
    }
}

async fn update_server(
    this: &WeakEntity<Updates>,
    index: usize,
    server: ServerRow,
    fallback: &Fallback,
    window: AnyWindowHandle,
    cx: &mut AsyncApp,
) -> RowState {
    let client = server.client.clone();
    let before = client.read_with(cx, |client, _| client.running_server());
    // The dialog named what restarting stops, which was the question.
    let mut stop_running_turns = server.restarts;
    loop {
        let asked = match &server.how {
            How::HandOff { executable } => {
                let update = client.read_with(cx, |client, cx| {
                    client.update_server_to(executable.clone(), stop_running_turns, cx)
                });
                match update.await {
                    Ok(ServerUpdate::Started) => Asked::Started,
                    Ok(ServerUpdate::TurnsRunning(threads)) => Asked::TurnsRunning(threads),
                    Ok(ServerUpdate::WouldRestart { turns, terminals }) => {
                        Asked::WouldRestart { turns, terminals }
                    }
                    // A restart's new server didn't start; the one before runs again.
                    Err(error) if server.restarts => Asked::Failed(format!("{error:#}")),
                    Err(error) => Asked::HandOffFailed(format!("{error:#}")),
                }
            }
            How::Download => {
                let (sender, mut steps) = mpsc::unbounded();
                let update = client.read_with(cx, |client, cx| {
                    // A browser has no copy of a server to send when the machine can't reach
                    // the release.
                    #[cfg(target_family = "wasm")]
                    return client.update_server_from_release(
                        server.to.clone(),
                        stop_running_turns,
                        sender,
                        cx,
                    );
                    #[cfg(not(target_family = "wasm"))]
                    client.update_server_from_release(
                        server.to.clone(),
                        stop_running_turns,
                        fallback.for_version(server.to.clone()),
                        sender,
                        cx,
                    )
                });
                while let Some(step) = steps.next().await {
                    set_state(this, index, RowState::Working(step_text(step).into()), cx);
                }
                match update.await {
                    Ok(Ok(BareResponse::HandedOff | BareResponse::Restarting)) => Asked::Started,
                    Ok(Ok(BareResponse::WouldRestart { turns, terminals })) => {
                        Asked::WouldRestart { turns, terminals }
                    }
                    Ok(Ok(BareResponse::AlreadyCurrent(_))) => Asked::Current,
                    Ok(Ok(BareResponse::TurnsRunning(threads))) => Asked::TurnsRunning(threads),
                    Ok(Ok(response)) => Asked::Failed(format!("unexpected response: {response:?}")),
                    Ok(Err(failure)) if failure.stage == UpdateStage::HandOff => {
                        Asked::HandOffFailed(failure.message)
                    }
                    Ok(Err(failure)) => Asked::Failed(failure.message),
                    Err(error) => Asked::Failed(format!("{error:#}")),
                }
            }
        };
        match asked {
            Asked::Started => {
                let step = if server.restarts {
                    "restarting"
                } else {
                    "handing off"
                };
                set_state(this, index, RowState::Working(step.into()), cx);
                // A machine too old to connect to waits to retry; the new server is there now.
                client.update(cx, |client, _| client.retry());
                return wait_until_back(&client, before, cx).await;
            }
            Asked::Current => return RowState::Done,
            Asked::TurnsRunning(threads) if !stop_running_turns => {
                if !confirm_stopping_turns(&threads, window, cx).await {
                    return RowState::Failed("Not updated, so its running turns go on.".into());
                }
                stop_running_turns = true;
            }
            Asked::WouldRestart { turns, terminals } if !stop_running_turns => {
                let stops = RestartStops {
                    machine: server.label.clone(),
                    turns: turns.len(),
                    terminals: usize::try_from(terminals).unwrap_or(usize::MAX),
                };
                if !confirm_restarting(&stops, window, cx).await {
                    return RowState::Failed("Not updated, so what runs there goes on.".into());
                }
                stop_running_turns = true;
            }
            Asked::TurnsRunning(_) | Asked::WouldRestart { .. } => {
                return RowState::Failed("Its running turns didn't stop.".into());
            }
            Asked::HandOffFailed(error) => {
                ask_to_restart(this, &client, error, cx);
                return RowState::Failed("Couldn't hand over to the new server.".into());
            }
            Asked::Failed(reason) => return RowState::Failed(reason.into()),
        }
    }
}

/// A step as the row says it.
fn step_text(step: UpdateStep) -> String {
    match step {
        UpdateStep::Checking => "checking".into(),
        UpdateStep::Downloading {
            received,
            total: Some(total),
        } if total > 0 => format!("downloading {}%", received.saturating_mul(100) / total),
        UpdateStep::Downloading { received, .. } => {
            format!("downloading {} MB", received / (1024 * 1024))
        }
        UpdateStep::Verifying => "verifying".into(),
        UpdateStep::Installing => "installing".into(),
        UpdateStep::HandingOff => "handing off".into(),
        UpdateStep::Restarting => "restarting".into(),
    }
}

/// Update Server's question, for turns that can't be handed over yet.
async fn confirm_stopping_turns(
    threads: &[String],
    window: AnyWindowHandle,
    cx: &mut AsyncApp,
) -> bool {
    let detail = format!(
        "{} will stop: {}. Terminals keep running.",
        if threads.len() == 1 {
            "This thread's turn".to_string()
        } else {
            format!("These {} threads' turns", threads.len())
        },
        threads.join(", ")
    );
    let Ok(answer) = window.update(cx, |_, window, cx| {
        window.prompt(
            PromptLevel::Info,
            "Stop the running turns and update?",
            Some(&detail),
            &["Update", "Cancel"],
            cx,
        )
    }) else {
        return false;
    };
    answer.await == Ok(0)
}

/// Update Server's question for a server that can't hand off, which restarting answers.
async fn confirm_restarting(
    stops: &RestartStops,
    window: AnyWindowHandle,
    cx: &mut AsyncApp,
) -> bool {
    let (title, message) = restart_update_message(std::slice::from_ref(stops));
    let Ok(answer) = window.update(cx, |_, window, cx| {
        window.prompt(
            PromptLevel::Info,
            &title,
            Some(&message),
            &["Restart and Update", "Cancel"],
            cx,
        )
    }) else {
        return false;
    };
    answer.await == Ok(0)
}

/// Today's dialog for a failed hand-off (topic 10 D): the old server keeps its terminals and
/// agents, and restarting it applies the update, stopping what runs there.
fn ask_to_restart(
    this: &WeakEntity<Updates>,
    client: &Entity<ServerClient>,
    error: String,
    cx: &mut AsyncApp,
) {
    this.update(cx, |_, cx| {
        let message = {
            let client = client.read(cx);
            handoff_failed_message(
                client.label(),
                client.server_version(),
                client.running_turns(cx).len(),
                client.running_terminals(cx).len(),
            )
        };
        let client = client.clone();
        let request = ConfirmRequest::restart_after_failed_handoff(message, error, move |_, cx| {
            // The app starts the server again when the connection drops.
            client.read(cx).restart_server(cx);
        });
        cx.emit(UpdatesEvent::HandOffFailed(request));
    })
    .log_err();
}

/// Updates a machine's outdated registry agents, all at once as t3code does (`192328533`),
/// with how many are done as its progress. Running turns keep going on their current agent and
/// switch when idle (`server/agent_updates.rs`).
async fn update_machine_agents(
    this: WeakEntity<Updates>,
    index: usize,
    machine_agents: MachineAgentsRow,
    mut cx: AsyncApp,
) {
    let cx = &mut cx;
    let client = machine_agents.client;
    let agents = machine_agents.agents;
    let requests = client.read_with(cx, |client, _| {
        agents
            .iter()
            .map(|agent| client.request(Request::InstallAgent(agent.id.clone())))
            .collect::<Vec<_>>()
    });
    show_progress(&this, index, &agents, 0, cx);
    let mut outcomes: Vec<Option<Result<(), String>>> = futures::future::join_all(requests)
        .await
        .into_iter()
        .map(|asked| asked.err().map(|error| Err(error.to_string())))
        .collect();
    let mut waited = Duration::ZERO;
    let mut offline = Duration::ZERO;
    let mut seen_updating = vec![false; agents.len()];
    loop {
        let done = outcomes.iter().flatten().count();
        if done == agents.len() {
            break;
        }
        show_progress(&this, index, &agents, done, cx);
        cx.background_executor().timer(BACK_POLL_INTERVAL).await;
        waited += BACK_POLL_INTERVAL;
        let is_online = client.read_with(cx, |client, _| client.is_online());
        offline = if is_online {
            Duration::ZERO
        } else {
            offline + BACK_POLL_INTERVAL
        };
        for ((agent, outcome), seen_updating) in
            agents.iter().zip(&mut outcomes).zip(&mut seen_updating)
        {
            if outcome.is_some() {
                continue;
            }
            let state = client.read_with(cx, |client, cx| {
                client.registry().read(cx).install_state(&agent.id)
            });
            *seen_updating |= matches!(
                state,
                InstallState::Installed {
                    is_updating: true,
                    ..
                }
            );
            *outcome = match state {
                InstallState::Installed {
                    ref version,
                    update_available,
                    is_updating: false,
                    ..
                } if !update_available || *version == agent.to => Some(Ok(())),
                InstallState::Installed {
                    is_updating: false,
                    update_error: Some(error),
                    ..
                }
                | InstallState::Failed(error) => Some(Err(error.to_string())),
                // It ended at another version, as npm picks one where a policy hides the newest.
                InstallState::Installed {
                    ref version,
                    is_updating: false,
                    ..
                } if is_online && (*seen_updating || waited >= AGENT_SETTLES_WITHIN) => {
                    Some(Err(format!("{version} was installed, not {}", agent.to)))
                }
                _ if offline >= MACHINE_OFFLINE_TIMEOUT => {
                    Some(Err("the machine went offline".to_string()))
                }
                _ if waited >= AGENT_UPDATE_TIMEOUT => {
                    Some(Err("timed out after 10 minutes".to_string()))
                }
                _ => None,
            };
        }
    }
    let failures: Vec<String> = agents
        .iter()
        .zip(outcomes)
        .filter_map(|(agent, outcome)| Some(format!("{}: {}", agent.name, outcome?.err()?)))
        .collect();
    let state = if failures.is_empty() {
        RowState::Done
    } else {
        RowState::Failed(failures.join("; ").into())
    };
    set_state(&this, index, state, cx);
}

fn show_progress(
    this: &WeakEntity<Updates>,
    index: usize,
    agents: &[AgentUpdateRow],
    done: usize,
    cx: &mut AsyncApp,
) {
    let step = match agents {
        [agent] => format!("updating {}", agent.name),
        _ => format!("updating {} agents ({done}/{})", agents.len(), agents.len()),
    };
    set_state(this, index, RowState::Working(step.into()), cx);
}

/// Waits for the machine's server to be a new one (another process, or version), connected
/// or asking for an update, as t3code waits for the host to come back.
async fn wait_until_back(
    client: &Entity<ServerClient>,
    before: (Option<u32>, Option<String>),
    cx: &mut AsyncApp,
) -> RowState {
    let mut waited = Duration::ZERO;
    while waited < HANDOFF_TIMEOUT {
        cx.background_executor().timer(BACK_POLL_INTERVAL).await;
        waited += BACK_POLL_INTERVAL;
        let is_back = client.read_with(cx, |client, _| {
            matches!(
                client.status(),
                MachineStatus::Online | MachineStatus::NeedsUpdate { .. }
            ) && client.running_server() != before
        });
        if is_back {
            return RowState::Done;
        }
    }
    RowState::Failed("Not back after 2 minutes.".into())
}
