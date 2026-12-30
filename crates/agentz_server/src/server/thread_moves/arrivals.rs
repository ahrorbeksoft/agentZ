//! The machine a thread comes to: room for its files, then the import, which decides once and
//! for good whether this machine has the thread ([`crate::moves::answers`]).
//!
//! The thread's own record in `state.json` is the last thing written, after its folder,
//! conversation and queue: a server that dies before it finds what was made at its next start
//! and undoes it, and one that dies after it has the thread.

use std::path::Path;
use std::sync::mpsc;
use std::time::Duration;

use agentz_protocol::accounts::AccountChoice;
use agentz_protocol::agents::{AgentId, InstallState};
use agentz_protocol::thread_move::{MoveId, MoveResponse, PackedFile};
use agentz_protocol::{ConnectionId, Response};
use anyhow::{Context as _, Result, anyhow, bail, ensure};
use collections::{HashMap, HashSet};
use projects::{ProjectId, ThreadCreator, ThreadId};
use util::ResultExt as _;

use super::super::{ClientId, Server};
use crate::moves::answers::{Answer, Answers};
use crate::moves::arriving::{self, Destination, Part};
use crate::moves::import::{self, Import, ImportUndo, Imported, OldCopy};
use crate::moves::{arrived, incoming_folder, remove_folder, work};

/// How long what arrived whole waits for the word to import it.
const KEPT_FOR: Duration = Duration::from_secs(24 * 60 * 60);

type AfterImports = Box<dyn FnOnce(&mut Server) + Send>;

pub(super) struct Arrivals {
    answers: Answers,
    arriving: HashMap<MoveId, Arriving>,
    /// The imports that run, with the requests each answers.
    importing: HashMap<MoveId, Vec<Waiting>>,
    after: Vec<AfterImports>,
    /// The threads that are listed here already and not on disk yet. They take nothing before
    /// that: a server that died then wouldn't have it, and neither would what's shown of them,
    /// which is replaced.
    unsaved: HashSet<ThreadId>,
}

/// A request to import, answered with the decision.
struct Waiting {
    client: ClientId,
    request: u64,
    changed: Vec<String>,
}

struct Arriving {
    /// The app that sends it, until all of it is here.
    sender: Option<ClientId>,
    parts: Option<mpsc::Sender<Part>>,
    writer: Option<std::thread::JoinHandle<()>>,
    is_complete: bool,
    since: std::time::Instant,
}

/// Where the app wants the thread.
pub(super) struct Asked {
    pub project_id: Option<ProjectId>,
    pub agent_id: AgentId,
    pub account: AccountChoice,
    pub same_login: bool,
}

impl Arrivals {
    pub(super) fn load(data_dir: &Path) -> Self {
        Self {
            answers: Answers::load(data_dir),
            arriving: HashMap::default(),
            importing: HashMap::default(),
            after: Vec::new(),
            unsaved: HashSet::default(),
        }
    }
}

impl Server {
    pub(super) fn prepare_for_move(
        &mut self,
        client: ClientId,
        id: u64,
        project_id: Option<ProjectId>,
        commits: Vec<String>,
    ) {
        let project = match project_id.map(|project_id| self.project_path(project_id)) {
            // A chat's repository, if it has one, starts empty.
            None => {
                let response = MoveResponse::Prepared { have: Vec::new() };
                return self.respond(client, id, Ok(Response::MoveThread(response)));
            }
            Some(Ok(project)) => project,
            Some(Err(error)) => return self.respond(client, id, Err(error)),
        };
        self.spawn_then(
            async move { work::has_commits(&project, &commits).await },
            move |server, have| {
                let response =
                    have.map(|have| Response::MoveThread(MoveResponse::Prepared { have }));
                server.respond(client, id, response)
            },
        );
    }

    pub(super) fn receive_thread(
        &mut self,
        client: ClientId,
        id: MoveId,
        files: Vec<PackedFile>,
        asked: Asked,
    ) -> Result<()> {
        ensure!(id.is_valid(), "that isn't a move's id");
        ensure!(
            self.moves.arrivals.answers.get(&id).is_none()
                && !self.moves.arrivals.arriving.contains_key(&id),
            "that thread was sent already"
        );
        if let Some(project_id) = asked.project_id {
            self.project_path(project_id)?;
        }
        let agent_id = asked.agent_id;
        ensure!(
            self.custom_agents.contains_key(&agent_id)
                || matches!(
                    self.registry.install_state(&agent_id),
                    InstallState::Installed { .. }
                ),
            "{} isn't installed there",
            self.agent_name(&agent_id)
        );
        let account = self.choose_account(&agent_id, asked.account)?;
        let account = self.runs_on(&agent_id, account)?;
        let (parts, writer) = arriving::start(
            incoming_folder(&self.data_dir, &id),
            Destination {
                project_id: asked.project_id,
                agent_id,
                account,
                same_login: asked.same_login,
            },
            files,
        )?;
        self.moves.arrivals.arriving.insert(
            id,
            Arriving {
                sender: Some(client),
                parts: Some(parts),
                writer: Some(writer),
                is_complete: false,
                since: std::time::Instant::now(),
            },
        );
        Ok(())
    }

    pub(super) fn write_part(
        &mut self,
        client: ClientId,
        request: u64,
        id: MoveId,
        file: u32,
        offset: u64,
        data: String,
    ) {
        let Some(parts) = self
            .moves
            .arrivals
            .arriving
            .get(&id)
            .and_then(|arriving| arriving.parts.clone())
        else {
            return self.respond(client, request, Err(anyhow!("there's no such move")));
        };
        let inputs = self.inputs.clone();
        let done = Box::new(move |progress: Result<arriving::Progress>| {
            inputs
                .unbounded_send(super::super::Input::Run(Box::new(move |server| {
                    if let Ok(progress) = &progress
                        && progress.is_complete
                        && let Some(arriving) = server.moves.arrivals.arriving.get_mut(&id)
                    {
                        arriving.is_complete = true;
                        arriving.sender = None;
                        arriving.parts = None;
                    }
                    let response = progress.map(|progress| {
                        Response::MoveThread(MoveResponse::Written {
                            received: progress.received,
                        })
                    });
                    server.respond(client, request, response)
                })))
                .ok();
        });
        let sent = parts.send(Part {
            file: file as usize,
            offset,
            data,
            done,
        });
        if sent.is_err() {
            self.respond(client, request, Err(anyhow!("the writer stopped")));
        }
    }

    /// Makes the thread of what arrived, or answers again what was decided.
    pub(super) fn import_thread(
        &mut self,
        client: ClientId,
        request: u64,
        id: MoveId,
        changed: Vec<String>,
    ) {
        if let Some(answer) = self.moves.arrivals.answers.get(&id) {
            let response = MoveResponse::from(answer.clone());
            return self.respond(client, request, Ok(Response::MoveThread(response)));
        }
        if let Some(waiting) = self.moves.arrivals.importing.get_mut(&id) {
            waiting.push(Waiting {
                client,
                request,
                changed,
            });
            return;
        }
        // Not a decision: the app asks again once the new server is there.
        if self.handing_off || self.stopping {
            let error = anyhow!("agentZ is updating its server; try again in a moment");
            return self.respond(client, request, Err(error));
        }
        self.moves.arrivals.importing.insert(
            id.clone(),
            vec![Waiting {
                client,
                request,
                changed: Vec::new(),
            }],
        );
        let is_complete = self
            .moves
            .arrivals
            .arriving
            .get(&id)
            .is_some_and(|arriving| arriving.is_complete);
        if !is_complete {
            return self.refuse_thread(id, "What was sent isn't there any more.".into());
        }
        let destination = arriving::destination(&incoming_folder(&self.data_dir, &id))
            .and_then(|destination| destination.context("it says nowhere for it to go"));
        let import = destination.and_then(|destination| {
            let project = destination
                .project_id
                .map(|project_id| self.project_path(project_id))
                .transpose()
                .context("the project was removed there")?;
            Ok(Import {
                id: id.clone(),
                data_dir: self.data_dir.clone(),
                incoming: incoming_folder(&self.data_dir, &id),
                destination,
                project,
                chats_folder: self
                    .projects
                    .chats_folder()
                    .context("chats have no folder")?
                    .to_path_buf(),
                machine_id: self.machine.id.clone(),
                new_thread_id: self.projects.reserve_thread_id(),
                changed,
                old_copies: self.old_copies(),
            })
        });
        let import = match import {
            Ok(import) => import,
            Err(error) => return self.refuse_thread(id, format!("{error:#}")),
        };
        self.spawn_then(
            async move {
                let imported = import::import(&import).await;
                (import, imported)
            },
            move |server, (import, imported)| match imported {
                Ok(imported) => server.keep_queue_of(import, imported),
                Err(error) => server.refuse_thread(import.id, format!("{error:#}")),
            },
        );
    }

    /// The copies that stayed here of threads that went to other machines, for one that comes
    /// back.
    fn old_copies(&self) -> Vec<OldCopy> {
        let threads = self.projects.threads();
        threads
            .iter()
            .filter(|thread| thread.has_moved())
            .map(|thread| {
                let is_used = threads.iter().any(|other| {
                    other.id != thread.id
                        && other.workspace == thread.workspace
                        && self.works_now(other.id)
                });
                OldCopy {
                    workspace: self
                        .projects
                        .thread_workspace(thread.id)
                        .filter(|_| !is_used)
                        .cloned(),
                    queue: self.queues.waiting(thread.id),
                    thread: thread.clone(),
                }
            })
            .collect()
    }

    /// The thread's queued messages go to disk before the thread: one saved without them would
    /// have lost them.
    fn keep_queue_of(&mut self, import: Import, mut imported: Imported) {
        let thread_id = imported.thread.id;
        for message_id in imported
            .queue
            .iter()
            .filter_map(|message| message.message_id)
        {
            self.message_ids.remember(thread_id, message_id);
        }
        let queue = std::mem::take(&mut imported.queue);
        // What the copy that stayed had.
        self.queues.remove(thread_id);
        let kept = self.queues.adopt(thread_id, queue);
        self.spawn_then(
            async move { tokio::task::spawn_blocking(kept).await.unwrap_or(false) },
            move |server, kept| {
                if kept {
                    server.add_imported(import, imported);
                } else {
                    let reason = "Its queued messages couldn't be written to disk.";
                    server.undo_import(import, thread_id, reason);
                }
            },
        );
    }

    fn add_imported(&mut self, import: Import, mut imported: Imported) {
        let thread_id = imported.thread.id;
        let is_still_a_copy = self
            .projects
            .thread(thread_id)
            .is_some_and(|thread| thread.has_moved());
        if imported.takes_up && !is_still_a_copy {
            return self.undo_import(import, thread_id, "It was changed there meanwhile.");
        }
        // The one a thread that came back left is the project's already.
        let mut new_workspace = None;
        if let Some(project_id) = import.destination.project_id {
            if self.projects.project(project_id).is_none() {
                return self.undo_import(import, thread_id, "The project was removed there.");
            }
            if let Some(workspace) = imported.workspace {
                if self
                    .projects
                    .workspace(project_id, &workspace.path)
                    .is_none()
                {
                    new_workspace = Some((project_id, workspace.path.clone()));
                }
                self.adopt_workspace(project_id, workspace);
            }
        }
        self.moves.arrivals.unsaved.insert(thread_id);
        let artifacts = std::mem::take(&mut imported.artifacts);
        let prompt = imported.prompt.take();
        let copy = if imported.takes_up {
            self.projects.take_up_thread(imported.thread)
        } else {
            self.projects.add_moved_thread(imported.thread);
            None
        };
        let saved = self.projects.flush_saves_later();
        self.spawn_then(
            async move { tokio::task::spawn_blocking(saved).await.unwrap_or(false) },
            move |server, saved| {
                if saved {
                    server.artifacts.adopt(artifacts);
                    server.imported(import, thread_id, prompt);
                    return;
                }
                if let Some((project_id, path)) = new_workspace {
                    server.projects.remove_workspace(project_id, &path);
                }
                match copy {
                    Some(copy) => {
                        server.projects.take_up_thread(copy);
                    }
                    None => server.projects.delete_thread(thread_id),
                }
                server.moves.arrivals.unsaved.remove(&thread_id);
                server.undo_import(import, thread_id, "Its state couldn't be written to disk.");
            },
        );
    }

    /// The thread is on disk, and so on this machine for good.
    fn imported(&mut self, import: Import, thread_id: ThreadId, prompt: Option<String>) {
        log::info!("thread {} came from another machine", thread_id.0);
        self.answer_import(import.id, Answer::Imported(thread_id));
        // Shown as the copy that stayed, until now. Only what's opened now has an agent, so
        // nothing is sent before.
        self.moves.arrivals.unsaved.remove(&thread_id);
        self.open_again(thread_id);
        if let Some(at) = self
            .projects
            .thread(thread_id)
            .and_then(|thread| thread.continues_at)
        {
            self.wait_until(thread_id, at);
        }
        // What the user accepted for the agent to go on with, before what they queued. Sent here
        // alone, never as the answer is given again.
        if let Some(prompt) = prompt {
            self.update_thread(ConnectionId::Thread(thread_id), |thread| {
                thread.send_from(prompt, ThreadCreator::Thread(thread_id))
            })
            .context("going on with a moved thread")
            .log_err();
        }
        // What was queued goes to its agent as it would have there.
        if self.queues.has_messages(thread_id) {
            self.update_thread(ConnectionId::Thread(thread_id), |_| {})
                .context("sending what a moved thread had queued")
                .log_err();
        }
    }

    fn undo_import(&mut self, import: Import, thread_id: ThreadId, reason: &'static str) {
        self.queues.remove(thread_id);
        self.message_ids.forget_thread(thread_id);
        self.spawn_then(
            async move {
                let undo = import::unfinished(&import.incoming).log_err().flatten();
                if let Some(undo) = &undo {
                    import::undo(&import.data_dir, &import.incoming, undo)
                        .await
                        .log_err();
                }
                (import.id, undo)
            },
            move |server, (id, undo)| {
                if let Some(undo) = undo {
                    server.put_queue_back(undo);
                }
                server.refuse_thread(id, reason.into());
            },
        );
    }

    /// Queues what the copy that stayed had queued again, after the thread didn't come back.
    fn put_queue_back(&mut self, undo: ImportUndo) {
        self.queues.remove(undo.thread_id);
        drop(self.queues.adopt(undo.thread_id, undo.old_queue));
        self.show_queue(undo.thread_id);
    }

    fn refuse_thread(&mut self, id: MoveId, reason: String) {
        log::info!("refused a thread from another machine: {reason}");
        self.answer_import(id, Answer::Refused(reason));
    }

    /// Decides, forgets what arrived, and tells everyone who asked, in that order.
    fn answer_import(&mut self, id: MoveId, answer: Answer) {
        let arrivals = &mut self.moves.arrivals;
        let write = arrivals.answers.decide(id.clone(), answer.clone());
        arrivals.arriving.remove(&id);
        let incoming = incoming_folder(&self.data_dir, &id);
        self.spawn_then(
            async move {
                import::settle(&incoming).await.log_err();
                tokio::task::spawn_blocking(move || {
                    write().log_err();
                    remove_folder(&incoming).log_err();
                })
                .await
                .log_err();
            },
            move |server, ()| {
                let waiting = server
                    .moves
                    .arrivals
                    .importing
                    .remove(&id)
                    .unwrap_or_default();
                for Waiting {
                    client, request, ..
                } in waiting
                {
                    let response = MoveResponse::from(answer.clone());
                    server.respond(client, request, Ok(Response::MoveThread(response)));
                }
                server.run_after_imports();
            },
        );
    }

    /// An import ended: what waited for the last of them goes on.
    fn run_after_imports(&mut self) {
        if !self.is_importing() {
            for then in std::mem::take(&mut self.moves.arrivals.after) {
                then(self);
            }
        }
    }

    /// The thread came from another machine and isn't on disk yet.
    pub(in crate::server) fn is_being_saved(&self, thread_id: ThreadId) -> bool {
        self.moves.arrivals.unsaved.contains(&thread_id)
    }

    pub(super) fn drop_arrival(&mut self, id: &MoveId) -> Result<()> {
        if self.moves.arrivals.importing.contains_key(id) {
            bail!("the thread is being taken over already");
        }
        if let Some(Answer::Imported(_)) = self.moves.arrivals.answers.get(id) {
            bail!("the thread is here already");
        }
        self.forget_arrived(id);
        Ok(())
    }

    fn forget_arrived(&mut self, id: &MoveId) {
        let folder = incoming_folder(&self.data_dir, id);
        // Dropped with its sender, the writer ends, and only then is the folder nobody's.
        let writer = self
            .moves
            .arrivals
            .arriving
            .remove(id)
            .and_then(|arriving| arriving.writer);
        self.runtime.spawn_blocking(move || {
            if writer.is_some_and(|writer| writer.join().is_err()) {
                log::error!("the writer of a thread that arrived panicked");
            }
            remove_folder(&folder).log_err();
        });
    }

    /// The app that sent a thread went before all of it was here.
    pub(super) fn sender_gone(&mut self, client: ClientId) {
        let cut_short: Vec<MoveId> = self
            .moves
            .arrivals
            .arriving
            .iter()
            .filter(|(_, arriving)| arriving.sender == Some(client))
            .map(|(id, _)| id.clone())
            .collect();
        for id in cut_short {
            self.forget_arrived(&id);
        }
    }

    /// Forgets the threads that arrived and that nobody asked to import.
    pub(in crate::server) fn forget_old_arrivals(&mut self) {
        let arrivals = &self.moves.arrivals;
        let old: Vec<MoveId> = arrivals
            .arriving
            .iter()
            .filter(|(id, arriving)| {
                arriving.is_complete
                    && arriving.since.elapsed() > KEPT_FOR
                    && !arrivals.importing.contains_key(*id)
            })
            .map(|(id, _)| id.clone())
            .collect();
        for id in old {
            self.forget_arrived(&id);
        }
    }

    pub(in crate::server) fn is_importing(&self) -> bool {
        !self.moves.arrivals.importing.is_empty()
    }

    /// Runs `then` once no import does.
    #[cfg(unix)]
    pub(in crate::server) fn after_imports(
        &mut self,
        then: impl FnOnce(&mut Server) + Send + 'static,
    ) {
        self.moves.arrivals.after.push(Box::new(then));
    }

    /// As the server starts: an import that was cut short is undone, unless its thread was
    /// saved, and what arrived whole still waits for a while.
    pub(super) fn recover_arrivals(&mut self) {
        for thread in self.projects.threads() {
            // The ones before brought it to other machines, or here before it left.
            if let Some(moved) = thread.moves.last() {
                self.moves
                    .arrivals
                    .answers
                    .knows_thread(&moved.id, thread.id);
            }
        }
        for id in arrived(&self.data_dir) {
            let folder = incoming_folder(&self.data_dir, &id);
            let is_decided = self.moves.arrivals.answers.get(&id).is_some();
            let is_complete = arriving::destination(&folder).log_err().flatten().is_some();
            let unfinished = match is_decided {
                true => None,
                false => import::unfinished(&folder).log_err().flatten(),
            };
            if is_decided {
                self.spawn_then(
                    async move { import::settle(&folder).await.log_err() },
                    move |server, _| server.forget_arrived(&id),
                );
                continue;
            }
            if !is_complete {
                self.forget_arrived(&id);
                continue;
            }
            self.moves.arrivals.arriving.insert(
                id.clone(),
                Arriving {
                    sender: None,
                    parts: None,
                    writer: None,
                    is_complete: true,
                    since: std::time::Instant::now(),
                },
            );
            if let Some(undo) = unfinished {
                self.undo_cut_short(id, undo);
            }
        }
    }

    fn undo_cut_short(&mut self, id: MoveId, undo: ImportUndo) {
        log::info!("undoing the import a restart cut short");
        // Its files go now: the next thread made mustn't open with them.
        self.projects.skip_thread_id(undo.thread_id);
        let incoming = incoming_folder(&self.data_dir, &id);
        import::undo_files(&self.data_dir, &incoming, &undo).log_err();
        import::note_cut_short(&incoming, &undo).log_err();
        self.put_queue_back(undo.clone());
        // They were listed as the server started.
        self.artifacts.reload();
        // Its folder takes git a moment. An import asked for meanwhile waits for it.
        self.moves.arrivals.importing.insert(id.clone(), Vec::new());
        let data_dir = self.data_dir.clone();
        self.spawn_then(
            async move { import::undo(&data_dir, &incoming, &undo).await.log_err() },
            move |server, _| {
                let waiting = server
                    .moves
                    .arrivals
                    .importing
                    .remove(&id)
                    .unwrap_or_default();
                for Waiting {
                    client,
                    request,
                    changed,
                } in waiting
                {
                    server.import_thread(client, request, id.clone(), changed);
                }
                server.run_after_imports();
            },
        );
    }
}
