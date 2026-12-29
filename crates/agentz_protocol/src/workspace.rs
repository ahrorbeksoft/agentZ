//! Worktrees and pastures: where a new thread works, and what the server reports about a
//! project's repository to offer them.

use std::path::PathBuf;
use std::time::Duration;

use projects::{PlannedWorkspace, WorkspaceKind};
use serde::{Deserialize, Serialize};

/// Where [`crate::Request::CreateThread`]'s thread works.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub enum WorkspaceChoice {
    /// The project's own folder.
    #[default]
    Checkout,
    /// A new worktree or pasture on a new branch. A thread the user starts is a draft in the
    /// project's folder until its first message, which makes it
    /// ([`projects::Thread::planned_workspace`]); one an agent starts gets it at once.
    New {
        kind: WorkspaceKind,
        /// What the branch starts from: the checkout's current branch by default.
        #[serde(default)]
        base: Option<String>,
        /// `agentz/<short id>` by default.
        #[serde(default)]
        branch: Option<String>,
    },
    /// One of the project's worktrees or pastures, by folder.
    Existing(PathBuf),
}

impl WorkspaceChoice {
    /// What a draft records for a new worktree or pasture, if that's the choice.
    pub fn plan(&self) -> Option<PlannedWorkspace> {
        match self {
            WorkspaceChoice::New { kind, base, branch } => Some(PlannedWorkspace {
                kind: *kind,
                base: base.clone(),
                branch: branch.clone(),
            }),
            _ => None,
        }
    }
}

/// A project's repository, for New Thread's workspace step: [`crate::Response::ProjectGit`].
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ProjectGit {
    pub is_repository: bool,
    /// The checkout's branch, `None` when detached.
    pub branch: Option<String>,
    /// origin's default branch, as `origin/HEAD` names it, or else `main` or `master` if the
    /// repository has one (t3code's).
    pub default_branch: Option<String>,
    /// Whether there's an `origin` remote to fetch.
    pub has_origin: bool,
    /// Local branches, most recently committed first, then origin's.
    pub branches: Vec<GitBranch>,
    pub pastures: PastureSupport,
}

/// One of a repository's branches, to start a new one from.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct GitBranch {
    /// As git writes it: `main`, or `origin/main` for origin's.
    pub name: String,
    pub is_remote: bool,
    /// Checked out in one of the repository's checkouts.
    pub is_checked_out: bool,
}

impl ProjectGit {
    /// What a new branch starts from unless another is picked: what's checked out.
    pub fn default_base(&self) -> String {
        self.branch.clone().unwrap_or_else(|| "HEAD".into())
    }

    /// The faint word at the end of a branch's row (t3code's `BranchPickerRefItem`).
    pub fn mark(&self, branch: &GitBranch) -> Option<&'static str> {
        if branch.is_remote {
            Some("remote")
        } else if self.branch.as_ref() == Some(&branch.name) {
            Some("current")
        } else if self.default_branch.as_ref() == Some(&branch.name) {
            Some("default")
        } else if branch.is_checked_out {
            Some("worktree")
        } else {
            None
        }
    }
}

/// A thread's worktree or pasture being made as its first message goes, before its agent
/// starts there (t3code's worktree setup): [`crate::thread::ThreadState::workspace_setup`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct WorkspaceSetup {
    pub kind: WorkspaceKind,
    /// What its branch starts from: `main`, or `origin/main`.
    pub base: String,
    /// The first message as the user's entry shows it ([`crate::prompt_markdown`]), until the
    /// agent has it.
    pub message: String,
    /// The id the client that sent it gave it ([`crate::Request::Prompt`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message_id: Option<u64>,
    pub steps: Vec<SetupStep>,
    /// Why it stopped. The message waits for [`crate::Request::RetryWorkspaceSetup`] or
    /// [`crate::Request::UseLocal`].
    pub error: Option<String>,
    /// The thread's workspace was removed by a cleanup (design/archive-cleanup), and is made
    /// again at its folder, on its branch (`base`), before the message goes. Use Local isn't
    /// offered.
    #[serde(default)]
    pub remake: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SetupStep {
    pub kind: SetupStepKind,
    pub state: SetupStepState,
    /// How long it took, once done.
    pub took: Option<Duration>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum SetupStepKind {
    /// `git fetch` of a base on origin.
    Fetch,
    /// `git worktree add`, or a pasture's copy switched to the base.
    CheckOut,
    /// One of the project's own setup commands, as its `.cow.json` writes it, run in the
    /// pasture once it's copied.
    Command(String),
    Submodules,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum SetupStepState {
    Waiting,
    Running,
    Done,
    Failed,
}

impl WorkspaceSetup {
    /// The steps for a new workspace from `base`: a fetch first when it's origin's.
    pub fn new(kind: WorkspaceKind, base: String, message: String, has_submodules: bool) -> Self {
        let mut steps = Vec::new();
        if remote_branch(&base).is_some() {
            steps.push(SetupStepKind::Fetch);
        }
        steps.push(SetupStepKind::CheckOut);
        if has_submodules {
            steps.push(SetupStepKind::Submodules);
        }
        WorkspaceSetup {
            kind,
            base,
            message,
            steps: steps
                .into_iter()
                .map(|kind| SetupStep {
                    kind,
                    state: SetupStepState::Waiting,
                    took: None,
                })
                .collect(),
            error: None,
            remake: false,
            message_id: None,
        }
    }

    /// The steps to make a removed workspace again on `branch`.
    pub fn remake(
        kind: WorkspaceKind,
        branch: String,
        message: String,
        has_submodules: bool,
    ) -> Self {
        let mut setup = Self::new(kind, branch, message, has_submodules);
        setup.steps.retain(|step| step.kind != SetupStepKind::Fetch);
        setup.remake = true;
        setup
    }

    /// The [`Self::error`] of one the user stopped.
    pub const STOPPED: &str = "You stopped it";

    /// Whether it waits for Retry or Use Local: a step failed, or the user stopped it.
    pub fn is_failed(&self) -> bool {
        self.error.is_some()
    }

    pub fn is_stopped(&self) -> bool {
        self.error.as_deref() == Some(Self::STOPPED)
    }

    pub fn runs_command(&self) -> bool {
        self.steps.iter().any(|step| {
            step.state == SetupStepState::Running && matches!(step.kind, SetupStepKind::Command(_))
        })
    }

    /// Whether its workspace is being checked out or copied, or a setup command runs in it.
    pub fn is_copying(&self) -> bool {
        self.steps.iter().any(|step| {
            step.state == SetupStepState::Running
                && matches!(
                    step.kind,
                    SetupStepKind::CheckOut | SetupStepKind::Command(_)
                )
        })
    }

    /// Whether its steps still run, so it can be stopped.
    pub fn is_being_made(&self) -> bool {
        !self.is_failed()
            && self
                .steps
                .iter()
                .any(|step| step.state != SetupStepState::Done)
    }

    /// The project's setup commands, a step each after the copy they run in, in place of those
    /// an earlier try read. Returns whether that changed the steps.
    pub fn set_commands(&mut self, commands: Vec<String>) -> bool {
        let before = self.steps.clone();
        self.steps
            .retain(|step| !matches!(step.kind, SetupStepKind::Command(_)));
        let after_copy = self
            .steps
            .iter()
            .position(|step| step.kind == SetupStepKind::CheckOut)
            .map_or(self.steps.len(), |index| index + 1);
        self.steps.splice(
            after_copy..after_copy,
            commands.into_iter().map(|command| SetupStep {
                kind: SetupStepKind::Command(command),
                state: SetupStepState::Waiting,
                took: None,
            }),
        );
        self.steps != before
    }

    /// Readies the step that failed to run again. A setup command's failure undid the copy it
    /// ran in, so that and the commands before it run again too.
    pub fn retry(&mut self) {
        self.error = None;
        let copies_again = self.steps.iter().any(|step| {
            step.state == SetupStepState::Failed && matches!(step.kind, SetupStepKind::Command(_))
        });
        if copies_again {
            self.undo_copy();
        }
        for step in &mut self.steps {
            if step.state == SetupStepState::Failed {
                step.state = SetupStepState::Waiting;
                step.took = None;
            }
        }
    }

    /// The copy is gone, and what the setup commands did in it: all of that runs again.
    pub fn undo_copy(&mut self) {
        for step in &mut self.steps {
            if matches!(
                step.kind,
                SetupStepKind::CheckOut | SetupStepKind::Command(_)
            ) {
                step.state = SetupStepState::Waiting;
                step.took = None;
            }
        }
    }

    /// The user stopped it. The step that runs is one to run yet; a setup command is ended,
    /// which undoes the copy as its failure does.
    pub fn stop(&mut self) {
        self.error = Some(Self::STOPPED.to_string());
        if self.runs_command() {
            self.undo_copy();
        }
        for step in &mut self.steps {
            if step.state == SetupStepState::Running {
                step.state = SetupStepState::Waiting;
            }
        }
    }
}

/// `origin/main`'s branch on origin, `main`; `None` for a local branch.
pub fn remote_branch(base: &str) -> Option<&str> {
    base.strip_prefix("origin/")
        .filter(|branch| !branch.is_empty())
}

/// How a pasture of the project would be made on its machine.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum PastureSupport {
    /// A copy-on-write clone: instant, and only changed blocks use disk.
    CopyOnWrite,
    /// A full copy (cow's fallback on Linux without reflinks): slower and as big as the project.
    FullCopy,
    /// No pastures, with the reason.
    Unsupported(String),
    /// From a newer version.
    #[serde(untagged)]
    Unknown(serde_json::Value),
}

impl Default for PastureSupport {
    fn default() -> Self {
        PastureSupport::Unsupported("Not a git repository.".into())
    }
}

/// [`crate::Request::RemoveWorkspace`]'s outcome.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum WorkspaceRemoval {
    Removed,
    /// It has work that removing would lose; ask, then remove with `force`.
    NeedsConfirmation(String),
    /// From a newer version.
    #[serde(untagged)]
    Unknown(serde_json::Value),
}
