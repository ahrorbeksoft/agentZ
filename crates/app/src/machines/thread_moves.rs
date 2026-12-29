//! Threads that move from one of the machines to another
//! (`design/december-29/move-thread.md`): this app's moves as they run
//! ([`agentz_client::thread_move::drive`] over its two connections), those whose answer was
//! lost, which any app connected to both machines settles, and the copies that stay.

use std::path::PathBuf;

use agentz_client::thread_move::{self, Machine, MoveOutcome, MovePlan, MoveStep};
use agentz_protocol::accounts::AccountChoice;
use agentz_protocol::agents::AgentId;
use agentz_protocol::thread_move::{MoveId, MoveRequest, MoveState, MovedMachine, Release};
use agentz_protocol::{Request, Response};
use anyhow::{Context as _, Result, anyhow, bail};
use collections::{HashMap, HashSet};
use futures::channel::oneshot;
use gpui::{App, AppContext as _, AsyncApp, Context, Entity, SharedString, Task, WeakEntity};
use projects::{ProjectId, Thread};
use util::ResultExt as _;

use super::{MachineId, Machines, MachinesEvent, ThreadKey};
use crate::project_store::{LocalMove, ThreadStatus};
use crate::server_client::{MachineStatus, ServerClient};

/// How long after an answer that didn't come the other machine is asked again.
const ASK_AGAIN: std::time::Duration = std::time::Duration::from_secs(5);

/// How long after a yes the thread's state may take to say so.
const ACCEPTED_WITHIN: std::time::Duration = std::time::Duration::from_secs(20);

/// How long after a thread that works without its status saying so is asked again.
const LOOK_AGAIN: std::time::Duration = std::time::Duration::from_secs(2);

/// A move the user asked for in this app.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct NewMove {
    pub key: ThreadKey,
    pub to: MachineId,
    pub destination: Destination,
    pub agent_id: AgentId,
    pub account: AccountChoice,
    /// The account there has the login the thread runs on here.
    pub same_login: bool,
    /// The agent's card the user accepted it in: it goes once the agent is done.
    pub card: Option<u64>,
}

/// Where the thread goes on its new machine.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Destination {
    /// A chat has no project.
    Chat,
    Project(ProjectId),
    /// A folder of the repository's checkout there, which isn't a project yet.
    Folder(PathBuf),
    /// The project isn't there: cloned first.
    Clone {
        url: String,
        /// Its name, for the bar.
        name: SharedString,
        path: PathBuf,
    },
}

/// A move this app makes.
pub(crate) struct RunningMove {
    pub id: MoveId,
    pub to: MachineId,
    pub progress: MoveProgress,
    _task: Task<()>,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum MoveProgress {
    /// For the turn of an agent that asked for the move to end.
    Waiting,
    Cloning(SharedString),
    Packing,
    Sending {
        sent: u64,
        total: u64,
    },
    /// The other machine was asked to take it: too late to cancel.
    SettingUp,
}

/// Why a move of this app's ended, for what the thread's own machine doesn't know of it.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct FailedMove {
    pub id: MoveId,
    /// It ended before the thread's machine heard of it, so only this says why.
    pub is_untold: bool,
    pub to: MachineId,
    pub reason: SharedString,
    /// Its project was cloned there, and stays.
    pub has_cloned: bool,
}

#[derive(Default)]
pub(super) struct ThreadMoves {
    running: HashMap<ThreadKey, RunningMove>,
    failed: HashMap<ThreadKey, FailedMove>,
    /// The moves whose answer is asked for, by their id.
    settling: HashMap<MoveId, Task<()>>,
    /// This app's own moves whose answer was lost: the thread opens there once it's known.
    unanswered: HashSet<MoveId>,
    /// Threads this app moved that aren't in the other machine's list yet: from, to.
    arrived: Vec<(ThreadKey, ThreadKey)>,
    /// Told as a machine's threads change, for the moves that wait for a turn to end.
    waiting: Vec<oneshot::Sender<()>>,
}

/// Where the copy that stayed of a thread that moved is listed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum CopyPlace {
    /// The thread it went on as is listed.
    Nowhere,
    /// That one was deleted: this one is what's left, to read or delete.
    Archived,
    /// This app doesn't have that one.
    Itself,
}

impl Machines {
    /// The machine a server names, if the app has it.
    pub(crate) fn with_machine_id(&self, id: &str, cx: &App) -> Option<Entity<ServerClient>> {
        self.clients
            .iter()
            .find(|client| client.read(cx).machine_id().as_deref() == Some(id))
            .cloned()
    }

    /// What this app calls a machine a thread moved from or to: "This Mac" is another one in
    /// another app.
    pub(crate) fn moved_machine_label(&self, machine: &MovedMachine, cx: &App) -> SharedString {
        match self.with_machine_id(&machine.id, cx) {
            Some(client) => client.read(cx).label().clone(),
            None => machine.host.clone().into(),
        }
    }

    /// The machine as the servers keep it.
    pub(crate) fn moved_machine(&self, machine: MachineId, cx: &App) -> Option<MovedMachine> {
        let client = self.client(machine, cx)?;
        let client = client.read(cx);
        Some(MovedMachine {
            id: client.machine_id()?,
            label: client.label().to_string(),
            host: client
                .hostname()
                .map_or_else(|| client.label().to_string(), str::to_string),
        })
    }

    pub(crate) fn running_move(&self, key: ThreadKey) -> Option<&RunningMove> {
        self.thread_moves.running.get(&key)
    }

    pub(crate) fn failed_move(&self, key: ThreadKey) -> Option<&FailedMove> {
        self.thread_moves.failed.get(&key)
    }

    /// Takes the word of a move that didn't start away.
    pub(crate) fn forget_failed_move(&mut self, key: ThreadKey, cx: &mut Context<Self>) {
        if self.thread_moves.failed.remove(&key).is_some() {
            self.show_local_move(key, None, cx);
            cx.notify();
        }
    }

    fn show_local_move(
        &self,
        key: ThreadKey,
        local_move: Option<LocalMove>,
        cx: &mut Context<Self>,
    ) {
        if let Some(store) = self.projects(key.machine, cx) {
            store.update(cx, |store, cx| {
                store.set_local_move(key.thread, local_move, cx)
            });
        }
    }

    /// Starts moving the thread. How it goes shows in the composer's place
    /// (`agent_view/moves.rs`), and [`MachinesEvent::ThreadMoved`] says when it's there.
    pub(crate) fn move_thread(&mut self, new: NewMove, cx: &mut Context<Self>) {
        self.run_move(thread_move::new_move_id(), new, cx);
    }

    /// The user's yes to an agent's card: the thread goes once the agent is done, which this
    /// app sees to. An error is the card's to show.
    pub(crate) fn accept_move(
        &mut self,
        new: NewMove,
        card: u64,
        cx: &mut Context<Self>,
    ) -> Task<Result<()>> {
        let id = thread_move::new_move_id();
        let request = (|| {
            // Its yes would wait for a move nobody makes.
            if self.running_move(new.key).is_some() {
                bail!("the thread is moving already");
            }
            let to = self
                .moved_machine(new.to, cx)
                .context("the machine isn't connected")?;
            let source = self
                .client(new.key.machine, cx)
                .context("the machine is gone")?;
            let request = Request::MoveThread(MoveRequest::Accept {
                id: id.clone(),
                thread_id: new.key.thread,
                card,
                to,
            });
            anyhow::Ok(source.read(cx).request(request))
        })();
        // Not the card's to hold: it folds as its yes arrives, and would take the move along.
        let (sender, accepted) = oneshot::channel();
        cx.spawn(async move |this, cx| {
            let result = async {
                request?.await?;
                this.update(cx, |this, cx| {
                    let new = NewMove {
                        card: Some(card),
                        ..new
                    };
                    this.run_move(id, new, cx)
                })
            }
            .await;
            if let Err(Err(error)) = sender.send(result) {
                log::error!("accepting a move failed: {error:#}");
            }
        })
        .detach();
        cx.background_spawn(async move { accepted.await? })
    }

    fn run_move(&mut self, id: MoveId, new: NewMove, cx: &mut Context<Self>) {
        if self.thread_moves.running.contains_key(&new.key) {
            return;
        }
        let key = new.key;
        self.thread_moves.failed.remove(&key);
        let progress = match new.card {
            Some(_) => MoveProgress::Waiting,
            None => first_progress(&new.destination),
        };
        let is_asked = new.card.is_some();
        let to = new.to;
        let task = cx.spawn({
            let (id, failed_id) = (id.clone(), id.clone());
            async move |this, cx| {
                let mut has_cloned = false;
                let outcome = run(&this, id, new, &mut has_cloned, cx).await;
                this.update(cx, |this, cx| {
                    // Not dropped here, in the middle of itself.
                    if let Some(running) = this.thread_moves.running.remove(&key) {
                        running._task.detach();
                    }
                    this.show_local_move(key, None, cx);
                    let reason = match outcome {
                        Ok(Some(MoveOutcome::Moved(thread))) => {
                            let to = ThreadKey {
                                machine: to,
                                thread,
                            };
                            this.thread_moves.arrived.push((key, to));
                            this.tell_arrivals(cx);
                            None
                        }
                        // Called off here or in another app, or the thread was put away.
                        Ok(None) => None,
                        // The thread waits, shut, and the answer is asked for again.
                        Ok(Some(MoveOutcome::Unknown)) => {
                            this.thread_moves.unanswered.insert(failed_id.clone());
                            this.settle_moves(cx);
                            None
                        }
                        Ok(Some(MoveOutcome::Stayed(reason))) => Some(reason),
                        Err(error) => Some(format!("{error:#}")),
                    };
                    if let Some(reason) = reason {
                        if is_asked {
                            this.tell_accepted_failed(key, &failed_id, &reason, cx);
                        }
                        this.move_failed(key, failed_id, to, reason, has_cloned, cx);
                    }
                    cx.notify();
                })
                .ok();
            }
        });
        self.thread_moves.running.insert(
            key,
            RunningMove {
                id,
                to,
                progress,
                _task: task,
            },
        );
        let local_move = (!is_asked).then_some(LocalMove::Going);
        self.show_local_move(key, local_move, cx);
        cx.notify();
    }

    /// Whether the thread still waits for its turn to end, for the move the user accepted.
    fn is_accepted(&self, key: ThreadKey, id: &MoveId, cx: &App) -> bool {
        self.thread(key, cx)
            .and_then(|thread| thread.accepted_move())
            .is_some_and(|moving| moving.id == *id)
    }

    /// An accepted move that ended, maybe before the thread was packed: its server shows why to
    /// every app then, and knows already otherwise.
    fn tell_accepted_failed(
        &self,
        key: ThreadKey,
        id: &MoveId,
        reason: &str,
        cx: &mut Context<Self>,
    ) {
        if let Some(client) = self.client(key.machine, cx) {
            let request = Request::MoveThread(MoveRequest::Release {
                id: id.clone(),
                why: Release::Failed(reason.to_string()),
            });
            client.read(cx).send(request, cx);
        }
    }

    /// A machine's threads changed: the moves that wait for one look again.
    pub(super) fn tell_waiting_moves(&mut self) {
        for waiting in self.thread_moves.waiting.drain(..) {
            // The move was cancelled meanwhile.
            waiting.send(()).ok();
        }
    }

    /// Says a thread is there once it can be opened: the answer that it's there may come before
    /// the machine's list has it.
    pub(super) fn tell_arrivals(&mut self, cx: &mut Context<Self>) {
        let arrived = std::mem::take(&mut self.thread_moves.arrived);
        for (from, to) in arrived {
            if self.thread(to, cx).is_some() {
                cx.emit(MachinesEvent::ThreadMoved { from, to });
            } else {
                self.thread_moves.arrived.push((from, to));
            }
        }
    }

    fn move_failed(
        &mut self,
        key: ThreadKey,
        id: MoveId,
        to: MachineId,
        reason: String,
        has_cloned: bool,
        cx: &mut Context<Self>,
    ) {
        // The thread's machine shows why to every app then, until the user has seen it in one.
        let is_untold = self
            .thread(key, cx)
            .and_then(|thread| thread.moving_to.as_ref())
            .is_none_or(|moving| moving.id != id);
        if !is_untold && !has_cloned {
            return;
        }
        if is_untold {
            self.show_local_move(key, Some(LocalMove::Failed), cx);
        }
        self.thread_moves.failed.insert(
            key,
            FailedMove {
                id,
                is_untold,
                to,
                reason: reason.into(),
                has_cloned,
            },
        );
    }

    fn set_move_progress(
        &mut self,
        key: ThreadKey,
        progress: MoveProgress,
        cx: &mut Context<Self>,
    ) {
        if let Some(running) = self.thread_moves.running.get_mut(&key)
            && running.progress != progress
        {
            running.progress = progress;
            cx.notify();
        }
    }

    /// Stops the move, whoever makes it: the thread goes on where it is. Too late once the
    /// other machine was asked to take it.
    pub(crate) fn cancel_move(&mut self, key: ThreadKey, cx: &mut Context<Self>) {
        let running = self.thread_moves.running.get(&key);
        if running.is_some_and(|running| running.progress == MoveProgress::SettingUp) {
            return;
        }
        let moving = self
            .thread(key, cx)
            .and_then(|thread| thread.moving_to.clone())
            .filter(|moving| matches!(moving.state, MoveState::Accepted | MoveState::Sending));
        let running = self.thread_moves.running.remove(&key);
        self.thread_moves.failed.remove(&key);
        let (id, to) = match (&running, &moving) {
            (Some(running), _) => (running.id.clone(), Some(running.to)),
            (None, Some(moving)) => (
                moving.id.clone(),
                self.with_machine_id(&moving.machine.id, cx)
                    .map(|client| client.read(cx).machine()),
            ),
            (None, None) => return,
        };
        self.show_local_move(key, None, cx);
        cx.notify();
        let Some(source) = self.client(key.machine, cx) else {
            return;
        };
        let target = to.and_then(|to| self.client(to, cx));
        // Nothing more is asked for it, so the release is the last its server hears of it.
        drop(running);
        cx.spawn(async move |_, cx| {
            let source = machine(source, cx);
            let cancelled = source(MoveRequest::Release {
                id: id.clone(),
                why: Release::Cancelled,
            })
            .await;
            // It may not have been packed yet, and then there's nothing to give back.
            if let Err(error) = cancelled {
                log::info!("cancelling a move: {error:#}");
            }
            if let Some(target) = target {
                machine(target, cx)(MoveRequest::Drop { id }).await.ok();
            }
        })
        .detach();
    }

    /// Stops this app's moves of threads that were archived or deleted before they were packed,
    /// as while their project is cloned there.
    pub(super) fn stop_moves_of_gone_threads(&mut self, cx: &mut Context<Self>) {
        let gone: Vec<ThreadKey> = self
            .thread_moves
            .running
            .iter()
            .filter(|(key, running)| {
                matches!(running.progress, MoveProgress::Cloning(_))
                    && self
                        .thread(**key, cx)
                        .is_none_or(|thread| thread.archived_at.is_some())
                    && self.is_online(key.machine, cx)
            })
            .map(|(key, _)| *key)
            .collect();
        for key in gone {
            self.cancel_move(key, cx);
        }
    }

    /// Ends the thread's move in one of the ways the user has: Keep It Here, Go On Here, or
    /// having seen why it failed.
    pub(crate) fn release_move(&mut self, key: ThreadKey, why: Release, cx: &mut Context<Self>) {
        self.forget_failed_move(key, cx);
        let Some(moving) = self
            .thread(key, cx)
            .and_then(|thread| thread.moving_to.clone())
        else {
            return;
        };
        let Some(client) = self.client(key.machine, cx) else {
            return;
        };
        let request = Request::MoveThread(MoveRequest::Release { id: moving.id, why });
        ServerClient::send_change(&client, request, cx);
    }

    pub(crate) fn thread<'a>(&self, key: ThreadKey, cx: &'a App) -> Option<&'a Thread> {
        let client = self
            .clients
            .iter()
            .find(|client| client.read(cx).machine() == key.machine)?;
        client.read(cx).projects().read(cx).thread(key.thread)
    }

    /// Asks the other machine about each thread that waits for its answer, once both are
    /// connected: the app that moved it may be gone.
    pub(super) fn settle_moves(&mut self, cx: &mut Context<Self>) {
        let mut waiting = Vec::new();
        for client in &self.clients {
            let source = client.read(cx);
            if !source.is_online() {
                continue;
            }
            for thread in source.projects().read(cx).threads() {
                let Some(moving) = &thread.moving_to else {
                    continue;
                };
                let MoveState::Confirming { changed } = &moving.state else {
                    continue;
                };
                let key = ThreadKey {
                    machine: source.machine(),
                    thread: thread.id,
                };
                let is_asked = self.thread_moves.running.contains_key(&key)
                    || self.thread_moves.settling.contains_key(&moving.id);
                if let Some(target) = self.with_machine_id(&moving.machine.id, cx)
                    && target.read(cx).is_online()
                    && !is_asked
                {
                    let there = target.read(cx).machine();
                    let ends = (client.clone(), target);
                    waiting.push((key, there, ends, moving.id.clone(), changed.clone()));
                }
            }
        }
        for (from, there, (source, target), id, changed) in waiting {
            let task = cx.spawn({
                let id = id.clone();
                async move |this, cx| {
                    let (source, target) = (machine(source, cx), machine(target, cx));
                    let outcome = thread_move::settle(&source, &target, id.clone(), changed).await;
                    if outcome == MoveOutcome::Unknown {
                        cx.background_executor().timer(ASK_AGAIN).await;
                    }
                    this.update(cx, |this, cx| {
                        // Ended by itself, not dropped by the next line.
                        if let Some(task) = this.thread_moves.settling.remove(&id) {
                            task.detach();
                        }
                        match outcome {
                            MoveOutcome::Unknown => this.settle_moves(cx),
                            MoveOutcome::Moved(thread) => {
                                if this.thread_moves.unanswered.remove(&id) {
                                    let to = ThreadKey {
                                        machine: there,
                                        thread,
                                    };
                                    this.thread_moves.arrived.push((from, to));
                                    this.tell_arrivals(cx);
                                }
                            }
                            MoveOutcome::Stayed(_) => {
                                this.thread_moves.unanswered.remove(&id);
                            }
                        }
                    })
                    .ok();
                }
            });
            self.thread_moves.settling.insert(id, task);
        }
    }

    /// The copies that stayed of threads that moved, and where each is listed. One function,
    /// so every list, search and count agrees.
    pub(crate) fn moved_copies(&self, cx: &App) -> HashMap<ThreadKey, CopyPlace> {
        let mut places = HashMap::default();
        for client in &self.clients {
            let client = client.read(cx);
            for thread in client.projects().read(cx).threads() {
                let Some(moving) = &thread.moving_to else {
                    continue;
                };
                let has_moved = thread.has_moved();
                if !has_moved && !thread.is_moving() {
                    continue;
                }
                let key = ThreadKey {
                    machine: client.machine(),
                    thread: thread.id,
                };
                let place = if self.thread_with_move(&moving.id, cx).is_some() {
                    CopyPlace::Nowhere
                } else if !has_moved {
                    // On its way, it's still the only one. Where it's there already, its
                    // machine hasn't heard so yet.
                    continue;
                } else {
                    match self.with_machine_id(&moving.machine.id, cx) {
                        None => CopyPlace::Itself,
                        Some(there) => {
                            let there = there.read(cx);
                            let is_known = there.projects().read(cx).has_snapshot();
                            if there.is_session_loaded() {
                                CopyPlace::Archived
                            } else if !is_known
                                && matches!(
                                    there.status(),
                                    MachineStatus::Connecting | MachineStatus::Online
                                )
                            {
                                // It may be there: it would flash by as the app starts.
                                CopyPlace::Nowhere
                            } else {
                                CopyPlace::Itself
                            }
                        }
                    }
                };
                places.insert(key, place);
            }
        }
        places
    }

    /// The thread is the copy of one that moved and was deleted there since. It's listed as
    /// archived, whatever it was when it went.
    pub(crate) fn is_what_is_left(&self, key: ThreadKey, cx: &App) -> bool {
        self.thread(key, cx).is_some_and(Thread::has_moved)
            && self.moved_copies(cx).get(&key) == Some(&CopyPlace::Archived)
    }

    /// The thread the move brought, or one that went on from it.
    pub(crate) fn thread_with_move(&self, id: &MoveId, cx: &App) -> Option<ThreadKey> {
        let mut found = None;
        for client in &self.clients {
            let client = client.read(cx);
            for thread in client.projects().read(cx).threads() {
                if thread.moves.iter().any(|moved| moved.id == *id) {
                    let key = ThreadKey {
                        machine: client.machine(),
                        thread: thread.id,
                    };
                    // One that went on further has a copy with the move too.
                    if !thread.has_moved() {
                        return Some(key);
                    }
                    found = Some(key);
                }
            }
        }
        found
    }
}

/// The machine's server, for [`thread_move`].
fn machine(client: Entity<ServerClient>, cx: &AsyncApp) -> impl Machine + use<> {
    let cx = cx.clone();
    move |request| {
        let answer = client.read_with(&cx, |client, _| {
            client.request(Request::MoveThread(request))
        });
        thread_move::boxed(async move {
            match answer.await? {
                Response::MoveThread(answer) => Ok(answer),
                answer => Err(anyhow!("unexpected answer to a move: {answer:?}")),
            }
        })
    }
}

/// The project the thread goes to there, made first if it isn't one.
async fn project_there(
    target: &Entity<ServerClient>,
    destination: Destination,
    has_cloned: &mut bool,
    cx: &mut AsyncApp,
) -> Result<Option<ProjectId>> {
    let request = match destination {
        Destination::Chat => return Ok(None),
        Destination::Project(project_id) => return Ok(Some(project_id)),
        Destination::Folder(path) => Request::AddProject { path },
        Destination::Clone { url, path, .. } => {
            *has_cloned = true;
            Request::CloneProject { url, path }
        }
    };
    let answer = target.read_with(cx, |client, _| client.request(request));
    match answer.await {
        Ok(Response::ProjectAdded(project_id)) => Ok(Some(project_id)),
        Ok(answer) => bail!("unexpected answer: {answer:?}"),
        Err(error) => {
            *has_cloned = false;
            Err(error)
        }
    }
}

fn first_progress(destination: &Destination) -> MoveProgress {
    match destination {
        Destination::Clone { name, .. } => MoveProgress::Cloning(name.clone()),
        _ => MoveProgress::Packing,
    }
}

/// Waits until the accepted thread can go: its turn is over, its subthreads' too, and what they
/// said was told. False once the move is off.
async fn wait_for_turn(
    this: &WeakEntity<Machines>,
    source: &Entity<ServerClient>,
    key: ThreadKey,
    id: &MoveId,
    cx: &mut AsyncApp,
) -> Result<bool> {
    let mut was_accepted = false;
    let mut accepted_by = cx.background_executor().timer(ACCEPTED_WITHIN);
    loop {
        // Before looking, so no change is missed.
        let (sender, changed) = oneshot::channel();
        let (is_accepted, works) = this.update(cx, |this, cx| {
            this.thread_moves.waiting.push(sender);
            let status = this
                .projects(key.machine, cx)
                .and_then(|store| store.read(cx).thread_status(key.thread));
            // Without its machine, asking says why.
            let works = status == Some(ThreadStatus::Working) && this.is_online(key.machine, cx);
            (this.is_accepted(key, id, cx), works)
        })?;
        if !is_accepted {
            if was_accepted {
                return Ok(false);
            }
            // The answer to the yes may be here before what it changed, and other changes too.
            let is_late = futures::future::select(changed, &mut accepted_by).await;
            if matches!(is_late, futures::future::Either::Right(_)) {
                bail!("The thread's machine didn't say it accepted the move.");
            }
            continue;
        }
        was_accepted = true;
        if works {
            changed.await.ok();
            continue;
        }
        let source = machine(source.clone(), cx);
        if thread_move::check(&source, key.thread)
            .await?
            .working
            .is_none()
        {
            return Ok(true);
        }
        // Something the thread's status doesn't show, such as a result about to be told.
        let timer = cx.background_executor().timer(LOOK_AGAIN);
        futures::future::select(changed, timer).await;
    }
}

/// `None` for an accepted move that was called off.
async fn run(
    this: &WeakEntity<Machines>,
    id: MoveId,
    new: NewMove,
    has_cloned: &mut bool,
    cx: &mut AsyncApp,
) -> Result<Option<MoveOutcome>> {
    let (source, mut target, from, to) = this.read_with(cx, |this, cx| {
        anyhow::Ok((
            this.client(new.key.machine, cx)
                .context("the machine is gone")?,
            this.client(new.to, cx).context("the machine is gone")?,
            this.moved_machine(new.key.machine, cx)
                .context("the machine isn't connected")?,
            this.moved_machine(new.to, cx)
                .context("the machine isn't connected")?,
        ))
    })??;
    if new.card.is_some() {
        if !wait_for_turn(this, &source, new.key, &id, cx).await? {
            return Ok(None);
        }
        // The machine the user said yes to, whatever this app has done to its list meanwhile.
        target = this.update(cx, |this, cx| {
            this.set_move_progress(new.key, first_progress(&new.destination), cx);
            this.show_local_move(new.key, Some(LocalMove::Going), cx);
            this.with_machine_id(&to.id, cx)
                .context("the machine isn't in this app any more")
        })??;
    }
    let project_id = project_there(&target, new.destination, has_cloned, cx).await?;
    this.update(cx, |this, cx| {
        this.set_move_progress(new.key, MoveProgress::Packing, cx)
    })
    .log_err();
    // On the same connection as what follows, so what's typed is saved before it's packed.
    this.update(cx, |_, cx| cx.emit(MachinesEvent::MovesNow(new.key)))
        .log_err();
    let (source, target) = (machine(source, cx), machine(target, cx));
    let check = thread_move::check(&source, new.key.thread).await?;
    if let Some(refusal) = check.refusal.or(check.working) {
        return Ok(Some(MoveOutcome::Stayed(refusal)));
    }
    let plan = MovePlan {
        id,
        thread_id: new.key.thread,
        from,
        to,
        project_id,
        agent_id: new.agent_id,
        account: new.account,
        same_login: new.same_login,
        commits: check.commits,
    };
    let outcome = thread_move::drive(&source, &target, plan, |step| {
        let progress = match step {
            MoveStep::Packing => MoveProgress::Packing,
            MoveStep::Sending { sent, total } => MoveProgress::Sending { sent, total },
            MoveStep::SettingUp => MoveProgress::SettingUp,
        };
        this.update(cx, |this, cx| this.set_move_progress(new.key, progress, cx))
            .ok();
    })
    .await;
    Ok(Some(outcome))
}

#[cfg(test)]
pub(crate) mod test_support;
#[cfg(test)]
mod tests;
