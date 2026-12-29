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

use std::time::Duration;

use agentz_protocol::thread::{ElidedBody, ThreadView, TurnOutline};
use agentz_protocol::{ConnectionId, ProjectsRevision, SessionSnapshot};
use anyhow::{Context as _, Result};
use gpui::AppContext as _;
use gpui::{App, AsyncApp, Context, Task, WeakEntity};
use serde::{Deserialize, Serialize};
use util::ResultExt as _;

use super::ServerClient;
use crate::machines::MachineId;

/// The threads kept per machine: the most recently opened.
pub(crate) const THREADS_KEPT: usize = 20;
/// The most a machine's copy takes on disk; the oldest threads go first past it.
const MOST_BYTES: usize = 16 * 1024 * 1024;
/// How long after a change the copy is written, so a streaming turn writes it seldom.
const SAVE_AFTER: Duration = Duration::from_secs(2);

/// Raised when what older copies hold has to go from the disk: one that says less is written
/// again as soon as it's read, not only once its machine answers. 1: 0.8.3's threads held
/// their agents' start commands, with API keys and login tokens.
const COPY_VERSION: u32 = 1;

/// What's kept of a machine.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct MachineCopy {
    /// [`COPY_VERSION`] when it was written.
    #[serde(default)]
    pub(crate) version: u32,
    /// The session as last taken in, its projects as the app has them now
    /// (`projects_revision`).
    #[serde(default)]
    pub(crate) session: Option<SessionSnapshot>,
    /// The threads opened lately, most recently opened first.
    #[serde(default)]
    pub(crate) threads: Vec<ThreadCopy>,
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

impl Default for MachineCopy {
    fn default() -> Self {
        Self {
            version: COPY_VERSION,
            session: None,
            threads: Vec::new(),
        }
    }
}

impl MachineCopy {
    /// Takes in a copy as it was written, with whether it has to be written again at once:
    /// one from before [`COPY_VERSION`], or one that can't be read, which nothing is used of
    /// and may hold what it shouldn't.
    fn from_json(json: &str) -> (Self, bool) {
        match serde_json::from_str::<Self>(json).context("reading a machine's copy") {
            Ok(copy) if copy.version >= COPY_VERSION => (copy, false),
            Ok(copy) => (
                Self {
                    version: COPY_VERSION,
                    ..copy
                },
                true,
            ),
            Err(error) => {
                log::error!("{error:#}");
                (Self::default(), true)
            }
        }
    }

    /// Keeps `thread` in its place, or first when it's new, dropping the oldest past
    /// [`THREADS_KEPT`].
    pub(crate) fn keep_thread(&mut self, thread: ThreadCopy) {
        match self
            .threads
            .iter_mut()
            .find(|kept| kept.connection == thread.connection)
        {
            Some(kept) => *kept = thread,
            None => {
                self.threads.insert(0, thread);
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

    pub(crate) fn thread(&self, connection: ConnectionId) -> Option<&ThreadCopy> {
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
        let mut copy = self.clone();
        loop {
            let json = serde_json::to_string(&copy).context("writing a machine's copy")?;
            if json.len() <= MOST_BYTES || copy.threads.pop().is_none() {
                return Ok(json);
            }
        }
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
    /// A write waiting for [`SAVE_AFTER`].
    save: Option<Task<()>>,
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
async fn write(machine: MachineId, json: String, cx: &mut AsyncApp) -> Result<()> {
    cx.background_spawn(async move { crate::storage::write(&path(machine), json.as_bytes()) })
        .await
}

/// Tests keep what's written in memory, written on the background executor as the file is.
#[cfg(all(not(target_family = "wasm"), test))]
async fn write(machine: MachineId, json: String, cx: &mut AsyncApp) -> Result<()> {
    cx.background_spawn(async move {
        tests::WRITTEN
            .lock()
            .map_err(|_| anyhow::anyhow!("the written copies' lock is poisoned"))?
            .push((machine, json));
        Ok(())
    })
    .await
}

#[cfg(target_family = "wasm")]
async fn write(machine: MachineId, json: String, _: &mut AsyncApp) -> Result<()> {
    indexed_db::write(&machine.slug(), json).await
}

/// Deletes the copies of machines no longer saved. Nothing would load them again but a machine
/// added later, which gets the id of the last one removed.
pub(crate) fn forget_removed_machines(saved: &[MachineId], cx: &mut App) {
    // Tests have no copies on the disk, and the data directory may be the user's own.
    if cfg!(test) {
        return;
    }
    let kept: Vec<String> = saved.iter().map(|machine| machine.slug()).collect();
    #[cfg(not(target_family = "wasm"))]
    cx.background_spawn(async move {
        remove_other_copies(&paths::data_dir().join("machines"), &kept).log_err();
    })
    .detach();
    // Not remembered, the browser is left as it is, without a database made for this.
    #[cfg(target_family = "wasm")]
    if crate::web_storage::is_remembered() {
        cx.spawn(async move |_| indexed_db::keep_only(&kept).await.log_err())
            .detach();
    }
}

/// Writes again the copies of machines that are switched off, where one is from before
/// [`COPY_VERSION`]: nothing else reads them until they're on, which may be never.
pub(crate) fn clean_unread_copies(switched_off: Vec<MachineId>, cx: &mut App) {
    if cfg!(test) {
        return;
    }
    cx.spawn(async move |cx| {
        for machine in switched_off {
            if !keeps_on_disk(machine) {
                continue;
            }
            let Some(json) = read(machine, cx).await.log_err().flatten() else {
                continue;
            };
            let cleaned = cx.background_spawn(async move {
                let (copy, write_again) = MachineCopy::from_json(&json);
                write_again.then(|| copy.to_json())
            });
            if let Some(json) = cleaned.await.and_then(|json| json.log_err()) {
                write(machine, json, cx).await.log_err();
            }
        }
    })
    .detach();
}

/// Removes the copies in `folder` of any machine but `kept`'s.
#[cfg(not(target_family = "wasm"))]
fn remove_other_copies(folder: &std::path::Path, kept: &[String]) -> Result<()> {
    let files = match std::fs::read_dir(folder) {
        Ok(files) => files,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error).context("reading the machines' folder"),
    };
    for file in files {
        let path = file.context("reading the machines' folder")?.path();
        let of_another = path
            .file_name()
            .and_then(|name| name.to_str())
            .and_then(|name| name.strip_suffix("-copy.json"))
            .is_some_and(|slug| !kept.iter().any(|kept| kept == slug));
        if of_another {
            crate::storage::remove(&path)?;
        }
    }
    Ok(())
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
        let json = match read(machine, cx).await {
            Ok(Some(json)) => json,
            Ok(None) => return,
            Err(error) => return log::error!("{error:#}"),
        };
        let (copy, write_again) = MachineCopy::from_json(&json);
        if write_again && let Some(json) = copy.to_json().log_err() {
            write(machine, json, cx).await.log_err();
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
            self.restore_session(session, cx);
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
    pub(crate) fn local_thread_copy(&self, connection: ConnectionId) -> Option<ThreadCopy> {
        self.local_copy.copy.thread(connection).cloned()
    }

    /// The projects' revision the app holds, to resume the session from.
    pub(super) fn projects_revision(&self) -> Option<ProjectsRevision> {
        self.local_copy.projects_revision
    }

    pub(super) fn note_projects_revision(&mut self, revision: ProjectsRevision) {
        self.local_copy.projects_revision = Some(revision);
    }

    /// Something kept changed: the copy is written soon.
    pub(crate) fn local_copy_changed(&mut self, cx: &mut Context<Self>) {
        if self.local_copy.save.is_some() {
            return;
        }
        self.local_copy.save = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(SAVE_AFTER).await;
            let Ok(Some(json)) = this.update(cx, |this, cx| {
                // A change from here on saves again. This task's own handle is detached, not
                // dropped: dropping it cancels the task at its next await, the write's, and
                // the copy was never written (in a browser, IndexedDB opened and nothing more).
                if let Some(save) = this.local_copy.save.take() {
                    save.detach();
                }
                this.take_in_local_copy(cx);
                keeps_on_disk(this.machine)
                    .then(|| this.local_copy.copy.to_json().log_err())
                    .flatten()
                    .map(|json| (this.machine, json))
            }) else {
                return;
            };
            let (machine, json) = json;
            write(machine, json, cx).await.log_err();
        }));
    }

    /// Takes the session and the open threads as they are now into the copy.
    fn take_in_local_copy(&mut self, cx: &mut Context<Self>) {
        if let Some(session) = &mut self.local_copy.copy.session
            && let Some(projects_revision) = self.local_copy.projects_revision
        {
            session.projects = self.projects.read(cx).snapshot();
            session.projects_revision = projects_revision;
            session.projects_thread_ids = None;
            let registry = self.registry.read(cx);
            session.registry = Some((**registry).clone());
            session.accounts = self.accounts.clone();
        }
        let threads: Vec<ThreadCopy> = self
            .threads
            .values()
            .filter_map(|thread| thread.upgrade())
            .filter_map(|thread| thread.read(cx).local_copy())
            .collect();
        for thread in threads {
            self.local_copy.copy.keep_thread(thread);
        }
    }

    /// Keeps the session the server sent, to draw next time.
    pub(super) fn keep_session(&mut self, session: &SessionSnapshot, cx: &mut Context<Self>) {
        self.local_copy.copy.session = Some(session.clone());
        self.local_copy_changed(cx);
    }

    /// The thread was opened: it's kept first, and dropped last.
    pub(super) fn local_copy_opened(&mut self, connection: ConnectionId) {
        self.local_copy.copy.opened(connection);
    }

    /// The thread is gone on the server.
    pub(super) fn forget_local_copy(&mut self, connection: ConnectionId, cx: &mut Context<Self>) {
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

        let read: MachineCopy =
            serde_json::from_str(&copy.to_json().expect("written")).expect("read");
        assert_eq!(read, copy);
    }

    /// A copy 0.8.3 wrote held each thread's start command, API key included: it's written
    /// again without it as soon as it's read, its machine reached or not.
    #[test]
    fn an_older_copy_is_written_again_without_its_threads_commands() {
        let mut older = MachineCopy::default();
        older.keep_thread(thread(7));
        let (_, again) = MachineCopy::from_json(&older.to_json().expect("written"));
        assert!(!again, "one of this version is left as it is");

        let mut json: serde_json::Value =
            serde_json::from_str(&older.to_json().expect("written")).expect("read");
        json.as_object_mut().expect("a copy").remove("version");
        json["threads"][0]["view"]["state"]["command"] = serde_json::json!({
            "path": "/usr/bin/agent", "args": [], "env": {"AGENT_API_KEY": "sk-secret"},
        });
        let (copy, again) = MachineCopy::from_json(&json.to_string());
        assert!(again);
        assert_eq!(copy, older, "the conversation stays");
        assert!(!copy.to_json().expect("written").contains("sk-secret"));

        // Nor does one that can't be read stay on the disk.
        let (copy, again) = MachineCopy::from_json(r#"{"threads": [{"command": "sk-secret"}]}"#);
        assert!(again);
        assert_eq!(copy, MachineCopy::default());
    }

    /// A machine added after another was removed gets its id, so its copy must be gone.
    #[test]
    fn a_removed_machines_copy_is_deleted() {
        let folder = tempfile::tempdir().expect("a folder");
        for name in [
            "remote-1-copy.json",
            "remote-2-copy.json",
            "viewed-remote-2.json",
        ] {
            std::fs::write(folder.path().join(name), "{}").expect("written");
        }
        remove_other_copies(folder.path(), &["local".into(), "remote-1".into()]).expect("removed");
        let left = |name: &str| folder.path().join(name).exists();
        assert!(left("remote-1-copy.json"));
        assert!(!left("remote-2-copy.json"));
        assert!(left("viewed-remote-2.json"), "only the copies");
        remove_other_copies(&folder.path().join("none"), &[]).expect("nothing to remove");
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
    }
}
