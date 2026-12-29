//! A machine's local copy: its session and the threads opened lately, kept so the app draws
//! them at once as it starts or reconnects, then asks the server only for what changed since
//! (`Request::ResubscribeSession` with the projects' revision, `Request::ResumeThread` with
//! each thread's copy and revision). From an internet cafe every round trip costs 300 ms or
//! more, and a window tens of kilobytes.
//!
//! The copy is kept in memory for every machine, so a thread opened again resumes; it's
//! written to disk only where that's wanted ([`keeps_copy_on_disk`]): a file in the data
//! directory for a machine other than this Mac (whose server answers at once), and in a
//! browser IndexedDB, only while what the browser writes outlives the tab (Remember me,
//! `browser_data.rs`). Delete local data deletes it there.
//!
//! What's drawn from it reads as not up to date the way a machine connecting always has
//! ("Connecting…" until the session is in): nothing new is shown.

#[cfg(target_family = "wasm")]
pub(crate) mod indexed_db;

use std::sync::Arc;
use std::time::Duration;

use agentz_protocol::thread::{ElidedBody, ThreadView, TurnOutline};
use agentz_protocol::{ConnectionId, ProjectsRevision, SessionSnapshot};
use anyhow::{Context as _, Result};
#[cfg(not(target_family = "wasm"))]
use gpui::AppContext as _;
use gpui::{AsyncApp, Context, Task, WeakEntity};
use serde::{Deserialize, Serialize};
use util::ResultExt as _;

use super::ServerClient;
use crate::machines::MachineId;

/// The threads kept per machine: the most recently opened.
pub(crate) const THREADS_KEPT: usize = 20;
/// The most a machine's copy takes on disk; the oldest threads go first past it.
const MOST_BYTES: usize = 16 * 1024 * 1024;
/// How long after a change the copy takes it in, and is written once nothing more changes.
const SAVE_AFTER: Duration = Duration::from_secs(2);
/// How often it's written while changes keep coming: a streaming turn's are seldom worth it,
/// since the server only knows a copy's last few updates.
const SAVE_EVERY: Duration = Duration::from_secs(30);

/// What's kept of a machine. Cloning it is cheap, to write it off the UI thread.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub(crate) struct MachineCopy {
    /// The session as last taken in, its projects as the app has them now
    /// (`projects_revision`).
    #[serde(default)]
    pub(crate) session: Option<Arc<SessionSnapshot>>,
    /// The threads opened lately, most recently opened first.
    #[serde(default)]
    pub(crate) threads: Vec<Arc<ThreadCopy>>,
}

/// A thread as the app held it, matching the server's copy `copy` at `revision`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct ThreadCopy {
    pub(crate) connection: ConnectionId,
    pub(crate) copy: u64,
    pub(crate) revision: u64,
    pub(crate) view: ThreadView,
    pub(crate) first_loaded: usize,
    #[serde(default)]
    pub(crate) elided: Vec<ElidedBody>,
    #[serde(default)]
    pub(crate) outline: Vec<TurnOutline>,
}

impl ThreadCopy {
    /// What it was as of: the same for a copy that's still current.
    fn resume_point(&self) -> (u64, u64) {
        (self.copy, self.revision)
    }
}

impl MachineCopy {
    /// Keeps `thread` in its place, or first when it's new, dropping the oldest past
    /// [`THREADS_KEPT`].
    pub(crate) fn keep_thread(&mut self, thread: ThreadCopy) {
        match self
            .threads
            .iter_mut()
            .find(|kept| kept.connection == thread.connection)
        {
            Some(kept) => *kept = Arc::new(thread),
            None => {
                self.threads.insert(0, Arc::new(thread));
                self.threads.truncate(THREADS_KEPT);
            }
        }
    }

    /// The thread was opened: it's the most recent.
    pub(crate) fn opened(&mut self, connection: ConnectionId) {
        if let Some(index) = self
            .threads
            .iter()
            .position(|thread| thread.connection == connection)
        {
            let thread = self.threads.remove(index);
            self.threads.insert(0, thread);
        }
    }

    pub(crate) fn thread(&self, connection: ConnectionId) -> Option<&Arc<ThreadCopy>> {
        self.threads
            .iter()
            .find(|thread| thread.connection == connection)
    }

    pub(crate) fn forget_thread(&mut self, connection: ConnectionId) {
        self.threads
            .retain(|thread| thread.connection != connection);
    }

    /// As written: JSON, without the oldest threads past [`MOST_BYTES`].
    pub(crate) fn to_json(&self) -> Result<String> {
        self.to_json_within(MOST_BYTES)
    }

    fn to_json_within(&self, most_bytes: usize) -> Result<String> {
        let to_json = |copy: &Self| serde_json::to_string(copy).context("writing a machine's copy");
        let mut json = to_json(self)?;
        let mut copy = self.clone();
        while json.len() > most_bytes && !copy.threads.is_empty() {
            // As many as it's over by at once, rather than writing it all again for each.
            let mut over = json.len() - most_bytes;
            while over > 0
                && let Some(oldest) = copy.threads.pop()
            {
                let bytes = serde_json::to_string(&oldest).context("measuring a thread")?;
                over = over.saturating_sub(bytes.len());
            }
            json = to_json(&copy)?;
        }
        Ok(json)
    }
}

/// Whether a machine's copy is written to disk: in a browser while what it writes outlives
/// the tab (signed in with Remember me, or not signed in, as `localStorage` has always been
/// kept); in the desktop app for every machine but this Mac.
pub(crate) fn keeps_copy_on_disk(machine: MachineId, in_browser: bool, remembered: bool) -> bool {
    if in_browser {
        remembered
    } else {
        machine != MachineId::Local
    }
}

fn keeps_on_disk(machine: MachineId) -> bool {
    #[cfg(target_family = "wasm")]
    return keeps_copy_on_disk(machine, true, crate::web_storage::is_remembered());
    #[cfg(not(target_family = "wasm"))]
    keeps_copy_on_disk(machine, false, true)
}

/// The machine's copy as the client holds it.
#[derive(Default)]
pub(super) struct LocalCopy {
    pub(super) copy: MachineCopy,
    /// The projects' revision the app holds, to resume the session from.
    pub(super) projects_revision: Option<ProjectsRevision>,
    /// Takes in what changed every [`SAVE_AFTER`] and writes it, until nothing more changes.
    save: Option<Task<()>>,
    /// Something changed since `save` last took in.
    changes_go_on: bool,
}

#[cfg(not(target_family = "wasm"))]
fn path(machine: MachineId) -> std::path::PathBuf {
    paths::data_dir()
        .join("machines")
        .join(format!("{}-copy.json", machine.slug()))
}

#[cfg(not(target_family = "wasm"))]
async fn read(machine: MachineId, cx: &mut AsyncApp) -> Result<Option<String>> {
    cx.background_spawn(async move {
        crate::storage::read(&path(machine))?
            .map(String::from_utf8)
            .transpose()
            .context("reading a machine's copy")
    })
    .await
}

#[cfg(target_family = "wasm")]
async fn read(machine: MachineId, _: &mut AsyncApp) -> Result<Option<String>> {
    indexed_db::read(&machine.slug()).await
}

#[cfg(all(not(target_family = "wasm"), not(test)))]
async fn write(machine: MachineId, copy: MachineCopy, cx: &mut AsyncApp) -> Result<()> {
    cx.background_spawn(async move {
        // One a power loss broke is left out as it's read, and the server sends what it held.
        crate::storage::write_quickly(&path(machine), copy.to_json()?.as_bytes())
    })
    .await
}

/// Tests keep what's written in memory, written on the background executor as the file is.
#[cfg(all(not(target_family = "wasm"), test))]
async fn write(machine: MachineId, copy: MachineCopy, cx: &mut AsyncApp) -> Result<()> {
    cx.background_spawn(async move {
        let json = copy.to_json()?;
        tests::WRITTEN
            .lock()
            .map_err(|_| anyhow::anyhow!("the written copies' lock is poisoned"))?
            .push((machine, json));
        Ok(())
    })
    .await
}

#[cfg(target_family = "wasm")]
async fn write(machine: MachineId, copy: MachineCopy, cx: &mut AsyncApp) -> Result<()> {
    let json = cx
        .background_executor()
        .spawn(async move { copy.to_json() })
        .await?;
    indexed_db::write(&machine.slug(), json).await
}

impl ServerClient {
    /// Reads the machine's copy before it first connects, draws it, and has the first
    /// flight resume from it.
    pub(super) async fn load_local_copy(this: &WeakEntity<Self>, cx: &mut AsyncApp) {
        let Ok(machine) = this.read_with(cx, |this, _| this.machine) else {
            return;
        };
        if !keeps_on_disk(machine) {
            return;
        }
        let copy = match read(machine, cx).await {
            Ok(Some(json)) => serde_json::from_str::<MachineCopy>(&json)
                .context("reading a machine's copy")
                .log_err(),
            Ok(None) => None,
            Err(error) => {
                log::error!("{error:#}");
                None
            }
        };
        if let Some(copy) = copy {
            this.update(cx, |this, cx| this.restore_local_copy(copy, cx))
                .ok();
        }
    }

    /// Draws `copy` until the server answers: its session, and its threads as they open.
    pub(crate) fn restore_local_copy(&mut self, copy: MachineCopy, cx: &mut Context<Self>) {
        // The server answered first: what it said is newer.
        if self.session_loaded {
            return;
        }
        let MachineCopy { session, threads } = copy;
        if let Some(session) = session {
            self.local_copy.projects_revision = Some(session.projects_revision);
            self.restore_session(Arc::unwrap_or_clone(session), cx);
        }
        // A thread opened meanwhile has its own.
        for thread in threads.into_iter().rev() {
            if self.local_copy.copy.thread(thread.connection).is_none() {
                self.local_copy.copy.threads.insert(0, thread);
            }
        }
        self.local_copy.copy.threads.truncate(THREADS_KEPT);
        cx.notify();
    }

    /// The thread as kept here, to draw it at once and resume from.
    pub(crate) fn local_thread_copy(&self, connection: ConnectionId) -> Option<Arc<ThreadCopy>> {
        self.local_copy.copy.thread(connection).cloned()
    }

    /// The projects' revision the app holds, to resume the session from.
    pub(super) fn projects_revision(&self) -> Option<ProjectsRevision> {
        self.local_copy.projects_revision
    }

    pub(super) fn note_projects_revision(&mut self, revision: ProjectsRevision) {
        self.local_copy.projects_revision = Some(revision);
    }

    /// Something kept changed: the copy takes it in soon, and is written once nothing more
    /// changes, or every [`SAVE_EVERY`] while changes go on.
    pub(crate) fn local_copy_changed(&mut self, cx: &mut Context<Self>) {
        self.local_copy.changes_go_on = true;
        if self.local_copy.save.is_some() {
            return;
        }
        self.local_copy.save = Some(cx.spawn(async move |this, cx| {
            let mut unwritten_for = Duration::ZERO;
            loop {
                // What changes from here on is the next round's.
                if this
                    .update(cx, |this, _| this.local_copy.changes_go_on = false)
                    .is_err()
                {
                    return;
                }
                cx.background_executor().timer(SAVE_AFTER).await;
                unwritten_for += SAVE_AFTER;
                let Ok(to_write) = this.update(cx, |this, cx| {
                    this.take_in_threads(cx);
                    let writes = !this.local_copy.changes_go_on || unwritten_for >= SAVE_EVERY;
                    (writes && keeps_on_disk(this.machine)).then(|| {
                        this.take_in_session(cx);
                        (this.machine, this.local_copy.copy.clone())
                    })
                }) else {
                    return;
                };
                if let Some((machine, copy)) = to_write {
                    unwritten_for = Duration::ZERO;
                    write(machine, copy, cx).await.log_err();
                }
                let ended = this.update(cx, |this, _| {
                    if this.local_copy.changes_go_on {
                        return false;
                    }
                    // This task's own handle is detached, not dropped, which would cancel it.
                    if let Some(save) = this.local_copy.save.take() {
                        save.detach();
                    }
                    true
                });
                if ended.unwrap_or(true) {
                    return;
                }
            }
        }));
    }

    /// Takes the open threads that changed into the copy, as they are now. Kept in memory for
    /// every machine, a thread opened again resumes from it.
    fn take_in_threads(&mut self, cx: &mut Context<Self>) {
        let changed: Vec<ThreadCopy> = self
            .threads
            .iter()
            .filter_map(|(connection, thread)| {
                let thread = thread.upgrade()?;
                let thread = thread.read(cx);
                let kept = self.local_copy.copy.thread(*connection);
                // The server raises a copy's revision with everything it sends of the thread.
                let is_kept = kept.map(|kept| kept.resume_point()) == thread.resume_point();
                if is_kept { None } else { thread.local_copy() }
            })
            .collect();
        for thread in changed {
            self.local_copy.copy.keep_thread(thread);
        }
    }

    /// Takes the session as it is now into the copy, which only one that's written needs.
    fn take_in_session(&mut self, cx: &mut Context<Self>) {
        if let Some(session) = &mut self.local_copy.copy.session
            && let Some(projects_revision) = self.local_copy.projects_revision
        {
            let session = Arc::make_mut(session);
            session.projects = self.projects.read(cx).snapshot();
            session.projects_revision = projects_revision;
            session.projects_thread_ids = None;
            let registry = self.registry.read(cx);
            session.registry = Some((**registry).clone());
            session.accounts = self.accounts.clone();
        }
    }

    /// Keeps the session the server sent, to draw next time.
    pub(super) fn keep_session(&mut self, session: &SessionSnapshot, cx: &mut Context<Self>) {
        self.local_copy.copy.session = Some(Arc::new(session.clone()));
        self.local_copy_changed(cx);
    }

    /// The thread was opened: it's kept first, and dropped last.
    pub(super) fn local_copy_opened(&mut self, connection: ConnectionId) {
        self.local_copy.copy.opened(connection);
    }

    /// The thread is gone on the server.
    pub(super) fn forget_local_copy(&mut self, connection: ConnectionId, cx: &mut Context<Self>) {
        crate::thread_entity::unsent::forget(self, connection);
        self.local_copy.copy.forget_thread(connection);
        self.local_copy_changed(cx);
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use agentz_protocol::thread::Entry;
    use gpui::TestAppContext;

    use super::*;

    /// What `write` wrote, by machine.
    pub(super) static WRITTEN: Mutex<Vec<(MachineId, String)>> = Mutex::new(Vec::new());

    fn thread(id: u64) -> ThreadCopy {
        ThreadCopy {
            connection: ConnectionId::Thread(projects::ThreadId(id)),
            copy: id * 10,
            revision: 1,
            view: ThreadView {
                state: Default::default(),
                entries: vec![Entry::UserMessage(format!("Message {id}"))],
            },
            first_loaded: 0,
            elided: Vec::new(),
            outline: Vec::new(),
        }
    }

    /// The 20 most recently opened threads are kept; opening one again keeps it longest.
    #[test]
    fn the_most_recently_opened_threads_are_kept() {
        let mut copy = MachineCopy::default();
        for id in 1..=THREADS_KEPT as u64 {
            copy.keep_thread(thread(id));
        }
        copy.opened(ConnectionId::Thread(projects::ThreadId(1)));
        copy.keep_thread(thread(100));
        assert_eq!(copy.threads.len(), THREADS_KEPT);
        assert!(
            copy.thread(ConnectionId::Thread(projects::ThreadId(1)))
                .is_some()
        );
        assert!(
            copy.thread(ConnectionId::Thread(projects::ThreadId(2)))
                .is_none()
        );

        // Kept again in its place, with what changed.
        let mut changed = thread(1);
        changed.revision = 7;
        copy.keep_thread(changed);
        assert_eq!(copy.threads[1].revision, 7);

        let read = |json: Result<String>| -> MachineCopy {
            serde_json::from_str(&json.expect("written")).expect("read")
        };
        assert_eq!(read(copy.to_json()), copy);

        // Past the most it takes on disk, the oldest go.
        let most_bytes = copy.to_json().expect("written").len() / 2;
        let json = copy.to_json_within(most_bytes);
        assert!(json.as_ref().is_ok_and(|json| json.len() <= most_bytes));
        let written = read(json);
        assert!(!written.threads.is_empty());
        assert_eq!(written.threads, copy.threads[..written.threads.len()]);
    }

    /// A browser keeps a copy only while what it writes outlives the tab; the desktop app
    /// keeps one for every machine but this Mac.
    #[test]
    fn where_a_copy_is_written() {
        let remote = MachineId::Remote(1);
        assert!(keeps_copy_on_disk(remote, true, true), "Remember me");
        assert!(
            !keeps_copy_on_disk(remote, true, false),
            "without Remember me"
        );
        assert!(keeps_copy_on_disk(remote, false, true));
        assert!(!keeps_copy_on_disk(MachineId::Local, false, true));
    }

    /// A change is written once `SAVE_AFTER` has passed: the save survives taking itself out
    /// of the client to let the next change save again.
    #[gpui::test]
    fn a_change_is_written(cx: &mut TestAppContext) {
        let machine = MachineId::Remote(4242);
        let client = cx.update(|cx| {
            crate::init_for_test(cx);
            ServerClient::new_for_test(machine, "devbox".into(), cx)
        });
        let written = || {
            WRITTEN
                .lock()
                .map(|written| {
                    written
                        .iter()
                        .filter(|(written, _)| *written == machine)
                        .map(|(_, json)| json.clone())
                        .collect::<Vec<_>>()
                })
                .unwrap_or_default()
        };
        client.update(cx, |client, cx| {
            let mut copy = MachineCopy::default();
            copy.keep_thread(thread(7));
            client.restore_local_copy(copy, cx);
            client.local_copy_changed(cx);
        });
        cx.executor().advance_clock(SAVE_AFTER / 2);
        cx.run_until_parked();
        assert!(written().is_empty(), "not before SAVE_AFTER");
        cx.executor().advance_clock(SAVE_AFTER);
        cx.run_until_parked();
        let first = written();
        assert_eq!(first.len(), 1, "written once");
        let read: MachineCopy = serde_json::from_str(&first[0]).expect("read");
        assert!(
            read.thread(ConnectionId::Thread(projects::ThreadId(7)))
                .is_some()
        );

        // A later change saves again.
        client.update(cx, |client, cx| client.local_copy_changed(cx));
        cx.executor().advance_clock(SAVE_AFTER * 2);
        cx.run_until_parked();
        assert_eq!(written().len(), 2, "written again");

        // While changes keep coming, as a turn's do, it's written seldom, and once they end.
        let step = SAVE_AFTER / 4;
        for _ in 0..(SAVE_EVERY * 2).div_duration_f32(step) as u32 {
            client.update(cx, |client, cx| client.local_copy_changed(cx));
            cx.executor().advance_clock(step);
            cx.run_until_parked();
        }
        assert_eq!(written().len(), 4, "twice in {:?}", SAVE_EVERY * 2);
        cx.executor().advance_clock(SAVE_AFTER * 2);
        cx.run_until_parked();
        assert_eq!(written().len(), 5, "as they end");
    }
}
