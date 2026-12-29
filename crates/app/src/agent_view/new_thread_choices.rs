//! What changing a new thread's choices does: its agent, checkout, base, machine, project
//! or account, by making the thread again in its place.

use agentz_protocol::accounts::AccountChoice;
use agentz_protocol::agents::AgentId;
use agentz_protocol::workspace::{PastureSupport, WorkspaceChoice};
use gpui::{App, Context};
use projects::{PlannedWorkspace, ProjectId, TerminalCommand, Thread, WorkspaceKind};

use crate::machines::{Machines, ProjectKey};
use crate::project_store::workspace_choice;

use super::AgentView;
use super::drafts::ComposerDraft;
use super::remaking::MadeAs;

impl AgentView {
    /// Asks for the project's repository once, for the checkout picker, which shows what the
    /// folder's last new thread was told until the answer is in.
    pub(super) fn load_new_thread_git(&mut self, cx: &mut Context<Self>) {
        if self._draft_git_load.is_some() {
            return;
        }
        let store = self.store.read(cx);
        let Some(thread) = store.thread(self.thread_id) else {
            return;
        };
        let (folder, git) = if thread.in_workspaces() {
            let Some(folder) = thread.starting_folder().cloned() else {
                return;
            };
            // Outside git, the server answers with an error.
            let git = store.folder_git(folder.clone(), cx);
            (Some(folder), git)
        } else {
            let folder = store
                .project(thread.project_id)
                .map(|project| project.path.clone());
            (folder, store.project_git(thread.project_id, cx))
        };
        if self.draft_git.is_none() {
            self.draft_git = folder
                .as_deref()
                .and_then(|folder| store.last_git(folder))
                .cloned();
        }
        self._draft_git_load = Some(cx.spawn(async move |this, cx| {
            let git = git.await;
            this.update(cx, |this, cx| {
                if let (Some(folder), Ok(git)) = (folder, &git) {
                    this.store
                        .update(cx, |store, _| store.keep_git(folder, git.clone()));
                }
                let is_read = git.is_ok();
                // A server that can't read the repository offers only the checkout.
                this.draft_git = Some(git.unwrap_or_default());
                if is_read {
                    this.fit_carried_plan(cx);
                }
                cx.notify();
            })
            .ok();
        }));
    }

    /// The thread, or the draft it was before its server removed it.
    fn thread_record<'a>(&'a self, cx: &'a App) -> Option<&'a Thread> {
        self.store
            .read(cx)
            .thread(self.thread_id)
            .or(self.draft_record.as_ref())
    }

    /// Keeps the thread as it is while it's a draft, for [`Self::rescue_draft`].
    pub(super) fn note_draft_record(&mut self, cx: &App) {
        if let Some(thread) = self.store.read(cx).thread(self.thread_id) {
            self.draft_record = thread.is_draft.then(|| thread.clone());
        }
    }

    /// The draft is being deleted here, so it isn't made again. Back, as when that fails, it's
    /// noted again.
    pub(super) fn forget_draft_record(&mut self) {
        self.draft_record = None;
    }

    /// Whether the view has a draft's text its server doesn't, typed or sent, so it outlives the
    /// thread.
    pub(crate) fn outlives_thread(&self, cx: &App) -> bool {
        self.draft_record.is_some()
            && (self.has_unkept_text(cx) || self.thread.read(cx).has_unsent())
    }

    /// The thread is gone from its server. A draft with text only this view has, as one typed in
    /// while the machine was away for longer than it keeps empty drafts, is made again there
    /// with it. A message a dropped connection took goes from there by itself, as it would have
    /// from here, unless more was typed since. Whether the view stays, for that.
    pub(crate) fn rescue_draft(&mut self, cx: &mut Context<Self>) -> bool {
        // Offline, only the user can have deleted it.
        if !self.client.read(cx).is_online() || !self.outlives_thread(cx) {
            return false;
        }
        let (unsent, goes_again) = self
            .thread
            .update(cx, |thread, cx| thread.take_back_all_unsent(cx));
        let sends = goes_again && !self.has_typed(cx);
        for prompt in unsent.into_iter().rev() {
            let message = ComposerDraft {
                prompt,
                ..ComposerDraft::default()
            };
            self.put_back_before(message, cx);
        }
        // Once: if it can't be made, the text stays here, with why.
        if self.replacing.is_none()
            && !std::mem::replace(&mut self.was_rescued, true)
            && let Some(project) = self.current_project(cx)
            && let Some(agent_id) = self.agent_id.clone()
        {
            let workspace = self.current_workspace_choice(cx);
            let account = self.current_account_choice(cx);
            self.replace_new_thread(project, agent_id, workspace, account, cx);
            if sends && self.replacing.is_some() {
                self.send_once_remade(cx);
            }
        }
        true
    }

    /// [`workspace_choice`], for a thread made in this one's place.
    pub(super) fn current_workspace_choice(&self, cx: &App) -> WorkspaceChoice {
        self.thread_record(cx)
            .map_or(WorkspaceChoice::Checkout, workspace_choice)
    }

    pub(super) fn in_workspaces(&self, cx: &App) -> bool {
        self.thread_record(cx).is_some_and(Thread::in_workspaces)
    }

    pub(super) fn current_project(&self, cx: &App) -> Option<ProjectKey> {
        Some(ProjectKey {
            machine: self.store.read(cx).machine(),
            project: self.thread_record(cx)?.project_id,
        })
    }

    /// The new worktree or pasture the draft will work in, made with its first message.
    pub(super) fn planned_workspace(&self, cx: &App) -> Option<PlannedWorkspace> {
        self.store
            .read(cx)
            .thread(self.thread_id)?
            .planned_workspace
            .clone()
    }

    /// Whether the draft works in the folder it was made in, where a new worktree or pasture
    /// is planned rather than made.
    fn draft_in_own_folder(&self, cx: &App) -> bool {
        self.store
            .read(cx)
            .thread(self.thread_id)
            .is_some_and(|thread| match &thread.workspace {
                None => true,
                Some(_) => thread.in_workspaces() && thread.started_in.is_none(),
            })
    }

    pub(super) fn change_new_thread_checkout(
        &mut self,
        workspace: WorkspaceChoice,
        cx: &mut Context<Self>,
    ) {
        if workspace == self.current_workspace_choice(cx) {
            return;
        }
        // Until the first message, a new worktree or pasture is only the draft's plan.
        if self.draft_in_own_folder(cx) {
            let planned = self.planned_workspace(cx);
            match workspace {
                WorkspaceChoice::Checkout => return self.plan_new_workspace(None, cx),
                WorkspaceChoice::New { kind, branch, .. } => {
                    if planned.as_ref().is_some_and(|plan| plan.kind == kind) {
                        return;
                    }
                    let base = planned.and_then(|plan| plan.base);
                    let plan = PlannedWorkspace { kind, base, branch };
                    return self.plan_new_workspace(Some(plan), cx);
                }
                WorkspaceChoice::Existing(_) => {}
            }
        }
        let (Some(project), Some(agent_id)) = (self.current_project(cx), self.agent_id.clone())
        else {
            return;
        };
        let account = self.current_account_choice(cx);
        self.replace_new_thread(project, agent_id, workspace, account, cx);
    }

    pub(super) fn change_new_thread_base(&mut self, base: String, cx: &mut Context<Self>) {
        let Some(mut plan) = self.planned_workspace(cx) else {
            return;
        };
        plan.base = Some(base);
        self.plan_new_workspace(Some(plan), cx);
    }

    fn plan_new_workspace(&mut self, plan: Option<PlannedWorkspace>, cx: &mut Context<Self>) {
        self.has_carried_plan = false;
        let thread_id = self.thread_id;
        let planned = self
            .store
            .update(cx, |store, cx| store.plan_workspace(thread_id, plan, cx));
        self.replace_error = None;
        cx.spawn(async move |this, cx| {
            if let Err(error) = planned.await {
                this.update(cx, |this, cx| {
                    this.replace_error = Some(format!("{error:#}").into());
                    cx.notify();
                })
                .ok();
            }
        })
        .detach();
        cx.notify();
    }

    /// What was planned for a thread made in this one's place in another project or on another
    /// machine: a new worktree or pasture is still one there, as t3code carries the workspace
    /// picked. Its base goes along to another copy of the project, where the branch can be the
    /// same. A worktree or pasture that's there already stays behind.
    fn carried_workspace(&self, project: ProjectKey, cx: &App) -> WorkspaceChoice {
        if project.project == ProjectId::CHATS || self.in_workspaces(cx) {
            return WorkspaceChoice::Checkout;
        }
        let WorkspaceChoice::New { kind, base, branch } = self.current_workspace_choice(cx) else {
            return WorkspaceChoice::Checkout;
        };
        let is_copy = self.current_project(cx).is_some_and(|current| {
            Machines::global(cx)
                .read(cx)
                .group_of(current.machine, current.project, cx)
                .is_some_and(|group| group.contains(project.machine, project.project))
        });
        WorkspaceChoice::New {
            kind,
            base: base.filter(|_| is_copy),
            branch: branch.filter(|_| is_copy),
        }
    }

    /// Fits a plan carried from another project or machine to what this one's repository can
    /// do, once that's read: a pasture its disk can't make is a worktree, a base it doesn't have
    /// is the checkout's branch, and outside git there's only the folder.
    fn fit_carried_plan(&mut self, cx: &mut Context<Self>) {
        if !std::mem::take(&mut self.has_carried_plan) {
            return;
        }
        let (Some(git), Some(plan)) = (&self.draft_git, self.planned_workspace(cx)) else {
            return;
        };
        let kind = match (plan.kind, &git.pastures) {
            (WorkspaceKind::Pasture, PastureSupport::Unsupported(_)) => WorkspaceKind::Worktree,
            (kind, _) => kind,
        };
        let has_branch = |name: &String| git.branches.iter().any(|branch| branch.name == *name);
        let fitted = git.is_repository.then(|| PlannedWorkspace {
            kind,
            base: plan.base.clone().filter(has_branch),
            branch: plan.branch.clone(),
        });
        if fitted.as_ref() != Some(&plan) {
            self.plan_new_workspace(fitted, cx);
        }
    }

    /// The thread moves to the project's checkout on another machine, in its own folder there
    /// or the new worktree or pasture planned, on that machine's account for new threads: each
    /// machine has its own accounts. A machine without the thread's agent gives it the one its
    /// own new threads start with.
    pub(super) fn change_new_thread_machine(
        &mut self,
        project: ProjectKey,
        cx: &mut Context<Self>,
    ) {
        if Some(project) == self.current_project(cx) {
            return;
        }
        let (Some(agent_id), Some(client)) = (
            self.agent_id.clone(),
            Machines::global(cx).read(cx).client(project.machine, cx),
        ) else {
            return;
        };
        let client = client.read(cx);
        let agent_id = if client.is_installed(&agent_id, cx) {
            agent_id
        } else {
            match client.default_agent(cx) {
                Some(agent_id) => agent_id,
                None => return,
            }
        };
        let workspace = self.carried_workspace(project, cx);
        self.replace_new_thread(project, agent_id, workspace, AccountChoice::Default, cx);
    }

    /// The draft moves to another project, or out of every project into a chat, keeping what's
    /// typed, as t3code's headline retargets its draft. On its own machine it keeps its
    /// account.
    pub(super) fn change_new_thread_project(
        &mut self,
        project: ProjectKey,
        cx: &mut Context<Self>,
    ) {
        let Some(current) = self.current_project(cx) else {
            return;
        };
        if project == current {
            return;
        }
        if project.machine != current.machine {
            return self.change_new_thread_machine(project, cx);
        }
        let Some(agent_id) = self.agent_id.clone() else {
            return;
        };
        let account = self.current_account_choice(cx);
        let workspace = self.carried_workspace(project, cx);
        self.replace_new_thread(project, agent_id, workspace, account, cx);
    }

    pub(super) fn change_new_thread_to_chat(&mut self, cx: &mut Context<Self>) {
        let chats = ProjectKey {
            machine: self.store.read(cx).machine(),
            project: ProjectId::CHATS,
        };
        self.change_new_thread_project(chats, cx);
    }

    /// The thread's account, for a thread made in its place on this machine; the account for
    /// new threads once it's no longer listed, or paused.
    fn current_account_choice(&self, cx: &App) -> AccountChoice {
        let (Some(agent_id), Some(thread)) = (self.agent_id.as_ref(), self.thread_record(cx))
        else {
            return AccountChoice::Default;
        };
        let accounts = self.client.read(cx).accounts(agent_id);
        if accounts.offered().contains(&thread.account) {
            AccountChoice::of(thread.account)
        } else {
            AccountChoice::Default
        }
    }

    /// ACP can't change a session's agent, account or folder, so the new thread is made again
    /// with what was picked, shown in its place, and this one is deleted.
    fn replace_new_thread(
        &mut self,
        project: ProjectKey,
        agent_id: AgentId,
        workspace: WorkspaceChoice,
        account: AccountChoice,
        cx: &mut Context<Self>,
    ) {
        self.replace_new_thread_with_options(project, agent_id, workspace, account, Vec::new(), cx);
    }

    /// Picks another agent for the new thread, as its picker does.
    #[cfg(test)]
    pub(crate) fn change_new_thread_agent_for_test(
        &mut self,
        agent_id: AgentId,
        cx: &mut Context<Self>,
    ) {
        if let Some(project) = self.current_project(cx) {
            let workspace = self.current_workspace_choice(cx);
            self.replace_new_thread(project, agent_id, workspace, AccountChoice::Default, cx);
        }
    }

    /// The model picker's Terminal tile (design/skills-sharing topic 4 A): the draft is
    /// replaced by a terminal thread, the user's shell, in its checkout; one with something
    /// typed stays a draft beside it. The tile only shows on a project draft, so this always
    /// has a project and a machine.
    pub(super) fn replace_new_thread_terminal(&mut self, cx: &mut Context<Self>) {
        let Some(project) = self.current_project(cx) else {
            return;
        };
        let workspace = self.current_workspace_choice(cx);
        self.make_again(
            self.store.clone(),
            MadeAs::Terminal,
            move |store, cx| {
                store.create_terminal_thread(
                    project.project,
                    TerminalCommand::default(),
                    workspace,
                    cx,
                )
            },
            cx,
        );
    }

    /// [`Self::replace_new_thread`], with the model and effort picked for the agent's first
    /// session.
    pub(super) fn replace_new_thread_with_options(
        &mut self,
        project: ProjectKey,
        agent_id: AgentId,
        workspace: WorkspaceChoice,
        account: AccountChoice,
        config_options: projects::ConfigValueChoices,
        cx: &mut Context<Self>,
    ) {
        let Some(store) = Machines::global(cx).read(cx).projects(project.machine, cx) else {
            return;
        };
        let starting_folder = self
            .thread_record(cx)
            .filter(|thread| thread.in_workspaces())
            .and_then(|thread| thread.starting_folder().cloned());
        let pending_account = match account {
            AccountChoice::Account(id) => Some(id),
            AccountChoice::Default => None,
        };
        let made_as = MadeAs::Draft {
            project,
            pending_model_choices: (!config_options.is_empty())
                .then(|| (agent_id.clone(), pending_account, config_options.clone())),
            has_plan: matches!(workspace, WorkspaceChoice::New { .. }),
        };
        self.make_again(
            store,
            made_as,
            move |store, cx| match starting_folder {
                Some(folder) => store.create_workspaces_thread(
                    folder,
                    agent_id,
                    workspace,
                    account,
                    config_options,
                    cx,
                ),
                None => store.create_thread(
                    project.project,
                    agent_id,
                    workspace,
                    account,
                    config_options,
                    cx,
                ),
            },
            cx,
        );
    }
}
