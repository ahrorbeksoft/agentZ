//! Moving threads to and from other machines ([`agentz_protocol::Request::MoveThread`]; the
//! protocol is in [`agentz_protocol::thread_move`]).
//!
//! Here is the source's side, the machine a thread leaves: its state goes from `Sending` to
//! `Confirming` to `Moved` ([`projects::MoveState`]), or back. Until the thread is on the other
//! machine its agent is only paused, so one that couldn't go still has what it left running.
//! [`packing`] checks and packs it, and reads the parts to the app. The other machine's side is in
//! [`arrivals`]. [`fence`] keeps messages and changes from a thread that moves or has moved.

mod arrivals;
mod fence;
mod packing;

use std::path::{Path, PathBuf};
use std::time::Duration;

use agent_thread::AgentThread;
use agentz_protocol::accounts::AccountId;
use agentz_protocol::agents::AgentId;
use agentz_protocol::terminal::TerminalKey;
use agentz_protocol::thread::BackgroundTaskKind;
use agentz_protocol::thread_move::{
    AskedMove, MoveId, MoveRequest, MoveResponse, MoveState, MovedMachine, Release, StopsHere,
    ThreadMove,
};
use agentz_protocol::{ConnectionId, PromptPart, Response};
use anyhow::{Context as _, Result, anyhow, bail, ensure};
use collections::{HashMap, HashSet};
use projects::{Mentioned, ProjectId, ThreadId, TurnFailure, UnsentMention};

use super::{ClientId, Server};
use crate::moves;
use util::ResultExt as _;

/// How long an agent gets to pause, as for a server update.
const PAUSE_TIMEOUT: Duration = Duration::from_secs(5);
/// How soon a thread that moves is asked again whether its Continue at reset is due.
pub(super) const RESET_RETRY: Duration = Duration::from_secs(5);

pub(super) struct ThreadMoves {
    outgoing: HashMap<MoveId, Outgoing>,
    /// The moves the user accepted in an agent's card that wait for its turn to end, and the app
    /// each waits in.
    accepted: HashMap<MoveId, (ThreadId, ClientId)>,
    arrivals: arrivals::Arrivals,
    /// How many requests change each thread's branch or files right now.
    changing: HashMap<ThreadId, usize>,
    /// The threads opened while they moved, or after: they show their conversation, and no
    /// agent runs in them.
    stand_ins: HashSet<ThreadId>,
}

impl ThreadMoves {
    pub(super) fn load(data_dir: &Path) -> Self {
        Self {
            outgoing: HashMap::default(),
            accepted: HashMap::default(),
            arrivals: arrivals::Arrivals::load(data_dir),
            changing: HashMap::default(),
            stand_ins: HashSet::default(),
        }
    }
}

/// A move from here that an app runs.
struct Outgoing {
    thread_id: ThreadId,
    /// The app that runs it, while it's connected.
    client: Option<ClientId>,
    /// The request that packs it, until it's answered.
    packing: Option<(ClientId, u64)>,
    /// Its agent has paused, or it has none, and it's packed.
    is_paused: bool,
    /// What the other machine needs to know: its names and the commits it has.
    from: MovedMachine,
    have: Vec<String>,
    /// The folder as it was packed, to tell what changed since.
    packed: Option<packing::PackedFolder>,
}

impl Server {
    pub(super) fn move_thread_request(&mut self, client: ClientId, id: u64, request: MoveRequest) {
        // An agent may ask for a move only through the user.
        if !self.client_is_app(client) {
            return self.respond(client, id, Err(anyhow!("only the app moves threads")));
        }
        let result = match request {
            MoveRequest::Check { thread_id } => return self.check_move(client, id, thread_id),
            MoveRequest::Accept {
                id: move_id,
                thread_id,
                card,
                to,
            } => self
                .accept_move(client, move_id, thread_id, card, to)
                .map(|()| MoveResponse::Done),
            MoveRequest::Pack {
                id: move_id,
                thread_id,
                from,
                to,
                have,
            } => {
                let outgoing = Outgoing {
                    thread_id,
                    client: Some(client),
                    packing: Some((client, id)),
                    is_paused: false,
                    from,
                    have,
                    packed: None,
                };
                if let Err(error) = self.start_move(move_id, outgoing, to) {
                    self.respond(client, id, Err(error));
                }
                return;
            }
            MoveRequest::ReadPart {
                id: move_id,
                file,
                offset,
                length,
            } => return self.read_part(client, id, &move_id, file, offset, length),
            MoveRequest::Prepare {
                project_id,
                commits,
            } => return self.prepare_for_move(client, id, project_id, commits),
            MoveRequest::Receive {
                id: move_id,
                project_id,
                agent_id,
                account,
                same_login,
                files,
            } => self
                .receive_thread(
                    client,
                    move_id,
                    files,
                    arrivals::Asked {
                        project_id,
                        agent_id,
                        account,
                        same_login,
                    },
                )
                .map(|()| MoveResponse::Done),
            MoveRequest::WritePart {
                id: move_id,
                file,
                offset,
                data,
            } => return self.write_part(client, id, move_id, file, offset, data),
            MoveRequest::Import {
                id: move_id,
                changed,
            } => return self.import_thread(client, id, move_id, changed),
            MoveRequest::Drop { id: move_id } => {
                self.drop_arrival(&move_id).map(|()| MoveResponse::Done)
            }
            MoveRequest::Confirm { id: move_id } => return self.confirm_move(client, id, move_id),
            MoveRequest::Finish {
                id: move_id,
                thread_id,
            } => self
                .finish_move(&move_id, thread_id)
                .map(|()| MoveResponse::Done),
            MoveRequest::Release { id: move_id, why } => self
                .release_move(client, &move_id, why)
                .map(|()| MoveResponse::Done),
        };
        self.respond(client, id, result.map(Response::MoveThread));
    }

    /// Why the thread can't move, whatever its agent does ([`Self::still_works`] for that).
    fn move_refusal(&self, thread_id: ThreadId) -> Option<String> {
        let Some(thread) = self.projects.thread(thread_id) else {
            return Some("The thread is gone.".into());
        };
        if thread.terminal.is_some()
            || thread.task.is_some()
            || thread.is_subchat()
            || thread.is_draft
            || thread.in_workspaces()
        {
            return Some("Only a project's thread or a chat can move.".into());
        }
        if thread.archived_at.is_some() {
            return Some("The thread is archived. Unarchive it, then move it.".into());
        }
        if let Some(reason) = self.shut_by_move(thread_id) {
            return Some(reason);
        }
        if self.has_workspace_setup(thread_id)
            || self.moving_threads.contains_key(&thread_id)
            || thread.planned_workspace.is_some()
        {
            return Some(
                "The thread's folder is still being made. Wait for it, then move it.".into(),
            );
        }
        if let Some(reason) = self.folder_is_gone(thread_id) {
            return Some(reason);
        }
        if self.workspace_is_gone(thread_id) {
            return Some(
                "The thread's folder was cleaned up. Send a message to make it again, then move \
                 it."
                .into(),
            );
        }
        if self.git_pushes.contains_key(&thread_id) {
            return Some("Its branch is being pushed. Wait for it, then move it.".into());
        }
        if self.handing_off {
            return Some("agentZ is updating its server. Try again in a moment.".into());
        }
        let has_login = self
            .threads
            .get(&thread_id)
            .is_some_and(|running| running.state.authenticating.is_some());
        if has_login {
            return Some("A login is open. Finish or cancel it, then move the thread.".into());
        }
        None
    }

    /// Why the thread has to wait before it can move.
    fn still_works(&self, thread_id: ThreadId) -> Option<String> {
        if let Some(running) = self.threads.get(&thread_id) {
            if !running.state.permission_requests.is_empty() || running.is_held_by_input() {
                return Some(
                    "The agent is waiting for your answer. Answer it or stop it, then move it."
                        .into(),
                );
            }
        }
        if self.moves.changing.contains_key(&thread_id) {
            return Some("Its files are being changed. Wait a moment, then move it.".into());
        }
        if self.works_now(thread_id) {
            return Some("The agent is working. Stop it or wait, then move it.".into());
        }
        let subthread_works = self
            .projects
            .thread_and_subthreads(thread_id)
            .into_iter()
            .any(|id| id != thread_id && self.works_now(id));
        if subthread_works {
            return Some("A subthread is working. Stop it or wait, then move it.".into());
        }
        None
    }

    /// Whether the thread's agent has a turn, a message on its way, or work it goes on with. A
    /// command left running doesn't count: it's named as what stops.
    fn works_now(&self, thread_id: ThreadId) -> bool {
        // A task on another machine is waited for also by a thread nobody opened since the
        // server started.
        self.is_waiting(thread_id)
            || self.has_waiting_prompt(thread_id)
            || self.follow_ups.contains_key(&thread_id)
            || self.threads.get(&thread_id).is_some_and(|thread| {
                thread.is_working()
                    || thread
                        .state
                        .background_tasks
                        .iter()
                        .any(|task| task.kind == BackgroundTaskKind::Subagent)
            })
    }

    /// A request changes the thread's branch, commits or files until
    /// [`Self::folder_changed`]: packed meanwhile, the thread would go with half of it.
    pub(super) fn changing_folder(&mut self, thread_id: ThreadId) {
        *self.moves.changing.entry(thread_id).or_default() += 1;
    }

    pub(super) fn folder_changed(&mut self, thread_id: ThreadId) {
        if let Some(changes) = self.moves.changing.get_mut(&thread_id) {
            *changes -= 1;
            if *changes == 0 {
                self.moves.changing.remove(&thread_id);
            }
        }
    }

    /// What ends here once the thread is on the other machine.
    fn stops_with(&self, thread_id: ThreadId) -> Vec<StopsHere> {
        let mut stops: Vec<StopsHere> = self
            .projects
            .drawer_terminals(thread_id)
            .filter_map(|(_, command)| command)
            .map(|command| StopsHere {
                name: command.to_string(),
                in_terminal: true,
            })
            .collect();
        if let Some(thread) = self.threads.get(&thread_id) {
            for task in &thread.state.background_tasks {
                stops.push(StopsHere {
                    name: task.name.to_string(),
                    in_terminal: false,
                });
            }
            // A server the agent started, where it doesn't list what it left running.
            if thread.state.background_tasks.is_empty() {
                for server in self.projects.local_servers(thread_id) {
                    if thread.started(server.pid) {
                        stops.push(StopsHere {
                            name: format!("The server on port {}", server.port),
                            in_terminal: false,
                        });
                    }
                }
            }
        }
        stops.dedup();
        stops
    }

    /// Shuts the thread and pauses its agent, then packs it.
    fn start_move(&mut self, id: MoveId, outgoing: Outgoing, to: MovedMachine) -> Result<()> {
        let thread_id = outgoing.thread_id;
        ensure!(
            to.id != self.machine.id,
            "the thread is on that machine already"
        );
        let before = self
            .projects
            .thread(thread_id)
            .and_then(|thread| thread.moving_to.clone());
        match before
            .as_ref()
            .filter(|before| before.state == MoveState::Accepted)
        {
            Some(accepted) if accepted.id != id || accepted.machine.id != to.id => {
                bail!("The thread moves to {} already.", accepted.machine.label)
            }
            Some(_) => {}
            None => self.ensure_new_move(&id)?,
        }
        if let Some(reason) = self
            .move_refusal(thread_id)
            .or_else(|| self.still_works(thread_id))
        {
            bail!(reason);
        }
        // The user moved it another way than the agent asked, whose words they didn't accept.
        self.close_move_card(thread_id, "You moved it");
        self.moves.accepted.remove(&id);
        // Try Again's dialog shows what the agent goes on with, as the card did.
        let asked = before
            .filter(|before| matches!(before.state, MoveState::Accepted | MoveState::Failed { .. }))
            .and_then(|before| before.asked);
        let pauses = match self.threads.get_mut(&thread_id) {
            // An agent that's still starting, or that can't, has nothing to keep: the next look
            // at the thread starts it again.
            Some(thread) if !thread.can_pause() => {
                self.stop_agent(thread_id);
                false
            }
            Some(thread) => thread.pause(),
            None => false,
        };
        self.moves.outgoing.insert(id.clone(), outgoing);
        self.forget_move_failure(thread_id);
        self.projects.set_moving_to(
            thread_id,
            Some(ThreadMove {
                id: id.clone(),
                machine: to,
                state: MoveState::Sending,
                left: None,
                asked,
            }),
        );
        if pauses {
            self.spawn_then(tokio::time::sleep(PAUSE_TIMEOUT), move |server, ()| {
                let still_pausing = server
                    .moves
                    .outgoing
                    .get(&id)
                    .is_some_and(|outgoing| !outgoing.is_paused);
                if still_pausing {
                    server.move_failed(&id, "The agent is busy.");
                }
            });
        } else {
            self.show_stand_in(thread_id);
            self.pack_thread(thread_id);
        }
        Ok(())
    }

    fn ensure_new_move(&self, id: &MoveId) -> Result<()> {
        ensure!(id.is_valid(), "that isn't a move's id");
        ensure!(
            self.projects.thread_moved_by(id).is_none() && !self.moves.outgoing.contains_key(id),
            "that move was made already"
        );
        Ok(())
    }

    /// Keeps the user's yes to an agent's card until `client`, who said it, packs the thread.
    pub(super) fn start_accepted(
        &mut self,
        client: ClientId,
        id: MoveId,
        thread_id: ThreadId,
        to: MovedMachine,
        asked: AskedMove,
    ) -> Result<()> {
        self.ensure_new_move(&id)?;
        ensure!(
            to.id != self.machine.id,
            "the thread is on that machine already"
        );
        let accepted = self
            .projects
            .thread(thread_id)
            .and_then(|thread| thread.accepted_move());
        if let Some(accepted) = accepted {
            bail!("The thread moves to {} already.", accepted.machine.label);
        }
        self.forget_move_failure(thread_id);
        self.moves.accepted.insert(id.clone(), (thread_id, client));
        self.projects.set_moving_to(
            thread_id,
            Some(ThreadMove {
                id,
                machine: to,
                state: MoveState::Accepted,
                left: None,
                asked: Some(asked),
            }),
        );
        Ok(())
    }

    /// The accepted move is off, as what the agent asked is: the thread stays as any other.
    pub(super) fn call_off_move(&mut self, thread_id: ThreadId) {
        self.moves
            .accepted
            .retain(|_, (accepted, _)| *accepted != thread_id);
        let is_accepted = self
            .projects
            .thread(thread_id)
            .is_some_and(|thread| thread.accepted_move().is_some());
        if is_accepted {
            self.projects.set_moving_to(thread_id, None);
        }
    }

    /// Calls off the accepted moves of threads that were put away or deleted since, by anyone.
    /// Archiving one ends its turn, so it would leave just then.
    pub(super) fn check_accepted_moves(&mut self) {
        let off: Vec<ThreadId> = self
            .moves
            .accepted
            .values()
            .map(|(thread_id, _)| *thread_id)
            .filter(|thread_id| {
                self.projects
                    .thread(*thread_id)
                    .is_none_or(|thread| thread.archived_at.is_some())
            })
            .collect();
        for thread_id in off {
            self.call_off_move(thread_id);
        }
    }

    /// The thread's agent paused: everything it sent is in the thread, which is packed now.
    pub(super) fn move_paused(&mut self, thread_id: ThreadId) {
        self.pack_thread(thread_id);
    }

    /// The thread is on the other machine: this one is the copy that stays, and what ran in it
    /// ends.
    fn finish_move(&mut self, id: &MoveId, there: ThreadId) -> Result<()> {
        let thread = self
            .projects
            .thread_moved_by(id)
            .context("there's no such move")?;
        let thread_id = thread.id;
        match thread.moving_to.as_ref().map(|moving| &moving.state) {
            Some(MoveState::Confirming { .. }) => {}
            // Asked again after a lost answer.
            Some(MoveState::Moved { thread_id }) if *thread_id == there => return Ok(()),
            _ => bail!("the thread doesn't wait for another machine"),
        }
        self.projects
            .set_move_state(thread_id, MoveState::Moved { thread_id: there });
        self.artifacts.lists_changed();
        self.projects.set_continues_at(thread_id, None);
        self.log_asked_move(thread_id);
        self.moves.outgoing.remove(id);
        self.follow_ups.remove(&thread_id);
        self.stop_agent(thread_id);
        let terminals: Vec<TerminalKey> = self
            .terminals
            .running
            .keys()
            .filter(|key| key.thread_id() == Some(thread_id))
            .cloned()
            .collect();
        for terminal in terminals {
            self.close_terminal(&terminal);
        }
        self.show_stand_in(thread_id);
        Ok(())
    }

    fn release_move(&mut self, client: ClientId, id: &MoveId, why: Release) -> Result<()> {
        // The notice over a thread that arrived, or one another app closed just before.
        if why == Release::Dismissed
            && (self.projects.forget_move_notes(id) || self.projects.thread_moved_by(id).is_none())
        {
            return Ok(());
        }
        let thread = self
            .projects
            .thread_moved_by(id)
            .context("there's no such move")?;
        let thread_id = thread.id;
        let state = thread
            .moving_to
            .as_ref()
            .map(|moving| moving.state.clone())
            .context("there's no such move")?;
        let confirmed_by = self
            .moves
            .outgoing
            .get(id)
            .and_then(|outgoing| outgoing.client);
        if state == MoveState::Accepted {
            return self.release_accepted(thread_id, id, why);
        }
        let failed = match (state, why) {
            (MoveState::Sending, Release::Cancelled) => None,
            (MoveState::Sending, Release::Failed(reason))
            | (MoveState::Confirming { .. }, Release::Refused(reason)) => Some(reason),
            (MoveState::Confirming { .. }, Release::Cancelled | Release::Failed(_)) => {
                bail!("the other machine was asked to take the thread already")
            }
            (MoveState::Confirming { .. }, Release::KeptHere) => {
                ensure!(
                    confirmed_by.is_none_or(|by| by == client),
                    "another app is still moving the thread"
                );
                None
            }
            (MoveState::Moved { .. }, Release::GoesOnHere) => {
                // It may be this one that comes back.
                ensure!(
                    !self.is_importing(),
                    "A thread is coming from another machine. Try again in a moment."
                );
                self.take_queue_back(thread_id);
                self.artifacts.lists_changed();
                None
            }
            // One that crossed with the failure it answers.
            (
                MoveState::Failed { .. },
                Release::Cancelled | Release::Failed(_) | Release::Refused(_),
            ) => return Ok(()),
            (MoveState::Failed { .. }, Release::Dismissed) => None,
            (state, why) => bail!("the move is {state:?}, so it can't be ended as {why:?}"),
        };
        self.let_go_on(thread_id, failed);
        Ok(())
    }

    /// Ends a move the user accepted before its thread could go.
    fn release_accepted(&mut self, thread_id: ThreadId, id: &MoveId, why: Release) -> Result<()> {
        match why {
            Release::Cancelled => {
                let card = self
                    .projects
                    .thread(thread_id)
                    .and_then(|thread| thread.accepted_move())
                    .and_then(|moving| moving.asked.as_ref())
                    .map(|asked| asked.card);
                self.call_off_move(thread_id);
                if let Some(card) = card {
                    self.accepted_move_cancelled(thread_id, card);
                }
            }
            Release::Failed(reason) => self.accepted_failed(thread_id, id, reason),
            why => bail!("the thread hasn't left yet, so its move can't be ended as {why:?}"),
        }
        Ok(())
    }

    /// The accepted move ended before the thread left, which goes on here, its turn too.
    fn accepted_failed(&mut self, thread_id: ThreadId, id: &MoveId, reason: String) {
        self.moves.accepted.remove(id);
        self.projects
            .set_move_state(thread_id, MoveState::Failed { reason });
        self.show_failed_move(thread_id);
    }

    /// The list says it too, as nobody may be looking at the thread.
    fn show_failed_move(&mut self, thread_id: ThreadId) {
        let has_failure = self
            .projects
            .thread(thread_id)
            .is_some_and(|thread| thread.failure.is_some());
        // A turn that failed before is still what the user has to see to.
        if !has_failure {
            self.projects
                .set_thread_failure(thread_id, Some(TurnFailure::CouldNotMove));
        }
    }

    fn forget_move_failure(&mut self, thread_id: ThreadId) {
        let is_shown = self
            .projects
            .thread(thread_id)
            .is_some_and(|thread| thread.failure == Some(TurnFailure::CouldNotMove));
        if is_shown {
            self.projects.set_thread_failure(thread_id, None);
        }
    }

    /// The user goes on here after a move that failed: why it did needn't show any more, and
    /// what was queued goes to the agent here.
    pub(super) fn forget_failed_move(&mut self, thread_id: ThreadId) {
        if self
            .projects
            .thread(thread_id)
            .is_some_and(|thread| thread.could_not_move())
        {
            self.projects.set_moving_to(thread_id, None);
            self.forget_move_failure(thread_id);
        }
    }

    /// The move ended without the other machine: the thread goes on here, saying why.
    fn move_failed(&mut self, id: &MoveId, reason: &str) {
        let Some(thread_id) = self.projects.thread_moved_by(id).map(|thread| thread.id) else {
            return;
        };
        let packing = self
            .moves
            .outgoing
            .get_mut(id)
            .and_then(|outgoing| outgoing.packing.take());
        self.let_go_on(thread_id, Some(reason.to_string()));
        if let Some((client, request)) = packing {
            self.respond(client, request, Err(anyhow!(reason.to_string())));
        }
    }

    /// The thread takes messages again, and its agent goes on from where it was paused.
    fn let_go_on(&mut self, thread_id: ThreadId, failed: Option<String>) {
        let ended: Vec<MoveId> = self
            .moves
            .outgoing
            .iter()
            .filter(|(_, outgoing)| outgoing.thread_id == thread_id)
            .map(|(id, _)| id.clone())
            .collect();
        for id in ended {
            let packing = self
                .moves
                .outgoing
                .remove(&id)
                .and_then(|outgoing| outgoing.packing);
            // Cancelled in another app: the one that moves it still waits.
            if let Some((client, request)) = packing {
                self.respond(client, request, Err(anyhow!("The move was cancelled.")));
            }
            self.forget_packed(&id);
        }
        match failed {
            Some(reason) => {
                self.projects
                    .set_move_state(thread_id, MoveState::Failed { reason });
                self.show_failed_move(thread_id);
            }
            None => {
                self.projects.set_moving_to(thread_id, None);
                self.forget_move_failure(thread_id);
            }
        }
        if self.moves.stand_ins.remove(&thread_id) {
            self.threads.remove(&thread_id);
            self.saved_transcripts.remove(&thread_id);
            self.open_for_watchers(thread_id);
        } else if let Some(thread) = self.threads.get_mut(&thread_id)
            && thread.is_paused()
        {
            thread.resume();
            self.thread_changed(ConnectionId::Thread(thread_id));
        }
    }

    /// Opens the thread anew for whoever has it open, after what it is changed on disk.
    fn open_again(&mut self, thread_id: ThreadId) {
        self.moves.stand_ins.remove(&thread_id);
        if self.threads.remove(&thread_id).is_some() {
            self.saved_transcripts.remove(&thread_id);
        }
        self.open_for_watchers(thread_id);
    }

    /// Shows the thread without an agent to those who have it open.
    fn show_stand_in(&mut self, thread_id: ThreadId) {
        if !self.threads.contains_key(&thread_id) {
            self.open_for_watchers(thread_id);
        }
    }

    /// The thread as it's opened while it moves or once it has: its conversation, without an
    /// agent.
    pub(super) fn stand_in(
        &mut self,
        thread_id: ThreadId,
        agent_id: &AgentId,
        account: Option<AccountId>,
        cwd: PathBuf,
    ) -> AgentThread {
        self.moves.stand_ins.insert(thread_id);
        let agent_thread = AgentThread::without_agent(self.agent_name(agent_id), cwd);
        self.restored_thread(thread_id, agent_id, account, agent_thread)
    }

    /// Opens the thread again as it is now, if a client has it open or kept.
    fn open_for_watchers(&mut self, thread_id: ThreadId) {
        let connection = ConnectionId::Thread(thread_id);
        let is_held = self
            .clients
            .values()
            .any(|client| client.threads.contains_key(&connection));
        if is_held && let Err(error) = self.update_thread(connection, |_| {}) {
            log::error!("failed to open thread {}: {error:#}", thread_id.0);
        }
    }

    /// The messages the copy that stayed still had queued go back into its composer: the agent
    /// on the other machine may have had them already.
    fn take_queue_back(&mut self, thread_id: ThreadId) {
        let (messages, _) = self.queues.state(thread_id);
        if messages.is_empty() {
            return;
        }
        let Some(thread) = self.projects.thread(thread_id) else {
            return;
        };
        let mut text = thread.unsent_text.clone().unwrap_or_default();
        let mut mentions = thread.unsent_mentions.clone();
        for message in messages {
            if !text.is_empty() {
                text.push_str("\n\n");
            }
            for part in &message.prompt {
                self.write_unsent(part, &mut text, &mut mentions);
            }
        }
        self.projects
            .set_unsent_text(thread_id, Some(text), mentions);
        self.queues.remove(thread_id);
    }

    /// Writes a message's part as the composer keeps what isn't sent yet: a mention as its
    /// `@name`.
    fn write_unsent(
        &self,
        part: &PromptPart,
        text: &mut String,
        mentions: &mut Vec<UnsentMention>,
    ) {
        let (name, target) = match part {
            PromptPart::Text(part) => return text.push_str(part),
            PromptPart::Path(path) => (
                path.file_name()
                    .map(|name| name.to_string_lossy().into_owned())
                    .unwrap_or_else(|| path.to_string_lossy().into_owned()),
                Mentioned::Path(path.clone()),
            ),
            PromptPart::Thread(thread_id) => (
                self.projects
                    .thread(*thread_id)
                    .map(|thread| thread.title.clone())
                    .unwrap_or_default(),
                Mentioned::Thread(*thread_id),
            ),
            PromptPart::Image(id) => (
                "Image".to_string(),
                Mentioned::Image(id.as_str().to_string()),
            ),
            PromptPart::Conversation { title, .. } => {
                return text.push_str(&format!("@{title}"));
            }
            PromptPart::Secret { name, .. } => return text.push_str(name),
        };
        let start = text.len();
        text.push_str(&format!("@{name}"));
        mentions.push(UnsentMention {
            range: start..text.len(),
            target,
        });
    }

    /// A client went. What it was sending stays here: nothing was asked of the other machine
    /// yet. A thread the other machine was asked to take waits for its answer, which any app
    /// connected to both can get.
    pub(super) fn mover_gone(&mut self, client: ClientId) {
        let mut lost = Vec::new();
        for (id, outgoing) in &mut self.moves.outgoing {
            if outgoing.client == Some(client) {
                outgoing.client = None;
                lost.push((id.clone(), outgoing.thread_id));
            }
        }
        self.sender_gone(client);
        // Nor does a thread leave hours after the yes, for another app to see to.
        let accepted: Vec<(MoveId, ThreadId)> = self
            .moves
            .accepted
            .iter()
            .filter(|(_, (_, accepted_by))| *accepted_by == client)
            .map(|(id, (thread_id, _))| (id.clone(), *thread_id))
            .collect();
        for (id, thread_id) in accepted {
            self.accepted_failed(thread_id, &id, "The connection was lost.".into());
        }
        for (id, thread_id) in lost {
            if self.is_being_sent(thread_id) {
                self.move_failed(&id, "The connection was lost.");
            }
        }
    }

    fn is_being_sent(&self, thread_id: ThreadId) -> bool {
        self.projects
            .thread(thread_id)
            .and_then(|thread| thread.moving_to.as_ref())
            .is_some_and(|moving| moving.state == MoveState::Sending)
    }

    /// Gives back the threads being sent, as when the server is about to be replaced.
    #[cfg(unix)]
    pub(super) fn stop_sending(&mut self, reason: &str) {
        let sending: Vec<MoveId> = self
            .moves
            .outgoing
            .iter()
            .filter(|(_, outgoing)| self.is_being_sent(outgoing.thread_id))
            .map(|(id, _)| id.clone())
            .collect();
        for id in sending {
            self.move_failed(&id, reason);
        }
    }

    /// A project whose thread is on its way stays until it's there.
    pub(super) fn ensure_no_moves_in(&self, project_id: ProjectId) -> Result<()> {
        let moving = self
            .projects
            .threads()
            .iter()
            .find(|thread| thread.project_id == project_id && thread.is_moving());
        match moving {
            Some(thread) => bail!(
                "\u{201c}{}\u{201d} is moving to another machine; wait for it first",
                thread.title
            ),
            None => Ok(()),
        }
    }

    /// The titles of the threads on their way, which an update of the server asks about.
    pub(crate) fn threads_on_their_way(&self) -> Vec<String> {
        self.projects
            .threads()
            .iter()
            .filter(|thread| thread.is_moving())
            .map(|thread| thread.title.clone())
            .collect()
    }

    /// What was being sent when the server stopped goes on here. A thread the other machine was
    /// asked to take stays shut.
    pub(super) fn recover_moves(&mut self) {
        moves::forget_outgoing(&self.data_dir).log_err();
        self.recover_arrivals();
        let sending: Vec<ThreadId> = self
            .projects
            .threads()
            .iter()
            .filter(|thread| self.is_being_sent(thread.id) || thread.accepted_move().is_some())
            .map(|thread| thread.id)
            .collect();
        for thread_id in sending {
            self.projects.set_move_state(
                thread_id,
                MoveState::Failed {
                    reason: "The server restarted.".into(),
                },
            );
            self.show_failed_move(thread_id);
        }
    }

    /// Queues a message without its agent there to take it (tests).
    #[cfg(test)]
    pub(crate) fn queue_for_test(&mut self, thread_id: ThreadId, prompt: Vec<PromptPart>) {
        self.queues.push_for_test(thread_id, prompt);
        self.show_queue(thread_id);
    }

    /// Has its agent take them after all (tests).
    #[cfg(test)]
    pub(crate) fn let_queue_go_for_test(&mut self, thread_id: ThreadId) {
        self.queues.let_go_for_test(thread_id);
    }

    /// Has the thread wait for its account's limit to reset (tests).
    #[cfg(test)]
    pub(crate) fn continues_for_test(&mut self, thread_id: ThreadId, at: std::time::SystemTime) {
        self.projects.set_continues_at(thread_id, Some(at));
        self.wait_until(thread_id, at);
    }

    /// The clients connected (tests).
    #[cfg(test)]
    pub(crate) fn clients_count(&self) -> usize {
        self.clients
            .values()
            .filter(|client| !client.is_internal())
            .count()
    }
}
