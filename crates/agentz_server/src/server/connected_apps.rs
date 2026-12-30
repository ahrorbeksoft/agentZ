//! Connected apps' calls once `network/app_calls.rs` let them in: each runs as an agent's
//! call does, on a client of its own, by what `tools/connected_apps.rs` lets its app do.
//!
//! An app waits about a minute, and one that heard nothing may ask again. So a call is
//! answered within [`APP_CALL_TIMEOUT`], the tools that wait give up before that, and work
//! that takes longer goes on with its answer kept: the calls that start or say something
//! bring a `clientRequestId`, and the same one again gets the first's answer, or waits for it.
//! Those answers are kept in memory, as agents' are.
//!
//! What an app did is in the server's log and in Settings' Activity, never with the command or
//! the text it typed, which may hold a password.

use std::time::Duration;

use agentz_protocol::setup::A_THREAD;
use agentz_protocol::{Response, ServerMessage, ToolResult};
use collections::HashMap;
use futures::StreamExt as _;
use futures::channel::{mpsc, oneshot};
use projects::{ConnectedAppId, ThreadCreator, ThreadId};
use serde_json::{Map, Value, json};
use sha2::{Digest as _, Sha256};
use std::sync::atomic::Ordering;

use super::tools::{
    AppLevel, CALL_TOOL, Change, Failure, REQUEST_ID, cap_wait, failure, invalid, level_needed,
    requires_request_id, tool_result,
};
use super::{Client, Input, Server};
use crate::ServerHandle;

/// How long an app waits for its answer: ChatGPT gives up at about 60 seconds.
pub(crate) const APP_CALL_TIMEOUT: Duration = Duration::from_secs(if cfg!(test) { 3 } else { 50 });
/// The longest a tool that waits does for an app, so it answers before that.
pub(crate) const MAX_APP_WAIT: Duration =
    Duration::from_millis(if cfg!(test) { 1_500 } else { 45_000 });
/// The longest answer: apps cut or refuse longer ones.
const MAX_APP_ANSWER_CHARS: usize = 50_000;
/// What an app may have at once here: a brake for one gone wrong, not a wall.
const MAX_CALLS: usize = 8;
pub(crate) const MAX_APP_THREADS: usize = 10;
/// Each app's own, so that one asking a lot doesn't make another's be done twice.
const MAX_REQUESTS_KEPT: usize = 200;
const MAX_REQUEST_ID_CHARS: usize = 256;

/// One call of an app's, its credential checked.
pub(crate) struct AppCall {
    pub(crate) app: ConnectedAppId,
    pub(crate) name: String,
    pub(crate) access: AppLevel,
    pub(crate) tool: String,
    pub(crate) arguments: Value,
}

type Answer = oneshot::Sender<ToolResult>;

/// What the server keeps of apps' calls.
#[derive(Default)]
pub(super) struct AppCalls {
    /// The calls each app has open.
    open: HashMap<ConnectedAppId, usize>,
    /// The requests that are done once, by their `clientRequestId`, the oldest first.
    requests: Vec<(RequestKey, KeptRequest)>,
}

/// An app's `clientRequestId`: two apps may make up the same one.
type RequestKey = (ConnectedAppId, String);

struct KeptRequest {
    /// What was asked, only to tell another request from the same one.
    asked: [u8; 32],
    /// The threads it starts, which count as working while it's at work.
    threads: usize,
    state: RequestState,
}

enum RequestState {
    /// The calls waiting for its answer.
    AtWork(Vec<Answer>),
    Done(ToolResult),
}

impl AppCalls {
    /// Counts a call the app makes, or says it has too many open.
    fn open(&mut self, call: &AppCall) -> Result<(), String> {
        let open = self.open.entry(call.app).or_default();
        if *open >= MAX_CALLS {
            return Err(format!(
                "{} has {MAX_CALLS} calls open here. Wait for one to answer.",
                call.name
            ));
        }
        *open += 1;
        Ok(())
    }

    fn close(&mut self, app: ConnectedAppId) {
        if let Some(open) = self.open.get_mut(&app) {
            *open -= 1;
            if *open == 0 {
                self.open.remove(&app);
            }
        }
    }

    fn request(&mut self, key: &RequestKey) -> Option<&mut KeptRequest> {
        self.requests
            .iter_mut()
            .find(|(kept, _)| kept == key)
            .map(|(_, request)| request)
    }

    /// Keeps a request, dropping its app's oldest that's done once there are too many.
    fn keep(&mut self, key: RequestKey, request: KeptRequest) {
        let its = |(asker, _): &RequestKey| *asker == key.0;
        if self.requests.iter().filter(|(kept, _)| its(kept)).count() >= MAX_REQUESTS_KEPT
            && let Some(oldest) = self.requests.iter().position(|(kept, request)| {
                its(kept) && matches!(request.state, RequestState::Done(_))
            })
        {
            self.requests.remove(oldest);
        }
        self.requests.push((key, request));
    }

    /// The threads the app's requests at work are about to start.
    fn starting(&self, app: ConnectedAppId) -> usize {
        self.requests
            .iter()
            .filter(|((asker, _), request)| {
                *asker == app && matches!(request.state, RequestState::AtWork(_))
            })
            .map(|(_, request)| request.threads)
            .sum()
    }
}

/// Where a call's answer goes: to the one caller, or to everyone who asked with its id.
enum AnswerTo {
    Caller(Answer),
    Request(RequestKey),
}

impl ServerHandle {
    /// Runs an app's call and answers MCP's `CallToolResult`, or why there are too many.
    pub(crate) async fn call_for_app(&self, call: AppCall) -> Result<Value, String> {
        let app = call.app;
        // Said when the work outlasts the wait, so that an app doesn't do it twice.
        let still_at_work = if requires_request_id(&call.tool) {
            "Still being made. Call again with the same clientRequestId."
        } else if matches!(
            level_needed(&call.tool, &arguments_of(&call.arguments)),
            Ok(AppLevel::Read)
        ) {
            "Still at work. Call again for the answer."
        } else {
            "Still at work, and it goes on. Read how it went before you ask for it again."
        };
        let run = |work: Box<dyn FnOnce(&mut Server) + Send>| {
            self.inputs
                .unbounded_send(Input::Run(work))
                .map_err(|_| "The server is stopping".to_string())
        };
        let (opened, open) = oneshot::channel();
        let (sender, receiver) = oneshot::channel();
        run(Box::new(move |server| {
            let refused = server.connected_apps.open(&call);
            let is_open = refused.is_ok();
            opened.send(refused).ok();
            if is_open {
                server.start_app_call(call, sender);
            }
        }))?;
        open.await
            .unwrap_or_else(|_| Err("The server is stopping".to_string()))?;
        let answer = tokio::time::timeout(APP_CALL_TIMEOUT, receiver).await;
        run(Box::new(move |server| server.connected_apps.close(app)))?;
        let (text, is_error) = match answer {
            Ok(Ok(result)) => (shown(&result.value), result.is_error),
            Ok(Err(oneshot::Canceled)) => return Err("The server is stopping".to_string()),
            Err(_) => (still_at_work.to_string(), false),
        };
        Ok(json!({"content": [{"type": "text", "text": text}], "isError": is_error}))
    }
}

/// An answer as an app reads it.
fn shown(value: &Value) -> String {
    value.to_string()
}

fn arguments_of(arguments: &Value) -> Map<String, Value> {
    arguments.as_object().cloned().unwrap_or_default()
}

/// The threads a call starts working.
fn threads_started(tool: &str, arguments: &Map<String, Value>) -> usize {
    match tool {
        "agentz_thread_launch" => 1,
        "agentz_thread_launch_many" => arguments
            .get("threads")
            .and_then(Value::as_array)
            .map_or(0, Vec::len),
        _ => 0,
    }
}

impl Server {
    fn start_app_call(&mut self, call: AppCall, answer: Answer) {
        let arguments = match self.checked_app_call(&call) {
            Ok(arguments) => arguments,
            Err(failure) => {
                answer.send(tool_result(Err(failure))).ok();
                return;
            }
        };
        // Once it's one of agentZ's names: any other is the app's own text, of any length.
        log::info!(
            "{} (connected app {}) calls {}",
            call.name,
            call.app.0,
            call.tool
        );
        let mut run = arguments.clone();
        let answer = match self.kept_request(&call, arguments, answer) {
            Ok(Some(answer)) => answer,
            // Answered already, or it waits with the first.
            Ok(None) => return,
            Err((answer, failure)) => {
                answer.send(tool_result(Err(failure))).ok();
                return;
            }
        };
        run.remove(REQUEST_ID);
        cap_wait(&call.tool, &mut run);
        let client = self.next_client_id.fetch_add(1, Ordering::Relaxed);
        let (outgoing, mut messages) = mpsc::unbounded();
        self.clients.insert(client, Client::internal(outgoing));
        let inputs = self.inputs.clone();
        let AppCall {
            app, access, tool, ..
        } = call;
        let ended = (tool.clone(), run.clone());
        self.runtime.spawn(async move {
            let mut result = None;
            while let Some(message) = messages.next().await {
                if let ServerMessage::Response { result: ended, .. } = message {
                    result = Some(match ended {
                        Ok(Response::ToolResult(result)) => result,
                        Ok(_) => tool_result(Err(failure(
                            "orchestration_error",
                            "The call answered with an unexpected kind of response.",
                        ))),
                        Err(error) => {
                            tool_result(Err(failure("orchestration_error", error.message)))
                        }
                    });
                    break;
                }
            }
            inputs
                .unbounded_send(Input::Run(Box::new(move |server: &mut Server| {
                    server.clients.remove(&client);
                    if let Some(result) = result {
                        let (tool, arguments) = ended;
                        server.app_call_ended(app, &tool, &arguments, result, answer);
                    }
                })))
                .ok();
        });
        self.run_app_tool(client, app, access, tool, Value::Object(run));
    }

    /// The call's arguments, once its app may make it.
    fn checked_app_call(&mut self, call: &AppCall) -> Result<Map<String, Value>, Failure> {
        let arguments = match &call.arguments {
            Value::Object(arguments) => arguments.clone(),
            Value::Null => Map::new(),
            _ => return Err(invalid("The arguments must be an object.")),
        };
        let needed = level_needed(&call.tool, &arguments)?;
        if call.access < needed {
            return Err(failure(
                "capability_denied",
                format!(
                    "{} may only read. To let it do more, connect it again and pick Full access.",
                    call.name
                ),
            ));
        }
        // The Worker takes it out: one that's still there names another machine than this.
        if arguments.contains_key("machine") {
            return Err(failure(
                "capability_denied",
                "A connected app's call stays on the machine it came to.",
            ));
        }
        if needed == AppLevel::Full {
            self.projects.note_connected_app(call.app, &call.name);
        }
        Ok(arguments)
    }

    /// Where the call's answer goes when it's to run: `None` when the same request was made
    /// already, and `answer` has or will get what that one does.
    fn kept_request(
        &mut self,
        call: &AppCall,
        arguments: Map<String, Value>,
        answer: Answer,
    ) -> Result<Option<AnswerTo>, (Answer, Failure)> {
        // Nothing is kept for the rest, which would only fill the memory.
        if !requires_request_id(&call.tool) {
            if let Err(failure) = self.room_for_threads(call, &arguments, 0) {
                return Err((answer, failure));
            }
            return Ok(Some(AnswerTo::Caller(answer)));
        }
        let id = match arguments.get(REQUEST_ID) {
            Some(Value::String(id))
                if !id.trim().is_empty() && id.chars().count() <= MAX_REQUEST_ID_CHARS =>
            {
                id.clone()
            }
            None | Some(Value::Null) => {
                let failure = invalid(format!(
                    "{REQUEST_ID} is required: an id you make up, the same one when you send this \
                     again, so it's done once."
                ));
                return Err((answer, failure));
            }
            Some(_) => {
                let failure = invalid(format!(
                    "{REQUEST_ID} must be a string of 1 to {MAX_REQUEST_ID_CHARS} characters."
                ));
                return Err((answer, failure));
            }
        };
        let key = (call.app, id);
        let asked = Sha256::digest(json!([call.tool, arguments]).to_string()).into();
        if let Some(request) = self.connected_apps.request(&key) {
            if request.asked != asked {
                let failure = invalid(format!(
                    "This {REQUEST_ID} was already used for another request, so nothing was \
                     done. Use a new one."
                ));
                return Err((answer, failure));
            }
            match &mut request.state {
                RequestState::AtWork(waiting) => waiting.push(answer),
                RequestState::Done(result) => {
                    answer.send(result.clone()).ok();
                }
            }
            return Ok(None);
        }
        let threads = threads_started(&call.tool, &arguments);
        if let Err(failure) = self.room_for_threads(call, &arguments, threads) {
            return Err((answer, failure));
        }
        self.connected_apps.keep(
            key.clone(),
            KeptRequest {
                asked,
                threads,
                state: RequestState::AtWork(vec![answer]),
            },
        );
        Ok(Some(AnswerTo::Request(key)))
    }

    /// Whether the app may have `threads` more working, or the one it writes to, when it
    /// started that one.
    fn room_for_threads(
        &self,
        call: &AppCall,
        arguments: &Map<String, Value>,
        threads: usize,
    ) -> Result<(), Failure> {
        let creator = Some(ThreadCreator::App(call.app));
        let is_working = |thread_id: ThreadId| {
            self.is_busy(thread_id) || self.thread_status(thread_id) == "starting"
        };
        // Retry has a thread that failed work again, as a message would.
        let woken = match call.tool.as_str() {
            "agentz_thread_send" => Some(arguments),
            CALL_TOOL if names_tool(arguments, "agentz_thread_retry") => {
                arguments.get("arguments").and_then(Value::as_object)
            }
            _ => None,
        };
        let wakes_its_own = woken.is_some_and(|arguments| {
            self.projects
                .threads()
                .iter()
                .find(|thread| names_thread(arguments, thread.id))
                .is_some_and(|thread| thread.created_by == creator && !is_working(thread.id))
        });
        let more = threads + usize::from(wakes_its_own);
        if more == 0 {
            return Ok(());
        }
        let working = self
            .projects
            .threads()
            .iter()
            .filter(|thread| {
                thread.created_by == creator && thread.terminal.is_none() && is_working(thread.id)
            })
            .count()
            + self.connected_apps.starting(call.app);
        if working + more <= MAX_APP_THREADS {
            return Ok(());
        }
        Err(failure(
            "too_many_threads",
            format!(
                "{} has {working} threads working on {}, of {MAX_APP_THREADS} at most. Wait \
                 for one, or ask the user.",
                call.name, self.machine.hostname
            ),
        ))
    }

    fn app_call_ended(
        &mut self,
        app: ConnectedAppId,
        tool: &str,
        arguments: &Map<String, Value>,
        mut result: ToolResult,
        answer: AnswerTo,
    ) {
        if !result.is_error {
            // A fork made for the app is its own, as a thread it starts is.
            if tool == CALL_TOOL
                && let Some(fork) = ["fork", "subchat"]
                    .iter()
                    .find_map(|made| result.value[*made].as_u64())
            {
                self.projects
                    .set_thread_creator(ThreadId(fork), ThreadCreator::App(app));
            }
            if let Some((tool, summary, thread_id)) = self.app_did(tool, arguments, &result.value) {
                self.log_activity(Change {
                    thread_id,
                    app: Some(app),
                    tool,
                    summary,
                    allowed: false,
                    machine: self.machine.hostname.clone(),
                    place: None,
                });
            }
            self.keep_to_this_machine(&mut result.value);
        }
        fit(&mut result.value, tool);
        match answer {
            AnswerTo::Caller(answer) => {
                // The app may have stopped waiting.
                answer.send(result).ok();
            }
            AnswerTo::Request(key) => {
                let Some(request) = self.connected_apps.request(&key) else {
                    return;
                };
                let state =
                    std::mem::replace(&mut request.state, RequestState::Done(result.clone()));
                if result.is_error {
                    // It did nothing, so the same request may be tried again.
                    self.connected_apps
                        .requests
                        .retain(|(kept, _)| *kept != key);
                }
                if let RequestState::AtWork(waiting) = state {
                    for answer in waiting {
                        answer.send(result.clone()).ok();
                    }
                }
            }
        }
        self.send_changes();
    }

    /// The activity log also holds what was changed on other machines through the open app.
    fn keep_to_this_machine(&self, value: &mut Value) {
        if let Some(activity) = value.get_mut("activity").and_then(Value::as_array_mut) {
            activity.retain(|entry| entry["machine"] == json!(self.machine.hostname));
        }
    }

    /// What Activity says of a call that did something, with the thread it did it to. The
    /// catalog logs its own.
    fn app_did(
        &self,
        tool: &str,
        arguments: &Map<String, Value>,
        value: &Value,
    ) -> Option<(&'static str, String, Option<ThreadId>)> {
        let started = |thread: &Value| thread["threadId"].as_u64().map(ThreadId);
        // Never its title, which can be what the app typed.
        let did_to = |did: &str| {
            let thread = self
                .projects
                .threads()
                .iter()
                .find(|thread| names_thread(arguments, thread.id))?;
            Some((format!("{did} {A_THREAD}"), Some(thread.id)))
        };
        let (tool, (summary, thread_id)) = match tool {
            "agentz_thread_launch" => (
                "agentz_thread_launch",
                (format!("Started {A_THREAD}"), started(value)),
            ),
            "agentz_thread_launch_many" => {
                let threads: Vec<ThreadId> = value["threads"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(started)
                    .collect();
                let summary = match threads.len() {
                    1 => format!("Started {A_THREAD}"),
                    count => format!("Started {count} threads"),
                };
                (
                    "agentz_thread_launch_many",
                    (summary, threads.first().copied()),
                )
            }
            "agentz_thread_send" => ("agentz_thread_send", did_to("Wrote in")?),
            "agentz_thread_interrupt" => ("agentz_thread_interrupt", did_to("Stopped")?),
            "agentz_thread_update" => ("agentz_thread_update", did_to("Renamed")?),
            "agentz_thread_organize" => {
                let did = match arguments.get("action").and_then(Value::as_str) {
                    Some("pin") => "Pinned",
                    Some("unpin") => "Unpinned",
                    Some("archive") => "Archived",
                    _ => "Unarchived",
                };
                ("agentz_thread_organize", did_to(did)?)
            }
            "agentz_thread_questions" if value.get("answered").is_some() => {
                ("agentz_thread_questions", did_to("Answered a question in")?)
            }
            "agentz_project_add" => (
                "agentz_project_add",
                (
                    format!("Added the project “{}”", value["name"].as_str()?),
                    None,
                ),
            ),
            "agentz_command_run" => (
                "agentz_command_run",
                (
                    format!("Ran a command in {}", value["folder"].as_str()?),
                    None,
                ),
            ),
            "agentz_terminal_start" => (
                "agentz_terminal_start",
                (
                    match value["folder"].as_str() {
                        Some(folder) => format!("Opened a terminal in {folder}"),
                        None => "Opened a terminal".to_string(),
                    },
                    started(value),
                ),
            ),
            "agentz_terminal_send" => (
                "agentz_terminal_send",
                ("Typed in a terminal".to_string(), started(value)),
            ),
            _ => return None,
        };
        Some((tool, summary, thread_id))
    }
}

/// Whether an `agentz_tool_call` runs this tool, its name read as the catalog reads it.
fn names_tool(arguments: &Map<String, Value>, tool: &str) -> bool {
    arguments
        .get("name")
        .and_then(Value::as_str)
        .is_some_and(|name| name.trim() == tool)
}

/// Whether the call's `threadId`, a number that's often quoted, is this thread's.
pub(super) fn names_thread(arguments: &Map<String, Value>, thread_id: ThreadId) -> bool {
    match arguments.get("threadId") {
        Some(Value::Number(id)) => id.as_u64() == Some(thread_id.0),
        Some(Value::String(id)) => id.trim().parse() == Ok(thread_id.0),
        _ => false,
    }
}

/// Cuts an answer over [`MAX_APP_ANSWER_CHARS`], the longest text in it first. The tools with
/// pages stay under it by themselves. What a terminal or a command printed keeps its end.
fn fit(value: &mut Value, tool: &str) {
    let keeps_end = matches!(
        tool,
        "agentz_terminal_read" | "agentz_terminal_wait" | "agentz_command_run"
    );
    let mut was_cut = false;
    loop {
        let length = shown(value).chars().count();
        if length <= MAX_APP_ANSWER_CHARS {
            return;
        }
        if !was_cut && let Some(object) = value.as_object_mut() {
            object.insert(
                "cut".into(),
                json!(
                    "This answer was too long, so parts of it were left out. Ask for less at once."
                ),
            );
            was_cut = true;
            continue;
        }
        let over = length - MAX_APP_ANSWER_CHARS;
        match longest(value) {
            Some(Value::String(text)) => {
                let count = text.chars().count();
                // JSON writes some characters as several, so by its share of the answer. A
                // little more than that, so it ends soon.
                let written = json!(text.as_str()).to_string().chars().count().max(1);
                let cut = over * count / written + count / 50 + 1;
                let left = count.saturating_sub(cut);
                *text = match keeps_end {
                    true => text.chars().skip(count - left).collect(),
                    false => text.chars().take(left).collect(),
                };
            }
            Some(Value::Array(rows)) => rows.truncate(rows.len() * 3 / 4),
            _ => return,
        }
    }
}

/// The part of an answer to cut next: its longest text, or its longest list once no text is
/// long.
fn longest(value: &mut Value) -> Option<&mut Value> {
    const LONG_TEXT: usize = 2_000;
    fn collect<'a>(value: &'a mut Value, found: &mut Vec<(usize, &'a mut Value)>, texts: bool) {
        let length = match (&*value, texts) {
            (Value::String(text), true) => Some(text.chars().count()),
            (Value::Array(rows), false) => Some(shown(value).len().max(rows.len())),
            _ => None,
        };
        match value {
            Value::Array(_) if length.is_some() => {}
            Value::Array(rows) => {
                return rows.iter_mut().for_each(|row| collect(row, found, texts));
            }
            Value::Object(fields) => {
                return fields
                    .iter_mut()
                    .for_each(|(_, field)| collect(field, found, texts));
            }
            _ => {}
        }
        if let Some(length) = length {
            found.push((length, value));
        }
    }
    fn pick(value: &mut Value, texts: bool, over: usize) -> Option<&mut Value> {
        let mut found = Vec::new();
        collect(value, &mut found, texts);
        found
            .into_iter()
            .filter(|(length, _)| *length > over)
            .max_by_key(|(length, _)| *length)
            .map(|(_, value)| value)
    }
    let has_long_text = pick(value, true, LONG_TEXT).is_some();
    match has_long_text {
        true => pick(value, true, LONG_TEXT),
        false => pick(value, false, 2),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One app asking a lot doesn't have another's request forgotten, and so done twice.
    #[test]
    fn each_app_has_its_own_requests_kept() {
        let mut calls = AppCalls::default();
        let [first, busy] = [1, 2].map(|id| ConnectedAppId(uuid::Uuid::from_u128(id)));
        let done = || KeptRequest {
            asked: [0; 32],
            threads: 1,
            state: RequestState::Done(tool_result(Ok(json!({})))),
        };
        calls.keep((first, "1".into()), done());
        for id in 0..MAX_REQUESTS_KEPT + 50 {
            calls.keep((busy, id.to_string()), done());
        }
        assert!(calls.request(&(first, "1".into())).is_some());
        assert!(calls.request(&(busy, "0".into())).is_none());
        assert_eq!(calls.requests.len(), MAX_REQUESTS_KEPT + 1);
    }
}
