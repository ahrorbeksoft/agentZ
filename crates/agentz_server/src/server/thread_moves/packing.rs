//! Looking at a thread's folder before it moves, packing the thread, and reading what was
//! packed to the app part by part.

use std::io::{Read as _, Seek as _, SeekFrom};
use std::time::SystemTime;

use agentz_protocol::Response;
use agentz_protocol::agents::AgentId;
use agentz_protocol::thread_move::{MOVE_PART_SIZE, MoveCheck, MoveId, MoveResponse, MoveState};
use anyhow::{Context as _, Result, anyhow, ensure};
use base64::Engine as _;
use projects::{ThreadId, WorkspaceKind};
use util::ResultExt as _;

use super::super::{ClientId, Server};
use crate::moves::package::{self, Packed, Packing};
use crate::moves::work::{self, SentWork};
use crate::moves::{outgoing_folder, packed_path, remove_folder};
use crate::{continuations, moves};

/// A folder as it was packed.
#[derive(Clone)]
pub(super) struct PackedFolder {
    /// `None` for a chat's files, which are told by their times.
    sent: Option<SentWork>,
    at: SystemTime,
}

impl Server {
    /// What the dialog says before the user moves the thread. Changes nothing.
    pub(super) fn check_move(&mut self, client: ClientId, id: u64, thread_id: ThreadId) {
        if self.projects.thread(thread_id).is_none() {
            return self.respond(client, id, Err(anyhow!("no such thread")));
        }
        self.look_whether_it_moves(thread_id, move |server, check| {
            server.respond(
                client,
                id,
                Ok(Response::MoveThread(MoveResponse::Check(check))),
            )
        });
    }

    /// Whether the thread can go, and what stays and stops.
    pub(in crate::server) fn look_whether_it_moves(
        &mut self,
        thread_id: ThreadId,
        done: impl FnOnce(&mut Server, MoveCheck) + Send + 'static,
    ) {
        let mut check = MoveCheck {
            refusal: self.move_refusal(thread_id),
            working: self.still_works(thread_id),
            commits: Vec::new(),
            stays: Vec::new(),
            stops: self.stops_with(thread_id),
            continues_at: None,
        };
        let mut is_chat = false;
        if let Some(thread) = self.projects.thread(thread_id) {
            check.continues_at = thread.continues_at;
            is_chat = thread.is_chat();
        }
        let subthreads = self
            .projects
            .thread_and_subthreads(thread_id)
            .len()
            .saturating_sub(1);
        let folder = self.projects.thread_folder(thread_id);
        self.spawn_then(
            async move {
                if check.refusal.is_none()
                    && let Some(folder) = folder
                    && let Err(error) = look_at(&mut check, folder, is_chat).await
                {
                    check.refusal = Some(format!("{error:#}"));
                }
                match subthreads {
                    0 => {}
                    1 => check.stays.push("1 subthread".into()),
                    count => check.stays.push(format!("{count} subthreads")),
                }
                check
            },
            done,
        );
    }

    /// Packs the thread, whose agent has paused or which has none.
    pub(super) fn pack_thread(&mut self, thread_id: ThreadId) {
        let Some((id, outgoing)) = self
            .moves
            .outgoing
            .iter_mut()
            .find(|(_, outgoing)| outgoing.thread_id == thread_id && !outgoing.is_paused)
        else {
            return;
        };
        outgoing.is_paused = true;
        let id = id.clone();
        let (from, have) = (outgoing.from.clone(), outgoing.have.clone());
        let packing = match self.packing(&id, thread_id, from, have) {
            Ok(packing) => packing,
            Err(error) => return self.move_failed(&id, &format!("{error:#}")),
        };
        self.spawn_then(
            async move {
                let at = SystemTime::now();
                (at, package::pack(packing).await)
            },
            move |server, (at, packed)| server.thread_packed(id, at, packed),
        );
    }

    fn packing(
        &self,
        id: &MoveId,
        thread_id: ThreadId,
        from: agentz_protocol::thread_move::MovedMachine,
        have: Vec<String>,
    ) -> Result<Packing> {
        let thread = self
            .projects
            .thread(thread_id)
            .context("The thread is gone.")?
            .clone();
        let running = self.threads.get(&thread_id);
        let handoffs = match running {
            Some(running) => running.state.pending_handoffs.clone(),
            None => continuations::load(&self.data_dir, thread_id)?,
        };
        let subthreads = self
            .projects
            .thread_and_subthreads(thread_id)
            .into_iter()
            .filter(|id| *id != thread_id)
            .filter_map(|id| {
                let subthread = self.projects.thread(id)?;
                let mut facts = Vec::new();
                if let Some(outcome) = subthread
                    .task
                    .as_ref()
                    .and_then(|task| task.outcome.as_ref())
                {
                    facts.push(outcome.end.as_str().to_string());
                } else if subthread.is_subchat() {
                    facts.push("a side chat".to_string());
                }
                if subthread.workspace != thread.workspace
                    && let Some(branch) = self
                        .projects
                        .thread_workspace(id)
                        .and_then(|workspace| workspace.branch.as_ref())
                {
                    facts.push(format!("branch {branch}"));
                }
                Some(match facts.as_slice() {
                    [] => format!("“{}”", subthread.title),
                    facts => format!("“{}” ({})", subthread.title, facts.join(", ")),
                })
            })
            .collect();
        let (queue, _) = self.queues.state(thread_id);
        let queue = queue
            .into_iter()
            .map(|mut message| {
                for part in &mut message.prompt {
                    if let agentz_protocol::PromptPart::Thread(mentioned) = part {
                        let title = self
                            .projects
                            .thread(*mentioned)
                            .map(|thread| thread.title.clone())
                            .unwrap_or_default();
                        *part = agentz_protocol::PromptPart::Text(format!("@{title}"));
                    }
                }
                message
            })
            .collect();
        let kind = self
            .projects
            .thread_workspace(thread_id)
            .map_or(WorkspaceKind::Worktree, |workspace| workspace.kind);
        Ok(Packing {
            id: id.clone(),
            data_dir: self.data_dir.clone(),
            from,
            transcript: running
                .and_then(|running| running.transcript())
                .map(Into::into),
            saver: self.transcript_saver.handle(),
            agent_name: thread
                .agent_id
                .clone()
                .map(|agent_id| self.agent_name(&AgentId::new(agent_id)).to_string())
                .unwrap_or_else(|| "Agent".into()),
            handoffs,
            queue,
            subthreads,
            folder: self
                .projects
                .thread_folder(thread_id)
                .context("The thread has no folder.")?,
            kind,
            checkpoints: self
                .checkpoints(thread_id)
                .context("The thread has no folder.")?,
            attachments: self.attachments_for_thread(thread_id),
            artifacts: self.artifacts.of_thread(thread_id),
            have,
            thread,
        })
    }

    fn thread_packed(&mut self, id: MoveId, at: SystemTime, packed: Result<Packed>) {
        let Some(outgoing) = self.moves.outgoing.get_mut(&id) else {
            // Given back while it was packed.
            return self.forget_packed(&id);
        };
        let thread_id = outgoing.thread_id;
        let packed = match packed {
            Ok(packed) => packed,
            Err(error) => return self.move_failed(&id, &format!("{error:#}")),
        };
        outgoing.packed = Some(PackedFolder {
            sent: packed.sent,
            at,
        });
        let request = outgoing.packing.take();
        self.projects.set_left_folder(thread_id, packed.left);
        if let Some((client, request)) = request {
            let response = MoveResponse::Packed {
                files: packed.files,
            };
            self.respond(client, request, Ok(Response::MoveThread(response)));
        }
    }

    pub(super) fn forget_packed(&self, id: &MoveId) {
        let folder = outgoing_folder(&self.data_dir, id);
        self.runtime.spawn_blocking(move || {
            remove_folder(&folder).log_err();
        });
    }

    pub(super) fn read_part(
        &mut self,
        client: ClientId,
        request: u64,
        id: &MoveId,
        file: u32,
        offset: u64,
        length: u32,
    ) {
        let is_sent = self
            .moves
            .outgoing
            .get(id)
            .is_some_and(|outgoing| outgoing.packed.is_some());
        if !is_sent {
            return self.respond(client, request, Err(anyhow!("there's no such move")));
        }
        let path = packed_path(&moves::outgoing_folder(&self.data_dir, id), file as usize);
        self.spawn_then(
            async move {
                tokio::task::spawn_blocking(move || {
                    let mut file = std::fs::File::open(&path).context("there's no such file")?;
                    file.seek(SeekFrom::Start(offset))?;
                    let mut data = Vec::new();
                    file.take(u64::from(length.min(MOVE_PART_SIZE)))
                        .read_to_end(&mut data)?;
                    anyhow::Ok(base64::engine::general_purpose::STANDARD.encode(data))
                })
                .await
                .context("reading what was packed")?
            },
            move |server, data| {
                let response = data.map(|data| Response::MoveThread(MoveResponse::Part { data }));
                server.respond(client, request, response)
            },
        );
    }

    /// The app asks the other machine to take the thread next. First the folder is looked at
    /// again: an editor or a dev server may have written in it since it was packed, and what
    /// they wrote stays here.
    pub(super) fn confirm_move(&mut self, client: ClientId, request: u64, id: MoveId) {
        let packed = match self.sent_by(client, &id) {
            Ok((thread_id, packed)) => self
                .projects
                .thread_folder(thread_id)
                .context("the thread has no folder")
                .map(|folder| (folder, packed)),
            Err(error) => Err(error),
        };
        let (folder, packed) = match packed {
            Ok(packed) => packed,
            Err(error) => return self.respond(client, request, Err(error)),
        };
        self.spawn_then(
            async move {
                match &packed.sent {
                    Some(sent) => work::changed_since(&folder, sent).await,
                    None => work::chat_changed_since(folder, packed.at).await,
                }
            },
            move |server, changed| match changed {
                Ok(changed) => server.confirm_sent(client, request, id, changed),
                Err(error) => server.respond(client, request, Err(error)),
            },
        );
    }

    /// The thread a move sends, once all of it is packed.
    fn sent_by(&self, client: ClientId, id: &MoveId) -> Result<(ThreadId, PackedFolder)> {
        let outgoing = self
            .moves
            .outgoing
            .get(id)
            .context("there's no such move")?;
        ensure!(
            outgoing.client == Some(client),
            "another app is moving the thread"
        );
        ensure!(
            self.is_being_sent(outgoing.thread_id),
            "the thread isn't being sent"
        );
        let packed = outgoing
            .packed
            .clone()
            .context("the thread is still packed")?;
        Ok((outgoing.thread_id, packed))
    }

    /// The state is on disk before the app hears: a server that came back without it would open
    /// the thread again, beside the one there.
    fn confirm_sent(&mut self, client: ClientId, request: u64, id: MoveId, changed: Vec<String>) {
        // It may have been given back while the folder was looked at.
        let thread_id = match self.sent_by(client, &id) {
            Ok((thread_id, _)) => thread_id,
            Err(error) => return self.respond(client, request, Err(error)),
        };
        self.projects.set_move_state(
            thread_id,
            MoveState::Confirming {
                changed: changed.clone(),
            },
        );
        self.forget_packed(&id);
        let saved = self.projects.flush_saves_later();
        self.spawn_then(
            async move { tokio::task::spawn_blocking(saved).await.unwrap_or(false) },
            move |server, saved| {
                let result = if saved {
                    Ok(Response::MoveThread(MoveResponse::Confirmed { changed }))
                } else {
                    server.move_failed(&id, "Its state couldn't be written to disk.");
                    Err(anyhow!("its state couldn't be written to disk"))
                };
                server.respond(client, request, result);
            },
        );
    }
}

async fn look_at(check: &mut MoveCheck, folder: std::path::PathBuf, is_chat: bool) -> Result<()> {
    if is_chat && !work::repository_of_chat(&folder).await {
        check.refusal = work::chat_refusal(folder.clone(), work::MAX_MOVE_BYTES).await?;
        if check.refusal.is_none() {
            check.stays = work::chat_stays(folder).await?;
        }
        return Ok(());
    }
    let looked = work::check(&folder).await?;
    check.refusal = looked.refusal;
    check.stays = looked.stays;
    if check.refusal.is_none() && !is_chat {
        check.commits = work::offered_commits(&folder).await?;
    }
    Ok(())
}
