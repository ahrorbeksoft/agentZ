//! What changing a new thread's choices does: its agent, checkout, base, machine, project
//! or account, by making the thread again in its place.

use agentz_protocol::accounts::AccountChoice;
use agentz_protocol::agents::AgentId;
use agentz_protocol::workspace::WorkspaceChoice;
use gpui::{App, Context};
use projects::{PlannedWorkspace, ProjectId, TerminalCommand, Thread};
use util::ResultExt as _;

use crate::machines::{Machines, ProjectKey, ThreadKey};

use super::{AgentView, AgentViewEvent};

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
            let checkouts = store.repository_checkouts(folder.clone(), cx);
            // Outside git, the server answers with an error.
            let git = cx.spawn(async move |_, _| anyhow::Ok(checkouts.await?.git));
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
                // A server that can't read the repository offers only the checkout.
                this.draft_git = Some(git.unwrap_or_default());
                cx.notify();
            })
            .ok();
        }));
    }

    /// Where the thread works now, as a choice for a thread made in its place. A Workspaces
    /// thread's checkout is the folder it was started in.
    pub(super) fn current_workspace_choice(&self, cx: &App) -> WorkspaceChoice {
        let store = self.store.read(cx);
        let Some(thread) = store.thread(self.thread_id) else {
            return WorkspaceChoice::Checkout;
        };
        if let Some(plan) = &thread.planned_workspace {
            return WorkspaceChoice::New {
                kind: plan.kind,
                base: plan.base.clone(),
                branch: plan.branch.clone(),
            };
        }
        match &thread.workspace {
            Some(_) if thread.in_workspaces() && thread.started_in.is_none() => {
                WorkspaceChoice::Checkout
            }
            Some(path) => WorkspaceChoice::Existing(path.clone()),
            None => WorkspaceChoice::Checkout,
        }
    }

    pub(super) fn in_workspaces(&self, cx: &App) -> bool {
        self.store
            .read(cx)
            .thread(self.thread_id)
            .is_some_and(Thread::in_workspaces)
    }

    pub(super) fn current_project(&self, cx: &App) -> Option<ProjectKey> {
        let store = self.store.read(cx);
        Some(ProjectKey {
            machine: store.machine(),
            project: store.thread(self.thread_id)?.project_id,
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

    /// The thread moves to the project's checkout on another machine, in its own folder there,
    /// on that machine's account for new threads: each machine has its own accounts. A machine
    /// without the thread's agent gives it the one its own new threads start with.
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
        self.replace_new_thread(
            project,
            agent_id,
            WorkspaceChoice::Checkout,
            AccountChoice::Default,
            cx,
        );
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
        self.replace_new_thread(project, agent_id, WorkspaceChoice::Checkout, account, cx);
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
        let (Some(agent_id), Some(thread)) = (
            self.agent_id.as_ref(),
            self.store.read(cx).thread(self.thread_id),
        ) else {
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
    /// replaced by a terminal thread, the user's shell, in its checkout. The tile only shows
    /// on a project draft, so this always has a project and a machine.
    pub(super) fn replace_new_thread_terminal(&mut self, cx: &mut Context<Self>) {
        if self.replacing.is_some() {
            return;
        }
        let Some(project) = self.current_project(cx) else {
            return;
        };
        let Some(store) = Machines::global(cx).read(cx).projects(project.machine, cx) else {
            return;
        };
        let workspace = self.current_workspace_choice(cx);
        let command = TerminalCommand::default();
        self.replacing = Some("Starting…".into());
        self.replace_error = None;
        cx.notify();
        let created = store.update(cx, |store, cx| {
            store.create_terminal_thread(project.project, command, workspace, cx)
        });
        self._replacing = cx.spawn(async move |this, cx| {
            // The draft's images are deleted with it, so they're copied first, as a draft
            // made again does.
            let created = match created.await {
                Ok(thread) => {
                    let Ok(copying) = this.update(cx, |this, cx| {
                        this.copy_composer_images(project.machine, thread, cx)
                    }) else {
                        return;
                    };
                    Ok((thread, copying.await))
                }
                Err(error) => Err(error),
            };
            this.update(cx, |this, cx| {
                this.replacing = None;
                match created {
                    Ok((thread, copied)) => {
                        let draft = this.carried_draft(project.machine, &copied, cx);
                        cx.emit(AgentViewEvent::Replaced {
                            thread: ThreadKey {
                                machine: project.machine,
                                thread,
                            },
                            draft,
                        });
                        this.forget_unsent_text(cx);
                        let store = this.store.clone();
                        let old = this.thread_id;
                        cx.defer(move |cx| {
                            store.update(cx, |store, cx| store.delete_thread(old, cx))
                        });
                    }
                    Err(error) => {
                        log::error!("couldn't start the terminal thread: {error:#}");
                        this.replace_error = Some(format!("{error:#}").into());
                    }
                }
                cx.notify();
            })
            .log_err();
        });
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
        if self.replacing.is_some() {
            return;
        }
        let Some(store) = Machines::global(cx).read(cx).projects(project.machine, cx) else {
            return;
        };
        let starting_folder = self
            .store
            .read(cx)
            .thread(self.thread_id)
            .filter(|thread| thread.in_workspaces())
            .and_then(|thread| thread.starting_folder().cloned());
        let pending_account = match account {
            AccountChoice::Account(id) => Some(id),
            AccountChoice::Default => None,
        };
        let pending_model_choices = (!config_options.is_empty())
            .then(|| (agent_id.clone(), pending_account, config_options.clone()));
        self.replacing = Some("Starting…".into());
        self.replace_error = None;
        cx.notify();
        let created = store.update(cx, |store, cx| match starting_folder {
            Some(folder) => store.create_workspaces_thread_with_options(
                folder,
                agent_id,
                workspace,
                account,
                config_options,
                cx,
            ),
            None => store.create_thread_with_options(
                project.project,
                agent_id,
                workspace,
                account,
                config_options,
                cx,
            ),
        });
        self._replacing = cx.spawn(async move |this, cx| {
            // This thread's images are deleted with it, so they're copied first.
            let created = match created.await {
                Ok(thread) => {
                    let Ok(copying) = this.update(cx, |this, cx| {
                        this.copy_composer_images(project.machine, thread, cx)
                    }) else {
                        return;
                    };
                    Ok((thread, copying.await))
                }
                Err(error) => Err(error),
            };
            this.update(cx, |this, cx| {
                this.replacing = None;
                match created {
                    Ok((thread, copied)) => {
                        let mut draft = this.carried_draft(project.machine, &copied, cx);
                        // A Workspaces draft keeps its folder, so its repository too.
                        let same_project = this.current_project(cx) == Some(project);
                        let open_model_menu = this.model_menu.is_deployed().then(|| {
                            let restore = this
                                .open_model_picker
                                .borrow()
                                .as_ref()
                                .and_then(|(_, menu)| menu.upgrade())
                                .map(|menu| menu.read(cx).snapshot(cx));
                            super::drafts::OpenModelMenu {
                                trigger_bounds: this.model_menu.trigger_bounds(),
                                restore,
                            }
                        });
                        draft.screen = Some(super::drafts::NewThreadScreen {
                            git: this.draft_git.clone().filter(|_| same_project),
                            is_inspector_open: this.is_inspector_open,
                            is_inspector_floating: this.is_inspector_floating,
                            open_model_menu,
                            pending_model_choices,
                        });
                        cx.emit(AgentViewEvent::Replaced {
                            thread: ThreadKey {
                                machine: project.machine,
                                thread,
                            },
                            draft,
                        });
                        // After the event: a workspace pane shows the new thread before this
                        // one is deleted, which would close the pane.
                        this.forget_unsent_text(cx);
                        let store = this.store.clone();
                        let old = this.thread_id;
                        cx.defer(move |cx| {
                            store.update(cx, |store, cx| store.delete_thread(old, cx))
                        });
                    }
                    Err(error) => {
                        log::error!("couldn't make the new thread again: {error:#}");
                        this.replace_error = Some(format!("{error:#}").into());
                    }
                }
                cx.notify();
            })
            .log_err();
        });
    }
}
