//! Requests that change the projects and the threads in the sidebar: added, named, ordered,
//! archived, snoozed, forked, moved and deleted.

use std::path::PathBuf;

use agentz_protocol::{Request, Response};
use anyhow::{Result, anyhow};

use crate::server::Server;

impl Server {
    pub(super) fn project_request(&mut self, request: Request) -> Result<Response> {
        match request {
            Request::AddProject { path } => {
                // Typed on another machine, so it may not exist here.
                // Collecting the components drops a trailing `/` left by completion.
                let path: PathBuf = crate::directories::expand_home(&path)
                    .components()
                    .collect();
                if !path.is_dir() {
                    return Err(anyhow!("{} isn't a folder here", path.display()));
                }
                let project = self.projects.add_project(path);
                self.refresh_repositories();
                Ok(Response::ProjectAdded(project))
            }
            Request::SetProjectName { project_id, name } => {
                self.projects.set_project_name(project_id, &name);
                Ok(Response::Ok)
            }
            Request::SetProjectIcon { project_id, icon } => {
                self.projects.set_project_icon(project_id, icon);
                Ok(Response::Ok)
            }
            Request::RemoveProject(project_id) => {
                let threads = self
                    .projects
                    .threads()
                    .iter()
                    .filter(|thread| thread.project_id == project_id)
                    .map(|thread| thread.id)
                    .collect::<Vec<_>>();
                for thread_id in &threads {
                    self.drop_workspace_setup(*thread_id);
                    self.queues.remove(*thread_id);
                    self.message_ids.forget_thread(*thread_id);
                }
                self.delete_attachments(threads.clone());
                self.delete_checkpoints(threads);
                self.projects.remove_project(project_id);
                Ok(Response::Ok)
            }
            Request::SetThreadOrder(order) => {
                self.projects.set_thread_order(order);
                Ok(Response::Ok)
            }
            Request::ToggleArchivedExpanded => {
                self.projects.toggle_archived_expanded();
                Ok(Response::Ok)
            }
            Request::ToggleWorkspacesExpanded => {
                self.projects.toggle_workspaces_expanded();
                Ok(Response::Ok)
            }
            Request::MoveToAgents(thread_id) => {
                self.move_to_agents(thread_id)?;
                Ok(Response::Ok)
            }
            Request::RenameThread { thread_id, title } => {
                self.existing_thread(thread_id)?;
                // An agent that keeps session titles has the new one too, as in Zed.
                if let Some(thread) = self.threads.get_mut(&thread_id)
                    && !thread.is_paused()
                    && !title.trim().is_empty()
                {
                    thread.set_title(title.clone());
                }
                self.projects.set_custom_title(thread_id, title);
                Ok(Response::Ok)
            }
            Request::ArchiveThread(thread_id) => {
                self.existing_thread(thread_id)?;
                self.projects.archive_thread(thread_id);
                self.thread_archived();
                Ok(Response::Ok)
            }
            Request::UnarchiveThread(thread_id) => {
                self.existing_thread(thread_id)?;
                self.projects.unarchive_thread(thread_id);
                Ok(Response::Ok)
            }
            Request::PinThread {
                thread_id,
                order_key,
            } => {
                self.existing_thread(thread_id)?;
                self.projects.pin_thread(thread_id, order_key)?;
                Ok(Response::Ok)
            }
            Request::UnpinThread(thread_id) => {
                self.existing_thread(thread_id)?;
                self.projects.unpin_thread(thread_id);
                Ok(Response::Ok)
            }
            Request::SnoozeThread { thread_id, until } => {
                self.existing_thread(thread_id)?;
                self.projects.snooze_thread(thread_id, until)?;
                Ok(Response::Ok)
            }
            Request::KeepSnoozed(thread_id) => {
                self.existing_thread(thread_id)?;
                self.projects.keep_snoozed(thread_id);
                Ok(Response::Ok)
            }
            Request::WakeThread(thread_id) => {
                self.existing_thread(thread_id)?;
                self.projects.wake_thread(thread_id);
                Ok(Response::Ok)
            }
            Request::ReorderThreads { section, keys } => {
                self.projects.set_order_keys(section, keys)?;
                Ok(Response::Ok)
            }
            Request::DeleteThread(thread_id) => {
                self.existing_thread(thread_id)?;
                self.delete_thread(thread_id);
                Ok(Response::Ok)
            }
            Request::SetUnsentText {
                thread_id,
                text,
                mentions,
            } => {
                self.existing_thread(thread_id)?;
                self.projects.set_unsent_text(thread_id, text, mentions);
                // A draft emptied elsewhere goes, like one left empty.
                self.sweep_drafts();
                Ok(Response::Ok)
            }
            Request::PlanWorkspace { thread_id, plan } => self.plan_workspace(thread_id, plan),
            Request::RetryWorkspaceSetup(thread_id) => self.retry_workspace_setup(thread_id),
            Request::UseLocal(thread_id) => self.use_local(thread_id),
            Request::ForkThread { thread_id, entry } => {
                Ok(Response::ThreadCreated(self.fork_thread(thread_id, entry)?))
            }
            Request::ForkSubchat {
                thread_id,
                prompt,
                draft,
            } => Ok(Response::ThreadCreated(
                self.fork_subchat(thread_id, prompt, draft)?,
            )),
            Request::MergeBack(thread_id) => {
                self.merge_back(thread_id)?;
                Ok(Response::Ok)
            }
            Request::SwitchAgent {
                thread_id,
                agent_id,
                account,
                config_options,
            } => {
                self.switch_agent(thread_id, agent_id, account, config_options)?;
                Ok(Response::Ok)
            }
            request => Err(anyhow!("not a project request: {request:?}")),
        }
    }
}
