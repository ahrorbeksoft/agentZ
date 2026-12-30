//! Updating the server without ending its terminals or agents:
//! [`agentz_protocol::Request::HandOff`] starts the binary installed now and hands it the
//! terminals and the agents' connections (see [`crate::handoff`]). Each thread's connection
//! first pauses between messages (see [`AgentThread::pause`]); one that can't be handed over
//! as it is (its agent is starting, or busy with a request other than its turn) ends with this
//! server, and its agent starts again in the new one, loading its session.

use std::os::fd::{BorrowedFd, OwnedFd};
use std::path::PathBuf;
use std::sync::atomic::Ordering;
use std::time::Duration;

use agent_thread::AgentThread;
use agentz_protocol::accounts::AgentAccount;
use agentz_protocol::agents::AgentId;
use agentz_protocol::terminal::TerminalKey;
use agentz_protocol::{Request, Response};
use anyhow::{Context as _, Result, anyhow};
use collections::HashSet;
use projects::ThreadId;

use super::instructions::give_thread_instructions;
use super::{ClientId, ConnectionId, FollowUp, Input, Server};
use crate::handoff::{self, AgentPipes, HandedOffThread, Handover, Manifest};

/// How long threads get to pause; those that haven't by then end with this server.
const PAUSE_TIMEOUT: Duration = Duration::from_secs(5);

/// Hears how a handoff went: `Response::Ok` once the new server took over,
/// `Response::TurnsRunning` when it didn't start for them, or the error. A client's request
/// answers the client; the bare protocol's ([`crate::bare_connection`]) its own connection.
pub(crate) type HandOffReply = Box<dyn FnOnce(&mut Server, Result<Response>) + Send>;

/// A handoff waiting for threads to pause.
pub(crate) struct PendingHandOff {
    reply: HandOffReply,
    executable: PathBuf,
    listener: OwnedFd,
    /// The pages server's socket, whose port links name.
    pages_listener: Option<OwnedFd>,
    /// The Agent HTTPS exit's sockets, and the route to exits' socket.
    exit_sockets: Vec<OwnedFd>,
    route_socket: Option<OwnedFd>,
    /// The threads asked to pause.
    threads: Vec<ThreadId>,
}

/// What a handoff starts with.
struct Sockets {
    executable: PathBuf,
    listener: OwnedFd,
    pages_listener: Option<OwnedFd>,
    exit_sockets: Vec<OwnedFd>,
    route_socket: Option<OwnedFd>,
}

impl Server {
    /// Hands off to `executable`, or else the binary at this server's own path.
    pub(super) fn hand_off(
        &mut self,
        client: ClientId,
        id: u64,
        stop_running_turns: bool,
        executable: Option<PathBuf>,
    ) {
        self.hand_off_then(
            stop_running_turns,
            executable,
            Box::new(move |server, result| server.respond(client, id, result)),
        );
    }

    /// Hands off unless turns that can't be handed over run (and aren't to be stopped), or it
    /// can't start; `reply` hears which.
    pub(crate) fn hand_off_then(
        &mut self,
        stop_running_turns: bool,
        executable: Option<PathBuf>,
        reply: HandOffReply,
    ) {
        // The new server would take an import's thread for one that was cut short, and undo it
        // under this one's hands. They take seconds.
        if self.is_importing() {
            return self.after_imports(move |server| {
                server.hand_off_then(stop_running_turns, executable, reply)
            });
        }
        if !stop_running_turns {
            let mut running = self.turns_blocking_hand_off();
            running.extend(self.threads_on_their_way());
            if !running.is_empty() {
                reply(self, Ok(Response::TurnsRunning(running)));
                return;
            }
        }
        // One the other machine was asked to take waits for its answer in the new server.
        self.stop_sending("The server was updated.");
        match self.hand_off_sockets(executable) {
            Ok(sockets) => self.start_hand_off(sockets, reply),
            Err(error) => reply(self, Err(error)),
        }
    }

    /// The titles of the threads whose turns run and can't be handed over as they are, which
    /// a handoff would stop.
    pub(crate) fn turns_blocking_hand_off(&self) -> Vec<String> {
        let mut running: Vec<String> = self
            .threads
            .iter()
            // A subagent goes on with the agent that runs it.
            .filter(|(thread_id, thread)| {
                self.has_work(**thread_id) && !thread.can_hand_off() && !thread.runs_in_parent()
            })
            .filter_map(|(thread_id, _)| self.projects.thread(*thread_id))
            .map(|thread| thread.title.to_string())
            .collect();
        running.sort();
        running
    }

    fn hand_off_sockets(&mut self, executable: Option<PathBuf>) -> Result<Sockets> {
        if self.handing_off {
            return Err(anyhow!("the server is already being updated"));
        }
        self.save_for_the_next_server()?;
        let own = self
            .agent_control
            .as_ref()
            .map(|control| control.executable.clone())
            .context("this server doesn't know its binary")?;
        let executable = executable.unwrap_or(own);
        let listener = self
            .listener
            .context("this server doesn't know its socket")?;
        // SAFETY: the socket stays open while the server runs.
        let listener = unsafe { BorrowedFd::borrow_raw(listener) }
            .try_clone_to_owned()
            .context("handing off the socket")?;
        let pages_listener = self
            .pages
            .as_ref()
            .map(|pages| pages.listener())
            .transpose()
            .context("handing off the pages socket")?;
        Ok(Sockets {
            executable,
            listener,
            pages_listener,
            exit_sockets: self.network.exit_sockets(),
            route_socket: self.exit_routes.socket(),
        })
    }

    fn start_hand_off(&mut self, sockets: Sockets, reply: HandOffReply) {
        self.handing_off = true;
        let mut threads = Vec::new();
        for (thread_id, thread) in &mut self.threads {
            if thread.can_hand_off() && thread.pause() {
                threads.push(*thread_id);
            }
        }
        self.pausing_threads = threads.iter().copied().collect();
        self.pending_hand_off = Some(PendingHandOff {
            reply,
            executable: sockets.executable,
            listener: sockets.listener,
            pages_listener: sockets.pages_listener,
            exit_sockets: sockets.exit_sockets,
            route_socket: sockets.route_socket,
            threads,
        });
        if self.pausing_threads.is_empty() {
            self.continue_hand_off();
        } else {
            self.spawn_then(tokio::time::sleep(PAUSE_TIMEOUT), |server, ()| {
                server.continue_hand_off()
            });
        }
    }

    /// A thread paused for the handoff; once all have, it goes on.
    pub(super) fn thread_paused(&mut self, thread_id: ThreadId) {
        if self.pausing_threads.remove(&thread_id) && self.pausing_threads.is_empty() {
            self.continue_hand_off();
        }
    }

    /// Sends what can be handed over to the new server.
    fn continue_hand_off(&mut self) {
        let Some(pending) = self.pending_hand_off.take() else {
            return;
        };
        // Only once the agents are paused: an agent goes on with the answer at once, and one that
        // ends its turn just as it pauses can't be handed over.
        self.answer_secret_waits_for_hand_off();
        let still_pausing = std::mem::take(&mut self.pausing_threads);
        let mut agents = Vec::new();
        let mut agent_pipes = Vec::new();
        let mut handed_threads = HashSet::default();
        for thread_id in &pending.threads {
            let workflows = self.followed_workflows(*thread_id);
            let Some(thread) = self.threads.get_mut(thread_id) else {
                continue;
            };
            if still_pausing.contains(thread_id) {
                log::warn!("thread {} didn't pause in time", thread_id.0);
                thread.resume();
                continue;
            }
            match thread.hand_off() {
                Ok(handed) => {
                    let token = self
                        .tool_sessions
                        .iter()
                        .find(|(_, session_thread)| *session_thread == thread_id)
                        .map(|(token, _)| token.clone());
                    let mcp_token = self.mcp_proxy.token_of(*thread_id);
                    let mcp_routes = mcp_token
                        .as_deref()
                        .map(|token| self.mcp_proxy.hand_off_routes(token))
                        .unwrap_or_default();
                    agents.push(HandedOffThread {
                        thread_id: *thread_id,
                        agent: handed.snapshot,
                        token,
                        mcp_token,
                        mcp_routes,
                        workflows,
                    });
                    agent_pipes.push(AgentPipes {
                        stdin: handed.stdin,
                        stdout: handed.stdout,
                        stderr: handed.stderr,
                    });
                    handed_threads.insert(*thread_id);
                }
                Err(error) => {
                    log::info!(
                        "thread {}'s agent starts again after the update: {error:#}",
                        thread_id.0
                    );
                    thread.resume();
                }
            }
        }
        // The new server reads the state as it starts, and the transcripts of the threads whose
        // agents start again there.
        self.projects.flush_saves();
        self.terminals.sessions.flush_saves();
        self.restarts.flush();
        self.save_transcripts();
        self.transcript_saver.flush();
        self.attachment_writer.flush();
        self.accounts.flush_saves();
        self.queues.flush_saves();
        self.saved_workspace_setups.flush();
        self.artifacts.flush_writes();
        self.network.flush_exit_machines();
        let mut keys: Vec<TerminalKey> = Vec::new();
        let mut terminals = Vec::new();
        let mut ptys = Vec::new();
        for (key, terminal, pty) in self.pause_terminals(&handed_threads) {
            keys.push(key);
            terminals.push(terminal);
            ptys.push(pty);
        }
        let follow_ups: Vec<(ThreadId, Vec<FollowUp>)> = std::mem::take(&mut self.follow_ups)
            .into_iter()
            .map(|(thread_id, queue)| (thread_id, queue.into()))
            .collect();
        let handed_follow_ups = follow_ups.clone();
        let manifest = Manifest {
            pages: pending.pages_listener.is_some(),
            exit_listeners: pending.exit_sockets.len(),
            route: pending.route_socket.is_some(),
            terminals,
            palette: self.terminals.palette.clone(),
            agents,
            follow_ups,
        };
        log::info!(
            "handing {} terminals and {} agents to {}",
            keys.len(),
            handed_threads.len(),
            pending.executable.display()
        );
        let PendingHandOff {
            reply,
            executable,
            listener,
            pages_listener,
            exit_sockets,
            route_socket,
            ..
        } = pending;
        let sockets: Vec<OwnedFd> = exit_sockets.into_iter().chain(route_socket).collect();
        let threads: Vec<ThreadId> = handed_threads.into_iter().collect();
        self.spawn_then(
            async move {
                tokio::task::spawn_blocking(move || {
                    handoff::send(
                        &executable,
                        listener,
                        pages_listener,
                        sockets,
                        &manifest,
                        ptys,
                        agent_pipes,
                    )
                })
                .await
                .map_err(anyhow::Error::from)
                .and_then(|handover| handover)
            },
            move |server, handover| {
                server.finish_hand_off(reply, keys, threads, handed_follow_ups, handover)
            },
        );
    }

    fn finish_hand_off(
        &mut self,
        reply: HandOffReply,
        keys: Vec<TerminalKey>,
        threads: Vec<ThreadId>,
        follow_ups: Vec<(ThreadId, Vec<FollowUp>)>,
        handover: Result<Handover>,
    ) {
        // A checkout may have ended since: the new server reads the file again once it's told
        // to take over.
        self.saved_workspace_setups.flush();
        match handover.and_then(Handover::commit) {
            Ok(()) => {
                self.detach_terminals(&keys);
                if let Some(pages) = &self.pages {
                    pages.stop_listening();
                }
                self.network.exit_handed_off();
                self.exit_routes.handed_off();
                for thread_id in &threads {
                    if let Some(thread) = self.threads.get_mut(thread_id) {
                        thread.release();
                    }
                }
                // The new server owns the state files now.
                self.projects.stop_saving();
                self.terminals.sessions.stop_saving();
                self.restarts.stop_saving();
                self.transcript_saver.stop_saving();
                self.attachment_writer.stop_writing();
                self.accounts.stop_saving();
                self.queues.stop_saving();
                self.saved_workspace_setups.stop_saving();
                self.artifacts.stop_writing();
                self.handed_off.store(true, Ordering::Release);
                log::info!("handed off to the new server; stopping");
                reply(self, Ok(Response::Ok));
                self.stopping = true;
            }
            Err(error) => {
                log::error!("failed to hand off: {error:#}");
                self.handing_off = false;
                for thread_id in &threads {
                    if let Some(thread) = self.threads.get_mut(thread_id) {
                        thread.resume();
                    }
                }
                self.resume_terminals(&keys);
                self.queue_again(follow_ups);
                self.resume_workspace_setups();
                for message in std::mem::take(&mut self.held_messages) {
                    self.handle(message);
                }
                reply(self, Err(error.context("handing off to the new server")));
            }
        }
    }

    /// Keeps what the user sends while the server hands off, unanswered: the new server has read
    /// what this one kept, so a message taken now would go with this one. Once the new one took
    /// over, this one's connections end and the app sends it there by itself; if it doesn't take
    /// over, it goes on from here.
    pub(super) fn hold_for_hand_off(&mut self, input: Input) -> Option<Input> {
        let is_message = matches!(
            &input,
            Input::Request {
                request: Request::Prompt { .. }
                    | Request::QueueMessage { .. }
                    | Request::UpdateQueuedMessage { .. }
                    | Request::EditMessage { .. }
                    | Request::ForkSubchat { .. }
                    | Request::SetUnsentText { .. },
                ..
            }
        );
        if !self.handing_off || !is_message {
            return Some(input);
        }
        self.held_messages.push(input);
        None
    }

    /// Queues what was handed to a server that didn't take over again, before what came since.
    fn queue_again(&mut self, follow_ups: Vec<(ThreadId, Vec<FollowUp>)>) {
        for (thread_id, handed) in follow_ups {
            if self.projects.thread(thread_id).is_none() {
                continue;
            }
            let queue = self.follow_ups.entry(thread_id).or_default();
            let since = std::mem::take(queue);
            // Word of a task's end is queued again by itself.
            queue.extend(handed.into_iter().filter(|follow_up| {
                follow_up.task.is_none() || since.iter().all(|new| new.task != follow_up.task)
            }));
            queue.extend(since);
        }
    }

    /// Takes over the agents the server before handed over, as threads that go on with their
    /// sessions and turns.
    pub(super) fn adopt_agents(&mut self, agents: Vec<HandedOffThread>, pipes: Vec<AgentPipes>) {
        for (mut handed, pipes) in agents.into_iter().zip(pipes) {
            let thread_id = handed.thread_id;
            crate::migrations::rename_tools_in(handed.agent.entries_mut());
            let terminal_host = self.agent_terminal_host(thread_id);
            let adopted = AgentThread::adopt(
                self.runtime.clone(),
                handed.agent,
                pipes.stdin,
                pipes.stdout,
                pipes.stderr,
                Some(terminal_host),
                Some(self.agent_mcp_host()),
            );
            let (mut thread, inbox) = match adopted {
                Ok(adopted) => adopted,
                Err(error) => {
                    log::error!(
                        "failed to take over thread {}'s agent: {error:#}",
                        thread_id.0
                    );
                    continue;
                }
            };
            let session_account = self.projects.thread(thread_id).and_then(|record| {
                thread.set_prompt_suggestions(self.suggests_prompts(record));
                Some(AgentAccount {
                    agent_id: AgentId::new(record.agent_id.clone()?),
                    account: record.account,
                })
            });
            if let Some(AgentAccount { agent_id, account }) = &session_account {
                self.set_up_thread(&mut thread, thread_id, agent_id, *account);
            }
            if let Some(token) = handed.token {
                self.tool_sessions.insert(token, thread_id);
                give_thread_instructions(self, &mut thread, thread_id, true);
            } else {
                give_thread_instructions(self, &mut thread, thread_id, false);
            }
            if let Some(mcp_token) = handed.mcp_token
                && let Some(session_account) = session_account
            {
                self.mcp_proxy.register(
                    mcp_token.clone(),
                    crate::mcp_proxy::Session {
                        thread_id,
                        routes: crate::mcp_proxy::plan_routes(&self.mcp_servers, &session_account),
                        account: session_account,
                    },
                );
                self.mcp_proxy.adopt_routes(&mcp_token, handed.mcp_routes);
            }
            // The server before saved it as it handed the thread over.
            if let Some(revision) = thread.conversation_revision() {
                self.saved_transcripts.insert(thread_id, revision);
            }
            self.adopt_setup_cards(thread_id, &mut thread);
            let connection = ConnectionId::Thread(thread_id);
            self.forward(inbox, move |message| {
                super::Input::Thread(connection, message)
            });
            self.threads.insert(thread_id, thread);
            self.thread_changed(connection);
            self.follow_workflows_again(thread_id, handed.workflows);
        }
    }
}
