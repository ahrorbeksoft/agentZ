//! Agent control across machines. A server only knows its own machine, so calls naming
//! another one go through the app, which reaches every machine: it sends each server its other
//! machines and the projects it combines with the server's ([`Peers`]), and runs relayed calls
//! there for the combined project's checkout ([`RelayToolCall`]). Without the app open, other
//! machines are out of reach.
//!
//! Threads keep living on their own machine. A task delegated to another machine works in a
//! thread there whose parent is the delegating thread ([`Task::parent_machine`]), and a
//! subthread with no agent stands for it under the parent ([`Task::runs_on`]). The parent's
//! server asks there how it's going while the app is open ([`Server::poll_remote_tasks`]), so
//! the parent waits for it, hears of its end and cancels it as any task's.
//!
//! Terminals at a machine's folders, commands and adding a project need no project, so they
//! reach every machine the app does: an agent can clone a repository there and add it, and
//! once the app combines it with the caller's project, the rest of the tools work there too.

use std::collections::BTreeSet;
use std::path::PathBuf;
use std::time::{Duration, Instant, SystemTime};

use agentz_protocol::agents::AgentId;
use agentz_protocol::artifacts::ArtifactReply;
use agentz_protocol::{Event, PeerMachine, Peers, RelayToolCall, ServerMessage, ToolResult};
use collections::{HashMap, HashSet};
use futures::FutureExt as _;
use futures::channel::oneshot;
use futures::future::{BoxFuture, join_all};
use projects::{ProjectId, RemoteThread, Task, TaskEnd, TaskOutcome, ThreadId};
use serde_json::{Map, Value, json};

use super::{
    Arguments, Caller, Continuation, Delegated, Delegation, Failure, Outcome, Server, Step,
    failure, invalid,
};
use crate::server::ClientId;

/// The tools that take `machine`, run on that machine's checkout of the project, or for
/// [`MACHINE_TOOLS`], on the machine.
pub(super) const RELAYED_TOOLS: [&str; 22] = [
    "agentz_agent_capabilities",
    "agentz_usage_limits",
    "agentz_thread_list",
    "agentz_thread_read",
    "agentz_thread_launch",
    "agentz_thread_launch_many",
    "agentz_thread_send",
    "agentz_thread_wait",
    "agentz_thread_interrupt",
    "agentz_thread_update",
    "agentz_thread_organize",
    "agentz_thread_diff",
    "agentz_subthread_start",
    "agentz_workspace_list",
    "agentz_terminal_list",
    "agentz_terminal_start",
    "agentz_terminal_send",
    "agentz_terminal_read",
    "agentz_terminal_wait",
    "agentz_command_run",
    "agentz_project_add",
    "agentz_artifact_read",
];

/// The relayed tools that also work on a machine without the caller's project: terminals at
/// the machine's folders, commands, adding a project, reading an artifact, and the accounts'
/// usage. The project's checkout goes along when there is one, for its terminals and
/// as commands' folder.
pub(super) const MACHINE_TOOLS: [&str; 9] = [
    "agentz_usage_limits",
    "agentz_terminal_list",
    "agentz_terminal_start",
    "agentz_terminal_send",
    "agentz_terminal_read",
    "agentz_terminal_wait",
    "agentz_command_run",
    "agentz_project_add",
    "agentz_artifact_read",
];

/// How long adding a project on another machine waits for the app to combine it with the
/// caller's, when it's the same repository.
#[cfg(not(test))]
const COMBINE_WAIT: Duration = Duration::from_secs(10);
#[cfg(test)]
const COMBINE_WAIT: Duration = Duration::from_secs(2);

/// The list asks machines the caller didn't name, so one that doesn't answer is left out
/// rather than holding up the rest.
#[cfg(not(test))]
pub(super) const LIST_RELAY_TIMEOUT: Duration = Duration::from_secs(10);
#[cfg(test)]
pub(super) const LIST_RELAY_TIMEOUT: Duration = Duration::from_secs(2);

/// How often the tasks delegated to other machines are asked about there.
#[cfg(not(test))]
pub(in crate::server) const REMOTE_TASK_POLL_INTERVAL: Duration = Duration::from_secs(5);
#[cfg(test)]
pub(in crate::server) const REMOTE_TASK_POLL_INTERVAL: Duration = Duration::from_millis(200);

/// A poll that gets no answer is given up on, and asked again next time.
const REMOTE_TASK_POLL_TIMEOUT: Duration = Duration::from_secs(30);

/// The thread statuses and work states a task on another machine reports with `agentz_subthread_status`.
const THREAD_STATUSES: [&str; 8] = [
    "failed",
    "needs_login",
    "waiting_for_approval",
    "waiting_for_input",
    "running",
    "queued",
    "starting",
    "idle",
];
const WORK_STATES: [&str; 2] = ["working", "waiting_for_children"];

/// Codes a relayed failure keeps; others become `orchestration_error`.
const FAILURE_CODES: [&str; 20] = [
    "account_unavailable",
    "effort_unavailable",
    "invalid_request",
    "operation_failed",
    "orchestration_error",
    "project_not_found",
    "thread_not_found",
    "already_in_workspace",
    "capability_denied",
    "handoff_in_progress",
    "model_unavailable",
    "not_in_pasture",
    "parent_not_active",
    "provider_unavailable",
    "task_not_found",
    "terminal_exited",
    "thread_not_interruptible",
    "thread_not_sendable",
    "machine_unavailable",
    "no_active_run",
];

#[derive(Default)]
pub(in crate::server) struct Relays {
    /// What each app client sent, the latest last; that one relays.
    peers: Vec<(ClientId, Peers)>,
    pending: HashMap<u64, (ClientId, oneshot::Sender<ToolResult>)>,
    /// Pages served here that asked another machine for an artifact
    /// ([`Event::RelayArtifact`]), waiting for its [`Request::ArtifactRelayed`].
    artifact_pending: HashMap<u64, (ClientId, oneshot::Sender<Result<ArtifactReply, String>>)>,
    /// The commands other machines' calls run here, by the key each came with: dropped, they
    /// stop ([`agentz_protocol::Request::StopRelayedCommand`]).
    commands: HashMap<String, oneshot::Sender<()>>,
    next_id: u64,
    /// Told when the peers change.
    peer_waiters: Vec<oneshot::Sender<()>>,
    /// How each task delegated to another machine was doing when last asked, by the
    /// subthread that stands for it here ([`Task::runs_on`]).
    remote_tasks: HashMap<ThreadId, RemoteTask>,
    /// The questions each such task's agent waits on there, by their ids there, so its parent
    /// here is woken to them as to a task's here (t3code's #57006).
    remote_questions: HashMap<ThreadId, Vec<u64>>,
    /// The tasks being asked about now.
    polling: HashSet<ThreadId>,
}

/// A task on another machine, as its server last described it.
#[derive(Clone, Copy)]
pub(in crate::server) struct RemoteTask {
    pub(super) thread_status: &'static str,
    pub(super) work_state: &'static str,
    /// Its agent waits for a permission (`pendingApproval`), which it can't go on without.
    pub(super) asks_approval: bool,
}

impl Relays {
    pub(super) fn remote_task(&self, task: ThreadId) -> Option<RemoteTask> {
        self.remote_tasks.get(&task).copied()
    }

    /// The questions a task on another machine waits on there, as last asked.
    pub(super) fn remote_questions(&self, task: ThreadId) -> Vec<u64> {
        self.remote_questions
            .get(&task)
            .cloned()
            .unwrap_or_default()
    }

    pub(in crate::server) fn set_peers(&mut self, client: ClientId, peers: Peers) {
        self.peers.retain(|(other, _)| *other != client);
        self.peers.push((client, peers));
        for waiter in self.peer_waiters.drain(..) {
            // The call waiting may have gone meanwhile.
            waiter.send(()).ok();
        }
    }

    fn peers_changed(&mut self) -> oneshot::Receiver<()> {
        self.peer_waiters.retain(|waiter| !waiter.is_canceled());
        let (sender, receiver) = oneshot::channel();
        self.peer_waiters.push(sender);
        receiver
    }

    /// The projects any app combines with checkouts on other machines.
    pub(in crate::server) fn combined_projects(&self) -> BTreeSet<ProjectId> {
        self.peers
            .iter()
            .flat_map(|(_, peers)| &peers.checkouts)
            .filter(|checkouts| !checkouts.checkouts.is_empty())
            .map(|checkouts| checkouts.project_id)
            .collect()
    }

    /// The project's checkouts the app combines with it.
    fn checkouts(&self, project_id: Option<ProjectId>) -> Option<&agentz_protocol::PeerCheckouts> {
        let project_id = project_id?;
        self.latest()?
            .1
            .checkouts
            .iter()
            .find(|checkouts| checkouts.project_id == project_id)
    }

    /// The machines where the app combines the project with a checkout, each once.
    pub(super) fn checkout_machines(&self, project_id: Option<ProjectId>) -> Vec<String> {
        let mut machines: Vec<String> = Vec::new();
        for checkout in self
            .checkouts(project_id)
            .into_iter()
            .flat_map(|checkouts| &checkouts.checkouts)
        {
            if !machines.contains(&checkout.machine) {
                machines.push(checkout.machine.clone());
            }
        }
        machines
    }

    /// Whether the app combines the project with a checkout on that machine.
    pub(super) fn has_checkout(&self, project_id: Option<ProjectId>, machine: &str) -> bool {
        self.checkouts(project_id).is_some_and(|checkouts| {
            checkouts
                .checkouts
                .iter()
                .any(|checkout| checkout.machine.eq_ignore_ascii_case(machine))
        })
    }

    pub(in crate::server) fn finish(&mut self, relay_id: u64, result: ToolResult) {
        if let Some((_, sender)) = self.pending.remove(&relay_id) {
            // The call's caller may have gone meanwhile.
            sender.send(result).ok();
        }
    }

    /// Dropping the client's relays fails the calls waiting on them.
    pub(in crate::server) fn client_gone(&mut self, client: ClientId) {
        self.peers.retain(|(other, _)| *other != client);
        self.pending.retain(|_, (owner, _)| *owner != client);
        let asked: Vec<u64> = self
            .artifact_pending
            .iter()
            .filter(|(_, (owner, _))| *owner == client)
            .map(|(relay_id, _)| *relay_id)
            .collect();
        for relay_id in asked {
            self.finish_artifact(relay_id, Err("agentZ went away.".to_string()));
        }
    }

    /// A command another machine's call runs here: resolves once that call is gone.
    pub(super) fn start_command(&mut self, command: String) -> oneshot::Receiver<()> {
        self.commands.retain(|_, running| !running.is_canceled());
        let (running, stopped) = oneshot::channel();
        self.commands.insert(command, running);
        stopped
    }

    pub(in crate::server) fn stop_command(&mut self, command: &str) {
        self.commands.remove(command);
    }

    /// The client that relays, when an app is connected.
    pub(in crate::server) fn latest_client(&self) -> Option<ClientId> {
        self.latest().map(|(client, _)| client)
    }

    /// What the relaying app last sent ([`Peers::is_remote`] included), when it did.
    pub(in crate::server) fn latest_peers(&self) -> Option<&Peers> {
        self.latest().map(|(_, peers)| peers)
    }

    /// Whether the app reaches a machine of this name and it's online.
    pub(in crate::server) fn machine_online(&self, machine: &str) -> bool {
        self.latest().is_some_and(|(_, peers)| {
            peers
                .machines
                .iter()
                .any(|peer| peer.name.eq_ignore_ascii_case(machine) && peer.online)
        })
    }

    /// The app's other machines, for the artifacts page, and what it calls this one.
    pub(in crate::server) fn machines(&self) -> (Option<String>, Vec<PeerMachine>) {
        match self.latest() {
            Some((_, peers)) => (Some(peers.this_machine.clone()), peers.machines.clone()),
            None => (None, Vec::new()),
        }
    }

    pub(in crate::server) fn start_artifact_relay(
        &mut self,
        client: ClientId,
        answer: oneshot::Sender<Result<ArtifactReply, String>>,
    ) -> u64 {
        self.next_id += 1;
        self.artifact_pending.insert(self.next_id, (client, answer));
        self.next_id
    }

    pub(in crate::server) fn finish_artifact(
        &mut self,
        relay_id: u64,
        result: Result<ArtifactReply, String>,
    ) {
        if let Some((_, answer)) = self.artifact_pending.remove(&relay_id) {
            answer.send(result).ok();
        }
    }

    fn latest(&self) -> Option<(ClientId, &Peers)> {
        self.peers.last().map(|(client, peers)| (*client, peers))
    }

    pub(in crate::server) fn is_this_machine(&self, machine: &str) -> bool {
        self.latest()
            .is_some_and(|(_, peers)| peers.this_machine.eq_ignore_ascii_case(machine))
    }
}

/// A task checked to start on another machine ([`Server::prepare_elsewhere`]).
pub(super) struct RemoteDelegation {
    target: Target,
    arguments: Map<String, Value>,
    prompt: String,
    agent_id: Option<String>,
    delegation: Delegation,
}

/// What a task started on another machine does here once that machine answers: add the
/// subthread that stands for it under the parent, or fail.
pub(super) type StartedElsewhere =
    Box<dyn FnOnce(&mut Server, ThreadId) -> Result<ThreadId, Failure> + Send>;

/// Where a relayed call runs.
pub(super) struct Target {
    pub(super) client: ClientId,
    pub(super) machine: String,
    /// The project's checkout there; `None` for [`MACHINE_TOOLS`] on a machine without it.
    path: Option<PathBuf>,
    /// A chat's call, which needs no project there ([`RelayToolCall::from_chat`]).
    from_chat: bool,
}

impl Server {
    /// Runs the call on the machine it names, when that's another one.
    pub(super) fn relay_if_elsewhere(
        &mut self,
        caller: Caller,
        name: &str,
        arguments: &Arguments,
    ) -> Option<Outcome> {
        let machine = match arguments.string("machine", 256) {
            Ok(Some(machine)) => machine,
            Ok(None) => return None,
            Err(failure) => return Some(Err(failure)),
        };
        if !self.is_other_machine(machine) {
            return None;
        }
        if !RELAYED_TOOLS.contains(&name)
            || (caller.is_chat() && !super::CHAT_RELAYED_TOOLS.contains(&name))
        {
            return Some(Err(invalid(format!("{name} only works on this machine."))));
        }
        // Delegating keeps a subthread here for the task, so it takes machine itself.
        if name == "agentz_subthread_start" {
            return None;
        }
        let needs_project = !MACHINE_TOOLS.contains(&name) && !caller.is_chat();
        let target = match self.relay_target(caller, machine, needs_project) {
            Ok(target) => target,
            Err(failure) => return Some(Err(failure)),
        };
        let mut arguments = arguments.0.clone();
        arguments.remove("machine");
        // A project named here is the checkout the call goes to; ids are per machine.
        if !caller.is_chat() {
            arguments.remove("project");
        }
        // The other machine has no calling thread to take the agent from.
        if let Some(agent_id) = caller
            .thread_id
            .and_then(|thread_id| self.projects.thread(thread_id))
            .and_then(|thread| thread.agent_id.clone())
        {
            let launches: Vec<&mut Map<String, Value>> = match name {
                "agentz_thread_launch" => vec![&mut arguments],
                "agentz_thread_launch_many" => arguments
                    .get_mut("threads")
                    .and_then(Value::as_array_mut)
                    .into_iter()
                    .flatten()
                    .filter_map(Value::as_object_mut)
                    .collect(),
                _ => Vec::new(),
            };
            for launch in launches {
                if launch.get("agentId").is_none_or(Value::is_null) {
                    launch.insert("agentId".into(), json!(agent_id));
                }
            }
        }
        // The other machine's server can't tell which of its checkouts the caller works in.
        if name == "agentz_command_run"
            && !arguments.contains_key("folder")
            && let Some(path) = &target.path
        {
            arguments.insert("folder".into(), json!(path));
        }
        Some(if name == "agentz_project_add" {
            Ok(self.add_project_elsewhere(caller, target, arguments))
        } else if name == "agentz_command_run" {
            Ok(self.command_run_elsewhere(target, arguments))
        } else if name == "agentz_artifact_read" {
            let folder = self.data_dir.join("artifacts").join("fetched");
            let machine = target.machine.clone();
            let read = self.relay(target, name, Value::Object(arguments));
            Ok(Step::Background(
                async move {
                    super::artifact_tools::keep_fetched_file(folder, machine, read.await?).await
                }
                .boxed(),
            ))
        } else {
            Ok(Step::Background(self.relay(
                target,
                name,
                Value::Object(arguments),
            )))
        })
    }

    /// The machine the call names, and the caller's project's checkout there, which only
    /// `needs_project` calls must have.
    pub(super) fn relay_target(
        &self,
        caller: Caller,
        machine: &str,
        needs_project: bool,
    ) -> Result<Target, Failure> {
        let Some((client, peers)) = self.relays.latest() else {
            return Err(failure(
                "machine_unavailable",
                "Other machines are reached through the agentZ app, which isn't connected.",
            ));
        };
        let Some(known) = peers
            .machines
            .iter()
            .find(|known| known.name.eq_ignore_ascii_case(machine))
        else {
            let names: Vec<&str> = std::iter::once(peers.this_machine.as_str())
                .chain(peers.machines.iter().map(|known| known.name.as_str()))
                .collect();
            return Err(invalid(format!(
                "There's no machine named {machine}. Machines: {}.",
                names.join(", ")
            )));
        };
        if !known.online {
            return Err(failure(
                "machine_unavailable",
                format!("{} isn't connected.", known.name),
            ));
        }
        let path = self
            .relays
            .checkouts(caller.project_id)
            .and_then(|checkouts| {
                checkouts
                    .checkouts
                    .iter()
                    .find(|checkout| checkout.machine.eq_ignore_ascii_case(&known.name))
            })
            .map(|checkout| checkout.path.clone());
        if path.is_none() && needs_project {
            return Err(failure(
                "capability_denied",
                format!(
                    "This project isn't on {}. Clone its repository there in a terminal \
                     (agentz_terminal_start with machine and folder) and add it with \
                     agentz_project_add first.",
                    known.name
                ),
            ));
        }
        Ok(Target {
            client,
            machine: known.name.clone(),
            path,
            from_chat: caller.is_chat(),
        })
    }

    /// Asks the app to run the call there; the answer is tagged with the machine.
    pub(super) fn relay(
        &mut self,
        target: Target,
        name: &str,
        arguments: Value,
    ) -> BoxFuture<'static, Result<Value, Failure>> {
        let relay_id = self.relays.next_id;
        self.relays.next_id += 1;
        let (sender, receiver) = oneshot::channel();
        self.relays
            .pending
            .insert(relay_id, (target.client, sender));
        self.send(
            target.client,
            ServerMessage::Event(Event::RelayToolCall(RelayToolCall {
                relay_id,
                machine: target.machine.clone(),
                path: target.path,
                from_chat: target.from_chat,
                name: name.to_string(),
                arguments,
            })),
        );
        let machine = target.machine;
        async move {
            let result = receiver.await.map_err(|_| {
                failure(
                    "machine_unavailable",
                    format!("The agentZ app stopped relaying to {machine}."),
                )
            })?;
            if result.is_error {
                return Err(relayed_failure(&result.value, &machine));
            }
            Ok(with_machine(result.value, &machine))
        }
        .boxed()
    }

    /// Whether the call's `machine` names another machine than this one.
    pub(super) fn is_other_machine(&self, machine: &str) -> bool {
        !self.relays.is_this_machine(machine) && !machine.eq_ignore_ascii_case("this machine")
    }

    /// A task for another machine, checked: its server starts the task's thread with this
    /// thread as its parent and this thread's mode, and a subthread here stands for it,
    /// followed as any task is.
    pub(super) fn prepare_elsewhere(
        &self,
        caller: Caller,
        parent: ThreadId,
        machine: &str,
        arguments: &Arguments,
        prompt: String,
        delegation: Delegation,
    ) -> Result<Delegated, Failure> {
        let target = self.relay_target(caller, machine, true)?;
        let mut arguments = arguments.0.clone();
        arguments.remove("machine");
        // The other machine has no calling thread to take the agent from.
        let agent_id = arguments
            .get("agentId")
            .and_then(Value::as_str)
            .map(String::from)
            .or_else(|| {
                caller
                    .thread_id
                    .and_then(|thread_id| self.projects.thread(thread_id))
                    .and_then(|thread| thread.agent_id.clone())
            });
        if let Some(agent_id) = &agent_id {
            arguments.insert("agentId".into(), json!(agent_id));
        }
        arguments.insert("task".into(), json!(prompt));
        match &delegation.client_request_id {
            Some(request_id) => arguments.insert("clientRequestId".into(), json!(request_id)),
            None => arguments.remove("clientRequestId"),
        };
        let this_machine = self
            .relays
            .latest()
            .map(|(_, peers)| peers.this_machine.clone())
            .unwrap_or_default();
        let (mode, mode_option) = match &agent_id {
            Some(agent_id) => self.caller_mode(caller, &AgentId::new(agent_id.clone())),
            None => (None, None),
        };
        arguments.insert("parentThreadId".into(), json!(parent.0));
        arguments.insert("parentMachine".into(), json!(this_machine));
        if let Some(mode) = mode {
            arguments.insert("parentMode".into(), json!(mode.0.to_string()));
        }
        if let Some((config_id, value)) = mode_option {
            arguments.insert(
                "parentModeOption".into(),
                json!({"configId": config_id.0.to_string(), "value": value}),
            );
        }
        Ok(Delegated::Elsewhere(RemoteDelegation {
            target,
            arguments,
            prompt,
            agent_id,
            delegation,
        }))
    }

    /// Asks the other machine to start the task; once it answers, the subthread that stands
    /// for it is added under the parent.
    pub(super) fn start_elsewhere(
        &mut self,
        remote: RemoteDelegation,
    ) -> BoxFuture<'static, StartedElsewhere> {
        let RemoteDelegation {
            target,
            arguments,
            prompt,
            agent_id,
            delegation,
        } = remote;
        let machine = target.machine.clone();
        let delegated = self.relay(target, "agentz_subthread_start", Value::Object(arguments));
        async move {
            let delegated = delegated.await;
            Box::new(move |server: &mut Server, parent: ThreadId| {
                let delegated = delegated?;
                let thread = delegated["threadId"]
                    .as_u64()
                    .map(ThreadId)
                    .ok_or_else(|| {
                        failure(
                            "orchestration_error",
                            format!("{machine} didn't say which task it started."),
                        )
                    })?;
                let task = Task {
                    runs_on: Some(RemoteThread { machine, thread }),
                    ..delegation.task(parent, prompt)
                };
                let task = server
                    .projects
                    .add_subthread(task, agent_id)
                    .ok_or_else(|| failure("thread_not_found", "This thread was deleted."))?;
                server.apply_remote_task(task, &delegated);
                Ok(task)
            }) as StartedElsewhere
        }
        .boxed()
    }

    /// Sends more work to a task on another machine, as `agentz_subthread_send` there: an ended one runs
    /// again, so the subthread here is followed again until it ends once more.
    pub(super) fn task_send_elsewhere(&mut self, task: ThreadId, arguments: &Arguments) -> Outcome {
        let (target, thread) = self.remote_task_target(task).ok_or_else(|| {
            failure(
                "task_not_found",
                format!("This thread has no task {}.", task.0),
            )
        })??;
        let mut arguments = arguments.0.clone();
        arguments.insert("threadId".into(), json!(thread.0));
        let sent = self.relay(target, "agentz_subthread_send", Value::Object(arguments));
        Ok(Step::Then(
            async move {
                let sent = sent.await;
                Box::new(move |server: &mut Server| -> Outcome {
                    let mut sent = sent?;
                    server.reopen_task(task);
                    server.projects.set_thread_working(task, true);
                    // Its id there means nothing to the parent; this one is the task's.
                    sent["threadId"] = json!(task.0);
                    Ok(Step::Done(sent))
                }) as Continuation
            }
            .boxed(),
        ))
    }

    /// Asks the machines the unfinished tasks delegated there run on how they're going, while
    /// the app is there to relay. One out of reach is asked again next time.
    pub(in crate::server) fn poll_remote_tasks(&mut self) {
        let unfinished: Vec<ThreadId> = self
            .projects
            .threads()
            .iter()
            .filter(|thread| {
                thread
                    .task
                    .as_ref()
                    .is_some_and(|task| task.runs_on.is_some() && task.outcome.is_none())
            })
            .map(|thread| thread.id)
            .collect();
        self.relays
            .remote_tasks
            .retain(|task, _| unfinished.contains(task));
        self.relays
            .remote_questions
            .retain(|task, _| unfinished.contains(task));
        for task in unfinished {
            if self.relays.polling.contains(&task) {
                continue;
            }
            let Some(Ok((target, thread))) = self.remote_task_target(task) else {
                continue;
            };
            self.relays.polling.insert(task);
            let status = self.relay(
                target,
                "agentz_subthread_status",
                json!({"threadId": thread.0}),
            );
            let status = async move {
                tokio::time::timeout(REMOTE_TASK_POLL_TIMEOUT, status)
                    .await
                    .unwrap_or_else(|_| Err(failure("machine_unavailable", "No answer.")))
            };
            self.spawn_then(status, move |server, status| {
                server.relays.polling.remove(&task);
                match status {
                    Ok(status) => server.apply_remote_task(task, &status),
                    // Its thread there was deleted, so it won't end.
                    Err(failure) if failure.code == "task_not_found" => {
                        server.end_remote_task(task, TaskEnd::Failed, Some(failure.message))
                    }
                    Err(failure) => {
                        log::debug!(
                            "couldn't ask how task {} is going: {}",
                            task.0,
                            failure.message
                        )
                    }
                }
            });
        }
    }

    /// What the task's machine says of it, there under its own id: its title, model and
    /// state, and once it's over, its outcome, which ends the subthread here.
    fn apply_remote_task(&mut self, task: ThreadId, remote: &Value) {
        if let Some(title) = remote["title"].as_str() {
            self.projects.rename_thread(task, title.to_string());
        }
        if let Some(model) = remote["model"].as_str() {
            self.projects.set_thread_model(task, model.to_string());
        }
        if let Some(end) = remote["status"].as_str().and_then(TaskEnd::parse) {
            let summary = remote["summary"].as_str().map(String::from);
            return self.end_remote_task(task, end, summary);
        }
        let known = |value: &Value, known: &[&'static str]| {
            let value = value.as_str()?;
            known.iter().copied().find(|known| *known == value)
        };
        let thread_status = known(&remote["threadStatus"], &THREAD_STATUSES).unwrap_or("running");
        let work_state = known(&remote["workState"], &WORK_STATES).unwrap_or("working");
        self.relays.remote_tasks.insert(
            task,
            RemoteTask {
                thread_status,
                work_state,
                asks_approval: !remote["pendingApproval"].is_null(),
            },
        );
        let questions: Vec<u64> = remote["pendingRequestIds"]
            .as_array()
            .map(|ids| ids.iter().filter_map(Value::as_u64).collect())
            .unwrap_or_default();
        self.relays.remote_questions.insert(task, questions);
        // Its parent shows it working, or asking, as for a subthread here.
        self.projects.set_thread_working(task, true);
        self.projects
            .set_thread_blocked(task, thread_status == "waiting_for_approval");
        self.projects
            .set_thread_awaiting_input(task, thread_status == "waiting_for_input");
    }

    fn end_remote_task(&mut self, task: ThreadId, end: TaskEnd, summary: Option<String>) {
        self.relays.remote_tasks.remove(&task);
        self.relays.remote_questions.remove(&task);
        self.projects.update_task(task, |task| {
            task.outcome.get_or_insert(TaskOutcome {
                summary_cut: false,
                end,
                summary,
                ended_at: SystemTime::now(),
            });
        });
        self.projects.set_thread_blocked(task, false);
        self.projects.set_thread_awaiting_input(task, false);
        self.projects.set_thread_working(task, false);
    }

    /// Where a task delegated to another machine runs, and its thread there; `None` for a
    /// task on this machine.
    fn remote_task_target(&self, task: ThreadId) -> Option<Result<(Target, ThreadId), Failure>> {
        let thread = self.projects.thread(task)?;
        let runs_on = thread.runs_on()?;
        let caller = Caller {
            project_id: Some(thread.project_id),
            thread_id: None,
            relayed: false,
            named_project: false,
            from_cli: false,
            app: None,
        };
        Some(
            self.relay_target(caller, &runs_on.machine, true)
                .map(|target| (target, runs_on.thread)),
        )
    }

    /// `agentz_thread_questions` on a task delegated to another machine, by its id here: asked
    /// there of its thread, and answered with this id, the one its parent knows.
    pub(super) fn pending_request_elsewhere(
        &mut self,
        task: ThreadId,
        arguments: &Arguments,
    ) -> Option<Outcome> {
        let (target, thread) = match self.remote_task_target(task)? {
            Ok(target) => target,
            Err(failure) => return Some(Err(failure)),
        };
        let mut arguments = arguments.0.clone();
        arguments.insert("threadId".into(), json!(thread.0));
        let answer = self.relay(target, "agentz_thread_questions", Value::Object(arguments));
        Some(Ok(Step::Background(
            async move {
                let mut answer = answer.await.map_err(|mut failure| {
                    // Its message there names the thread by its id there.
                    failure.message = failure.message.replace(
                        &format!("Thread {} ", thread.0),
                        &format!("Task {} ", task.0),
                    );
                    failure
                })?;
                answer["threadId"] = json!(task.0);
                Ok(answer)
            }
            .boxed(),
        )))
    }

    /// Fails when the task was delegated to a machine out of reach.
    pub(super) fn reach_remote_task(&self, task: ThreadId) -> Result<(), Failure> {
        match self.remote_task_target(task) {
            Some(Err(failure)) => Err(failure),
            Some(Ok(_)) | None => Ok(()),
        }
    }

    /// Cancels the task on the machine it was delegated to, if it was.
    pub(super) fn cancel_elsewhere(&mut self, task: ThreadId, reason: &str) {
        let (target, thread) = match self.remote_task_target(task) {
            None => return,
            Some(Ok(target)) => target,
            Some(Err(failure)) => {
                log::warn!("couldn't cancel task {} there: {}", task.0, failure.message);
                return;
            }
        };
        let cancelled = self.relay(
            target,
            "agentz_subthread_cancel",
            json!({"threadId": thread.0, "reason": reason}),
        );
        self.runtime.spawn(async move {
            if let Err(failure) = cancelled.await {
                log::warn!("couldn't cancel task {} there: {}", task.0, failure.message);
            }
        });
    }

    /// A project added on another machine, and whether the app combined it with the caller's,
    /// which takes a moment: the app hears of the project, then tells this server.
    fn add_project_elsewhere(
        &mut self,
        caller: Caller,
        target: Target,
        arguments: Map<String, Value>,
    ) -> Step {
        let machine = target.machine.clone();
        let added = self.relay(target, "agentz_project_add", Value::Object(arguments));
        let repository = caller
            .project_id
            .and_then(|project_id| self.projects.project(project_id))
            .and_then(|project| project.repository.as_ref())
            .map(|repository| repository.canonical_key.clone());
        Step::Then(
            async move {
                let added = added.await;
                Box::new(move |server: &mut Server| {
                    let added = added?;
                    let same_repository = repository.is_some()
                        && added["repository"].as_str() == repository.as_deref();
                    if !same_repository {
                        return Ok(Step::Done(combined(added, false, false)));
                    }
                    server.until_combined(caller, machine, added, Instant::now() + COMBINE_WAIT)
                }) as Continuation
            }
            .boxed(),
        )
    }

    fn until_combined(
        &mut self,
        caller: Caller,
        machine: String,
        added: Value,
        deadline: Instant,
    ) -> Outcome {
        let path = added["path"].as_str().map(PathBuf::from);
        let is_combined = self
            .relays
            .checkouts(caller.project_id)
            .zip(path)
            .is_some_and(|(checkouts, path)| {
                checkouts.checkouts.iter().any(|checkout| {
                    checkout.machine.eq_ignore_ascii_case(&machine) && checkout.path == path
                })
            });
        if is_combined || Instant::now() >= deadline {
            return Ok(Step::Done(combined(added, true, is_combined)));
        }
        let changed = self.relays.peers_changed();
        Ok(Step::Then(
            async move {
                tokio::time::timeout_at(deadline.into(), changed).await.ok();
                Box::new(move |server: &mut Server| {
                    server.until_combined(caller, machine, added, deadline)
                }) as Continuation
            }
            .boxed(),
        ))
    }

    /// The list from this machine, with the threads of the project's checkouts on the others
    /// when it's the first page. Each thread names its machine.
    pub(super) fn list_everywhere(
        &mut self,
        caller: Caller,
        arguments: &Arguments,
        local: Value,
    ) -> Step {
        if caller.relayed {
            return Step::Done(local);
        }
        let this_machine = self
            .relays
            .latest()
            .map(|(_, peers)| peers.this_machine.clone());
        let Some(this_machine) = this_machine else {
            return Step::Done(local);
        };
        let local = with_machine(local, &this_machine);
        let is_first_page = arguments.0.get("cursor").is_none_or(|cursor| cursor == 0);
        // A chat's list spans every machine's projects, unless it names one here.
        let others: Vec<String> = if caller.is_chat() {
            if arguments.0.contains_key("project") {
                Vec::new()
            } else {
                self.relays
                    .latest()
                    .map(|(_, peers)| {
                        peers
                            .machines
                            .iter()
                            .filter(|machine| machine.online)
                            .map(|machine| machine.name.clone())
                            .collect()
                    })
                    .unwrap_or_default()
            }
        } else {
            self.relays.checkout_machines(caller.project_id)
        };
        if !is_first_page || others.is_empty() {
            return Step::Done(local);
        }
        let mut arguments = arguments.0.clone();
        arguments.remove("machine");
        if !caller.is_chat() {
            arguments.remove("project");
        }
        let limit = arguments
            .get("limit")
            .and_then(Value::as_u64)
            .unwrap_or(super::DEFAULT_LIST_LIMIT)
            .clamp(1, 100) as usize;
        let mut lists = Vec::new();
        for machine in others {
            let list = match self.relay_target(caller, &machine, !caller.is_chat()) {
                Ok(target) => self.relay(
                    target,
                    "agentz_thread_list",
                    Value::Object(arguments.clone()),
                ),
                Err(failure) => async move { Err(failure) }.boxed(),
            };
            lists.push(async move {
                let list = tokio::time::timeout(LIST_RELAY_TIMEOUT, list)
                    .await
                    .unwrap_or_else(|_| {
                        Err(failure(
                            "machine_unavailable",
                            format!(
                                "{machine} didn't answer within {} seconds.",
                                LIST_RELAY_TIMEOUT.as_secs()
                            ),
                        ))
                    });
                (machine, list)
            });
        }
        Step::Background(
            async move {
                let mut merged = local;
                let mut threads: Vec<Value> = merged["threads"].as_array().cloned().unwrap_or_default();
                let mut total = merged["total"].as_u64().unwrap_or(0);
                let mut machines = vec![json!({"machine": this_machine, "nextCursor": merged["nextCursor"].clone()})];
                for (machine, list) in join_all(lists).await {
                    match list {
                        Ok(list) => {
                            threads.extend(list["threads"].as_array().cloned().unwrap_or_default());
                            total += list["total"].as_u64().unwrap_or(0);
                            machines.push(json!({"machine": machine, "nextCursor": list["nextCursor"].clone()}));
                        }
                        Err(failure) => machines.push(
                            json!({"machine": machine, "error": failure.message}),
                        ),
                    }
                }
                // RFC 3339 times in UTC sort as text; threads without activity go last.
                threads.sort_by(|a, b| {
                    let time = |thread: &Value| thread["lastActivityAt"].as_str().map(str::to_string);
                    time(b).cmp(&time(a))
                });
                threads.truncate(limit);
                merged["threads"] = Value::Array(threads);
                merged["total"] = json!(total);
                merged["machines"] = Value::Array(machines);
                Ok(merged)
            }
            .boxed(),
        )
    }

    /// The other machines, for `agentz_agent_capabilities`.
    pub(super) fn add_machines(&self, caller: Caller, capabilities: &mut Value) {
        if caller.app.is_some() {
            return;
        }
        let Some((_, peers)) = self.relays.latest() else {
            return;
        };
        let checkouts = self.relays.checkouts(caller.project_id);
        capabilities["machine"]["name"] = json!(peers.this_machine);
        capabilities["otherMachines"] = peers
            .machines
            .iter()
            .map(|PeerMachine { name, online, .. }| {
                let has_project = checkouts.is_some_and(|checkouts| {
                    checkouts
                        .checkouts
                        .iter()
                        .any(|checkout| &checkout.machine == name)
                });
                json!({
                    "name": name,
                    "status": if *online { "connected" } else { "disconnected" },
                    "hasThisProject": has_project,
                })
            })
            .collect();
        if caller.is_chat() {
            capabilities["features"]["otherMachines"] = json!(
                "agentz_thread_list without projectId lists the threads of every machine's \
                 projects, each with its machine. Pass machine to agentz_thread_read, \
                 agentz_thread_diff and agentz_workspace_list (with that machine's projectId) \
                 to read there, and to agentz_agent_capabilities for that machine's projects."
            );
            return;
        }
        capabilities["features"]["otherMachines"] = json!(
            "Tools that take machine run on that machine's checkout of this project. Pass machine \
             to agentz_agent_capabilities for its agents. Run one-off commands there with \
             agentz_command_run. The terminal tools, agentz_command_run and \
             agentz_project_add also work on a machine without this project: open a terminal \
             there with agentz_terminal_start (machine and folder), clone the repository, then \
             add the clone with agentz_project_add, and the app combines it \
             with this project."
        );
    }
}

/// Says whether a project added on another machine joined the caller's.
fn combined(mut added: Value, same_repository: bool, is_combined: bool) -> Value {
    added["combinedWithThisProject"] = json!(is_combined);
    added["note"] = json!(match (same_repository, is_combined) {
        (_, true) => {
            "The app combined it with this project, so the tools that take machine now work in \
             this checkout."
        }
        (true, false) => {
            "It has this project's repository, but the app hasn't combined them: its project \
             grouping settings may keep them apart."
        }
        (false, false) => "It isn't this project's repository, so it's a project of its own.",
    });
    added
}

/// Names the machine on the result and on each thread in it.
fn with_machine(mut value: Value, machine: &str) -> Value {
    if let Value::Object(object) = &mut value {
        if let Some(Value::Array(threads)) = object.get_mut("threads") {
            for thread in threads {
                if let Value::Object(thread) = thread {
                    thread.insert("machine".into(), json!(machine));
                }
            }
        }
        object.entry("machine").or_insert_with(|| json!(machine));
    }
    value
}

fn relayed_failure(value: &Value, machine: &str) -> Failure {
    let code = value["code"].as_str().unwrap_or_default();
    let code = FAILURE_CODES
        .iter()
        .find(|known| **known == code)
        .copied()
        .unwrap_or("orchestration_error");
    let message = value["message"].as_str().unwrap_or("The call failed.");
    failure(code, format!("On {machine}: {message}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A page waiting on the app for another machine's artifact doesn't mind who else leaves.
    #[test]
    fn a_client_gone_fails_only_what_it_was_asked() {
        let mut relays = Relays::default();
        let (app, bridge) = (1, 2);
        let (answer, mut answered) = oneshot::channel();
        relays.start_artifact_relay(app, answer);
        relays.client_gone(bridge);
        assert!(matches!(answered.try_recv(), Ok(None)));
        relays.client_gone(app);
        assert!(matches!(answered.try_recv(), Ok(Some(Err(_)))));
    }
}
