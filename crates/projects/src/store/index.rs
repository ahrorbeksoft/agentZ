//! Finding a thread by its id, and a thread's subthreads, without going through every thread:
//! the app looks threads up many times for each frame it draws (each sidebar card asks for its
//! thread's status, which counts its subthreads'). The index is made the first time it's
//! needed after the threads change, and dropped with every change ([`ProjectStore::changed`]).

use collections::HashMap;

use crate::{ProjectStore, ProjectsSnapshot, ProjectsUpdate, Thread, ThreadId};

#[derive(Default)]
pub(crate) struct ThreadIndex {
    /// Where each thread is in the store's list.
    positions: HashMap<ThreadId, usize>,
    /// Each thread's subthreads and subchats ([`Thread::parent`]), in the store's order.
    children: HashMap<ThreadId, Vec<ThreadId>>,
}

impl ThreadIndex {
    fn new(threads: &[Thread]) -> Self {
        let mut index = Self::default();
        for (position, thread) in threads.iter().enumerate() {
            index.positions.insert(thread.id, position);
            if let Some(parent) = thread.parent() {
                index.children.entry(parent).or_default().push(thread.id);
            }
        }
        index
    }
}

impl ProjectStore {
    fn index(&self) -> &ThreadIndex {
        self.index.get_or_init(|| ThreadIndex::new(&self.threads))
    }

    /// Drops the index, after the threads changed.
    pub(crate) fn threads_changed(&mut self) {
        self.index.take();
    }

    pub fn thread(&self, id: ThreadId) -> Option<&Thread> {
        let position = *self.index().positions.get(&id)?;
        match self.threads.get(position) {
            Some(thread) if thread.id == id => Some(thread),
            // Only a change that didn't drop the index would move a thread; the list is the
            // truth.
            _ => self.threads.iter().find(|thread| thread.id == id),
        }
    }

    /// The thread's subthreads and subchats, in the store's order.
    pub(crate) fn children(&self, parent: ThreadId) -> impl Iterator<Item = &Thread> {
        self.index()
            .children
            .get(&parent)
            .into_iter()
            .flatten()
            .filter_map(|id| self.thread(*id))
    }

    /// Whether any thread has subthreads or subchats.
    pub(crate) fn has_children(&self, parent: ThreadId) -> bool {
        self.index().children.contains_key(&parent)
    }

    /// Makes a server's change to a client's copy in place: the threads that didn't change are
    /// kept as they are rather than copied, as a snapshot of the whole store would.
    pub fn apply_update(&mut self, update: ProjectsUpdate) {
        let ProjectsUpdate {
            mut changed,
            thread_ids,
            revision: _,
        } = update;
        let mut threads: HashMap<ThreadId, Thread> = std::mem::take(&mut self.threads)
            .into_iter()
            .chain(std::mem::take(&mut changed.threads))
            .map(|thread| (thread.id, thread))
            .collect();
        self.threads = thread_ids
            .into_iter()
            .filter_map(|id| threads.remove(&id))
            .collect();
        self.projects = std::mem::take(&mut changed.projects);
        self.scope = changed.scope;
        self.thread_order = changed.thread_order;
        self.archived_expanded = changed.archived_expanded;
        self.workspaces_expanded = changed.workspaces_expanded;
        self.drop_orphans();
        self.set_reports(changed);
        self.revision += 1;
        self.threads_changed();
    }

    /// Replaces a client's copy with the whole store a server sent, counting it as a change.
    pub fn replace_with_snapshot(&mut self, snapshot: ProjectsSnapshot) {
        let revision = self.revision;
        *self = Self::from_snapshot(snapshot);
        self.revision = revision + 1;
    }
}
