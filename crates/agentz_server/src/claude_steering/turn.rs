//! What the proxy knows of Claude Code's turn: the tool calls that hold it, the messages that
//! wait for them, and so which calls to have moved to the background, and when.
//!
//! A message waits from when it comes until Claude Code says it took it in. Each call its step
//! runs is asked for at once, by its id, and again every second while Claude Code answers that
//! it moved nothing: it registers a command as work it can move only some seconds after it
//! starts it. The calls of one assistant message (a batch) run one after another unless they
//! only read, and moving one starts the next, so a call stays while a later one in its batch
//! may need what it does, and while more of that message is still coming. A later call keeps it
//! only so long, though ([`Turn::stop_holding`]): a slow one held a message for minutes.

use std::collections::{HashMap, HashSet};
use std::time::Instant;

use serde_json::{Value, json};

/// Marks the control requests the proxy sends, whose answers the adapter never asked for.
const REQUEST_PREFIX: &str = "agentz-background-";

/// How many times Claude Code is asked, a second apart, for a call it says it can't move
/// (t3code's `STEER_MOVE_RETRY_WINDOW`). It's asked anew once something about the call changes.
const MOVE_ATTEMPTS: u8 = 15;

/// How many steps a message keeps moving calls for: the one it came in, and the next one, whose
/// request can have gone out just before the message came. Claude Code holds one still not taken
/// in by then for another reason, which moving calls doesn't end.
const STEPS_WAITED: u8 = 2;

/// Claude Code's tools that need nothing a command before them does, so they don't keep it in
/// the foreground: they load tools, search the web, or keep Claude's list of what it has to do.
/// Loading tools held a build there, and a message with it, for as long as the build ran.
const NEEDS_NO_COMMAND: [&str; 7] = [
    "ToolSearch",
    "WebSearch",
    "TodoWrite",
    "TaskCreate",
    "TaskGet",
    "TaskList",
    "TaskUpdate",
];

#[derive(Default)]
pub(super) struct Turn {
    /// Whether a turn runs, so a user message comes into it rather than starting one.
    runs: bool,
    /// The main conversation's assistant message being written, more of whose calls may come.
    writing: Option<String>,
    /// The main conversation's tool calls that haven't returned, in the order they came.
    calls: Vec<RunningCall>,
    /// Foreground tasks reported without the call that started them, which only a request for
    /// all foreground work moves.
    unnamed_tasks: HashSet<String>,
    /// Whether all foreground work was asked for since the last unnamed task or message came.
    asked_for_all: bool,
    /// The messages that came into the turn and aren't taken in yet.
    waiting: Vec<WaitingMessage>,
    /// Whether Claude Code says what becomes of each message (`command_lifecycle`).
    reports_messages: bool,
    /// The proxy's requests on their way, each with the call it asks for.
    asked: HashMap<String, Option<String>>,
    requests_sent: u64,
}

/// A user message Claude Code takes in once the step it came in ends.
struct WaitingMessage {
    id: Option<String>,
    /// When Claude Code got it: work is moved only then, since a turn that goes on before the
    /// message reached it would take it in a step later.
    sent_at: Option<Instant>,
    /// It waited long enough: a call moves for it though a later one may need what it does.
    waited_long: bool,
    /// The assistant message whose calls it waits on. Unknown while none of it has come, as
    /// when the message arrives before Claude starts to answer.
    step: Option<String>,
    steps: u8,
}

/// A tool call of the main conversation that hasn't returned.
struct RunningCall {
    id: String,
    name: String,
    /// The assistant message whose batch it's in.
    batch: Option<String>,
    /// Claude Code said something of it that it only says of a call it runs, so it waits on no
    /// call before it.
    has_started: bool,
    movement: Movement,
    refusals: u8,
}

/// How moving a call to the background goes.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Movement {
    ToAsk,
    Asked,
    /// Claude Code found nothing of it to move; it's asked again in a second.
    Refused,
    Moved,
}

/// What became of one of the proxy's own requests.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Answer {
    /// The line is no answer to one, and the adapter's to read.
    NotOurs,
    Settled,
    /// Nothing was moved: ask again in a second.
    AskAgain,
}

impl Turn {
    /// A user message on its way to Claude Code, changed where Claude Code would otherwise keep
    /// it past the step it came in. Returns whether it was. [`Self::message_sent`] follows.
    pub(super) fn message_arrives(&mut self, message: &mut Value) -> bool {
        let comes_into_turn = std::mem::replace(&mut self.runs, true);
        let mut changed = false;
        // The adapter sends a message as `later` while a request for permission or a form is
        // open anywhere in the session, a background subagent's too, and Claude Code keeps such
        // a message until the whole turn ends, even once the request is answered. As `next` it
        // goes in with the next tool results and leaves the request open, as t3code sends it.
        if message.get("priority").and_then(Value::as_str) == Some("later") {
            message["priority"] = json!("next");
            changed = true;
        }
        match leading_slash(message) {
            // Claude Code keeps a command for a turn of its own, so it waits on no call.
            Some(Slash::Command) => return changed,
            // It takes a path for a command too, unless told to read the text as it is.
            Some(Slash::Path) if comes_into_turn => {
                message["client_composed"] = json!(true);
                changed = true;
            }
            Some(Slash::Path) | None => {}
        }
        // One that starts a turn waits on nothing. A Claude Code that reports its messages says
        // so at once, and may be in a turn it began by itself and the proxy hasn't seen yet.
        if comes_into_turn || self.reports_messages {
            let step = self
                .writing
                .clone()
                .or_else(|| self.calls.last().and_then(|call| call.batch.clone()));
            self.waiting.push(WaitingMessage {
                id: text_of(message, "/uuid"),
                sent_at: None,
                waited_long: false,
                steps: u8::from(step.is_some()),
                step,
            });
        }
        changed
    }

    /// Claude Code has the message that arrived last: the calls it waits on are asked for,
    /// those refused before too.
    pub(super) fn message_sent(&mut self) -> Option<String> {
        for message in &mut self.waiting {
            message.sent_at.get_or_insert_with(Instant::now);
        }
        self.asked_for_all = false;
        self.ask_anew();
        self.requests()
    }

    /// The messages Claude Code got by `sent_by` have waited long enough for the calls behind
    /// the one that runs. Returns the requests for what moves now.
    pub(super) fn stop_holding(&mut self, sent_by: Instant) -> Option<String> {
        for message in &mut self.waiting {
            message.waited_long |= message.sent_at.is_some_and(|sent_at| sent_at <= sent_by);
        }
        self.requests()
    }

    /// Follows a line of Claude Code's: its calls, tasks and messages. Returns the requests for
    /// what is to move now.
    pub(super) fn follow(&mut self, message: &Value) -> Option<String> {
        let field = |name: &str| message.get(name).and_then(Value::as_str);
        match (field("type"), field("subtype")) {
            (Some("stream_event"), _) if is_main_conversation(message) => {
                match message.pointer("/event/type").and_then(Value::as_str) {
                    Some("message_start") => {
                        let step = text_of(message, "/event/message/id");
                        self.note_step(step.as_deref());
                        self.writing = step;
                    }
                    Some("message_stop") => self.writing = None,
                    _ => return None,
                }
            }
            (Some("assistant"), _) if is_main_conversation(message) => {
                // Claude Code sends each of a message's blocks on its own, under the message's
                // id.
                let batch = text_of(message, "/message/id");
                self.note_step(batch.as_deref());
                // The one being written broke off, and this came in its place.
                if self.writing != batch {
                    self.writing = None;
                }
                for block in blocks(message, "tool_use") {
                    let Some(id) = block.get("id").and_then(Value::as_str) else {
                        continue;
                    };
                    if self.calls.iter().any(|call| call.id == id) {
                        continue;
                    }
                    self.calls.push(RunningCall {
                        id: id.to_string(),
                        name: text_of(block, "/name").unwrap_or_default(),
                        batch: batch.clone(),
                        has_started: false,
                        movement: Movement::ToAsk,
                        refusals: 0,
                    });
                }
            }
            (Some("user"), _) if is_main_conversation(message) => {
                // Claude Code repeats a message as it takes it in.
                if message.get("isReplay").and_then(Value::as_bool) == Some(true)
                    && let Some(id) = field("uuid")
                {
                    self.waiting
                        .retain(|waiting| waiting.id.as_deref() != Some(id));
                }
                let calls = self.calls.len();
                for block in blocks(message, "tool_result") {
                    let id = block.get("tool_use_id").and_then(Value::as_str);
                    self.calls.retain(|call| Some(call.id.as_str()) != id);
                }
                // The next of its batch starts now.
                if self.calls.len() < calls {
                    self.ask_anew();
                }
            }
            (Some("command_lifecycle"), _) => {
                self.reports_messages = true;
                if field("state") == Some("started") {
                    self.runs = true;
                }
                if let Some(id) = field("command_uuid")
                    && matches!(
                        field("state"),
                        Some("started" | "completed" | "cancelled" | "discarded" | "refused")
                    )
                {
                    self.waiting
                        .retain(|waiting| waiting.id.as_deref() != Some(id));
                }
            }
            // Of these, Claude Code sends each only for a call it has begun. A long call's
            // heartbeat has an id of its own, and the call as its parent; a hook's says nothing
            // of the call, which may not have begun.
            (Some("tool_progress"), _) => {
                let id = field("tool_use_id");
                self.call_started(id);
                if id.is_some_and(|id| !id.starts_with("hook-")) {
                    self.call_started(field("parent_tool_use_id"));
                }
            }
            (Some("control_request"), _) => {
                let request = |name: &str| {
                    message
                        .get("request")
                        .and_then(|request| request.get(name))
                        .and_then(Value::as_str)
                };
                if matches!(request("subtype"), Some("can_use_tool" | "hook_callback")) {
                    self.call_started(request("tool_use_id"));
                }
            }
            (Some("system"), Some("task_started")) => {
                if message.get("is_backgrounded").and_then(Value::as_bool) == Some(false)
                    && let Some(task) = field("task_id")
                {
                    match field("tool_use_id") {
                        // It can move now.
                        Some(id) => {
                            self.call_started(Some(id));
                            if let Some(call) = self.calls.iter_mut().find(|call| call.id == id) {
                                call.ask_anew();
                            }
                        }
                        None => {
                            self.runs = true;
                            self.unnamed_tasks.insert(task.to_string());
                            self.asked_for_all = false;
                        }
                    }
                }
            }
            (Some("system"), Some("task_updated"))
                if message
                    .pointer("/patch/is_backgrounded")
                    .and_then(Value::as_bool)
                    != Some(true) =>
            {
                return None;
            }
            (Some("system"), Some("task_updated" | "task_notification")) => {
                if let Some(task) = field("task_id") {
                    self.unnamed_tasks.remove(task);
                }
            }
            // Nothing runs in the foreground past its turn. A message it didn't take in goes on
            // waiting: Claude Code's next turn starts with it, or runs with it behind another.
            (Some("result"), _) => {
                self.runs = false;
                self.writing = None;
                self.calls.clear();
                self.unnamed_tasks.clear();
                let reports_messages = self.reports_messages;
                self.waiting
                    .retain(|waiting| reports_messages && waiting.id.is_some());
                for waiting in &mut self.waiting {
                    waiting.step = None;
                    waiting.steps = 0;
                }
            }
            _ => return None,
        }
        self.requests()
    }

    /// Reads an answer to one of the proxy's own requests.
    pub(super) fn answered(&mut self, message: &Value) -> Answer {
        if message.get("type").and_then(Value::as_str) != Some("control_response") {
            return Answer::NotOurs;
        }
        let Some(id) = text_of(message, "/response/request_id")
            .filter(|request| request.starts_with(REQUEST_PREFIX))
        else {
            return Answer::NotOurs;
        };
        let call = self
            .asked
            .remove(&id)
            .flatten()
            .and_then(|asked| self.calls.iter_mut().find(|call| call.id == asked));
        let Some(call) = call else {
            return Answer::Settled;
        };
        // Moved is the answer without `backgrounded` too, as the SDK's `backgroundTasks` reads
        // it.
        let refused = message.pointer("/response/subtype").and_then(Value::as_str)
            != Some("success")
            || message
                .pointer("/response/response/backgrounded")
                .and_then(Value::as_bool)
                == Some(false);
        if !refused {
            call.movement = Movement::Moved;
            return Answer::Settled;
        }
        call.movement = Movement::Refused;
        call.refusals += 1;
        if call.refusals < MOVE_ATTEMPTS {
            Answer::AskAgain
        } else {
            Answer::Settled
        }
    }

    /// The requests for the calls Claude Code didn't move a second ago.
    pub(super) fn ask_again(&mut self) -> Option<String> {
        for call in &mut self.calls {
            if call.movement == Movement::Refused && call.refusals < MOVE_ATTEMPTS {
                call.movement = Movement::ToAsk;
            }
        }
        self.requests()
    }

    /// Asks for refused calls from the start: something changed that can let them move.
    fn ask_anew(&mut self) {
        for call in &mut self.calls {
            call.ask_anew();
        }
    }

    fn call_started(&mut self, id: Option<&str>) {
        if let Some(call) = self
            .calls
            .iter_mut()
            .find(|call| Some(call.id.as_str()) == id)
        {
            call.has_started = true;
        }
    }

    /// Follows the step waiting messages came in, as the assistant message `step` starts or a
    /// block of it comes: the one that answers next when a message came, or a later one.
    fn note_step(&mut self, step: Option<&str>) {
        self.runs = true;
        let reports_messages = self.reports_messages;
        self.waiting.retain_mut(|waiting| {
            if waiting.step.as_deref() == step {
                return true;
            }
            waiting.step = step.map(String::from);
            waiting.steps += 1;
            // Without word of the message, the next step's request is taken to have it.
            let waited = if reports_messages && waiting.id.is_some() {
                STEPS_WAITED
            } else {
                1
            };
            waiting.steps <= waited
        });
    }

    /// Whether moving the call at `index` would start work that may need it done: a later call
    /// of its batch, unless a message waited long enough, or one still being written.
    fn is_held(&self, index: usize) -> bool {
        let Some(call) = self.calls.get(index) else {
            return false;
        };
        let Some(batch) = &call.batch else {
            return false;
        };
        // Claude Code takes nothing in before its message is written, however long it waited.
        if self.writing.as_ref() == Some(batch) {
            return true;
        }
        !self.waiting.iter().any(|message| message.waited_long)
            && self.calls[index + 1..].iter().any(|later| {
                later.batch.as_ref() == Some(batch)
                    && !later.has_started
                    && !NEEDS_NO_COMMAND.contains(&later.name.as_str())
            })
    }

    /// The requests to move what a waiting message needs moved and can be, a line each.
    fn requests(&mut self) -> Option<String> {
        if !self.waiting.iter().any(|message| message.sent_at.is_some()) {
            return None;
        }
        let mut lines = String::new();
        let to_ask: Vec<usize> = (0..self.calls.len())
            .filter(|&index| self.calls[index].movement == Movement::ToAsk && !self.is_held(index))
            .collect();
        for index in to_ask {
            self.calls[index].movement = Movement::Asked;
            let id = self.calls[index].id.clone();
            lines.push_str(&self.request(Some(id)));
        }
        if !self.unnamed_tasks.is_empty()
            && !self.asked_for_all
            && !(0..self.calls.len()).any(|index| self.is_held(index))
        {
            self.asked_for_all = true;
            lines.push_str(&self.request(None));
        }
        (!lines.is_empty()).then_some(lines)
    }

    /// The request that moves the call's work to the background, or all foreground work as
    /// Ctrl-B does.
    fn request(&mut self, call: Option<String>) -> String {
        self.requests_sent += 1;
        let id = format!("{REQUEST_PREFIX}{}", self.requests_sent);
        let mut request = json!({"subtype": "background_tasks"});
        if let Some(call) = &call {
            request["tool_use_id"] = json!(call);
        }
        let line = json!({"type": "control_request", "request_id": id, "request": request});
        self.asked.insert(id, call);
        format!("{line}\n")
    }
}

impl RunningCall {
    fn ask_anew(&mut self) {
        self.refusals = 0;
        if self.movement == Movement::Refused {
            self.movement = Movement::ToAsk;
        }
    }
}

/// What a message that starts with a slash starts with.
#[derive(Debug, PartialEq, Eq)]
enum Slash {
    /// `/compact`, or a skill's name.
    Command,
    /// `/etc/hosts`: a second slash in the first word (t3code's rule).
    Path,
}

fn leading_slash(message: &Value) -> Option<Slash> {
    let content = message.pointer("/message/content")?;
    let text = match content {
        Value::String(text) => text.as_str(),
        _ => blocks(message, "text").next()?.get("text")?.as_str()?,
    };
    let word = text.strip_prefix('/')?.split_whitespace().next()?;
    // A slash alone names nothing.
    if text[1..].starts_with(char::is_whitespace) {
        return None;
    }
    Some(if word.contains('/') {
        Slash::Path
    } else {
        Slash::Command
    })
}

/// Whether a message is the main conversation's, not a subagent's.
fn is_main_conversation(message: &Value) -> bool {
    message.get("parent_tool_use_id").is_none_or(Value::is_null)
}

fn text_of(message: &Value, pointer: &str) -> Option<String> {
    message.pointer(pointer)?.as_str().map(String::from)
}

/// The content blocks of `kind` in a message.
fn blocks<'a>(message: &'a Value, kind: &'a str) -> impl Iterator<Item = &'a Value> {
    message
        .pointer("/message/content")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter(move |block| block.get("type").and_then(Value::as_str) == Some(kind))
}
