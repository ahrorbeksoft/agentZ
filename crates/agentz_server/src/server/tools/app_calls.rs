//! The catalog's app calls ([`Event::AppCall`]): what a server can't do itself — the app's
//! settings, the Machines page, Shared, account sync across machines, and catalog tools on
//! other machines ([`AppCall::Remote`]) — the app does, answering [`Request::AppCallResult`].
//!
//! Only the client the call went to may answer it (owner-checked). A call times out — app
//! calls fast, since the app runs them at once, remote calls slower, since they cross a
//! machine — or fails when no app relays, which tells the caller the app keeps the setting.

use std::time::{Duration, Instant};

use agentz_protocol::setup::{AppCall, MachineCall, ToolOrigin};
use agentz_protocol::{Event, ServerMessage, ToolResult};
use collections::HashMap;
use serde_json::Value;

use super::setup::Finish;
use super::{ClientId, Server, failure};

/// A call the app hasn't answered yet.
pub(in crate::server) struct PendingAppCall {
    /// The app it went to; only it answers.
    client: ClientId,
    deadline: Instant,
    /// The timeout's message, which fits what was asked.
    timeout: String,
    finish: Finish,
}

/// The calls the app owes answers to.
pub(in crate::server) struct AppCalls {
    pending: HashMap<u64, PendingAppCall>,
    next_id: u64,
    /// The app answers its own calls fast; a remote call crosses another machine.
    app_wait: Duration,
    remote_wait: Duration,
}

impl Default for AppCalls {
    fn default() -> Self {
        Self {
            pending: HashMap::default(),
            next_id: 1,
            app_wait: APP_CALL_WAIT,
            remote_wait: REMOTE_CALL_WAIT,
        }
    }
}

const APP_CALL_WAIT: Duration = Duration::from_secs(10);
const REMOTE_CALL_WAIT: Duration = Duration::from_secs(60);

/// The answer when no app relays or the app stops answering.
pub(in crate::server) const NO_APP: &str =
    "agentZ isn't open on any of your devices; this setting is kept by the app.";

impl Server {
    /// Sends `call` to the latest app client, its answer going to `finish` — or fails it at
    /// once when no app relays.
    pub(in crate::server) fn send_app_call(
        &mut self,
        call: AppCall,
        from: ToolOrigin,
        finish: Finish,
    ) {
        // Only an app answers app calls; a peers list from another kind isn't a relay.
        let Some(client) = self
            .relays
            .latest_client()
            .filter(|client| self.client_is_app(*client))
        else {
            finish(self, Err(failure("machine_unavailable", NO_APP)));
            return;
        };
        // What waits for another machine: its login stored, its server updated.
        let reaches_out = matches!(
            call,
            AppCall::Remote { .. }
                | AppCall::Sync(_)
                | AppCall::Machine(
                    MachineCall::KeepRunning { .. }
                        | MachineCall::UpdateServer { .. }
                        | MachineCall::UpdateAll
                )
        );
        let timeout = match &call {
            AppCall::Remote { machine, .. } => {
                format!("The call to {machine} went unanswered.")
            }
            _ if reaches_out => "The app is still at it, and didn't say how it went yet.".into(),
            _ => NO_APP.to_string(),
        };
        let call_id = self.app_calls.next_id;
        self.app_calls.next_id += 1;
        let wait = if reaches_out {
            self.app_calls.remote_wait
        } else {
            self.app_calls.app_wait
        };
        let deadline = Instant::now() + wait;
        self.app_calls.pending.insert(
            call_id,
            PendingAppCall {
                client,
                deadline,
                timeout,
                finish,
            },
        );
        self.wake_at(deadline);
        self.send(
            client,
            ServerMessage::Event(Event::AppCall {
                call_id,
                call,
                from,
            }),
        );
    }

    /// The app's [`Request::AppCallResult`]: only the client the call went to answers it; a
    /// stranger's or a stale id's is ignored.
    pub(in crate::server) fn finish_app_call(
        &mut self,
        client: ClientId,
        call_id: u64,
        result: ToolResult,
    ) {
        let Some(pending) = self.app_calls.pending.get(&call_id) else {
            return;
        };
        if pending.client != client {
            log::warn!("an app call was answered by a client it didn't go to");
            return;
        }
        let Some(pending) = self.app_calls.pending.remove(&call_id) else {
            return;
        };
        let result = if result.is_error {
            Err(failure(
                "orchestration_error",
                result
                    .value
                    .get("message")
                    .and_then(Value::as_str)
                    .map(String::from)
                    .unwrap_or_else(|| "the call failed".to_string()),
            ))
        } else {
            Ok(result.value)
        };
        (pending.finish)(self, result);
    }

    /// App calls past their deadline fail with the message their kind keeps.
    pub(in crate::server) fn check_app_calls(&mut self) {
        let now = Instant::now();
        let timed_out: Vec<u64> = self
            .app_calls
            .pending
            .iter()
            .filter(|(_, pending)| now >= pending.deadline)
            .map(|(call_id, _)| *call_id)
            .collect();
        for call_id in timed_out {
            let Some(pending) = self.app_calls.pending.remove(&call_id) else {
                continue;
            };
            (pending.finish)(
                self,
                Err(failure("machine_unavailable", pending.timeout.clone())),
            );
        }
    }

    /// The client went away: the calls it owed answers to fail.
    pub(in crate::server) fn app_calls_client_gone(&mut self, client: ClientId) {
        let gone: Vec<u64> = self
            .app_calls
            .pending
            .iter()
            .filter(|(_, pending)| pending.client == client)
            .map(|(call_id, _)| *call_id)
            .collect();
        for call_id in gone {
            let Some(pending) = self.app_calls.pending.remove(&call_id) else {
                continue;
            };
            (pending.finish)(self, Err(failure("machine_unavailable", NO_APP)));
        }
    }

    /// The test hook [`setup::SetupState`] mirrors.
    #[cfg(test)]
    pub(crate) fn set_app_call_times(&mut self, app_wait: Duration, remote_wait: Duration) {
        self.app_calls.app_wait = app_wait;
        self.app_calls.remote_wait = remote_wait;
    }
}
