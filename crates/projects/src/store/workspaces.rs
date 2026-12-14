//! The worktrees and pastures threads work in, and the folders threads belong to.

use std::path::{Path, PathBuf};

use crate::{
    AccountId, PlannedWorkspace, ProjectId, ProjectStore, ThreadId, Workspace, project_at,
};

impl ProjectStore {
    /// Records a worktree or pasture made for the project's threads.
    pub fn add_workspace(&mut self, project_id: ProjectId, workspace: Workspace) {
        let Some(project) = self
            .projects
            .iter_mut()
            .find(|project| project.id == project_id)
        else {
            return;
        };
        project
            .workspaces
            .retain(|existing| existing.path != workspace.path);
        project.workspaces.push(workspace);
        self.changed();
    }

    /// Forgets a workspace that was removed from disk. Threads that worked there keep its path,
    /// and fail to start until they move.
    pub fn remove_workspace(&mut self, project_id: ProjectId, path: &Path) {
        if let Some(project) = self
            .projects
            .iter_mut()
            .find(|project| project.id == project_id)
        {
            let count_before = project.workspaces.len();
            project
                .workspaces
                .retain(|workspace| workspace.path != path);
            if project.workspaces.len() != count_before {
                self.changed();
            }
        }
    }

    pub fn workspace(&self, project_id: ProjectId, path: &Path) -> Option<&Workspace> {
        self.project(project_id)?
            .workspaces
            .iter()
            .find(|workspace| workspace.path == path)
    }

    /// The worktree or pasture the thread works in, if it isn't the project's own folder. A
    /// Workspaces thread's is any project's.
    pub fn thread_workspace(&self, id: ThreadId) -> Option<&Workspace> {
        let thread = self.thread(id)?;
        let path = thread.workspace.as_deref()?;
        if thread.in_workspaces() {
            return self
                .projects
                .iter()
                .flat_map(|project| &project.workspaces)
                .find(|workspace| workspace.path == path);
        }
        self.workspace(thread.project_id, path)
    }

    /// The project a thread is listed under: its own, or for a Workspaces thread the one its
    /// folder is in, if any.
    pub fn thread_project(&self, id: ThreadId) -> Option<ProjectId> {
        let thread = self.thread(id)?;
        if !thread.in_workspaces() {
            return Some(thread.project_id);
        }
        project_at(&self.projects, thread.workspace.as_deref()?).map(|project| project.id)
    }

    /// Makes a Workspaces thread, with its subthreads, a thread of the project, still working
    /// in its folder.
    pub fn move_thread_to_project(&mut self, id: ThreadId, project_id: ProjectId) {
        let Some(project_path) = self.project(project_id).map(|project| project.path.clone())
        else {
            return;
        };
        let ids = self.thread_and_subthreads(id);
        for thread in &mut self.threads {
            if ids.contains(&thread.id) {
                thread.project_id = project_id;
                thread.started_in = None;
                if thread.workspace.as_ref() == Some(&project_path) {
                    thread.workspace = None;
                }
            }
        }
        self.changed();
    }

    /// Where the thread's agent works: its workspace, or its project's folder. A chat without a
    /// folder of its own yet works in [`ProjectStore::chats_folder`].
    pub fn thread_folder(&self, id: ThreadId) -> Option<PathBuf> {
        let thread = self.thread(id)?;
        match &thread.workspace {
            Some(path) => Some(path.clone()),
            None if thread.is_chat() => self.chats_folder.clone(),
            None => Some(self.project(thread.project_id)?.path.clone()),
        }
    }

    /// Threads working in the folder: a workspace, or a project's own folder.
    pub fn threads_in_folder(&self, folder: &Path) -> Vec<ThreadId> {
        self.threads
            .iter()
            .filter(|thread| self.thread_folder(thread.id).as_deref() == Some(folder))
            .map(|thread| thread.id)
            .collect()
    }

    /// Moves the thread to one of its project's workspaces, or with `None` to the project's
    /// own folder.
    pub fn set_thread_workspace(&mut self, id: ThreadId, workspace: Option<PathBuf>) {
        if let Some(thread) = self.threads.iter_mut().find(|thread| thread.id == id)
            && thread.workspace != workspace
        {
            thread.workspace = workspace;
            self.changed();
        }
    }

    /// Before its agent starts, since the account decides where it runs.
    pub fn set_thread_account(&mut self, id: ThreadId, account: Option<AccountId>) {
        if let Some(thread) = self.threads.iter_mut().find(|thread| thread.id == id)
            && thread.account != account
        {
            thread.account = account;
            self.changed();
        }
    }

    pub fn set_started_in(&mut self, id: ThreadId, folder: Option<PathBuf>) {
        if let Some(thread) = self.threads.iter_mut().find(|thread| thread.id == id)
            && thread.started_in != folder
        {
            thread.started_in = folder;
            self.changed();
        }
    }

    pub fn set_planned_workspace(&mut self, id: ThreadId, plan: Option<PlannedWorkspace>) {
        if let Some(thread) = self.threads.iter_mut().find(|thread| thread.id == id)
            && thread.planned_workspace != plan
        {
            thread.planned_workspace = plan;
            self.changed();
        }
    }

    /// Records a workspace's branch after it was renamed, in whichever project has it.
    pub fn set_workspace_branch(&mut self, path: &Path, branch: String) {
        let workspace = self
            .projects
            .iter_mut()
            .flat_map(|project| project.workspaces.iter_mut())
            .find(|workspace| workspace.path == path);
        if let Some(workspace) = workspace
            && workspace.branch.as_ref() != Some(&branch)
        {
            workspace.branch = Some(branch);
            self.changed();
        }
    }

    /// Marks whether auto-cleanup removed a workspace's folder from disk.
    pub fn set_workspace_removed(&mut self, path: &Path, removed: bool) {
        let workspace = self
            .projects
            .iter_mut()
            .flat_map(|project| project.workspaces.iter_mut())
            .find(|workspace| workspace.path == path);
        if let Some(workspace) = workspace
            && workspace.removed != removed
        {
            workspace.removed = removed;
            self.changed();
        }
    }
}
