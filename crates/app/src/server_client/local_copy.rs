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
//! `browser_data.rs`). Delete local data deletes it there. A removed machine's goes with it
//! (`machines/removed.rs`), and a copy that names another machine than the one now saved under
//! its number is never drawn. Nor is one from before [`COPY_FORMAT`], and it goes from the disk
//! as soon as it's read, switched-off machines' too ([`clean_unread`]).
//!
//! What's drawn from it reads as not up to date the way a machine connecting always has
//! ("Connecting…" until the session is in): nothing new is shown.

#[cfg(target_family = "wasm")]
pub(crate) mod indexed_db;

use std::collections::BTreeSet;
use std::sync::Arc;
use std::time::Duration;

use agentz_protocol::thread::{ElidedBody, ThreadView, TurnOutline};
use agentz_protocol::withheld::StandIns;
use agentz_protocol::{ConnectionId, ProjectsRevision, SessionSnapshot};
use anyhow::{Context as _, Result};
use gpui::{App, AppContext as _, AsyncApp, Context, Task, WeakEntity};
use serde::{Deserialize, Serialize};
use util::ResultExt as _;

use super::ServerClient;
use crate::machines::MachineId;
use crate::thread_entity::unsent;

/// The threads kept per machine: the most recently opened.
pub(crate) const THREADS_KEPT: usize = 20;
/// The most a machine's copy takes on disk; the oldest threads go first past it.
const MOST_BYTES: usize = 16 * 1024 * 1024;
/// How long after a change the copy takes it in, and is written once nothing more changes.
const SAVE_AFTER: Duration = Duration::from_secs(2);
/// How often it's written while changes keep coming: a streaming turn's are seldom worth it,
/// since the server only knows a copy's last few updates.
const SAVE_EVERY: Duration = Duration::from_secs(30);

/// Written with every copy. 0.8.3's copies, which have none, held the start command of each
/// thread's agent, its API key or login token included, and the values set in Settings.
/// Raise it when a copy must no longer hold something.
const COPY_FORMAT: u32 = 1;

/// What's kept of a machine. Cloning it is cheap, to write it off the UI thread.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct MachineCopy {
    /// [`COPY_FORMAT`], or nothing in one from before it.
    #[serde(default)]
    pub(crate) format: u32,
    /// The id its server reports, to tell it from another machine saved under its number.
    #[serde(default)]
    pub(crate) machine_id: Option<String>,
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

impl Default for MachineCopy {
    fn default() -> Self {
        Self {
            format: COPY_FORMAT,
            machine_id: None,
            session: None,
            threads: Vec::new(),
        }
    }
}

impl MachineCopy {
    /// Takes in a copy as it was written. An error for one of another [`COPY_FORMAT`].
    fn from_json(json: &[u8]) -> Result<Self> {
        let copy: Self = serde_json::from_slice(json).context("reading a machine's copy")?;
        anyhow::ensure!(
            copy.format == COPY_FORMAT,
            "a machine's copy is from before"
        );
        Ok(copy)
    }

    /// Whether it's a copy of the machine whose server reports `machine_id`.
    fn is_of(&self, machine_id: Option<&str>) -> bool {
        machine_id.is_some() && self.machine_id.as_deref() == machine_id
    }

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

    /// As written: JSON, without the values of variables and headers, which the app holds of
    /// those just typed, and without the oldest threads past [`MOST_BYTES`].
    pub(crate) fn to_json(&self) -> Result<String> {
        let mut copy = self.clone();
        if let Some(session) = &mut copy.session {
            let session = Arc::make_mut(session);
            session.withhold(&StandIns::blank());
            // The key to the machine's artifact pages, which it gives again as it connects.
            session.artifacts.pages = None;
        }
        copy.to_json_within(MOST_BYTES)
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
    /// The changes the app's copy of the projects shows that the server hasn't answered. Until
    /// it has, the copy may hold one that never reached it.
    unanswered_changes: usize,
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
async fn read(machine: MachineId, cx: &mut AsyncApp) -> Result<Option<MachineCopy>> {
    cx.background_spawn(async move {
        crate::storage::read(&path(machine))?
            .map(|json| MachineCopy::from_json(&json))
            .transpose()
    })
    .await
}

#[cfg(target_family = "wasm")]
async fn read(machine: MachineId, cx: &mut AsyncApp) -> Result<Option<MachineCopy>> {
    let Some(json) = indexed_db::read(&machine.slug()).await? else {
        return Ok(None);
    };
    cx.background_spawn(async move { MachineCopy::from_json(json.as_bytes()).map(Some) })
        .await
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

/// The machine's copy, `None` when there's none to draw. One that can't be read goes from the
/// disk now, rather than once its machine answers and it's written again, which may be never.
async fn read_copy(machine: MachineId, cx: &mut AsyncApp) -> Option<MachineCopy> {
    match read(machine, cx).await {
        Ok(copy) => copy,
        Err(error) => {
            log::warn!("{}'s copy goes: {error:#}", machine.slug());
            cx.update(|cx| delete_kept(machine, false, cx)).await;
            None
        }
    }
}

/// Has the copies of machines that are switched off read, for those that have to go: nothing
/// else reads them until they're on, which may be never.
pub(crate) fn clean_unread(switched_off: Vec<MachineId>, cx: &App) {
    cx.spawn(async move |cx| {
        for machine in switched_off {
            if keeps_on_disk(machine) {
                read_copy(machine, cx).await;
            }
        }
    })
    .detach();
}

/// Deletes what's kept of a machine: its copy, and which of its threads were seen.
pub(crate) fn delete(machine: MachineId, cx: &App) -> Task<()> {
    delete_kept(machine, true, cx)
}

/// Deletes the machine's copy, and with `viewed` which of its threads were seen.
fn delete_kept(machine: MachineId, viewed: bool, cx: &App) -> Task<()> {
    #[cfg(all(not(target_family = "wasm"), not(test)))]
    {
        cx.background_spawn(async move {
            crate::storage::remove(&path(machine)).log_err();
            if viewed {
                forget_viewed(machine);
            }
        })
    }
    // The tests' copies are in memory.
    #[cfg(all(not(target_family = "wasm"), test))]
    {
        cx.background_spawn(async move {
            if viewed && let Ok(mut deleted) = tests::DELETED.lock() {
                deleted.push(machine);
            }
        })
    }
    #[cfg(target_family = "wasm")]
    {
        cx.spawn(async move |_| {
            if viewed {
                forget_viewed(machine);
            }
            // Signed in without Remember me, the browser goes back to the machines it had
            // before, whose copies it still keeps.
            if keeps_on_disk(machine) {
                indexed_db::delete(&machine.slug()).await.log_err();
            }
        })
    }
}

/// Deletes what's kept of machines that aren't among `kept`.
pub(crate) fn delete_others(kept: BTreeSet<MachineId>, cx: &App) -> Task<()> {
    #[cfg(not(target_family = "wasm"))]
    {
        cx.background_spawn(async move {
            delete_files_of_others(&paths::data_dir().join("machines"), &kept).log_err();
        })
    }
    #[cfg(target_family = "wasm")]
    {
        // As in `delete_kept`: they're of the machines the browser goes back to.
        if !crate::web_storage::is_remembered() {
            return Task::ready(());
        }
        cx.spawn(async move |_| {
            for slug in indexed_db::keys().await.log_err().unwrap_or_default() {
                if let Some(machine) = MachineId::from_slug(&slug)
                    && !kept.contains(&machine)
                {
                    forget_viewed(machine);
                    indexed_db::delete(&slug).await.log_err();
                }
            }
        })
    }
}

#[cfg(any(target_family = "wasm", not(test)))]
fn forget_viewed(machine: MachineId) {
    if let Some(viewed) = crate::project_store::viewed_path(machine) {
        crate::storage::remove(&viewed).log_err();
    }
}

/// The folder's `remote-<id>-copy.json` and `viewed-remote-<id>.json` of machines that aren't
/// among `kept`.
#[cfg(not(target_family = "wasm"))]
fn delete_files_of_others(folder: &std::path::Path, kept: &BTreeSet<MachineId>) -> Result<()> {
    for path in crate::storage::files_in(folder)? {
        let machine = path.file_name().and_then(|name| {
            let name = name.to_str()?.strip_suffix(".json")?;
            MachineId::from_slug(
                name.strip_suffix("-copy")
                    .or_else(|| name.strip_prefix("viewed-"))?,
            )
        });
        if machine.is_some_and(|machine| !kept.contains(&machine)) {
            crate::storage::remove(&path)?;
        }
    }
    Ok(())
}

impl ServerClient {
    /// Reads the machine's copy before it first connects, draws it, and has the first
    /// flight resume from it.
    pub(super) async fn load_local_copy(this: &WeakEntity<Self>, cx: &mut AsyncApp) {
        let Ok((machine, machine_id)) =
            this.read_with(cx, |this, _| (this.machine, this.machine_id()))
        else {
            return;
        };
        if !keeps_on_disk(machine) {
            return;
        }
        let Some(copy) = read_copy(machine, cx).await else {
            return;
        };
        if !copy.is_of(machine_id.as_deref()) {
            log::info!("{}'s copy is another machine's; it goes", machine.slug());
            cx.update(|cx| delete(machine, cx)).await;
            return;
        }
        this.update(cx, |this, cx| this.restore_local_copy(copy, cx))
            .ok();
    }

    /// Draws `copy` until the server answers: its session, and its threads as they open.
    pub(crate) fn restore_local_copy(&mut self, copy: MachineCopy, cx: &mut Context<Self>) {
        // The server answered first: what it said is newer.
        if self.session_loaded {
            return;
        }
        let MachineCopy {
            session, threads, ..
        } = copy;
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

    /// The projects' revision the app holds.
    pub(super) fn projects_revision(&self) -> Option<ProjectsRevision> {
        self.local_copy.projects_revision
    }

    /// The revision to resume the session from, or none to have the projects whole: with a
    /// change unanswered, as when the connection that carried it is gone, what changed since
    /// the revision wouldn't put the copy right.
    pub(super) fn resumed_projects_revision(&self) -> Option<ProjectsRevision> {
        self.local_copy
            .projects_revision
            .filter(|_| self.local_copy.unanswered_changes == 0)
    }

    #[cfg(test)]
    pub(crate) fn resumes_projects_for_test(&self) -> bool {
        self.resumed_projects_revision().is_some()
    }

    #[cfg(test)]
    pub(crate) fn note_projects_revision_for_test(&mut self) {
        self.note_projects_revision(ProjectsRevision::default());
    }

    pub(super) fn change_sent(&mut self) {
        self.local_copy.unanswered_changes += 1;
    }

    /// The server answered a change, or it failed, and the next session brings the projects
    /// whole rather than what changed since this copy.
    pub(super) fn change_answered(&mut self, failed: bool) {
        self.local_copy.unanswered_changes = self.local_copy.unanswered_changes.saturating_sub(1);
        if failed {
            self.local_copy.projects_revision = None;
        }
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

    /// Writes what waits to be written at once, as a page goes to the background: a phone may
    /// end it there, and its next start draws from the copy.
    #[cfg_attr(not(any(test, target_family = "wasm")), allow(dead_code))]
    pub(crate) fn write_local_copy_now(&mut self, cx: &mut Context<Self>) {
        if self.local_copy.save.take().is_none() || !keeps_on_disk(self.machine) {
            return;
        }
        self.take_in_threads(cx);
        self.take_in_session(cx);
        let machine = self.machine;
        let copy = self.local_copy.copy.clone();
        cx.spawn(async move |_, cx| write(machine, copy, cx).await.log_err())
            .detach();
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
                // The server raises a copy's revision with everything it sends of the thread but
                // what its earlier turns say, which it's asked for apart.
                let is_kept = kept.map(|kept| kept.resume_point()) == thread.resume_point()
                    && kept.is_none_or(|kept| kept.outline == thread.outline());
                if is_kept { None } else { thread.local_copy() }
            })
            .collect();
        for thread in changed {
            self.local_copy.copy.keep_thread(thread);
        }
    }

    /// Takes the session as it is now into the copy, which only one that's written needs.
    fn take_in_session(&mut self, cx: &mut Context<Self>) {
        let projects_revision = self.resumed_projects_revision();
        let has_session = self.local_copy.copy.session.is_some() && projects_revision.is_some();
        let accounts = has_session.then(|| self.accounts_snapshot());
        self.local_copy.copy.machine_id = self.machine_id();
        if let Some(session) = &mut self.local_copy.copy.session
            && let Some(projects_revision) = projects_revision
        {
            let session = Arc::make_mut(session);
            session.projects = self.projects.read(cx).snapshot();
            session.projects_revision = projects_revision;
            session.projects_thread_ids = None;
            let registry = self.registry.read(cx);
            session.registry = Some((**registry).clone());
            session.accounts = accounts.unwrap_or_default();
        } else if let Some(session) = &self.local_copy.copy.session
            && session.projects_thread_ids.is_some()
        {
            // Only what changed since a copy that isn't kept: alone, it would miss the rest.
            self.local_copy.copy.session = None;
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
        unsent::forget(self, connection);
        self.local_copy.copy.forget_thread(connection);
        self.local_copy_changed(cx);
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use agentz_protocol::thread::Entry;
    use gpui::TestAppContext;
    use projects::ProjectsSnapshot;

    use super::*;

    /// What `write` wrote, by machine.
    pub(super) static WRITTEN: Mutex<Vec<(MachineId, String)>> = Mutex::new(Vec::new());
    /// What `delete` deleted.
    pub(super) static DELETED: Mutex<Vec<MachineId>> = Mutex::new(Vec::new());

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

    /// 0.8.3's copies held each thread's start command, API key included. They go from the disk as
    /// they're read, as does one that can't be read.
    #[test]
    fn a_copy_from_before_goes_as_its_read() {
        let mut copy = MachineCopy {
            machine_id: Some("id".into()),
            ..MachineCopy::default()
        };
        copy.keep_thread(thread(7));
        let json = copy.to_json().expect("written");
        assert_eq!(MachineCopy::from_json(json.as_bytes()).expect("read"), copy);

        let mut before: serde_json::Value = serde_json::from_str(&json).expect("read");
        before.as_object_mut().expect("a copy").remove("format");
        before["threads"][0]["view"]["state"]["command"] = serde_json::json!({
            "path": "/usr/bin/agent", "args": [], "env": {"AGENT_API_KEY": "sk-secret"},
        });
        assert!(MachineCopy::from_json(before.to_string().as_bytes()).is_err());
        assert!(MachineCopy::from_json(&json.as_bytes()[..json.len() / 2]).is_err());

        // Whatever a copy held that this version doesn't know isn't written again.
        before["format"] = COPY_FORMAT.into();
        let read = MachineCopy::from_json(before.to_string().as_bytes()).expect("read");
        assert!(!read.to_json().expect("written").contains("sk-secret"));
    }

    /// A removed machine leaves nothing for the next one saved under its number: its copy and
    /// its token go with it, now or at the next start, and a copy still there isn't drawn.
    /// One that's only switched off keeps both.
    #[gpui::test]
    fn a_removed_machine_leaves_nothing(cx: &mut TestAppContext) {
        use crate::app_settings::{AppSettingsStore, MachineProfile};
        use crate::server_client::network::{KeptToken, load_tokens, update_tokens};

        let removed = MachineId::Remote(7001);
        let kept = MachineId::Remote(7002);
        let names = ["id-removed", "id-kept"];
        let machines = cx.update(|cx| {
            crate::init_for_test(cx);
            crate::machines::init_for_test(Vec::new(), cx);
            crate::machines::Machines::global(cx)
        });
        let change = |cx: &mut TestAppContext, change: &dyn Fn(&mut Vec<MachineProfile>)| {
            cx.update(|cx| {
                AppSettingsStore::global(cx).update(cx, |store, cx| {
                    store.update(|settings| change(&mut settings.machines), cx)
                });
                machines.update(cx, |machines, cx| machines.forget_removed(cx));
            });
            cx.run_until_parked();
        };
        update_tokens(|tokens| {
            for name in names {
                tokens.insert(
                    name.into(),
                    KeptToken {
                        device: agentz_protocol::network::DeviceId("mac".into()),
                        token: "token".into(),
                        fingerprint: String::new(),
                        issued_at: 1,
                    },
                );
            }
        })
        .expect("the tokens");
        change(cx, &|machines| {
            *machines = [(7001, names[0]), (7002, names[1])]
                .map(|(id, name)| MachineProfile {
                    id,
                    machine_id: Some(name.into()),
                    enabled: true,
                    ..MachineProfile::default()
                })
                .to_vec()
        });
        change(cx, &|machines| machines[1].enabled = false);
        change(cx, &|machines| {
            machines.remove(0);
        });
        let deleted = DELETED.lock().expect("deleted").clone();
        assert!(deleted.contains(&removed) && !deleted.contains(&kept));
        let tokens = load_tokens().expect("the tokens");
        assert_eq!(tokens.keys().collect::<Vec<_>>(), ["id-kept"]);

        // What an app that quit meanwhile left goes as the next one starts.
        let folder = tempfile::tempdir().expect("a folder");
        let files = [
            "remote-7001-copy.json",
            "viewed-remote-7001.json",
            "remote-7002-copy.json",
            "viewed-remote-7002.json",
            "something-else.json",
        ];
        for file in files {
            std::fs::write(folder.path().join(file), "{}").expect("a file");
        }
        delete_files_of_others(folder.path(), &BTreeSet::from([kept])).expect("deleted");
        let left = files.map(|file| folder.path().join(file).exists());
        assert_eq!(left, [false, false, true, true, true]);

        let copy = MachineCopy {
            machine_id: Some("id-removed".into()),
            ..MachineCopy::default()
        };
        assert!(copy.is_of(Some("id-removed")));
        assert!(!copy.is_of(Some("id-next")));
        assert!(!MachineCopy::default().is_of(None), "a copy from before");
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

        // A page going to the background doesn't wait, and has nothing to write twice.
        client.update(cx, |client, cx| {
            client.local_copy_changed(cx);
            client.write_local_copy_now(cx);
            client.write_local_copy_now(cx);
        });
        cx.run_until_parked();
        assert_eq!(written().len(), 6, "written at once");
        cx.executor().advance_clock(SAVE_AFTER * 2);
        cx.run_until_parked();
        assert_eq!(written().len(), 6, "and not again");
    }

    /// What's typed in Settings shows at once, so the app holds it. The disk gets the names
    /// alone.
    #[gpui::test]
    fn no_value_is_written(cx: &mut TestAppContext) {
        use agentz_protocol::accounts::AccountId;
        use agentz_protocol::agents::AgentId;

        let client = cx.update(|cx| {
            crate::init_for_test(cx);
            ServerClient::new_for_test(MachineId::Remote(4244), "devbox".into(), cx)
        });
        let session: SessionSnapshot = serde_json::from_value(serde_json::json!({
            "projects": ProjectsSnapshot::default(),
            "agent_settings": {"mock": {"env": {"LEFTOVER": "value-leftover"}}},
            "accounts": {"mock": {"accounts": [{"id": 1}], "last_id": 1}},
            "mcp_servers": [{"name": "linear", "enabled": true, "transport": {"Remote": {
                "url": "https://example.com/mcp", "headers": [["Authorization", "value-header"]],
            }}}],
            "artifacts": {
                "artifacts": [],
                "pages": {"address": "127.0.0.1:1", "token": "value-pages"},
            },
        }))
        .expect("a session");
        let json = client.update(cx, |client, cx| {
            client.note_projects_revision_for_test();
            client.set_accounts(session.accounts.clone(), cx);
            client.keep_session(&session, cx);
            let agent_id = AgentId::new("mock");
            client.update_account_settings(
                &agent_id,
                Some(AccountId(1)),
                |settings| {
                    settings.env.insert("TYPED".into(), "value-typed".into());
                },
                cx,
            );
            client.take_in_session(cx);
            client.local_copy.copy.to_json().expect("written")
        });
        for name in ["LEFTOVER", "TYPED", "Authorization"] {
            assert!(json.contains(name), "{name} is kept");
        }
        assert!(!json.contains("value-"), "{json}");
    }

    /// A session resumed has only the threads that changed. It's kept once the app's copy
    /// fills in the rest, and never alone: the next launch would miss the others.
    #[gpui::test]
    fn a_part_of_the_projects_is_never_kept_alone(cx: &mut TestAppContext) {
        let client = cx.update(|cx| {
            crate::init_for_test(cx);
            ServerClient::new_for_test(MachineId::Remote(4243), "devbox".into(), cx)
        });
        let part: SessionSnapshot = serde_json::from_value(serde_json::json!({
            "projects": ProjectsSnapshot::default(),
            "projects_thread_ids": [1, 2],
            "agent_settings": {},
        }))
        .expect("a session");
        client.update(cx, |client, cx| {
            client.note_projects_revision_for_test();
            client.keep_session(&part, cx);
            client.take_in_session(cx);
            let kept = client.local_copy.copy.session.as_ref();
            assert!(kept.is_some_and(|kept| kept.projects_thread_ids.is_none()));

            client.keep_session(&part, cx);
            client.change_sent();
            client.take_in_session(cx);
            assert!(client.local_copy.copy.session.is_none());
        });
    }
}
