//! `request_secret` (design/secrets), t3code's tool of that name: an agent asks the user for a
//! secret in a private card on its thread, and gets back only the path of an owner-only file
//! holding it ([`crate::secret_files`]), to read inside the command that needs it. A secret
//! the user already pasted goes to a file the same way with `value`, with no card.
//!
//! The card stays until the user answers it or stops the turn that asked, however long that
//! takes; the agent can't shorten it. Its call can't wait as long: agents' MCP clients give up
//! on one after about a minute without an answer (Claude Code's on an HTTP server, which is
//! how its adapter serves it agentZ's tools). So the call waits as a setup card's does
//! ([`Server::card_wait`]), then answers `waiting_for_user`, and once no call waits (that one
//! answered, or the agent gave up on it sooner) the user's answer goes to the agent as a
//! message, with the result the call would have given. A script's call (the CLI outside a
//! thread's agent) waits for as long as the script does, and its card goes with it: there's
//! nobody to tell. No agent can read or answer a card: `agentz_pending_request` lists forms
//! only.
//!
//! [`Server::answer_secret_request`] and [`Server::delete_secret_files`] are the card's side,
//! for the app's requests (and any other build that shows the card). The same card asks for a
//! secret that goes into a setting, with no file (`catalog/asked_secrets.rs`).
//! [`Server::save_message_secret`] saves a secret the user adds to a message themselves
//! (`design/upstream-features`, topic 5 A) to the same kind of file.

use std::collections::BTreeMap;
use std::time::{Duration, SystemTime};

use agentz_protocol::thread::{
    ConnectionStatus, SECRET_NOT_STORED, SECRET_REQUEST_ANSWERED, SECRET_REQUEST_ENDED,
    SECRET_REQUEST_GONE, SecretAnswer, SecretField, SecretRequest, SecretSetting, SecretStatus,
    SecretValue, is_web_address,
};
use agentz_protocol::{ConnectionId, Response};
use anyhow::{Result, anyhow};
use projects::{ThreadCreator, ThreadId};
use serde_json::{Value, json};

use super::{
    Arguments, Caller, Failure, FollowUp, Outcome, PendingToolCall, Server, Step, failure,
    timestamp,
};

/// What a `request_secret` with a card goes on as once the card shows: a wait for its answer.
/// Not a tool agents are offered.
pub(super) const SECRET_WAIT: &str = "request_secret (wait)";

const MAX_LABEL_CHARS: usize = 80;
const MAX_REASON_CHARS: usize = 600;
const MAX_PLACEHOLDER_CHARS: usize = 200;
const MAX_URL_CHARS: usize = 2_048;
pub(super) const MAX_FIELDS: usize = 8;
pub(super) const MAX_VALUE_CHARS: usize = 64 * 1024;
/// How long a script's call waits: longer than anyone takes to answer.
const SCRIPT_WAIT: Duration = Duration::from_secs(7 * 24 * 60 * 60);

/// What the agent reads with each ending (t3code's notes, worded for agentZ: topic 14 A).
const SAVED_NOTE: &str =
    "Read it only inside the command that uses it; never print, copy or move it.";
const DECLINED_NOTE: &str = "The user declined. Don't ask for it in chat or another way; say \
     what's blocked and go on without it.";
const CANCELLED_NOTE: &str = "The card closed as the user stopped the turn. Ask again with a \
     new clientRequestId only if the secret is still needed.";
/// Said while the card goes on without the call.
const WAITING_NOTE: &str = "The card stays open until the user answers it, and agentZ then sends \
     this thread a message with the file, or that they declined. Don't ask again, in chat or \
     another way, and don't wait or poll: go on with work that doesn't need it, or say what \
     you're waiting for and end the turn.";
const DELETED_NOTE: &str = "The user deleted it before it could be used. Ask again with a new \
     clientRequestId only if it is still needed.";
/// The same endings of a card whose values go into a setting (`catalog/asked_secrets.rs`).
const SET_NOTE: &str = "The user typed it and agentZ put it in the setting, with the rest of the \
     change. You don't get the value, and don't need it.";
const SETTING_WAITING_NOTE: &str = "Nothing is changed yet. The card stays open until the user \
     answers it, and agentZ then makes the change and sends this thread a message. Don't call \
     again, ask in chat, wait or poll: go on with work that doesn't need it, or say what you're \
     waiting for and end the turn.";
const SETTING_DECLINED_NOTE: &str = "The user declined, so nothing was changed. Don't ask for it \
     in chat or another way; say what's blocked and go on without it.";
const SETTING_FAILED_NOTE: &str = "agentZ couldn't save the change with what the user typed, and \
     they then declined, so nothing was changed. Check the rest of the call (a custom agent's \
     command has to start) before you ask again.";
const SETTING_CANCELLED_NOTE: &str = "The card closed as the user stopped the turn, so nothing \
     was changed. Call again only if it's still needed.";
const SETTING_GONE_NOTE: &str = "What it was for was added, changed or removed before the user \
     answered, so nothing was changed. Read it again before you call again.";

impl Server {
    pub(super) fn request_secret(&mut self, caller: Caller, arguments: &Arguments) -> Outcome {
        let thread_id = caller
            .thread_id
            .filter(|_| !caller.relayed)
            .ok_or_else(|| {
                failure(
                    "capability_denied",
                    "Only a thread's agent can ask for a secret. From a shell, pass --thread.",
                )
            })?;
        let label = required(arguments, "label", MAX_LABEL_CHARS)?;
        let reason = required(arguments, "reason", MAX_REASON_CHARS)?;
        let url = arguments.string("url", MAX_URL_CHARS)?;
        if url.is_some_and(|url| !is_web_address(url)) {
            return Err(invalid_input("url must be an http or https address."));
        }
        let placeholder = arguments.string("placeholder", MAX_PLACEHOLDER_CHARS)?;
        let fields = fields(arguments)?;
        let value = match arguments.0.get("value") {
            None | Some(Value::Null) => None,
            Some(Value::String(value)) if !value.is_empty() => Some(value.as_str()),
            Some(_) => return Err(invalid_input("value must be a non-empty string.")),
        };
        if value.is_some_and(|value| value.chars().count() > MAX_VALUE_CHARS) {
            return Err(invalid_input("value is too long."));
        }
        let wait = if caller.from_cli {
            SCRIPT_WAIT
        } else {
            self.card_wait()
        };
        let request = SecretRequest {
            id: 0,
            tool_call_id: None,
            label: label.to_string(),
            reason: reason.to_string(),
            url: url.map(str::to_string),
            placeholder: placeholder.map(str::to_string),
            fields,
            status: SecretStatus::Pending,
            asked_at: projects::clock::now(),
            answered_at: None,
            files: Vec::new(),
            setting: None,
        };
        if let Some(value) = value {
            if !request.fields.is_empty() {
                return Err(invalid_input(
                    "fields and value don't go together: a pasted value is one secret.",
                ));
            }
            return self.save_pasted_secret(thread_id, request, value);
        }
        let retry_key = arguments
            .string("clientRequestId", 256)?
            .map(|id| format!("{}:{id}", thread_id.0));
        if let Some(key) = &retry_key
            && let Some(&(retried_thread, id)) = self.secret_calls.get(key)
            && retried_thread == thread_id
        {
            self.ask_again(thread_id, id, request.asked_at);
            return Ok(wait_for(thread_id, id, wait));
        }
        let Some(thread) = self.secret_thread(thread_id) else {
            return Err(not_active());
        };
        // An agent asks in a turn; a script's call has none to see.
        if !caller.from_cli && !thread.is_working() {
            return Err(not_active());
        }
        let id = self.open_secret_card(thread_id, request, !caller.from_cli)?;
        if let Some(key) = retry_key {
            self.secret_calls.insert(key, (thread_id, id));
        }
        Ok(wait_for(thread_id, id, wait))
    }

    /// The card for the request, by its id: a new one, or with `reuses_open` the one that asks
    /// the very same already. An agent asks again when its call failed, and so does one a newer
    /// server got again: the user may be typing in that card, so the call waits on it. Two
    /// secrets may share a label ("Password"), so nothing less than the same ask will do.
    pub(super) fn open_secret_card(
        &mut self,
        thread_id: ThreadId,
        request: SecretRequest,
        reuses_open: bool,
    ) -> Result<u64, Failure> {
        let Some(thread) = self.secret_thread(thread_id) else {
            return Err(not_active());
        };
        let open = thread
            .secret_requests()
            .iter()
            .find(|open| reuses_open && open.is_pending() && open.asks_the_same(&request))
            .map(|open| open.id);
        Ok(match open {
            Some(id) => {
                self.ask_again(thread_id, id, request.asked_at);
                id
            }
            None => thread.add_secret_request(request),
        })
    }

    /// The open card is this turn's now, which closes it if it's stopped.
    fn ask_again(&mut self, thread_id: ThreadId, id: u64, asked_at: SystemTime) {
        if let Some(thread) = self.secret_thread(thread_id) {
            thread.set_secret_request(id, |request| {
                if request.is_pending() {
                    request.asked_at = asked_at;
                }
            });
        }
    }

    /// `value`: a secret the user pasted, written to a file at once, with no card. It's kept
    /// as a saved request, so its row says when its file goes, and archiving deletes it.
    fn save_pasted_secret(
        &mut self,
        thread_id: ThreadId,
        mut request: SecretRequest,
        value: &str,
    ) -> Outcome {
        let now = projects::clock::now();
        // Added first for its id, the files' index naming it; nothing is sent meanwhile.
        request.status = SecretStatus::Cancelled;
        let id = self
            .secret_thread(thread_id)
            .map_or(0, |thread| thread.add_secret_request(request));
        let (files, deleted_at) = self
            .secret_files
            .write(thread_id, id, &[(String::new(), value)], now)
            .map_err(|error| {
                log::error!("saving a pasted secret: {error:#}");
                failure("orchestration_error", SECRET_NOT_STORED)
            })?;
        if let Some(thread) = self.secret_thread(thread_id) {
            let files = files.clone();
            thread.set_secret_request(id, |request| {
                request.status = SecretStatus::Saved { deleted_at };
                request.answered_at = Some(now);
                request.files = files;
            });
        }
        Ok(Step::Done(saved_result(&files, deleted_at)))
    }

    /// A waiting `request_secret`, retried after each change.
    pub(super) fn wait_for_secret(&mut self, arguments: &Arguments, timed_out: bool) -> Outcome {
        let thread_id = arguments
            .thread_id("threadId")?
            .ok_or_else(|| invalid_input("threadId is required."))?;
        let id = arguments
            .number("request")?
            .ok_or_else(|| invalid_input("request is required."))?;
        let Some(thread) = self.secret_thread(thread_id) else {
            return Ok(Step::Done(ended("cancelled", CANCELLED_NOTE)));
        };
        thread.link_secret_tool_calls();
        match thread.secret_request(id) {
            Some(request) if request.is_pending() && !timed_out => Ok(Step::Wait(SCRIPT_WAIT)),
            Some(request) => match (&request.setting, &request.status) {
                // The call made no change, so it didn't succeed.
                (Some(setting), SecretStatus::Declined) => {
                    Err(failure("user_declined", declined_note(setting)))
                }
                (Some(_), SecretStatus::Cancelled) => {
                    Err(failure("orchestration_error", cancelled_note(request)))
                }
                _ => Ok(Step::Done(result_of(request))),
            },
            None => Ok(Step::Done(ended("cancelled", CANCELLED_NOTE))),
        }
    }

    /// A waiting call whose client went: the agent gave up on it, or a script ended. The
    /// agent's card stays, its answer a message then; a script's goes with it.
    pub(super) fn drop_waiting_call(&mut self, call: &PendingToolCall) {
        if call.name == SECRET_WAIT
            && call.caller.from_cli
            && let Some((thread_id, id)) = waiting_request(&call.arguments)
        {
            self.close_secret_requests_where(thread_id, |request| request.id == id);
        }
    }

    /// Answers the calls that wait on a card before this server hands its agents to a newer
    /// one, which a call through the bridge or a script's doesn't cross over to. The cards do,
    /// and are answered there. A call on an agent's ACP connection goes with it: the newer
    /// server gets it again, and an answer now would keep the agent from being handed over.
    #[cfg(unix)]
    pub(in crate::server) fn answer_secret_waits_for_hand_off(&mut self) {
        let clients = &self.clients;
        let (waiting, rest): (Vec<_>, Vec<_>) = std::mem::take(&mut self.pending_tool_calls)
            .into_iter()
            .partition(|call| {
                call.name == SECRET_WAIT
                    && clients
                        .get(&call.client)
                        .is_none_or(|client| !client.is_internal())
            });
        self.pending_tool_calls = rest;
        for call in waiting {
            self.drop_waiting_call(&call);
            let result = waiting_request(&call.arguments)
                .and_then(|(thread_id, id)| self.threads.get(&thread_id)?.secret_request(id))
                .map_or_else(|| ended("cancelled", CANCELLED_NOTE), result_of);
            self.send_tool_result(call.client, call.id, super::tool_result(Ok(result)));
        }
    }

    /// The user (or a parent's agent) stops the thread's turn: the cards it asked for close
    /// with it. One asked for in an earlier turn waits on for its answer.
    pub(in crate::server) fn close_stopped_turns_secrets(&mut self, thread_id: ThreadId) {
        if let Some(started_at) = self
            .threads
            .get(&thread_id)
            .and_then(|thread| thread.turn_started_at())
        {
            self.close_secret_requests_where(thread_id, |request| request.asked_at >= started_at);
        }
    }

    /// Closes the thread's cards: it's archived, or its task was cancelled.
    pub(in crate::server) fn close_secret_requests(&mut self, thread_id: ThreadId) {
        self.close_secret_requests_where(thread_id, |_| true);
    }

    fn close_secret_requests_where(
        &mut self,
        thread_id: ThreadId,
        ends: impl Fn(&SecretRequest) -> bool,
    ) {
        if let Some(thread) = self.threads.get_mut(&thread_id)
            && thread.close_secret_requests(ends)
        {
            self.thread_changed(ConnectionId::Thread(thread_id));
        }
    }

    /// Tells the agent how its request was answered, once no call of its waits for that: into
    /// its turn when it takes messages there, else as its next prompt, as a finished sign-in's
    /// word goes. The result names the file or the setting, never the value.
    pub(super) fn tell_agent_of_secret(&mut self, thread_id: ThreadId, id: u64) {
        let Some(request) = self
            .threads
            .get(&thread_id)
            .and_then(|thread| thread.secret_request(id))
        else {
            return;
        };
        let tool = request
            .setting
            .as_ref()
            .map_or("request_secret", |setting| setting.tool.as_str());
        let text = format!(
            "The user answered your {tool} card \"{}\": {}",
            request.label,
            result_of(request)
        );
        self.follow_ups
            .entry(thread_id)
            .or_default()
            .push_back(FollowUp {
                text,
                from: ThreadCreator::Server,
                task: None,
                question: None,
                mcp_notice: true,
            });
    }

    /// Whether a call still waits to hand over what comes of the request; the agent gets a
    /// message otherwise. One an agent left in a turn that ended may be nobody's any more (the
    /// agent failed), and hearing it twice is better than never.
    pub(super) fn secret_still_asked(&self, thread_id: ThreadId, id: u64) -> bool {
        let is_working = self
            .threads
            .get(&thread_id)
            .is_some_and(|thread| thread.is_working());
        self.pending_tool_calls.iter().any(|call| {
            call.name == SECRET_WAIT
                && (is_working || call.caller.from_cli)
                && self.clients.contains_key(&call.client)
                && waiting_request(&call.arguments) == Some((thread_id, id))
        })
    }

    /// The user's answer from a card whose values go to files, or a decline of any. Its errors
    /// are only the known messages, so none can repeat what was typed.
    pub(in crate::server) fn answer_secret_request(
        &mut self,
        connection: ConnectionId,
        id: u64,
        answer: SecretAnswer,
    ) -> Result<Response> {
        let ConnectionId::Thread(thread_id) = connection else {
            return Err(anyhow!(SECRET_REQUEST_GONE));
        };
        let thread = self
            .threads
            .get(&thread_id)
            .ok_or_else(|| anyhow!(SECRET_REQUEST_GONE))?;
        let agent_failed = matches!(thread.status(), ConnectionStatus::Failed(_));
        let request = thread
            .secret_request(id)
            .cloned()
            .ok_or_else(|| anyhow!(SECRET_REQUEST_GONE))?;
        match request.status {
            SecretStatus::Pending => {}
            SecretStatus::Cancelled => return Err(anyhow!(SECRET_REQUEST_ENDED)),
            _ => return Err(anyhow!(SECRET_REQUEST_ANSWERED)),
        }
        let still_asked = self.secret_still_asked(thread_id, id);
        let set = |server: &mut Server, settle: &dyn Fn(&mut SecretRequest)| {
            if let Some(thread) = server.secret_thread(thread_id) {
                thread.set_secret_request(id, settle);
            }
        };
        let now = projects::clock::now();
        let values = match answer {
            SecretAnswer::Decline => {
                set(self, &|request| {
                    request.status = SecretStatus::Declined;
                    request.answered_at = Some(now);
                });
                if !still_asked {
                    self.tell_agent_of_secret(thread_id, id);
                }
                return Ok(Response::Ok);
            }
            SecretAnswer::Save { values } => values,
        };
        // No file for an agent that isn't there to read it: the card stays, for once the user
        // has started it again.
        if agent_failed && !still_asked {
            return Err(anyhow!(SECRET_REQUEST_ENDED));
        }
        let values = values_for(&request, &values).ok_or_else(|| anyhow!(SECRET_NOT_STORED))?;
        let (files, deleted_at) = self
            .secret_files
            .write(thread_id, id, &values, now)
            .map_err(|error| {
                log::error!("saving a secret: {error:#}");
                anyhow!(SECRET_NOT_STORED)
            })?;
        set(self, &|request| {
            request.status = SecretStatus::Saved { deleted_at };
            request.answered_at = Some(now);
            request.files = files.clone();
        });
        if !still_asked {
            self.tell_agent_of_secret(thread_id, id);
        }
        Ok(Response::Ok)
    }

    /// The answered row's Delete Now: the request's files go at once.
    pub(in crate::server) fn delete_secret_files(&mut self, connection: ConnectionId, id: u64) {
        let ConnectionId::Thread(thread_id) = connection else {
            return;
        };
        self.secret_files
            .delete_where(|file| file.thread_id == thread_id && file.request == id);
        if let Some(thread) = self.secret_thread(thread_id) {
            thread.mark_secret_files_deleted(|request| request.id == id);
        }
    }

    /// A secret the user adds to a message (`design/upstream-features`, topic 5 A): its value
    /// goes to a private file of the thread at once, as a request's answer's does, and only
    /// the file's path comes back, for the message to name. No request asks for it, so its
    /// file is indexed under [`crate::secret_files::MESSAGE_SECRETS`]; it goes when its time
    /// is up or the thread is archived or deleted, as the requests' files do.
    pub(in crate::server) fn save_message_secret(
        &mut self,
        connection: ConnectionId,
        value: &SecretValue,
    ) -> Result<Response> {
        let not_stored = || anyhow!(SECRET_NOT_STORED);
        let ConnectionId::Thread(thread_id) = connection else {
            return Err(not_stored());
        };
        let value = SecretValue::trimmed(value.expose());
        if self.projects.thread(thread_id).is_none()
            || value.is_empty()
            || value.chars().count() > MAX_VALUE_CHARS
        {
            return Err(not_stored());
        }
        let (files, _) = self
            .secret_files
            .write(
                thread_id,
                crate::secret_files::MESSAGE_SECRETS,
                &[(String::new(), value)],
                projects::clock::now(),
            )
            .map_err(|error| {
                log::error!("saving a message's secret: {error:#}");
                not_stored()
            })?;
        let (_, path) = files.into_iter().next().ok_or_else(not_stored)?;
        Ok(Response::SecretFile { path })
    }

    /// Deletes the files whose time is up, at the server's start and every hour.
    pub(in crate::server) fn sweep_secret_files(&mut self) {
        let gone = self.secret_files.sweep(projects::clock::now());
        self.mark_secret_requests_deleted(gone);
    }

    /// Deletes the files of archived and deleted threads, and of their subthreads, and closes
    /// their cards.
    pub(in crate::server) fn delete_secrets_of_gone_threads(&mut self) {
        let projects = &self.projects;
        let is_gone = |mut thread_id: ThreadId| loop {
            let Some(thread) = projects.thread(thread_id) else {
                return true;
            };
            if thread.archived_at.is_some() {
                return true;
            }
            match thread.parent() {
                Some(parent) => thread_id = parent,
                None => return false,
            }
        };
        let gone = self
            .secret_files
            .delete_where(|file| is_gone(file.thread_id));
        let asking: Vec<ThreadId> = self
            .threads
            .iter()
            .filter(|(thread_id, thread)| {
                thread.has_pending_secret_request() && is_gone(**thread_id)
            })
            .map(|(thread_id, _)| *thread_id)
            .collect();
        self.mark_secret_requests_deleted(gone);
        for thread_id in asking {
            self.close_secret_requests(thread_id);
        }
    }

    /// The running thread, marked changed so its subscribers hear of what's done to it.
    pub(super) fn secret_thread(
        &mut self,
        thread_id: ThreadId,
    ) -> Option<&mut agent_thread::AgentThread> {
        let thread = self.threads.get_mut(&thread_id)?;
        self.changed_connections
            .insert(ConnectionId::Thread(thread_id));
        Some(thread)
    }

    fn mark_secret_requests_deleted(&mut self, gone: Vec<(ThreadId, u64)>) {
        for (thread_id, id) in gone {
            if let Some(thread) = self.secret_thread(thread_id) {
                thread.mark_secret_files_deleted(|request| request.id == id);
            }
        }
    }
}

pub(super) fn wait_for(thread_id: ThreadId, id: u64, timeout: Duration) -> Step {
    Step::WaitAs {
        timeout,
        name: SECRET_WAIT,
        arguments: json!({"threadId": thread_id.0, "request": id}),
    }
}

fn waiting_request(arguments: &Value) -> Option<(ThreadId, u64)> {
    Some((
        ThreadId(arguments.get("threadId")?.as_u64()?),
        arguments.get("request")?.as_u64()?,
    ))
}

/// The values the answer gives, by field, if it gives one for each and nothing else.
pub(super) fn values_for<'a>(
    request: &SecretRequest,
    values: &'a BTreeMap<String, agentz_protocol::thread::SecretValue>,
) -> Option<Vec<(String, &'a str)>> {
    let names: Vec<&str> = if request.fields.is_empty() {
        vec![""]
    } else {
        request
            .fields
            .iter()
            .map(|field| field.name.as_str())
            .collect()
    };
    if values.len() != names.len() {
        return None;
    }
    names
        .into_iter()
        .map(|name| {
            let value = values.get(name)?.expose();
            (!value.is_empty()).then(|| (name.to_string(), value))
        })
        .collect()
}

/// What the agent is told of the request as it stands, by its call or in a message.
fn result_of(request: &SecretRequest) -> Value {
    let setting = request.setting.as_ref();
    match &request.status {
        SecretStatus::Pending if setting.is_some() => {
            ended("waiting_for_user", SETTING_WAITING_NOTE)
        }
        SecretStatus::Pending => ended("waiting_for_user", WAITING_NOTE),
        SecretStatus::Saved { deleted_at } => saved_result(&request.files, *deleted_at),
        SecretStatus::Set => set_result(request),
        SecretStatus::Declined => ended("declined", setting.map_or(DECLINED_NOTE, declined_note)),
        SecretStatus::Cancelled => ended("cancelled", cancelled_note(request)),
        SecretStatus::Deleted => ended("deleted", DELETED_NOTE),
    }
}

/// What the setting's own tool answered, with the names of the secrets the user typed.
fn set_result(request: &SecretRequest) -> Value {
    let mut result = request
        .setting
        .as_ref()
        .and_then(|setting| setting.result.clone())
        .filter(Value::is_object)
        .unwrap_or_else(|| json!({}));
    let names: Vec<&str> = request
        .fields
        .iter()
        .map(|field| field.name.as_str())
        .collect();
    result["status"] = json!("saved");
    result["secretsSet"] = json!(names);
    result["note"] = json!(SET_NOTE);
    result
}

fn declined_note(setting: &SecretSetting) -> &'static str {
    if setting.failed {
        SETTING_FAILED_NOTE
    } else {
        SETTING_DECLINED_NOTE
    }
}

fn cancelled_note(request: &SecretRequest) -> &'static str {
    if request.lost_its_setting() {
        SETTING_GONE_NOTE
    } else if request.setting.is_some() {
        SETTING_CANCELLED_NOTE
    } else {
        CANCELLED_NOTE
    }
}

fn saved_result(files: &[(String, std::path::PathBuf)], deleted_at: SystemTime) -> Value {
    let mut result = json!({
        "status": "saved",
        "deletedAt": timestamp(deleted_at),
        "note": SAVED_NOTE,
    });
    match files {
        [(name, path)] if name.is_empty() => result["file"] = json!(path),
        files => {
            result["files"] = files
                .iter()
                .map(|(name, path)| (name.clone(), json!(path)))
                .collect::<serde_json::Map<_, _>>()
                .into()
        }
    }
    result
}

fn ended(status: &str, note: &str) -> Value {
    json!({"status": status, "note": note})
}

fn not_active() -> Failure {
    failure(
        "parent_not_active",
        "Asking for a secret needs a turn in progress.",
    )
}

fn invalid_input(message: impl Into<String>) -> Failure {
    failure("invalid_input", message)
}

fn required<'a>(arguments: &'a Arguments, key: &str, max_chars: usize) -> Result<&'a str, Failure> {
    arguments
        .string(key, max_chars)?
        .ok_or_else(|| invalid_input(format!("{key} is required.")))
}

/// `fields`: 1 to 8 values, each with a unique name the result's `files` are keyed by.
fn fields(arguments: &Arguments) -> Result<Vec<SecretField>, Failure> {
    let Some(values) = arguments.array("fields")? else {
        return Ok(Vec::new());
    };
    if values.is_empty() || values.len() > MAX_FIELDS {
        return Err(invalid_input(format!(
            "fields takes 1 to {MAX_FIELDS} values."
        )));
    }
    let mut fields: Vec<SecretField> = Vec::new();
    for value in values {
        let Value::Object(object) = value else {
            return Err(invalid_input("Each of fields must be an object."));
        };
        let field = Arguments(object);
        let name = required(&field, "name", 32)?;
        let valid_name = name
            .chars()
            .next()
            .is_some_and(|first| first.is_ascii_alphabetic())
            && name
                .chars()
                .all(|character| character.is_ascii_alphanumeric() || character == '_');
        if !valid_name {
            return Err(invalid_input(format!(
                "Field name {name} must start with a letter and hold only letters, digits and _."
            )));
        }
        if fields.iter().any(|field| field.name == name) {
            return Err(invalid_input(format!("Field name {name} is given twice.")));
        }
        fields.push(SecretField {
            name: name.to_string(),
            label: required(&field, "label", MAX_LABEL_CHARS)?.to_string(),
            placeholder: field
                .string("placeholder", MAX_PLACEHOLDER_CHARS)?
                .map(str::to_string),
            secret: field.bool("secret")?.unwrap_or(true),
        });
    }
    Ok(fields)
}

/// The tool's MCP definition. The description is t3code's, tested by its evals, but for the
/// sentence on `waiting_for_user`, which t3code's calls never answer: it raises Claude's and
/// Codex's own MCP timeouts instead.
pub(super) fn definitions() -> Vec<Value> {
    let field = json!({
        "type": "object",
        "properties": {
            "name": {"type": "string", "pattern": "^[A-Za-z][A-Za-z0-9_]{0,31}$"},
            "label": {"type": "string", "maxLength": MAX_LABEL_CHARS},
            "placeholder": {"type": "string", "maxLength": MAX_PLACEHOLDER_CHARS},
            "secret": {"type": "boolean", "description": "false shows the typed value, e.g. an email. Defaults to true."},
        },
        "required": ["name", "label"],
        "additionalProperties": false,
    });
    vec![json!({
        "name": "request_secret",
        "title": "Ask for a secret",
        "description": "Ask the user for secrets in a private card, one value per single-line field; never combine values in one. Open it, don't offer it. Returns `file`: an owner-only file to read only inside the command that uses it, e.g. `adb pair <ip:port> \"$(cat <file>)\"`. Never print, copy or move it. Asked how to give you a secret: call this now. Sign-in or setup page: `url`. The card waits as long as the user needs: `waiting_for_user` means a message brings `file` later, so don't ask again. A secret the user pasted in this thread, for a subthread or a script: `value`. Never from an old thread.",
        "inputSchema": {
            "type": "object",
            "properties": {
                "label": {"type": "string", "maxLength": MAX_LABEL_CHARS, "description": "Card title, such as \"GitHub webhook secret\"."},
                "reason": {"type": "string", "maxLength": MAX_REASON_CHARS, "description": "What it is for and where to get it. A link goes in url."},
                "url": {"type": "string", "maxLength": MAX_URL_CHARS, "description": "Sign-in or setup page for the value. Shown as a button."},
                "placeholder": {"type": "string", "maxLength": MAX_PLACEHOLDER_CHARS},
                "fields": {"type": "array", "items": field, "minItems": 1, "maxItems": MAX_FIELDS, "description": "Values only the user has, in one card, e.g. email + password. Returns files by name."},
                "value": {"type": "string", "description": "Pasted in this thread; no card."},
                "clientRequestId": {"type": "string", "maxLength": 256, "description": "Retry key: a retry with the same key returns the same file."},
            },
            "required": ["label", "reason"],
            "additionalProperties": false,
        },
        "annotations": {"readOnlyHint": false, "destructiveHint": false, "idempotentHint": true},
        // Agents that never load this one ask in chat (t3code's).
        "_meta": {"anthropic/alwaysLoad": true},
    })]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_saved_result_names_its_files() {
        let deleted_at = SystemTime::UNIX_EPOCH;
        let one = saved_result(&[("".into(), "/s/a".into())], deleted_at);
        assert_eq!(one["file"], "/s/a");
        let several = saved_result(
            &[
                ("email".into(), "/s/a".into()),
                ("password".into(), "/s/b".into()),
            ],
            deleted_at,
        );
        assert_eq!(several["files"]["password"], "/s/b");
        assert!(several.get("file").is_none());
    }
}
