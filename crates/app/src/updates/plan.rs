//! What one Update reaches (topic 3 A, t3code's UpdateEverythingDialog): the app, when an
//! update is installed in its place, and each server older than what it moves to, with how it
//! gets there; and the machines it skips, with why. Servers move to the app's new version, or
//! without one to the binary the app installed there (`design/updates/plan.md`).

use std::path::PathBuf;

use agentz_protocol::agents::{AgentId, InstallState};
use gpui::{App, Entity, SharedString};

use super::{AppUpdate, Updates, install};
use crate::app_settings::AppSettingsStore;
use crate::machines::{MachineId, Machines};
use crate::server_client::{MachineStatus, ServerClient, VERSION};
use crate::settings_page::stops_phrase;

#[derive(Clone)]
pub(crate) struct UpdatePlan {
    /// What servers move to: the installed update's version, or this app's.
    pub(crate) version: String,
    /// When running in a browser behind a newer deploy, the page must reload before updating
    /// any machine or agent.
    pub(crate) web_reload: Option<String>,
    pub(crate) app: Option<AppPlan>,
    pub(crate) agents: Vec<MachineAgentsRow>,
    pub(crate) servers: Vec<ServerRow>,
    pub(crate) skipped: Vec<Skipped>,
}

/// One installed registry agent with a newer version available.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct AgentUpdateRow {
    pub(crate) id: AgentId,
    pub(crate) name: SharedString,
    pub(crate) from: SharedString,
    pub(crate) to: SharedString,
}

/// A connected machine's outdated agents, updated ahead of servers in One Update.
#[derive(Clone)]
pub(crate) struct MachineAgentsRow {
    pub(crate) client: Entity<ServerClient>,
    pub(crate) machine: MachineId,
    pub(crate) label: SharedString,
    pub(crate) agents: Vec<AgentUpdateRow>,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum AppPlan {
    /// Installed in place of this app: it restarts once the servers are done.
    Restarts { to: String },
    /// Newer than this app, which doesn't update itself.
    CantUpdate { to: String, reason: String },
}

#[derive(Clone)]
pub(crate) struct ServerRow {
    pub(crate) client: Entity<ServerClient>,
    pub(crate) machine: MachineId,
    pub(crate) label: SharedString,
    pub(crate) from: Option<String>,
    pub(crate) to: String,
    /// This Mac's, moving to the app's update with it.
    pub(crate) with_app: bool,
    /// What the dialog says beside it: that it goes with the app, the turns running, or
    /// what restarting stops.
    pub(crate) note: Option<String>,
    pub(crate) how: How,
    /// It can't hand off, so it restarts, which the dialog asks about (round topic 8 A in
    /// `design/windows/`).
    pub(crate) restarts: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum How {
    /// Hands off to the binary installed there now: for this Mac, the app's own server, or
    /// `executable`, the installed update's.
    HandOff { executable: Option<PathBuf> },
    /// Downloads `to` itself, the app's copy sent when it can't (topic 7 A).
    Download,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Skipped {
    pub(crate) label: SharedString,
    pub(crate) reason: SharedString,
}

impl UpdatePlan {
    /// The machines it updates something on.
    pub(crate) fn machines(&self) -> impl Iterator<Item = MachineId> {
        let servers = self.servers.iter().map(|row| row.machine);
        servers.chain(self.agents.iter().map(|row| row.machine))
    }

    pub(crate) fn new(updates: &Updates, cx: &App) -> Self {
        let ready = updates.ready_version().map(str::to_string);
        // The web app is updated where it's served, so a page of a new version is the update
        // its machines move to.
        #[cfg(target_family = "wasm")]
        let ready = ready.or_else(|| Some(VERSION.to_string()));
        let version = ready.clone().unwrap_or_else(|| VERSION.to_string());
        let app = match &updates.app {
            AppUpdate::Ready { version } => Some(AppPlan::Restarts {
                to: version.clone(),
            }),
            AppUpdate::Available { version, reason } => Some(AppPlan::CantUpdate {
                to: version.clone(),
                reason: reason.clone(),
            }),
            _ => None,
        };
        let installed_server = updates
            .installed_app
            .as_ref()
            .ok()
            .map(|app| install::server_in(app));
        let mut agents = Vec::new();
        let mut servers = Vec::new();
        let mut skipped = Vec::new();
        if let Some(AppPlan::CantUpdate { reason, .. }) = &app {
            skipped.push(Skipped {
                label: "This app".into(),
                reason: reason.clone().into(),
            });
        }
        for client in Machines::global(cx).read(cx).clients() {
            if let Some(machine_agents) = machine_agents_row(client, cx) {
                agents.push(machine_agents);
            }
            let row = server_row(client, ready.as_deref(), installed_server.as_ref(), cx);
            match row {
                Ok(Some(row)) => servers.push(row),
                Ok(None) => {}
                Err(reason) => skipped.push(Skipped {
                    label: client.read(cx).label().clone(),
                    reason: reason.into(),
                }),
            }
        }
        for profile in &AppSettingsStore::global(cx).read(cx).settings().machines {
            if !profile.enabled {
                skipped.push(Skipped {
                    label: profile.display_label().into(),
                    reason: "switched off".into(),
                });
            }
        }
        let web_reload = updates
            .web_reload()
            .map(|deployed| deployed.version.clone());
        Self {
            version,
            web_reload,
            app,
            agents,
            servers,
            skipped,
        }
    }

    /// Whether Update has anything to show.
    pub(crate) fn is_empty(&self) -> bool {
        self.web_reload.is_none()
            && self.app.is_none()
            && self.agents.is_empty()
            && self.servers.is_empty()
    }

    /// Whether Update has anything to do (blocked when the web app must reload first).
    pub(crate) fn can_update(&self) -> bool {
        self.web_reload.is_none()
            && (self.restarts_app() || !self.agents.is_empty() || !self.servers.is_empty())
    }

    /// Total number of outdated agents across all connected machines.
    pub(crate) fn agent_count(&self) -> usize {
        self.agents.iter().map(|row| row.agents.len()).sum()
    }

    pub(crate) fn restarts_app(&self) -> bool {
        matches!(self.app, Some(AppPlan::Restarts { .. }))
    }

    /// What the dialog lists as updating: the app when it restarts, and each server.
    pub(crate) fn row_count(&self) -> usize {
        usize::from(self.restarts_app()) + self.servers.len()
    }
}

/// Installed registry agents with a newer version on `client`, sorted by name.
fn machine_agents_row(client: &Entity<ServerClient>, cx: &App) -> Option<MachineAgentsRow> {
    let server = client.read(cx);
    // A `NeedsUpdate` connection speaks only the bare update protocol, so wait until its server
    // updates and reconnects `Online` before trying to install or update agents there.
    if !matches!(server.status(), MachineStatus::Online) {
        return None;
    }
    let snapshot = server.registry().read(cx);
    let mut agents: Vec<AgentUpdateRow> = snapshot
        .agents
        .iter()
        .filter(|listing| listing.custom_command.is_none())
        .filter_map(|listing| match &listing.install_state {
            InstallState::Installed {
                version,
                update_available: true,
                ..
            } => Some(AgentUpdateRow {
                id: listing.metadata.id.clone(),
                name: listing.metadata.name.clone(),
                from: version.clone(),
                to: listing.metadata.version.clone(),
            }),
            _ => None,
        })
        .collect();
    if agents.is_empty() {
        return None;
    }
    agents.sort_by(|left, right| left.name.cmp(&right.name));
    Some(MachineAgentsRow {
        client: client.clone(),
        machine: server.machine(),
        label: server.label().clone(),
        agents,
    })
}

/// The client's server, when Update moves it: with an installed update, to that version (this
/// Mac's with the app, by handing off to the update's server; another machine's by
/// downloading it itself); without, when it runs older than the binary installed there.
/// `Err` says why it's skipped.
fn server_row(
    client: &Entity<ServerClient>,
    ready: Option<&str>,
    installed_server: Option<&PathBuf>,
    cx: &App,
) -> Result<Option<ServerRow>, String> {
    let server = client.read(cx);
    match server.status() {
        MachineStatus::Online | MachineStatus::NeedsUpdate { .. } => {}
        MachineStatus::Connecting => return Err("connecting".into()),
        MachineStatus::Reconnecting(_) | MachineStatus::Attention { .. } => {
            return Err("offline".into());
        }
    }
    let from = server.server_version().map(str::to_string);
    // A browser runs no server of its own: every machine downloads its update.
    let is_local = server.machine() == MachineId::Local && cfg!(not(target_family = "wasm"));
    let behind_update = ready.filter(|ready| {
        from.as_deref()
            .is_none_or(|from| releases::is_newer(ready, from))
    });
    // A remote server already running a newer release than this app (for instance, updated from
    // the web before this app updated) must never be downgraded or offered a same-version update.
    let already_newer = from
        .as_deref()
        .is_some_and(|from| releases::is_newer(from, VERSION));
    let (to, how) = match behind_update {
        Some(ready) if is_local => (
            ready.to_string(),
            How::HandOff {
                executable: installed_server.cloned(),
            },
        ),
        Some(ready) => (ready.to_string(), How::Download),
        None if server.needs_update() && !already_newer => {
            (VERSION.to_string(), How::HandOff { executable: None })
        }
        None => return Ok(None),
    };
    let turns = server.running_turns(cx).len();
    let with_app = is_local && behind_update.is_some();
    let restarts = server.restarts_to_update();
    let note = if restarts {
        let restart = match stops_phrase(turns, server.running_terminals(cx).len()) {
            Some(stopped) => format!("restarts, stopping {stopped}"),
            None => "restarts".to_string(),
        };
        Some(if with_app {
            format!("server, with the app; {restart}")
        } else {
            restart
        })
    } else if with_app {
        Some("server, with the app".to_string())
    } else {
        match turns {
            0 => None,
            1 => Some("1 turn running".to_string()),
            turns => Some(format!("{turns} turns running")),
        }
    };
    Ok(Some(ServerRow {
        client: client.clone(),
        machine: server.machine(),
        label: server.label().clone(),
        from,
        to,
        with_app,
        note,
        how,
        restarts,
    }))
}
