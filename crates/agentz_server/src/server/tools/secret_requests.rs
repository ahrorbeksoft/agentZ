//! `request_secret` (design/secrets), t3code's tool of that name: an agent asks the user for a
//! secret in a private card on its thread, and gets back only the path of an owner-only file
//! holding it ([`crate::secret_files`]), to read inside the command that needs it. A secret
//! the user already pasted goes to a file the same way with `value`, with no card.
//!
//! The call waits as `agentz_thread_wait` does, retried after every change: it ends once the
//! user saves or declines, the card's time is up, the turn ends (stopped, or a message ended
//! it), or the call itself goes away. The card never outlives the call, the only thing that can
//! hand over the file. No agent can read or answer a card: `agentz_pending_request` lists
//! forms only.
//!
//! [`Server::answer_secret_request`] and [`Server::delete_secret_files`] are the card's side,
//! for the app's requests (and any other build that shows the card).
//! [`Server::save_message_secret`] saves a secret the user adds to a message themselves
//! (`design/upstream-features`, topic 5 A) to the same kind of file.

use std::collections::BTreeMap;
use std::time::{Duration, SystemTime};

use agentz_protocol::thread::{
    SECRET_NOT_STORED, SECRET_REQUEST_ANSWERED, SECRET_REQUEST_ENDED, SECRET_REQUEST_GONE,
    SecretAnswer, SecretField, SecretRequest, SecretStatus, SecretValue, is_web_address,
};
use agentz_protocol::{ConnectionId, Response};
use anyhow::{Result, anyhow};
use projects::ThreadId;
use serde_json::{Value, json};

use super::{Arguments, Caller, Outcome, PendingToolCall, Server, Step, failure, timestamp};

/// What a `request_secret` with a card goes on as once the card shows: a wait for its answer.
/// Not a tool agents are offered.
pub(super) const SECRET_WAIT: &str = "request_secret (wait)";

const MAX_LABEL_CHARS: usize = 80;
const MAX_REASON_CHARS: usize = 600;
const MAX_PLACEHOLDER_CHARS: usize = 200;
const MAX_URL_CHARS: usize = 2_048;
const MAX_FIELDS: usize = 8;
const MAX_VALUE_CHARS: usize = 64 * 1024;
const DEFAULT_TIMEOUT: Duration = Duration::from_secs(10 * 60);
const MIN_TIMEOUT: Duration = Duration::from_secs(1);
const MAX_TIMEOUT: Duration = Duration::from_secs(60 * 60);

/// What the agent reads with each ending (t3code's notes, worded for agentZ: topic 14 A).
const SAVED_NOTE: &str =
    "Read it only inside the command that uses it; never print, copy or move it.";
const DECLINED_NOTE: &str = "The user declined. Don't ask for it in chat or another way; say \
     what's blocked and go on without it.";
const CANCELLED_NOTE: &str = "The card closed as the turn ended. Ask again with a new \
     clientRequestId only if the secret is still needed.";
const TIMED_OUT_NOTE: &str = "No answer in time. Don't ask in chat; ask again with a new \
     clientRequestId only if it is still needed.";
const DELETED_NOTE: &str = "The user deleted it before it could be used. Ask again with a new \
     clientRequestId only if it is still needed.";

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
        let timeout = match arguments.number("timeoutMs")? {
            None => DEFAULT_TIMEOUT,
            Some(milliseconds) => Duration::from_millis(milliseconds),
        };
        if !(MIN_TIMEOUT..=MAX_TIMEOUT).contains(&timeout) {
            return Err(invalid_input("timeoutMs must be from 1000 to 3600000."));
        }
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
            return Ok(wait_for(thread_id, id, caller.from_cli, timeout));
        }
        let Some(thread) = self.secret_thread(thread_id) else {
            return Err(not_active());
        };
        // A card can't outlive the turn that asked; a script's call has none to see.
        if !caller.from_cli && !thread.is_working() {
            return Err(not_active());
        }
        let id = thread.add_secret_request(request);
        if let Some(key) = retry_key {
            self.secret_calls.insert(key, (thread_id, id));
        }
        Ok(wait_for(thread_id, id, caller.from_cli, timeout))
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
        let from_cli = arguments.bool("fromCli")?.unwrap_or(false);
        let Some(thread) = self.secret_thread(thread_id) else {
            return Ok(Step::Done(ended("cancelled", CANCELLED_NOTE)));
        };
        let Some(request) = thread.secret_request(id) else {
            return Ok(Step::Done(ended("cancelled", CANCELLED_NOTE)));
        };
        let (status, name, note) = match &request.status {
            SecretStatus::Pending if !from_cli && !thread.is_working() => {
                (SecretStatus::Cancelled, "cancelled", CANCELLED_NOTE)
            }
            SecretStatus::Pending if timed_out => {
                (SecretStatus::TimedOut, "timed_out", TIMED_OUT_NOTE)
            }
            SecretStatus::Pending => {
                thread.link_secret_tool_calls();
                return Ok(Step::Wait(MAX_TIMEOUT));
            }
            SecretStatus::Saved { deleted_at } => {
                return Ok(Step::Done(saved_result(&request.files, *deleted_at)));
            }
            SecretStatus::Declined => return Ok(Step::Done(ended("declined", DECLINED_NOTE))),
            SecretStatus::Cancelled => {
                return Ok(Step::Done(ended("cancelled", CANCELLED_NOTE)));
            }
            SecretStatus::TimedOut => {
                return Ok(Step::Done(ended("timed_out", TIMED_OUT_NOTE)));
            }
            SecretStatus::Deleted => return Ok(Step::Done(ended("deleted", DELETED_NOTE))),
        };
        thread.set_secret_request(id, |request| request.status = status);
        Ok(Step::Done(ended(name, note)))
    }

    /// A waiting call whose client went (the agent cancelled it, or its bridge died): its card
    /// closes, as nothing else could hand over the file.
    pub(super) fn drop_waiting_call(&mut self, call: &PendingToolCall) {
        if call.name != SECRET_WAIT {
            return;
        }
        if let Some((thread_id, id)) = waiting_request(&call.arguments)
            && let Some(thread) = self.secret_thread(thread_id)
            && thread
                .secret_request(id)
                .is_some_and(SecretRequest::is_pending)
        {
            thread.set_secret_request(id, |request| request.status = SecretStatus::Cancelled);
        }
    }

    /// Closes every card before this server hands its agents to a newer one: the calls that
    /// wait on them don't cross over, so each agent is told to ask again.
    pub(in crate::server) fn cancel_secret_requests_for_hand_off(&mut self) {
        let (waiting, rest): (Vec<_>, Vec<_>) = std::mem::take(&mut self.pending_tool_calls)
            .into_iter()
            .partition(|call| call.name == SECRET_WAIT);
        self.pending_tool_calls = rest;
        for call in waiting {
            self.drop_waiting_call(&call);
            self.send_tool_result(
                call.client,
                call.id,
                super::tool_result(Ok(ended("cancelled", CANCELLED_NOTE))),
            );
        }
    }

    /// The user's answer from a card. Its errors are only the known messages, so none can
    /// repeat what was typed.
    pub(in crate::server) fn answer_secret_request(
        &mut self,
        connection: ConnectionId,
        id: u64,
        answer: SecretAnswer,
    ) -> Result<Response> {
        let ConnectionId::Thread(thread_id) = connection else {
            return Err(anyhow!(SECRET_REQUEST_GONE));
        };
        let request = self
            .threads
            .get(&thread_id)
            .and_then(|thread| thread.secret_request(id))
            .cloned()
            .ok_or_else(|| anyhow!(SECRET_REQUEST_GONE))?;
        match request.status {
            SecretStatus::Pending => {}
            SecretStatus::Cancelled | SecretStatus::TimedOut => {
                return Err(anyhow!(SECRET_REQUEST_ENDED));
            }
            _ => return Err(anyhow!(SECRET_REQUEST_ANSWERED)),
        }
        // Only while a call can still hand the file over, so none is written for nobody.
        let clients = &self.clients;
        let still_asked = self.pending_tool_calls.iter().any(|call| {
            call.name == SECRET_WAIT
                && clients.contains_key(&call.client)
                && waiting_request(&call.arguments) == Some((thread_id, id))
        });
        let set = |server: &mut Server, settle: &dyn Fn(&mut SecretRequest)| {
            if let Some(thread) = server.secret_thread(thread_id) {
                thread.set_secret_request(id, settle);
            }
        };
        if !still_asked {
            set(self, &|request| request.status = SecretStatus::Cancelled);
            return Err(anyhow!(SECRET_REQUEST_ENDED));
        }
        let now = projects::clock::now();
        let values = match answer {
            SecretAnswer::Decline => {
                set(self, &|request| {
                    request.status = SecretStatus::Declined;
                    request.answered_at = Some(now);
                });
                return Ok(Response::Ok);
            }
            SecretAnswer::Save { values } => values,
        };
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
        let value = value.expose().trim();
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

    /// Deletes the files of archived and deleted threads, and of their subthreads.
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
        self.mark_secret_requests_deleted(gone);
    }

    /// The running thread, marked changed so its subscribers hear of what's done to it.
    fn secret_thread(&mut self, thread_id: ThreadId) -> Option<&mut agent_thread::AgentThread> {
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

fn wait_for(thread_id: ThreadId, id: u64, from_cli: bool, timeout: Duration) -> Step {
    Step::WaitAs {
        timeout,
        name: SECRET_WAIT,
        arguments: json!({"threadId": thread_id.0, "request": id, "fromCli": from_cli}),
    }
}

fn waiting_request(arguments: &Value) -> Option<(ThreadId, u64)> {
    Some((
        ThreadId(arguments.get("threadId")?.as_u64()?),
        arguments.get("request")?.as_u64()?,
    ))
}

/// The values the answer gives, by field, if it gives one for each and nothing else.
fn values_for<'a>(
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

fn not_active() -> super::Failure {
    failure(
        "parent_not_active",
        "Asking for a secret needs a turn in progress.",
    )
}

fn invalid_input(message: impl Into<String>) -> super::Failure {
    failure("invalid_input", message)
}

fn required<'a>(
    arguments: &'a Arguments,
    key: &str,
    max_chars: usize,
) -> Result<&'a str, super::Failure> {
    arguments
        .string(key, max_chars)?
        .ok_or_else(|| invalid_input(format!("{key} is required.")))
}

/// `fields`: 1 to 8 values, each with a unique name the result's `files` are keyed by.
fn fields(arguments: &Arguments) -> Result<Vec<SecretField>, super::Failure> {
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

/// The tool's MCP definition. The description is t3code's, tested by its evals.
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
        "description": "Ask the user for secrets in a private card, one value per single-line field; never combine values in one. Open it, don't offer it. Returns `file`: an owner-only file to read only inside the command that uses it, e.g. `adb pair <ip:port> \"$(cat <file>)\"`. Never print, copy or move it. Asked how to give you a secret: call this now. Sign-in or setup page: `url`. A secret the user pasted in this thread, for a subthread or a script: `value`. Never from an old thread.",
        "inputSchema": {
            "type": "object",
            "properties": {
                "label": {"type": "string", "maxLength": MAX_LABEL_CHARS, "description": "Card title, such as \"GitHub webhook secret\"."},
                "reason": {"type": "string", "maxLength": MAX_REASON_CHARS, "description": "What it is for and where to get it. A link goes in url."},
                "url": {"type": "string", "maxLength": MAX_URL_CHARS, "description": "Sign-in or setup page for the value. Shown as a button."},
                "placeholder": {"type": "string", "maxLength": MAX_PLACEHOLDER_CHARS},
                "fields": {"type": "array", "items": field, "minItems": 1, "maxItems": MAX_FIELDS, "description": "Values only the user has, in one card, e.g. email + password. Returns files by name."},
                "value": {"type": "string", "description": "Pasted in this thread; no card."},
                "timeoutMs": {"type": "integer", "minimum": MIN_TIMEOUT.as_millis() as u64, "maximum": MAX_TIMEOUT.as_millis() as u64, "description": "How long the card waits. Default 10 minutes."},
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
