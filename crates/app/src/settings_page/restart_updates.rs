//! Update Server and Update All for servers that can't hand off (round topic 8 A in
//! `design/windows/`): updating restarts them, so it asks first, naming what stops on each
//! ("2 running turns and 5 terminals"), then restarts them one machine at a time, each back
//! on its new server before the next. A new server that doesn't start leaves the one before
//! running, and the reason is shown.

use std::time::Duration;

use gpui::{App, AsyncApp, AsyncWindowContext, Context, Entity, PromptLevel, SharedString, Window};
use util::ResultExt as _;

use super::{SettingsPage, SettingsPageEvent};
use crate::confirm_dialog::ConfirmRequest;
use crate::machines::MachineId;
use crate::server_client::{MachineStatus, ServerClient, ServerUpdate};

/// t3code's `HANDOFF_TIMEOUT_MS`: how long a server has to come back.
pub(crate) const BACK_TIMEOUT: Duration = Duration::from_secs(120);
const BACK_POLL_INTERVAL: Duration = Duration::from_millis(500);

/// One machine a restart updates, and what it stops there.
pub(crate) struct RestartStops {
    pub(crate) machine: SharedString,
    pub(crate) turns: usize,
    pub(crate) terminals: usize,
}

impl SettingsPage {
    /// Asks whether to restart these servers to update them, naming what stops on each.
    pub(super) fn confirm_restart_updates(
        &mut self,
        clients: Vec<Entity<ServerClient>>,
        cx: &mut Context<Self>,
    ) {
        if clients.is_empty() {
            return;
        }
        let stops: Vec<RestartStops> = clients
            .iter()
            .map(|client| {
                let client = client.read(cx);
                RestartStops {
                    machine: client.label().clone(),
                    turns: client.running_turns(cx).len(),
                    terminals: client.running_terminals(cx).len(),
                }
            })
            .collect();
        let (title, message) = restart_update_message(&stops);
        let page = cx.weak_entity();
        let request = ConfirmRequest::restart_to_update(title, message, move |window, cx| {
            let clients = clients.clone();
            page.update(cx, |page, cx| page.restart_updates(clients, window, cx))
                .log_err();
        });
        cx.emit(SettingsPageEvent::Confirm(request));
    }

    /// Restarts each server into its update in turn, once the one before is back.
    fn restart_updates(
        &mut self,
        clients: Vec<Entity<ServerClient>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let clients: Vec<_> = clients
            .into_iter()
            .filter(|client| self.updating.insert(client.read(cx).machine()))
            .collect();
        cx.spawn_in(window, async move |this, cx| {
            for client in clients {
                let result = restart_one(&client, cx).await;
                let machine = client.read_with(cx, |client, _| client.machine());
                this.update(cx, |this, _| this.updating.remove(&machine))
                    .ok();
                if let Err(reason) = result {
                    show_failure(&client, reason, cx).await;
                }
            }
        })
        .detach();
    }
}

/// Restarts the server into its update and waits for it to be back.
async fn restart_one(
    client: &Entity<ServerClient>,
    cx: &mut AsyncWindowContext,
) -> Result<(), String> {
    let before = client.read_with(cx, |client, _| client.running_server());
    let update = client.read_with(cx, |client, cx| client.update_server(true, cx));
    match update.await {
        Ok(ServerUpdate::Started) => {}
        Ok(ServerUpdate::TurnsRunning(_) | ServerUpdate::WouldRestart { .. }) => {
            return Err("Its running turns didn't stop.".into());
        }
        Err(error) => return Err(format!("{error:#}")),
    }
    // A machine too old to connect to waits to retry; the new server is there now.
    client.update(cx, |client, _| client.retry());
    wait_until_back(client, before, cx).await
}

/// Waits for the machine's server to be a new one (another process, or version), connected,
/// asking for an update or too new for this app, as t3code waits for the host to come back.
pub(crate) async fn wait_until_back(
    client: &Entity<ServerClient>,
    before: (Option<u32>, Option<String>),
    cx: &mut AsyncApp,
) -> Result<(), String> {
    let mut waited = Duration::ZERO;
    while waited < BACK_TIMEOUT {
        cx.background_executor().timer(BACK_POLL_INTERVAL).await;
        waited += BACK_POLL_INTERVAL;
        let is_back = client.read_with(cx, |client, _| {
            let is_new = matches!(
                client.status(),
                MachineStatus::Online | MachineStatus::NeedsUpdate { .. }
            ) && client.running_server() != before;
            // Another machine's speaks a newer protocol than this app, which is updated after
            // it. This computer's has the app relaunched at once (`updates/catch_up.rs`).
            is_new || (client.machine() != MachineId::Local && client.newer_server().is_some())
        });
        if is_back {
            return Ok(());
        }
    }
    Err("Not back after 2 minutes.".into())
}

/// The new server didn't start, or didn't come back: why, with what runs now.
async fn show_failure(client: &Entity<ServerClient>, reason: String, cx: &mut AsyncWindowContext) {
    let machine = client.read_with(cx, |client, _| client.label().clone());
    let title = format!("Couldn't update the server on {machine}");
    let prompted = cx.update(|window, cx| {
        window.prompt(PromptLevel::Critical, &title, Some(&reason), &["OK"], cx)
    });
    if let Ok(answer) = prompted {
        answer.await.ok();
    }
}

/// "2 running turns and 5 terminals", or `None` when nothing runs.
pub(crate) fn stops_phrase(turns: usize, terminals: usize) -> Option<String> {
    let count = |count: usize, one: &str, many: &str| {
        format!("{count} {}", if count == 1 { one } else { many })
    };
    let stops: Vec<String> = [
        (turns > 0).then(|| count(turns, "running turn", "running turns")),
        (terminals > 0).then(|| count(terminals, "terminal", "terminals")),
    ]
    .into_iter()
    .flatten()
    .collect();
    (!stops.is_empty()).then(|| stops.join(" and "))
}

/// What restarting a machine's server now stops, for the questions that ask first; `None` when
/// nothing would. While the machine isn't connected, what runs there isn't known.
pub(crate) fn restart_stops_message(client: &ServerClient, cx: &App) -> Option<String> {
    if !client.is_online() {
        return Some("Its running turns stop, and its terminals end.".into());
    }
    let turns = client.running_turns(cx).len();
    let stops = stops_phrase(turns, client.running_terminals(cx).len())?;
    let mut message = format!("That stops {stops}.");
    if turns > 0 && client.continues_after_restarts() {
        message.push_str(if turns == 1 {
            " The turn continues where it left off once the server is back."
        } else {
            " Turns continue where they left off once the server is back."
        });
    }
    Some(message)
}

/// The confirmation's title and message for restarting these servers to update them.
pub(crate) fn restart_update_message(stops: &[RestartStops]) -> (String, String) {
    const COMES_BACK: &str = "Turns continue where they left off, agent CLIs in terminals come \
                              back with their sessions, and terminals start fresh.";
    let anything_stops = stops
        .iter()
        .any(|stops| stops.turns > 0 || stops.terminals > 0);
    match stops {
        [one] => {
            let title = format!("Restart the server on {} to update?", one.machine);
            let message = match stops_phrase(one.turns, one.terminals) {
                Some(stopped) => format!(
                    "It can't hand over live, so updating restarts it, which stops {stopped}. \
                     {COMES_BACK}"
                ),
                None => "It can't hand over live, so updating restarts it. Nothing runs there \
                         now."
                    .to_string(),
            };
            (title, message)
        }
        many => {
            let title = format!("Restart {} servers to update?", many.len());
            let each: Vec<String> = many
                .iter()
                .map(|stops| match stops_phrase(stops.turns, stops.terminals) {
                    Some(stopped) => format!("{} stops {stopped}", stops.machine),
                    None => format!("nothing runs on {}", stops.machine),
                })
                .collect();
            let mut message = format!(
                "They can't hand over live, so each restarts in turn: {}.",
                each.join("; ")
            );
            if anything_stops {
                message.push(' ');
                message.push_str(COMES_BACK);
            }
            (title, message)
        }
    }
}
