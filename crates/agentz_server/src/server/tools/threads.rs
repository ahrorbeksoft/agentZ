//! The tools on a project's threads, after t3code's: what the caller can do, listing and
//! reading threads, messaging, waiting for, interrupting, renaming and organizing them, and
//! reading the changes they made.

use std::time::Duration;

use agentz_protocol::ConnectionId;
use agentz_protocol::agents::AgentId;
use agentz_protocol::diff::{DiffScope, DiffStatus, FileChange};
use agentz_protocol::thread::{ConnectionStatus, Entry, ThreadView};
use futures::FutureExt as _;
use projects::{ProjectId, Thread, ThreadCreator, ThreadId};
use serde_json::{Value, json};

use super::tasks::read_only_subagent;
use super::thread_kinds::STATES;
use super::{
    Arguments, Caller, Continuation, DEFAULT_CHARS_PER_ITEM, DEFAULT_LIST_LIMIT,
    DEFAULT_PATCH_CHARS, DEFAULT_READ_LIMIT, DEFAULT_WAIT, END_TURN_NOTE, Failure, FollowUp,
    LOAD_WAIT, MAX_BATCH_TASKS, MAX_BATCH_THREADS, MAX_CHARS_PER_ITEM, MAX_LAST_MESSAGE_CHARS,
    MAX_PATCH_CHARS, MAX_PROMPT_CHARS, MAX_TITLE_CHARS, MAX_WAIT, Outcome, Server, Step,
    account_key, created_by, failure, fusion, invalid, last_agent_message, pages, plan_status,
    text_item, truncate,
};
use crate::server::kept_conversations;

/// The longest text of a thread an app is given: with the rest of the answer around it, it
/// stays under what apps show (`crate::server::MAX_APP_ANSWER_CHARS`).
const MAX_APP_TEXT_CHARS: u64 = 40_000;
/// The most the items of an `agentz_thread_read` page hold together, for the same limit as a
/// list's page ([`pages`]). More than a list's, as a thread takes many pages and each costs the
/// agent a request; even all CJK text (3 bytes a character) stays under it.
const MAX_READ_RESULT_BYTES: usize = 60_000;

/// The items `agentz_thread_read` asks for.
struct AskedItems {
    activity: bool,
    /// The one item asked for, whole.
    position: Option<usize>,
    start: usize,
    limit: usize,
    max_chars: usize,
}

impl Server {
    pub(super) fn capabilities(&mut self, caller: Caller) -> Outcome {
        if caller.app.is_some() {
            return Ok(Step::Done(json!({
                "machine": self.machine_details(),
                "agents": self.advertised_agents(),
                "maxBatchThreads": crate::server::MAX_APP_THREADS,
            })));
        }
        let caller_project = caller.project()?;
        // A thread may belong to no project, and works in its folder then.
        let (project_id, project_name, project_path) = match self.projects.project(caller_project) {
            Some(project) => (
                Some(project.id.0),
                Some(project.name().to_string()),
                project.path.clone(),
            ),
            None if caller_project == ProjectId::WORKSPACES => {
                let folder = caller
                    .thread_id
                    .and_then(|thread_id| self.projects.thread_folder(thread_id))
                    .ok_or_else(|| failure("thread_not_found", "This thread was deleted."))?;
                (None, None, folder)
            }
            // A chat's own folder, or where chats' folders are for one on another machine.
            None if caller.is_chat() => {
                let folder = match caller.thread_id {
                    Some(thread_id) => self.projects.thread_folder(thread_id),
                    None => self
                        .projects
                        .chats_folder()
                        .map(std::path::Path::to_path_buf),
                }
                .ok_or_else(|| failure("thread_not_found", "This thread was deleted."))?;
                (None, None, folder)
            }
            None => return Err(failure("orchestration_error", "The project was removed.")),
        };
        let caller_thread = caller
            .thread_id
            .and_then(|thread_id| self.projects.thread(thread_id));
        let caller_agent = caller_thread.and_then(|thread| thread.agent_id.clone());
        let caller_agent_name = caller_agent
            .as_ref()
            .map(|id| self.agent_name(&AgentId::new(id.clone())).to_string());
        let agents = self.advertised_agents();
        let chat = caller.is_chat().then(|| {
            let projects: Vec<Value> = self
                .projects
                .projects()
                .iter()
                .map(|project| {
                    json!({
                        "projectId": project.id.0,
                        "name": project.name().to_string(),
                        "path": project.path,
                    })
                })
                .collect();
            let changes = if self.chat_may_call(caller, "agentz_thread_launch") {
                "On this machine it can also start threads in a project (agentz_thread_launch \
                 and agentz_thread_launch_many, with project), and message, rename, pin and archive any \
                 project's threads by threadId."
            } else {
                "It can't start, message or change other threads."
            };
            json!({
                "note": format!(
                    "This thread is a chat, outside every project, working in a folder of its \
                     own. It can list and read the threads, diffs and workspaces of every \
                     project (pass project to agentz_thread_list and agentz_workspace_list; \
                     pass machine for another machine's), delegate tasks, and run terminals and \
                     commands in its folder. {changes}"
                ),
                "projects": projects,
            })
        });
        Ok(Step::Done(json!({
            "currentThreadId": caller.thread_id.map(|thread_id| thread_id.0),
            "projectId": project_id,
            "projectName": project_name,
            "projectPath": project_path,
            "chat": chat,
            "agentId": caller_agent,
            "agentName": caller_agent_name,
            "model": caller_thread.and_then(|thread| thread.model.clone()),
            "machine": self.machine_details(),
            "agents": agents,
            "features": {
                "threadManagement": true,
                "batchThreadCreation": true,
                "maxBatchThreads": MAX_BATCH_THREADS,
                "maxBatchTasks": MAX_BATCH_TASKS,
                "incrementalThreadRead": true,
                "appOwnedSubagents": true,
                "diffs": true,
                "workspaces": true,
                "terminals": true,
            },
        })))
    }

    fn machine_details(&self) -> Value {
        json!({
            "id": self.machine.id,
            "hostname": self.machine.hostname,
            "os": self.machine.os,
            "arch": self.machine.arch,
            "status": "connected",
        })
    }

    /// The agents installed here that agentZ runs, with what each and its accounts offer.
    fn advertised_agents(&self) -> Vec<Value> {
        self.registry_snapshot()
            .agents
            .iter()
            .filter(|agent| agent.install_state.is_installed())
            // Only those agentZ runs: on an account it keeps.
            .filter_map(|agent| {
                let default_account = self.accounts.get(agent.id()).new_thread_account();
                self.runs_on(agent.id(), default_account).ok()?;
                Some(agent)
            })
            .map(|agent| {
                let accounts = self.accounts.get(agent.id());
                let default_account = accounts.new_thread_account();
                let grammar = self
                    .account_description(agent.id())
                    .map(|description| description.model_grammar)
                    .unwrap_or_default();
                let agent_advertised = {
                    let settings = self.account_settings(agent.id(), default_account);
                    let preferences = self.followed_model_preferences(agent.id(), default_account);
                    fusion::advertised(&settings, &preferences, grammar)
                };
                let mut entry = agent_advertised.clone();
                entry["agentId"] = json!(agent.id().0.as_ref());
                entry["name"] = json!(agent.name().as_ref());
                entry["canRunChildTask"] = json!(true);
                // With one account there's nothing to choose, so it's listed as before. A paused
                // account takes no new threads, so it isn't offered.
                let listed = accounts.offered();
                if listed.len() > 1 {
                    entry["accounts"] = listed
                        .into_iter()
                        .map(|account| {
                            let mut entry = json!({
                                "account": account_key(account),
                                "name": accounts.name(account),
                                "isDefault": account == default_account,
                            });
                            let settings = self.account_settings(agent.id(), account);
                            let preferences = self.followed_model_preferences(agent.id(), account);
                            let offered = fusion::advertised(&settings, &preferences, grammar);
                            // The agent's own entry already names what every account offering
                            // the same gives.
                            if offered == agent_advertised {
                                entry["sameAsAgent"] = json!(true);
                            } else if let (Value::Object(offered), Some(map)) =
                                (offered, entry.as_object_mut())
                            {
                                map.extend(offered);
                            }
                            entry
                        })
                        .collect();
                }
                entry
            })
            .collect()
    }

    pub(super) fn thread_list(&self, caller: Caller, arguments: &Arguments) -> Outcome {
        // A chat lists every project's threads, or one project's.
        let project_id = if caller.is_chat() {
            self.chat_project(arguments, false)?
        } else if caller.app.is_some() {
            // Every project's, unless the call named one.
            caller.project_id
        } else {
            Some(caller.project()?)
        };
        let statuses = match arguments.array("statuses")? {
            Some(statuses) => Some(
                statuses
                    .iter()
                    .map(|status| {
                        status
                            .as_str()
                            .ok_or_else(|| invalid("statuses must be strings."))
                    })
                    .collect::<Result<Vec<_>, _>>()?,
            ),
            None => None,
        };
        let title_contains = arguments
            .string("titleContains", 256)?
            .map(|title| title.to_lowercase());
        // Those under a thread are listed in every state, unless the call names one.
        let under = arguments
            .thread_id("parentThreadId")?
            .map(|parent| self.target(caller, Some(parent)))
            .transpose()?;
        let state = match arguments.string("state", 16)? {
            Some(state) if STATES.contains(&state) => state,
            Some(state) => {
                return Err(invalid(format!(
                    "Unknown state {state}. It's one of {}.",
                    STATES.join(", ")
                )));
            }
            None if under.is_some() => "any",
            None => STATES[0],
        };
        let cursor = arguments.number("cursor")?.unwrap_or(0) as usize;
        let limit = arguments
            .number("limit")?
            .unwrap_or(DEFAULT_LIST_LIMIT)
            .clamp(1, 100) as usize;

        let listed: Vec<&projects::Thread> = match under {
            Some(parent) => self.threads_under(parent).collect(),
            None => self
                .projects
                .threads()
                .iter()
                .filter(|thread| match project_id {
                    Some(project_id) => thread.project_id == project_id,
                    None => self.projects.project(thread.project_id).is_some(),
                })
                .filter(|thread| self.is_main_thread(thread) && !thread.has_moved())
                .collect(),
        };
        let mut counts = json!({"active": 0, "snoozed": 0, "archived": 0});
        for thread in &listed {
            let count = &mut counts[self.thread_state(thread)];
            *count = json!(count.as_u64().unwrap_or_default() + 1);
        }
        let mut threads: Vec<&projects::Thread> = listed
            .into_iter()
            .filter(|thread| state == "any" || self.thread_state(thread) == state)
            .filter(|thread| {
                title_contains
                    .as_ref()
                    .is_none_or(|text| thread.title.to_lowercase().contains(text))
            })
            .filter(|thread| {
                statuses
                    .as_ref()
                    .is_none_or(|statuses| statuses.contains(&self.thread_status(thread.id)))
            })
            .collect();
        threads.sort_by_key(|thread| std::cmp::Reverse(thread.id));
        let list = pages::with_page(
            json!({
                "projectId": project_id.map(|project_id| project_id.0),
                "currentThreadId": caller.thread_id.map(|thread_id| thread_id.0),
                "state": state,
                "counts": counts,
            }),
            "threads",
            &threads,
            (cursor, limit),
            |thread| self.thread_summary(caller, thread),
        );
        Ok(Step::Done(list))
    }

    pub(super) fn thread_read(
        &mut self,
        caller: Caller,
        arguments: &Arguments,
        timed_out: bool,
    ) -> Outcome {
        let thread_id = self.target(caller, arguments.thread_id("threadId")?)?;
        let activity = match arguments.string("view", 16)? {
            None | Some("messages") => false,
            Some("activity") => true,
            Some(view) => return Err(invalid(format!("Unknown view {view}."))),
        };
        let after = arguments.number("afterPosition")?;
        // One item by its position, as a handoff names what it left out: whatever its kind.
        let position = arguments
            .number("position")?
            .map(|position| position as usize);
        let activity = activity || position.is_some();
        let limit = arguments
            .number("limit")?
            .unwrap_or(DEFAULT_READ_LIMIT)
            .clamp(1, 100) as usize;
        let max_chars = arguments
            .number("maxCharsPerItem")?
            .unwrap_or(DEFAULT_CHARS_PER_ITEM)
            .clamp(
                1,
                match caller.app {
                    Some(_) => MAX_APP_TEXT_CHARS,
                    None => MAX_CHARS_PER_ITEM,
                },
            ) as usize;

        let asked = AskedItems {
            activity,
            position,
            start: match position {
                Some(position) => position,
                None => after.map_or(0, |after| after as usize + 1),
            },
            limit: if position.is_some() { 1 } else { limit },
            max_chars,
        };

        let running = self.threads.get(&thread_id);
        if !timed_out {
            let is_loading = match running {
                Some(thread) => kept_conversations::is_loading(thread),
                // Read as it was kept, or once its agent, started for it, has its session.
                None => {
                    if let Some(kept) = self.read_kept_conversation(thread_id) {
                        return Ok(Step::Then(
                            async move {
                                let kept = kept.await;
                                Box::new(move |server: &mut Server| {
                                    if let Some(kept) = kept {
                                        return server.items_page(caller, thread_id, &kept, &asked);
                                    }
                                    server.start(thread_id)?;
                                    Ok(Step::Wait(LOAD_WAIT))
                                }) as Continuation
                            }
                            .boxed(),
                        ));
                    }
                    self.start(thread_id)?;
                    true
                }
            };
            if is_loading {
                return Ok(Step::Wait(LOAD_WAIT));
            }
        }
        let Some(thread) = self.threads.get(&thread_id) else {
            return Err(failure(
                "orchestration_error",
                "The thread's agent stopped.",
            ));
        };
        self.items_page(caller, thread_id, thread, &asked)
    }

    /// What `agentz_thread_read` answers: the thread, and a page of its `conversation`.
    fn items_page(
        &self,
        caller: Caller,
        thread_id: ThreadId,
        conversation: &ThreadView,
        asked: &AskedItems,
    ) -> Outcome {
        let AskedItems {
            activity,
            position,
            start,
            limit,
            max_chars,
        } = *asked;
        let thread = self
            .projects
            .thread(thread_id)
            .ok_or_else(|| failure("thread_not_found", "The thread was deleted."))?;
        let mut detail = self.thread_summary(caller, thread);
        if let Some(position) = position
            && position >= conversation.entries().len()
        {
            return Err(invalid(format!(
                "Thread {} has no item at position {position}: it has {}.",
                thread_id.0,
                conversation.entries().len()
            )));
        }
        let mut items = Vec::new();
        let mut bytes = 0;
        let mut has_more = false;
        for (position, entry) in conversation.entries().iter().enumerate().skip(start) {
            let item = match entry {
                Entry::UserMessage(text) => {
                    let from = conversation.prompt_sender(position);
                    let mut item = text_item(position, "user_message", text, max_chars);
                    item["createdBy"] = json!(created_by(from));
                    if let Some(app) = self.creating_app(from) {
                        item["createdByApp"] = json!(app);
                    }
                    if let Some(ThreadCreator::Thread(thread_id)) = from {
                        item["createdByThreadId"] = json!(thread_id.0);
                    }
                    item
                }
                Entry::AgentMessage(text) => text_item(position, "agent_message", text, max_chars),
                Entry::Plan => {
                    let plan: Vec<String> = conversation
                        .plan()
                        .iter()
                        .map(|item| format!("- [{}] {}", plan_status(&item.status), item.content))
                        .collect();
                    text_item(position, "plan", &plan.join("\n"), max_chars)
                }
                Entry::AgentThought(text) if activity => {
                    text_item(position, "thought", text, max_chars)
                }
                Entry::ToolCall(tool_call) if activity => {
                    // What commands print is where keys and tokens end up.
                    let mut item = match caller.only_reads() {
                        true => json!({"position": position, "type": "tool_call"}),
                        false => {
                            text_item(position, "tool_call", &tool_call.text.join("\n"), max_chars)
                        }
                    };
                    item["title"] = json!(tool_call.title);
                    item["status"] = serde_json::to_value(&tool_call.status).unwrap_or_default();
                    item["kind"] = serde_json::to_value(&tool_call.kind).unwrap_or_default();
                    item
                }
                Entry::Compaction(compaction) if activity => {
                    let mut item =
                        text_item(position, "compaction", &compaction.summary, max_chars);
                    item["status"] = serde_json::to_value(&compaction.status).unwrap_or_default();
                    item
                }
                Entry::AgentThought(_)
                | Entry::ToolCall(_)
                | Entry::Compaction(_)
                | Entry::Unloaded => continue,
            };
            // Never none, so reading on always moves on.
            bytes += serde_json::to_string(&item).map_or(0, |item| item.len());
            if items.len() == limit || (!items.is_empty() && bytes > MAX_READ_RESULT_BYTES) {
                has_more = true;
                break;
            }
            items.push(item);
        }
        if caller.app.is_some() {
            let fitting = pages::rows_within_budget(pages::shown_bytes(&detail), &items);
            has_more |= fitting < items.len();
            items.truncate(fitting);
        }
        let next_position = items.last().and_then(|item| item["position"].as_u64());
        detail["itemCount"] = json!(conversation.entries().len());
        let running = self.threads.get(&thread_id);
        let approvals = running.map_or(0, |thread| thread.pending_approvals());
        detail["pendingApprovalCount"] = json!(approvals);
        let turn_error = running.and_then(|thread| thread.turn_error());
        detail["turnError"] = json!(turn_error.map(|error| error.to_string()));
        if let Some(ConnectionStatus::Failed(error)) = running.map(|thread| thread.status()) {
            detail["error"] = json!(error.to_string());
        }
        Ok(Step::Done(json!({
            "thread": detail,
            "items": items,
            "nextPosition": next_position,
            "hasMore": has_more,
        })))
    }

    /// Starts the thread's agent for a message, or says why it can't take one. `whose` is what
    /// the caller knows it as: a "thread", or its "task".
    pub(super) fn ready_for_message(
        &mut self,
        thread_id: ThreadId,
        whose: &str,
    ) -> Result<(), Failure> {
        self.start(thread_id)?;
        let refused = |reason: &str| {
            Err(failure(
                "thread_not_sendable",
                format!("The {whose}'s agent {reason}"),
            ))
        };
        match self.thread_status(thread_id) {
            "failed" => return refused("failed to start."),
            "needs_login" => return refused("needs the user to log in."),
            _ => {}
        }
        if self
            .threads
            .get(&thread_id)
            .is_some_and(|thread| thread.lost_history().is_some())
        {
            return refused("couldn't load its conversation, and the user decides how it goes on.");
        }
        Ok(())
    }

    pub(super) fn thread_send(&mut self, caller: Caller, arguments: &Arguments) -> Outcome {
        let thread_id = self.target_to_change(caller, arguments.thread_id("threadId")?)?;
        let message = arguments
            .string("message", MAX_PROMPT_CHARS)?
            .ok_or_else(|| invalid("message is required."))?
            .to_string();
        enum SendMode {
            Auto,
            Queue,
            Restart,
        }
        let mode = match arguments.string("mode", 16)? {
            None | Some("auto") => SendMode::Auto,
            Some("queue") => SendMode::Queue,
            Some("restart") => SendMode::Restart,
            Some(mode) => return Err(invalid(format!("Unknown mode {mode}."))),
        };
        if caller.thread_id == Some(thread_id) {
            return Err(failure(
                "thread_not_sendable",
                "A thread can't send messages to itself.",
            ));
        }
        if let Some(delegated) = self
            .projects
            .thread(thread_id)
            .and_then(|thread| thread.task.as_ref())
        {
            if delegated.is_agents_own() {
                return Err(read_only_subagent(
                    thread_id,
                    delegated.parent,
                    caller.thread_id == Some(delegated.parent),
                ));
            }
            return Err(failure(
                "thread_not_sendable",
                "The thread is a delegated task. Use agentz_subthread_send, agentz_subthread_status or agentz_subthread_cancel.",
            ));
        }
        self.ready_for_message(thread_id, "thread")?;
        let from = caller.creator();
        let delivery = if !self.is_busy(thread_id) {
            self.leave_dead_connection(thread_id);
            self.update_thread(ConnectionId::Thread(thread_id), |thread| {
                thread.send_from(message, from)
            })
            .map_err(|error| failure("orchestration_error", format!("{error:#}")))?;
            "started"
        } else {
            match mode {
                SendMode::Restart => {
                    // A restart cancels the turn and sends the message once it has stopped
                    // (t3code's interrupt-and-restart).
                    self.follow_ups
                        .entry(thread_id)
                        .or_default()
                        .push_front(FollowUp {
                            text: message,
                            from,
                            task: None,
                            question: None,
                            mcp_notice: false,
                        });
                    self.update_thread(ConnectionId::Thread(thread_id), |thread| thread.cancel())
                        .map_err(|error| failure("orchestration_error", format!("{error:#}")))?;
                    "restarted"
                }
                SendMode::Auto if self.can_steer_thread(thread_id) => {
                    self.refuse_steering_into_question(thread_id)?;
                    self.steer_from_agent(thread_id, message, from)?;
                    "steered"
                }
                SendMode::Auto | SendMode::Queue => {
                    self.follow_ups
                        .entry(thread_id)
                        .or_default()
                        .push_back(FollowUp {
                            text: message,
                            from,
                            task: None,
                            question: None,
                            mcp_notice: false,
                        });
                    "queued"
                }
            }
        };
        Ok(Step::Done(json!({
            "threadId": thread_id.0,
            "delivery": delivery,
            "status": self.thread_status(thread_id),
        })))
    }

    pub(super) fn thread_wait(
        &mut self,
        caller: Caller,
        arguments: &Arguments,
        timed_out: bool,
    ) -> Outcome {
        let thread_id = self.target(caller, arguments.thread_id("threadId")?)?;
        if caller.thread_id == Some(thread_id) {
            return Err(invalid("A thread can't wait for itself."));
        }
        // Its end is announced to the caller, which ends its turn rather than waiting.
        if let Some(delegated) = self
            .projects
            .thread(thread_id)
            .and_then(|thread| thread.task.as_ref())
            && caller.thread_id == Some(delegated.parent)
            && !delegated.is_agents_own()
        {
            let mut result = self.task_result(thread_id, false);
            result["note"] = json!(END_TURN_NOTE);
            return Ok(Step::Done(result));
        }
        let timeout = arguments
            .number("timeoutMs")?
            .map_or(DEFAULT_WAIT, Duration::from_millis)
            .min(MAX_WAIT);
        if self.is_busy(thread_id) && !timed_out {
            return Ok(Step::Wait(timeout));
        }
        if !self.threads.contains_key(&thread_id)
            && let Some(kept) = self.read_kept_conversation(thread_id)
        {
            return Ok(Step::Then(
                async move {
                    let kept = kept.await;
                    Box::new(move |server: &mut Server| {
                        Ok(Step::Done(server.waited_result(thread_id, kept.as_ref())))
                    }) as Continuation
                }
                .boxed(),
            ));
        }
        let thread = self.threads.get(&thread_id).map(|thread| &**thread);
        Ok(Step::Done(self.waited_result(thread_id, thread)))
    }

    /// What `agentz_thread_wait` answers: how the thread stands and the last its agent said.
    fn waited_result(&self, thread_id: ThreadId, conversation: Option<&ThreadView>) -> Value {
        let (last_message, truncated) = conversation
            .and_then(|conversation| last_agent_message(conversation.entries()))
            .map(|message| truncate(message, MAX_LAST_MESSAGE_CHARS))
            .map_or((None, false), |(message, truncated)| {
                (Some(message), truncated)
            });
        json!({
            "threadId": thread_id.0,
            "status": self.thread_status(thread_id),
            "timedOut": self.is_busy(thread_id),
            "lastAgentMessage": last_message,
            "lastAgentMessageTruncated": truncated,
            "turnError": self
                .threads
                .get(&thread_id)
                .and_then(|thread| thread.turn_error())
                .map(|error| error.to_string()),
        })
    }

    pub(super) fn thread_interrupt(&mut self, caller: Caller, arguments: &Arguments) -> Outcome {
        let thread_id = self.target_to_change(caller, arguments.thread_id("threadId")?)?;
        if caller.thread_id == Some(thread_id) {
            return Err(failure(
                "thread_not_interruptible",
                "A thread can't interrupt itself.",
            ));
        }
        self.stop_requested(thread_id);
        if arguments.bool("withSubthreads")?.unwrap_or(false) {
            self.cancel_subthreads(thread_id);
        }
        let dropped = self.keep_only_notices(thread_id);
        let working = self
            .threads
            .get(&thread_id)
            .is_some_and(|thread| thread.is_working());
        if working {
            self.close_stopped_turns_secrets(thread_id);
            self.update_thread(ConnectionId::Thread(thread_id), |thread| thread.cancel())
                .map_err(|error| failure("orchestration_error", format!("{error:#}")))?;
        }
        Ok(Step::Done(json!({
            "threadId": thread_id.0,
            "status": if working { "interrupt_requested" } else { "no_active_run" },
            "droppedQueuedMessages": dropped,
        })))
    }

    pub(super) fn thread_update(&mut self, caller: Caller, arguments: &Arguments) -> Outcome {
        let thread_id = match arguments.thread_id("threadId")? {
            Some(thread_id) => self.target_to_change(caller, Some(thread_id))?,
            None => self.target_to_change(caller, caller.thread_id)?,
        };
        match arguments.string("action", 32)? {
            None | Some("rename") => {}
            Some(action) => return Err(invalid(format!("Unknown action {action}."))),
        }
        let title = arguments
            .string("title", MAX_TITLE_CHARS)?
            .ok_or_else(|| invalid("title is required to rename."))?
            .to_string();
        self.projects.set_custom_title(thread_id, title.clone());
        Ok(Step::Done(json!({
            "threadId": thread_id.0,
            "title": title,
        })))
    }

    pub(super) fn thread_organize(&mut self, caller: Caller, arguments: &Arguments) -> Outcome {
        let thread_id = match arguments.thread_id("threadId")? {
            Some(thread_id) => self.target_to_change(caller, Some(thread_id))?,
            None => self.target_to_change(caller, caller.thread_id)?,
        };
        match arguments.string("action", 32)? {
            Some("pin") => self
                .projects
                .pin_thread(thread_id, None)
                .map_err(|error| invalid(error.to_string()))?,
            Some("unpin") => self.projects.unpin_thread(thread_id),
            Some("archive") => {
                self.projects.archive_thread(thread_id);
                self.thread_archived();
            }
            Some("unarchive") => self.projects.unarchive_thread(thread_id),
            Some(action) => return Err(invalid(format!("Unknown action {action}."))),
            None => {
                return Err(invalid(
                    "action is required: pin, unpin, archive or unarchive.",
                ));
            }
        }
        let thread = self.projects.thread(thread_id);
        Ok(Step::Done(json!({
            "threadId": thread_id.0,
            "pinned": thread.is_some_and(Thread::is_pinned),
            "state": thread.map(|thread| self.thread_state(thread)),
        })))
    }

    pub(super) fn thread_diff_tool(&mut self, caller: Caller, arguments: &Arguments) -> Outcome {
        let thread_id = self.target(
            caller,
            arguments.thread_id("threadId")?.or(caller.thread_id),
        )?;
        let scope = match arguments.string("scope", 16)? {
            None | Some("all") => DiffScope::All,
            Some("latest_turn") => DiffScope::LatestTurn,
            Some(scope) => return Err(invalid(format!("Unknown scope {scope}."))),
        };
        let include_patch = match arguments.string("format", 16)? {
            None | Some("patch") => true,
            Some("files") => false,
            Some(format) => return Err(invalid(format!("Unknown format {format}."))),
        };
        let max_chars = arguments
            .number("maxChars")?
            .unwrap_or(DEFAULT_PATCH_CHARS)
            .clamp(
                1,
                match caller.app {
                    Some(_) => MAX_APP_TEXT_CHARS,
                    None => MAX_PATCH_CHARS,
                },
            ) as usize;
        let checkpoints = self
            .checkpoints(thread_id)
            .ok_or_else(|| failure("thread_not_found", "The thread was deleted."))?;
        Ok(Step::Background(
            async move {
                let diff = checkpoints
                    .diff(scope)
                    .await
                    .map_err(|error| failure("orchestration_error", format!("{error:#}")))?;
                let files: Vec<Value> = agentz_protocol::diff::parse_patch(&diff.patch)
                    .into_iter()
                    .map(|file| {
                        json!({
                            "path": file.path,
                            "oldPath": file.old_path,
                            "change": match file.change {
                                FileChange::Added => "added",
                                FileChange::Deleted => "deleted",
                                FileChange::Modified => "modified",
                                FileChange::Renamed => "renamed",
                            },
                            "binary": file.binary,
                            "additions": file.additions,
                            "deletions": file.deletions,
                        })
                    })
                    .collect();
                let status = match diff.status {
                    DiffStatus::Ready => "ready",
                    DiffStatus::NotRepository => "not_repository",
                    DiffStatus::NoTurns => "no_turns",
                };
                let mut result = json!({
                    "threadId": thread_id.0,
                    "status": status,
                    "scope": match scope {
                        DiffScope::LatestTurn => "latest_turn",
                        DiffScope::All
                        | DiffScope::Turn(_)
                        | DiffScope::WorkingTree
                        | DiffScope::Branch
                        | DiffScope::AgainstBase => "all",
                    },
                    "turns": diff.turns,
                    "files": files,
                    "truncated": diff.truncated,
                });
                if include_patch {
                    let (patch, cut) = truncate(&diff.patch, max_chars);
                    result["patch"] = json!(patch);
                    result["truncated"] = json!(diff.truncated || cut);
                }
                Ok(result)
            }
            .boxed(),
        ))
    }
}
