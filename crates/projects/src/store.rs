//! The store's projects, scope and saving. The methods for threads and what the server
//! reports about them are in the submodules.

mod folder_info;
mod index;
mod moves;
mod status;
mod terminals;
mod thread_details;
mod threads;
mod workspaces;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::SystemTime;

use anyhow::Result;
use collections::HashSet;

pub(crate) use index::ThreadIndex;

use crate::{
    PersistedState, Project, ProjectIcon, ProjectId, ProjectScope, ProjectStore, ProjectsSnapshot,
    RepositoryIdentity, Saver, TaskEnd, TaskOutcome, Thread, ThreadOrder, clock, read_state, task,
};

impl ProjectStore {
    /// Loads the store from `state_path`, and saves every change back to it. With `None`,
    /// nothing is read or saved. A file that's there but can't be read is an error, never an
    /// empty store that would be saved over it.
    pub fn load(state_path: Option<PathBuf>) -> Result<Self> {
        let (state, never_started) = match &state_path {
            Some(path) => (
                read_state::<PersistedState>(path)?.unwrap_or_default(),
                task::never_started(path)?,
            ),
            None => Default::default(),
        };
        let mut this = Self::from_state(state, state_path);
        for thread_id in never_started {
            this.update_task(thread_id, |task| {
                task.outcome.get_or_insert_with(|| TaskOutcome {
                    summary_cut: false,
                    end: TaskEnd::Cancelled,
                    summary: Some(
                        "agentZ was updated before the task started. Delegate it again if it's \
                         still needed."
                            .to_string(),
                    ),
                    ended_at: clock::now(),
                });
            });
        }
        Ok(this)
    }

    fn from_state(state: PersistedState, state_path: Option<PathBuf>) -> Self {
        let mut this = Self {
            next_id: state.next_id,
            projects: state.projects,
            threads: state.threads,
            scope: state.scope,
            thread_order: state.thread_order,
            archived_expanded: state.archived_expanded,
            workspaces_expanded: state.workspaces_expanded,
            workspace_shells: state.workspace_shells,
            chats_folder: None,
            working_threads: HashSet::default(),
            blocked_threads: HashSet::default(),
            awaiting_input_threads: HashSet::default(),
            secret_threads: HashSet::default(),
            waiting_threads: HashSet::default(),
            busy_since: BTreeMap::new(),
            terminal_agents: BTreeMap::new(),
            terminal_commands: BTreeMap::new(),
            terminal_folders: BTreeMap::new(),
            git_heads: BTreeMap::new(),
            favicons: BTreeMap::new(),
            copy_statuses: BTreeMap::new(),
            drawer_terminals: BTreeMap::new(),
            local_servers: BTreeMap::new(),
            revision: 0,
            saved_revision: 0,
            saver: state_path.map(|path| Saver::new(path, "projects-saver")),
            index: OnceLock::new(),
        };
        let highest_id = this
            .projects
            .iter()
            .map(|project| project.id.0)
            .chain(this.threads.iter().map(|thread| thread.id.0))
            .max();
        if let Some(highest_id) = highest_id {
            this.next_id = this.next_id.max(highest_id + 1);
        }
        this.drop_orphans();
        this
    }

    /// Drops the threads of projects that are gone, and the scope of one.
    fn drop_orphans(&mut self) {
        let project_ids: HashSet<ProjectId> =
            self.projects.iter().map(|project| project.id).collect();
        self.threads.retain(|thread| {
            thread.in_workspaces() || thread.is_chat() || project_ids.contains(&thread.project_id)
        });
        if let ProjectScope::Project(id) = self.scope
            && !project_ids.contains(&id)
        {
            self.scope = ProjectScope::All;
        }
        self.threads_changed();
    }

    /// Goes up by at least one with every change.
    pub fn revision(&self) -> u64 {
        self.revision
    }

    /// Goes up by at least one with every change to what's saved: the projects, threads and
    /// workspaces, not what the server reports about them as they run (git heads, statuses,
    /// terminals' programs, …).
    pub fn saved_revision(&self) -> u64 {
        self.saved_revision
    }

    pub fn projects(&self) -> &[Project] {
        &self.projects
    }

    pub fn project(&self, id: ProjectId) -> Option<&Project> {
        self.projects.iter().find(|project| project.id == id)
    }

    /// The project's threads in the current [`ThreadOrder`].
    pub fn threads_for(&self, project_id: ProjectId) -> impl Iterator<Item = &Thread> {
        let mut threads: Vec<&Thread> = self
            .threads
            .iter()
            .filter(|thread| {
                thread.project_id == project_id
                    && thread.archived_at.is_none()
                    && thread.task.is_none()
            })
            .collect();
        match self.thread_order {
            ThreadOrder::LastActivity => threads.sort_by(|a, b| {
                b.last_activity_at
                    .cmp(&a.last_activity_at)
                    .then(b.id.cmp(&a.id))
            }),
            ThreadOrder::Created => threads.sort_by_key(|thread| std::cmp::Reverse(thread.id)),
        }
        threads.into_iter()
    }

    pub fn archived_expanded(&self) -> bool {
        self.archived_expanded
    }

    pub fn toggle_archived_expanded(&mut self) {
        self.archived_expanded = !self.archived_expanded;
        self.changed();
    }

    pub fn workspaces_expanded(&self) -> bool {
        self.workspaces_expanded
    }

    pub fn toggle_workspaces_expanded(&mut self) {
        self.workspaces_expanded = !self.workspaces_expanded;
        self.changed();
    }

    /// Where chats' own folders are made, and where a chat works until it has one.
    pub fn set_chats_folder(&mut self, folder: PathBuf) {
        self.chats_folder = Some(folder);
    }

    pub fn chats_folder(&self) -> Option<&Path> {
        self.chats_folder.as_deref()
    }

    /// Unarchived threads of every visible project, in the current [`ThreadOrder`].
    pub fn active_threads(&self) -> Vec<&Thread> {
        let mut threads: Vec<&Thread> = self
            .visible_projects()
            .flat_map(|project| self.threads_for(project.id))
            .collect();
        match self.thread_order {
            ThreadOrder::LastActivity => threads.sort_by(|a, b| {
                b.last_activity_at
                    .cmp(&a.last_activity_at)
                    .then(b.id.cmp(&a.id))
            }),
            ThreadOrder::Created => threads.sort_by_key(|thread| std::cmp::Reverse(thread.id)),
        }
        threads
    }

    pub fn thread_order(&self) -> ThreadOrder {
        self.thread_order
    }

    pub fn set_thread_order(&mut self, order: ThreadOrder) {
        if self.thread_order != order {
            self.thread_order = order;
            self.changed();
        }
    }

    fn latest_activity(&self, project_id: ProjectId) -> Option<SystemTime> {
        self.threads
            .iter()
            .filter(|thread| thread.project_id == project_id)
            .filter_map(|thread| thread.last_activity_at)
            .max()
    }

    pub fn thread_count(&self, project_id: ProjectId) -> usize {
        self.threads_for(project_id).count()
    }

    pub fn scope(&self) -> ProjectScope {
        self.scope
    }

    /// The projects the current scope shows. With [`ThreadOrder::LastActivity`] the most
    /// recently active project comes first; otherwise projects keep the order they were added.
    pub fn visible_projects(&self) -> impl Iterator<Item = &Project> {
        let scope = self.scope;
        let mut projects: Vec<&Project> = self
            .projects
            .iter()
            .filter(|project| match scope {
                ProjectScope::All => true,
                ProjectScope::Project(id) => project.id == id,
            })
            .collect();
        if self.thread_order == ThreadOrder::LastActivity {
            // Stable sort, so projects without threads keep their added order at the end.
            projects.sort_by_key(|project| std::cmp::Reverse(self.latest_activity(project.id)));
        }
        projects.into_iter()
    }

    pub fn set_scope(&mut self, scope: ProjectScope) {
        if let ProjectScope::Project(id) = scope
            && self.project(id).is_none()
        {
            return;
        }
        if self.scope != scope {
            self.scope = scope;
            self.changed();
        }
    }

    /// Adds the folder at `path` (or finds it if it was already added) and returns its id.
    pub fn add_project(&mut self, path: PathBuf) -> ProjectId {
        let path = dunce::canonicalize(&path).unwrap_or(path);
        if let Some(existing) = self.projects.iter().find(|project| project.path == path) {
            return existing.id;
        }
        let id = ProjectId(self.allocate_id());
        self.projects.push(Project {
            id,
            path,
            custom_name: None,
            icon: None,
            workspaces: Vec::new(),
            repository: None,
            share_project_skills: false,
            kept_off_skills: Vec::new(),
        });
        self.changed();
        id
    }

    /// Removes the project from the list. Nothing on disk is touched.
    /// Sets the project's display name; an empty name goes back to the folder name.
    pub fn set_project_name(&mut self, id: ProjectId, name: &str) {
        let name = name.trim();
        let Some(project) = self.projects.iter_mut().find(|project| project.id == id) else {
            return;
        };
        let custom_name =
            (!name.is_empty() && *name != *project.folder_name()).then(|| name.to_string());
        if project.custom_name != custom_name {
            project.custom_name = custom_name;
            self.changed();
        }
    }

    pub fn set_project_icon(&mut self, id: ProjectId, icon: Option<ProjectIcon>) {
        if let Some(project) = self.projects.iter_mut().find(|project| project.id == id)
            && project.icon != icon
        {
            project.icon = icon;
            self.changed();
        }
    }

    pub fn set_project_repository(
        &mut self,
        id: ProjectId,
        repository: Option<RepositoryIdentity>,
    ) {
        if let Some(project) = self.projects.iter_mut().find(|project| project.id == id)
            && project.repository != repository
        {
            project.repository = repository;
            self.changed();
        }
    }

    /// "Give every agent this project's skills" (design/skills-sharing topic 3 B).
    pub fn set_project_skills(&mut self, id: ProjectId, on: bool) {
        if let Some(project) = self.projects.iter_mut().find(|project| project.id == id)
            && project.share_project_skills != on
        {
            project.share_project_skills = on;
            self.changed();
        }
    }

    /// `name` is (not) told off in the project's threads (topic 13 B).
    pub fn set_project_skill_kept_off(&mut self, id: ProjectId, name: &str, off: bool) {
        let Some(project) = self.projects.iter_mut().find(|project| project.id == id) else {
            return;
        };
        let kept_off = project.kept_off_skills.contains(&name.to_string());
        if kept_off == off {
            return;
        }
        if off {
            project.kept_off_skills.push(name.to_string());
        } else {
            project.kept_off_skills.retain(|skill| skill != name);
        }
        self.changed();
    }

    pub fn remove_project(&mut self, id: ProjectId) {
        let count_before = self.projects.len();
        self.projects.retain(|project| project.id != id);
        if self.projects.len() == count_before {
            return;
        }
        self.threads.retain(|thread| thread.project_id != id);
        let threads = &self.threads;
        self.working_threads
            .retain(|thread_id| threads.iter().any(|thread| thread.id == *thread_id));
        self.blocked_threads
            .retain(|thread_id| threads.iter().any(|thread| thread.id == *thread_id));
        self.awaiting_input_threads
            .retain(|thread_id| threads.iter().any(|thread| thread.id == *thread_id));
        self.secret_threads
            .retain(|thread_id| threads.iter().any(|thread| thread.id == *thread_id));
        self.waiting_threads
            .retain(|thread_id| threads.iter().any(|thread| thread.id == *thread_id));
        self.busy_since
            .retain(|thread_id, _| threads.iter().any(|thread| thread.id == *thread_id));
        self.terminal_agents
            .retain(|thread_id, _| threads.iter().any(|thread| thread.id == *thread_id));
        self.terminal_commands
            .retain(|thread_id, _| threads.iter().any(|thread| thread.id == *thread_id));
        self.terminal_folders
            .retain(|thread_id, _| threads.iter().any(|thread| thread.id == *thread_id));
        self.drawer_terminals
            .retain(|(thread_id, _), _| threads.iter().any(|thread| thread.id == *thread_id));
        self.local_servers
            .retain(|thread_id, _| threads.iter().any(|thread| thread.id == *thread_id));
        if self.scope == ProjectScope::Project(id) {
            self.scope = ProjectScope::All;
        }
        self.changed();
    }

    /// Everything in the store, for a client's copy.
    pub fn snapshot(&self) -> ProjectsSnapshot {
        let mut working_threads: Vec<_> = self.working_threads.iter().copied().collect();
        working_threads.sort();
        let mut blocked_threads: Vec<_> = self.blocked_threads.iter().copied().collect();
        blocked_threads.sort();
        let mut awaiting_input_threads: Vec<_> =
            self.awaiting_input_threads.iter().copied().collect();
        awaiting_input_threads.sort();
        let mut secret_threads: Vec<_> = self.secret_threads.iter().copied().collect();
        secret_threads.sort();
        let mut waiting_threads: Vec<_> = self.waiting_threads.iter().copied().collect();
        waiting_threads.sort();
        let busy_since = self
            .busy_since
            .iter()
            .map(|(id, since)| (*id, *since))
            .collect();
        ProjectsSnapshot {
            projects: self.projects.clone(),
            threads: self.threads.clone(),
            scope: self.scope,
            thread_order: self.thread_order,
            archived_expanded: self.archived_expanded,
            workspaces_expanded: self.workspaces_expanded,
            working_threads,
            blocked_threads,
            awaiting_input_threads,
            secret_threads,
            waiting_threads,
            busy_since,
            terminal_agents: self
                .terminal_agents
                .iter()
                .map(|(id, agent)| (*id, agent.clone()))
                .collect(),
            terminal_commands: self
                .terminal_commands
                .iter()
                .map(|(id, command)| (*id, command.clone()))
                .collect(),
            terminal_folders: self
                .terminal_folders
                .iter()
                .map(|(id, folder)| (*id, folder.clone()))
                .collect(),
            git_heads: self
                .git_heads
                .iter()
                .map(|(folder, head)| (folder.clone(), head.clone()))
                .collect(),
            favicons: self
                .favicons
                .iter()
                .map(|(id, path)| (*id, path.clone()))
                .collect(),
            copy_statuses: self
                .copy_statuses
                .iter()
                .map(|(id, status)| (*id, status.clone()))
                .collect(),
            drawer_terminals: self
                .drawer_terminals
                .iter()
                .map(|((id, number), command)| (*id, *number, command.clone()))
                .collect(),
            local_servers: self
                .local_servers
                .iter()
                .flat_map(|(id, servers)| servers.iter().map(|server| (*id, server.clone())))
                .collect(),
        }
    }

    /// A client's read-only copy of a server's store. Nothing is saved.
    pub fn from_snapshot(mut snapshot: ProjectsSnapshot) -> Self {
        let mut this = Self::from_state(
            PersistedState {
                next_id: 0,
                projects: std::mem::take(&mut snapshot.projects),
                threads: std::mem::take(&mut snapshot.threads),
                scope: snapshot.scope,
                thread_order: snapshot.thread_order,
                archived_expanded: snapshot.archived_expanded,
                workspaces_expanded: snapshot.workspaces_expanded,
                workspace_shells: BTreeMap::new(),
            },
            None,
        );
        this.set_reports(snapshot);
        this
    }

    /// Takes what the server reports about threads and folders from its snapshot.
    fn set_reports(&mut self, snapshot: ProjectsSnapshot) {
        self.working_threads = snapshot.working_threads.into_iter().collect();
        self.blocked_threads = snapshot.blocked_threads.into_iter().collect();
        self.awaiting_input_threads = snapshot.awaiting_input_threads.into_iter().collect();
        self.secret_threads = snapshot.secret_threads.into_iter().collect();
        self.waiting_threads = snapshot.waiting_threads.into_iter().collect();
        self.busy_since = snapshot.busy_since.into_iter().collect();
        self.terminal_agents = snapshot.terminal_agents.into_iter().collect();
        self.terminal_commands = snapshot.terminal_commands.into_iter().collect();
        self.terminal_folders = snapshot.terminal_folders.into_iter().collect();
        self.git_heads = snapshot.git_heads.into_iter().collect();
        self.favicons = snapshot.favicons.into_iter().collect();
        self.copy_statuses = snapshot.copy_statuses.into_iter().collect();
        self.drawer_terminals = snapshot
            .drawer_terminals
            .into_iter()
            .map(|(id, number, command)| ((id, number), command))
            .collect();
        self.local_servers = BTreeMap::new();
        for (id, server) in snapshot.local_servers {
            self.local_servers.entry(id).or_default().push(server);
        }
    }

    /// Writes the state now, and returns once it's written: whether it reached the disk.
    pub fn flush_saves(&self) -> bool {
        self.saver.as_ref().is_none_or(Saver::flush)
    }

    /// Has the state written now, off the caller's thread: what's returned waits until it is,
    /// and says whether it reached the disk.
    pub fn flush_saves_later(&self) -> impl FnOnce() -> bool + Send + 'static {
        let written = self.saver.as_ref().map(Saver::flush_later);
        move || written.is_none_or(|written| written())
    }

    /// Stops writing the state: another process owns it now.
    pub fn stop_saving(&mut self) {
        if let Some(saver) = self.saver.take() {
            saver.discard();
        }
    }

    fn allocate_id(&mut self) -> u64 {
        let id = self.next_id;
        self.next_id += 1;
        id
    }

    /// What's shown changed, but nothing that's saved: clients hear of it, and the state file
    /// isn't written again with the same contents.
    fn runtime_changed(&mut self) {
        self.revision += 1;
    }

    /// What's saved changed: clients hear of it, and the state file is written.
    fn changed(&mut self) {
        self.revision += 1;
        self.saved_revision += 1;
        self.threads_changed();
        let Some(saver) = &self.saver else {
            return;
        };
        saver.save(PersistedState {
            next_id: self.next_id,
            projects: self.projects.clone(),
            threads: self.threads.clone(),
            scope: self.scope,
            thread_order: self.thread_order,
            archived_expanded: self.archived_expanded,
            workspaces_expanded: self.workspaces_expanded,
            workspace_shells: self.workspace_shells.clone(),
        });
    }
}
