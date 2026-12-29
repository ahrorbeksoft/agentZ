//! A draft's new worktree or pasture, made as its first message is sent (t3code's thread
//! setup). The message waits while the steps run, shown in the thread; then the agent starts
//! there and gets it. The project's own setup commands (its `.cow.json`'s, run in a pasture once
//! it's copied) are steps too, told as they go. A failed step waits for Retry or Use Local, and
//! so does one the user stopped: a setup command is ended, which undoes the copy it ran in, but
//! git and the copy itself aren't cut short, and nothing starts after them. Once the thread has
//! a title, the workspace's temporary branch is renamed after it.
//!
//! A workspace a cleanup removed (workspace_cleanup.rs) is made again the same way with its
//! thread's next message, at its folder and on its branch, and the agent goes on in its
//! session there. Until then the thread shows its conversation without an agent.
//!
//! The waiting messages are saved (`workspace_setup/saved.rs`), so they outlive the server too.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;

use agent_thread::AgentThread;
use agentz_protocol::accounts::AccountId;
use agentz_protocol::agents::AgentId;
use agentz_protocol::thread::ThreadAgent;
use agentz_protocol::workspace::{SetupStepKind, SetupStepState, WorkspaceSetup, remote_branch};
use agentz_protocol::{ConnectionId, PromptPart, Response, prompt_markdown};
use anyhow::{Context as _, Result, anyhow};
use futures::FutureExt as _;
use futures::future::BoxFuture;
use projects::{PlannedWorkspace, ThreadCreator, ThreadId, Workspace};
use serde::{Deserialize, Serialize};
use tokio::sync::watch;
use util::ResultExt as _;

use super::{Input, Server};
use crate::continuations;
use crate::workspaces::{
    self, CheckedOut, CommandProgress, CommandsStopped, NewWorkspace, SetupCommands,
};

mod saved;

pub(super) use saved::SavedSetups;

/// A first message waiting for its thread's workspace.
#[derive(Clone, Serialize, Deserialize)]
pub(super) struct SetupRun {
    /// The folder the draft is in, which the workspace is made from.
    folder: PathBuf,
    plan: PlannedWorkspace,
    prompt: Vec<PromptPart>,
    /// The agent that wrote the message, when not the user.
    from: Option<ThreadCreator>,
    setup: WorkspaceSetup,
    /// The repository to make it in and what its branch starts from, once known.
    resolved: Option<(PathBuf, String)>,
    made: Option<Workspace>,
    #[serde(skip, default = "Instant::now")]
    step_started: Instant,
    /// A removed workspace to make again, with what it had checked out.
    remake: Option<(Workspace, CheckedOut)>,
    /// A server stopped in the middle of the checkout, or may have after the user stopped it,
    /// which may have left part of it.
    #[serde(default)]
    checkout_interrupted: bool,
    /// Something is being done for it, and goes on with it once that ended.
    #[serde(skip)]
    is_busy: bool,
    /// Ends the setup command the running step is at. It's also that step's identity: after Use
    /// Local another setup can wait for the same thread while an earlier one's step still runs.
    #[serde(skip)]
    stop: Option<Arc<watch::Sender<bool>>>,
    /// Stop came while a setup command ran, whose copy goes with it, so Retry starts over.
    #[serde(skip)]
    ends_command: bool,
}

impl SetupRun {
    fn is_run_by(&self, stop: &Arc<watch::Sender<bool>>) -> bool {
        self.stop
            .as_ref()
            .is_some_and(|current| Arc::ptr_eq(current, stop))
    }

    /// The steps before this one are done, as they run in order, whatever Stop and Retry had
    /// them show meanwhile.
    fn done_before(&mut self, index: usize) {
        for step in self.setup.steps.iter_mut().take(index) {
            if step.state != SetupStepState::Done {
                step.took =
                    (step.state == SetupStepState::Running).then(|| self.step_started.elapsed());
                step.state = SetupStepState::Done;
            }
        }
        self.step_started = Instant::now();
    }
}

impl Server {
    /// Where a draft will work ([`agentz_protocol::Request::PlanWorkspace`]).
    pub(super) fn plan_workspace(
        &mut self,
        thread_id: ThreadId,
        plan: Option<PlannedWorkspace>,
    ) -> Result<Response> {
        let thread = self.projects.thread(thread_id).context("no such thread")?;
        anyhow::ensure!(
            thread.is_draft && thread.terminal.is_none(),
            "only a new thread's workspace can be chosen"
        );
        let in_own_folder = match &thread.workspace {
            None => true,
            Some(_) => thread.in_workspaces() && thread.started_in.is_none(),
        };
        anyhow::ensure!(
            in_own_folder,
            "the thread works in an existing worktree or pasture; start a new thread instead"
        );
        self.projects.set_planned_workspace(thread_id, plan);
        Ok(Response::Ok)
    }

    /// Whether the thread's first message waits for its workspace.
    pub(super) fn has_workspace_setup(&self, thread_id: ThreadId) -> bool {
        self.workspace_setups.contains_key(&thread_id)
    }

    /// Holds a draft's first message and starts making its planned workspace. The draft
    /// becomes a thread now, titled after the message, as sending makes one.
    pub(super) fn set_up_workspace(
        &mut self,
        thread_id: ThreadId,
        plan: PlannedWorkspace,
        prompt: Vec<PromptPart>,
        message_id: Option<u64>,
    ) -> Result<()> {
        self.refuse_during_hand_off()?;
        let folder = self
            .projects
            .thread_folder(thread_id)
            .context("no such thread")?;
        let mut setup = WorkspaceSetup::new(
            plan.kind,
            plan.base.clone().unwrap_or_default(),
            self.shown_message(&prompt),
            workspaces::has_submodules(&folder),
        );
        setup.message_id = message_id;
        // Named after what was typed, not after the links in it.
        let title = prompt_text(&prompt);
        self.workspace_setups.insert(
            thread_id,
            SetupRun {
                folder,
                plan,
                prompt,
                from: None,
                setup,
                resolved: None,
                made: None,
                step_started: Instant::now(),
                remake: None,
                checkout_interrupted: false,
                is_busy: false,
                stop: None,
                ends_command: false,
            },
        );
        self.save_workspace_setups();
        if !title.is_empty() {
            self.projects
                .rename_thread(thread_id, super::thread_title_from_prompt(&title));
        }
        self.projects.set_draft(thread_id, false);
        self.draft_due.remove(&thread_id);
        self.projects.set_thread_working(thread_id, true);
        self.advance_workspace_setup(thread_id);
        Ok(())
    }

    /// Whether the thread's worktree or pasture is gone, so its agent can't start: a cleanup
    /// removed it, or is removing it.
    pub(super) fn workspace_is_gone(&self, thread_id: ThreadId) -> bool {
        self.projects
            .thread_workspace(thread_id)
            .is_some_and(|workspace| {
                !workspace.path.exists() || self.cleanups.removing.contains(&workspace.path)
            })
    }

    /// Why a thread takes no messages when its worktree or pasture was removed for good, by
    /// hand or by an agent: its project forgot it, so there's nothing to make again. Its
    /// agent can't start in a folder that isn't there, and the system blames the agent's
    /// program for it.
    pub(super) fn folder_is_gone(&self, thread_id: ThreadId) -> Option<String> {
        let folder = self.projects.thread(thread_id)?.workspace.as_deref()?;
        let is_there = folder.exists() && !self.cleanups.removing.contains(folder);
        if is_there || self.projects.thread_workspace(thread_id).is_some() {
            return None;
        }
        Some(format!(
            "The folder this thread works in is gone: {}. Start a new thread to go on.",
            folder.display()
        ))
    }

    /// The thread with no agent running, while its workspace is gone or for good: its
    /// conversation as kept.
    pub(super) fn restored_thread(
        &mut self,
        thread_id: ThreadId,
        agent_id: &AgentId,
        account: Option<AccountId>,
        mut agent_thread: AgentThread,
    ) -> AgentThread {
        let agent_name = self.agent_name(agent_id);
        agent_thread.set_agent(ThreadAgent {
            agent_id: agent_id.0.to_string(),
            name: agent_name.to_string(),
            account,
        });
        if let Some(handoffs) = continuations::load(&self.data_dir, thread_id).log_err() {
            agent_thread.set_handoffs(handoffs);
        }
        agent_thread.expect_transcript();
        self.saved_transcripts.remove(&thread_id);
        self.load_transcript(thread_id);
        agent_thread.set_attachments(self.attachments_for_thread(thread_id));
        self.queues.show_in(thread_id, &mut agent_thread);
        agent_thread.set_workspace_setup(self.workspace_setup(thread_id));
        agent_thread
    }

    /// Makes the thread's workspace again if a cleanup removed it, holding the message until
    /// it's there, as t3code's next turn does. The message comes back when there's nothing to
    /// make.
    pub(super) fn remake_workspace(
        &mut self,
        thread_id: ThreadId,
        prompt: Vec<PromptPart>,
        message_id: Option<u64>,
        from: Option<ThreadCreator>,
    ) -> Result<Option<Vec<PromptPart>>> {
        if !self.workspace_is_gone(thread_id) {
            return Ok(Some(prompt));
        }
        self.refuse_during_hand_off()?;
        let workspace = self
            .projects
            .thread_workspace(thread_id)
            .cloned()
            .context("the thread has no workspace")?;
        anyhow::ensure!(
            !self.cleanups.removing.contains(&workspace.path),
            "the thread's {} is being removed; send the message again in a moment",
            workspace.kind.label().to_lowercase()
        );
        // Made again meanwhile, it would take the place git keeps for the one on the drive.
        anyhow::ensure!(
            workspace.removed || !workspaces::may_be_away(&workspace.path, &self.data_dir),
            "the thread's {} isn't there: {}. If it's on a drive that isn't connected, connect it \
             and send the message again. If it was deleted, remove it from its project first",
            workspace.kind.label().to_lowercase(),
            workspace.path.display()
        );
        let branch = workspace
            .branch
            .clone()
            .context("the thread's workspace had no branch to make it again on")?;
        let repo = self
            .projects
            .projects()
            .iter()
            .find(|project| {
                project
                    .workspaces
                    .iter()
                    .any(|kept| kept.path == workspace.path)
            })
            .map(|project| project.path.clone())
            .context("the workspace's project is gone")?;
        let was = self.cleanups.removed_at(&workspace.path);
        let on = match (&was.branch, &was.head) {
            (Some(branch), _) => branch.clone(),
            (None, Some(head)) if was.is_detached => head.chars().take(10).collect(),
            _ => branch,
        };
        let mut setup = WorkspaceSetup::remake(
            workspace.kind,
            on,
            self.shown_message(&prompt),
            workspaces::has_submodules(&repo),
        );
        setup.message_id = message_id;
        self.workspace_setups.insert(
            thread_id,
            SetupRun {
                folder: repo.clone(),
                plan: PlannedWorkspace {
                    kind: workspace.kind,
                    base: workspace.base.clone(),
                    branch: workspace.branch.clone(),
                },
                prompt,
                from,
                setup,
                resolved: Some((repo, workspace.base.clone().unwrap_or_default())),
                made: None,
                step_started: Instant::now(),
                remake: Some((workspace, was)),
                checkout_interrupted: false,
                is_busy: false,
                stop: None,
                ends_command: false,
            },
        );
        self.save_workspace_setups();
        self.projects.set_thread_working(thread_id, true);
        self.advance_workspace_setup(thread_id);
        Ok(None)
    }

    /// The user's Stop while the workspace is made: the message waits for Retry or Use Local.
    /// Whether there was anything to stop.
    pub(super) fn stop_workspace_setup(&mut self, thread_id: ThreadId) -> bool {
        let Some(run) = self
            .workspace_setups
            .get_mut(&thread_id)
            .filter(|run| !run.setup.is_failed())
        else {
            return false;
        };
        // A server that ends before the step does can't tell any more that it ran.
        run.checkout_interrupted |= run.setup.is_copying();
        run.ends_command |= run.setup.runs_command();
        run.setup.stop();
        if let Some(stop) = &run.stop {
            stop.send_replace(true);
        }
        self.workspace_setup_stopped(thread_id);
        true
    }

    /// [`agentz_protocol::Request::RetryWorkspaceSetup`]: from the step that failed.
    pub(super) fn retry_workspace_setup(&mut self, thread_id: ThreadId) -> Result<Response> {
        self.refuse_during_hand_off()?;
        let run = self
            .workspace_setups
            .get_mut(&thread_id)
            .context("the thread's workspace isn't being made")?;
        anyhow::ensure!(run.setup.is_failed(), "the workspace is still being made");
        run.setup.retry();
        // Still being copied, it goes on as if it was never stopped.
        if !run.ends_command
            && let Some(stop) = &run.stop
        {
            stop.send_replace(false);
        }
        // The step it was stopped in still runs, and goes on with the rest once it ends:
        // started again beside itself, it would make a second workspace.
        if run.is_busy
            && run.resolved.is_some()
            && let Some(step) = run
                .setup
                .steps
                .iter_mut()
                .find(|step| step.state != SetupStepState::Done)
        {
            step.state = SetupStepState::Running;
        }
        self.save_workspace_setups();
        // Its message goes after all, which brings an archived thread back as any of theirs does.
        self.projects.unarchive_thread(thread_id);
        self.projects.set_thread_working(thread_id, true);
        self.show_workspace_setup(thread_id);
        self.advance_workspace_setup(thread_id);
        Ok(Response::Ok)
    }

    /// [`agentz_protocol::Request::UseLocal`]: the message goes to the agent where the draft
    /// was.
    pub(super) fn use_local(&mut self, thread_id: ThreadId) -> Result<Response> {
        self.refuse_during_hand_off()?;
        let run = self
            .workspace_setups
            .get(&thread_id)
            .context("the thread's workspace isn't being made")?;
        anyhow::ensure!(
            run.remake.is_none(),
            "the thread's {} is made again where it was; retry instead",
            run.setup.kind.label().to_lowercase()
        );
        anyhow::ensure!(run.setup.is_failed(), "the workspace is still being made");
        let run = self
            .workspace_setups
            .remove(&thread_id)
            .context("the thread's workspace isn't being made")?;
        self.projects.set_planned_workspace(thread_id, None);
        // The draft's session never had a message, so there's nothing for a new agent to load.
        if !self.threads.contains_key(&thread_id) {
            self.projects.forget_thread_session(thread_id);
        }
        if let Err(error) = self.send_setup_message(thread_id, &run) {
            self.projects
                .set_planned_workspace(thread_id, Some(run.plan.clone()));
            self.put_back_workspace_setup(thread_id, run, &error);
            return Err(error);
        }
        self.projects.unarchive_thread(thread_id);
        self.keep_unused_workspace(run);
        Ok(Response::Ok)
    }

    /// Sends the message to the thread's agent, now that the thread is where it works.
    fn send_setup_message(&mut self, thread_id: ThreadId, run: &SetupRun) -> Result<()> {
        let connection = ConnectionId::Thread(thread_id);
        let prompt = self.without_gone_threads(run.prompt.clone());
        self.send_message(thread_id, prompt, run.setup.message_id, run.from)?;
        self.save_workspace_setups();
        // Its workspace went meanwhile, and is made again with the message.
        if self.workspace_setups.contains_key(&thread_id) {
            return Ok(());
        }
        // What it mentions is still being read, and it's an entry only after: until then
        // it would show nowhere. After Use Local without the step that failed, and what it
        // offered.
        let setup = self.has_waiting_prompt(thread_id).then(|| {
            let mut setup = run.setup.clone();
            if setup.is_failed() {
                setup.error = None;
                setup.steps.clear();
            }
            setup
        });
        self.update_thread(connection, |thread| thread.set_workspace_setup(setup))
            .log_err();
        Ok(())
    }

    /// Keeps a message the agent couldn't be sent, for Retry.
    fn put_back_workspace_setup(
        &mut self,
        thread_id: ThreadId,
        mut run: SetupRun,
        error: &anyhow::Error,
    ) {
        log::warn!(
            "couldn't send thread {}'s first message: {error:#}",
            thread_id.0
        );
        run.setup.error = Some(format!("{error:#}"));
        self.workspace_setups.insert(thread_id, run);
        self.projects.wake_thread(thread_id);
        self.workspace_setup_stopped(thread_id);
    }

    fn workspace_setup_stopped(&mut self, thread_id: ThreadId) {
        self.save_workspace_setups();
        self.projects.set_thread_working(thread_id, false);
        self.show_workspace_setup(thread_id);
    }

    /// Goes on with the setups a handoff held, as it failed.
    #[cfg(unix)]
    pub(super) fn resume_workspace_setups(&mut self) {
        let threads: Vec<ThreadId> = self.workspace_setups.keys().copied().collect();
        for thread_id in threads {
            self.show_workspace_setup(thread_id);
            self.advance_workspace_setup(thread_id);
        }
    }

    /// Runs the next step, or starts the agent in the workspace once they're all done.
    fn advance_workspace_setup(&mut self, thread_id: ThreadId) {
        // What starts now would end with this server, or be done by the next one as well.
        if self.handing_off || self.stopping {
            return;
        }
        let data_dir = self.data_dir.clone();
        let in_workspaces = self
            .projects
            .thread(thread_id)
            .is_some_and(|thread| thread.in_workspaces());
        // After a restart, a folder there again takes other threads.
        let is_shared = self
            .workspace_setups
            .get(&thread_id)
            .and_then(|run| run.remake.as_ref())
            .is_some_and(|(workspace, _)| {
                self.projects
                    .threads_in_folder(&workspace.path)
                    .iter()
                    .any(|other| *other != thread_id)
            });
        let Some(run) = self.workspace_setups.get_mut(&thread_id) else {
            return;
        };
        if run.setup.is_failed() || run.is_busy {
            return;
        }
        let Some((repo, base)) = run.resolved.clone() else {
            let folder = run.folder.clone();
            let base = run.plan.base.clone();
            run.is_busy = true;
            self.spawn_then(
                async move {
                    let (main_checkout, base) =
                        workspaces::repository_and_base(&folder, base).await?;
                    // A project's are made from its folder, as agents' are.
                    let repo = if in_workspaces { main_checkout } else { folder };
                    anyhow::Ok((repo, base))
                },
                move |server, resolved| {
                    let Some(run) = server
                        .workspace_setups
                        .get_mut(&thread_id)
                        .filter(|run| run.resolved.is_none())
                    else {
                        return;
                    };
                    run.is_busy = false;
                    match resolved {
                        Ok((repo, base)) => {
                            run.setup.base = base.clone();
                            run.resolved = Some((repo, base));
                            if run.setup.is_failed() {
                                server.save_workspace_setups();
                                server.show_workspace_setup(thread_id);
                            }
                            server.advance_workspace_setup(thread_id);
                        }
                        Err(error) => server.workspace_setup_failed(thread_id, error),
                    }
                },
            );
            return;
        };
        let Some(index) = run
            .setup
            .steps
            .iter()
            .position(|step| step.state != SetupStepState::Done)
        else {
            return self.finish_workspace_setup(thread_id);
        };
        let step = &mut run.setup.steps[index];
        step.state = SetupStepState::Running;
        let kind = step.kind.clone();
        run.step_started = Instant::now();
        run.is_busy = true;
        let (stop, stopped) = watch::channel(false);
        let stop = Arc::new(stop);
        run.stop = Some(stop.clone());
        let was_interrupted = run.checkout_interrupted;
        let commands = {
            let inputs = self.inputs.clone();
            let stop = stop.clone();
            SetupCommands::new(
                move |progress| {
                    let stop = stop.clone();
                    inputs
                        .unbounded_send(Input::Run(Box::new(move |server| {
                            server.workspace_setup_command_moved(thread_id, &stop, progress)
                        })))
                        .ok();
                },
                stopped,
            )
        };
        let made_in = repo.clone();
        let work: BoxFuture<'static, Result<Option<Workspace>>> = match kind {
            SetupStepKind::Fetch => {
                let folder = run.folder.clone();
                let branch = remote_branch(&base).unwrap_or(&base).to_string();
                async move {
                    workspaces::fetch_base(&folder, &branch).await?;
                    Ok(None)
                }
                .boxed()
            }
            SetupStepKind::CheckOut if run.remake.is_some() => {
                let remake = run.remake.clone();
                let interrupted = run.checkout_interrupted;
                // Its commands may not have run, but another thread may have worked there since.
                let has_commands = !is_shared
                    && run
                        .setup
                        .steps
                        .iter()
                        .any(|step| matches!(step.kind, SetupStepKind::Command(_)));
                async move {
                    let (mut workspace, was) = remake.context("nothing to make again")?;
                    let is_whole = interrupted
                        && workspaces::is_whole_or_cleared(&repo, &workspace, &was, has_commands)
                            .await?;
                    let branch = if is_whole {
                        CheckedOut::of(&workspace.path).await.branch
                    } else {
                        workspaces::recreate(&repo, &workspace, &was, &commands).await?
                    };
                    // On no branch, it keeps the one it was made with.
                    if let Some(branch) = branch {
                        workspace.branch = Some(branch);
                    }
                    // It's there again, also for a project whose thread is gone by now.
                    workspace.removed = false;
                    Ok(Some(workspace))
                }
                .boxed()
            }
            SetupStepKind::CheckOut => {
                let new = NewWorkspace {
                    kind: run.plan.kind,
                    repo,
                    data_dir,
                    base: Some(base),
                    branch: run.plan.branch.clone(),
                    submodules: false,
                };
                async move { workspaces::create_with(new, &commands).await.map(Some) }.boxed()
            }
            // Run as the pasture is copied, whose end they come before.
            SetupStepKind::Command(_) => async { Ok(None) }.boxed(),
            SetupStepKind::Submodules => {
                let path = run.made.as_ref().map(|workspace| workspace.path.clone());
                async move {
                    // Best effort, as for every new workspace.
                    if let Some(path) = path
                        && let Err(error) = workspaces::init_submodules(&path).await
                    {
                        log::warn!("submodules in {} are empty: {error:#}", path.display());
                    }
                    Ok(None)
                }
                .boxed()
            }
        };
        self.save_workspace_setups();
        self.show_workspace_setup(thread_id);
        self.spawn_then(work, move |server, result| {
            // After Use Local or a deleted thread nothing waits for it any more.
            let Some(run) = server
                .workspace_setups
                .get_mut(&thread_id)
                .filter(|run| run.is_run_by(&stop))
            else {
                if let Ok(Some(workspace)) = result {
                    server.adopt_repository_workspace(&made_in, workspace);
                }
                return;
            };
            // It ended here, so what it left is known, whatever Stop noted.
            run.checkout_interrupted = was_interrupted;
            run.stop = None;
            run.ends_command = false;
            server.workspace_setup_step_ended(thread_id, index, result);
        });
    }

    /// Shows the project's setup commands as they're read and as each starts.
    fn workspace_setup_command_moved(
        &mut self,
        thread_id: ThreadId,
        stop: &Arc<watch::Sender<bool>>,
        progress: CommandProgress,
    ) {
        if self.projects.thread(thread_id).is_none() {
            return;
        }
        let Some(run) = self
            .workspace_setups
            .get_mut(&thread_id)
            .filter(|run| run.is_run_by(stop))
        else {
            return;
        };
        match progress {
            CommandProgress::Listed(commands) => {
                if !run.setup.set_commands(commands) {
                    return;
                }
            }
            // Stopped as it started, it's ended.
            CommandProgress::Started(_) if run.setup.is_failed() => {
                run.ends_command = true;
                return;
            }
            CommandProgress::Started(index) => {
                let step = run
                    .setup
                    .steps
                    .iter()
                    .enumerate()
                    .filter(|(_, step)| matches!(step.kind, SetupStepKind::Command(_)))
                    .nth(index)
                    .map(|(step, _)| step);
                if let Some(step) = step {
                    run.done_before(step);
                    run.setup.steps[step].state = SetupStepState::Running;
                }
            }
        }
        // At once: a command cut short by a crash is known by it.
        self.save_workspace_setups();
        self.show_workspace_setup(thread_id);
    }

    fn workspace_setup_step_ended(
        &mut self,
        thread_id: ThreadId,
        index: usize,
        result: Result<Option<Workspace>>,
    ) {
        let thread_is_gone = self.projects.thread(thread_id).is_none();
        if thread_is_gone {
            if let Some(mut run) = self.workspace_setups.remove(&thread_id) {
                if let Ok(Some(workspace)) = result {
                    run.made = Some(workspace);
                }
                self.keep_unused_workspace(run);
                self.save_workspace_setups();
            }
            return;
        }
        let Some(run) = self.workspace_setups.get_mut(&thread_id) else {
            return;
        };
        run.is_busy = false;
        match result {
            Ok(made) => {
                // The setup commands ran with the copy.
                let commands = run.setup.steps[index + 1..]
                    .iter()
                    .take_while(|step| matches!(step.kind, SetupStepKind::Command(_)))
                    .count();
                run.done_before(index + 1 + commands);
                if made.is_some() {
                    run.made = made;
                }
                let is_stopped = run.setup.is_failed();
                // At once, so a finished checkout isn't made twice.
                self.save_workspace_setups();
                if is_stopped {
                    self.show_workspace_setup(thread_id);
                }
                self.advance_workspace_setup(thread_id);
            }
            // Retry came as the command was being ended, and starts over now.
            Err(error) if error.is::<CommandsStopped>() && !run.setup.is_failed() => {
                run.setup.undo_copy();
                self.save_workspace_setups();
                self.advance_workspace_setup(thread_id);
            }
            Err(error) => self.workspace_setup_failed(thread_id, error),
        }
    }

    /// Drops a deleted thread's setup. One with a step running ends when the step does.
    pub(super) fn drop_workspace_setup(&mut self, thread_id: ThreadId) {
        let is_running = self.workspace_setups.get(&thread_id).is_some_and(|run| {
            run.setup
                .steps
                .iter()
                .any(|step| step.state == SetupStepState::Running)
        });
        if !is_running && let Some(run) = self.workspace_setups.remove(&thread_id) {
            self.keep_unused_workspace(run);
            self.save_workspace_setups();
        }
    }

    /// A workspace made for a thread that's gone, or that works elsewhere, is kept as one of the project's, where it can
    /// be removed.
    fn keep_unused_workspace(&mut self, run: SetupRun) {
        if let Some(workspace) = run.made {
            let repo = run.resolved.map(|(repo, _)| repo).unwrap_or(run.folder);
            self.adopt_repository_workspace(&repo, workspace);
        }
    }

    /// The running step failed, or before any runs, the first.
    fn workspace_setup_failed(&mut self, thread_id: ThreadId, error: anyhow::Error) {
        let Some(run) = self.workspace_setups.get_mut(&thread_id) else {
            return;
        };
        log::warn!(
            "couldn't make thread {}'s {}: {error:#}",
            thread_id.0,
            run.setup.kind.label().to_lowercase()
        );
        // Retry runs the step again, and says so if it fails then. What was made of a copy went
        // with the failure.
        if run.setup.is_failed() {
            if run.made.is_none() {
                run.setup.undo_copy();
            }
            self.save_workspace_setups();
            self.show_workspace_setup(thread_id);
            return;
        }
        let index = run
            .setup
            .steps
            .iter()
            .position(|step| step.state == SetupStepState::Running)
            .unwrap_or_default();
        if let Some(step) = run.setup.steps.get_mut(index) {
            step.state = SetupStepState::Failed;
        }
        run.setup.error = Some(format!("{error:#}"));
        // The message didn't go, which needs the user, even with the thread left snoozed over it.
        self.projects.wake_thread(thread_id);
        self.workspace_setup_stopped(thread_id);
    }

    /// Moves the thread into its new workspace, and sends its message to an agent started
    /// there, as a thread handed off to a workspace moves.
    fn finish_workspace_setup(&mut self, thread_id: ThreadId) {
        let Some(run) = self.workspace_setups.remove(&thread_id) else {
            return;
        };
        if let Some((workspace, _)) = &run.remake {
            self.forget_removed_workspace(&workspace.path);
            if let Some(branch) = run.made.as_ref().and_then(|made| made.branch.clone())
                && workspace.branch.as_ref() != Some(&branch)
            {
                self.projects.set_workspace_branch(&workspace.path, branch);
                // A branch of the agent's own isn't named after the title.
                self.branches_to_name.remove(&thread_id);
            }
            // The agent starts there now, and goes on in its session.
            self.stop_agent(thread_id);
            if let Err(error) = self.send_setup_message(thread_id, &run) {
                self.put_back_workspace_setup(thread_id, run, &error);
            }
            return;
        }
        let (Some((repo, _)), Some(workspace)) = (run.resolved.clone(), run.made.clone()) else {
            let error = anyhow!("the setup ended without a workspace");
            return self.put_back_workspace_setup(thread_id, run, &error);
        };
        let Some(thread) = self.projects.thread(thread_id) else {
            return self.save_workspace_setups();
        };
        let project_id = thread.project_id;
        let in_workspaces = thread.in_workspaces();
        let draft_workspace = thread.workspace.clone();
        let path = if in_workspaces {
            self.adopt_repository_workspace(&repo, workspace)
        } else {
            self.adopt_workspace(project_id, workspace)
        };
        self.projects
            .set_thread_workspace(thread_id, Some(path.clone()));
        if in_workspaces {
            self.projects
                .set_started_in(thread_id, Some(run.folder.clone()));
        }
        self.projects.set_planned_workspace(thread_id, None);
        if run.plan.branch.is_none() {
            self.branches_to_name.insert(thread_id, path);
        }
        self.stop_agent(thread_id);
        self.tool_sessions
            .retain(|_, session_thread| *session_thread != thread_id);
        self.mcp_proxy.remove_thread(thread_id);
        // Its session was opened in the old folder, and never had a message.
        self.projects.forget_thread_session(thread_id);
        if let Err(error) = self.send_setup_message(thread_id, &run) {
            // Back where the draft was, for Use Local; Retry moves it here again.
            self.projects
                .set_thread_workspace(thread_id, draft_workspace);
            if in_workspaces {
                self.projects.set_started_in(thread_id, None);
            }
            self.projects
                .set_planned_workspace(thread_id, Some(run.plan.clone()));
            self.branches_to_name.remove(&thread_id);
            self.stop_agent(thread_id);
            self.put_back_workspace_setup(thread_id, run, &error);
        }
    }

    /// Puts the setup in the thread's state, which its clients get.
    pub(super) fn show_workspace_setup(&mut self, thread_id: ThreadId) {
        let setup = self
            .workspace_setups
            .get(&thread_id)
            .map(|run| run.setup.clone());
        self.update_thread(ConnectionId::Thread(thread_id), |thread| {
            thread.set_workspace_setup(setup)
        })
        .log_err();
    }

    /// The setup to show in a thread whose agent is starting.
    pub(super) fn workspace_setup(&self, thread_id: ThreadId) -> Option<WorkspaceSetup> {
        self.workspace_setups
            .get(&thread_id)
            .map(|run| run.setup.clone())
    }

    /// Renames a workspace made with its thread's first message after the thread's title, once
    /// it has one (the agent's, or the title generator's): t3code's branch naming.
    pub(super) fn name_branch_after_title(&mut self, thread_id: ThreadId) {
        let Some(path) = self.branches_to_name.remove(&thread_id) else {
            return;
        };
        let Some(thread) = self.projects.thread(thread_id) else {
            return;
        };
        let title = thread.title.clone();
        let Some(workspace) = self
            .projects
            .thread_workspace(thread_id)
            .filter(|workspace| workspace.path == path)
        else {
            return;
        };
        let Some(from) = workspace.branch.clone() else {
            return;
        };
        let Some(repo) = self
            .projects
            .projects()
            .iter()
            .find(|project| {
                project
                    .workspaces
                    .iter()
                    .any(|workspace| workspace.path == path)
            })
            .map(|project| project.path.clone())
        else {
            return;
        };
        let to = workspaces::branch_for_title(&title);
        let renaming = path.clone();
        self.spawn_then(
            async move {
                let renamed = workspaces::rename_branch(&repo, &renaming, &from, &to).await?;
                anyhow::Ok(renamed.then_some(to))
            },
            move |server, renamed| match renamed {
                Ok(Some(branch)) => server.projects.set_workspace_branch(&path, branch),
                Ok(None) => {}
                Err(error) => log::warn!(
                    "couldn't rename the branch of {}: {error:#}",
                    path.display()
                ),
            },
        );
    }

    /// A message as its thread shows it, before its agent has it.
    fn shown_message(&self, prompt: &[PromptPart]) -> String {
        prompt_markdown(
            prompt,
            |thread_id| {
                self.projects
                    .thread(thread_id)
                    .map(|thread| thread.title.clone())
                    .unwrap_or_default()
            },
            |path| path.is_dir(),
        )
    }

    /// The new server has read the setups already, and wouldn't know what starts now.
    fn refuse_during_hand_off(&self) -> Result<()> {
        anyhow::ensure!(
            !self.handing_off,
            "agentZ is updating its server; try again in a moment"
        );
        Ok(())
    }

    /// A message sent while the first one waits for the workspace.
    pub(super) fn refuse_during_setup(&self, thread_id: ThreadId) -> Result<()> {
        match self.workspace_setups.get(&thread_id) {
            Some(run) if run.setup.is_failed() => {
                let kind = run.setup.kind.label().to_lowercase();
                let what = if run.setup.is_stopped() {
                    format!("you stopped making the thread's {kind}")
                } else {
                    format!("the thread's {kind} couldn't be made")
                };
                Err(if run.remake.is_some() {
                    anyhow!("{what}; retry first")
                } else {
                    anyhow!("{what}; retry, or use the local checkout")
                })
            }
            Some(run) => Err(anyhow!(
                "the thread's {} is still being made; queue the message",
                run.setup.kind.label().to_lowercase()
            )),
            None => Ok(()),
        }
    }
}

/// A message's text alone, which names the thread.
fn prompt_text(prompt: &[PromptPart]) -> String {
    prompt
        .iter()
        .filter_map(|part| match part {
            PromptPart::Text(text) => Some(text.as_str()),
            _ => None,
        })
        .collect::<String>()
        .trim()
        .to_string()
}
