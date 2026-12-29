//! Update Server on a server that can't hand off: it stops as a restart does, and its binary
//! starts the new one ([`crate::restart_update`]). This side decides which way an update goes,
//! says what a restart would stop, and records the restart for the binary.

use std::path::PathBuf;

use agentz_protocol::{ErrorResponse, Response, ServerMessage};
use anyhow::{Result, ensure};

use super::client_updates::send_to;
use super::{ClientId, Server};
use crate::restart_update::{Restart, RestartAnswer, RestartReply, RestartSlot};

impl Server {
    pub(crate) fn restart_slot(&self) -> RestartSlot {
        self.restart.clone()
    }

    /// Whether the server hands its terminals and agents to the new one live, keeping them
    /// running; otherwise Update Server restarts it.
    pub(crate) fn can_hand_off(&self) -> bool {
        #[cfg(unix)]
        {
            self.listener.is_some()
                && self.agent_control.is_some()
                && !crate::restart_update::hand_off_disabled()
        }
        #[cfg(not(unix))]
        false
    }

    /// Whether an update restarts the server: it can't hand off, and its binary starts the
    /// new one. One run in-process does neither, and fails to hand off.
    pub(crate) fn restarts_to_update(&self) -> bool {
        self.restarts_to_update && !self.can_hand_off()
    }

    /// [`agentz_protocol::Request::HandOff`]: hands off live where it can, else restarts.
    pub(super) fn update_server(
        &mut self,
        client: ClientId,
        id: u64,
        stop_running_turns: bool,
        executable: Option<PathBuf>,
    ) {
        if !self.restarts_to_update() {
            #[cfg(unix)]
            self.hand_off(client, id, stop_running_turns, executable);
            #[cfg(not(unix))]
            self.respond(
                client,
                id,
                Err(anyhow::anyhow!("this server can't hand off or restart")),
            );
            return;
        }
        let Some(outgoing) = self
            .clients
            .get(&client)
            .map(|client| client.outgoing.clone())
        else {
            return;
        };
        // The answer comes once this server has stopped, so it goes on the connection itself.
        self.send_changes();
        self.restart_to_update(
            stop_running_turns,
            executable,
            Box::new(move |answer| {
                let result = match answer {
                    RestartAnswer::WouldRestart { turns, terminals } => {
                        Ok(Response::WouldRestart { turns, terminals })
                    }
                    // The client sees the new server once it's back.
                    RestartAnswer::Restarting => Ok(Response::Ok),
                    RestartAnswer::Failed(message) => Err(ErrorResponse { message }),
                };
                send_to(&outgoing, ServerMessage::Response { id, result });
            }),
        );
    }

    /// What restarting would stop: the threads whose turns run (by title), which the next
    /// server continues, and the terminals that run, whose agent CLIs it resumes and whose
    /// shells it starts fresh.
    pub(crate) fn restart_stops(&self) -> (Vec<String>, u32) {
        let mut turns: Vec<String> = self
            .threads
            .iter()
            // A subagent goes on with the agent that runs it.
            .filter(|(thread_id, thread)| self.has_work(**thread_id) && !thread.runs_in_parent())
            .filter_map(|(thread_id, _)| self.projects.thread(*thread_id))
            .map(|thread| thread.title.to_string())
            .collect();
        turns.extend(self.threads_on_their_way());
        turns.sort();
        let terminals = self
            .terminals
            .running
            .values()
            .filter(|running| running.terminal.exit().is_none())
            .count();
        (turns, u32::try_from(terminals).unwrap_or(u32::MAX))
    }

    /// Writes the threads and their conversations, or says why there's no updating: the new
    /// server reads them from disk, where it would take a thread it doesn't find for deleted,
    /// and show a conversation as it was last written.
    pub(super) fn save_for_the_next_server(&mut self) -> Result<()> {
        self.save_transcripts();
        ensure!(
            self.projects.flush_saves() && self.transcript_saver.flush(),
            "the threads couldn't be saved (is the disk full?)"
        );
        Ok(())
    }

    /// Stops the server to restart it into `executable` (else the binary at its own path),
    /// unless that would stop turns or terminals and `stop_running_turns` isn't set. `reply`
    /// hears once the server has stopped and starts the new one, or why it won't.
    pub(crate) fn restart_to_update(
        &mut self,
        stop_running_turns: bool,
        executable: Option<PathBuf>,
        reply: RestartReply,
    ) {
        if !stop_running_turns {
            let (turns, terminals) = self.restart_stops();
            if !turns.is_empty() || terminals > 0 {
                reply(RestartAnswer::WouldRestart { turns, terminals });
                return;
            }
        }
        if let Err(error) = self.save_for_the_next_server() {
            reply(RestartAnswer::Failed(format!("{error:#}")));
            return;
        }
        let Some(own) = self
            .agent_control
            .as_ref()
            .map(|control| control.executable.clone())
        else {
            reply(RestartAnswer::Failed(
                "this server doesn't know its binary".into(),
            ));
            return;
        };
        let Ok(mut slot) = self.restart.lock() else {
            reply(RestartAnswer::Failed("the server is stopping".into()));
            return;
        };
        if slot.is_some() || self.handing_off {
            reply(RestartAnswer::Failed(
                "the server is already being updated".into(),
            ));
            return;
        }
        let executable = executable.unwrap_or_else(|| own.clone());
        log::info!(
            "restarting into {} to update, since this server can't hand off",
            executable.display()
        );
        *slot = Some(Restart {
            executable,
            own,
            replies: vec![reply],
        });
        // Stopping notes the turns it cuts short, for the next server to continue.
        self.stopping = true;
    }
}
