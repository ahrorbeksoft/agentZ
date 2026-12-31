//! Adding, arranging, archiving, pinning, snoozing and deleting threads.

use std::path::{Path, PathBuf};
use std::time::SystemTime;

use anyhow::{Context as _, Result};

use crate::{
    AccountId, ImportedSession, NEW_THREAD_TITLE, ProjectId, ProjectStore, Task, TerminalCommand,
    Thread, ThreadCreator, ThreadId, ThreadSection, order_key,
};

impl ProjectStore {
    pub fn add_thread(
        &mut self,
        project_id: ProjectId,
        title: impl Into<String>,
        agent_id: Option<String>,
    ) -> Option<ThreadId> {
        if project_id != ProjectId::WORKSPACES && project_id != ProjectId::CHATS {
            self.project(project_id)?;
        }
        let id = ThreadId(self.allocate_id());
        let now = crate::clock::now();
        let title = title.into();
        self.threads.push(Thread {
            id,
            project_id,
            automatic_title: Some(title.clone()),
            title,
            agent_id,
            account: None,
            last_activity_at: Some(now),
            created_at: Some(now),
            session_id: None,
            session_login: None,
            other_sessions: Vec::new(),
            archived_at: None,
            pinned_at: None,
            pin_order_key: None,
            active_order_key: None,
            has_custom_title: false,
            has_generated_title: false,
            model: None,
            completed_at: None,
            failure: None,
            stopped_at_block: false,
            continues_at: None,
            snoozed_until: None,
            snoozed_at: None,
            snooze_kept: false,
            woke_at: None,
            created_by: None,
            task: None,
            workspace: None,
            started_in: None,
            planned_workspace: None,
            terminal: None,
            forked_from: None,
            subchat: None,
            mode_before_plan: None,
            is_draft: false,
            unsent_text: None,
            unsent_mentions: Vec::new(),
            next_agent: None,
            moving_to: None,
            moves: Vec::new(),
        });
        self.changed();
        Some(id)
    }

    /// Adds a terminal thread, titled after its command.
    pub fn add_terminal_thread(
        &mut self,
        project_id: ProjectId,
        command: TerminalCommand,
    ) -> Option<ThreadId> {
        let id = self.add_thread(project_id, command.title(), None)?;
        if let Some(thread) = self.threads.iter_mut().find(|thread| thread.id == id) {
            thread.terminal = Some(command);
        }
        self.changed();
        Some(id)
    }

    /// Adds a subthread of `task.parent`, in the parent's project and workspace.
    pub fn add_subthread(&mut self, task: Task, agent_id: Option<String>) -> Option<ThreadId> {
        let parent_thread = self.thread(task.parent)?;
        let project_id = parent_thread.project_id;
        let workspace = parent_thread.workspace.clone();
        let parent = task.parent;
        let id = self.add_thread(project_id, NEW_THREAD_TITLE, agent_id)?;
        if let Some(thread) = self.threads.iter_mut().find(|thread| thread.id == id) {
            thread.created_by = Some(ThreadCreator::Thread(parent));
            thread.task = Some(task);
            thread.workspace = workspace;
        }
        self.changed();
        Some(id)
    }

    /// Adds the thread of a task a thread on another machine delegated
    /// ([`Task::parent_machine`]), in the project's folder.
    pub fn add_task_from_elsewhere(
        &mut self,
        project_id: ProjectId,
        task: Task,
        agent_id: Option<String>,
    ) -> Option<ThreadId> {
        let id = self.add_thread(project_id, NEW_THREAD_TITLE, agent_id)?;
        if let Some(thread) = self.threads.iter_mut().find(|thread| thread.id == id) {
            thread.task = Some(task);
        }
        self.changed();
        Some(id)
    }

    /// Adds a thread for a conversation the agent already keeps (from ACP's `session/list`).
    /// The agent loads it when the thread opens.
    pub fn add_imported_thread(&mut self, session: ImportedSession) -> Option<ThreadId> {
        let id = self.add_thread(session.project_id, session.title, Some(session.agent_id))?;
        let archived_at = session.archived.then(crate::clock::now);
        let thread = self.threads.iter_mut().find(|thread| thread.id == id)?;
        thread.account = session.account;
        thread.session_id = Some(session.session_id);
        thread.workspace = session.workspace;
        if let Some(updated_at) = session.updated_at {
            thread.last_activity_at = Some(updated_at);
            thread.created_at = Some(updated_at);
        }
        thread.archived_at = archived_at;
        self.changed();
        Some(id)
    }

    /// The thread that has the session the agent keeps for the account.
    pub fn thread_for_session(
        &self,
        agent_id: &str,
        account: Option<AccountId>,
        session_id: &str,
    ) -> Option<ThreadId> {
        self.threads
            .iter()
            .find(|thread| {
                thread.agent_id.as_deref() == Some(agent_id)
                    && thread.account == account
                    && thread.session_id.as_deref() == Some(session_id)
            })
            .map(|thread| thread.id)
    }

    /// The project whose folder `folder` is, or one of whose worktrees or pastures, with that
    /// workspace. Both are compared as given, so pass canonical paths.
    pub fn folder_owner(&self, folder: &Path) -> Option<(ProjectId, Option<PathBuf>)> {
        self.projects.iter().find_map(|project| {
            if project.path == folder {
                return Some((project.id, None));
            }
            project
                .workspaces
                .iter()
                .find(|workspace| workspace.path == folder)
                .map(|workspace| (project.id, Some(workspace.path.clone())))
        })
    }

    /// The thread's subthreads, newest first.
    pub fn subthreads(&self, parent: ThreadId) -> Vec<&Thread> {
        let mut threads: Vec<&Thread> = self.children(parent).collect();
        threads.sort_by_key(|thread| std::cmp::Reverse(thread.id));
        threads
    }

    /// The thread itself, its subthreads, theirs, and so on.
    pub fn thread_and_subthreads(&self, id: ThreadId) -> Vec<ThreadId> {
        let mut ids = vec![id];
        // Most threads have none, and this is asked for each sidebar card on every frame.
        if !self.has_children(id) {
            return ids;
        }
        let mut index = 0;
        while let Some(&parent) = ids.get(index) {
            ids.extend(self.children(parent).map(|thread| thread.id));
            index += 1;
            // Bounded, in case a broken state file has a cycle.
            if index > self.threads.len() {
                break;
            }
        }
        ids
    }

    /// The top-level thread a subthread belongs to, or the thread itself.
    pub fn root_thread(&self, id: ThreadId) -> ThreadId {
        let mut id = id;
        // Bounded, in case a broken state file has a cycle.
        for _ in 0..self.threads.len() {
            match self.thread(id).and_then(Thread::parent) {
                Some(parent) => id = parent,
                None => break,
            }
        }
        id
    }

    pub fn update_task(&mut self, id: ThreadId, update: impl FnOnce(&mut Task)) {
        let Some(task) = self
            .threads
            .iter_mut()
            .find(|thread| thread.id == id)
            .and_then(|thread| thread.task.as_mut())
        else {
            return;
        };
        let before = task.clone();
        update(task);
        if *task != before {
            self.changed();
        }
    }

    /// Every thread, archived or not, in no particular order.
    pub fn threads(&self) -> &[Thread] {
        &self.threads
    }

    pub fn archive_thread(&mut self, id: ThreadId) {
        if let Some(thread) = self.threads.iter_mut().find(|thread| thread.id == id)
            && thread.archived_at.is_none()
        {
            thread.archived_at = Some(crate::clock::now());
            // As t3code's settling does, so a thread brought back starts over among the rest,
            // neither pinned nor snoozed.
            thread.pinned_at = None;
            thread.pin_order_key = None;
            thread.active_order_key = None;
            thread.snoozed_until = None;
            thread.snoozed_at = None;
            thread.snooze_kept = false;
            self.working_threads.remove(&id);
            self.blocked_threads.remove(&id);
            self.awaiting_input_threads.remove(&id);
            self.secret_threads.remove(&id);
            self.waiting_threads.remove(&id);
            self.busy_since.remove(&id);
            self.working_since.remove(&id);
            self.changed();
        }
    }

    /// The agent threads in the thread list, neither pinned, busy nor waiting for a limit to
    /// reset, whose last activity was before `cutoff`: the ones auto-archive archives. The copy
    /// left of one that moved to another machine isn't. A snooze counts as activity until it
    /// ends, as waking a thread does. A thread with no recorded activity or creation time is
    /// never stale.
    pub fn stale_threads(&self, cutoff: SystemTime) -> Vec<ThreadId> {
        self.threads
            .iter()
            .filter(|thread| {
                thread.can_arrange()
                    && thread.terminal.is_none()
                    && thread.archived_at.is_none()
                    && !thread.is_moving()
                    && !thread.has_moved()
                    && !thread.is_pinned()
                    && !self.working_threads.contains(&thread.id)
                    && !self.blocked_threads.contains(&thread.id)
                    && !self.awaiting_input_threads.contains(&thread.id)
                    && !self.waiting_threads.contains(&thread.id)
                    // An archived thread doesn't go on once the limit resets.
                    && thread.continues_at.is_none()
                    && thread
                        .last_activity_at
                        .or(thread.created_at)
                        .is_some_and(|last| {
                            [thread.snoozed_until, thread.woke_at]
                                .into_iter()
                                .flatten()
                                .fold(last, SystemTime::max)
                                < cutoff
                        })
            })
            .map(|thread| thread.id)
            .collect()
    }

    /// Brings the thread back to the list, where auto-archive leaves it as long as a new one:
    /// its last activity can be from long before it was archived.
    pub fn unarchive_thread(&mut self, id: ThreadId) {
        if let Some(thread) = self.threads.iter_mut().find(|thread| thread.id == id)
            && thread.archived_at.is_some()
        {
            thread.archived_at = None;
            thread.woke_at = Some(crate::clock::now());
            self.changed();
        }
    }

    /// Pins the thread, at `order_key` among the pinned ones, or without one after those the
    /// user arranged. An archived thread comes back to be pinned, as a settled one does in
    /// t3code, and a snoozed one wakes. Pinning a pinned thread moves it to `order_key`.
    pub fn pin_thread(&mut self, id: ThreadId, order_key: Option<String>) -> Result<()> {
        if order_key
            .as_deref()
            .is_some_and(|key| !order_key::is_valid(key))
        {
            anyhow::bail!("not an order key: {order_key:?}");
        }
        let thread = self
            .threads
            .iter_mut()
            .find(|thread| thread.id == id)
            .context("no such thread")?;
        if !thread.can_pin() {
            anyhow::bail!("only an agent thread in the thread list can be pinned");
        }
        let pinned_at = thread.pinned_at.or_else(|| Some(crate::clock::now()));
        let pin_order_key = order_key.or_else(|| thread.pin_order_key.clone());
        if thread.pinned_at == pinned_at
            && thread.pin_order_key == pin_order_key
            && thread.archived_at.is_none()
            && thread.snoozed_until.is_none()
        {
            return Ok(());
        }
        thread.pinned_at = pinned_at;
        thread.pin_order_key = pin_order_key;
        if thread.archived_at.take().is_some() {
            thread.woke_at = Some(crate::clock::now());
        }
        self.changed();
        self.wake_thread(id);
        Ok(())
    }

    /// Snoozes the thread until `until` (t3code's `thread.snooze`). A thread waiting on the
    /// user can't be: that would hide what it asks. Snoozing it again until the same time changes
    /// nothing while it's snoozed; one that woke is snoozed anew, as indefinitely is always the
    /// same time.
    pub fn snooze_thread(&mut self, id: ThreadId, until: SystemTime) -> Result<()> {
        let now = crate::clock::now();
        if until <= now {
            anyhow::bail!("the wake time has passed");
        }
        if self.is_thread_or_subthread_blocked(id) || self.is_thread_or_subthread_awaiting_input(id)
        {
            anyhow::bail!("the thread is waiting for your answer, so it can't be snoozed");
        }
        let already = self.is_thread_snoozed(id, now)
            && self
                .thread(id)
                .is_some_and(|thread| thread.snoozed_until == Some(until));
        let thread = self
            .threads
            .iter_mut()
            .find(|thread| thread.id == id)
            .context("no such thread")?;
        if !thread.can_snooze() {
            anyhow::bail!("only an agent thread in the thread list can be snoozed");
        }
        if already {
            return Ok(());
        }
        thread.snoozed_until = Some(until);
        thread.snoozed_at = Some(now);
        thread.snooze_kept = false;
        self.changed();
        Ok(())
    }

    /// Wakes the thread (t3code's `thread.unsnooze`): a snoozed one comes back now, and one
    /// that woke is no longer marked.
    pub fn wake_thread(&mut self, id: ThreadId) {
        if let Some(thread) = self.threads.iter_mut().find(|thread| thread.id == id)
            && thread.snoozed_until.is_some()
        {
            thread.snoozed_until = None;
            thread.snoozed_at = None;
            thread.snooze_kept = false;
            thread.woke_at = Some(crate::clock::now());
            self.changed();
        }
    }

    /// Leaves the thread snoozed over the user's messages to it, which otherwise wake it: until
    /// its time, or until it needs the user ([`Self::raised_hand_while_snoozed`]). Nothing
    /// changes for one that isn't snoozed now.
    pub fn keep_snoozed(&mut self, id: ThreadId) {
        if self.is_thread_snoozed(id, crate::clock::now())
            && let Some(thread) = self.threads.iter_mut().find(|thread| thread.id == id)
            && !thread.snooze_kept
        {
            thread.snooze_kept = true;
            // The user goes on from a turn that failed or stopped before.
            thread.failure = None;
            thread.stopped_at_block = false;
            self.changed();
        }
    }

    /// The thread is snoozed, and a message leaves it so ([`Self::keep_snoozed`]).
    pub fn is_snooze_kept(&self, id: ThreadId, now: SystemTime) -> bool {
        self.thread(id).is_some_and(|thread| thread.snooze_kept) && self.is_thread_snoozed(id, now)
    }

    /// The thread is snoozed (t3code's `effectiveSnoozed`): its wake time is after `now`,
    /// and since it was snoozed nothing outranked that ([`Self::raised_hand_while_snoozed`]).
    pub fn is_thread_snoozed(&self, id: ThreadId, now: SystemTime) -> bool {
        self.thread(id)
            .and_then(|thread| thread.snoozed_until)
            .is_some_and(|until| until > now)
            && !self.raised_hand_while_snoozed(id)
    }

    /// The snoozed thread woke, on time or early, and the user hasn't woken it since: clients
    /// mark it Woke (t3code's `threadWokeAt`).
    pub fn has_thread_woken(&self, id: ThreadId, now: SystemTime) -> bool {
        self.thread(id)
            .is_some_and(|thread| thread.snoozed_until.is_some())
            && !self.is_thread_snoozed(id, now)
    }

    /// Something outranks the snooze (t3code's `threadRaisedHandWhileSnoozed`): the thread
    /// waits on the user, or finished a turn after it was snoozed, failed ones included. With
    /// the snooze kept over a message, only a turn that failed, or stopped at an action its
    /// agent blocked, wakes it: a finished one doesn't need the user.
    fn raised_hand_while_snoozed(&self, id: ThreadId) -> bool {
        let turn_wakes = self.thread(id).is_some_and(|thread| {
            if thread.snooze_kept {
                return thread.failure.is_some() || thread.stopped_at_block;
            }
            thread
                .completed_at
                .zip(thread.snoozed_at)
                .is_some_and(|(completed_at, snoozed_at)| completed_at > snoozed_at)
        });
        turn_wakes
            || self.is_thread_or_subthread_blocked(id)
            || self.is_thread_or_subthread_awaiting_input(id)
    }

    /// Unpins the thread, which goes back to where it was among the rest.
    pub fn unpin_thread(&mut self, id: ThreadId) {
        if let Some(thread) = self.threads.iter_mut().find(|thread| thread.id == id)
            && thread.is_pinned()
        {
            thread.pinned_at = None;
            thread.pin_order_key = None;
            self.changed();
        }
    }

    /// Writes the order keys of a reorder in `section` ([`order_key::plan_reorder`]): all of
    /// them, or none if one of the threads isn't in that section.
    pub fn set_order_keys(
        &mut self,
        section: ThreadSection,
        keys: Vec<(ThreadId, String)>,
    ) -> Result<()> {
        for (id, key) in &keys {
            if !order_key::is_valid(key) {
                anyhow::bail!("not an order key: {key:?}");
            }
            let thread = self.thread(*id).context("no such thread")?;
            let (in_section, name) = match section {
                ThreadSection::Pinned => (thread.is_pinned(), "pinned"),
                ThreadSection::Active => (!thread.is_pinned(), "unpinned"),
            };
            if !thread.can_arrange() || thread.archived_at.is_some() || !in_section {
                anyhow::bail!("thread {} isn't among the {name} threads", id.0);
            }
        }
        let mut changed = false;
        for (id, key) in keys {
            if let Some(thread) = self.threads.iter_mut().find(|thread| thread.id == id) {
                let slot = match section {
                    ThreadSection::Pinned => &mut thread.pin_order_key,
                    ThreadSection::Active => &mut thread.active_order_key,
                };
                if slot.as_ref() != Some(&key) {
                    *slot = Some(key);
                    changed = true;
                }
            }
        }
        if changed {
            self.changed();
        }
        Ok(())
    }

    /// Removes the thread for good, with its subthreads.
    pub fn delete_thread(&mut self, id: ThreadId) {
        let ids = self.thread_and_subthreads(id);
        let count_before = self.threads.len();
        self.threads.retain(|thread| !ids.contains(&thread.id));
        if self.threads.len() != count_before {
            self.forget_reports(ids);
            self.changed();
        }
    }

    pub fn set_thread_creator(&mut self, id: ThreadId, creator: ThreadCreator) {
        if let Some(thread) = self.threads.iter_mut().find(|thread| thread.id == id)
            && thread.created_by != Some(creator)
        {
            thread.created_by = Some(creator);
            self.changed();
        }
    }
}
