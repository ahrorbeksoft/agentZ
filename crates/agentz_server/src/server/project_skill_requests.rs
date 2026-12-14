//! A project's own skills, shared with every agent (design/skills-sharing topics 3 B and
//! 13 B): what [`Request::ProjectSkills`] answers, and the reconcile
//! "Give every agent this project's skills" runs — on the switch, when a workspace is made,
//! and before a thread starts — which links a checkout's skills into the folders the other
//! installed agents read and keeps them out of `git status` ([`crate::workspaces::project_skills`]).

use std::path::PathBuf;

use agentz_protocol::agents::AgentId;
use agentz_protocol::{Request, Response};
use anyhow::{Context as _, Result};
use projects::{ProjectId, ThreadId};

use crate::workspaces::project_skills;
use crate::{Server, accounts};

impl Server {
    /// The skills folders every described agent reads in a checkout (the scan knows them
    /// whether or not the agent is installed), the one each installed agent links a shared
    /// skill into, and the homes agentZ only ever reads — the user's own and the agents'
    /// — which a git checkout may sit at the top of but whose own folders are never a
    /// project to link skills through.
    pub(crate) fn project_skills_context(&self) -> project_skills::Context {
        let mut context = project_skills::Context::default();
        let user_home = self.skills_user_home().to_path_buf();
        context.forbid(user_home.clone());
        for agent_id in accounts::BUILT_IN_DESCRIPTIONS
            .map(AgentId::new)
            .into_iter()
            .chain(self.custom_agents.keys().cloned())
        {
            let Some(description) = self.account_description(&agent_id) else {
                continue;
            };
            let external_home = description.external_home(&user_home);
            if external_home != user_home {
                context.forbid_under(external_home);
            }
            for folder in &description.outside_skills_folders {
                // These folders live in the *user's* home (~/.agents/skills), not the
                // agent's own home — forbid them exactly there, nothing resolved further.
                context.forbid_under(user_home.join(folder));
            }
            context.add(
                agent_id.clone(),
                &description.project_skills_folders,
                self.agent_installed(&agent_id),
            );
        }
        context
    }

    /// The folders the project's skills are reconciled in: its own and every worktree and
    /// pasture of its threads.
    fn project_checkouts(&self, project_id: ProjectId) -> Vec<PathBuf> {
        let mut checkouts = Vec::new();
        if let Some(project) = self.projects.project(project_id) {
            checkouts.push(project.path.clone());
            checkouts.extend(
                project
                    .workspaces
                    .iter()
                    .map(|workspace| workspace.path.clone()),
            );
        }
        checkouts
    }

    /// The reconcile "Give every agent this project's skills" runs for the project: each
    /// checkout's skills linked into the other agents' folders and kept out of
    /// `git status`, or taken back with it off — off the server's task, one after the
    /// other since worktrees write the same `info/exclude`.
    pub(crate) fn sync_project_skills(&mut self, project_id: ProjectId) {
        let Some(project) = self.projects.project(project_id) else {
            return;
        };
        let share = project.share_project_skills;
        for checkout in self.project_checkouts(project_id) {
            // Queued behind every earlier reconcile — the completion future matters only
            // to a starting thread, so here it's dropped once scheduled.
            drop(self.sync_checkout_skills(checkout, share));
        }
    }

    /// The reconcile one checkout gets: also where a thread starts or a workspace is made
    /// with the switch on. It runs queued behind every earlier one, in request order —
    /// `info/exclude` is one file a repository's checkouts share — and its completion
    /// comes back for a starting thread to await.
    pub(crate) fn sync_checkout_skills(
        &mut self,
        checkout: PathBuf,
        share: bool,
    ) -> futures::future::Shared<futures::future::BoxFuture<'static, ()>> {
        use futures::FutureExt as _;
        let context = self.project_skills_context();
        let tail = self.project_skills_tail.take();
        let job = async move {
            if let Some(tail) = tail {
                tail.await;
            }
            let result = async {
                let (common_dir, prefix) = project_skills::repo(&checkout).await?;
                let checkout = checkout.clone();
                tokio::task::spawn_blocking(move || {
                    project_skills::sync(&checkout, &common_dir, &prefix, &context, share)
                })
                .await
                .context("reconciling project skills")?
            }
            .await;
            if let Err(error) = result {
                log::error!(
                    "reconciling project skills in {}: {error:#}",
                    checkout.display()
                );
            }
        }
        .boxed()
        .shared();
        self.project_skills_tail = Some(job.clone());
        self.spawn_then(job.clone(), |_server, ()| {});
        job
    }

    /// The reconcile a starting thread's folder gets when its project shares skills, for
    /// the thread to await before its agent starts.
    pub(crate) fn sync_thread_skills(
        &mut self,
        thread_id: ThreadId,
    ) -> Option<futures::future::Shared<futures::future::BoxFuture<'static, ()>>> {
        let Some(folder) = self.projects.thread_folder(thread_id) else {
            return None;
        };
        let Some(project_id) = self.projects.thread_project(thread_id) else {
            return None;
        };
        if !self
            .projects
            .project(project_id)
            .is_some_and(|project| project.share_project_skills)
        {
            return None;
        }
        Some(self.sync_checkout_skills(folder, true))
    }

    pub(super) fn project_skill_request(&mut self, request: Request) -> Result<Response> {
        match request {
            Request::ProjectSkills(project_id) => {
                let project = self
                    .projects
                    .project(project_id)
                    .context("no such project")?;
                let context = self.project_skills_context();
                let folder = project.path.clone();
                let share = project.share_project_skills;
                let mut skills = project_skills::scan(&folder, &context);
                if share {
                    // The page names the agents the shared skill actually reaches: the ones
                    // the links land in too, not the source folder's readers alone.
                    for skill in &mut skills {
                        project_skills::linked_readers(&context, skill);
                    }
                }
                Ok(Response::ProjectSkills(skills))
            }
            Request::SetProjectSkills { project_id, on } => {
                anyhow::ensure!(
                    self.projects.project(project_id).is_some(),
                    "no such project"
                );
                self.projects.set_project_skills(project_id, on);
                self.sync_project_skills(project_id);
                Ok(Response::Ok)
            }
            Request::SetProjectSkillKeptOff {
                project_id,
                name,
                off,
            } => {
                agentz_protocol::skills::validate_name(&name).map_err(anyhow::Error::msg)?;
                anyhow::ensure!(
                    self.projects.project(project_id).is_some(),
                    "no such project"
                );
                self.projects
                    .set_project_skill_kept_off(project_id, &name, off);
                self.refresh_thread_instructions();
                Ok(Response::Ok)
            }
            request => Err(anyhow::anyhow!("not a project skill request: {request:?}")),
        }
    }
}
