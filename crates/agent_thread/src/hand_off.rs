//! Pausing the connection and handing the running agent to another server ([`AgentSnapshot`]),
//! and adopting one that was handed over. Apart because it carries the thread's state across
//! servers, which nothing else does.

#[cfg(unix)]
use std::os::fd::OwnedFd;
#[cfg(unix)]
use std::sync::atomic::AtomicBool;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};

#[cfg(unix)]
use agent_client_protocol::Agent;
#[cfg(unix)]
use agent_client_protocol::v1::ConnectionTo;
use agentz_protocol::thread::ConnectionStatus;
#[cfg(unix)]
use anyhow::{Context as _, Result};
#[cfg(unix)]
use futures::channel::mpsc;
#[cfg(unix)]
use tokio::task::JoinSet;

#[cfg(unix)]
use crate::client_handlers::{client_connection, stderr_reporter};
#[cfg(unix)]
use crate::connection::transport;
#[cfg(unix)]
use crate::modes::{
    antigravity_steers_with_prompt, current_mode, has_synthetic_yolo_entry, is_antigravity,
    is_showing_yolo,
};
use crate::wire::{PAUSE_MARKER_SESSION, Wire, marker_line};
use crate::{AgentProcess, AgentThread, MessageKind, PauseSlot};
#[cfg(unix)]
use crate::{
    AgentSnapshot, AgentThreadEvent, HandedOffAgent, McpHost, ProcessGuard, Session, TerminalHost,
    ThreadInbox,
};

impl AgentThread {
    /// Pauses the connection between messages, to hand the agent to another server with
    /// [`Self::hand_off`]. [`AgentThreadEvent::Paused`] follows once everything the agent sent
    /// before the pause has been handled, so the thread's state is complete. Returns whether
    /// pausing started.
    pub fn pause(&mut self) -> bool {
        if self.pausing.is_some() {
            return false;
        }
        let Some(wire) = &mut self.wire else {
            return false;
        };
        if wire.is_paused() {
            return false;
        }
        let paused = wire.pause();
        let slot = Arc::new(Mutex::new(PauseSlot::default()));
        self.pausing = Some(slot.clone());
        let sender = self.sender();
        self.spawn_task(async move {
            let Some(parked) = paused.await else {
                return;
            };
            let mut pause = lock_slot(&slot);
            if pause.called_off {
                drop(pause);
                sender.send(MessageKind::PauseCalledOff(parked)).ok();
                return;
            }
            let incoming = parked.incoming();
            pause.parked = Some(parked);
            drop(pause);
            // Behind every line the agent sent before the pause, the SDK passes this on last.
            incoming
                .unbounded_send(Ok(marker_line(PAUSE_MARKER_SESSION)))
                .ok();
        });
        true
    }

    /// Whether the connection is paused or pausing: what's sent to the agent waits.
    pub fn is_paused(&self) -> bool {
        self.pausing.is_some() || self.wire.as_ref().is_some_and(Wire::is_paused)
    }

    /// Whether the agent works without a prompt ([`Self::working_on_its_own`]).
    pub fn works_on_its_own(&self) -> bool {
        self.working_on_its_own
    }

    /// The agent's process, whether this server started it or took it over from another.
    pub fn agent_pid(&self) -> Option<u32> {
        self.running_process().map(|process| process.pid)
    }

    pub(crate) fn running_process(&self) -> Option<&AgentProcess> {
        self.process
            .as_ref()
            .or(self.adopted_process.as_ref().map(|guard| &guard.0))
    }

    /// Whether the thread could be handed off once paused: its session is open, and it isn't
    /// starting or ending a turn, or waiting on the agent for anything but the turn.
    pub fn can_hand_off(&self) -> bool {
        self.view.state.status == ConnectionStatus::Ready
            && self.session.is_some()
            && (self.process.is_some() || self.adopted_process.is_some())
            && self.waiting_prompt.is_none()
            && self.after_turn.is_empty()
            && self.steers_before_prompt.is_empty()
            && self.wire.as_ref().is_some_and(|wire| {
                wire.prompt_in_flight()
                    .is_ok_and(|prompt| self.works_on(prompt.is_some()))
            })
    }

    /// Whether the thread's turn is one another server can go on with, by whether a prompt is in
    /// flight: that prompt's, which its answer ends, or with none, the agent's work of its own
    /// ([`Self::working_on_its_own`]), or no turn. A turn that starts or ends is neither.
    fn works_on(&self, prompt_in_flight: bool) -> bool {
        if !prompt_in_flight {
            return self.is_working() == self.working_on_its_own;
        }
        // Carried on under a message sent into it, which the agent has taken in, the turn is
        // that one's as if it had started on it.
        let carried_on = self.steers_with_prompts && !self.has_message_to_take();
        self.is_working() && (!self.working_on_its_own || carried_on)
    }

    /// What another server needs to take over the paused agent with [`Self::adopt`]. Fails
    /// when the thread can't be handed off as it is; then [`Self::resume`] it. Until
    /// [`Self::release`], this thread still runs the agent.
    #[cfg(unix)]
    pub fn hand_off(&mut self) -> Result<HandedOffAgent> {
        anyhow::ensure!(self.can_hand_off(), "the agent is busy with something else");
        let session_id = self
            .session
            .as_ref()
            .map(|session| session.session_id.clone())
            .context("the session isn't open")?;
        let process = self
            .running_process()
            .cloned()
            .context("the agent's process is unknown")?;
        let wire = self
            .wire
            .as_mut()
            .context("the agent isn't connected")?
            .hand_off()?;
        anyhow::ensure!(
            self.works_on(wire.prompt_id.is_some()),
            "the turn is starting or ending"
        );
        let mut view = self.view.clone();
        // The new connection is asked again, which shows them again.
        let shown_requests = view
            .state
            .permission_requests
            .drain(..)
            .map(|request| request.tool_call_id)
            .collect();
        view.state.elicitations.clear();
        Ok(HandedOffAgent {
            snapshot: AgentSnapshot {
                view,
                session_id,
                previous_session: self.previous_session.clone(),
                pending_title: self.pending_title.clone(),
                mcp_servers: self.mcp_servers.clone(),
                defaults: self.defaults.clone(),
                choices: self.choices.clone(),
                replaced: self.replaced.clone(),
                stderr_lines: self.stderr_lines.iter().cloned().collect(),
                pid: process.pid,
                mark: process.mark,
                first_prompt_at: self.first_prompt_at,
                working_on_its_own: self.working_on_its_own && wire.prompt_id.is_none(),
                quiet_since: self.quiet_since,
                reopened_turn: self.reopened_turn.clone(),
                prompt_id: wire.prompt_id,
                subagent_sessions: self.subagent_sessions.clone(),
                stoppable_subagents: self.stoppable_subagents.clone(),
                handoff_in_flight: self.handoff_in_flight.clone(),
                last_message: self.last_message.clone(),
                instructions_delivered: self.instructions_delivered.clone(),
                agent: self.agent.clone(),
                agent_version: self.agent_version.clone(),
                unanswered: wire.unanswered,
                stdout_rest: wire.stdout_rest,
                stderr_rest: wire.stderr_rest,
                translator: wire.translator,
                agent_state: self.agent_state,
                awaited_tool_calls: self.awaited_tool_calls.clone(),
                step_plan_tool_calls: self.step_plan_tool_calls.clone(),
                steers_with_prompts: self.steers_with_prompts,
                synthesizes_yolo: self.synthesizes_yolo,
                synthetic_yolo: self.synthetic_yolo,
                shown_requests,
                blocked_actions: self.blocked_actions.clone(),
            },
            stdin: wire.stdin,
            stdout: wire.stdout,
            stderr: wire.stderr,
        })
    }

    /// Goes on after a pause, as when handing off failed.
    pub fn resume(&mut self) {
        if let Some(slot) = self.pausing.take() {
            let mut pause = lock_slot(&slot);
            pause.called_off = true;
            if let (Some(parked), Some(wire)) = (pause.parked.take(), &mut self.wire) {
                wire.park(parked);
            }
        }
        if let (Some(wire), Some(runtime)) = (&mut self.wire, &self.runtime) {
            wire.resume(runtime);
        }
    }

    /// Leaves the agent running when the thread is dropped: another server took it over.
    pub fn release(&mut self) {
        if let Some(process) = &self.process {
            process.armed.store(false, Ordering::SeqCst);
        }
        if let Some(guard) = &self.adopted_process {
            guard.0.armed.store(false, Ordering::SeqCst);
        }
    }

    /// Takes over an agent another server handed off (see [`Self::hand_off`]): a new
    /// connection on its pipes goes on with the open session and the turn in progress, without
    /// starting the agent again.
    #[cfg(unix)]
    pub fn adopt(
        runtime: tokio::runtime::Handle,
        snapshot: AgentSnapshot,
        stdin: OwnedFd,
        stdout: OwnedFd,
        stderr: OwnedFd,
        terminal_host: Option<TerminalHost>,
        mcp_host: Option<McpHost>,
    ) -> Result<(Self, ThreadInbox)> {
        let process = AgentProcess {
            pid: snapshot.pid,
            armed: Arc::new(AtomicBool::new(true)),
            mark: snapshot.mark,
        };
        let (mut this, inbox) = Self::new(
            Some(runtime.clone()),
            snapshot.view.state.agent_name.clone(),
            ConnectionStatus::Connecting,
            snapshot.view.state.cwd.clone(),
        );
        // Stops the agent if adopting fails below.
        this.adopted_process = Some(ProcessGuard(process));
        let is_working = snapshot.view.is_working();
        this.view = snapshot.view;
        this.last_message = snapshot.last_message;
        if this.last_message.is_none() {
            // A server from before it was handed over kept it.
            this.view.state.failed_message = None;
        }
        this.has_conversation = true;
        // Ready once the new connection is.
        this.view.state.status = ConnectionStatus::Connecting;
        this.previous_session = snapshot.previous_session;
        this.handoff_in_flight = snapshot.handoff_in_flight;
        this.instructions_delivered = snapshot.instructions_delivered;
        this.agent = snapshot.agent;
        this.agent_version = snapshot.agent_version;
        this.first_prompt_at = snapshot.first_prompt_at;
        this.pending_title = snapshot.pending_title;
        this.mcp_servers = snapshot.mcp_servers;
        this.defaults = snapshot.defaults;
        this.choices = snapshot.choices;
        this.replaced = snapshot.replaced;
        this.stderr_lines = snapshot.stderr_lines.into();
        this.subagent_sessions = snapshot.subagent_sessions;
        this.stoppable_subagents = snapshot.stoppable_subagents;
        this.agent_state = snapshot.agent_state;
        this.awaited_tool_calls = snapshot.awaited_tool_calls;
        this.step_plan_tool_calls = snapshot.step_plan_tool_calls;
        this.blocked_actions = snapshot.blocked_actions;
        this.shown_requests = snapshot.shown_requests;
        // Nothing sent to the agent but the prompt was unanswered, a change of mode included.
        this.confirmed_mode = current_mode(
            this.view.state.modes.as_ref(),
            &this.view.state.config_options,
        );
        // Those shown keep their ids, by which they're dismissed and withdrawn.
        this.next_notice_id = this
            .view
            .state
            .notices
            .iter()
            .map(|notice| notice.id + 1)
            .max()
            .unwrap_or_default();
        this.synthesizes_yolo = snapshot.synthesizes_yolo
            || (is_antigravity(this.view.state.agent_info.as_ref())
                && has_synthetic_yolo_entry(
                    this.view.state.modes.as_ref(),
                    &this.view.state.config_options,
                ));
        this.synthetic_yolo = snapshot.synthetic_yolo
            || (this.synthesizes_yolo
                && is_showing_yolo(
                    this.view.state.modes.as_ref(),
                    &this.view.state.config_options,
                ));
        this.terminal_host = terminal_host.clone();
        this.mcp_host = mcp_host.clone();
        this.working_on_its_own = snapshot.working_on_its_own;
        this.quiet_since = snapshot.quiet_since;
        this.reopened_turn = snapshot.reopened_turn;
        if is_working && !this.is_quiet_work() {
            this.emit(AgentThreadEvent::WorkingChanged(true));
        }

        let sender = this.sender();
        let (incoming, incoming_lines) = mpsc::unbounded();
        let (outgoing_lines, outgoing) = mpsc::unbounded();
        let on_stderr = stderr_reporter(sender.clone());
        let on_exit: Arc<dyn Fn() + Send + Sync> = {
            let sender = sender.clone();
            Arc::new(move || {
                sender
                    .send(MessageKind::Exited("The agent exited.".to_string()))
                    .ok();
            })
        };
        let mut wire = Wire::new(
            &runtime,
            crate::wire::OutputPipe::from_fd(stdin)?,
            crate::wire::InputPipe::from_fd(stdout)?,
            crate::wire::InputPipe::from_fd(stderr)?,
            (snapshot.stdout_rest, snapshot.stderr_rest),
            incoming,
            outgoing,
            on_stderr,
            Some(on_exit),
            snapshot.translator,
        )?;
        this.steers_with_prompts = snapshot.steers_with_prompts
            || (!wire.is_v2()
                && antigravity_steers_with_prompt(this.view.state.agent_info.as_ref()));
        if this.steers_with_prompts {
            wire.steer_with_prompts();
        }
        if let Some(id) = &snapshot.prompt_id {
            wire.take_answer(id, &snapshot.session_id.0);
            this.prompt_in_flight = Some(crate::prompt_answers::ADOPTED_PROMPT);
            this.prompt_abandoned = Some(Arc::new(AtomicBool::new(false)));
        }
        wire.receive_again(snapshot.unanswered);
        wire.resume(&runtime);
        this.wire = Some(wire);

        let session_id = snapshot.session_id;
        let transport = transport(outgoing_lines, incoming_lines);
        let (connection_future, connection) =
            client_connection(transport, sender, terminal_host, mcp_host);
        let sender = this.sender();
        this.spawn_task(async move {
            let mut connection_tasks = JoinSet::new();
            connection_tasks.spawn(connection_future);
            match connection.await {
                Ok(connection) => {
                    sender.send(MessageKind::Reconnected(connection)).ok();
                }
                Err(_) => {
                    sender
                        .send(MessageKind::Exited(
                            "The agent's connection closed.".to_string(),
                        ))
                        .ok();
                }
            }
            while connection_tasks.join_next().await.is_some() {}
        });
        this.session = None;
        this.pending_session = Some(session_id);
        Ok((this, inbox))
    }

    /// Gives an adopted agent's command the tool credential it was started with, for its next
    /// start: the snapshot leaves it out, as clients see that command.
    #[cfg(unix)]
    pub fn restore_tool_token(&mut self, token: &str) {
        self.command = self.view.state.command.clone().map(|mut command| {
            command.env.insert(
                agentz_protocol::TOOL_TOKEN_VARIABLE.to_string(),
                token.to_string(),
            );
            command
        });
    }

    #[cfg(unix)]
    pub(crate) fn reconnected(&mut self, connection: ConnectionTo<Agent>) {
        let Some(session_id) = self.pending_session.take() else {
            return;
        };
        self.connection = Some(connection.clone());
        self.session = Some(Session {
            connection,
            session_id,
        });
        self.view.state.status = ConnectionStatus::Ready;
        self.send_waiting_prompt();
    }
}

pub(crate) fn lock_slot(slot: &Mutex<PauseSlot>) -> std::sync::MutexGuard<'_, PauseSlot> {
    slot.lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}
