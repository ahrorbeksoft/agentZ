//! Moving a thread between two machines this client is connected to
//! ([`agentz_protocol::thread_move`]): [`drive`] passes the packed thread from its machine to
//! the other one and has each do its part, in the order that never leaves two of the thread or
//! none. [`settle`] ends a move whose answer was lost.
//!
//! Each machine is a function that sends it a request, so there's nothing here of how it's
//! reached: the app runs it over its connections, the web app in the browser, and the tests
//! between two servers in one process.

use std::collections::VecDeque;
use std::future::Future;
use std::time::Duration;

use agentz_protocol::accounts::AccountChoice;
use agentz_protocol::agents::AgentId;
use agentz_protocol::thread_move::{
    MOVE_PART_SIZE, MoveId, MoveRequest, MoveResponse, MovedMachine, PackedFile, Release,
};
use anyhow::{Context as _, Result, anyhow, bail};
use futures::future::BoxFuture;
use futures::stream::FuturesUnordered;
use futures::{FutureExt as _, StreamExt as _};
use projects::{ProjectId, ThreadId};
use web_time::Instant;

/// The most parts on their way at once.
const MAX_PARTS: usize = 16;
/// A part that comes back sooner lets one more go; one that takes longer halves them, so what
/// else goes over the connection waits a moment at worst.
const PART_TIME: Duration = Duration::from_secs(1);

/// Sends one of the machines a request. It's sent when it's called, in the order of the calls;
/// the future only waits for the answer.
pub trait Machine: Fn(MoveRequest) -> BoxFuture<'static, Result<MoveResponse>> {}
impl<F: Fn(MoveRequest) -> BoxFuture<'static, Result<MoveResponse>>> Machine for F {}

/// Boxes a request's future, for [`Machine`].
pub fn boxed(
    answer: impl Future<Output = Result<MoveResponse>> + Send + 'static,
) -> BoxFuture<'static, Result<MoveResponse>> {
    answer.boxed()
}

/// An id for a new move, which nothing else has.
pub fn new_move_id() -> MoveId {
    MoveId(uuid::Uuid::new_v4().simple().to_string())
}

/// What to move, and where to.
#[derive(Clone, Debug)]
pub struct MovePlan {
    pub id: MoveId,
    pub thread_id: ThreadId,
    /// The machines, as this app names them.
    pub from: MovedMachine,
    pub to: MovedMachine,
    /// The project there; `None` for a chat.
    pub project_id: Option<ProjectId>,
    pub agent_id: AgentId,
    pub account: AccountChoice,
    pub same_login: bool,
    /// The commits [`MoveRequest::Check`] offered.
    pub commits: Vec<String>,
}

/// How far a move is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MoveStep {
    Packing,
    Sending {
        sent: u64,
        total: u64,
    },
    /// The other machine was asked to take it: it can't be cancelled any more.
    SettingUp,
}

/// How a move ended.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MoveOutcome {
    /// It goes on there, as this thread.
    Moved(ThreadId),
    /// It goes on where it was, for this reason.
    Stayed(String),
    /// The other machine was asked, and its answer is lost: [`settle`] gets it once both are
    /// reached again. Until then the thread waits, shut.
    Unknown,
}

/// Moves the thread.
pub async fn drive(
    source: &impl Machine,
    target: &impl Machine,
    plan: MovePlan,
    mut on_step: impl FnMut(MoveStep),
) -> MoveOutcome {
    let id = plan.id.clone();
    on_step(MoveStep::Packing);
    if let Err(error) = send(source, target, plan, &mut on_step).await {
        let reason = format!("{error:#}");
        // Nothing was asked of the other machine, so the thread goes on here whatever it says.
        // Gone with its connection, its server gives the thread back by itself.
        source(MoveRequest::Release {
            id: id.clone(),
            why: Release::Failed(reason.clone()),
        })
        .await
        .ok();
        target(MoveRequest::Drop { id }).await.ok();
        return MoveOutcome::Stayed(reason);
    }
    on_step(MoveStep::SettingUp);
    let changed = match source(MoveRequest::Confirm { id: id.clone() }).await {
        Ok(MoveResponse::Confirmed { changed }) => changed,
        answer => {
            let reason = match answer {
                Err(error) => format!("{error:#}"),
                Ok(answer) => unexpected(&answer).to_string(),
            };
            // Refused, unless its answer was lost: then it waits for the other machine, which
            // hasn't been asked and says so.
            let released = source(MoveRequest::Release {
                id: id.clone(),
                why: Release::Failed(reason.clone()),
            })
            .await;
            return match released {
                Ok(_) => {
                    target(MoveRequest::Drop { id }).await.ok();
                    MoveOutcome::Stayed(reason)
                }
                Err(_) => MoveOutcome::Unknown,
            };
        }
    };
    settle(source, target, id, changed).await
}

/// Asks the target for its decision about a thread that waits for it
/// ([`projects::MoveState::Confirming`]) and has the source go by it. Any client connected to
/// both can, and more than one at once do no harm.
pub async fn settle(
    source: &impl Machine,
    target: &impl Machine,
    id: MoveId,
    changed: Vec<String>,
) -> MoveOutcome {
    let imported = target(MoveRequest::Import {
        id: id.clone(),
        changed,
    })
    .await;
    match imported {
        Ok(MoveResponse::Imported { thread_id }) => {
            // Lost on the way, it's said again once the source is back: it's still shut.
            source(MoveRequest::Finish { id, thread_id }).await.ok();
            MoveOutcome::Moved(thread_id)
        }
        Ok(MoveResponse::Refused(reason)) => {
            source(MoveRequest::Release {
                id,
                why: Release::Refused(reason.clone()),
            })
            .await
            .ok();
            MoveOutcome::Stayed(reason)
        }
        // No decision: only the two answers above are.
        Ok(_) | Err(_) => MoveOutcome::Unknown,
    }
}

/// Gives a thread that's being sent back to its machine. Too late once the other one was asked
/// to take it: the move goes on then, and this is an error.
pub async fn cancel(source: &impl Machine, target: &impl Machine, id: MoveId) -> Result<()> {
    source(MoveRequest::Release {
        id: id.clone(),
        why: Release::Cancelled,
    })
    .await?;
    target(MoveRequest::Drop { id }).await.ok();
    Ok(())
}

/// Everything until the target has all of it.
async fn send(
    source: &impl Machine,
    target: &impl Machine,
    plan: MovePlan,
    on_step: &mut impl FnMut(MoveStep),
) -> Result<()> {
    let have = match target(MoveRequest::Prepare {
        project_id: plan.project_id,
        commits: plan.commits,
    })
    .await?
    {
        MoveResponse::Prepared { have } => have,
        answer => return Err(unexpected(&answer)),
    };
    let files = match source(MoveRequest::Pack {
        id: plan.id.clone(),
        thread_id: plan.thread_id,
        from: plan.from,
        to: plan.to,
        have,
    })
    .await?
    {
        MoveResponse::Packed { files } => files,
        answer => return Err(unexpected(&answer)),
    };
    match target(MoveRequest::Receive {
        id: plan.id.clone(),
        project_id: plan.project_id,
        agent_id: plan.agent_id,
        account: plan.account,
        same_login: plan.same_login,
        files: files.clone(),
    })
    .await?
    {
        MoveResponse::Done => {}
        answer => return Err(unexpected(&answer)),
    }
    send_files(source, target, &plan.id, &files, on_step).await
}

/// One part of a file.
#[derive(Clone, Copy)]
struct Part {
    file: u32,
    offset: u64,
    length: u32,
}

fn parts(files: &[PackedFile]) -> impl Iterator<Item = Part> + '_ {
    files.iter().enumerate().flat_map(|(file, packed)| {
        let size = u64::from(MOVE_PART_SIZE);
        (0..packed.bytes.div_ceil(size)).map(move |index| {
            let offset = index * size;
            Part {
                file: file as u32,
                offset,
                length: (packed.bytes - offset).min(size) as u32,
            }
        })
    })
}

/// Reads the files from the source and writes them to the target, several parts on their way
/// at once and each machine asked in the parts' order.
async fn send_files(
    source: &impl Machine,
    target: &impl Machine,
    id: &MoveId,
    files: &[PackedFile],
    on_step: &mut impl FnMut(MoveStep),
) -> Result<()> {
    let total = files
        .iter()
        .fold(0_u64, |total, file| total.saturating_add(file.bytes));
    let mut parts = parts(files);
    let mut window = Window::default();
    // Asked of the source, and answered but behind one that isn't, in order.
    let mut reading = VecDeque::new();
    let mut writing = FuturesUnordered::new();
    let mut sent = 0;
    on_step(MoveStep::Sending { sent, total });
    loop {
        while reading.len() + writing.len() < window.parts {
            let Some(part) = parts.next() else {
                break;
            };
            let read = source(MoveRequest::ReadPart {
                id: id.clone(),
                file: part.file,
                offset: part.offset,
                length: part.length,
            });
            reading.push_back((part, Instant::now(), read));
        }
        if reading.is_empty() && writing.is_empty() {
            return Ok(());
        }
        // The first read, or any write.
        let read = async {
            match reading.front_mut() {
                Some((.., read)) => read.await,
                None => std::future::pending().await,
            }
        };
        futures::select_biased! {
            written = writing.select_next_some() => {
                let (written, bytes, started): (Result<MoveResponse>, u32, Instant) = written;
                match written? {
                    MoveResponse::Written { .. } => {}
                    answer => return Err(unexpected(&answer)),
                }
                sent += u64::from(bytes);
                window.part_took(started.elapsed());
                on_step(MoveStep::Sending { sent, total });
            }
            read = read.fuse() => {
                let (part, started, _) = reading.pop_front().context("no part was read")?;
                let data = match read? {
                    MoveResponse::Part { data } => data,
                    answer => return Err(unexpected(&answer)),
                };
                let write = target(MoveRequest::WritePart {
                    id: id.clone(),
                    file: part.file,
                    offset: part.offset,
                    data,
                });
                writing.push(async move { (write.await, part.length, started) }.boxed());
            }
        }
    }
}

/// How many parts are on their way at once.
struct Window {
    parts: usize,
}

impl Default for Window {
    fn default() -> Self {
        Self { parts: 1 }
    }
}

impl Window {
    fn part_took(&mut self, took: Duration) {
        self.parts = if took < PART_TIME {
            (self.parts + 1).min(MAX_PARTS)
        } else {
            (self.parts / 2).max(1)
        };
    }
}

fn unexpected(answer: &MoveResponse) -> anyhow::Error {
    anyhow!("unexpected answer to a move: {answer:?}")
}

/// Asks the thread's machine whether it can move.
pub async fn check(
    source: &impl Machine,
    thread_id: ThreadId,
) -> Result<agentz_protocol::thread_move::MoveCheck> {
    match source(MoveRequest::Check { thread_id }).await? {
        MoveResponse::Check(check) => Ok(check),
        answer => bail!(unexpected(&answer)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parts_cover_each_file_in_order() {
        let size = u64::from(MOVE_PART_SIZE);
        let files = [size * 2 + 1, 0, 5, size].map(|bytes| PackedFile {
            bytes,
            sha256: String::new(),
        });
        let parts: Vec<(u32, u64, u32)> = parts(&files)
            .map(|part| (part.file, part.offset, part.length))
            .collect();
        assert_eq!(
            parts,
            [
                (0, 0, MOVE_PART_SIZE),
                (0, size, MOVE_PART_SIZE),
                (0, size * 2, 1),
                (2, 0, 5),
                (3, 0, MOVE_PART_SIZE),
            ]
        );
    }

    /// On a slow connection the parts go one at a time soon, and many at once on a fast one.
    #[test]
    fn fewer_parts_go_while_they_take_long() {
        let mut window = Window::default();
        for _ in 0..40 {
            window.part_took(Duration::from_millis(300));
        }
        assert_eq!(window.parts, MAX_PARTS);
        for _ in 0..4 {
            window.part_took(Duration::from_secs(3));
        }
        assert_eq!(window.parts, 1);
        window.part_took(Duration::from_secs(3));
        assert_eq!(window.parts, 1);
    }
}
