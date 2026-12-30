//! What one of agentZ's tools did, as its row says it ([`OwnTool::sentence`]).

use agentz_protocol::agents::AgentId;
use agentz_protocol::setup::{catalog_wording, settings_place};
use projects::ThreadId;
use serde_json::Value;

use super::row_parts::{CallState, Sentence, Subject, Verbs, typed};
use super::setup_words::setup_words;
use super::{OwnTool, text_in, thread_id_in};

impl OwnTool {
    /// What it did, as its row says it: in the past tense once it's done, the present while it
    /// runs, and as an order when it failed.
    pub fn sentence(
        self,
        arguments: &Value,
        output: Option<&Value>,
        state: CallState,
        title_of: &dyn Fn(ThreadId) -> Option<String>,
        agent_name: &dyn Fn(&AgentId) -> Option<String>,
    ) -> Sentence {
        // Thread ids are per machine, so another machine's aren't looked up here. A task
        // delegated there has a thread here, whose id the call gives.
        let is_remote = !matches!(self, Self::DelegateTask | Self::DelegateTasks)
            && arguments
                .get("machine")
                .is_some_and(|machine| !machine.is_null());
        let title_of = |thread_id: Option<ThreadId>| {
            thread_id
                .filter(|_| !is_remote)
                .and_then(|thread_id| title_of(thread_id))
        };
        let argument = |key: &str| text_in(arguments.get(key));
        let thread = |key: &str, unnamed: &str, own: &str| {
            let thread_id = thread_id_in(arguments.get(key));
            let text = match thread_id {
                Some(_) => title_of(thread_id).ok_or(unnamed),
                None => Err(own),
            };
            Some(match text {
                Ok(title) => Subject::title(title),
                Err(words) => Subject::plain(words),
            })
        };
        // A pane's, in a conversation from when agentZ had workspaces, is no thread's.
        let terminal = || match arguments.get("paneId").filter(|pane| !pane.is_null()) {
            Some(_) => Some(Subject::plain("a terminal")),
            None => thread("threadId", "a terminal", "this thread's terminal"),
        };
        let opened = |key: &str| {
            output
                .and_then(|output| thread_id_in(output.get(key)))
                .filter(|_| !is_remote)
        };
        let made =
            |thread_id: Option<ThreadId>, spec: &Value, output: Option<&Value>, prompt: &str| {
                title_of(thread_id)
                    .or_else(|| text_in(spec.get("title")))
                    .or_else(|| output.and_then(|output| text_in(output.get("title"))))
                    .or_else(|| text_in(spec.get(prompt)))
                    .map(Subject::title)
            };
        let verbs = |base: &str, present: &str, past: &str| Verbs {
            base: base.to_string(),
            present: present.to_string(),
            past: past.to_string(),
        };
        let mut object = None;
        let mut setting = None;
        let (verbs, subject, opens) = match self {
            Self::Capabilities => (
                verbs(
                    "List agents and models",
                    "Listing agents and models",
                    "Listed agents and models",
                ),
                None,
                None,
            ),
            Self::ThreadList => match arguments.get("parentThreadId") {
                Some(parent) if !parent.is_null() => (
                    verbs(
                        "List what's under",
                        "Listing what's under",
                        "Listed what's under",
                    ),
                    thread("parentThreadId", "a thread", "a thread"),
                    None,
                ),
                _ => {
                    let which = match argument("state").as_deref() {
                        Some("snoozed") => "snoozed threads",
                        Some("archived") => "archived threads",
                        Some("any") => "all threads",
                        _ => "threads",
                    };
                    (
                        verbs(
                            &format!("List {which}"),
                            &format!("Listing {which}"),
                            &format!("Listed {which}"),
                        ),
                        None,
                        None,
                    )
                }
            },
            Self::ThreadRead => (
                verbs("Read", "Reading", "Read"),
                thread("threadId", "a thread", "a thread"),
                None,
            ),
            Self::ThreadLaunch => {
                let thread_id = opened("threadId");
                (
                    verbs("Start a thread:", "Starting a thread:", "Started a thread:"),
                    made(thread_id, arguments, output, "prompt"),
                    thread_id,
                )
            }
            Self::CreateThreads => {
                let specs = arguments
                    .get("threads")
                    .and_then(Value::as_array)
                    .cloned()
                    .unwrap_or_default();
                let made_threads = output
                    .and_then(|output| output.get("threads"))
                    .and_then(Value::as_array);
                match specs.as_slice() {
                    [spec] => {
                        let made_thread = made_threads.and_then(|threads| threads.first());
                        let thread_id = made_thread
                            .and_then(|thread| thread_id_in(thread.get("threadId")))
                            .filter(|_| !is_remote);
                        (
                            verbs("Start a thread:", "Starting a thread:", "Started a thread:"),
                            made(thread_id, spec, made_thread, "prompt"),
                            thread_id,
                        )
                    }
                    specs => {
                        let count = specs.len();
                        (
                            verbs(
                                &format!("Start {count} threads"),
                                &format!("Starting {count} threads"),
                                &format!("Started {count} threads"),
                            ),
                            None,
                            None,
                        )
                    }
                }
            }
            Self::ThreadSend => (
                verbs(
                    "Send a message to",
                    "Sending a message to",
                    "Sent a message to",
                ),
                thread("threadId", "a thread", "a thread"),
                None,
            ),
            Self::ThreadWait => (
                verbs("Wait for", "Waiting for", "Waited for"),
                thread("threadId", "a thread", "a thread"),
                None,
            ),
            Self::ThreadInterrupt => {
                if arguments.get("withSubthreads").and_then(Value::as_bool) == Some(true) {
                    object = Some(("and".to_string(), Subject::plain("its subthreads")));
                }
                (
                    verbs("Interrupt", "Interrupting", "Interrupted"),
                    thread("threadId", "a thread", "a thread"),
                    None,
                )
            }
            Self::ThreadUpdate => {
                let target = if thread_id_in(arguments.get("threadId")).is_some() {
                    "a thread"
                } else {
                    "this thread"
                };
                (
                    verbs(
                        &format!("Rename {target} to"),
                        &format!("Renaming {target} to"),
                        &format!("Renamed {target} to"),
                    ),
                    argument("title").map(Subject::title),
                    None,
                )
            }
            Self::ThreadOrganize => (
                match argument("action").as_deref() {
                    Some("pin") => verbs("Pin", "Pinning", "Pinned"),
                    Some("unpin") => verbs("Unpin", "Unpinning", "Unpinned"),
                    Some("archive") => verbs("Archive", "Archiving", "Archived"),
                    Some("unarchive") => verbs("Unarchive", "Unarchiving", "Unarchived"),
                    _ => verbs("Organize", "Organizing", "Organized"),
                },
                thread("threadId", "a thread", "this thread"),
                None,
            ),
            Self::ThreadDiff => (
                verbs(
                    "Read the changes in",
                    "Reading the changes in",
                    "Read the changes in",
                ),
                thread("threadId", "a thread", "this thread"),
                None,
            ),
            Self::DelegateTask => {
                let thread_id = opened("childThreadId").or_else(|| opened("threadId"));
                (
                    verbs(
                        "Start a subthread:",
                        "Starting a subthread:",
                        "Started a subthread:",
                    ),
                    made(thread_id, arguments, output, "task"),
                    thread_id,
                )
            }
            Self::DelegateTasks => {
                let specs = arguments
                    .get("tasks")
                    .and_then(Value::as_array)
                    .cloned()
                    .unwrap_or_default();
                let results = output
                    .and_then(|output| output.get("tasks"))
                    .and_then(Value::as_array);
                // One the subthread limit had no room for has an error in its place.
                let started_count = results.map_or(specs.len(), |tasks| {
                    tasks
                        .iter()
                        .filter(|task| task.get("error").is_none())
                        .count()
                });
                match specs.as_slice() {
                    [spec] => {
                        let started = results.and_then(|tasks| tasks.first());
                        let thread_id = started
                            .and_then(|task| {
                                thread_id_in(task.get("childThreadId"))
                                    .or_else(|| thread_id_in(task.get("threadId")))
                            })
                            .filter(|_| !is_remote);
                        (
                            verbs(
                                "Start a subthread:",
                                "Starting a subthread:",
                                match started_count {
                                    0 => "Couldn't start a subthread:",
                                    _ => "Started a subthread:",
                                },
                            ),
                            made(thread_id, spec, started, "task"),
                            thread_id,
                        )
                    }
                    specs => {
                        let count = specs.len();
                        (
                            verbs(
                                &format!("Start {count} subthreads"),
                                &format!("Starting {count} subthreads"),
                                &match started_count {
                                    0 => format!("Couldn't start {count} subthreads"),
                                    started if started < count => {
                                        format!("Started {started} of {count} subthreads")
                                    }
                                    _ => format!("Started {count} subthreads"),
                                },
                            ),
                            None,
                            None,
                        )
                    }
                }
            }
            Self::WorkspaceStatus => (
                verbs(
                    "Check this thread's workspace",
                    "Checking this thread's workspace",
                    "Checked this thread's workspace",
                ),
                None,
                None,
            ),
            Self::WorkspaceList => (
                verbs(
                    "List branches and workspaces",
                    "Listing branches and workspaces",
                    "Listed branches and workspaces",
                ),
                None,
                None,
            ),
            Self::WorkspaceHandoff => {
                let kind = match argument("type").as_deref() {
                    Some("pasture") => "pasture",
                    Some("worktree") => "worktree",
                    _ => "workspace",
                };
                (
                    verbs(
                        &format!("Hand off to a new {kind}:"),
                        &format!("Handing off to a new {kind}:"),
                        &format!("Handed off to a new {kind}:"),
                    ),
                    argument("branch").map(Subject::code),
                    None,
                )
            }
            Self::WorkspaceSync => match argument("branch") {
                Some(branch) => (
                    verbs(
                        "Sync this pasture with",
                        "Syncing this pasture with",
                        "Synced this pasture with",
                    ),
                    Some(Subject::code(branch)),
                    None,
                ),
                None => (
                    verbs(
                        "Sync this pasture from the project",
                        "Syncing this pasture from the project",
                        "Synced this pasture from the project",
                    ),
                    None,
                    None,
                ),
            },
            Self::WorkspaceBringBack => (
                verbs(
                    "Bring this pasture's branch to the project",
                    "Bringing this pasture's branch to the project",
                    "Brought this pasture's branch to the project",
                ),
                None,
                None,
            ),
            Self::TaskStatus => (
                verbs("Check on", "Checking on", "Checked on"),
                thread("threadId", "a subthread", "a subthread"),
                None,
            ),
            Self::TaskCancel => (
                verbs("Stop", "Stopping", "Stopped"),
                thread("threadId", "a subthread", "a subthread"),
                None,
            ),
            Self::TaskSend => (
                verbs(
                    "Send more work to",
                    "Sending more work to",
                    "Sent more work to",
                ),
                thread("threadId", "a subthread", "a subthread"),
                None,
            ),
            Self::PendingRequest => (
                match argument("action").as_deref() {
                    Some("list" | "read") => verbs(
                        "Read the questions of",
                        "Reading the questions of",
                        "Read the questions of",
                    ),
                    _ => verbs(
                        "Answer a question of",
                        "Answering a question of",
                        "Answered a question of",
                    ),
                },
                thread("threadId", "a thread", "a thread"),
                None,
            ),
            Self::TerminalList => (
                verbs("List terminals", "Listing terminals", "Listed terminals"),
                None,
                None,
            ),
            Self::TerminalStart => (
                verbs(
                    "Start a terminal:",
                    "Starting a terminal:",
                    "Started a terminal:",
                ),
                argument("command")
                    .or_else(|| argument("folder"))
                    .map(Subject::code),
                opened("threadId"),
            ),
            // What was typed comes first: "Typed `npm test ⏎` into this thread's terminal".
            Self::TerminalSend => match typed(arguments) {
                Some(typed) => {
                    object = terminal().map(|terminal| ("into".to_string(), terminal));
                    (
                        verbs("Type", "Typing", "Typed"),
                        Some(Subject::code(typed)),
                        None,
                    )
                }
                None => (
                    verbs("Type into", "Typing into", "Typed into"),
                    terminal(),
                    None,
                ),
            },
            Self::TerminalRead => (verbs("Read", "Reading", "Read"), terminal(), None),
            Self::TerminalWait => (
                verbs("Wait for", "Waiting for", "Waited for"),
                terminal(),
                None,
            ),
            Self::CommandRun => (
                verbs("Run", "Running", "Ran"),
                argument("command").map(Subject::code),
                None,
            ),
            Self::BackgroundWait => {
                let unmarks = arguments.get("waiting").and_then(Value::as_bool) == Some(false);
                let verbs = if unmarks {
                    verbs(
                        "Stop waiting on background work",
                        "Stopping waiting on background work",
                        "Stopped waiting on background work",
                    )
                } else {
                    verbs(
                        "Wait on background work",
                        "Marking background work to wait on",
                        "Waiting on background work",
                    )
                };
                (verbs, None, None)
            }
            Self::ProjectAdd => (
                verbs("Add a project:", "Adding a project:", "Added a project:"),
                argument("path").map(Subject::code),
                None,
            ),
            Self::ProjectList => (
                verbs("List projects", "Listing projects", "Listed projects"),
                None,
                None,
            ),
            // Its row is the artifact's card, so a finished publish has no result words.
            Self::DocumentPublish => (
                verbs(
                    "Publish a document:",
                    "Publishing a document:",
                    "Published a document:",
                ),
                argument("title").map(Subject::title),
                None,
            ),
            Self::DesignPublish => (
                verbs(
                    "Publish a design:",
                    "Publishing a design:",
                    "Published a design:",
                ),
                argument("title").map(Subject::title),
                None,
            ),
            Self::ArtifactList => (
                verbs("List artifacts", "Listing artifacts", "Listed artifacts"),
                None,
                None,
            ),
            Self::ArtifactRead => (
                verbs("Read", "Reading", "Read"),
                Some(
                    match output.and_then(|output| text_in(output.get("title"))) {
                        Some(title) => Subject::title(title),
                        None => Subject::plain("an artifact"),
                    },
                ),
                None,
            ),
            Self::Usage => (
                verbs(
                    "Read agents' usage",
                    "Reading agents' usage",
                    "Read agents' usage",
                ),
                None,
                None,
            ),
            Self::ToolSearch => match (argument("query"), argument("area")) {
                (Some(query), _) => (
                    verbs(
                        "Search agentZ's tools:",
                        "Searching agentZ's tools:",
                        "Searched agentZ's tools:",
                    ),
                    Some(Subject::title(query)),
                    None,
                ),
                (None, Some(area)) => (
                    verbs(
                        "List agentZ's tools for",
                        "Listing agentZ's tools for",
                        "Listed agentZ's tools for",
                    ),
                    Some(Subject::title(area.replace('_', " "))),
                    None,
                ),
                (None, None) => (
                    verbs(
                        "List agentZ's tools",
                        "Listing agentZ's tools",
                        "Listed agentZ's tools",
                    ),
                    None,
                    None,
                ),
            },
            // A catalog tool says what it does in its own words ("Installed Codex"), and
            // once it's done links to where its change shows in Settings.
            Self::ToolCall => {
                let name = argument("name");
                let inner = super::arguments_in(arguments.get("arguments").cloned());
                match name.as_deref().and_then(catalog_wording) {
                    Some(wording) => {
                        if let (Some(name), Value::Object(inner)) = (&name, &inner) {
                            setting = settings_place(name, inner);
                        }
                        let title = |thread_id| title_of(Some(thread_id));
                        let said = name
                            .as_deref()
                            .and_then(|name| setup_words(name, &inner, output, &title, agent_name));
                        if let Some(said) = said {
                            object = said.object;
                            (said.verbs, said.subject, None)
                        } else {
                            let named = wording.subject.iter().find_map(|key| {
                                let text = text_in(inner.get(*key))?;
                                Some(match *key {
                                    "agentId" => {
                                        agent_name(&AgentId::new(text.clone())).unwrap_or(text)
                                    }
                                    _ => text,
                                })
                            });
                            let subject = match named {
                                Some(named) => Some(Subject::title(named)),
                                None => wording.stand_in.map(Subject::plain),
                            };
                            (
                                verbs(wording.base, wording.present, wording.past),
                                subject,
                                None,
                            )
                        }
                    }
                    None => (
                        verbs(
                            "Call an agentZ tool:",
                            "Calling an agentZ tool:",
                            "Called an agentZ tool:",
                        ),
                        name.map(Subject::code),
                        None,
                    ),
                }
            }
            // What the card asked for; its outcome shows under the row, from the request.
            Self::RequestSecret => (
                verbs("Ask for", "Asking for", "Asked for"),
                Some(Subject::title(
                    argument("label").unwrap_or_else(|| "a secret".to_string()),
                )),
                None,
            ),
        };
        let mut verb = match state {
            CallState::Running => verbs.present,
            CallState::Done => verbs.past,
            CallState::Failed => verbs.base,
        };
        if subject.is_none() {
            // What led up to the subject goes with it ("Renamed the project to").
            for joint in [":", " to", " of", " in"] {
                if let Some(rest) = verb.strip_suffix(joint) {
                    verb = rest.to_string();
                    break;
                }
            }
            if state == CallState::Running {
                verb.push('…');
            }
        }
        Sentence {
            verb,
            subject,
            object,
            opens: opens.filter(|_| state == CallState::Done),
            setting: setting.filter(|_| state == CallState::Done),
        }
    }
}
